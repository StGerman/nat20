//! Riding (SRD 5.2.1, CC-BY-4.0, Mounted Combat; nat20-table decision 0183, rules R1 to R4), for
//! a mount its rider controls.
//!
//! - **Mounting and dismounting** are done on the rider's move, each for half their Speed, rounded
//!   down ([`mount`], [`dismount`]). The mount is within 5 feet, at least one size larger, trained
//!   ([`TrainedMount`]) and willing: a friend, and one somebody called carries only its caller.
//! - **The rider is where the mount is**, takes up no space of their own, and is as far from
//!   everybody as the mount is. Told to go somewhere they go on the mount, which spends its own
//!   movement ([`mover`]). So it is the mount that leaves an enemy's reach, never the rider, who
//!   moves without using their movement. One held fast (a Speed of 0) keeps the mount there too.
//! - **The mount has its turn with the rider's**: it starts and ends with it, its place in the
//!   order is passed over, and its one action, a Dash, a Disengage or a Dodge, is taken when the
//!   rider says so ([`direct`]). That holds from the moment it is mounted to the end of the turn
//!   its rider gets off. While the rider is Incapacitated the mount acts for itself.
//! - **Falling off**: when something is about to move the mount against its will, or knocks it or
//!   the rider Prone, the rider makes a DC 10 Dexterity save, with a d4 more in a saddle. One who
//!   fails lands Prone in a free space within 5 feet of the mount; one who makes it stays in the
//!   saddle and is not Prone.
//!
//! Whatever else parts the two ends the ride ([`settle`]).

use hecs::{Entity, World};
use parry3d::na::Point3;
use uom::si::{f32::Length, length::foot};

use crate::{
    components::{
        ability::Ability,
        actions::{action::ActionContext, targeting::TargetInstance},
        d20::D20CheckDC,
        faction::Attitude,
        health::life_state::LifeState,
        id::{ActionId, EffectId, EntityIdentifier, ItemId, ResourceId},
        modifier::{ModifierMap, ModifierSource},
        resource::{ResourceAmount, ResourceAmountMap},
        riding::{DismountReason, HadTurnWith, Riding, TrainedMount},
        saving_throw::SavingThrowKind,
        species::CreatureSize,
        speed::Speed,
        time::TurnBoundary,
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    systems::{self, d20::CheckTerms},
};

/// "a creature that is within 5 feet of you"; "an unoccupied space within 5 feet of the mount"
const BESIDE_FEET: f32 = 5.0;
/// "you must succeed on a DC 10 Dexterity saving throw or fall off"
const STAY_ON_DC: i32 = 10;
/// How far apart the spaces are where a rider may get off, in feet
const STEP_FEET: f32 = 1.0;

/// Why somebody can't mount, get off, or direct the mount now
#[derive(Debug, Clone, PartialEq)]
pub enum RideError {
    /// It was not trained to carry anybody, or is up and about no longer
    NotAMount,
    /// It is not a size larger than the rider
    TooSmall,
    /// It is no friend, or answers to somebody else
    NotWilling,
    /// It is more than 5 feet away
    TooFar,
    /// One of the two rides, or is ridden, already
    Taken,
    NotMounted,
    /// In a fight a rider mounts, gets off and directs the mount on their own turn
    NotRidersTurn {
        current_entity: Entity,
    },
    /// The rider is dead or Incapacitated, or not their own master now
    RiderCant,
    /// The rider has less than half their Speed left, or none at all
    NotEnoughMovement,
    /// There is no free space within 5 feet of the mount
    NoSpace,
    /// The mount has spent its action, or can't act
    NoActionLeft,
    /// Out of a fight there is nothing to direct: it goes where it is ridden
    NoFight,
}

/// What a controlled mount does with its action: "it has only three action options during that
/// turn"
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MountAction {
    Dash,
    Disengage,
    Dodge,
}

impl MountAction {
    fn id(self) -> ActionId {
        let action = match self {
            MountAction::Dash => "action.dash",
            MountAction::Disengage => "action.disengage",
            MountAction::Dodge => "action.dodge",
        };
        ActionId::new("nat20_core", action)
    }
}

fn prone() -> EffectId {
    EffectId::new("nat20_core", "effect.condition.prone")
}

fn saddle() -> ItemId {
    ItemId::new("nat20_core", "item.saddle")
}

// -- Who rides whom --

/// The creature `rider` is on the back of
pub fn mount_of(world: &World, rider: Entity) -> Option<Entity> {
    world
        .get::<&Riding>(rider)
        .ok()
        .and_then(|riding| riding.mount.live_entity(world))
}

/// Whoever is on the back of `mount`
pub fn rider_of(world: &World, mount: Entity) -> Option<Entity> {
    world
        .query::<(Entity, &Riding)>()
        .iter()
        .find(|(_, riding)| riding.mount.live_entity(world) == Some(mount))
        .map(|(rider, _)| rider)
}

/// The creature that walks when `entity` goes somewhere: its mount, or itself
pub fn mover(world: &World, entity: Entity) -> Entity {
    mount_of(world, entity).unwrap_or(entity)
}

/// Whether the two are a rider and the mount under them
pub(crate) fn are_together(world: &World, a: Entity, b: Entity) -> bool {
    mount_of(world, a) == Some(b) || mount_of(world, b) == Some(a)
}

// -- Mounting and dismounting --

/// Whether `rider` can get on `mount` now
pub fn may_mount(
    engine_state: &EngineState,
    rider: Entity,
    mount: Entity,
) -> Result<(), RideError> {
    let world = &engine_state.world;
    may_choose(engine_state, rider)?;
    if world.get::<&TrainedMount>(mount).is_err() || !systems::health::is_alive(world, mount) {
        return Err(RideError::NotAMount);
    }
    let rides = |entity| world.get::<&Riding>(entity).is_ok();
    if rides(rider)
        || rides(mount)
        || rider_of(world, rider).is_some()
        || rider_of(world, mount).is_some()
    {
        return Err(RideError::Taken);
    }
    let size = |entity| {
        world
            .get::<&CreatureSize>(entity)
            .ok()
            .map(|size| (*size).clone())
    };
    if size(mount) <= size(rider) {
        return Err(RideError::TooSmall);
    }
    let willing = match systems::called::called(world, mount) {
        Some(called) => called.caller.live_entity(world) == Some(rider),
        None => systems::factions::mutual_attitude(world, mount, rider) == Attitude::Friendly,
    };
    if !willing {
        return Err(RideError::NotWilling);
    }
    let beside = systems::geometry::distance_between_entities(world, rider, mount)
        .is_some_and(|distance| distance <= Length::new::<foot>(BESIDE_FEET));
    if !beside {
        return Err(RideError::TooFar);
    }
    half_speed(engine_state, rider).map(|_| ())
}

/// `rider` gets on `mount`. In a fight on the rider's turn the mount has its own with it from
/// here on, whatever it was told before
pub fn mount(
    engine_state: &mut EngineState,
    rider: Entity,
    mount: Entity,
) -> Result<(), RideError> {
    may_mount(engine_state, rider, mount)?;
    pay_half_speed(engine_state, rider)?;
    let world = &mut engine_state.world;
    let riding = Riding {
        mount: EntityIdentifier::from_world(world, mount),
        shaken: false,
    };
    let event = Event::new(EventKind::Mounted {
        rider: EntityIdentifier::from_world(world, rider),
        mount: riding.mount,
    });
    systems::helpers::set_component(world, rider, riding);
    if let Some(at) = systems::geometry::get_foot_position(world, mount) {
        systems::geometry::teleport_to(world, rider, &at);
    }
    systems::called::orders::forget(world, mount);
    engine_state.process_event(event);
    let fight = engine_state
        .encounter_for_entity(rider)
        .map(|encounter| *encounter.id());
    if let Some(fight) = fight {
        systems::combat::join_encounter(engine_state, &fight, mount);
        start_turn_of(engine_state, rider, mount);
    }
    // Whoever held on to the rider has lost them
    systems::grapple::end_broken_grapples(engine_state);
    Ok(())
}

/// Where `rider` would get off now: the free space within 5 feet of the mount nearest to
/// `wanted`, or to where they are
pub fn may_dismount(
    engine_state: &EngineState,
    rider: Entity,
    wanted: Option<&Point3<f32>>,
) -> Result<Point3<f32>, RideError> {
    may_choose(engine_state, rider)?;
    let mount = mount_of(&engine_state.world, rider).ok_or(RideError::NotMounted)?;
    half_speed(engine_state, rider)?;
    space_beside(engine_state, rider, mount, wanted).ok_or(RideError::NoSpace)
}

/// `rider` gets off. The mount's turn stays with theirs to its end
pub fn dismount(
    engine_state: &mut EngineState,
    rider: Entity,
    wanted: Option<&Point3<f32>>,
) -> Result<(), RideError> {
    let spot = may_dismount(engine_state, rider, wanted)?;
    pay_half_speed(engine_state, rider)?;
    part(engine_state, rider, DismountReason::Dismounted, Some(&spot));
    Ok(())
}

/// Whether the rider decides for themselves now: on their own turn, if there are turns
fn may_choose(engine_state: &EngineState, rider: Entity) -> Result<(), RideError> {
    if !in_command(engine_state, rider) || systems::compelled::holds(engine_state, rider) {
        return Err(RideError::RiderCant);
    }
    match engine_state.encounter_for_entity(rider) {
        Some(encounter) if encounter.current_entity() != rider => Err(RideError::NotRidersTurn {
            current_entity: encounter.current_entity(),
        }),
        _ => Ok(()),
    }
}

/// Whether the rider is fit to steer a mount
fn in_command(engine_state: &EngineState, rider: Entity) -> bool {
    systems::health::is_alive(&engine_state.world, rider)
        && !systems::actions::is_incapacitated(engine_state, rider)
}

/// "Doing so costs an amount of movement equal to half your Speed (round down)". Out of a fight
/// nobody counts it
fn half_speed(engine_state: &EngineState, rider: Entity) -> Result<Length, RideError> {
    let speed = systems::movement::speed(engine_state, rider);
    // Kept in meters, so what the conversion adds is rounded away first
    let feet = speed.total_speed().get::<foot>().round();
    let half = Length::new::<foot>((feet / 2.0).floor());
    let fights = systems::combat::is_in_combat(engine_state, rider);
    let left = speed.remaining_movement().get::<foot>().round();
    if feet <= 0.0 || fights && left < half.get::<foot>() {
        return Err(RideError::NotEnoughMovement);
    }
    Ok(half)
}

fn pay_half_speed(engine_state: &mut EngineState, rider: Entity) -> Result<(), RideError> {
    let half = half_speed(engine_state, rider)?;
    if systems::combat::is_in_combat(engine_state, rider) {
        systems::helpers::get_component_mut::<Speed>(&mut engine_state.world, rider)
            .record_movement(half);
    }
    Ok(())
}

fn space_beside(
    engine_state: &EngineState,
    rider: Entity,
    mount: Entity,
    wanted: Option<&Point3<f32>>,
) -> Option<Point3<f32>> {
    let at = systems::geometry::get_foot_position(&engine_state.world, mount)?;
    let within = Length::new::<foot>(BESIDE_FEET);
    let wanted = wanted.unwrap_or(&at);
    systems::called::spots(engine_state, mount, wanted, within, STEP_FEET, |ring| {
        ring.into_iter()
            .find(|spot| systems::movement::has_room_at(engine_state, rider, spot))
    })
}

/// The ride is over, and the rider is on `spot` if there is one
fn part(
    engine_state: &mut EngineState,
    rider: Entity,
    reason: DismountReason,
    spot: Option<&Point3<f32>>,
) {
    let Ok(riding) = engine_state.world.remove_one::<Riding>(rider) else {
        return;
    };
    if let Some(spot) = spot {
        systems::geometry::teleport_to(&mut engine_state.world, rider, spot);
    }
    // Parted on the rider's turn, the mount has had its own of this round. Parted on another's,
    // it still has it before it
    if let Some(mount) = riding.mount.live_entity(&engine_state.world)
        && !engine_state.is_turn_of(rider)
    {
        let _ = engine_state.world.remove_one::<HadTurnWith>(mount);
    }
    let event = Event::new(EventKind::Dismounted {
        rider: EntityIdentifier::from_world(&engine_state.world, rider),
        mount: riding.mount,
        reason,
    });
    engine_state.process_event(event);
}

// -- The mount's turn --

/// The action `rider` would have their mount take now
pub fn may_direct(
    engine_state: &EngineState,
    rider: Entity,
    action: MountAction,
) -> Result<ActionData, RideError> {
    may_choose(engine_state, rider)?;
    let world = &engine_state.world;
    let mount = mount_of(world, rider).ok_or(RideError::NotMounted)?;
    if !systems::combat::is_in_combat(engine_state, mount) {
        return Err(RideError::NoFight);
    }
    if systems::actions::is_incapacitated(engine_state, mount)
        || systems::resources::can_afford(world, mount, &one_action()).is_err()
    {
        return Err(RideError::NoActionLeft);
    }
    let mount = EntityIdentifier::from_world(world, mount);
    Ok(ActionData::new(
        mount,
        action.id(),
        ActionContext::empty(),
        ResourceAmountMap::new(),
        vec![TargetInstance::entity(mount)],
    ))
}

/// The mount takes that action with its own, and none of the rider's
pub fn direct(
    engine_state: &mut EngineState,
    rider: Entity,
    action: MountAction,
) -> Result<(), RideError> {
    let action = may_direct(engine_state, rider, action)?;
    let mount = action.actor.id();
    systems::resources::spend(&mut engine_state.world, mount, &one_action())
        .map_err(|_| RideError::NoActionLeft)?;
    let scope = engine_state.scope_id_for_entity(mount);
    let event = Event::new(EventKind::ActionRequested { action });
    engine_state.process_event_scoped(scope, event);
    Ok(())
}

fn one_action() -> ResourceAmountMap {
    ResourceAmountMap::from_iter([(
        ResourceId::new("nat20_core", "resource.action"),
        ResourceAmount::Flat(1),
    )])
}

/// A turn has started. A rider's mount starts its own, unless the rider can't steer it
pub(crate) fn on_turn_start(engine_state: &mut EngineState, entity: Entity) {
    if let Some(mount) = mount_of(&engine_state.world, entity)
        && in_command(engine_state, entity)
    {
        start_turn_of(engine_state, entity, mount);
    }
}

fn start_turn_of(engine_state: &mut EngineState, rider: Entity, mount: Entity) {
    if engine_state.world.get::<&HadTurnWith>(mount).is_ok() {
        return;
    }
    let world = &mut engine_state.world;
    let rider = EntityIdentifier::from_world(world, rider);
    systems::helpers::set_component(world, mount, HadTurnWith { rider });
    systems::combat::advance_time_for(engine_state, mount, TurnBoundary::Start);
}

/// A rider's turn is over, and with it the mount's
pub(crate) fn on_turn_end(engine_state: &mut EngineState, entity: Entity) {
    let world = &engine_state.world;
    let rider = EntityIdentifier::from_world(world, entity);
    let mount = world
        .query::<(Entity, &HadTurnWith)>()
        .iter()
        .find(|(_, had)| had.rider == rider)
        .map(|(mount, _)| mount);
    if let Some(mount) = mount {
        systems::combat::advance_time_for(engine_state, mount, TurnBoundary::End);
    }
}

/// The fight is over for the mount, and what was counted in its rounds with it
pub(crate) fn on_combat_end(world: &mut World, entity: Entity) {
    let _ = world.remove_one::<HadTurnWith>(entity);
}

/// Whether the mount's place in the order is passed over: it has had its turn with its rider's,
/// or will
pub(crate) fn skips_turn(engine_state: &mut EngineState, entity: Entity) -> bool {
    engine_state.world.remove_one::<HadTurnWith>(entity).is_ok()
        || rider_of(&engine_state.world, entity).is_some_and(|rider| {
            systems::combat::is_in_combat(engine_state, rider) && in_command(engine_state, rider)
        })
}

/// Whether nothing about its rider keeps `entity`'s mount where it is: one who can't steer it, or
/// is held fast themselves. Always so for a creature that rides nobody
pub(crate) fn can_ride_on(engine_state: &EngineState, entity: Entity) -> bool {
    mount_of(&engine_state.world, entity).is_none()
        || in_command(engine_state, entity)
            && systems::movement::speed(engine_state, entity).total_speed()
                > Length::new::<foot>(0.0)
}

// -- Falling off --

/// The effect was just laid on `target`: knocked Prone, a rider or a mount shakes the ride
pub(crate) fn on_added(engine_state: &mut EngineState, target: Entity, effect_id: &EffectId) {
    if *effect_id == prone()
        || systems::effects::effect_id_and_children(effect_id).contains(&prone())
    {
        shake(&mut engine_state.world, target);
    }
}

/// Something is about to push or pull `target`
pub(crate) fn on_displaced(engine_state: &mut EngineState, target: Entity) {
    if let Some(rider) = rider_of(&engine_state.world, target) {
        stay_on(engine_state, rider);
    }
}

fn shake(world: &mut World, entity: Entity) {
    let rider = rider_of(world, entity).unwrap_or(entity);
    if let Ok(mut riding) = world.get::<&mut Riding>(rider) {
        riding.shaken = true;
    }
}

/// The rider's save to stay in the saddle
fn stay_on(engine_state: &mut EngineState, rider: Entity) {
    if let Ok(mut riding) = engine_state.world.get::<&mut Riding>(rider) {
        riding.shaken = false;
    }
    let source = ModifierSource::Custom("Falling Off".to_string());
    let dc = D20CheckDC::SavingThrow {
        saving_throw: SavingThrowKind::Ability(Ability::Dexterity),
        dc: ModifierMap::from(source, STAY_ON_DC).evaluate(),
    };
    let saddled = mount_of(&engine_state.world, rider).is_some_and(|mount| {
        systems::inventory::item_count(&engine_state.world, mount, &saddle()) > 0
    });
    let terms = CheckTerms {
        adds: saddled.then(|| (ModifierSource::Item(saddle()), "1d4".parse().unwrap())),
        ..CheckTerms::default()
    };
    let check = systems::d20::check_on(engine_state, rider, &dc, None, terms);
    systems::d20::settle(engine_state, check, move |engine_state, result, dc| {
        if result.is_success(dc) {
            systems::effects::remove_effects_by_id(engine_state, rider, &prone());
        } else {
            fall(engine_state, rider);
        }
    });
}

fn fall(engine_state: &mut EngineState, rider: Entity) {
    let Some(mount) = mount_of(&engine_state.world, rider) else {
        return;
    };
    let spot = space_beside(engine_state, rider, mount, None);
    part(engine_state, rider, DismountReason::Fell, spot.as_ref());
    if !systems::effects::has_effect(engine_state, rider, &prone()) {
        let source = ModifierSource::Custom("Falling Off".to_string());
        systems::effects::add_permanent_effect(engine_state, rider, prone(), &source, None);
    }
}

// -- What parts the two --

/// Ends every ride that is over, and has whoever was shaken make the save
pub(crate) fn settle(engine_state: &mut EngineState) {
    let world = &engine_state.world;
    let mut riders: Vec<Entity> = world
        .query::<(Entity, &Riding)>()
        .iter()
        .map(|(rider, _)| rider)
        .collect();
    riders.sort_by_key(|rider| EntityIdentifier::from_world(world, *rider).uid());
    for rider in riders {
        if let Some(reason) = is_over(&engine_state.world, rider) {
            part(engine_state, rider, reason, None);
            // Into the nearest space that is theirs alone
            systems::movement::to_a_free_spot(engine_state, rider);
        } else if is_shaken(&engine_state.world, rider)
            && !systems::called::waits(engine_state, rider)
        {
            stay_on(engine_state, rider);
        }
    }
}

fn is_shaken(world: &World, rider: Entity) -> bool {
    world
        .get::<&Riding>(rider)
        .is_ok_and(|riding| riding.shaken)
}

fn is_over(world: &World, rider: Entity) -> Option<DismountReason> {
    let is_dead = |entity| {
        world
            .get::<&LifeState>(entity)
            .is_ok_and(|state| *state == LifeState::Dead)
    };
    let Some(mount) = mount_of(world, rider).filter(|mount| !is_dead(*mount)) else {
        return Some(DismountReason::MountGone);
    };
    if is_dead(rider) {
        return Some(DismountReason::Fell);
    }
    let apart = systems::geometry::get_foot_position(world, rider)
        != systems::geometry::get_foot_position(world, mount);
    (apart || systems::engulf::holder(world, rider).is_some()).then_some(DismountReason::TakenAway)
}
