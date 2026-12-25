//! Metamagic (SRD 5.2.1, Sorcerer level 2): "you can alter spells to suit your needs ... You
//! gain two of the following Metamagic options of your choice ... You can use only one Metamagic
//! option on a spell when you cast it unless otherwise noted."
//!
//! An option is chosen before the cast: the Sorcerer's action
//! `action.sorcerer.metamagic.<option>` costs nothing and lays the effect
//! `effect.sorcerer.metamagic.<option>.next_spell` until the end of the turn (Transmuted Spell
//! names its damage type, `effect.sorcerer.metamagic.transmuted_spell.<type>`). While it lasts,
//! each spell it can change costs its Sorcery Points more, and Quickened Spell's casting time
//! becomes a Bonus Action. The next such spell cast takes it: the option is then spent, and
//! changes that cast. A spell it can't change costs nothing more, so a chosen option is never
//! paid for and lost.
//!
//! Careful and Heightened Spell name their creatures as they are chosen: the action targets them
//! and lays a mark on each (`effect.sorcerer.metamagic.careful_spell.protected`,
//! `effect.sorcerer.metamagic.heightened_spell.target`) until the end of the turn. Seeking Spell
//! is paid only when a spell attack misses and the d20 is rolled again.
//!
//! All ten SRD options are built. Subtle Spell has no rule in the engine, which casts no
//! component: the points are spent, and the Narrator tells a spell cast with no word or gesture.
//! Twinned Spell raises the spell's level for its targets only: no SRD spell of levels 0 to 2
//! that gains a target at a higher level changes anything else with it.

use hecs::{Entity, World};
use uom::si::length::foot;

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::{
            action::{
                Action, ActionCondition, ActionContext, ActionKind, ActionPayloadComponent,
                ActionPhaseSpec,
            },
            targeting::{TargetingContext, TargetingKind, TargetingRange},
        },
        d20::{AdvantageType, D20Check, D20CheckKind, D20CheckOutcome, D20CheckResult},
        damage::{DamageRoll, DamageRollResult, DamageType},
        dice::{DiceSet, DiceSetResult},
        effects::{
            effect::{EffectInstanceId, EffectLifetime, EffectLifetimeTemplate},
            effect_manager::EffectManager,
        },
        id::{ActionId, EffectId, ResourceId, SpellId},
        modifier::{ModifierKindResult, ModifierSource},
        resource::{ResourceAmount, ResourceAmountMap},
        spells::{spell::SpellFlag, spellbook::Spellbook},
        time::TimeDuration,
    },
    engine::{
        action_prompt::{ActionData, ActionExecutionInstanceId},
        engine_state::EngineState,
    },
    registry::registry::{ActionVariantsRegistry, SpellsRegistry},
    systems,
};

/// A Metamagic option the engine builds
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metamagic {
    /// "You can reroll a number of the damage dice up to your Charisma modifier (minimum of
    /// one). You must use the new rolls." With any other option
    Empowered,
    /// "A spell with a duration of 1 minute or longer ... you can double its duration to a
    /// maximum duration of 24 hours. If the affected spell requires Concentration, you have
    /// Advantage on any saving throw you make to maintain that Concentration"
    Extended,
    /// "When you cast a spell that has a casting time of an action, you can spend 2 Sorcery
    /// Points to change the casting time to a Bonus Action for this casting. You can't modify a
    /// spell this way if you've already cast a level 1+ spell on the current turn, nor can you
    /// cast a level 1+ spell on this turn after modifying a spell this way."
    Quickened,
    /// "You can cast it without any Somatic, Verbal, or Material components"
    Subtle,
    /// "When you cast a spell that deals a type of damage from the following list, you can spend
    /// 1 Sorcery Point to change that damage type to one of the other listed types: Acid, Cold,
    /// Fire, Lightning, Poison, Thunder."
    Transmuted(DamageType),
    /// "When you cast a spell that forces other creatures to make a saving throw, you can
    /// protect some of those creatures ... Choose a number of those creatures up to your Charisma
    /// modifier (minimum of one). A chosen creature automatically succeeds on its saving throw,
    /// and it takes no damage if it would normally take half damage on a successful save."
    Careful,
    /// "When you cast a spell that has a range of at least 5 feet, you can spend 1 Sorcery Point
    /// to double the spell's range. Or when you cast a spell that has a range of Touch, you can
    /// spend 1 Sorcery Point to make the spell's range 30 feet."
    Distant,
    /// "When you cast a spell that forces a creature to make a saving throw, you can spend 2
    /// Sorcery Points to give one target of the spell Disadvantage on saves against the spell."
    Heightened,
    /// "If you make an attack roll for a spell and miss, you can spend 1 Sorcery Point to reroll
    /// the d20, and you must use the new roll. You can use Seeking Spell even if you've already
    /// used a different Metamagic option during the casting of the spell."
    Seeking,
    /// "When you cast a spell, such as Charm Person, that can be cast with a higher-level spell
    /// slot to target an additional creature, you can spend 1 Sorcery Point to increase the
    /// spell's effective level by 1."
    Twinned,
}

/// The damage types Transmuted Spell changes between
pub const TRANSMUTED_TYPES: [DamageType; 6] = [
    DamageType::Acid,
    DamageType::Cold,
    DamageType::Fire,
    DamageType::Lightning,
    DamageType::Poison,
    DamageType::Thunder,
];

const PREFIX: &str = "effect.sorcerer.metamagic.";
const ACTION_PREFIX: &str = "action.sorcerer.metamagic.";

/// The Sorcerer's points
pub fn sorcery_points() -> ResourceId {
    ResourceId::new("nat20_core", "resource.sorcerer.sorcery_points")
}

fn action_resource() -> ResourceId {
    ResourceId::new("nat20_core", "resource.action")
}

fn bonus_action_resource() -> ResourceId {
    ResourceId::new("nat20_core", "resource.bonus_action")
}

/// Extended Spell's Advantage on the saving throws that keep its Concentration
pub fn extended_concentration() -> EffectId {
    EffectId::new(
        "nat20_core",
        "effect.sorcerer.metamagic.extended_spell.concentration",
    )
}

/// The once-a-turn keys: a level 1+ spell cast, and a Quickened Spell cast, this turn
const LEVELED_SPELL: &str = "metamagic.leveled_spell";
const QUICKENED_SPELL: &str = "metamagic.quickened_spell";

/// Touch, in feet: the engine writes it as a range of 5 feet
const TOUCH_FEET: f32 = 5.0;
/// "make the spell's range 30 feet"
const DISTANT_TOUCH_FEET: f32 = 30.0;

/// "A spell with a duration of 1 minute or longer"
const EXTENDED_FROM: f32 = 60.0;
/// "to a maximum duration of 24 hours"
const EXTENDED_UP_TO: f32 = 24.0 * 3600.0;

impl Metamagic {
    fn word(&self) -> &'static str {
        match self {
            Metamagic::Empowered => "empowered_spell",
            Metamagic::Extended => "extended_spell",
            Metamagic::Quickened => "quickened_spell",
            Metamagic::Subtle => "subtle_spell",
            Metamagic::Transmuted(_) => "transmuted_spell",
            Metamagic::Careful => "careful_spell",
            Metamagic::Distant => "distant_spell",
            Metamagic::Heightened => "heightened_spell",
            Metamagic::Seeking => "seeking_spell",
            Metamagic::Twinned => "twinned_spell",
        }
    }

    /// The effect that holds the option until the next spell it can change
    pub fn effect(&self) -> EffectId {
        match self {
            Metamagic::Transmuted(damage_type) => EffectId::new(
                "nat20_core",
                format!(
                    "{PREFIX}transmuted_spell.{}",
                    damage_type.to_string().to_lowercase()
                ),
            ),
            other => EffectId::new("nat20_core", format!("{PREFIX}{}.next_spell", other.word())),
        }
    }

    /// The option itself, as the Sorcerer knows it: the source of what it does to a roll
    pub fn feature(&self) -> EffectId {
        EffectId::new("nat20_core", format!("{PREFIX}{}", self.word()))
    }

    /// Sorcery Points
    pub fn cost(&self) -> u8 {
        match self {
            Metamagic::Quickened | Metamagic::Heightened => 2,
            _ => 1,
        }
    }

    /// "unless otherwise noted": Empowered and Seeking Spell go with any other option
    fn joins_another(&self) -> bool {
        matches!(self, Metamagic::Empowered | Metamagic::Seeking)
    }

    /// Paid as the spell is cast; Seeking Spell only when the attack misses
    fn paid_at_cast(&self) -> bool {
        !matches!(self, Metamagic::Seeking)
    }

    /// The mark the option's action lays on the creatures it names
    fn mark(&self) -> Option<EffectId> {
        let mark = match self {
            Metamagic::Careful => "careful_spell.protected",
            Metamagic::Heightened => "heightened_spell.target",
            _ => return None,
        };
        Some(EffectId::new("nat20_core", format!("{PREFIX}{mark}")))
    }

    fn from_effect(effect_id: &EffectId) -> Option<Metamagic> {
        let rest = effect_id.id().strip_prefix(PREFIX)?;
        let option = match rest {
            "empowered_spell.next_spell" => Metamagic::Empowered,
            "extended_spell.next_spell" => Metamagic::Extended,
            "quickened_spell.next_spell" => Metamagic::Quickened,
            "subtle_spell.next_spell" => Metamagic::Subtle,
            "careful_spell.next_spell" => Metamagic::Careful,
            "distant_spell.next_spell" => Metamagic::Distant,
            "heightened_spell.next_spell" => Metamagic::Heightened,
            "seeking_spell.next_spell" => Metamagic::Seeking,
            "twinned_spell.next_spell" => Metamagic::Twinned,
            _ => {
                let damage_type = rest.strip_prefix("transmuted_spell.")?;
                Metamagic::Transmuted(
                    *TRANSMUTED_TYPES
                        .iter()
                        .find(|t| t.to_string().to_lowercase() == damage_type)?,
                )
            }
        };
        Some(option)
    }

    /// The option an action chooses, `None` for any other action. Transmuted Spell's damage
    /// type is its variant's, Fire when none is chosen yet
    fn from_action(action_id: &ActionId) -> Option<Metamagic> {
        let option = match action_id.id().strip_prefix(ACTION_PREFIX)? {
            "empowered_spell" => Metamagic::Empowered,
            "extended_spell" => Metamagic::Extended,
            "quickened_spell" => Metamagic::Quickened,
            "subtle_spell" => Metamagic::Subtle,
            "transmuted_spell" => Metamagic::Transmuted(DamageType::Fire),
            "careful_spell" => Metamagic::Careful,
            "distant_spell" => Metamagic::Distant,
            "heightened_spell" => Metamagic::Heightened,
            "seeking_spell" => Metamagic::Seeking,
            "twinned_spell" => Metamagic::Twinned,
            _ => return None,
        };
        Some(option)
    }

    fn same_option(&self, other: &Metamagic) -> bool {
        self.word() == other.word()
    }
}

/// The options a creature has chosen for its next spell
pub fn chosen(engine_state: &EngineState, entity: Entity) -> Vec<Metamagic> {
    chosen_in(&engine_state.world, entity)
}

fn chosen_in(world: &World, entity: Entity) -> Vec<Metamagic> {
    systems::effects::effects(world, entity)
        .iter()
        .filter_map(|(_, instance)| Metamagic::from_effect(&instance.effect_id))
        .collect()
}

/// The cast an option changes, from its start until its action is over
pub struct MetamagicCast {
    pub instance: ActionExecutionInstanceId,
    pub spell: SpellId,
    pub options: Vec<Metamagic>,
}

fn cast(engine_state: &EngineState, entity: Entity) -> Option<hecs::Ref<'_, MetamagicCast>> {
    engine_state.world.get::<&MetamagicCast>(entity).ok()
}

/// The creatures a Heightened Spell was cast against keep its Disadvantage on their saves
/// against what it laid on them (a repeat save at the end of a turn), while it lasts
pub struct HeightenedAgainst(pub Vec<EffectInstanceId>);

/// Every phase of an action, its variants' too
fn every_phase(action: &Action) -> Vec<&ActionPhaseSpec> {
    let mut phases = action.kind().phases(None);
    let shared = phases.len();
    if let ActionKind::Variant { variants, .. } = action.kind() {
        for variant in variants {
            if ActionVariantsRegistry::get(variant).is_some() {
                phases.extend(action.kind().phases(Some(variant)).into_iter().skip(shared));
            }
        }
    }
    phases
}

/// The damage types the spell deals, by what its damage rolls would be for this caster
fn damage_types(
    world: &World,
    entity: Entity,
    action: &Action,
    context: &ActionContext,
) -> Vec<DamageType> {
    let mut types = Vec::new();
    for phase in every_phase(action) {
        for component in phase.payload.components() {
            if let ActionPayloadComponent::Damage { damage, .. } = component {
                for part in damage(world, entity, context).components {
                    if !types.contains(&part.damage_type) {
                        types.push(part.damage_type);
                    }
                }
            }
        }
    }
    types
}

/// The spell lays an effect that lasts 1 minute or longer
fn lasts_a_minute(action: &Action) -> bool {
    every_phase(action).iter().any(|phase| {
        phase.payload.components().iter().any(|component| {
            matches!(
                component,
                ActionPayloadComponent::Effect(template)
                    if matches!(
                        &template.lifetime,
                        EffectLifetimeTemplate::TurnBoundary { duration, .. }
                            if duration.as_seconds() >= EXTENDED_FROM
                    )
            )
        })
    })
}

/// The spell's phases have a condition of this kind
fn has_condition(action: &Action, saving_throw: bool) -> bool {
    every_phase(action)
        .iter()
        .any(|phase| match phase.condition {
            ActionCondition::SavingThrow(_) => saving_throw,
            ActionCondition::AttackRoll(_) => !saving_throw,
            _ => false,
        })
}

/// "a range of at least 5 feet", Touch among them
fn has_range(targeting: &TargetingContext) -> bool {
    targeting.kind.check_range() && targeting.range.max().get::<foot>() >= TOUCH_FEET - 0.01
}

/// The spell's targeting with its level raised by one
fn raised(
    world: &World,
    entity: Entity,
    action: &Action,
    context: &ActionContext,
) -> Option<TargetingContext> {
    let mut up = context.clone();
    let spell = up.spell.as_mut()?;
    if spell.level == 0 {
        return None;
    }
    spell.level += 1;
    Some(action.targeting()(world, entity, &up))
}

/// How many creatures the spell targets. Darts and rays that may strike one creature twice
/// (Magic Missile, Scorching Ray) are no "additional creature"
fn max_targets(targeting: &TargetingContext) -> Option<usize> {
    match targeting.kind {
        TargetingKind::Multiple {
            max_targets,
            allow_duplicates: false,
        } => Some(max_targets),
        TargetingKind::Single => Some(1),
        _ => None,
    }
}

/// Whether the option can change this cast of a spell
fn changes(world: &World, entity: Entity, option: &Metamagic, context: &ActionContext) -> bool {
    let Some(spell) = context
        .spell
        .as_ref()
        .and_then(|spell| SpellsRegistry::get(&spell.id))
    else {
        return false;
    };
    let action = spell.action();
    match option {
        Metamagic::Empowered => !damage_types(world, entity, action, context).is_empty(),
        Metamagic::Extended => lasts_a_minute(action),
        // "a casting time of an action": the spell's own cost, before any option changed it
        Metamagic::Quickened => action.resource_cost().contains_key(&action_resource()),
        Metamagic::Subtle => true,
        Metamagic::Transmuted(to) => damage_types(world, entity, action, context)
            .iter()
            .any(|t| TRANSMUTED_TYPES.contains(t) && t != to),
        Metamagic::Careful | Metamagic::Heightened => has_condition(action, true),
        Metamagic::Seeking => has_condition(action, false),
        Metamagic::Distant => has_range(&action.targeting()(world, entity, context)),
        Metamagic::Twinned => {
            let now = max_targets(&action.targeting()(world, entity, context));
            let up = raised(world, entity, action, context)
                .as_ref()
                .and_then(max_targets);
            matches!((now, up), (Some(now), Some(up)) if up > now)
        }
    }
}

/// Whether the option changes this cast: bound to it once it began, chosen for it before
fn applies(world: &World, entity: Entity, option: &Metamagic, context: &ActionContext) -> bool {
    let Some(spell) = &context.spell else {
        return false;
    };
    if let Ok(cast) = world.get::<&MetamagicCast>(entity)
        && cast.spell == spell.id
    {
        return cast.options.contains(option);
    }
    chosen_in(world, entity).contains(option) && changes(world, entity, option, context)
}

/// Twinned Spell's targets and Distant Spell's range, wherever a spell's targeting is read
/// (`systems::actions::targeting_context`)
pub fn targeting(
    world: &World,
    entity: Entity,
    action: &Action,
    context: &ActionContext,
    targeting: &mut TargetingContext,
) {
    if context.spell.is_none() {
        return;
    }
    if applies(world, entity, &Metamagic::Twinned, context)
        && let Some(up) = raised(world, entity, action, context)
    {
        targeting.kind = up.kind;
    }
    if applies(world, entity, &Metamagic::Distant, context) && has_range(targeting) {
        targeting.range = if targeting.range.max().get::<foot>() < TOUCH_FEET + 0.01 {
            TargetingRange::new::<foot>(DISTANT_TOUCH_FEET)
        } else {
            targeting.range.times(2)
        };
    }
}

/// What a chosen option adds to a spell's cost: its Sorcery Points, and Quickened Spell's Bonus
/// Action in place of the Action. Called with every action's cost (`systems::actions`)
pub fn resource_cost(
    engine_state: &EngineState,
    entity: Entity,
    context: &ActionContext,
    cost: &mut ResourceAmountMap,
) {
    if context.spell.is_none() {
        return;
    }
    let options = chosen(engine_state, entity);
    if options.is_empty() {
        return;
    }
    let mut points = 0;
    for option in &options {
        if !option.paid_at_cast() || !changes(&engine_state.world, entity, option, context) {
            continue;
        }
        points += option.cost();
        if *option == Metamagic::Quickened {
            cost.replace_resource(
                &action_resource(),
                &bonus_action_resource(),
                &ResourceAmount::Flat(1),
            );
        }
    }
    if points == 0 {
        return;
    }
    let total = match cost.get(&sorcery_points()) {
        Some(ResourceAmount::Flat(spent)) => spent + points,
        _ => points,
    };
    cost.insert(sorcery_points(), ResourceAmount::Flat(total));
}

/// Why a Metamagic action, or a spell, can't be used now: an option already chosen for the next
/// spell, too few Sorcery Points for all that is chosen, and Quickened Spell's rule on level 1+
/// spells in the same turn
pub fn usability(
    engine_state: &EngineState,
    entity: Entity,
    action_id: &ActionId,
    context: &ActionContext,
) -> Option<String> {
    if let Some(spell) = &context.spell
        && spell.level > 0
        && engine_state.used_this_turn(entity, QUICKENED_SPELL)
    {
        return Some("You cast a Quickened Spell this turn: no level 1+ spell after it".into());
    }

    let option = Metamagic::from_action(action_id)?;
    let options = chosen(engine_state, entity);
    if options.iter().any(|chosen| chosen.same_option(&option)) {
        return Some("Already chosen for your next spell".into());
    }
    if !option.joins_another() && options.iter().any(|chosen| !chosen.joins_another()) {
        return Some("You have chosen another option for your next spell".into());
    }
    let points: u8 = options.iter().map(Metamagic::cost).sum::<u8>() + option.cost();
    let mut cost = ResourceAmountMap::new();
    cost.insert(sorcery_points(), ResourceAmount::Flat(points));
    if systems::resources::can_afford(&engine_state.world, entity, &cost).is_err() {
        return Some("Not enough Sorcery Points".into());
    }
    if option == Metamagic::Quickened && engine_state.used_this_turn(entity, LEVELED_SPELL) {
        return Some("You have cast a level 1+ spell this turn".into());
    }
    None
}

/// As a spell's action begins, its costs paid: the options that change it are spent, and bound
/// to this cast until its action is over
pub fn begin_cast(engine_state: &mut EngineState, action: &ActionData) {
    let actor = action.actor.id();
    let _ = engine_state.world.remove_one::<MetamagicCast>(actor);
    let Some(spell) = &action.context.spell else {
        return;
    };
    if spell.level > 0 {
        engine_state.use_once_per_turn(actor, LEVELED_SPELL);
    }
    // A new Concentration ends the old one's Advantage; Extended Spell gives it again
    if SpellsRegistry::get(&spell.id).is_some_and(|s| s.has_flag(SpellFlag::Concentration)) {
        systems::effects::remove_effects_by_id(engine_state, actor, &extended_concentration());
    }

    let options: Vec<Metamagic> = chosen(engine_state, actor)
        .into_iter()
        .filter(|option| changes(&engine_state.world, actor, option, &action.context))
        .collect();
    if options.is_empty() {
        return;
    }
    for option in &options {
        systems::effects::remove_effects_by_id(engine_state, actor, &option.effect());
        if *option == Metamagic::Quickened {
            engine_state.use_once_per_turn(actor, QUICKENED_SPELL);
        }
    }
    let _ = engine_state.world.insert_one(
        actor,
        MetamagicCast {
            instance: action.instance_id,
            spell: spell.id.clone(),
            options,
        },
    );
}

/// Once the spell's action is over: Extended Spell's Advantage on the saving throws that keep
/// its Concentration, while it lasts
pub fn after_action(engine_state: &mut EngineState, entity: Entity) {
    let Ok(cast) = engine_state.world.remove_one::<MetamagicCast>(entity) else {
        return;
    };
    if cast.options.contains(&Metamagic::Heightened) {
        heighten(engine_state, entity, &cast.spell);
    }
    // The creatures named for this cast are named for it alone
    for option in &cast.options {
        if let Some(mark) = option.mark() {
            for (target, id) in marked_by(engine_state, entity, &mark) {
                systems::effects::remove_effect(engine_state, target, &id);
            }
        }
    }
    let concentrating = systems::helpers::get_component::<Spellbook>(&engine_state.world, entity)
        .concentration_tracker()
        .is_concentrating();
    if cast.options.contains(&Metamagic::Extended)
        && concentrating
        && SpellsRegistry::get(&cast.spell).is_some_and(|s| s.has_flag(SpellFlag::Concentration))
    {
        systems::effects::add_permanent_effect(
            engine_state,
            entity,
            extended_concentration(),
            &ModifierSource::Effect(Metamagic::Extended.effect()),
            None,
        );
    }
}

/// The creatures `caster`'s option marked, with the instances of the marks
fn marked_by(
    engine_state: &EngineState,
    caster: Entity,
    mark: &EffectId,
) -> Vec<(Entity, EffectInstanceId)> {
    let mut marked = Vec::new();
    for (entity, effects) in engine_state
        .world
        .query::<(Entity, &EffectManager)>()
        .iter()
    {
        for (id, instance) in effects.iter() {
            if instance.effect_id == *mark && instance.applier(&engine_state.world) == Some(caster)
            {
                marked.push((entity, *id));
            }
        }
    }
    marked
}

/// Heightened Spell, once the cast is over: what the spell laid on each creature it named keeps
/// the Disadvantage on the saves against it
fn heighten(engine_state: &mut EngineState, caster: Entity, spell: &SpellId) {
    let Some(source) =
        SpellsRegistry::get(spell).map(|spell| ModifierSource::Action(spell.action().id().clone()))
    else {
        return;
    };
    let Some(mark) = Metamagic::Heightened.mark() else {
        return;
    };
    for (target, _) in marked_by(engine_state, caster, &mark) {
        let laid: Vec<EffectInstanceId> = systems::effects::effects(&engine_state.world, target)
            .iter()
            .filter(|(_, instance)| {
                instance.source == source && instance.applier(&engine_state.world) == Some(caster)
            })
            .map(|(id, _)| *id)
            .collect();
        if laid.is_empty() {
            continue;
        }
        if let Ok(mut against) = engine_state.world.get::<&mut HeightenedAgainst>(target) {
            against.0.extend(laid);
            continue;
        }
        let _ = engine_state
            .world
            .insert_one(target, HeightenedAgainst(laid));
    }
}

/// When Concentration ends, so does Extended Spell's Advantage
pub fn concentration_ended(engine_state: &mut EngineState, entity: Entity) {
    systems::effects::remove_effects_by_id(engine_state, entity, &extended_concentration());
}

fn bound<'a>(
    engine_state: &'a EngineState,
    action: &ActionData,
) -> Option<hecs::Ref<'a, MetamagicCast>> {
    cast(engine_state, action.actor.id()).filter(|cast| cast.instance == action.instance_id)
}

/// Transmuted Spell, before the damage is rolled: the listed types become the chosen one
pub fn pre_damage_roll(engine_state: &EngineState, roll: &mut DamageRoll, action: &ActionData) {
    let Some(cast) = bound(engine_state, action) else {
        return;
    };
    for option in &cast.options {
        if let Metamagic::Transmuted(to) = option {
            for component in roll.components.iter_mut() {
                if TRANSMUTED_TYPES.contains(&component.damage_type) {
                    component.damage_type = *to;
                }
            }
        }
    }
}

/// Empowered Spell, once the damage is rolled: the lowest dice under their average are rolled
/// again, up to the Charisma modifier (at least one), and the new rolls stand
pub fn post_damage_roll(
    engine_state: &EngineState,
    result: &mut DamageRollResult,
    action: &ActionData,
) {
    let Some(cast) = bound(engine_state, action) else {
        return;
    };
    if !cast.options.contains(&Metamagic::Empowered) {
        return;
    }
    let charisma =
        systems::helpers::get_component::<AbilityScoreMap>(&engine_state.world, action.actor.id())
            .ability_modifier(&Ability::Charisma)
            .total();
    let mut left = charisma.max(1) as usize;

    // Every die under its average, lowest first: (component, source, die)
    let mut low: Vec<(u32, usize, ModifierSource, usize)> = Vec::new();
    for (index, component) in result.components.iter_mut().enumerate() {
        for (source, kind) in component.result.iter_mut() {
            if let ModifierKindResult::Dice(dice) = kind {
                let size = dice.dice().die_size as u32;
                for (die, face) in dice.rolls().iter().enumerate() {
                    if *face * 2 < size + 1 {
                        low.push((*face, index, source.clone(), die));
                    }
                }
            }
        }
    }
    low.sort_by_key(|(face, ..)| *face);

    for (_, index, source, die) in low {
        if left == 0 {
            break;
        }
        let Some(component) = result.components.get_mut(index) else {
            continue;
        };
        for (component_source, kind) in component.result.iter_mut() {
            if *component_source != source {
                continue;
            }
            if let ModifierKindResult::Dice(dice) = kind {
                let set = dice.dice();
                let new = DiceSet::new(1, set.die_size).roll().total();
                let mut rolls = dice.rolls().to_vec();
                if let Some(face) = rolls.get_mut(die) {
                    *face = new;
                    *dice = DiceSetResult::new(set, rolls);
                    left -= 1;
                }
            }
        }
    }
    result.recalculate_total();
}

/// Extended Spell, as the spell lays an effect lasting 1 minute or longer: twice as long, up to
/// 24 hours
pub fn effect_lifetime(engine_state: &EngineState, applier: Entity, lifetime: &mut EffectLifetime) {
    let Some(cast) = cast(engine_state, applier) else {
        return;
    };
    if !cast.options.contains(&Metamagic::Extended) {
        return;
    }
    if let EffectLifetime::TurnBoundary {
        duration,
        remaining,
        ..
    } = lifetime
        && duration.as_seconds() >= EXTENDED_FROM
    {
        *duration = TimeDuration::from_seconds((duration.as_seconds() * 2.0).min(EXTENDED_UP_TO));
        *remaining = *duration;
    }
}

/// The creature that marked `entity` for an option it cast with this spell
fn marked_for(
    engine_state: &EngineState,
    entity: Entity,
    option: &Metamagic,
    spell: &SpellId,
) -> bool {
    let Some(mark) = option.mark() else {
        return false;
    };
    systems::effects::effects(&engine_state.world, entity)
        .iter()
        .filter(|(_, instance)| instance.effect_id == mark)
        .filter_map(|(_, instance)| instance.applier(&engine_state.world))
        .any(|caster| {
            cast(engine_state, caster)
                .is_some_and(|cast| cast.spell == *spell && cast.options.contains(option))
        })
}

/// Careful and Heightened Spell on a creature's saving throw against the spell: one it names
/// succeeds without a roll, or rolls with Disadvantage (`systems::d20`)
pub fn apply_to_save(engine_state: &EngineState, entity: Entity, check: &mut D20Check) {
    if !matches!(check.kind(), D20CheckKind::SavingThrow(_)) {
        return;
    }
    let Some(action) = check.action().cloned() else {
        return;
    };
    let spell: SpellId = action.into();
    if SpellsRegistry::get(&spell).is_none() {
        return;
    }
    if marked_for(engine_state, entity, &Metamagic::Careful, &spell) {
        check.set_forced_outcome(
            ModifierSource::Effect(Metamagic::Careful.feature()),
            D20CheckOutcome::Success,
        );
        return;
    }
    let heightened = marked_for(engine_state, entity, &Metamagic::Heightened, &spell)
        || engine_state
            .world
            .get::<&HeightenedAgainst>(entity)
            .is_ok_and(|against| {
                let effects = systems::effects::effects(&engine_state.world, entity);
                against.0.iter().any(|id| {
                    effects
                        .get(id)
                        .is_some_and(|instance| check.guards().contains(&instance.effect_id))
                })
            });
    if heightened {
        check.advantage_tracker_mut().add(
            AdvantageType::Disadvantage,
            ModifierSource::Effect(Metamagic::Heightened.feature()),
        );
    }
}

/// Careful Spell: a creature it names takes no damage where a successful save would halve it
/// (`components::actions::execution`)
pub fn careful_spares(engine_state: &EngineState, action: &ActionData, target: Entity) -> bool {
    let Some(cast) = bound(engine_state, action) else {
        return false;
    };
    cast.options.contains(&Metamagic::Careful)
        && marked_for(engine_state, target, &Metamagic::Careful, &cast.spell)
}

/// Seeking Spell, once a spell's attack roll misses: the Sorcery Point is spent and the d20 is
/// rolled again, and the new roll stands. Once in a casting (`systems::d20`)
pub fn seek(
    engine_state: &mut EngineState,
    attacker: Entity,
    result: &mut D20CheckResult,
    armor_class: i32,
) {
    if result.is_success_vs(armor_class) {
        return;
    }
    let Some(spell) = result.check.action().cloned().map(SpellId::from) else {
        return;
    };
    let seeking = cast(engine_state, attacker)
        .is_some_and(|cast| cast.spell == spell && cast.options.contains(&Metamagic::Seeking));
    if !seeking {
        return;
    }
    let mut cost = ResourceAmountMap::new();
    cost.insert(
        sorcery_points(),
        ResourceAmount::Flat(Metamagic::Seeking.cost()),
    );
    if systems::resources::spend(&mut engine_state.world, attacker, &cost).is_err() {
        return;
    }
    if let Ok(mut cast) = engine_state.world.get::<&mut MetamagicCast>(attacker) {
        cast.options.retain(|option| *option != Metamagic::Seeking);
    }
    let mut new = result.reroll();
    systems::effects::effects(&engine_state.world, attacker).post_d20_check(
        engine_state,
        attacker,
        &mut new,
    );
    // The die thrown before stays on the record
    new.rerolled = result
        .rerolled
        .iter()
        .chain(result.rolls.iter())
        .copied()
        .chain(new.rerolled.iter().copied())
        .collect();
    *result = new;
}
