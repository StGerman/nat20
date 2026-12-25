//! Protection from Evil and Good (SRD 5.2.1): "Creatures of those types have Disadvantage on
//! attack rolls against the target. The target also can't be possessed by or gain the Charmed
//! or Frightened conditions from them. If the target is already possessed, Charmed, or
//! Frightened by such a creature, the target has Advantage on any new saving throw against the
//! relevant effect."
//!
//! The Disadvantage is the effect's own script. The conditions are refused where every effect
//! is laid ([`bars`]), and a repeated save against one already laid has the Advantage
//! ([`steadies`]). Possession is no rule of core's.

use hecs::{Entity, World};

use crate::{
    components::{
        effects::{effect::EffectInstance, effect_manager::EffectManager},
        id::EffectId,
        modifier::ModifierSource,
        species::CreatureType,
    },
    systems,
};

pub fn protection_from_evil_and_good() -> EffectId {
    EffectId::new("nat20_core", "effect.spell.protection_from_evil_and_good")
}

/// "Aberrations, Celestials, Elementals, Fey, Fiends, or Undead"
fn is_warded_type(creature_type: &CreatureType) -> bool {
    matches!(
        creature_type,
        CreatureType::Aberration
            | CreatureType::Celestial
            | CreatureType::Elemental
            | CreatureType::Fey
            | CreatureType::Fiend
            | CreatureType::Undead
    )
}

/// Whether the spell protects `entity` against `creature`
fn protected_from(world: &World, entity: Entity, creature: Entity) -> bool {
    world
        .get::<&CreatureType>(creature)
        .is_ok_and(|creature_type| is_warded_type(&creature_type))
        && world.get::<&EffectManager>(entity).is_ok_and(|manager| {
            let protection = protection_from_evil_and_good();
            manager
                .values()
                .any(|instance| instance.effect_id == protection)
        })
}

fn is_charmed_or_frightened(effect: &EffectId) -> bool {
    *effect == systems::charmed::charmed() || *effect == systems::frightened::frightened()
}

/// Whether `entity` can't gain the condition `effect` from `applier`
pub fn bars(world: &World, entity: Entity, applier: Entity, effect: &EffectId) -> bool {
    is_charmed_or_frightened(effect) && protected_from(world, entity, applier)
}

/// What gives `entity` Advantage on a new save against `instance`, when a creature it is now
/// protected from Charmed or Frightened it with that
pub fn steadies(
    world: &World,
    entity: Entity,
    instance: &EffectInstance,
) -> Option<ModifierSource> {
    let relevant = systems::effects::effect_id_and_children(&instance.effect_id)
        .iter()
        .any(is_charmed_or_frightened);
    (relevant && protected_from(world, entity, instance.applier(world)?))
        .then(|| ModifierSource::Effect(protection_from_evil_and_good()))
}
