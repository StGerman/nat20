//! Being inside another creature (SRD 5.2.1: the Gelatinous Cube's Engulf, the Giant Toad's
//! Swallow). [`crate::components::effects::swallow`] says what it does to the creature; this says
//! where the creature is.
//!
//! - "When the cube moves, the engulfed target moves with it": whatever moves the holder takes
//!   the creature along ([`systems::geometry::teleport_to`]). It takes up no space of its own
//!   there, blocks no way, and is as far from everybody as its holder is.
//! - Let out, it enters the nearest unoccupied space.
//! - "The cube can hold one Large creature or up to four Medium or Small creatures inside itself
//!   at a time."

use hecs::{Entity, World};
use uom::si::{f32::Length, length::foot};

use crate::{
    components::{
        effects::{effect_manager::EffectManager, swallow},
        species::CreatureSize,
    },
    engine::engine_state::EngineState,
    systems,
};

/// The places inside an engulfing creature, a Large creature taking all of them
const ROOM: u32 = 4;

/// "The target moves to an unoccupied space within 5 feet of the cube"
const PUSHED_OUT_FEET: f32 = 5.0;

/// The creature `entity` is inside of
pub fn holder(world: &World, entity: Entity) -> Option<Entity> {
    swallow::swallower(world, entity)
}

/// Whoever is inside `holder`
pub fn held(world: &World, holder: Entity) -> Vec<Entity> {
    world
        .query::<(Entity, &EffectManager)>()
        .iter()
        .filter(|(_, effects)| {
            effects.values().any(|instance| {
                instance.effect().swallow.is_some() && instance.applier(world) == Some(holder)
            })
        })
        .map(|(entity, _)| entity)
        .collect()
}

/// How many of a holder's places a creature of this size takes, none if it does not fit
pub(crate) fn places(size: &CreatureSize) -> Option<u32> {
    match size {
        CreatureSize::Tiny | CreatureSize::Small | CreatureSize::Medium => Some(1),
        CreatureSize::Large => Some(ROOM),
        CreatureSize::Huge | CreatureSize::Gargantuan => None,
    }
}

/// The places left inside the creature
pub(crate) fn room_left(world: &World, holder: Entity) -> u32 {
    let taken: u32 = held(world, holder)
        .into_iter()
        .filter_map(|entity| {
            world
                .get::<&CreatureSize>(entity)
                .ok()
                .and_then(|size| places(&size))
        })
        .sum();
    ROOM.saturating_sub(taken)
}

/// Puts a creature that kept out of `holder` on an unoccupied space within 5 feet of it, its own
/// if that is free. Whether there was one
pub(crate) fn kept_out(engine_state: &mut EngineState, entity: Entity, holder: Entity) -> bool {
    let Some(at) = systems::geometry::get_foot_position(&engine_state.world, entity) else {
        return false;
    };
    if systems::movement::is_free_spot(engine_state, entity, &at) {
        return true;
    }
    let within = Length::new::<foot>(PUSHED_OUT_FEET);
    let Some(spot) = systems::called::free_spot(engine_state, entity, holder, &at, within) else {
        return false;
    };
    systems::geometry::teleport_to(&mut engine_state.world, entity, &spot);
    true
}
