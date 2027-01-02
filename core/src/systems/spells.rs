use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use hecs::{Entity, World};
use tracing::{debug, error};

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::{
            action::{ActionContext, ActionSpellContext, AttackRollProvider},
            targeting::{TargetingContext, TargetingKind},
        },
        class::{
            ClassAndSubclass, SpellAccessModel, SpellReplacementModel, SpellcastingProgression,
            SpellcastingRules,
        },
        effects::{effect::EffectLifetime, effect_manager::EffectManager},
        id::{ClassId, EffectId, EntityIdentifier, FeatId, ResourceId, SpellId},
        level::CharacterLevels,
        level_up::LevelUpPrompt,
        modifier::{Modifiable, ModifierSource},
        resource::{
            ResourceAmount, ResourceBudgetKind, ResourceMap, ResourceMergeOperation,
            ResourceMergePolicy,
        },
        spells::{
            concentration::{ConcentrationError, ConcentrationInstance},
            spell::SpellFlag,
            spellbook::{
                ClassSpellcastingState, GrantedSpellSource, SpellSource, Spellbook, SpellbookError,
            },
            stat_block_spellcasting::StatBlockSpell,
        },
    },
    engine::{
        action_prompt::{ActionData, ActionExecutionInstanceId},
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    registry::registry::{ClassesRegistry, FeatsRegistry, SpellsRegistry},
    systems,
};

pub fn spellcaster_levels(world: &World, entity: Entity) -> u8 {
    let mut spellcaster_levels = 0;
    if let Ok(class_levels) = world.get::<&CharacterLevels>(entity) {
        for (class_id, level_progression) in class_levels.all_classes() {
            if let Some(class) = ClassesRegistry::get(class_id)
                && let Some(spellcasting_rules) =
                    class.spellcasting_rules(&level_progression.subclass().cloned())
            {
                let level = level_progression.level();

                spellcaster_levels += match spellcasting_rules.progression {
                    SpellcastingProgression::Full => level,
                    // "Half your levels (round up) in the Paladin and Ranger classes"
                    SpellcastingProgression::Half => level.div_ceil(2),
                    SpellcastingProgression::Third => level / 3,
                    SpellcastingProgression::None => 0,
                };
            }
        }
    }
    spellcaster_levels
}

pub static MAX_SPELL_LEVEL: u8 = 9;

static SPELL_SLOTS_PER_LEVEL: LazyLock<HashMap<u8, Vec<u8>>> = LazyLock::new(|| {
    HashMap::from([
        (0, vec![]),
        (1, vec![2]),
        (2, vec![3]),
        (3, vec![4, 2]),
        (4, vec![4, 3]),
        (5, vec![4, 3, 2]),
        (6, vec![4, 3, 3]),
        (7, vec![4, 3, 3, 1]),
        (8, vec![4, 3, 3, 2]),
        (9, vec![4, 3, 3, 3, 1]),
        (10, vec![4, 3, 3, 3, 2]),
        (11, vec![4, 3, 3, 3, 2, 1]),
        (12, vec![4, 3, 3, 3, 2, 1]),
        (13, vec![4, 3, 3, 3, 2, 1, 1]),
        (14, vec![4, 3, 3, 3, 2, 1, 1]),
        (15, vec![4, 3, 3, 3, 2, 1, 1, 1]),
        (16, vec![4, 3, 3, 3, 2, 1, 1, 1]),
        (17, vec![4, 3, 3, 3, 2, 1, 1, 1, 1]),
        (18, vec![4, 3, 3, 3, 2, 1, 1, 1, 1]),
        (19, vec![4, 3, 3, 3, 3, 2, 1, 1, 1]),
        (20, vec![4, 3, 3, 3, 3, 2, 2, 1, 1]),
    ])
});

pub fn add_spell(
    engine_state: &mut EngineState,
    entity: Entity,
    spell_id: &SpellId,
    source: &SpellSource,
) -> Result<(), SpellbookError> {
    if let Ok((spellbook, resources)) = engine_state
        .world
        .query_one_mut::<(&mut Spellbook, &ResourceMap)>(entity)
    {
        spellbook
            .add_spell(spell_id, source, resources)
            .inspect_err(|err| {
                error!(
                    "Failed to add spell {:?} to entity {:?} from source {:?}: {:?}",
                    spell_id, entity, source, err
                )
            })
    } else {
        Err(SpellbookError::NotFound)
    }
}

/// Writes a spell into the class's spellbook, without preparing it
pub fn write_spell(
    engine_state: &mut EngineState,
    entity: Entity,
    spell_id: &SpellId,
    class_and_subclass: &ClassAndSubclass,
) -> Result<(), SpellbookError> {
    let (spellbook, resources) = engine_state
        .world
        .query_one_mut::<(&mut Spellbook, &ResourceMap)>(entity)
        .map_err(|_| SpellbookError::NotFound)?;
    spellbook.try_learn_spell(class_and_subclass, spell_id, resources)
}

pub fn remove_spell(
    engine_state: &mut EngineState,
    entity: Entity,
    spell_id: &SpellId,
    source: &SpellSource,
) -> Result<(), SpellbookError> {
    systems::helpers::get_component_mut::<Spellbook>(&mut engine_state.world, entity)
        .remove_spell(spell_id, source)
        .inspect_err(|err| {
            error!(
                "Failed to remove spell {:?} from entity {:?} from source {:?}: {:?}",
                spell_id, entity, source, err
            )
        })
}

/// Gives the creature the spell slots of its level as a spellcaster
fn set_spell_slots(world: &mut World, entity: Entity, class: &ClassId) {
    let spellcaster_levels = spellcaster_levels(world, entity);
    let slots_per_level = SPELL_SLOTS_PER_LEVEL.get(&spellcaster_levels).unwrap();

    let resources = systems::helpers::get_component_mut::<ResourceMap>(world, entity);
    for (level, &num_slots) in slots_per_level.iter().enumerate() {
        let spellslot_level = level as u8 + 1;
        resources
            .add(
                // TODO: Don't hardcode this?
                ResourceId::new("nat20_core", "resource.spell_slot"),
                ResourceBudgetKind::from_amount(
                    &ResourceAmount::Tiered {
                        tier: spellslot_level,
                        amount: num_slots,
                    },
                    // TODO: What if it's the subclass which grants the spell slot?
                    ModifierSource::Class(class.clone()),
                ),
                &ResourceMergePolicy {
                    current_uses: ResourceMergeOperation::Skip,
                    max_uses: ResourceMergeOperation::Replace,
                },
            )
            .expect("Failed to add spell slot");
    }
}

/// How many more spells of each kind a level lets the creature choose
struct NewSpells {
    cantrips: usize,
    /// Levelled spells it learns or prepares
    spells: usize,
    /// Levelled spells it writes into its spellbook, if the class has one
    written: usize,
}

/// Raises how many of the class's spells the creature may know to those of the level, and returns
/// how many more that is
fn raise_spell_caps(
    spellbook: &mut Spellbook,
    class_and_subclass: &ClassAndSubclass,
    spellcasting_rules: &SpellcastingRules,
    level: u8,
) -> NewSpells {
    let max_cantrips = spellcasting_rules.cantrips_per_level[&level];
    let max_prepared = spellcasting_rules.prepared_spells_per_level[&level];
    let has_spellbook = spellcasting_rules.has_spellbook();
    let max_learned = match spellcasting_rules.access_model {
        SpellAccessModel::EntireClassList => 0,
        SpellAccessModel::Learned if has_spellbook => {
            systems::spellbook::size(class_and_subclass, spellcasting_rules, level)
        }
        SpellAccessModel::Learned => max_prepared,
    };

    if spellbook.class_state(class_and_subclass).is_none() {
        spellbook.insert_class_state(
            class_and_subclass.clone(),
            ClassSpellcastingState::new(0, 0, 0),
        );
    }
    let state = spellbook.class_state_mut(class_and_subclass).unwrap();
    let chosen = &state.selections;
    let learned = max_learned - chosen.learned_spells.max_size();
    let prepared = max_prepared - chosen.prepared_spells.max_size();
    let new = NewSpells {
        cantrips: max_cantrips - chosen.cantrips.max_size(),
        spells: match spellcasting_rules.access_model {
            SpellAccessModel::Learned if !has_spellbook => learned,
            _ => prepared,
        },
        written: if has_spellbook { learned } else { 0 },
    };
    state.set_caps(max_cantrips, max_learned, max_prepared);
    new
}

/// How many levelled spells and how many cantrips a creature that reaches `level` in the class
/// may swap ("Whenever you gain a Bard level, you can replace one spell on your list"): none at
/// level 1, where it has only just chosen them
fn swaps_at_a_level(rules: &SpellcastingRules, level: u8) -> (u8, u8) {
    let at_a_level = |model: Option<&SpellReplacementModel>| {
        u8::from(level > 1 && model == Some(&SpellReplacementModel::LevelUp))
    };
    (
        at_a_level(Some(&rules.spell_replacement_model)),
        at_a_level(rules.cantrip_replacement_model.as_ref()),
    )
}

/// How many levelled spells and how many cantrips a creature may swap after a Long Rest: any of
/// the spells it has prepared, or as many as the class says, and one cantrip (the Wizard:
/// "Whenever you finish a Long Rest, you can replace one of your cantrips")
fn swaps_after_a_long_rest(rules: &SpellcastingRules, prepared: usize) -> (u8, u8) {
    let at_a_rest = |model: Option<&SpellReplacementModel>, number: u8| {
        u8::from(model == Some(&SpellReplacementModel::LongRest)) * number
    };
    let spells = rules
        .spells_replaced_per_long_rest
        .unwrap_or(prepared as u8);
    (
        at_a_rest(Some(&rules.spell_replacement_model), spells),
        at_a_rest(rules.cantrip_replacement_model.as_ref(), 1),
    )
}

/// The changes of prepared spells a Long Rest just finished allows ("Changing Your Prepared
/// Spells"), one prompt for each class that has any to make, sorted by class id. Whether the
/// creature did finish one is the caller's to know
pub fn swaps_of_a_long_rest(world: &World, entity: Entity) -> Vec<LevelUpPrompt> {
    let levels = systems::helpers::get_component::<CharacterLevels>(world, entity);
    let spellbook = systems::helpers::get_component::<Spellbook>(world, entity);
    // The classes come from a hash map: a swap is made for the first prompt that has it, so the
    // order must not change between two replays
    let mut classes: Vec<_> = levels.all_classes().iter().collect();
    classes.sort_by_key(|(class, _)| *class);
    classes
        .into_iter()
        .filter_map(|(class, progression)| {
            let class = ClassAndSubclass {
                class: class.clone(),
                subclass: progression.subclass().cloned(),
            };
            let rules = ClassesRegistry::get(&class.class)?.spellcasting_rules(&class.subclass)?;
            let prepared = &spellbook.class_state(&class)?.selections.prepared_spells;
            let (spells, cantrips) = swaps_after_a_long_rest(rules, prepared.len());
            let prompt = LevelUpPrompt::spell_replacement(world, entity, &class, spells, cantrips);
            let can_change = matches!(
                &prompt,
                LevelUpPrompt::ReplaceSpells { spells, options, .. }
                    if !spells.is_empty() && !options.is_empty()
            );
            can_change.then_some(prompt)
        })
        .collect()
}

/// What a swap can give up and what it can take: the levelled spells (when `replacements` allows
/// one) and the cantrips (when `cantrips` does) the creature chose for the class, and those of the
/// class's list it has slots for and neither chose nor always has prepared. A class with a
/// spellbook gives up what it has prepared and takes from the book. Both sorted by id
pub fn spell_swaps(
    world: &World,
    entity: Entity,
    class_and_subclass: &ClassAndSubclass,
    replacements: u8,
    cantrips: u8,
) -> (Vec<SpellId>, Vec<SpellId>) {
    let spellbook = systems::helpers::get_component::<Spellbook>(world, entity);
    let resources = systems::helpers::get_component::<ResourceMap>(world, entity);
    let Some(rules) = ClassesRegistry::get(&class_and_subclass.class)
        .and_then(|class| class.spellcasting_rules(&class_and_subclass.subclass))
    else {
        return (Vec::new(), Vec::new());
    };
    let Some(state) = spellbook.class_state(class_and_subclass) else {
        return (Vec::new(), Vec::new());
    };
    let chosen = &state.selections;
    let levelled = match rules.access_model {
        _ if rules.has_spellbook() => &chosen.prepared_spells,
        SpellAccessModel::Learned => &chosen.learned_spells,
        SpellAccessModel::EntireClassList => &chosen.prepared_spells,
    };
    let may_change = |id: &&SpellId| {
        SpellsRegistry::get(*id).is_some_and(|spell| {
            let of_its_kind = if spell.is_cantrip() {
                cantrips
            } else {
                replacements
            };
            of_its_kind > 0
        })
    };
    let highest = Spellbook::max_spell_level(&rules.spellcasting_resource, &resources);
    let within_reach =
        |id: &&SpellId| SpellsRegistry::get(*id).is_some_and(|s| s.base_level() <= highest);

    let mut spells: Vec<SpellId> = chosen
        .cantrips
        .iter()
        .chain(levelled.iter())
        .filter(may_change)
        .cloned()
        .collect();
    let mut options: Vec<SpellId> = rules
        .spell_list
        .iter()
        .filter(|id| {
            !chosen.cantrips.contains(id)
                && !levelled.contains(id)
                && !chosen.always_prepared.contains(*id)
        })
        .filter(may_change)
        .filter(within_reach)
        .filter(|id| {
            let cantrip = SpellsRegistry::get(*id).is_some_and(|spell| spell.is_cantrip());
            cantrip || !rules.has_spellbook() || chosen.learned_spells.contains(id)
        })
        .cloned()
        .collect();
    spells.sort_by_key(ToString::to_string);
    options.sort_by_key(ToString::to_string);
    (spells, options)
}

/// What a swap of a feat's spell can give up and what it can take: the spells the creature holds
/// from the feat, and those the feat offers which it can't cast already. Both sorted by id
pub fn feat_spell_swaps(
    world: &World,
    entity: Entity,
    feat_id: &FeatId,
) -> (Vec<SpellId>, Vec<SpellId>) {
    let spellbook = systems::helpers::get_component::<Spellbook>(world, entity);
    let resources = systems::helpers::get_component::<ResourceMap>(world, entity);
    let source = GrantedSpellSource::Feat(feat_id.clone());
    let (Some(held), Some(feat)) = (
        spellbook.granted_spell_set(&source),
        FeatsRegistry::get(feat_id),
    ) else {
        return (Vec::new(), Vec::new());
    };
    let castable: HashSet<SpellId> = spellbook
        .all_castable_spells(&resources)
        .into_iter()
        .map(|(spell, _)| spell)
        .collect();
    let mut spells: Vec<SpellId> = held.spells.keys().cloned().collect();
    let mut options: Vec<SpellId> = feat
        .offered_spells()
        .filter(|spell| !castable.contains(*spell))
        .cloned()
        .collect();
    spells.sort_by_key(ToString::to_string);
    options.sort_by_key(ToString::to_string);
    (spells, options)
}

pub fn update_spellbook(
    world: &mut World,
    entity: Entity,
    class_and_subclass: ClassAndSubclass,
    level: u8,
) -> Vec<LevelUpPrompt> {
    let mut prompts = Vec::new();

    set_spell_slots(world, entity, &class_and_subclass.class);

    let Some(spellcasting_rules) = ClassesRegistry::get(&class_and_subclass.class)
        .unwrap()
        .spellcasting_rules(&class_and_subclass.subclass)
    else {
        return prompts;
    };
    let new = raise_spell_caps(
        systems::helpers::get_component_mut::<Spellbook>(world, entity),
        &class_and_subclass,
        spellcasting_rules,
        level,
    );

    let choose = |cantrips: bool, number: usize| {
        LevelUpPrompt::spells(world, entity, &class_and_subclass, cantrips, number as u8)
    };
    if new.cantrips > 0 {
        prompts.push(choose(true, new.cantrips));
    }
    if new.written > 0 {
        // What to prepare is asked once these are in the book (`systems::spellbook`)
        prompts.push(systems::spellbook::write_prompt(
            world,
            entity,
            &class_and_subclass,
            new.written as u8,
        ));
    } else if new.spells > 0 {
        prompts.push(choose(false, new.spells));
    }
    let swaps = swaps_at_a_level(spellcasting_rules, level);
    if swaps != (0, 0) {
        prompts.push(LevelUpPrompt::spell_replacement(
            world,
            entity,
            &class_and_subclass,
            swaps.0,
            swaps.1,
        ));
    }
    prompts
}

pub fn can_concentrate(world: &World, entity: Entity) -> Result<(), ConcentrationError> {
    let spellbook = systems::helpers::get_component::<Spellbook>(world, entity);
    spellbook.concentration_tracker().can_concentrate()
}

pub fn add_concentration_instance(
    engine_state: &mut EngineState,
    caster: Entity,
    instance: ConcentrationInstance,
    action_instance: &ActionExecutionInstanceId,
) {
    debug!(
        "Adding concentration instance for entity {:?}: {:?} ({:?})",
        caster, instance, action_instance
    );

    let current_action = {
        let spellbook =
            systems::helpers::get_component_mut::<Spellbook>(&mut engine_state.world, caster);
        let tracker = spellbook.concentration_tracker_mut();
        tracker.action_instance().cloned()
    };

    if let Some(existing_action_instance) = current_action
        && existing_action_instance != *action_instance
    {
        debug!(
            "Existing concentration instance: {:?}. New instance: {:?}. Breaking concentration.",
            existing_action_instance, action_instance
        );
        break_concentration(engine_state, caster);
    }

    {
        let spellbook =
            systems::helpers::get_component_mut::<Spellbook>(&mut engine_state.world, caster);
        spellbook
            .concentration_tracker_mut()
            .add_instance(instance, action_instance);
    }
}

pub fn break_concentration(engine_state: &mut EngineState, target: Entity) {
    let instances_to_break: Vec<ConcentrationInstance> = {
        let spellbook =
            systems::helpers::get_component_mut::<Spellbook>(&mut engine_state.world, target);
        spellbook.concentration_tracker_mut().take_instances()
    };

    if instances_to_break.is_empty() {
        return;
    }

    debug!("Breaking concentration for entity {:?}", target);

    // Extended Spell's Advantage keeps only the Concentration that ends here
    systems::metamagic::concentration_ended(engine_state, target);

    engine_state.process_event(Event::new(EventKind::LostConcentration {
        entity: EntityIdentifier::from_world(&engine_state.world, target),
        instances: instances_to_break.clone(),
    }));

    for instance in &instances_to_break {
        instance.break_concentration(engine_state);
    }
}

/// Drops `target` from the concentration of whoever applied effects to it, for when
/// those effects are gone without the concentration breaking (the target died or
/// was despawned)
pub fn release_concentration_on(
    world: &mut World,
    target: Entity,
    appliers: impl IntoIterator<Item = Option<Entity>>,
) {
    for applier in appliers.into_iter().flatten() {
        if applier != target
            && let Ok(mut spellbook) = world.get::<&mut Spellbook>(applier)
        {
            spellbook
                .concentration_tracker_mut()
                .remove_instances_by_entity(target);
        }
    }
}

pub fn break_concentration_if_spell(engine_state: &mut EngineState, action: &ActionData) {
    let spell_id = action.action_id.clone().into();
    if let Some(spell) = SpellsRegistry::get(&spell_id)
        && spell.has_flag(SpellFlag::Concentration)
    {
        systems::spells::break_concentration(engine_state, action.actor.id());
    }
}

/// The ability the creature casts a spell it knows with, by the source it knows it from; the one
/// with the best modifier of several, none for a spell it doesn't know
pub fn known_spell_ability(world: &World, entity: Entity, spell: &SpellId) -> Option<Ability> {
    let resources = systems::helpers::get_component::<ResourceMap>(world, entity);
    let spellbook = systems::helpers::get_component::<Spellbook>(world, entity);
    let scores = systems::helpers::get_component::<AbilityScoreMap>(world, entity);
    spellbook
        .all_castable_spells(&resources)
        .iter()
        .filter(|(known, _)| known == spell)
        // An effect's own grant asks here for its ability
        .filter(|(_, source)| {
            !matches!(
                source,
                SpellSource::Granted {
                    source: GrantedSpellSource::Effect(_),
                    ..
                }
            )
        })
        .filter_map(|(_, source)| spellbook.casting_ability(world, entity, source))
        .max_by_key(|ability| (scores.ability_modifier(ability).total(), *ability))
}

/// The spell behind a step of it that an effect on `entity` grants (`source`), and who cast
/// it: `None` for any other source, and when the caster is gone
pub fn cast_behind(
    world: &World,
    entity: Entity,
    source: &SpellSource,
) -> Option<(Entity, ActionSpellContext)> {
    let SpellSource::Granted {
        source: GrantedSpellSource::Effect(effect),
        ..
    } = source
    else {
        return None;
    };
    let manager = world.get::<&EffectManager>(entity).ok()?;
    manager
        .values()
        .filter(|instance| instance.effect_id == *effect)
        .find_map(|instance| Some((instance.applier(world)?, instance.spell.clone()?)))
        // A step of a step would look for itself
        .filter(|(caster, spell)| *caster != entity || spell.source != *source)
}

/// The level of the spell that laid `effect` on the creature, and the bonus to hit whoever cast it
/// has with it: "Bonus equals your spell attack modifier". `None` once the caster is gone
pub fn attack_behind(world: &World, entity: Entity, effect: &EffectId) -> Option<(u8, i32)> {
    let (caster, spell) = world
        .get::<&EffectManager>(entity)
        .ok()?
        .values()
        .filter(|instance| instance.effect_id == *effect)
        .find_map(|instance| Some((instance.applier(world)?, instance.spell.clone()?)))?;
    let level = spell.level;
    let cast = ActionContext {
        spell: Some(spell),
        ..ActionContext::empty()
    };
    let (_, check) = systems::helpers::get_component::<Spellbook>(world, caster)
        .attack_roll(world, caster, entity, &cast);
    let proficiency_bonus =
        systems::helpers::level(world, caster).map_or(0, |level| level.proficiency_bonus());
    let proficiency = check
        .proficiency()
        .map_or(0, |proficiency| proficiency.bonus(proficiency_bonus));
    Some((
        level,
        Modifiable::modifiers(&check).evaluate().total() + i32::from(proficiency),
    ))
}

/// The ability of the spell that laid `effect` on the creature, when it knows that spell
pub fn effect_spell_ability(world: &World, entity: Entity, effect: &EffectId) -> Option<Ability> {
    let source = world
        .get::<&EffectManager>(entity)
        .ok()?
        .values()
        .find(|instance| instance.effect_id == *effect)
        .map(|instance| instance.source.clone())?;
    let ModifierSource::Action(action) = source else {
        return None;
    };
    known_spell_ability(world, entity, &SpellId::from(&action))
}

/// What the caster's stat block says of the spell it casts in `context`; `None` for any other cast
fn stat_block_entry(
    world: &World,
    caster: Entity,
    context: &ActionContext,
) -> Option<StatBlockSpell> {
    let spell = context.spell.as_ref()?;
    world
        .get::<&Spellbook>(caster)
        .ok()?
        .stat_block_entry(&spell.id, &spell.source)
        .cloned()
}

/// "(self only)": the creature is the one target of its cast
pub fn stat_block_targeting(
    world: &World,
    caster: Entity,
    context: &ActionContext,
    targeting: &mut TargetingContext,
) {
    if stat_block_entry(world, caster, context).is_some_and(|entry| entry.self_only) {
        targeting.kind = TargetingKind::SelfTarget;
    }
}

/// "(24-hour duration)": how long what the cast lays lasts
pub fn stat_block_lifetime(
    world: &World,
    caster: Entity,
    context: Option<&ActionContext>,
    lifetime: &mut EffectLifetime,
) {
    let stated = context
        .and_then(|context| stat_block_entry(world, caster, context))
        .and_then(|entry| entry.duration);
    if let (
        Some(stated),
        EffectLifetime::TurnBoundary {
            duration,
            remaining,
            ..
        },
    ) = (stated, lifetime)
    {
        *duration = stated;
        *remaining = stated;
    }
}

/// "The spell ends early if the dryad casts the spell again": as the cast begins, whoever it is
/// aimed at and whether they make their save
pub fn end_stat_block_cast(engine_state: &mut EngineState, cast: &ActionData) {
    let caster = cast.actor.id();
    let ends = stat_block_entry(&engine_state.world, caster, &cast.context)
        .is_some_and(|entry| entry.ends_when_cast_again);
    if ends {
        let source = ModifierSource::Action(cast.action_id.clone());
        systems::effects::end_earlier_casts(engine_state, caster, &source, |_, _| true);
    }
}
