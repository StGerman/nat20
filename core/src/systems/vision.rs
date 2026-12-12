//! Seeing by the light (SRD 5.2.1, "Vision and Light", "Blinded" and "Unseen Attackers
//! and Targets"). A place's light is the engine's ambient light raised by any light a
//! creature carries; Darkvision sees one step brighter within its range. A creature
//! trying to see something in Darkness is Blinded: its attack rolls against what it
//! can't see have Disadvantage, and attacks against it by what it can't see have
//! Advantage, so when neither side sees the other the two cancel.

use hecs::Entity;
use parry3d::na::Point3;
use uom::si::length::foot;

use crate::{
    components::{
        d20::{AdvantageType, D20Check, D20CheckKind},
        id::EffectId,
        modifier::ModifierSource,
        skill::Skill,
        vision::{Darkvision, LightLevel, LightSources},
    },
    engine::engine_state::EngineState,
    systems,
};

/// The Blinded condition: its own Disadvantage and, under a source of its own, the
/// Advantage of attacks against it (as Restrained and Prone keep theirs apart)
pub const BLINDED: &str = "nat20_core::effect.condition.blinded";
pub const BLINDED_TARGET: &str = "nat20_core::effect.condition.blinded.target";
/// The Disadvantage of a Wisdom (Perception) check made where the creature sees only
/// Dim Light or Darkness
pub const OBSCURED: &str = "nat20_core::effect.vision.obscured";

fn source(id: &str) -> ModifierSource {
    ModifierSource::Effect(EffectId::from(id))
}

/// The light at `point`: the ambient light, or the brightest light a creature casts there
pub fn light_at(engine_state: &EngineState, point: Point3<f32>) -> LightLevel {
    let mut light = engine_state.ambient_light;
    for (entity, sources) in engine_state.world.query::<(Entity, &LightSources)>().iter() {
        if sources.is_empty() {
            continue;
        }
        let Some(distance) =
            systems::geometry::distance_entity_point(&engine_state.world, entity, point)
        else {
            continue;
        };
        if let Some(cast) = sources.light_at(distance.get::<foot>()) {
            light = light.max(cast);
        }
    }
    light
}

/// The creature's Darkvision range in feet, 0 with none
pub fn darkvision_feet(engine_state: &EngineState, entity: Entity) -> u32 {
    engine_state
        .world
        .get::<&Darkvision>(entity)
        .map_or(0, |darkvision| darkvision.range_feet())
}

/// The light at `target` as `viewer` sees it, Darkvision included
pub fn light_seen(engine_state: &EngineState, viewer: Entity, target: Entity) -> LightLevel {
    let Some(position) = systems::geometry::get_foot_position(&engine_state.world, target) else {
        return engine_state.ambient_light;
    };
    let light = light_at(engine_state, position);
    let darkvision = darkvision_feet(engine_state, viewer);
    if light < LightLevel::Bright && darkvision > 0 {
        let within = if viewer == target {
            true
        } else {
            systems::geometry::distance_between_entities(&engine_state.world, viewer, target)
                .is_some_and(|distance| distance.get::<foot>() <= darkvision as f32)
        };
        if within {
            return light.one_step_brighter();
        }
    }
    light
}

/// Whether `viewer` can see `target`: not Blinded, and the target is not in Darkness as
/// the viewer sees it
pub fn can_see(engine_state: &EngineState, viewer: Entity, target: Entity) -> bool {
    !systems::effects::has_effect(engine_state, viewer, &EffectId::from(BLINDED))
        && light_seen(engine_state, viewer, target) > LightLevel::Darkness
}

/// Unseen Attackers and Targets: Disadvantage on an attack against a target the
/// attacker can't see, Advantage when the target can't see the attacker
pub fn apply_to_attack(
    engine_state: &EngineState,
    attacker: Entity,
    target: Entity,
    check: &mut D20Check,
) {
    if !can_see(engine_state, attacker, target) {
        check
            .advantage_tracker_mut()
            .add(AdvantageType::Disadvantage, source(BLINDED));
    }
    if !can_see(engine_state, target, attacker) {
        check
            .advantage_tracker_mut()
            .add(AdvantageType::Advantage, source(BLINDED_TARGET));
    }
}

/// Lightly Obscured: Disadvantage on a Wisdom (Perception) check made where the creature
/// sees only Dim Light, and in Darkness too
pub fn apply_to_check(engine_state: &EngineState, entity: Entity, check: &mut D20Check) {
    if !matches!(check.kind(), D20CheckKind::Skill(Skill::Perception)) {
        return;
    }
    if light_seen(engine_state, entity, entity) < LightLevel::Bright {
        check
            .advantage_tracker_mut()
            .add(AdvantageType::Disadvantage, source(OBSCURED));
    }
}
