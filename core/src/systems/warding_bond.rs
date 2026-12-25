//! Warding Bond (SRD 5.2.1): "While the target is within 60 feet of you, it gains a +1 bonus to
//! AC and saving throws, and it has Resistance to all damage. Also, each time it takes damage,
//! you take the same amount of damage. The spell ends if you drop to 0 Hit Points or if you and
//! the target become separated by more than 60 feet. It also ends if the spell is cast again on
//! either of the connected creatures."
//!
//! The bonuses are the effect's own modifiers: it ends the moment they would. The caster takes
//! the damage in the types the target took it, and its own Resistances then apply.

use hecs::{Entity, World};
use uom::si::length::foot;

use crate::{
    components::{
        damage::DamageMitigationResult,
        effects::{effect::EffectInstanceId, effect_manager::EffectManager, swallow},
        id::EffectId,
    },
    engine::engine_state::EngineState,
    systems,
};

const REACH_FEET: f32 = 60.0;

fn warding_bond() -> EffectId {
    EffectId::new("nat20_core", "effect.spell.warding_bond")
}

/// Every bond there is: the creature warded, its effect, and who cast it
fn bonds(world: &World) -> Vec<(Entity, EffectInstanceId, Option<Entity>)> {
    let bond = warding_bond();
    let mut bonds = Vec::new();
    for (entity, manager) in world.query::<(Entity, &EffectManager)>().iter() {
        for (id, instance) in manager.iter() {
            if instance.effect_id == bond {
                bonds.push((entity, *id, instance.applier(world)));
            }
        }
    }
    bonds
}

/// What the caster of a bond on `target` takes with it: "the same amount of damage"
pub fn share_damage(
    world: &World,
    target: Entity,
    taken: &DamageMitigationResult,
) -> Vec<swallow::SharedDamage> {
    if taken.total <= 0 {
        return Vec::new();
    }
    bonds(world)
        .into_iter()
        .filter(|(warded, _, _)| *warded == target)
        .filter_map(|(_, _, caster)| caster)
        .map(|caster| (caster, swallow::damage_by_type(taken), warding_bond()))
        .collect()
}

/// Ends each bond whose caster is gone or at 0 Hit Points, or is too far from the creature
pub fn settle(engine_state: &mut EngineState) {
    let world = &engine_state.world;
    let broken: Vec<(Entity, EffectInstanceId)> = bonds(world)
        .into_iter()
        .filter(|(warded, _, caster)| {
            let Some(caster) = *caster else {
                return true;
            };
            !systems::health::is_alive(world, caster)
                || systems::geometry::distance_between_entities(world, caster, *warded)
                    .is_some_and(|distance| distance.get::<foot>() > REACH_FEET)
        })
        .map(|(warded, id, _)| (warded, id))
        .collect();
    for (warded, id) in broken {
        systems::effects::remove_effect(engine_state, warded, &id);
    }
}

/// A new bond on `target` ends the one `target` itself had cast; one it was warded by is
/// replaced
pub fn on_added(engine_state: &mut EngineState, target: Entity, effect: &EffectId) {
    if *effect != warding_bond() {
        return;
    }
    for (warded, id, caster) in bonds(&engine_state.world) {
        if caster == Some(target) {
            systems::effects::remove_effect(engine_state, warded, &id);
        }
    }
}
