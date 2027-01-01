//! The Charmed condition (SRD 5.2.1, Conditions > Charmed): "Can't Harm the
//! Charmer. You can't attack the charmer or target the charmer with damaging
//! abilities or magical effects. Social Advantage. The charmer has Advantage on
//! any ability check to interact with you socially."
//!
//! The charmer is the Charmed instance's applier, as the source of fear is a
//! Frightened instance's. An action the charmed creature takes that attacks, or
//! that deals damage, is refused on the charmer as a target
//! ([`EntityFilter::NotCharmer`]), and so is a spell that forces its target's
//! saving throw (Hold Person, Command): a magical effect that harms without
//! damage. A spell that helps its target (Cure Wounds, Bless) is not refused,
//! as the clause is "Can't Harm the Charmer". Not modelled: an area that takes
//! the charmer in without targeting it, and the charmer's Advantage on social
//! checks, which are not told apart from other checks.
//!
//! Charm Person, Charm Monster and Animal Friendship lay it too, and end when the caster's side
//! damages the creature ([`on_damage`]).

use hecs::{Entity, World};

use crate::{
    components::{
        actions::{
            action::{Action, ActionCondition, ActionContext, ActionPayloadComponent},
            targeting::{EntityFilter, TargetInstance, TargetingError},
        },
        effects::{compelled::CompulsionEnd, effect::EffectInstanceId},
        faction::Attitude,
        id::{ActionId, ActionVariantId, EffectId},
        modifier::ModifierSource,
    },
    engine::engine_state::EngineState,
    registry::registry::SpellsRegistry,
    systems,
};

/// The Charmed condition's effect id
pub fn charmed() -> EffectId {
    EffectId::new("nat20_core", "effect.condition.charmed")
}

/// Who has charmed `entity`: the applier of each Charmed condition on it that
/// a creature laid and that is still in the world.
pub fn charmers(world: &World, entity: Entity) -> Vec<Entity> {
    let charmed = charmed();
    systems::effects::effects(world, entity)
        .values()
        .filter(|instance| instance.effect_id == charmed)
        .filter_map(|instance| instance.applier(world))
        .collect()
}

/// Whether the action harms what it targets: an attack, any phase that makes
/// an attack roll or deals damage, or a spell with a phase that forces a
/// saving throw (a magical effect such as Hold Person's, which deals none).
pub fn harms(action: &Action, variant: Option<&ActionVariantId>, context: &ActionContext) -> bool {
    let spell = SpellsRegistry::get(&action.id.clone().into()).is_some();
    context.is_attack_action()
        || action.kind.phases(variant).iter().any(|phase| {
            matches!(phase.condition, ActionCondition::AttackRoll(_))
                || (spell && matches!(phase.condition, ActionCondition::SavingThrow(_)))
                || phase
                    .payload
                    .components()
                    .iter()
                    .any(|component| matches!(component, ActionPayloadComponent::Damage { .. }))
        })
}

/// The refusal of a harmful action whose target is a creature that charmed
/// its actor: core's invalid target, the violated filter
/// [`EntityFilter::NotCharmer`].
pub fn refused_target(
    engine_state: &EngineState,
    actor: Entity,
    action: &Action,
    variant: Option<&ActionVariantId>,
    context: &ActionContext,
    target: &TargetInstance,
) -> Option<TargetingError> {
    let TargetInstance::Entity { entity, .. } = target else {
        return None;
    };
    let world = &engine_state.world;
    if EntityFilter::NotCharmer.matches(world, entity.id(), Some(actor))
        || !harms(action, variant, context)
    {
        return None;
    }
    Some(TargetingError::InvalidTarget {
        target: target.clone(),
        violated_filters: vec![EntityFilter::NotCharmer.into()],
    })
}

/// Ends every Charmed condition whose charmer is dead or gone: its turn, which
/// the condition's end waits for, never comes.
pub fn end_orphaned(engine_state: &mut EngineState) {
    systems::effects::end_orphaned(engine_state, &charmed());
}

/// The effects of Charm Person, Charm Monster, Animal Friendship and Suggestion, each Charmed
/// underneath
const FRIENDSHIPS: [&str; 4] = [
    "effect.spell.charm_person",
    "effect.spell.charm_monster",
    "effect.spell.animal_friendship",
    "effect.spell.suggestion",
];

fn is_friendship(effect: &EffectId) -> bool {
    FRIENDSHIPS
        .iter()
        .any(|name| *effect == EffectId::new("nat20_core", *name))
}

/// Charm Person, Charm Monster, Animal Friendship and Suggestion end when "you or your allies damage it": the
/// damage `attacker` has just dealt `entity`
pub fn on_damage(engine_state: &mut EngineState, entity: Entity, attacker: Option<Entity>) {
    let Some(attacker) = attacker else {
        return;
    };
    let world = &engine_state.world;
    let ended: Vec<EffectInstanceId> = systems::effects::effects(world, entity)
        .iter()
        .filter(|(_, instance)| is_friendship(&instance.effect_id))
        .filter(|(_, instance)| {
            instance
                .applier(world)
                .is_some_and(|charmer| on_the_side_of(world, attacker, charmer))
        })
        .map(|(id, _)| *id)
        .collect();
    systems::compelled::end(engine_state, entity, &ended, CompulsionEnd::HurtBySource);
}

fn on_the_side_of(world: &World, other: Entity, creature: Entity) -> bool {
    other == creature
        || systems::factions::mutual_attitude(world, other, creature) == Attitude::Friendly
}

/// Charm Person, Charm Monster and Dominate Person: the target makes its save "with Advantage if
/// you or your allies are fighting it". What gives it the Advantage
pub fn wary_of(
    engine_state: &EngineState,
    caster: Entity,
    target: Entity,
    action: &ActionId,
) -> Option<ModifierSource> {
    [
        "action.charm_person",
        "action.charm_monster",
        "action.dominate_person",
    ]
    .into_iter()
    .find_map(|spell| fought_by(engine_state, caster, target, action, spell))
}

/// Enthrall: "Any creature you or your companions are fighting automatically succeeds on this
/// save." What makes the target succeed
pub fn deaf_to(
    engine_state: &EngineState,
    caster: Entity,
    target: Entity,
    action: &ActionId,
) -> Option<ModifierSource> {
    fought_by(engine_state, caster, target, action, "action.enthrall")
}

/// Whether the caster of `spell` and their allies are fighting its target: a fight they are both
/// in, on different sides
fn fought_by(
    engine_state: &EngineState,
    caster: Entity,
    target: Entity,
    action: &ActionId,
    spell: &str,
) -> Option<ModifierSource> {
    if *action != ActionId::new("nat20_core", spell) {
        return None;
    }
    let world = &engine_state.world;
    engine_state
        .encounter_for_entity(target)?
        .participants(world, &[])
        .iter()
        .any(|other| {
            on_the_side_of(world, *other, caster)
                && systems::factions::mutual_attitude(world, *other, target) == Attitude::Hostile
        })
        .then(|| ModifierSource::Action(action.clone()))
}
