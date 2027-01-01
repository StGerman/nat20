//! Dissonant Whispers' flight (SRD 5.2.1): "On a failed save, it takes 3d6 Psychic damage and
//! must immediately use its Reaction, if available, to move as far away from you as it can,
//! using the safest route."
//!
//! The creature walks with its whole Speed, whatever it walked on its own turn, to the point a
//! walk takes it farthest from the caster ([`systems::compelled::farthest_walk`]). The walk is
//! its own movement, paid with its Reaction, so it provokes Opportunity Attacks as any other
//! does; it isn't willing, so no fear of another creature on the way bends or stops it. The engine knows no dangerous ground, so it has no safer route to choose by.

use hecs::Entity;

use crate::{
    components::{
        activity::ActivityState,
        id::ResourceId,
        resource::{ResourceAmount, ResourceAmountMap},
        speed::Speed,
    },
    engine::engine_state::EngineState,
    systems,
};

/// Spends `target`'s Reaction and sets it walking away from `caster`. Nothing when it has no
/// Reaction to take: spent, or barred by a condition or by having been dropped
pub fn flee(engine_state: &mut EngineState, caster: Entity, target: Entity) {
    if !systems::health::is_alive(&engine_state.world, target) {
        return;
    }
    let reaction = ResourceAmountMap::from_iter([(
        ResourceId::new("nat20_core", "resource.reaction"),
        ResourceAmount::Flat(1),
    )]);
    if systems::resources::spend(&mut engine_state.world, target, &reaction).is_err() {
        return;
    }
    // Its Speed anew, without the extra movement of a Dash, which was for the turn it took it on
    systems::movement::recharge_movement(&mut engine_state.world, target);
    let extra = systems::movement::speed(engine_state, target).extra_movement();
    systems::helpers::get_component_mut::<Speed>(&mut engine_state.world, target)
        .record_movement(extra);
    let Some(goal) = systems::compelled::farthest_walk(
        engine_state,
        target,
        caster,
        systems::movement::forced_walk,
    ) else {
        return;
    };
    let Ok(path) = systems::movement::forced_walk(engine_state, target, &goal) else {
        return;
    };
    systems::helpers::get_component_mut::<ActivityState>(&mut engine_state.world, target)
        .set_moving(path.taken_path, None);
}
