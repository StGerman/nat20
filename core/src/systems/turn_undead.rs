//! Turn Undead (SRD 5.2.1, Cleric, Channel Divinity): "If the creature fails its save, it has
//! the Frightened and Incapacitated conditions for 1 minute. ... This effect ends early on the
//! creature if it takes any damage, if you have the Incapacitated condition, or if you die."
//!
//! `action.cleric.turn_undead` lays `effect.cleric.turned`, with the two conditions as its
//! children and the Cleric as its applier. Damage ends it on the creature that takes it
//! ([`on_damage`]), and the Cleric's death ends it on every creature she turned
//! ([`on_death`]). Not built: the end when she is Incapacitated.

use hecs::Entity;

use crate::{
    components::{effects::effect_manager::EffectManager, id::EffectId},
    engine::engine_state::EngineState,
    systems,
};

/// The turning a failed save against Turn Undead lays
pub fn turned() -> EffectId {
    EffectId::new("nat20_core", "effect.cleric.turned")
}

/// Damage ends the turning on the creature that takes it
pub fn on_damage(engine_state: &mut EngineState, entity: Entity) {
    let turned = turned();
    if systems::effects::has_effect(engine_state, entity, &turned) {
        systems::effects::end_condition(engine_state, entity, &turned);
    }
}

/// A Cleric's death ends the turning on every creature she turned
pub fn on_death(engine_state: &mut EngineState, cleric: Entity) {
    let turned = turned();
    let world = &engine_state.world;
    let holders: Vec<Entity> = world
        .query::<(Entity, &EffectManager)>()
        .iter()
        .filter(|(_, manager)| {
            manager.iter().any(|(_, instance)| {
                instance.effect_id == turned && instance.applier(world) == Some(cleric)
            })
        })
        .map(|(entity, _)| entity)
        .collect();
    for holder in holders {
        systems::effects::end_condition_where(engine_state, holder, &turned, |world, instance| {
            instance.applier(world) == Some(cleric)
        });
    }
}
