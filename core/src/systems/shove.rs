//! Where a pushed or pulled creature's way ends: the last space on it that nobody holds.
//!
//! SRD 5.2.1 (CC-BY-4.0), Push: "you can push the creature up to 10 feet straight away from
//! yourself". A creature that stands on the way ends it: the shoved one stops beside it, and
//! doesn't go through it or land in its space. Walls are the trajectory's own business
//! ([`systems::geometry::DisplacementTemplate`] ends it there).
//!
//! One blast (Thunderwave) sends several creatures off together, so the ends are found for all of
//! them at once, when the first of them starts to move: the one behind isn't in the way of the one
//! in front of it, unless it stops short itself.

use hecs::{Entity, World};
use parry3d::na::{Point3, Translation3, Vector3};
use serde::{Deserialize, Serialize};

use crate::{
    components::{activity::ActivityState, health::life_state::LifeState},
    engine::{engine_state::EngineState, geometry::WorldGeometry},
    systems::{
        self,
        geometry::{Parabola, ShapeTransform},
    },
};

/// How far apart in time the points of the way are that get tried, about 4 centimetres of a
/// 10-foot push.
const STEP_SECONDS: f32 = 0.005;

/// How far below its flight a creature's space still counts as the ground it goes over: more than
/// the height a push lifts it, less than a storey.
const OVER_GROUND_METERS: f32 = 1.5;

/// The end of a shove.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShoveEnd {
    /// Seconds from the start of the flight.
    pub time: f32,
    /// Where the creature stands then.
    pub position: Point3<f32>,
}

/// Sends the creature off along its way, pushed or `pulled`. One with a rider shakes them first
pub(crate) fn send_off(
    engine_state: &mut EngineState,
    target: Entity,
    trajectory: Parabola,
    pulled: bool,
) {
    systems::riding::on_displaced(engine_state, target);
    systems::helpers::get_component_mut::<ActivityState>(&mut engine_state.world, target)
        .set_displaced(trajectory, pulled);
}

/// Finds where every creature in flight stops, when one of them has just been sent off.
pub(crate) fn settle_ends(engine_state: &mut EngineState) {
    let mut flights = Vec::new();
    let mut new = false;
    for (entity, activity) in engine_state
        .world
        .query::<(Entity, &ActivityState)>()
        .iter()
    {
        if let ActivityState::Displaced {
            trajectory, end, ..
        } = activity
        {
            new |= end.is_none();
            flights.push((entity, trajectory.clone()));
        }
    }
    if !new {
        return;
    }
    let ends: Vec<ShoveEnd> = flights
        .iter()
        .map(|(entity, flight)| end_among(engine_state, *entity, flight, &mut vec![*entity]))
        .collect();
    for ((entity, _), found) in flights.into_iter().zip(ends) {
        if let Ok(mut activity) = engine_state.world.get::<&mut ActivityState>(entity)
            && let ActivityState::Displaced { end, .. } = &mut *activity
        {
            *end = Some(found);
        }
    }
}

/// Where `entity`, flying along `trajectory`, stops: before the first creature in its way, or
/// where the trajectory ends. `asked` holds the creatures whose own end is already being asked
/// for: one flying the other way is taken where it is now.
fn end_among(
    engine_state: &EngineState,
    entity: Entity,
    trajectory: &Parabola,
    asked: &mut Vec<Entity>,
) -> ShoveEnd {
    let world = &engine_state.world;
    let ground = &engine_state.geometry;
    let full = ShoveEnd {
        time: trajectory.max_time,
        position: trajectory.position_at_time(trajectory.max_time),
    };
    let others = others_in_space(engine_state, entity, asked);
    if others.is_empty() {
        return full;
    }

    let touched_at = |point: &Point3<f32>| -> Vec<bool> {
        let shape = shape_at(world, entity, point);
        others
            .iter()
            .map(|other| shape.as_ref().is_some_and(|shape| touch(shape, other)))
            .collect()
    };

    // A creature it touched before it was shoved (two may stand in one place) isn't in its way
    let mut touched = touched_at(&over_ground(ground, &trajectory.origin));
    let mut before = trajectory.origin;
    let mut time = 0.0;
    while time < trajectory.max_time {
        let next = (time + STEP_SECONDS).min(trajectory.max_time);
        let point = trajectory.position_at_time(next);
        let now = touched_at(&over_ground(ground, &point));
        let met = (0..others.len()).any(|i| now[i] && !touched[i]);
        if met {
            // It comes down beside whoever it met; from a height it may land on them instead
            let beside = systems::geometry::ground_position(ground, &before).unwrap_or(before);
            let at_foot = touched_at(&beside);
            if (0..others.len()).all(|i| !at_foot[i] || touched[i]) {
                return ShoveEnd {
                    time,
                    position: beside,
                };
            }
        }
        for (touched, now) in touched.iter_mut().zip(now) {
            *touched |= now;
        }
        before = point;
        time = next;
    }
    full
}

/// The shapes of the creatures that hold a space `entity` can't share, each where it stands or,
/// when it was shoved itself, where it will.
fn others_in_space(
    engine_state: &EngineState,
    entity: Entity,
    asked: &mut Vec<Entity>,
) -> Vec<ShapeTransform> {
    let world = &engine_state.world;
    // A swarm shares any space (`systems::movement::is_free_spot`)
    if systems::swarm::is_swarm(world, entity) {
        return Vec::new();
    }
    let creatures: Vec<Entity> = world
        .query::<(Entity, &LifeState)>()
        .iter()
        .filter(|(other, life)| *other != entity && **life != LifeState::Dead)
        .map(|(other, _)| other)
        .filter(|other| !systems::swarm::is_swarm(world, *other))
        .collect();
    creatures
        .into_iter()
        .filter_map(|other| {
            let flight = match world.get::<&ActivityState>(other).as_deref() {
                Ok(ActivityState::Displaced { trajectory, .. }) => Some(trajectory.clone()),
                _ => None,
            };
            match flight {
                Some(flight) if !asked.contains(&other) => {
                    asked.push(other);
                    let end = end_among(engine_state, other, &flight, asked);
                    asked.pop();
                    shape_at(world, other, &end.position)
                }
                _ => systems::geometry::get_shape(world, other),
            }
        })
        .collect()
}

/// `point` of a flight, brought down to the ground it goes over.
fn over_ground(ground: &WorldGeometry, point: &Point3<f32>) -> Point3<f32> {
    systems::geometry::ground_position(ground, point)
        .filter(|under| (point.y - under.y).abs() <= OVER_GROUND_METERS)
        .unwrap_or(*point)
}

/// The space `entity` holds with its feet at `point`.
fn shape_at(world: &World, entity: Entity, point: &Point3<f32>) -> Option<ShapeTransform> {
    let shape = systems::geometry::get_shape(world, entity)?;
    let foot = systems::geometry::get_foot_position(world, entity)?;
    let offset: Vector3<f32> = point - foot;
    let transform = Translation3::from(offset) * shape.transform;
    Some(shape.with_transform(transform))
}

fn touch(a: &ShapeTransform, b: &ShapeTransform) -> bool {
    parry3d::query::intersection_test(
        &a.transform,
        a.shape.as_ref(),
        &b.transform,
        b.shape.as_ref(),
    )
    .unwrap_or(false)
}
