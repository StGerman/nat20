//! The Ethereal Plane (SRD 5.2.1, Phase Spider, Ethereal Jaunt: "The spider teleports from the
//! Material Plane to the Ethereal Plane or vice versa").
//!
//! A creature is there while an effect with [`is_ethereal`]'s flag is on it, and it keeps its
//! place on the map. Between it and everything on the Material Plane:
//!
//! - neither can target the other, catch it in an area or an aura, or hold it;
//! - neither takes up the other's space, blocks its way or makes an Opportunity Attack on it;
//! - a creature sees across only as far as an effect says (Ethereal Sight).
//!
//! What was laid on the creature before goes with it. It moves and takes its turns as ever, and
//! comes back where it stands or, where another creature does, on the nearest free spot.

use hecs::{Entity, World};
use uom::si::{f32::Length, length::foot};

use crate::{
    components::effects::effect_manager::EffectManager,
    engine::engine_state::EngineState,
    systems::{self, called},
};

/// How far from its own place a creature that comes back into a full one may end up
const WITHIN_FEET: f32 = 60.0;

/// Whether the creature is on the Ethereal Plane
pub fn is_ethereal(world: &World, entity: Entity) -> bool {
    world
        .get::<&EffectManager>(entity)
        .is_ok_and(|effects| effects.values().any(|instance| instance.effect().ethereal))
}

/// Whether one of the two is on the Ethereal Plane and the other is not
pub fn apart(world: &World, one: Entity, other: Entity) -> bool {
    is_ethereal(world, one) != is_ethereal(world, other)
}

/// Why `actor` can't target `target`, if a plane lies between them
pub(crate) fn refused_target(world: &World, actor: Entity, target: Entity) -> Option<String> {
    apart(world, actor, target).then(|| "the Ethereal Plane lies between them".to_string())
}

/// How far the creature sees from the plane it is on into the other, in feet
pub(crate) fn sees_across_feet(world: &World, entity: Entity) -> u32 {
    world
        .get::<&EffectManager>(entity)
        .ok()
        .and_then(|effects| {
            effects
                .values()
                .map(|instance| instance.effect().sees_ethereal_feet)
                .max()
        })
        .unwrap_or(0)
}

/// The creature is back on the Material Plane: where another stands in its place, it goes to the
/// nearest free spot, or stays where it is with none
pub(crate) fn come_back(engine_state: &mut EngineState, entity: Entity) {
    let Some(at) = systems::geometry::get_foot_position(&engine_state.world, entity) else {
        return;
    };
    let within = Length::new::<foot>(WITHIN_FEET);
    if !systems::movement::is_free_spot(engine_state, entity, &at)
        && let Some(spot) = called::free_spot(engine_state, entity, entity, &at, within)
    {
        systems::geometry::teleport_to(&mut engine_state.world, entity, &spot);
    }
}
