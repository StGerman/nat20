//! The one thing a called creature can do besides what every creature can, when its caller says
//! so (the Otherworldly Steed's Fell Glare, Fey Step and Healing Touch), and the tie between it
//! and its caller that heals both.
//!
//! In a fight the creature uses its power at the start of its own turn, and is back to its guard
//! after it. One that is ridden has its turn with its rider's, so it uses it at once; out of a
//! fight there is no turn to wait for either.

use hecs::Entity;
use parry3d::na::Point3;
use uom::si::{f32::Length, length::foot};

use crate::{
    components::{
        actions::{
            action::{ActionResultComponent, HealingResult},
            action_builder::{ActionBuilder, ActionBuilderState},
            targeting::{TargetInstance, TargetingCheck},
        },
        activity::Activity,
        called::{Called, Destination},
        health::hit_points::HitPoints,
        id::{ActionId, EntityIdentifier, ResourceId},
        modifier::{ModifierMap, ModifierSource},
        resource::ResourceAmountMap,
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    systems::{self, actions::ActionUsabilityCheck, called::orders::OrderError},
};

/// What a turn gives back, which the creature has again on its own
const OF_A_TURN: [&str; 3] = [
    "resource.action",
    "resource.bonus_action",
    "resource.reaction",
];

/// Whether the creature uses its power the moment it is told to
pub(super) fn is_at_once(engine_state: &EngineState, entity: Entity) -> bool {
    systems::riding::rider_of(&engine_state.world, entity).is_some()
        || !systems::combat::is_in_combat(engine_state, entity)
}

/// Whether the creature has a power, and has it still today
pub fn is_left(engine_state: &EngineState, entity: Entity, called: &Called) -> bool {
    called.terms.power.as_ref().is_some_and(|power| {
        as_it_stands(engine_state, entity, power, Vec::new()).is_some_and(|action| {
            let lasting = without_the_turns(action.resource_cost);
            systems::resources::can_afford(&engine_state.world, entity, &lasting).is_ok()
        })
    })
}

/// The power aimed at `at`, if the creature can be told to use it there: now, or else on its turn
pub(super) fn may_use(
    engine_state: &EngineState,
    entity: Entity,
    called: &Called,
    at: &Destination,
) -> Result<ActionData, OrderError> {
    if !is_left(engine_state, entity, called) {
        return Err(OrderError::NoPower);
    }
    let action = called
        .terms
        .power
        .as_ref()
        .and_then(|power| {
            let target = aimed_at(engine_state, at)?;
            as_it_stands(engine_state, entity, power, vec![target])
        })
        .ok_or(OrderError::WrongTarget)?;
    let later = [
        ActionUsabilityCheck::Resources,
        ActionUsabilityCheck::Targeting(vec![TargetingCheck::Range, TargetingCheck::LineOfSight]),
    ];
    let skipped: &[ActionUsabilityCheck] = if is_at_once(engine_state, entity) {
        &[]
    } else {
        &later
    };
    systems::actions::action_usable_on_targets(
        engine_state,
        entity,
        &action.action_id,
        None,
        &action.context,
        &action.resource_cost,
        &action.targets,
        skipped,
    )
    .map_err(|_| OrderError::WrongTarget)?;
    Ok(action)
}

/// The creature uses its power now
pub(super) fn use_now(engine_state: &mut EngineState, action: ActionData) {
    if engine_state.initiate_action(&action).is_err() {
        return;
    }
    let scope = engine_state.scope_id_for_entity(action.actor.id());
    engine_state.process_event_scoped(scope, Event::new(EventKind::ActionRequested { action }));
}

/// The power with the walk it takes, on the creature's own turn. `None` if it can't be used there
pub(super) fn on_its_turn(
    engine_state: &EngineState,
    entity: Entity,
    called: &Called,
    at: &Destination,
) -> Option<Activity> {
    let power = called.terms.power.as_ref()?;
    let mut builder = ActionBuilder::available(engine_state, entity);
    builder.action(engine_state, power);
    if matches!(builder.state(), Ok(ActionBuilderState::Context { .. })) {
        builder.context_index(&engine_state.world, 0);
    }
    builder.target(engine_state, aimed_at(engine_state, at)?);
    builder.build(engine_state).ok()
}

fn aimed_at(engine_state: &EngineState, at: &Destination) -> Option<TargetInstance> {
    let world = &engine_state.world;
    match at {
        Destination::Spot(spot) => Some(TargetInstance::Point(Point3::from(*spot))),
        Destination::Creature(creature) => creature
            .live_entity(world)
            .map(|creature| TargetInstance::entity(EntityIdentifier::from_world(world, creature))),
    }
}

/// The action as the creature has it, at its cost
fn as_it_stands(
    engine_state: &EngineState,
    entity: Entity,
    power: &ActionId,
    targets: Vec<TargetInstance>,
) -> Option<ActionData> {
    let (context, cost) = systems::actions::all_actions(engine_state, entity)
        .remove(power)?
        .into_iter()
        .next()?;
    let actor = EntityIdentifier::from_world(&engine_state.world, entity);
    Some(ActionData::new(
        actor,
        power.clone(),
        context,
        cost,
        targets,
    ))
}

fn without_the_turns(mut cost: ResourceAmountMap) -> ResourceAmountMap {
    for resource in OF_A_TURN {
        cost.remove(&ResourceId::new("nat20_core", resource));
    }
    cost
}

// -- What heals its caller heals it --

/// `healed` has regained Hit Points from `action`. "When you regain Hit Points from a level 1+
/// spell, the steed regains the same number of Hit Points if you're within 5 feet of it." The
/// creature's own power is no spell
pub(crate) fn share_healing(
    engine_state: &mut EngineState,
    healed: Entity,
    action: &ActionData,
    regained: u32,
) {
    let is_a_spell = action
        .context
        .spell
        .as_ref()
        .is_some_and(|spell| spell.level >= 1);
    if regained == 0 || !is_a_spell {
        return;
    }
    for entity in super::called_by(&engine_state.world, healed) {
        let near = super::called(&engine_state.world, entity)
            .filter(|_| action.actor.id() != entity)
            .and_then(|called| called.terms.shares_healing_within_feet)
            .is_some_and(|feet| {
                systems::geometry::distance_between_entities(&engine_state.world, healed, entity)
                    .is_some_and(|distance| distance <= Length::new::<foot>(feet))
            });
        if near {
            share(engine_state, entity, regained);
        }
    }
}

fn share(engine_state: &mut EngineState, entity: Entity, regained: u32) {
    let world = &mut engine_state.world;
    let is_whole = world
        .get::<&HitPoints>(entity)
        .is_ok_and(|hit_points| hit_points.current() >= hit_points.max());
    if is_whole {
        return;
    }
    let source = ModifierSource::Custom("Life Bond".to_string());
    let healing = HealingResult {
        healing: ModifierMap::from(source, regained as i32).evaluate(),
        prevented: systems::health::cant_regain_hit_points(world, entity),
        new_life_state: systems::health::heal(world, entity, regained),
    };
    let target = EntityIdentifier::from_world(world, entity);
    let event = Event::action_result_event(target, ActionResultComponent::Healing(healing));
    engine_state.process_event(event);
}
