//! Creatures called to somebody's side (nat20-table decision 0183): a summoned creature, a
//! familiar, a conjured steed, or one that was there and is swayed to obey for a while.
//!
//! # The call
//!
//! - It has one caller and one source ([`Called`]). It is of its caller's side: every attitude
//!   it has or meets is its caller's ([`side`]). It earns nobody Experience Points.
//! - It appears on the nearest free spot to where it was called, in its caller's sight and
//!   within the distance the call names. With no such spot the call is refused ([`call`]).
//! - Its turn comes right after its caller's with no roll, or at its own Initiative, as its
//!   [`CallTerms`] say ([`acts_after`]). Called in a fight, it acts from its next place in the
//!   order.
//! - It is over at 0 Hit Points, when its time runs out, when its caller dismisses it, and where
//!   its terms say so when they call another or die. Nothing else ends it: not its caller's fall.
//!   What it was given to carry stays on the ground. [`EventKind::CalledGone`] says why, once.
//! - One whose terms say so stays when its time is up, hostile to everybody its stat block is.
//! - One that was there before ([`sway`]) is let go instead: it stays where it is, as it is.
//!
//! The creature leaves the world between two updates and never in the middle of an action
//! ([`settle`]), so whatever brought it down finishes first.
//!
//! # Its turn
//!
//! It obeys its caller ([`orders`]) and, told nothing, does what its terms say ([`turn`]).
//!
//! # Items
//!
//! An item can be the creature it calls ([`item_form`]), and music can sway one that was there
//! ([`music`]).
//!
//! # Without a caller
//!
//! [`enter`] brings a creature nobody called into a fight: beside another one, on its side and
//! right after it in the order, with the Hit Points and the size it is given.

pub mod familiar;
pub mod item_form;
pub mod music;
pub mod orders;
pub mod power;
pub mod turn;
pub mod words;

use hecs::{Entity, World};
use parry3d::na::{Point3, Vector3};
use strum::IntoEnumIterator;
use tracing::debug;
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

use crate::{
    components::{
        actions::{
            action::{
                Action, ActionConditionResolution, ActionPayloadComponent, ActionResult,
                ActionResultComponent,
            },
            targeting::{LineOfSightTrajectory, TargetInstance},
        },
        activity::ActivityState,
        called::{CallDuration, CallTerms, Called, CalledEnd, CalledInitiative, Order, Summon},
        effects::effect::{EffectEntiyReference, EffectInstanceTemplate, EffectLifetimeTemplate},
        faction::{AttitudeOverride, FactionSet},
        health::{hit_points::HitPoints, life_state::LifeState},
        id::{ActionId, ActionVariantId, EffectId, EntityIdentifier, FactionId, ItemId, MonsterId},
        items::{
            equipment::{loadout::Loadout, slots::EquipmentSlot},
            inventory::{Inventory, InventoryItemIdentifier},
        },
        level::ExperienceAwarded,
        modifier::ModifierSource,
        species::CreatureSize,
        time::{TimeDuration, TimeStep, TurnBoundary},
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    entities::{common::place_creature, projectile::ProjectileData},
    registry::registry::MonstersRegistry,
    systems::{
        self,
        geometry::{Pose, RaycastFilter},
        inventory::ItemLocation,
        monsters::SpawnMonsterError,
    },
};

/// How far apart the spots are where a place for a creature is looked for, in feet
const SPOT_STEP_FEET: f32 = 2.5;

/// How far off the walkable ground a spot may lie
const OFF_GROUND: f32 = 0.1; // [m]

/// How high over the ground of a spot it has to be seen
const SEEN_AT: f32 = 0.5; // [m]

/// A creature called out of nowhere
#[derive(Debug, Clone)]
pub struct Call {
    pub caller: Entity,
    pub monster: MonsterId,
    /// The spell, feature or item that calls it
    pub source: ModifierSource,
    pub terms: CallTerms,
    /// Where it should appear. `None`: by its caller
    pub at: Option<Point3<f32>>,
    /// How far from its caller it may appear
    pub within: Length,
}

/// A creature that comes into the world beside another one, on its side, with no caller
#[derive(Debug, Clone)]
pub struct Entrant {
    pub monster: MonsterId,
    /// The creature it comes beside, takes the side of, and acts right after
    pub beside: Entity,
    /// How far from it the entrant may appear
    pub within: Length,
    /// Its Hit Points and their maximum, when they aren't its stat block's
    pub hit_points: Option<u32>,
    /// Its size, when it isn't its stat block's
    pub size: Option<CreatureSize>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CallError {
    Spawn(SpawnMonsterError),
    /// No free spot is near enough
    NoSpace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwayError {
    /// It answers to somebody already
    AlreadyCalled,
}

/// The call the creature answers, if it was called
pub fn called(world: &World, entity: Entity) -> Option<Called> {
    world
        .get::<&Called>(entity)
        .ok()
        .map(|called| (*called).clone())
}

/// Whoever called the creature, while they are in the world
pub fn caller(world: &World, entity: Entity) -> Option<Entity> {
    world.get::<&Called>(entity).ok()?.caller.live_entity(world)
}

/// Everyone who answers to `caller`, the first called first
pub fn called_by(world: &World, caller: Entity) -> Vec<Entity> {
    let mut creatures: Vec<(EntityIdentifier, Entity)> = world
        .query::<(Entity, &Called)>()
        .iter()
        .filter(|(_, called)| called.caller.live_entity(world) == Some(caller))
        .map(|(entity, _)| (EntityIdentifier::from_world(world, entity), entity))
        .collect();
    creatures.sort_by_key(|(identifier, _)| identifier.uid());
    creatures.into_iter().map(|(_, entity)| entity).collect()
}

/// The creature whose friends and enemies this one shares: its caller while they are in the
/// world, itself otherwise
pub fn side(world: &World, entity: Entity) -> Entity {
    caller(world, entity).unwrap_or(entity)
}

/// The creature this one acts right after in a fight, without a roll of its own: whoever called
/// it, or the rider on its back ("The Initiative of a controlled mount changes to match yours")
pub fn acts_after(world: &World, entity: Entity) -> Option<Entity> {
    let after_caller = world
        .get::<&Called>(entity)
        .is_ok_and(|called| called.terms.initiative == CalledInitiative::AfterCaller);
    after_caller
        .then(|| caller(world, entity))
        .flatten()
        .or_else(|| systems::riding::rider_of(world, entity))
}

/// Whether the creature can attack at all: one called on terms that forbid it can't, on its own
/// turn or off it
pub fn can_attack(world: &World, entity: Entity) -> bool {
    world
        .get::<&Called>(entity)
        .map_or(true, |called| called.terms.attacks)
}

/// Whose deed it is, what the creature does now: its caller's when it does as it was told, its
/// own otherwise
pub fn acts_for(world: &World, entity: Entity) -> Entity {
    let on_order = world
        .get::<&Called>(entity)
        .is_ok_and(|called| called.on_order);
    on_order
        .then(|| caller(world, entity))
        .flatten()
        .unwrap_or(entity)
}

// -- Coming --

/// Calls a creature to its caller's side. A call that is refused leaves nothing behind
pub fn call(engine_state: &mut EngineState, call: &Call) -> Result<Entity, CallError> {
    let entity = systems::monsters::spawn(engine_state, &call.monster).map_err(CallError::Spawn)?;
    let changes_form = call.terms.familiar && familiar::take_place(engine_state, entity, call);
    if !changes_form {
        let wanted = call
            .at
            .or_else(|| systems::geometry::get_foot_position(&engine_state.world, call.caller));
        place_by(engine_state, entity, call.caller, wanted, call.within)?;
    }

    if call.terms.familiar {
        familiar::end_earlier(engine_state, call.caller);
    } else if call.terms.one_at_a_time {
        for earlier in called_by(&engine_state.world, call.caller) {
            let same = called(&engine_state.world, earlier)
                .is_some_and(|called| called.source == call.source);
            if same {
                end(engine_state, earlier, CalledEnd::Replaced);
            }
        }
    }

    // Nobody learns anything by defeating it
    systems::helpers::set_component(&mut engine_state.world, entity, ExperienceAwarded);
    take_side_of(&mut engine_state.world, entity, call.caller);
    answer(
        engine_state,
        entity,
        call.caller,
        &call.source,
        &call.terms,
        Some(&call.monster),
    );
    familiar::attend(engine_state, call.caller);
    item_form::leave_hand(engine_state, call);
    join_fight_of(engine_state, entity, call.caller);
    settle(engine_state);
    Ok(entity)
}

/// Makes a creature that is in the world answer to `caller`. When that is over it is let go
pub fn sway(
    engine_state: &mut EngineState,
    caller: Entity,
    entity: Entity,
    source: &ModifierSource,
    terms: &CallTerms,
) -> Result<(), SwayError> {
    if engine_state.world.get::<&Called>(entity).is_ok() {
        return Err(SwayError::AlreadyCalled);
    }
    answer(engine_state, entity, caller, source, terms, None);
    join_fight_of(engine_state, entity, caller);
    Ok(())
}

/// Brings a creature nobody called into the world, and into the fight of the one it comes beside
pub fn enter(engine_state: &mut EngineState, entrant: &Entrant) -> Result<Entity, CallError> {
    let entity = spawn_entrant(engine_state, entrant)?;
    let wanted = systems::geometry::get_foot_position(&engine_state.world, entrant.beside);
    place_by(engine_state, entity, entrant.beside, wanted, entrant.within)?;
    bring_in(engine_state, entity, entrant);
    Ok(entity)
}

/// [`enter`], on the very spot of the creature it comes beside, which is about to leave it
pub(crate) fn enter_in_place(
    engine_state: &mut EngineState,
    entrant: &Entrant,
) -> Result<Entity, CallError> {
    let pose = systems::geometry::get_foot_position(&engine_state.world, entrant.beside)
        .map(|spot| Pose::translation(spot.x, spot.y, spot.z))
        .ok_or(CallError::NoSpace)?;
    let entity = spawn_entrant(engine_state, entrant)?;
    place_creature(engine_state, entity, &pose);
    bring_in(engine_state, entity, entrant);
    Ok(entity)
}

fn spawn_entrant(engine_state: &mut EngineState, entrant: &Entrant) -> Result<Entity, CallError> {
    let entity =
        systems::monsters::spawn(engine_state, &entrant.monster).map_err(CallError::Spawn)?;
    if let Some(size) = &entrant.size {
        systems::helpers::set_component(&mut engine_state.world, entity, size.clone());
    }
    Ok(entity)
}

/// Gives a creature that has its place what the entrant says of it, and joins it to the fight
fn bring_in(engine_state: &mut EngineState, entity: Entity, entrant: &Entrant) {
    if let Some(hit_points) = entrant.hit_points {
        systems::helpers::set_component(
            &mut engine_state.world,
            entity,
            HitPoints::new(hit_points),
        );
    }
    take_side_of(&mut engine_state.world, entity, entrant.beside);
    let fight = engine_state
        .encounter_for_entity(entrant.beside)
        .map(|encounter| *encounter.id());
    if let Some(fight) = fight {
        systems::combat::join_encounter_after(engine_state, &fight, entity, entrant.beside);
    }
}

/// Brings a creature that answers to nobody against `by`: of the side its stat block says, and
/// into their fight at an Initiative of its own
fn come_against(
    engine_state: &mut EngineState,
    monster: &MonsterId,
    by: Entity,
    at: Option<Point3<f32>>,
    within: Length,
) -> Result<Entity, CallError> {
    let entity = systems::monsters::spawn(engine_state, monster).map_err(CallError::Spawn)?;
    let wanted = at.or_else(|| systems::geometry::get_foot_position(&engine_state.world, by));
    place_by(engine_state, entity, by, wanted, within)?;
    join_fight_of(engine_state, entity, by);
    Ok(entity)
}

/// Puts a creature just spawned on the free spot nearest to `wanted`, or takes it out of the
/// world again
fn place_by(
    engine_state: &mut EngineState,
    entity: Entity,
    by: Entity,
    wanted: Option<Point3<f32>>,
    within: Length,
) -> Result<(), CallError> {
    let spot = wanted.and_then(|wanted| free_spot(engine_state, entity, by, &wanted, within));
    let Some(spot) = spot else {
        let _ = engine_state.despawn(entity);
        return Err(CallError::NoSpace);
    };
    place_creature(
        engine_state,
        entity,
        &Pose::translation(spot.x, spot.y, spot.z),
    );
    Ok(())
}

/// Whether there is a spot for the creature at all: what [`call`] would be refused for
pub fn has_room(
    engine_state: &EngineState,
    monster: &MonsterId,
    by: Entity,
    at: Option<Point3<f32>>,
    within: Length,
) -> bool {
    let wanted = at.or_else(|| systems::geometry::get_foot_position(&engine_state.world, by));
    let (Some(wanted), Some(definition)) = (wanted, MonstersRegistry::get(monster)) else {
        return false;
    };
    spots(engine_state, by, &wanted, within, SPOT_STEP_FEET, |ring| {
        ring.into_iter().find(|point| {
            let shape = systems::geometry::creature_shape(&definition.size, point);
            systems::movement::is_free_for(&engine_state.world, &shape)
        })
    })
    .is_some()
}

/// Why the action can't call what it would call. One that rolls for whom it calls needs room for
/// each of them
pub(crate) fn refused_room(
    engine_state: &EngineState,
    actor: Entity,
    action: &ActionId,
    variant: Option<&ActionVariantId>,
    targets: &[TargetInstance],
) -> Option<String> {
    let action = systems::actions::get_action(action)?;
    let at = spot_aimed_at(&engine_state.world, targets);
    let fits = summons(action, variant).into_iter().all(|summon| {
        let monster = summon.monster.clone().or_else(|| {
            familiar::pocketed(&engine_state.world, actor).map(|pocketed| pocketed.monster)
        });
        let within = Length::new::<foot>(summon.within_feet as f32);
        monster.is_none_or(|monster| has_room(engine_state, &monster, actor, at, within))
    });
    (!fits).then(|| "there is no room for it".to_string())
}

/// What the action calls, or may call
fn summons<'a>(action: &'a Action, variant: Option<&ActionVariantId>) -> Vec<&'a Summon> {
    action
        .kind()
        .phases(variant)
        .into_iter()
        .flat_map(|phase| phase.payload.components())
        .flat_map(|component| match component {
            ActionPayloadComponent::Summon(summon) => vec![summon.as_ref()],
            ActionPayloadComponent::Table(table) => {
                table.rows().iter().flat_map(|row| &row.calls).collect()
            }
            _ => Vec::new(),
        })
        .collect()
}

/// The point an action is aimed at, or the place of the corpse it is aimed at
fn spot_aimed_at(world: &World, targets: &[TargetInstance]) -> Option<Point3<f32>> {
    targets.iter().find_map(|target| match target {
        TargetInstance::Point(point) => Some(*point),
        TargetInstance::Entity { entity, .. } => {
            let corpse = entity.live_entity(world)?;
            let dead = world
                .get::<&LifeState>(corpse)
                .is_ok_and(|state| *state == LifeState::Dead);
            dead.then(|| systems::geometry::get_foot_position(world, corpse))
                .flatten()
        }
    })
}

/// What an action's payload calls, to the side of whoever takes the action. `None` when there is
/// no room, or no familiar in the pocket
pub(crate) fn summon(
    engine_state: &mut EngineState,
    action: &ActionData,
    summon: &Summon,
) -> Option<EntityIdentifier> {
    let caller = action.actor.id();
    let within = Length::new::<foot>(summon.within_feet as f32);
    let at = spot_aimed_at(&engine_state.world, &action.targets);
    let entity = match &summon.monster {
        Some(monster) if summon.hostile => come_against(engine_state, monster, caller, at, within),
        Some(monster) => {
            // A spell is the same spell from a scroll
            let item = action
                .context
                .carried_item()
                .or(action.context.worn_item())
                .filter(|_| action.context.spell.is_none());
            let source = item.map_or_else(
                || ModifierSource::Action(action.action_id.clone()),
                |item| ModifierSource::Item(item.clone()),
            );
            let wanted = Call {
                caller,
                monster: monster.clone(),
                source,
                terms: summon.terms.clone(),
                at,
                within,
            };
            call(engine_state, &wanted)
                .inspect(|entity| lay_numbers(engine_state, *entity, action, summon))
        }
        None => familiar::bring_back(engine_state, caller, within)?,
    };
    match entity {
        Ok(entity) => Some(EntityIdentifier::from_world(&engine_state.world, entity)),
        Err(error) => {
            debug!("{}: nothing came: {error:?}", action.action_id);
            None
        }
    }
}

/// Gives the creature just called what it has from the spell that called it
fn lay_numbers(
    engine_state: &mut EngineState,
    entity: Entity,
    action: &ActionData,
    summon: &Summon,
) {
    let level = action.context.spell.as_ref().map_or(0, |spell| spell.level);
    if let Some(hit_points) = summon.hit_points {
        let total = hit_points.base + hit_points.per_spell_level * u32::from(level);
        systems::helpers::set_component(&mut engine_state.world, entity, HitPoints::new(total));
    }
    if let Some(effect) = &summon.lays {
        let template = EffectInstanceTemplate {
            effect_id: effect.clone(),
            lifetime: EffectLifetimeTemplate::Permanent,
            end_condition: None,
            grapple: None,
        };
        systems::effects::add_effect_template(
            engine_state,
            action.actor.id(),
            entity,
            ModifierSource::Action(action.action_id.clone()),
            &template,
            Some(&action.context),
            ActionConditionResolution::Unconditional,
        );
    }
}

/// The free spot nearest to `wanted` that `by` sees and has `within` reach, for a creature of
/// `entity`'s size
pub fn free_spot(
    engine_state: &EngineState,
    entity: Entity,
    by: Entity,
    wanted: &Point3<f32>,
    within: Length,
) -> Option<Point3<f32>> {
    spots(engine_state, by, wanted, within, SPOT_STEP_FEET, |ring| {
        ring.into_iter()
            .find(|point| systems::movement::is_free_spot(engine_state, entity, point))
    })
}

/// What `pick` takes of the rings of spots around `wanted`, the nearest ring first and each
/// `step_feet` from the last: only spots on the ground that `by` sees and has `within` reach
pub(crate) fn spots(
    engine_state: &EngineState,
    by: Entity,
    wanted: &Point3<f32>,
    within: Length,
    step_feet: f32,
    pick: impl Fn(Vec<Point3<f32>>) -> Option<Point3<f32>>,
) -> Option<Point3<f32>> {
    let step = Length::new::<foot>(step_feet).get::<meter>();
    let from = systems::geometry::get_foot_position(&engine_state.world, by)?;
    // Past that, every spot is too far from `by`
    let farthest = within.get::<meter>() + (wanted - from).norm() + step;
    let rings = (farthest / step).ceil() as usize;
    (0..=rings).find_map(|ring| {
        pick(
            ring_around(wanted, ring, step)
                .filter_map(|point| ground_at(engine_state, &point))
                .filter(|point| {
                    is_near(engine_state, by, point, within) && is_seen(engine_state, by, point)
                })
                .collect(),
        )
    })
}

fn ring_around(
    center: &Point3<f32>,
    ring: usize,
    step: f32,
) -> impl Iterator<Item = Point3<f32>> + use<> {
    let center = *center;
    let radius = ring as f32 * step;
    let points = (ring * 8).max(1);
    (0..points).map(move |point| {
        let angle = std::f32::consts::TAU * point as f32 / points as f32;
        center + Vector3::new(radius * angle.cos(), 0.0, radius * angle.sin())
    })
}

/// The ground at the point, if a creature can walk there
fn ground_at(engine_state: &EngineState, point: &Point3<f32>) -> Option<Point3<f32>> {
    let ground = systems::geometry::ground_position(&engine_state.geometry, point)?;
    let walkable = systems::geometry::navmesh_nearest_point(&engine_state.geometry, ground)?;
    let off = Vector3::new(walkable.x - ground.x, 0.0, walkable.z - ground.z).norm();
    (off <= OFF_GROUND).then_some(ground)
}

fn is_near(engine_state: &EngineState, by: Entity, point: &Point3<f32>, within: Length) -> bool {
    systems::geometry::get_shape(&engine_state.world, by)
        .is_some_and(|shape| shape.distance_to_point(point) <= within.get::<meter>())
}

/// Whether nothing but creatures stands between `by` and the point
fn is_seen(engine_state: &EngineState, by: Entity, point: &Point3<f32>) -> bool {
    systems::geometry::line_of_sight_entity_point_filter(
        &engine_state.world,
        &engine_state.geometry,
        by,
        &(point + Vector3::new(0.0, SEEN_AT, 0.0)),
        &LineOfSightTrajectory::Ray,
        &RaycastFilter::World,
    )
    .has_line_of_sight
}

/// Gives the creature the factions and attitudes of another, which it keeps when they are gone
fn take_side_of(world: &mut World, entity: Entity, of: Entity) {
    let factions = world.get::<&FactionSet>(of).ok().map(|set| (*set).clone());
    let overrides = world
        .get::<&AttitudeOverride>(of)
        .ok()
        .map(|overrides| (*overrides).clone());
    if let Some(factions) = factions {
        systems::helpers::set_component(world, entity, factions);
    }
    if let Some(overrides) = overrides {
        systems::helpers::set_component(world, entity, overrides);
    }
}

/// Makes the creature everybody's enemy, its caller's and the other monsters' too
fn turn_on_the_living(world: &mut World, entity: Entity) {
    let faction = FactionId::new("nat20_core", "faction.foes_of_the_living");
    systems::helpers::set_component(world, entity, FactionSet::from([faction]));
    systems::helpers::set_component(world, entity, AttitudeOverride::new());
}

/// `monster` is the stat block of a creature called out of nowhere, `None` for one that was there
fn answer(
    engine_state: &mut EngineState,
    entity: Entity,
    caller: Entity,
    source: &ModifierSource,
    terms: &CallTerms,
    monster: Option<&MonsterId>,
) {
    let world = &mut engine_state.world;
    let caller = EntityIdentifier::from_world(world, caller);
    let called = Called {
        caller,
        source: source.clone(),
        terms: terms.clone(),
        swayed: monster.is_none(),
        monster: monster.cloned(),
        left: match terms.lasts {
            CallDuration::For(duration) => Some(duration),
            _ => None,
        },
        order: None,
        on_order: false,
        attacked_by: Vec::new(),
        caller_attacked_by: Vec::new(),
        came_with: carried(world, entity),
        ending: None,
    };
    systems::helpers::set_component(world, entity, called);
    let event = Event::new(EventKind::CreatureCalled {
        entity: EntityIdentifier::from_world(world, entity),
        caller,
        source: source.clone(),
    });
    engine_state.process_event(event);
}

fn join_fight_of(engine_state: &mut EngineState, entity: Entity, caller: Entity) {
    let fight = engine_state
        .encounter_for_entity(caller)
        .map(|encounter| *encounter.id());
    if let Some(fight) = fight {
        systems::combat::join_encounter(engine_state, &fight, entity);
    }
}

/// Lays `effect` on `target` for that long by its own clock
fn lay_for(
    engine_state: &mut EngineState,
    applier: Entity,
    target: Entity,
    source: &ModifierSource,
    effect: &EffectId,
    duration: TimeDuration,
) {
    let template = EffectInstanceTemplate {
        effect_id: effect.clone(),
        lifetime: EffectLifetimeTemplate::TurnBoundary {
            entity: EffectEntiyReference::Target,
            boundary: TurnBoundary::Start,
            duration,
        },
        end_condition: None,
        grapple: None,
    };
    systems::effects::add_effect_template(
        engine_state,
        applier,
        target,
        source.clone(),
        &template,
        None,
        ActionConditionResolution::Unconditional,
    );
}

// -- Going --

/// Marks the call as over. [`settle`] sees the creature off
pub(crate) fn end(engine_state: &mut EngineState, entity: Entity, reason: CalledEnd) {
    if let Ok(mut called) = engine_state.world.get::<&mut Called>(entity) {
        called.ending.get_or_insert(reason);
    }
}

/// Lets a swayed creature go, and takes a called one out of the world, for an ending core
/// doesn't see: whatever holds it has stopped
pub fn let_go(engine_state: &mut EngineState, entity: Entity) {
    end(engine_state, entity, CalledEnd::LetGo);
    settle(engine_state);
}

/// Dawn, which the caller tells core of
pub(crate) fn on_dawn(engine_state: &mut EngineState) {
    end_all(engine_state, CalledEnd::RanOut, |called| {
        called.terms.lasts == CallDuration::UntilDawn
    });
    settle(engine_state);
}

/// `entity` has finished a Long Rest. The creatures it ends the call of may have rested with it,
/// so they go with the next update and not in the middle of that
pub(crate) fn on_long_rest(engine_state: &mut EngineState, entity: Entity) {
    let uid = EntityIdentifier::from_world(&engine_state.world, entity);
    end_all(engine_state, CalledEnd::Rest, |called| {
        called.terms.lasts == CallDuration::UntilLongRest && called.caller == uid
    });
    familiar::on_long_rest(engine_state, entity);
}

fn end_all(engine_state: &mut EngineState, reason: CalledEnd, over: impl Fn(&Called) -> bool) {
    for called in engine_state.world.query::<&mut Called>().iter() {
        if over(called) {
            called.ending.get_or_insert(reason);
        }
    }
}

/// Time passes for the creature out of a fight
pub(crate) fn on_time(engine_state: &mut EngineState, entity: Entity, step: &TimeStep) {
    if let Ok(mut called) = engine_state.world.get::<&mut Called>(entity)
        && let Some(left) = &mut called.left
    {
        left.decrement(step);
    }
}

/// The creature's turn begins: what it does on words from its caller is done as it was told
pub(crate) fn on_turn_start(engine_state: &mut EngineState, entity: Entity) {
    orders::drop_spent(engine_state, entity);
    if let Ok(mut called) = engine_state.world.get::<&mut Called>(entity) {
        called.on_order = matches!(called.order, Some(Order::Words { .. }));
    }
}

/// The creature's turn is over: so is what it was told for one turn, and who attacked it is
/// forgotten
pub(crate) fn on_turn_end(engine_state: &mut EngineState, entity: Entity) {
    if let Ok(mut called) = engine_state.world.get::<&mut Called>(entity) {
        called.on_order = false;
        called.attacked_by.clear();
        called.caller_attacked_by.clear();
        if called.terms.order_for_one_turn || matches!(called.order, Some(Order::Words { .. })) {
            called.order = None;
        }
        if let Some(left) = &mut called.left {
            *left = TimeDuration::from_seconds(
                (left.as_seconds() - TimeDuration::from_turns(1).as_seconds()).max(0.0),
            );
        }
    }
}

/// An attack somebody made on the creature, or on a caller it protects, whether it hit or not
pub(crate) fn on_action_result(
    engine_state: &mut EngineState,
    actor: Option<&EntityIdentifier>,
    result: &ActionResult,
) {
    let Some(actor) = actor.filter(|actor| **actor != result.target) else {
        return;
    };
    let attacked = result
        .components()
        .iter()
        .any(|component| matches!(component, ActionResultComponent::Damage(_)));
    if !attacked {
        return;
    }
    if let Ok(mut called) = engine_state.world.get::<&mut Called>(result.target.id())
        && !called.attacked_by.contains(actor)
    {
        called.attacked_by.push(*actor);
    }
    for entity in called_by(&engine_state.world, result.target.id()) {
        if let Ok(mut called) = engine_state.world.get::<&mut Called>(entity)
            && called.terms.protects_caller
            && entity != actor.id()
            && !called.caller_attacked_by.contains(actor)
        {
            called.caller_attacked_by.push(*actor);
        }
    }
}

/// Sees off every called creature that is over, and drops the orders that are. Does nothing
/// while an action is under way
pub(crate) fn settle(engine_state: &mut EngineState) {
    let world = &engine_state.world;
    let mut creatures: Vec<Entity> = world
        .query::<(Entity, &Called)>()
        .iter()
        .map(|(entity, _)| entity)
        .collect();
    if creatures.is_empty() || !is_quiet(world) {
        return;
    }
    creatures.sort_by_key(|entity| EntityIdentifier::from_world(world, *entity).uid());
    for entity in creatures {
        orders::drop_spent(engine_state, entity);
        if !waits(engine_state, entity)
            && let Some(reason) = is_over(&engine_state.world, entity)
        {
            see_off(engine_state, entity, reason);
        }
    }
}

/// Whether an event where the creature is still waits to be played out
pub(crate) fn waits(engine_state: &EngineState, entity: Entity) -> bool {
    engine_state
        .scope_for_entity(entity)
        .is_some_and(|scope| !scope.pending_events().is_empty())
}

/// Whether nobody is in the middle of an action, and nothing is in the air
pub(crate) fn is_quiet(world: &World) -> bool {
    world.query::<&ProjectileData>().iter().next().is_none()
        && !world
            .query::<&ActivityState>()
            .iter()
            .any(|activity| activity.is_acting())
}

fn is_over(world: &World, entity: Entity) -> Option<CalledEnd> {
    let called = world.get::<&Called>(entity).ok()?;
    let down = world
        .get::<&HitPoints>(entity)
        .is_ok_and(|hit_points| hit_points.current() == 0);
    if down {
        return Some(CalledEnd::Killed);
    }
    let out_of_time = called.left.is_some_and(|left| left.as_seconds() <= 0.0);
    called
        .ending
        .or(out_of_time.then_some(CalledEnd::RanOut))
        .or_else(|| {
            let caller_dead = called.caller.live_entity(world).is_none_or(|caller| {
                world
                    .get::<&LifeState>(caller)
                    .is_ok_and(|state| *state == LifeState::Dead)
            });
            (called.terms.ends_with_caller && caller_dead).then_some(CalledEnd::CallerDied)
        })
}

fn see_off(engine_state: &mut EngineState, entity: Entity, reason: CalledEnd) {
    let Some(called) = called(&engine_state.world, entity) else {
        return;
    };
    let turns = called.terms.turns_hostile && reason == CalledEnd::RanOut;
    let reason = if turns {
        CalledEnd::TurnedHostile
    } else if called.swayed && reason != CalledEnd::Killed {
        CalledEnd::LetGo
    } else {
        reason
    };
    let stays = called.swayed || turns;
    if !stays {
        put_down(engine_state, entity, called.came_with.clone());
    }
    if called.terms.familiar {
        familiar::leave(engine_state, entity, &called, reason);
    }
    item_form::revert(engine_state, entity, &called, reason);
    let event = Event::new(EventKind::CalledGone {
        entity: EntityIdentifier::from_world(&engine_state.world, entity),
        caller: called.caller,
        source: called.source,
        reason,
    });
    engine_state.process_event(event);
    if turns {
        turn_on_the_living(&mut engine_state.world, entity);
    }
    if stays {
        let _ = engine_state.world.remove_one::<Called>(entity);
    } else {
        let _ = engine_state.despawn(entity);
    }
}

/// Everything the creature has on it
pub(crate) fn carried(world: &World, entity: Entity) -> Vec<ItemId> {
    let mut items: Vec<ItemId> = world
        .get::<&Inventory>(entity)
        .map(|inventory| inventory.items().to_vec())
        .unwrap_or_default();
    if let Ok(loadout) = world.get::<&Loadout>(entity) {
        items.extend(EquipmentSlot::iter().filter_map(|slot| loadout.item_in_slot(&slot).cloned()));
    }
    items
}

/// Leaves what the creature was given on the ground. What it `came_with` goes with it
fn put_down(engine_state: &mut EngineState, entity: Entity, came_with: Vec<ItemId>) {
    let mut own = came_with;
    let mut given = Vec::new();
    for item in carried(&engine_state.world, entity) {
        match own.iter().position(|own| *own == item) {
            Some(index) => {
                own.swap_remove(index);
            }
            None => given.push(item),
        }
    }
    for item in given {
        let world = &engine_state.world;
        let slot = world.get::<&Loadout>(entity).ok().and_then(|loadout| {
            EquipmentSlot::iter().find(|slot| loadout.item_in_slot(slot) == Some(&item))
        });
        let index = world.get::<&Inventory>(entity).ok().and_then(|inventory| {
            inventory
                .items()
                .iter()
                .position(|carried| *carried == item)
        });
        let location = index
            .map(|index| ItemLocation::Inventory(InventoryItemIdentifier::Index(index)))
            .or(slot.map(ItemLocation::Equipped));
        if let Some(location) = location {
            let _ = systems::inventory::drop_item(engine_state, entity, &location);
        }
    }
}
