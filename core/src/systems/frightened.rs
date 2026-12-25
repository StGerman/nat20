//! The Frightened condition (SRD 5.2.1, Conditions > Frightened): "You have
//! Disadvantage on ability checks and attack rolls while the source of fear is
//! within line of sight. You can't willingly move closer to the source of fear."
//!
//! The source of fear is the Frightened instance's applier, as a grapple's
//! grappler is. "Within line of sight" is the source being alive, in the same
//! fight, and not behind the world's geometry from the frightened creature's
//! eyes (creatures don't block it). The move clause doesn't ask for sight: a
//! creature can't walk closer to a living source in the same fight even when
//! a wall hides it. A Frightened instance laid by no creature has no source:
//! its Disadvantage always holds and it refuses no move.

use hecs::Entity;
use parry3d::na::Point3;

use crate::{
    components::{
        actions::targeting::LineOfSightTrajectory,
        d20::{AdvantageAware, AdvantageType, D20Check, D20CheckKind},
        id::EffectId,
        modifier::ModifierSource,
    },
    engine::{engine_state::EngineState, geometry::WorldPath},
    systems::{self, combat::CombatState, geometry::RaycastFilter},
};

/// How far apart, along a path, the points are that get measured against the
/// source of fear.
const PATH_STEP: f32 = 0.25; // [m]

/// How much closer than its start a point may be before it counts as closer:
/// the path finder's own rounding, a hair in meters.
const CLOSER_EPSILON: f32 = 0.01; // [m]

/// The Frightened condition's effect id
pub fn frightened() -> EffectId {
    EffectId::new("nat20_core", "effect.condition.frightened")
}

/// Who frightens `entity`: the applier of each Frightened condition on it that a
/// creature laid and that is still in the world.
pub fn sources(engine_state: &EngineState, entity: Entity) -> Vec<Entity> {
    let world = &engine_state.world;
    let frightened = frightened();
    systems::effects::effects(world, entity)
        .values()
        .filter(|instance| instance.effect_id == frightened)
        .filter_map(|instance| instance.applier(world))
        .collect()
}

/// Whether the Disadvantage of Frightened holds for `entity` now: a Frightened
/// condition with no source, or one whose source is alive and in the same fight
/// (both out of combat counts as the same).
fn afraid(engine_state: &EngineState, entity: Entity) -> bool {
    let world = &engine_state.world;
    let frightened = frightened();
    systems::effects::effects(world, entity)
        .values()
        .filter(|instance| instance.effect_id == frightened)
        .any(|instance| {
            if !instance.has_applier() {
                return true;
            }
            instance
                .applier(world)
                .is_some_and(|source| in_sight(engine_state, entity, source))
        })
}

/// "Within line of sight": the source is in reach of the fear
/// ([`in_fight`]) and nothing of the world's geometry stands between the
/// frightened creature's eyes and any part of it.
fn in_sight(engine_state: &EngineState, entity: Entity, source: Entity) -> bool {
    in_fight(engine_state, entity, source) && line_of_sight(engine_state, entity, source)
}

/// The source is alive and in the same fight as the frightened creature (both
/// out of combat counts as the same).
fn in_fight(engine_state: &EngineState, entity: Entity, source: Entity) -> bool {
    let world = &engine_state.world;
    if !systems::health::is_alive(world, source) {
        return false;
    }
    let combat = |entity| world.get::<&CombatState>(entity).map(|state| *state).ok();
    combat(entity).unwrap_or_default() == combat(source).unwrap_or_default()
}

/// Whether the world's geometry leaves a straight line from `entity`'s eyes to
/// some part of `source`; other creatures don't block it. With no eyes or body
/// to measure, nothing stands between them.
fn line_of_sight(engine_state: &EngineState, entity: Entity, source: Entity) -> bool {
    let world = &engine_state.world;
    let (Some(eyes), Some(shape)) = (
        systems::geometry::get_eye_position(world, entity),
        systems::geometry::get_shape(world, source),
    ) else {
        return true;
    };
    systems::geometry::line_of_sight_point_shape(
        world,
        &engine_state.geometry,
        &eyes,
        &*shape.shape,
        &shape.transform,
        &LineOfSightTrajectory::Ray,
        &RaycastFilter::World,
    )
    .has_line_of_sight
}

fn disadvantage(check: &mut D20Check) {
    check.add_advantage(
        AdvantageType::Disadvantage,
        ModifierSource::Effect(frightened()),
    );
}

/// Frightened: Disadvantage on attack rolls while the source is in sight.
pub fn apply_to_attack(engine_state: &EngineState, attacker: Entity, check: &mut D20Check) {
    if afraid(engine_state, attacker) {
        disadvantage(check);
    }
}

/// Frightened: Disadvantage on ability checks while the source is in sight.
/// Saving throws are not ability checks and are left alone.
pub fn apply_to_check(engine_state: &EngineState, entity: Entity, check: &mut D20Check) {
    if matches!(check.kind(), D20CheckKind::Skill(_)) && afraid(engine_state, entity) {
        disadvantage(check);
    }
}

/// Whether a willing move of `entity` along `path` is refused: "You can't
/// willingly move closer to the source of fear." A path that comes at any point
/// closer to a living source in the same fight than where the creature starts
/// is refused, whether or not it is in sight; one that keeps its distance or
/// goes away is not.
pub fn refuses_path(engine_state: &EngineState, entity: Entity, path: &WorldPath) -> bool {
    let world = &engine_state.world;
    let Some(start) = systems::geometry::get_foot_position(world, entity) else {
        return false;
    };
    sources(engine_state, entity)
        .into_iter()
        .filter(|source| in_fight(engine_state, entity, *source))
        .filter_map(|source| systems::geometry::get_foot_position(world, source))
        .any(|source| comes_closer(path, &start, &source))
}

/// Whether `path` comes at any point closer to `source` than `start` is.
pub(crate) fn comes_closer(path: &WorldPath, start: &Point3<f32>, source: &Point3<f32>) -> bool {
    let start_distance = flat_distance(start, source);
    path_points(path).any(|point| flat_distance(&point, source) < start_distance - CLOSER_EPSILON)
}

/// The path's points, and points every [`PATH_STEP`] between them.
pub(crate) fn path_points(path: &WorldPath) -> impl Iterator<Item = Point3<f32>> + '_ {
    path.points.windows(2).flat_map(|pair| {
        let (from, to) = (pair[0], pair[1]);
        let steps = ((to - from).norm() / PATH_STEP).ceil().max(1.0) as usize;
        (0..=steps).map(move |step| from + (to - from) * (step as f32 / steps as f32))
    })
}

/// The distance along the ground (y is up), so a source standing on a ledge
/// above is not "closer" for being reached by the stairs' first step.
pub(crate) fn flat_distance(a: &Point3<f32>, b: &Point3<f32>) -> f32 {
    ((a.x - b.x).powi(2) + (a.z - b.z).powi(2)).sqrt()
}

/// Ends every Frightened condition whose source is dead or gone: its turn,
/// which the condition's end waits for, never comes.
pub fn end_orphaned(engine_state: &mut EngineState) {
    systems::effects::end_orphaned(engine_state, &frightened());
}
