use hecs::{Entity, Ref, World};

use crate::{
    components::{
        d20::{
            AdvantageType, D20Check, D20CheckDC, D20CheckKind, D20CheckOutcome, D20CheckResult,
            RollMode,
        },
        damage::AttackSource,
        dice::DiceSet,
        id::{ActionId, EffectId, EntityIdentifier, ResourceId},
        items::equipment::loadout::Loadout,
        modifier::{Modifiable, ModifierKind, ModifierSource},
        resource::{ResourceAmount, ResourceAmountMap},
        saving_throw::SavingThrowSet,
        skill::{Skill, SkillSet},
        spells::spellbook::Spellbook,
    },
    engine::{
        engine_state::EngineState,
        event::{CallbackResult, Event, EventCallback, EventKind},
    },
    systems,
};

/// The stored check of `kind`. A plain ability check is not stored: it is
/// built from the skills' checks by [`template`], so asking for one here panics
pub fn get(world: &World, entity: Entity, kind: D20CheckKind) -> Ref<'_, D20Check> {
    match kind {
        D20CheckKind::Ability(_) => {
            panic!("an ability check is built, not stored: use systems::d20::template")
        }

        D20CheckKind::SavingThrow(saving_throw) => Ref::map(
            systems::helpers::get_component::<SavingThrowSet>(world, entity),
            |set| set.get(&saving_throw),
        ),

        D20CheckKind::Skill(skill) => Ref::map(
            systems::helpers::get_component::<SkillSet>(world, entity),
            |set| set.get(&skill),
        ),

        D20CheckKind::AttackRoll(source) => match source {
            AttackSource::Weapon(weapon_kind) => Ref::map(
                systems::helpers::get_component::<Loadout>(world, entity),
                |loadout| loadout.attack_roll_template(&weapon_kind),
            ),

            AttackSource::Spell => Ref::map(
                systems::helpers::get_component::<Spellbook>(world, entity),
                |spellbook| spellbook.attack_roll_template(),
            ),
        },
    }
}

/// The stored check of `kind`, to change. A plain ability check is not stored
/// (see [`template`]): change the skills' checks instead
pub fn get_mut(world: &mut World, entity: Entity, kind: D20CheckKind) -> &mut D20Check {
    match kind {
        D20CheckKind::Ability(_) => {
            panic!("an ability check is built, not stored: change its skills' checks")
        }

        D20CheckKind::SavingThrow(saving_throw) => {
            systems::helpers::get_component_mut::<SavingThrowSet>(world, entity)
                .get_mut(&saving_throw)
        }

        D20CheckKind::Skill(skill) => {
            systems::helpers::get_component_mut::<SkillSet>(world, entity).get_mut(&skill)
        }

        D20CheckKind::AttackRoll(source) => match source {
            AttackSource::Weapon(weapon_kind) => {
                systems::helpers::get_component_mut::<Loadout>(world, entity)
                    .attack_roll_template_mut(&weapon_kind)
            }

            AttackSource::Spell => systems::helpers::get_component_mut::<Spellbook>(world, entity)
                .attack_roll_template_mut(),
        },
    }
}

/// The check of `kind` an entity would roll before this roll's own hooks: the
/// stored one, or for a plain ability check the part every check of the
/// ability's skills shares ([`D20Check::shared`], [`Skill::of_ability`])
pub fn template(world: &World, entity: Entity, kind: D20CheckKind) -> D20Check {
    match kind {
        D20CheckKind::Ability(ability) => {
            let skills = systems::helpers::get_component::<SkillSet>(world, entity);
            let checks: Vec<&D20Check> = Skill::of_ability(ability)
                .iter()
                .map(|skill| skills.get(skill))
                .collect();
            let mut check = checks[0].shared(kind, checks[1..].iter().copied());
            check.set_ability(Some(ability));
            check
        }
        kind => (*get(world, entity, kind)).clone(),
    }
}

/// The stored checks a change to a check of `kind` goes to: the check itself, or
/// for a plain ability check the checks of its skills ([`Skill::of_ability`]),
/// whose shared part it is
pub fn stored_kinds(kind: D20CheckKind) -> Vec<D20CheckKind> {
    match kind {
        D20CheckKind::Ability(ability) => Skill::of_ability(ability)
            .into_iter()
            .map(D20CheckKind::Skill)
            .collect(),
        kind => vec![kind],
    }
}

/// The passive score of a skill (SRD 5.2.1, Rules Glossary > Passive
/// Perception): 10 plus every flat modifier the skill's check gets, plus 5 with
/// Advantage or minus 5 with Disadvantage. The formula is the SRD's for
/// Perception and works the same for any skill. A passive score rolls nothing,
/// so dice modifiers (such as Guidance) do not count.
pub fn passive_score(engine_state: &EngineState, entity: Entity, skill: Skill) -> i32 {
    let mut check = template(&engine_state.world, entity, D20CheckKind::Skill(skill));
    systems::vision::apply_to_check(engine_state, entity, &mut check);
    systems::frightened::apply_to_check(engine_state, entity, &mut check);
    check.apply_pre_roll_hooks(engine_state, entity);
    let modifiers: i32 = check.modifiers().values().map(flat_part).sum();
    let advantage = match check.advantage_tracker().roll_mode() {
        RollMode::Normal => 0,
        RollMode::Advantage => 5,
        RollMode::Disadvantage => -5,
    };
    10 + modifiers + advantage
}

fn flat_part(kind: &ModifierKind) -> i32 {
    match kind {
        ModifierKind::Flat(value) => *value,
        ModifierKind::Dice(_) => 0,
        ModifierKind::Composite(kinds) => kinds.iter().map(flat_part).sum(),
    }
}

pub fn check_no_event(
    engine_state: &EngineState,
    entity: Entity,
    dc: &D20CheckDC,
    action: Option<&ActionId>,
) -> D20CheckResult {
    check_no_event_on(engine_state, entity, dc, action, CheckTerms::default())
}

/// The Escape action's check against `grappler`'s grapple's escape DC: like
/// [`check_with_action`], with Disadvantage when that grapple imposes it
/// ([`systems::grapple::apply_to_escape_check`]).
#[must_use]
pub fn check_escape(
    engine_state: &mut EngineState,
    entity: Entity,
    grappler: Entity,
    dc: &D20CheckDC,
    action: Option<&ActionId>,
) -> Event {
    Event::new(EventKind::D20CheckPerformed {
        actor: EntityIdentifier::from_world(&engine_state.world, entity),
        result: check_no_event_on(
            engine_state,
            entity,
            dc,
            action,
            CheckTerms {
                escaping: Some(grappler),
                ..CheckTerms::default()
            },
        ),
        dc: dc.clone(),
    })
}

/// What a check is made on besides its DC and its action
#[derive(Debug, Clone, Default)]
pub struct CheckTerms<'a> {
    /// The grappler whose hold the Escape action's check would break
    pub escaping: Option<Entity>,
    /// The effects a saving throw guards against besides those its action lays
    pub guards: &'a [EffectId],
    /// What gives the check Advantage this once (Charm Person: "It does so with
    /// Advantage if you or your allies are fighting it")
    pub advantage: Option<ModifierSource>,
    /// What gives the check Disadvantage this once (Shatter: "A Construct has Disadvantage
    /// on the save")
    pub disadvantage: Option<ModifierSource>,
    /// What makes the check a success whatever it rolls (Enthrall: "Any creature you or your
    /// companions are fighting automatically succeeds on this save")
    pub succeeds: Option<ModifierSource>,
    /// Dice added to the check this once (a saddle's d4 on the save to stay in it)
    pub adds: Option<(ModifierSource, DiceSet)>,
}

fn check_no_event_on(
    engine_state: &EngineState,
    entity: Entity,
    dc: &D20CheckDC,
    action: Option<&ActionId>,
    terms: CheckTerms,
) -> D20CheckResult {
    // TODO: Figure out a way around this
    if let D20CheckDC::AttackRoll { .. } = dc {
        panic!("check_no_event cannot be used for attack rolls; use check_attack instead");
    }

    let mut check = template(&engine_state.world, entity, dc.kind());
    if let Some(action) = action {
        check.set_action(action.clone());
    }
    if let D20CheckDC::SavingThrow { .. } = dc {
        // A save against an action guards against the effects it lays
        if let Some(action) = action {
            check.add_guards(systems::actions::effects_laid_by(action));
        }
        check.add_guards(terms.guards.iter().cloned());
    }
    systems::vision::apply_to_check(engine_state, entity, &mut check);
    systems::frightened::apply_to_check(engine_state, entity, &mut check);
    systems::sleep::apply_to_check(engine_state, entity, &mut check);
    systems::metamagic::apply_to_save(engine_state, entity, &mut check);
    if let Some(grappler) = terms.escaping {
        systems::grapple::apply_to_escape_check(engine_state, entity, grappler, &mut check);
    }
    if let Some(source) = terms.advantage {
        check
            .advantage_tracker_mut()
            .add(AdvantageType::Advantage, source);
    }
    if let Some(source) = terms.disadvantage {
        check
            .advantage_tracker_mut()
            .add(AdvantageType::Disadvantage, source);
    }
    if let Some((source, dice)) = terms.adds {
        check.add_modifier(source, dice);
    }
    if let Some(source) = terms.succeeds {
        check.set_forced_outcome(source, D20CheckOutcome::Success);
    }

    check.roll_dc(engine_state, entity, dc).unwrap()
}

#[must_use]
pub fn check(engine_state: &mut EngineState, entity: Entity, dc: &D20CheckDC) -> Event {
    check_with_action(engine_state, entity, dc, None)
}

/// `entity`'s check against `dc` (with `action`), logged, and `then` once it is
/// settled: called with the [`EventKind::D20CheckResolved`] result and DC, after
/// any reaction that changes the roll (Indomitable's reroll), as an effect's
/// repeat save waits for it. With no reaction to wait for, `then` runs before this
/// returns.
pub fn check_then(
    engine_state: &mut EngineState,
    entity: Entity,
    dc: &D20CheckDC,
    action: Option<&ActionId>,
    then: impl Fn(&mut EngineState, &D20CheckResult, &D20CheckDC) + Send + Sync + 'static,
) {
    check_guarding_then(engine_state, entity, dc, action, &[], then);
}

/// [`check_then`] for a saving throw against `guards`, the effects a failure lays
/// (an attack rider's): a trait that guards against a condition reads them
pub fn check_guarding_then(
    engine_state: &mut EngineState,
    entity: Entity,
    dc: &D20CheckDC,
    action: Option<&ActionId>,
    guards: &[EffectId],
    then: impl Fn(&mut EngineState, &D20CheckResult, &D20CheckDC) + Send + Sync + 'static,
) {
    let event = check_guarding(engine_state, entity, dc, action, guards);
    settle(engine_state, event, then);
}

/// Logs the check `event` and calls `then` with its result and DC once it is settled
pub fn settle(
    engine_state: &mut EngineState,
    event: Event,
    then: impl Fn(&mut EngineState, &D20CheckResult, &D20CheckDC) + Send + Sync + 'static,
) {
    engine_state.process_event_with_response_callback(
        event,
        EventCallback::new(move |engine_state, event, _| {
            if let EventKind::D20CheckResolved { result, dc, .. } = &event.kind {
                then(engine_state, result, dc);
            }
            CallbackResult::None
        }),
    );
}

#[must_use]
pub fn check_with_action(
    engine_state: &mut EngineState,
    entity: Entity,
    dc: &D20CheckDC,
    action: Option<&ActionId>,
) -> Event {
    check_guarding(engine_state, entity, dc, action, &[])
}

/// [`check_with_action`] for a saving throw against `guards` besides the
/// effects `action` lays (a repeat save against the effect it would end)
#[must_use]
pub fn check_guarding(
    engine_state: &mut EngineState,
    entity: Entity,
    dc: &D20CheckDC,
    action: Option<&ActionId>,
    guards: &[EffectId],
) -> Event {
    let terms = CheckTerms {
        guards,
        ..CheckTerms::default()
    };
    check_on(engine_state, entity, dc, action, terms)
}

/// [`check_with_action`] on `terms`
#[must_use]
pub fn check_on(
    engine_state: &mut EngineState,
    entity: Entity,
    dc: &D20CheckDC,
    action: Option<&ActionId>,
    terms: CheckTerms,
) -> Event {
    Event::new(EventKind::D20CheckPerformed {
        actor: EntityIdentifier::from_world(&engine_state.world, entity),
        result: check_no_event_on(engine_state, entity, dc, action, terms),
        dc: dc.clone(),
    })
}

/// Why a creature can't spend its action on a check now
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckActionError {
    /// An action is taken on the creature's own turn
    NotItsTurn { current_entity: Entity },
    /// Its action is spent, or a condition takes its actions away
    NoAction,
    /// Something else holds the action: what compels the creature, or the attack it drew a
    /// weapon for
    Refused(String),
}

/// Spends `entity`'s action on a check it is about to make: what the SRD 5.2.1 calls Influence,
/// Search and Study, which cost an action and ask for an ability check, and a tool's use in a
/// fight. In a fight it is the creature's turn and its action that are needed; out of one there
/// is no turn to count, so nothing is spent. One Incapacitated, dying or dead takes no action in
/// either. A refusal changes nothing.
pub fn spend_action_on_check(
    engine_state: &mut EngineState,
    entity: Entity,
) -> Result<(), CheckActionError> {
    if systems::actions::is_incapacitated(engine_state, entity)
        || !systems::health::is_alive(&engine_state.world, entity)
    {
        return Err(CheckActionError::NoAction);
    }
    let Some(encounter) = engine_state.encounter_for_entity(entity) else {
        return Ok(());
    };
    let current_entity = encounter.current_entity();
    if current_entity != entity {
        return Err(CheckActionError::NotItsTurn { current_entity });
    }
    if let Some(reason) = systems::compelled::refuses_check(engine_state, entity) {
        return Err(CheckActionError::Refused(reason));
    }
    if systems::weapon_change::is_promised(&engine_state.world, entity) {
        return Err(CheckActionError::Refused(
            "the Action is taken by the attack a weapon was drawn, stowed or imbued for"
                .to_string(),
        ));
    }
    let action = ResourceAmountMap::from_iter([(
        ResourceId::new("nat20_core", "resource.action"),
        ResourceAmount::Flat(1),
    )]);
    systems::resources::can_afford(&engine_state.world, entity, &action)
        .map_err(|_| CheckActionError::NoAction)?;
    systems::resources::spend(&mut engine_state.world, entity, &action)
        .map_err(|_| CheckActionError::NoAction)
}

/// `entity`'s check against `dc` on `terms`, made with its action
/// ([`spend_action_on_check`]), which is spent whatever the check comes to. A refusal rolls
/// nothing.
pub fn check_as_action(
    engine_state: &mut EngineState,
    entity: Entity,
    dc: &D20CheckDC,
    terms: CheckTerms,
) -> Result<Event, CheckActionError> {
    spend_action_on_check(engine_state, entity)?;
    Ok(check_on(engine_state, entity, dc, None, terms))
}

pub fn preview_attack_roll(
    engine_state: &EngineState,
    attacker: Entity,
    target: Entity,
    check: &mut D20Check,
) {
    check.set_target(target);
    // An attack on the web holding `target` is made against the web, not the
    // creature: the creature's own defences and conditions (Restrained's
    // Advantage, its sight of the attacker) don't count, the attacker's own do
    let at_web = check
        .action()
        .is_some_and(crate::components::effects::web::attacks_web);
    if at_web {
        systems::vision::apply_to_attack_on_object(engine_state, attacker, target, check);
        systems::grapple::apply_to_attack(engine_state, attacker, None, check);
    } else {
        systems::effects::effects(&engine_state.world, target).on_attacked(
            engine_state,
            target,
            attacker,
            check,
        );
        systems::vision::apply_to_attack(engine_state, attacker, target, check);
        systems::grapple::apply_to_attack(engine_state, attacker, Some(target), check);
    }
    systems::frightened::apply_to_attack(engine_state, attacker, check);

    check.apply_pre_roll_hooks(engine_state, attacker);
}

#[must_use]
pub fn check_attack(
    engine_state: &mut EngineState,
    attacker: Entity,
    target: Entity,
    source: AttackSource,
    mut check: D20Check,
) -> Event {
    preview_attack_roll(engine_state, attacker, target, &mut check);

    let mut result = check.roll();
    systems::effects::effects(&engine_state.world, attacker).post_d20_check(
        engine_state,
        attacker,
        &mut result,
    );

    let armor_class = systems::loadout::armor_class(engine_state, target);
    systems::metamagic::seek(
        engine_state,
        attacker,
        &mut result,
        crate::components::modifier::FlatModifiable::total(&armor_class),
    );

    Event::new(EventKind::D20CheckPerformed {
        actor: EntityIdentifier::from_world(&engine_state.world, attacker),
        result,
        dc: D20CheckDC::AttackRoll {
            target: EntityIdentifier::from_world(&engine_state.world, target),
            source,
            armor_class,
        },
    })
}
