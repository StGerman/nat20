//! Injuries: effects that last as long as the hurt that came with them, such as a
//! broken leg. The SRD has no lasting injuries, so none is laid by an attack; a
//! scene's author gives one to a creature that starts below its Hit Point maximum,
//! and it ends when the creature is healed to that maximum.

use hecs::Entity;

use crate::{
    components::{effects::effect_manager::EffectManager, health::hit_points::HitPoints},
    engine::engine_state::EngineState,
    systems,
};

/// A creature back at its Hit Point maximum has no injuries left. Called after every
/// event, and by each way of healing that logs none (the end of a rest, a Hit Point Die).
pub fn settle(engine_state: &mut EngineState) {
    let whole: Vec<Entity> = engine_state
        .world
        .query::<(Entity, &HitPoints, &EffectManager)>()
        .iter()
        .filter(|(_, hit_points, effects)| {
            hit_points.current() >= hit_points.max()
                && effects
                    .values()
                    .any(|instance| instance.effect().ends_at_full_hit_points)
        })
        .map(|(entity, ..)| entity)
        .collect();
    for entity in whole {
        systems::effects::remove_effects_by_filter(engine_state, entity, |instance| {
            instance.effect().ends_at_full_hit_points
        });
    }
}
