//! What a caller tells a creature that answers to them ([`give`]), and how they send it away
//! ([`dismiss`]).
//!
//! In a fight both are done on the caller's own turn, for what the call's terms say they cost.
//! Out of a fight they cost nothing. An order stands until the caller gives another, until the
//! creature it is about is down or gone, or until the caller is Incapacitated or dead
//! ([`drop_spent`]). One in the caller's own words is for the creature's next turn only
//! ([`super::words`]). How it is carried out is [`super::turn`]'s.

use hecs::{Entity, World};
use uom::si::{f32::Length, length::foot};

use crate::{
    components::{
        activity::Activity,
        called::{Called, CalledEnd, Destination, Order, OrderEnd},
        faction::Attitude,
        health::hit_points::HitPoints,
        id::{EntityIdentifier, ResourceId},
        resource::ResourceAmountMap,
    },
    engine::{
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    systems::{
        self,
        called::{power, words},
    },
};

/// Why a caller can't tell a creature that now, or send it away
#[derive(Debug, Clone, PartialEq)]
pub enum OrderError {
    /// The creature doesn't answer to them
    NotItsCaller,
    /// They are Incapacitated or dead, or not their own master now
    CallerCant,
    /// In a fight a creature is told what to do on its caller's turn
    NotCallersTurn {
        current_entity: Entity,
    },
    /// Somebody rides it: it goes where they steer it, and does what the rider has it do
    Ridden,
    /// The creature is farther off than the terms of the call allow
    TooFar,
    /// It has no power of its own, or has used it
    NoPower,
    /// It can't attack
    DoesNotAttack,
    /// Out of a fight there are no turns to spend on words
    NoFight,
    /// Its caller has told a creature something in words on this turn already
    ToldAlready,
    /// An order in words takes 1 to 25 of them. How many these are
    WrongLength(usize),
    /// Whoever the order is about is down, gone, or the wrong creature for it
    WrongTarget,
    /// The terms of the call don't let them send it away
    NotDismissed,
    /// It has no Reaction to take
    NoReaction,
    NotEnoughResources(Vec<ResourceId>),
}

/// Whether `caller` can tell the creature that now
pub fn may_give(
    engine_state: &EngineState,
    caller: Entity,
    entity: Entity,
    order: &Order,
) -> Result<(), OrderError> {
    let called = may_command(engine_state, caller, entity)?;
    is_within(engine_state, caller, entity, called.terms.order_within_feet)?;
    if let Order::Power { at } = order {
        power::may_use(engine_state, entity, &called, at)?;
    } else if systems::riding::rider_of(&engine_state.world, entity).is_some() {
        return Err(OrderError::Ridden);
    }
    if matches!(order, Order::Attack { .. }) && !called.terms.attacks {
        return Err(OrderError::DoesNotAttack);
    }
    if let Order::Words { words } = order {
        words::may_tell(engine_state, caller, words)?;
    }
    if !is_about_somebody(&engine_state.world, entity, order) {
        return Err(OrderError::WrongTarget);
    }
    can_afford(engine_state, caller, &called.terms.order_cost)
}

/// Tells the creature what to do from now on. Out of a fight it goes where it is told at once, and
/// uses its power at once, as it does with a rider. A refusal changes nothing
pub fn give(
    engine_state: &mut EngineState,
    caller: Entity,
    entity: Entity,
    order: Order,
) -> Result<(), OrderError> {
    may_give(engine_state, caller, entity, &order)?;
    if let Order::Power { at } = &order
        && power::is_at_once(engine_state, entity)
    {
        return give_at_once(engine_state, caller, entity, *at);
    }
    let world = &mut engine_state.world;
    let (cost, by) = {
        let mut called = world
            .get::<&mut Called>(entity)
            .map_err(|_| OrderError::NotItsCaller)?;
        called.order = Some(order.clone());
        (called.terms.order_cost.clone(), called.caller)
    };
    let event = Event::new(EventKind::OrderGiven {
        entity: EntityIdentifier::from_world(world, entity),
        caller: by,
        order,
    });
    pay(engine_state, caller, &cost)?;
    if matches!(
        event.kind,
        EventKind::OrderGiven {
            order: Order::Words { .. },
            ..
        }
    ) {
        words::told(engine_state, caller);
    }
    engine_state.process_event(event);
    if !systems::combat::is_in_combat(engine_state, entity) {
        walk_at_once(engine_state, entity);
    }
    Ok(())
}

/// The creature uses its power while its caller speaks, and is about what it was about before
fn give_at_once(
    engine_state: &mut EngineState,
    caller: Entity,
    entity: Entity,
    at: Destination,
) -> Result<(), OrderError> {
    let called = may_command(engine_state, caller, entity)?;
    let action = power::may_use(engine_state, entity, &called, &at)?;
    pay(engine_state, caller, &called.terms.order_cost)?;
    let event = Event::new(EventKind::OrderGiven {
        entity: action.actor,
        caller: called.caller,
        order: Order::Power { at },
    });
    engine_state.process_event(event);
    power::use_now(engine_state, action);
    Ok(())
}

/// Whether `caller` can send the creature away now
pub fn may_dismiss(
    engine_state: &EngineState,
    caller: Entity,
    entity: Entity,
) -> Result<(), OrderError> {
    let dismissal = may_command(engine_state, caller, entity)?
        .terms
        .dismissal
        .ok_or(OrderError::NotDismissed)?;
    is_within(engine_state, caller, entity, dismissal.within_feet)?;
    can_afford(engine_state, caller, &dismissal.cost)
}

/// Sends the creature away: it is gone, or let go if it was there before the call
pub fn dismiss(
    engine_state: &mut EngineState,
    caller: Entity,
    entity: Entity,
) -> Result<(), OrderError> {
    may_dismiss(engine_state, caller, entity)?;
    let cost = super::called(&engine_state.world, entity)
        .and_then(|called| called.terms.dismissal)
        .map(|dismissal| dismissal.cost)
        .unwrap_or_default();
    pay(engine_state, caller, &cost)?;
    super::end(engine_state, entity, CalledEnd::Dismissed);
    super::settle(engine_state);
    Ok(())
}

/// Whatever the creature was told, it is about that no longer
pub(crate) fn forget(world: &World, entity: Entity) {
    if let Ok(mut called) = world.get::<&mut Called>(entity) {
        called.order = None;
    }
}

/// Forgets the creature's order if it is over
pub(crate) fn drop_spent(engine_state: &mut EngineState, entity: Entity) {
    let Some(called) = super::called(&engine_state.world, entity) else {
        return;
    };
    let Some(order) = &called.order else {
        return;
    };
    let heeded = called
        .caller
        .live_entity(&engine_state.world)
        .is_some_and(|caller| can_speak(engine_state, caller));
    let is_done =
        matches!(order, Order::Power { .. }) && !power::is_left(engine_state, entity, &called);
    if is_done {
        forget(&engine_state.world, entity);
    } else if !heeded {
        end(engine_state, entity, OrderEnd::CallerDown);
    } else if matches!(order, Order::Words { .. })
        && !systems::combat::is_in_combat(engine_state, entity)
    {
        // The fight is over, and the turn they were for never came
        end(engine_state, entity, OrderEnd::Undone);
    } else if !is_about_somebody(&engine_state.world, entity, order) {
        end(engine_state, entity, OrderEnd::ObjectGone);
    }
}

/// Ends the creature's order and says why in the log
pub(super) fn end(engine_state: &mut EngineState, entity: Entity, reason: OrderEnd) {
    let over = {
        let Ok(mut called) = engine_state.world.get::<&mut Called>(entity) else {
            return;
        };
        called.order.take().map(|order| (called.caller, order))
    };
    if let Some((caller, order)) = over {
        let event = Event::new(EventKind::OrderOver {
            entity: EntityIdentifier::from_world(&engine_state.world, entity),
            caller,
            order,
            reason,
        });
        engine_state.process_event(event);
    }
}

/// Neither Incapacitated nor dead
pub(super) fn can_speak(engine_state: &EngineState, caller: Entity) -> bool {
    systems::health::is_alive(&engine_state.world, caller)
        && !systems::actions::is_incapacitated(engine_state, caller)
}

pub(super) fn may_command(
    engine_state: &EngineState,
    caller: Entity,
    entity: Entity,
) -> Result<Called, OrderError> {
    let called = super::called(&engine_state.world, entity)
        .filter(|called| {
            called.ending.is_none()
                && called.caller.live_entity(&engine_state.world) == Some(caller)
        })
        .ok_or(OrderError::NotItsCaller)?;
    if !can_speak(engine_state, caller) || systems::compelled::holds(engine_state, caller) {
        return Err(OrderError::CallerCant);
    }
    if let Some(encounter) = engine_state.encounter_for_entity(caller)
        && encounter.current_entity() != caller
    {
        return Err(OrderError::NotCallersTurn {
            current_entity: encounter.current_entity(),
        });
    }
    Ok(called)
}

pub(super) fn is_within(
    engine_state: &EngineState,
    caller: Entity,
    entity: Entity,
    feet: Option<f32>,
) -> Result<(), OrderError> {
    let Some(feet) = feet else {
        return Ok(());
    };
    let near = systems::geometry::distance_between_entities(&engine_state.world, caller, entity)
        .is_some_and(|distance| distance <= Length::new::<foot>(feet));
    near.then_some(()).ok_or(OrderError::TooFar)
}

/// Whether the order is still about somebody: an enemy that stands, for one against an enemy, and
/// a creature that is there, up or down, for one that goes to it
fn is_about_somebody(world: &World, entity: Entity, order: &Order) -> bool {
    let is_standing_enemy = |enemy: &EntityIdentifier| {
        enemy
            .live_entity(world)
            .is_some_and(|enemy| is_standing_enemy(world, entity, enemy))
    };
    match order {
        Order::Attack { target } => target.as_ref().is_none_or(is_standing_enemy),
        Order::Help { against } => is_standing_enemy(against),
        Order::Go {
            to: Destination::Creature(to),
        } => to.live_entity(world).is_some_and(|to| to != entity),
        Order::Power {
            at: Destination::Creature(at),
        } => at.live_entity(world).is_some(),
        Order::Go {
            to: Destination::Spot(_),
        }
        | Order::Power {
            at: Destination::Spot(_),
        }
        | Order::Words { .. }
        | Order::Heel => true,
    }
}

pub(super) fn is_standing_enemy(world: &World, entity: Entity, enemy: Entity) -> bool {
    let up = world
        .get::<&HitPoints>(enemy)
        .is_ok_and(|hit_points| hit_points.current() > 0);
    up && systems::factions::mutual_attitude(world, entity, enemy) != Attitude::Friendly
}

/// Out of a fight nothing is paid, as for a check made with an action
pub(super) fn can_afford(
    engine_state: &EngineState,
    caller: Entity,
    cost: &ResourceAmountMap,
) -> Result<(), OrderError> {
    if !systems::combat::is_in_combat(engine_state, caller) {
        return Ok(());
    }
    systems::resources::can_afford(&engine_state.world, caller, cost)
        .map_err(OrderError::NotEnoughResources)
}

pub(super) fn pay(
    engine_state: &mut EngineState,
    caller: Entity,
    cost: &ResourceAmountMap,
) -> Result<(), OrderError> {
    if !systems::combat::is_in_combat(engine_state, caller) {
        return Ok(());
    }
    systems::resources::spend(&mut engine_state.world, caller, cost)
        .map_err(|_| OrderError::NotEnoughResources(cost.keys().cloned().collect()))
}

/// Out of a fight there is no turn to wait for
fn walk_at_once(engine_state: &mut EngineState, entity: Entity) {
    systems::movement::recharge_movement(&mut engine_state.world, entity);
    if let Some(Activity::Move { entity, goal }) = super::turn::where_to(engine_state, entity) {
        let _ = engine_state.submit_activity(Activity::Move { entity, goal });
    }
}
