//! Things with a place: what a spell or an item puts on the map that is no creature (SRD 5.2.1).
//!
//! - Spiritual Weapon: "The force appears within range in a space of your choice, and you can
//!   immediately make one melee spell attack against one creature within 5 feet of the force
//!   \[...\] As a Bonus Action on your later turns, you can move the force up to 20 feet and
//!   repeat the attack against a creature within 5 feet of it."
//! - Flaming Sphere: "Any creature that ends its turn within 5 feet of the sphere makes a
//!   Dexterity saving throw \[...\] As a Bonus Action, you can move the sphere up to 30 feet
//!   \[...\] If you move the sphere into a creature's space, that creature makes the save against
//!   the sphere, and the sphere stops moving for the turn."
//! - The A5E Listening Quills: "the quill attacks once per round at the end of your turn."
//!
//! A thing is an effect on its owner ([`ThingDefinition`]) whose instance says where it is, so it
//! goes when the effect does. It has no Hit Points and no turn, takes up nobody's space, and
//! nothing targets it. It goes along the ground, around walls, past the creatures in its way, and
//! an attack it makes is its owner's: made with the owner's numbers and sight.

use hecs::{Entity, World};
use parry3d::na::Point3;
use tracing::debug;
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

use crate::{
    components::{
        actions::{
            action::{
                ActionCondition, ActionConditionResolution, ActionContext, ActionPayloadComponent,
                ActionResult, ActionResultComponent, DamageFunction, DamageResult,
            },
            targeting::TargetInstance,
        },
        called::CalledEnd,
        d20::{D20CheckDC, D20CheckResult},
        effects::{
            effect::{EffectInstance, EffectInstanceId},
            effect_manager::EffectManager,
            thing::{Thing, ThingDefinition, ThingHunt, ThingLost},
        },
        id::{ActionId, EffectId, EntityIdentifier},
        resource::ResourceAmountMap,
        spells::spell::SpellFlag,
        vision::LightLevel,
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
        geometry::WorldPath,
    },
    registry::registry::{EffectsRegistry, SpellsRegistry},
    systems::{self, geometry::ShapeTransform},
};

/// How finely a thing's way is walked, and how far apart the places tried for a new one are
const STEP_FEET: f32 = 1.0;
/// The least room a new thing leaves to the creatures around it, so that it stands beside one
const ROOM_FEET: f32 = 1.0;
/// Rounding in a measured distance
const SLACK_FEET: f32 = 0.1;

/// A thing in the world
#[derive(Debug, Clone)]
pub struct Placed {
    pub owner: Entity,
    pub instance: EffectInstanceId,
    pub effect: EffectId,
    pub thing: Thing,
}

impl Placed {
    pub fn definition(&self) -> &'static ThingDefinition {
        EffectsRegistry::get(&self.effect)
            .and_then(|effect| effect.thing.as_ref())
            .expect("an effect with a place is a thing")
    }
}

/// Every thing in the world, in the same order each time
pub fn things(world: &World) -> Vec<Placed> {
    let mut things: Vec<Placed> = world
        .query::<(Entity, &EffectManager)>()
        .iter()
        .flat_map(|(owner, effects)| {
            effects
                .iter()
                .filter_map(|(instance, effect)| {
                    Some(Placed {
                        owner,
                        instance: *instance,
                        effect: effect.effect_id.clone(),
                        thing: effect.thing.clone()?,
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect();
    things.sort_by_key(|placed| placed.owner);
    things
}

/// The things `owner` has in the world
pub fn things_of(world: &World, owner: Entity) -> Vec<Placed> {
    let mut things = things(world);
    things.retain(|placed| placed.owner == owner);
    things
}

/// How far `entity` is from the thing's side; `None` for a creature that is nowhere
pub fn feet_from(world: &World, placed: &Placed, entity: Entity) -> Option<f32> {
    let shape = systems::geometry::get_shape(world, entity)?;
    Some(feet_between(
        &shape,
        &placed.thing.at,
        placed.definition().diameter_feet,
    ))
}

fn feet_between(shape: &ShapeTransform, at: &Point3<f32>, diameter_feet: u32) -> f32 {
    let feet = Length::new::<meter>(shape.distance_to_point(at)).get::<foot>();
    (feet - diameter_feet as f32 / 2.0).max(0.0)
}

/// The brightest light a thing sheds on `entity`
pub(crate) fn light_on(world: &World, entity: Entity) -> Option<LightLevel> {
    things(world)
        .iter()
        .filter_map(|placed| {
            let light = placed.definition().light?;
            light.light_at(feet_from(world, placed, entity)?)
        })
        .max()
}

// -- Coming and going --

/// Puts the thing `instance` on `owner` is in the world, where `action` was aimed
pub(crate) fn appear(
    engine_state: &mut EngineState,
    owner: Entity,
    instance: &EffectInstanceId,
    action: &ActionData,
) {
    let definition = systems::effects::effects(&engine_state.world, owner)
        .get(instance)
        .and_then(|effect| effect.effect().thing.clone());
    let (Some(definition), Some(target)) = (definition, action.targets.first()) else {
        return;
    };
    let Some(wanted) = aimed_point(&engine_state.world, target) else {
        return;
    };
    let range = systems::actions::targeting_context_data(&engine_state.world, action)
        .range
        .max();
    let at = spot(
        engine_state,
        owner,
        &wanted,
        range,
        definition.diameter_feet,
    )
    .unwrap_or(wanted);
    let set_on = match target {
        TargetInstance::Entity { entity, .. } => Some(*entity),
        TargetInstance::Point(_) => None,
    };
    put(engine_state, owner, instance, Thing { at, set_on });
}

fn aimed_point(world: &World, target: &TargetInstance) -> Option<Point3<f32>> {
    match target {
        TargetInstance::Entity { entity, .. } => {
            systems::geometry::get_foot_position(world, entity.id())
        }
        TargetInstance::Point(point) => Some(*point),
    }
}

/// The free place nearest `wanted` that `owner` sees within `range`; of several as near, the one
/// farthest from `owner`
fn spot(
    engine_state: &EngineState,
    owner: Entity,
    wanted: &Point3<f32>,
    range: Length,
    diameter_feet: u32,
) -> Option<Point3<f32>> {
    let world = &engine_state.world;
    let from = systems::geometry::get_foot_position(world, owner)?;
    let creatures: Vec<ShapeTransform> = systems::geometry::creature_shapes(world);
    systems::called::spots(engine_state, owner, wanted, range, STEP_FEET, |ring| {
        ring.into_iter()
            .filter(|point| {
                creatures
                    .iter()
                    .all(|shape| feet_between(shape, point, diameter_feet) >= ROOM_FEET)
            })
            .max_by(|a, b| (a - from).norm().total_cmp(&(b - from).norm()))
    })
}

/// Keeps the thing's new place, and logs it
fn put(engine_state: &mut EngineState, owner: Entity, instance: &EffectInstanceId, thing: Thing) {
    let to = thing.at;
    let Some(effect) =
        systems::effects::effects_mut(&mut engine_state.world, owner).get_mut(instance)
    else {
        return;
    };
    let before = effect.thing.replace(thing).map(|thing| thing.at);
    let effect = effect.effect_id.clone();
    if before == Some(to) {
        return;
    }
    let owner = EntityIdentifier::from_world(&engine_state.world, owner);
    engine_state.process_event(Event::new(EventKind::ThingMoved {
        owner,
        thing: effect,
        instance: *instance,
        from: before,
        to,
    }));
}

/// The effect is over, and the thing is gone with it
pub(crate) fn log_end(engine_state: &mut EngineState, owner: Entity, effect: &EffectInstance) {
    let Some(thing) = &effect.thing else {
        return;
    };
    let held = effect.spell.as_ref().is_some_and(|spell| {
        SpellsRegistry::get(&spell.id).is_some_and(|spell| spell.has_flag(SpellFlag::Concentration))
    });
    let reason = if held && !effect.is_expired() {
        CalledEnd::Concentration
    } else {
        CalledEnd::RanOut
    };
    let owner = EntityIdentifier::from_world(&engine_state.world, owner);
    engine_state.process_event(Event::new(EventKind::ThingGone {
        owner,
        thing: effect.effect_id.clone(),
        instance: effect.instance_id,
        at: thing.at,
        reason,
    }));
}

// -- Moving it --

/// Before an action's phases: if the action moves a thing of its maker's, moves it. Whether the
/// action goes on: a thing that did not get to the creature it was sent at does nothing there
pub(crate) fn get_there(engine_state: &mut EngineState, action: &ActionData) -> bool {
    let owner = action.actor.id();
    let moved = things_of(&engine_state.world, owner)
        .into_iter()
        .find_map(|placed| {
            let moved_by = placed.definition().moved_by.as_ref()?;
            (moved_by.action == action.action_id).then_some((placed, moved_by))
        });
    let (Some((placed, moved_by)), Some(target)) = (moved, action.targets.first()) else {
        return true;
    };
    go(
        engine_state,
        &placed,
        target,
        Some(moved_by.feet),
        moved_by.stops_within_feet,
    )
}

/// Takes the thing up to `feet` of the way to `target`, no nearer to a creature than `within`
/// feet. Whether it got there
fn go(
    engine_state: &mut EngineState,
    placed: &Placed,
    target: &TargetInstance,
    feet: Option<u32>,
    within: u32,
) -> bool {
    let from = placed.thing.at;
    let Some(goal) = aimed_point(&engine_state.world, target) else {
        return false;
    };
    let shape = match target {
        TargetInstance::Entity { entity, .. } => {
            systems::geometry::get_shape(&engine_state.world, entity.id())
        }
        TargetInstance::Point(_) => None,
    };
    let diameter = placed.definition().diameter_feet;
    let is_there = |point: &Point3<f32>| {
        shape
            .as_ref()
            .is_some_and(|shape| feet_between(shape, point, diameter) <= within as f32 + SLACK_FEET)
    };
    if is_there(&from) {
        return true;
    }
    let Some(mut path) = systems::geometry::path_point_point(&engine_state.geometry, from, goal)
    else {
        return false;
    };
    if let Some(feet) = feet {
        path = path.trim_to_length(Length::new::<foot>(feet as f32));
    }
    let arrival = along(&path).find(|point| is_there(point));
    let there = arrival.is_some() || shape.is_none();
    let Some(at) = arrival.or(path.end().copied()) else {
        return false;
    };
    let thing = Thing {
        at,
        set_on: placed.thing.set_on,
    };
    put(engine_state, placed.owner, &placed.instance, thing);
    there
}

/// The points a thing passes on its way, its end the last
fn along(path: &WorldPath) -> impl Iterator<Item = Point3<f32>> + '_ {
    let steps = (path.length.get::<foot>() / STEP_FEET).ceil() as usize;
    (0..=steps).filter_map(|step| {
        path.point_at_distance(Length::new::<foot>(step as f32 * STEP_FEET).min(path.length))
    })
}

// -- What it does by itself --

/// `entity` ends its turn: what it stands beside burns it, then what it set on somebody strikes
pub(crate) fn on_turn_end(engine_state: &mut EngineState, entity: Entity) {
    for placed in things(&engine_state.world) {
        let Some(turn_end) = &placed.definition().at_turn_end else {
            continue;
        };
        let near = feet_from(&engine_state.world, &placed, entity)
            .is_some_and(|feet| feet <= turn_end.within_feet as f32 + SLACK_FEET);
        if near {
            act(engine_state, &placed, entity, &turn_end.action, None);
        }
    }
    for placed in things_of(&engine_state.world, entity) {
        if let Some(hunt) = &placed.definition().hunts {
            strike(engine_state, &placed, hunt);
        }
    }
}

/// The thing goes to the creature it was set on, however far that is, and attacks it
fn strike(engine_state: &mut EngineState, placed: &Placed, hunt: &ThingHunt) {
    let quarry = placed
        .thing
        .set_on
        .and_then(|quarry| quarry.live_entity(&engine_state.world));
    let Some(quarry) =
        quarry.filter(|quarry| systems::health::is_alive(&engine_state.world, *quarry))
    else {
        return;
    };
    let target = TargetInstance::entity(EntityIdentifier::from_world(&engine_state.world, quarry));
    if go(engine_state, placed, &target, None, 0) {
        act(
            engine_state,
            placed,
            quarry,
            &hunt.action,
            hunt.lost_on_1.as_ref(),
        );
    }
}

/// The thing's owner makes `action` against `target` through it, out of turn and for nothing, so
/// its roll and its damage are resolved here and not by the action's timeline
fn act(
    engine_state: &mut EngineState,
    placed: &Placed,
    target: Entity,
    action_id: &ActionId,
    lost_on_1: Option<&ThingLost>,
) {
    let Some(action) = systems::actions::get_action(action_id) else {
        debug!("{action_id}, which a thing makes, is not in the registry");
        return;
    };
    let world = &engine_state.world;
    let owner = placed.owner;
    let context = ActionContext {
        spell: systems::effects::effects(world, owner)
            .get(&placed.instance)
            .and_then(|effect| effect.spell.clone()),
        ..ActionContext::empty()
    };
    let allowed = systems::actions::targeting_context(world, owner, action_id, &context)
        .allowed_target(engine_state, target, Some(owner));
    if allowed.is_err() {
        return;
    }
    let made = ActionData::new(
        EntityIdentifier::from_world(world, owner),
        action_id.clone(),
        context.clone(),
        ResourceAmountMap::new(),
        vec![TargetInstance::entity(EntityIdentifier::from_world(
            world, target,
        ))],
    );
    for phase in action.kind.phases(None) {
        let roll = match &phase.condition {
            ActionCondition::SavingThrow(save) => {
                let dc = save(&engine_state.world, owner, &context);
                systems::d20::check_with_action(engine_state, target, &dc, Some(action_id))
            }
            ActionCondition::AttackRoll(attack) => {
                let (source, mut check) = attack(&engine_state.world, owner, target, &context);
                check.set_action(action_id.clone());
                systems::d20::check_attack(engine_state, owner, target, source, check)
            }
            _ => {
                debug!("{action_id}: a phase with no save and no attack is not made by a thing");
                continue;
            }
        };
        let (made, instance) = (made.clone(), placed.instance);
        let lost_on_1 = lost_on_1.cloned();
        let payload = phase.payload.components().to_vec();
        systems::d20::settle(engine_state, roll, move |engine_state, result, dc| {
            hurt(engine_state, &made, target, &payload, result, dc);
            if let Some(lost) = &lost_on_1
                && result.selected_roll == 1
            {
                lose_magic(engine_state, owner, &instance, lost);
            }
        });
    }
}

/// The damage of a settled save or attack a thing brought about
fn hurt(
    engine_state: &mut EngineState,
    action: &ActionData,
    target: Entity,
    payload: &[ActionPayloadComponent],
    result: &D20CheckResult,
    dc: &D20CheckDC,
) {
    let resolution = ActionConditionResolution::Conditional {
        dc: dc.clone(),
        result: result.clone(),
    };
    for component in payload {
        let ActionPayloadComponent::Damage {
            damage,
            damage_on_failure,
            ..
        } = component
        else {
            continue;
        };
        if resolution.is_success() || damage_on_failure.is_some() {
            deal(engine_state, action, target, damage.as_ref(), &resolution);
        }
    }
}

fn deal(
    engine_state: &mut EngineState,
    action: &ActionData,
    target: Entity,
    damage: &DamageFunction,
    resolution: &ActionConditionResolution,
) {
    let mut roll = systems::damage::damage_roll_fn(damage, engine_state, action, resolution);
    if !resolution.is_success() {
        crate::components::actions::execution::halve(&mut roll, resolution);
    }
    engine_state.process_event(Event::new(EventKind::DamageRollResolved {
        actor: action.actor,
        result: roll.clone(),
    }));
    let (damage_taken, new_life_state) =
        systems::health::damage(engine_state, target, &mut roll, None, Some(resolution));
    engine_state.process_event(Event::new(EventKind::ActionResult {
        result: ActionResult {
            target: EntityIdentifier::from_world(&engine_state.world, target),
            components: vec![ActionResultComponent::Damage(DamageResult {
                resolution: resolution.clone(),
                damage_roll: Some(roll),
                damage_taken,
                new_life_state,
            })],
        },
        actor: Some(action.actor),
        action: Some(action.action_id.clone()),
    }));
}

/// "When you roll a natural 1 to attack with the quill, it loses its magic and becomes a mundane
/// item"
fn lose_magic(
    engine_state: &mut EngineState,
    owner: Entity,
    instance: &EffectInstanceId,
    lost: &ThingLost,
) {
    systems::effects::remove_effect(engine_state, owner, instance);
    if systems::inventory::item_count(&engine_state.world, owner, &lost.item) > 0 {
        systems::charges::destroy(engine_state, owner, &lost.item);
        systems::inventory::add_item(&mut engine_state.world, owner, lost.becomes.clone());
    }
}
