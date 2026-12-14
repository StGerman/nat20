//! A form a creature shape-shifts into (the Doppelganger's Shape-Shift: "The
//! doppelganger shape-shifts into a Medium or Small Humanoid, or it returns to
//! its true form. Its game statistics, other than its size, are the same in
//! each form").
//!
//! The form is an effect that lasts until an action ends it. One with a `size`
//! sets the creature's size while it lasts: applying it keeps the true size
//! ([`TrueSize`]), removing it gives that size back.

use hecs::Entity;

use crate::{components::species::CreatureSize, engine::engine_state::EngineState, systems};

/// The size a creature had before a form changed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrueSize(pub CreatureSize);

/// Sets `entity`'s size to `size`, keeping its true size.
pub fn take_size(engine_state: &mut EngineState, entity: Entity, size: CreatureSize) {
    let Ok(current) = engine_state
        .world
        .get::<&CreatureSize>(entity)
        .map(|size| (*size).clone())
    else {
        return;
    };
    if engine_state.world.get::<&TrueSize>(entity).is_err() {
        let _ = engine_state.world.insert_one(entity, TrueSize(current));
    }
    systems::helpers::set_component::<CreatureSize>(&mut engine_state.world, entity, size);
}

/// Gives `entity` back its true size.
pub fn return_to_true_size(engine_state: &mut EngineState, entity: Entity) {
    if let Ok(TrueSize(size)) = engine_state.world.remove_one::<TrueSize>(entity) {
        systems::helpers::set_component::<CreatureSize>(&mut engine_state.world, entity, size);
    }
}
