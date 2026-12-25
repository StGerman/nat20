//! A compelled creature (nat20-table decision 0157): an effect with a
//! [`CompelledDefinition`] hands the creature's decisions on its own turn to the side of whoever
//! laid the effect.
//!
//! The turn stays a turn: whoever drives it sends the same moves and actions an owner would, and
//! ends it. What the effect doesn't allow is refused. Nothing here plays the turn, except that
//! the AI of a driver with no player ([`decide`]) follows the order as far as it can.
//!
//! Command (SRD 5.2.1) is the first case. Its five words are five effects:
//!
//! - Approach: "The target moves toward you by the shortest and most direct route, ending its
//!   turn if it moves within 5 feet of you". A walk that leaves that route is refused, one that
//!   follows it is cut at 5 feet, and from there no walk is left.
//! - Drop: "The target drops whatever it is holding and then ends its turn". Every weapon in its
//!   hands falls at its feet, of the melee and the ranged set alike, since the engine keeps both
//!   at hand. A Shield is strapped on and stays, and so does a part of its body.
//! - Flee: "The target spends its turn moving away from you by the fastest available means". A
//!   walk that comes nearer at any point is refused; Dash is open to it, as an action or as the
//!   Bonus Action a feature makes of it. A Dash that spends a limited use is not.
//! - Grovel: "The target has the Prone condition and then ends its turn".
//! - Halt: "On its turn, the target doesn't move and takes no action or Bonus Action".
//!
//! The words' "ends its turn" leaves the driver nothing but ending it. A creature that is Prone
//! under a word that doesn't move it stays down at the start of its turn.
//!
//! Out of a fight there are no turns to drive.

use hecs::{Entity, World};
use parry3d::na::{Point3, Vector3};
use tracing::error;
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

use crate::{
    components::{
        actions::action_builder::ActionBuilder,
        activity::Activity,
        effects::{
            compelled::{CompelledDefinition, CompelledMovement},
            effect::EffectInstance,
        },
        id::{ActionId, EffectId, ResourceId},
        items::equipment::{loadout::Loadout, slots::EquipmentSlot},
        resource::ResourceAmountMap,
    },
    engine::{engine_state::EngineState, geometry::WorldPath},
    systems::{self, frightened, movement::PathResult},
};

/// How near the creature comes to whoever told it to approach
const APPROACH_FEET: f32 = 5.0;

/// How far off the shortest route a walk may stray: what a stop on a free spot beside it takes
const ROUTE_WIDTH: f32 = 0.5; // [m]

/// The shortest walk worth making, or counted as going away
const LEAST_STEP: f32 = 0.1; // [m]

/// How many directions the AI looks in for the way to flee
const FLIGHT_DIRECTIONS: usize = 16;

/// The effect that has a hold on a creature, and who laid it
#[derive(Debug, Clone, PartialEq)]
pub struct Compelled {
    pub effect: EffectId,
    pub definition: CompelledDefinition,
    /// Who laid it, if they are still in the world
    pub by: Option<Entity>,
}

impl Compelled {
    fn of(world: &World, instance: &EffectInstance) -> Option<Self> {
        Some(Self {
            definition: instance.effect().compelled.clone()?,
            effect: instance.effect_id.clone(),
            by: instance.applier(world),
        })
    }
}

/// What compels the creature, on its turn or not. Of two, the one laid last holds it
pub fn compelled(world: &World, entity: Entity) -> Option<Compelled> {
    systems::effects::effects(world, entity)
        .values()
        .filter_map(|instance| Compelled::of(world, instance))
        .last()
}

/// What drives the creature now: it is compelled, and this is its turn
pub fn driven(engine_state: &EngineState, entity: Entity) -> Option<Compelled> {
    let encounter = engine_state.encounter_for_entity(entity)?;
    (encounter.current_entity() == entity)
        .then(|| compelled(&engine_state.world, entity))
        .flatten()
}

/// Whose decisions the creature follows now: whoever compels it on a turn it is driven, itself
/// otherwise, and also when they are gone
pub fn decided_by(engine_state: &EngineState, entity: Entity) -> Entity {
    driven(engine_state, entity)
        .and_then(|compelled| compelled.by)
        .unwrap_or(entity)
}

/// Whether the creature is driven under an effect that doesn't let it move at all
pub fn held_in_place(engine_state: &EngineState, entity: Entity) -> bool {
    driven(engine_state, entity)
        .is_some_and(|compelled| compelled.definition.movement == CompelledMovement::None)
}

// -- Actions --

/// Command's Drop
pub fn drop_action() -> ActionId {
    ActionId::new("nat20_core", "action.compelled.drop")
}

/// Command's Grovel
pub fn grovel_action() -> ActionId {
    ActionId::new("nat20_core", "action.compelled.grovel")
}

fn prone() -> EffectId {
    EffectId::new("nat20_core", "effect.condition.prone")
}

/// Why a driven creature can't take the action, if it can't
pub fn refuses_action(
    engine_state: &EngineState,
    entity: Entity,
    action: &ActionId,
    cost: &ResourceAmountMap,
) -> Option<String> {
    if *action == drop_action() && held_weapons(&engine_state.world, entity).is_empty() {
        return Some("there is nothing in its hands".to_string());
    }
    if *action == grovel_action()
        && (systems::effects::has_effect(engine_state, entity, &prone())
            || systems::effects::is_immune(&engine_state.world, entity, &prone()))
    {
        return Some("it is as low as it goes".to_string());
    }
    if cost.contains_key(&ResourceId::new("nat20_core", "resource.reaction")) {
        return None;
    }
    let compelled = driven(engine_state, entity)?;
    (!compelled.definition.actions.contains(action))
        .then(|| "a compelled creature does only what it is compelled to".to_string())
}

/// The weapons in the creature's hands, by the slot each is in
fn held_weapons(world: &World, entity: Entity) -> Vec<EquipmentSlot> {
    let Ok(loadout) = world.get::<&Loadout>(entity) else {
        return Vec::new();
    };
    EquipmentSlot::weapon_slots()
        .iter()
        .filter(|slot| {
            loadout
                .weapon_in_hand(slot)
                .is_some_and(|weapon| weapon.is_held())
        })
        .copied()
        .collect()
}

/// Lets go of every weapon in the creature's hands, which fall at its feet
pub fn drop_held(engine_state: &mut EngineState, entity: Entity) {
    for slot in held_weapons(&engine_state.world, entity) {
        let _ = systems::inventory::drop_item(engine_state, entity, &slot.into());
    }
}

// -- Movement --

/// The walk a driven creature makes of `path`: one toward whoever compels it stops as soon as it
/// is within 5 feet of them
pub fn cut_path(engine_state: &EngineState, entity: Entity, path: PathResult) -> PathResult {
    let Some(source) = approached(engine_state, entity) else {
        return path;
    };
    let mut walked = Vec::new();
    for point in frightened::path_points(&path.taken_path) {
        walked.push(point);
        if is_near(engine_state, entity, &point, source) {
            return PathResult {
                full_path: path.full_path,
                taken_path: WorldPath::new(walked),
            };
        }
    }
    path
}

/// Whether a walk along `path` is refused to a driven creature
pub fn refuses_path(engine_state: &EngineState, entity: Entity, path: &WorldPath) -> bool {
    let Some(compelled) = driven(engine_state, entity) else {
        return false;
    };
    let world = &engine_state.world;
    let ends = (
        systems::geometry::get_foot_position(world, entity),
        compelled
            .by
            .and_then(|source| systems::geometry::get_foot_position(world, source)),
    );
    let (Some(start), Some(source)) = ends else {
        return true;
    };
    match compelled.definition.movement {
        CompelledMovement::None => true,
        CompelledMovement::TowardSource => {
            path.length.get::<meter>() < LEAST_STEP
                || !follows_route(engine_state, entity, path, &source)
        }
        CompelledMovement::AwayFromSource => !goes_away(path, &start, &source),
    }
}

/// Who a driven creature walks toward, if that is its order
fn approached(engine_state: &EngineState, entity: Entity) -> Option<Entity> {
    let compelled = driven(engine_state, entity)?;
    (compelled.definition.movement == CompelledMovement::TowardSource)
        .then_some(compelled.by)
        .flatten()
}

/// Whether the creature, standing at `point`, would be within 5 feet of `source`
fn is_near(
    engine_state: &EngineState,
    entity: Entity,
    point: &Point3<f32>,
    source: Entity,
) -> bool {
    let world = &engine_state.world;
    let shapes = (
        systems::geometry::get_shape_at_point(world, &engine_state.geometry, entity, point),
        systems::geometry::get_shape(world, source),
    );
    let (Some(shape), Some(other)) = shapes else {
        return false;
    };
    parry3d::query::distance(
        &shape.transform,
        shape.shape.as_ref(),
        &other.transform,
        other.shape.as_ref(),
    )
    .is_ok_and(|distance| distance <= Length::new::<foot>(APPROACH_FEET).get::<meter>())
}

/// Whether every point of `path` lies on the shortest route to `source`
fn follows_route(
    engine_state: &EngineState,
    entity: Entity,
    path: &WorldPath,
    source: &Point3<f32>,
) -> bool {
    let Some(route) =
        systems::geometry::path(&engine_state.world, &engine_state.geometry, entity, *source)
    else {
        return false;
    };
    frightened::path_points(path).all(|point| {
        frightened::path_points(&route).any(|on_route| (on_route - point).norm() <= ROUTE_WIDTH)
    })
}

/// Whether `path` ends farther from `source` than it starts and never comes nearer on the way
fn goes_away(path: &WorldPath, start: &Point3<f32>, source: &Point3<f32>) -> bool {
    let from = |point: &Point3<f32>| frightened::flat_distance(point, source);
    path.end()
        .is_some_and(|end| from(end) > from(start) + LEAST_STEP)
        && !frightened::comes_closer(path, start, source)
}

/// Where a driven creature told to approach is to walk to now
pub fn approach_goal(engine_state: &EngineState, entity: Entity) -> Option<Point3<f32>> {
    let source = approached(engine_state, entity)?;
    let goal = systems::geometry::get_foot_position(&engine_state.world, source)?;
    walk_to(engine_state, entity, &goal).map(|_| goal)
}

/// Where a driven creature told to flee gets farthest with the movement it has left
pub fn flight_goal(engine_state: &EngineState, entity: Entity) -> Option<Point3<f32>> {
    let compelled = driven(engine_state, entity)?;
    if compelled.definition.movement != CompelledMovement::AwayFromSource {
        return None;
    }
    let world = &engine_state.world;
    let start = systems::geometry::get_foot_position(world, entity)?;
    let source = systems::geometry::get_foot_position(world, compelled.by?)?;
    let reach = systems::movement::speed(engine_state, entity)
        .remaining_movement()
        .get::<meter>();
    (0..FLIGHT_DIRECTIONS)
        .map(|step| std::f32::consts::TAU * step as f32 / FLIGHT_DIRECTIONS as f32)
        .map(|angle| start + Vector3::new(angle.cos(), 0.0, angle.sin()) * reach)
        .filter_map(|goal| walk_to(engine_state, entity, &goal))
        .max_by(|a, b| {
            frightened::flat_distance(a, &source).total_cmp(&frightened::flat_distance(b, &source))
        })
}

/// Where a walk to `goal` would take the driven creature, if it isn't refused
fn walk_to(engine_state: &EngineState, entity: Entity, goal: &Point3<f32>) -> Option<Point3<f32>> {
    let path = systems::movement::walk(engine_state, entity, goal).ok()?;
    let length = path.taken_path.length.get::<meter>();
    (length >= LEAST_STEP).then(|| path.taken_path.end().copied())?
}

// -- The AI's turn --

/// What an AI that drives the creature has it do next to follow its order, `None` to end its turn
pub fn decide(engine_state: &EngineState, entity: Entity) -> Option<Activity> {
    let goal = approach_goal(engine_state, entity).or_else(|| flight_goal(engine_state, entity));
    if let Some(goal) = goal {
        return Some(Activity::Move { entity, goal });
    }
    let open = systems::actions::available_actions(engine_state, entity);
    let action = driven(engine_state, entity)?
        .definition
        .actions
        .into_iter()
        .find(|action| open.contains_key(action))?;
    let mut builder = ActionBuilder::available(engine_state, entity);
    builder.action(engine_state, &action);
    match builder.build(engine_state) {
        Ok(activity) => Some(activity),
        Err(error) => {
            error!("AI can't have {entity:?} follow its order with {action}: {error:?}");
            None
        }
    }
}
