//! The turn of a creature that answers to a caller.
//!
//! [`next_step`] says what it is about now: a walk or an action its order or its terms settle, or
//! a fight, where it attacks as a creature of its kind does. Whoever plays the creature asks
//! again after each step. [`decide`] plays it with one plain attack a turn, for an AI with
//! nothing better.
//!
//! - Told to attack, it goes for the enemy named, or for any.
//! - Told to help, it takes the Help action against the enemy named. Then it comes back toward
//!   its caller if no one would get an Opportunity Attack for it.
//! - Told to go somewhere, it goes there and waits.
//! - Told to heel, it comes back to its caller and guards them.
//! - Told to use its power, it does that first and is on guard after it ([`super::power`]).
//! - Told something in words, it does nothing by itself: whoever plays the turn does what the
//!   words ask, or lets them go ([`super::words`]), as [`decide`] does.
//! - Told nothing, it follows its [`IdleConduct`].
//!
//! It moves as far as that needs, with a Dash if its Speed is too short for it. A creature on
//! guard keeps its action to defend itself.

use hecs::Entity;
use parry3d::na::Point3;
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

use crate::{
    components::{
        actions::{
            action::{Action, ActionKind, ActionPayloadComponent},
            action_builder::{ActionBuilder, ActionBuilderState},
            targeting::EntityFilter,
        },
        activity::Activity,
        called::{Called, Destination, IdleConduct, Order},
        faction::Attitude,
        id::{ActionId, ResourceId},
        resource::{ResourceAmount, ResourceAmountMap},
    },
    engine::{engine_state::EngineState, geometry::WorldPath},
    systems,
};

/// How near its caller, or whoever it was sent to, a creature is by their side
const BY_THE_SIDE_FEET: f32 = 5.0;

/// The shortest walk worth making
const LEAST_STEP: f32 = 0.1; // [m]

/// The mark, in the turn it is made, of the Help its caller told it to give
const HELPED: &str = "called.helped";

/// What a called creature does next on its turn
#[derive(Debug, Clone)]
pub enum Step {
    /// This walk or action
    Take(Activity),
    /// It attacks, as a creature of its kind does
    Fight {
        /// Whom. `None`: any enemy
        quarry: Option<Entity>,
        /// Whether it stays where it is and attacks only what is in reach
        stays: bool,
    },
    /// It is played as it was told, in these words, and nothing here plays it
    Told(String),
    /// Nothing more: its turn is over
    Done,
}

/// What the creature is about now, on its turn in a fight. Those in `spared` have yielded: one
/// with no order doesn't strike back at them
pub fn next_step(engine_state: &mut EngineState, entity: Entity, spared: &[Entity]) -> Step {
    super::orders::drop_spent(engine_state, entity);
    let Some(called) = super::called(&engine_state.world, entity) else {
        return Step::Fight {
            quarry: None,
            stays: false,
        };
    };
    if let Ok(mut on_it) = engine_state.world.get::<&mut Called>(entity) {
        on_it.on_order = called.order.is_some();
    }
    match &called.order {
        Some(Order::Attack { target }) => Step::Fight {
            quarry: target.and_then(|target| target.live_entity(&engine_state.world)),
            stays: false,
        },
        Some(Order::Help { against }) => match against.live_entity(&engine_state.world) {
            Some(against) => help(engine_state, entity, against),
            None => Step::Done,
        },
        Some(Order::Power { at }) => {
            match super::power::on_its_turn(engine_state, entity, &called, at) {
                Some(activity) => Step::Take(activity),
                None => {
                    super::orders::forget(&engine_state.world, entity);
                    guard(engine_state, entity, &called, spared)
                }
            }
        }
        Some(Order::Words { words }) => Step::Told(words.clone()),
        Some(Order::Go { .. }) => come(engine_state, entity).unwrap_or(Step::Done),
        Some(Order::Heel) => match come(engine_state, entity) {
            Some(step) => step,
            None => guard(engine_state, entity, &called, spared),
        },
        None => match called.terms.idle {
            IdleConduct::Nature if called.terms.attacks => Step::Fight {
                quarry: None,
                stays: false,
            },
            IdleConduct::Nature | IdleConduct::Guard => {
                guard(engine_state, entity, &called, spared)
            }
        },
    }
}

/// [`next_step`], with one plain attack where it fights
pub fn decide(engine_state: &mut EngineState, entity: Entity) -> Option<Activity> {
    let mut step = next_step(engine_state, entity, &[]);
    if matches!(step, Step::Told(_)) {
        // There is nobody here who reads words
        super::words::let_go(engine_state, entity);
        step = next_step(engine_state, entity, &[]);
    }
    match step {
        Step::Take(activity) => Some(activity),
        Step::Fight { quarry, stays } => fight(engine_state, entity, quarry, stays),
        Step::Told(_) | Step::Done => None,
    }
}

/// The walk the creature's order asks for, if it asks for one and there is any way left to go
pub(crate) fn where_to(engine_state: &EngineState, entity: Entity) -> Option<Activity> {
    let called = super::called(&engine_state.world, entity)?;
    let goal = match called.order? {
        Order::Go {
            to: Destination::Spot(spot),
        } => spot,
        Order::Go {
            to: Destination::Creature(to),
        } => beside(engine_state, entity, to.live_entity(&engine_state.world)?)?,
        Order::Heel => beside(
            engine_state,
            entity,
            called.caller.live_entity(&engine_state.world)?,
        )?,
        Order::Attack { .. } | Order::Help { .. } | Order::Power { .. } | Order::Words { .. } => {
            return None;
        }
    };
    walk(engine_state, entity, goal).map(|_| Activity::Move { entity, goal })
}

/// On its way where it was told to come or go. `None` once it is there, or can get no nearer
fn come(engine_state: &EngineState, entity: Entity) -> Option<Step> {
    where_to(engine_state, entity)
        .or_else(|| {
            let called = super::called(&engine_state.world, entity)?;
            let left = match called.order? {
                Order::Go {
                    to: Destination::Spot(spot),
                } => way_to(engine_state, entity, spot),
                Order::Go {
                    to: Destination::Creature(to),
                } => way_to_creature(engine_state, entity, to.live_entity(&engine_state.world)?),
                _ => way_to_creature(
                    engine_state,
                    entity,
                    called.caller.live_entity(&engine_state.world)?,
                ),
            };
            (left > LEAST_STEP).then(|| dash(engine_state, entity))?
        })
        .map(Step::Take)
}

fn help(engine_state: &mut EngineState, entity: Entity, against: Entity) -> Step {
    if engine_state.used_this_turn(entity, HELPED) {
        return retreat(engine_state, entity).map_or(Step::Done, Step::Take);
    }
    let action = ActionId::new("nat20_core", "action.help.assist_attack_roll");
    let activity = aimed(engine_state, entity, &action, against, false);
    if matches!(
        activity,
        Some(Activity::Act { .. } | Activity::MoveAndAct { .. })
    ) {
        engine_state.use_once_per_turn(entity, HELPED);
    }
    activity
        // With the action gone on a Dash, the rest of the way
        .or_else(|| {
            let goal = beside(engine_state, entity, against)?;
            walk(engine_state, entity, goal).map(|_| Activity::Move { entity, goal })
        })
        .or_else(|| {
            let far = way_to_creature(engine_state, entity, against) > LEAST_STEP;
            far.then(|| dash(engine_state, entity)).flatten()
        })
        .map_or(Step::Done, Step::Take)
}

/// The walk back to its caller, if nobody gets an Opportunity Attack on the way
fn retreat(engine_state: &EngineState, entity: Entity) -> Option<Activity> {
    let caller = super::caller(&engine_state.world, entity)?;
    let goal = beside(engine_state, entity, caller)?;
    let path = walk(engine_state, entity, goal)?;
    (!provokes(engine_state, entity, &path)).then_some(Activity::Move { entity, goal })
}

fn guard(engine_state: &EngineState, entity: Entity, called: &Called, spared: &[Entity]) -> Step {
    let to_its_side = super::caller(&engine_state.world, entity)
        .and_then(|caller| beside(engine_state, entity, caller))
        .filter(|goal| walk(engine_state, entity, *goal).is_some());
    if let Some(goal) = to_its_side {
        return Step::Take(Activity::Move { entity, goal });
    }
    if called.terms.attacks {
        let assailant = called
            .attacked_by
            .iter()
            .chain(callers_assailants(engine_state, called))
            .filter_map(|by| by.live_entity(&engine_state.world))
            .filter(|by| !spared.contains(by) && is_enemy(engine_state, entity, *by))
            .find(|by| is_in_reach(engine_state, entity, *by));
        if let Some(assailant) = assailant {
            return Step::Fight {
                quarry: Some(assailant),
                stays: true,
            };
        }
    }
    let dodge = ActionId::new("nat20_core", "action.dodge");
    on_itself(engine_state, entity, &dodge).map_or(Step::Done, Step::Take)
}

/// Who attacked the caller, if this is the time to strike at them for it
fn callers_assailants<'a>(
    engine_state: &EngineState,
    called: &'a Called,
) -> &'a [crate::components::id::EntityIdentifier] {
    let alone = called
        .caller
        .live_entity(&engine_state.world)
        .is_some_and(|caller| !super::orders::can_speak(engine_state, caller));
    if alone {
        &called.caller_attacked_by
    } else {
        &[]
    }
}

fn fight(
    engine_state: &EngineState,
    entity: Entity,
    quarry: Option<Entity>,
    stays: bool,
) -> Option<Activity> {
    let quarries = match quarry {
        Some(quarry) => vec![quarry],
        None => enemies(engine_state, entity),
    };
    let attack = quarries
        .iter()
        .find_map(|quarry| attack(engine_state, entity, *quarry, stays));
    if attack.is_some() || stays {
        return attack;
    }
    let goal = beside(engine_state, entity, *quarries.first()?)?;
    match walk(engine_state, entity, goal) {
        Some(_) => Some(Activity::Move { entity, goal }),
        None => dash(engine_state, entity),
    }
}

// -- Whom it fights --

/// The standing enemies in its fight, the nearest first
fn enemies(engine_state: &EngineState, entity: Entity) -> Vec<Entity> {
    let Some(encounter) = engine_state.encounter_for_entity(entity) else {
        return Vec::new();
    };
    let world = &engine_state.world;
    let mut enemies: Vec<(f32, Entity)> = encounter
        .participants(world, &[EntityFilter::All])
        .into_iter()
        .filter(|other| is_enemy(engine_state, entity, *other))
        .filter_map(|other| {
            let distance = systems::geometry::distance_between_entities(world, entity, other)?;
            Some((distance.get::<meter>(), other))
        })
        .collect();
    enemies.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    enemies.into_iter().map(|(_, enemy)| enemy).collect()
}

fn is_enemy(engine_state: &EngineState, entity: Entity, other: Entity) -> bool {
    systems::health::is_alive(&engine_state.world, other)
        && !systems::ethereal::apart(&engine_state.world, entity, other)
        && systems::factions::mutual_attitude(&engine_state.world, entity, other)
            == Attitude::Hostile
}

/// Whether the creature can strike `other` from where it stands, in melee
fn is_in_reach(engine_state: &EngineState, entity: Entity, other: Entity) -> bool {
    let reach = systems::loadout::loadout(&engine_state.world, entity)
        .melee_range()
        .max();
    systems::geometry::distance_between_entities(&engine_state.world, entity, other)
        .is_some_and(|distance| distance <= reach)
        && attack(engine_state, entity, other, true).is_some()
}

// -- What it does --

/// An attack on `quarry`: the first it can make from where it stands, or else the first it can
/// walk to, unless it `stays`
fn attack(
    engine_state: &EngineState,
    entity: Entity,
    quarry: Entity,
    stays: bool,
) -> Option<Activity> {
    let mut attacks: Vec<ActionId> = systems::actions::available_actions(engine_state, entity)
        .into_keys()
        .filter(|action| systems::actions::get_action(action).is_some_and(deals_damage))
        .collect();
    attacks.sort();
    let attacks: Vec<Activity> = attacks
        .iter()
        .filter_map(|action| aimed(engine_state, entity, action, quarry, stays))
        .collect();
    attacks
        .iter()
        .find(|attack| matches!(attack, Activity::Act { .. }))
        .or_else(|| {
            attacks
                .iter()
                .find(|attack| matches!(attack, Activity::MoveAndAct { .. }))
        })
        .or(attacks.first())
        .cloned()
}

pub(super) fn deals_damage(action: &Action) -> bool {
    matches!(action.kind(), ActionKind::Standard { .. })
        && action
            .kind()
            .phases(None)
            .iter()
            .flat_map(|phase| phase.payload.components())
            .any(|component| matches!(component, ActionPayloadComponent::Damage { .. }))
}

/// The action on `target`, with the walk it takes. `None` if it can't be taken, if the creature
/// can come no nearer, or if it `stays` and is out of range
fn aimed(
    engine_state: &EngineState,
    entity: Entity,
    action: &ActionId,
    target: Entity,
    stays: bool,
) -> Option<Activity> {
    let mut builder = ActionBuilder::available(engine_state, entity);
    builder.action(engine_state, action);
    if matches!(builder.state(), Ok(ActionBuilderState::Context { .. })) {
        builder.context_index(&engine_state.world, 0);
    }
    builder.target_entity(engine_state, target);
    let activity = builder.build(engine_state).ok()?;
    match &activity {
        Activity::Act { .. } => Some(activity),
        Activity::MoveAndAct { goal, .. } | Activity::Move { goal, .. } => {
            (!stays && walk(engine_state, entity, *goal).is_some()).then_some(activity)
        }
    }
}

fn on_itself(engine_state: &EngineState, entity: Entity, action: &ActionId) -> Option<Activity> {
    let mut builder = ActionBuilder::available(engine_state, entity);
    builder.action(engine_state, action);
    builder.build(engine_state).ok()
}

/// A Dash, if its movement is spent and its action isn't
fn dash(engine_state: &EngineState, entity: Entity) -> Option<Activity> {
    let left = systems::movement::speed(engine_state, entity).remaining_movement();
    let action = ResourceAmountMap::from_iter([(
        ResourceId::new("nat20_core", "resource.action"),
        ResourceAmount::Flat(1),
    )]);
    let can = left.get::<meter>() <= LEAST_STEP
        && systems::resources::can_afford(&engine_state.world, entity, &action).is_ok();
    let dash = ActionId::new("nat20_core", "action.dash");
    can.then(|| on_itself(engine_state, entity, &dash))
        .flatten()
}

// -- Where it goes --

/// Where to walk to be by `other`'s side. `None` if it is there
fn beside(engine_state: &EngineState, entity: Entity, other: Entity) -> Option<Point3<f32>> {
    (way_to_creature(engine_state, entity, other) > 0.0)
        .then(|| systems::geometry::get_foot_position(&engine_state.world, other))
        .flatten()
}

/// How much farther `other` is than by its side, in meters
fn way_to_creature(engine_state: &EngineState, entity: Entity, other: Entity) -> f32 {
    let side = Length::new::<foot>(BY_THE_SIDE_FEET).get::<meter>();
    systems::geometry::distance_between_entities(&engine_state.world, entity, other)
        .map_or(0.0, |distance| (distance.get::<meter>() - side).max(0.0))
}

fn way_to(engine_state: &EngineState, entity: Entity, spot: Point3<f32>) -> f32 {
    systems::geometry::distance_entity_point(&engine_state.world, entity, spot)
        .map_or(0.0, |distance| distance.get::<meter>())
}

/// The walk the creature would make toward `goal`, if it is any walk at all
fn walk(engine_state: &EngineState, entity: Entity, goal: Point3<f32>) -> Option<WorldPath> {
    if !systems::movement::speed(engine_state, entity).can_move() {
        return None;
    }
    systems::movement::walk(engine_state, entity, &goal)
        .ok()
        .map(|path| path.taken_path)
        .filter(|path| path.length.get::<meter>() > LEAST_STEP)
}

/// Whether the walk gives anybody but a friend an Opportunity Attack
fn provokes(engine_state: &EngineState, entity: Entity, path: &WorldPath) -> bool {
    let Some(encounter) = engine_state.encounter_for_entity(entity) else {
        return false;
    };
    let others = encounter.participants(&engine_state.world, &[EntityFilter::not_dead()]);
    path.points.windows(2).any(|leg| {
        others.iter().any(|other| {
            let world = &engine_state.world;
            systems::factions::mutual_attitude(world, entity, *other) != Attitude::Friendly
                && systems::movement::calculate_opportunity_attack(
                    engine_state,
                    entity,
                    &leg[0],
                    &leg[1],
                    *other,
                )
                .is_some()
        })
    })
}
