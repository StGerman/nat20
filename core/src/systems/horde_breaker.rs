//! The Hunter's Horde Breaker (SRD 5.2.1, Ranger, Hunter's Prey): "Once on each of your turns
//! when you make an attack with a weapon, you can make another attack with the same weapon
//! against a different creature that is within 5 feet of the original target and that is
//! within the weapon's range."
//!
//! Made as the Cleave mastery is: once the attack's own action is over, the engine makes
//! `action.ranger.hunter.horde_breaker` with the same weapon against the hostile creature
//! nearest the Ranger among those within 5 feet of the first target, if one is within the
//! weapon's range. Hit or miss, once on each of the Ranger's own turns; never from its own
//! attack, nor from an attack on another creature's turn (an Opportunity Attack).

use hecs::Entity;
use parry3d::shape::Ball;
use uom::si::{f32::Length, length::foot};

use crate::{
    components::{
        actions::targeting::{EntityFilter, TargetInstance},
        faction::Attitude,
        id::{ActionId, EffectId, EntityIdentifier},
        resource::ResourceAmountMap,
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    systems,
};

/// Horde Breaker's attack
pub fn horde_breaker() -> ActionId {
    ActionId::new("nat20_core", "action.ranger.hunter.horde_breaker")
}

/// The Hunter's Prey option that gives it
pub fn horde_breaker_effect() -> EffectId {
    EffectId::new("nat20_core", "effect.ranger.hunter.horde_breaker")
}

/// The Horde Breaker attack the engine makes once the creature's current action is over
pub struct PendingHordeBreaker(ActionData);

/// When a Ranger with Horde Breaker begins an attack with a weapon on its own turn, the second
/// attack it readies, against the hostile creature nearest it within 5 feet of the first target
pub fn after_attack(engine_state: &mut EngineState, action: &ActionData) {
    let actor = action.actor.id();
    if action.action_id == horde_breaker() || !action.context.is_weapon_attack() {
        return;
    }
    let world = &engine_state.world;
    let has_it = systems::effects::effects(world, actor)
        .iter()
        .any(|(_, effect)| effect.effect_id == horde_breaker_effect());
    if !has_it {
        return;
    }
    let own_turn = engine_state
        .encounter_for_entity(actor)
        .is_none_or(|encounter| encounter.current_entity() == actor);
    if !own_turn {
        return;
    }
    let Some(first) = action.targets.iter().find_map(|target| match target {
        TargetInstance::Entity { entity, .. } => Some(entity.id()),
        TargetInstance::Point(_) => None,
    }) else {
        return;
    };
    let Some(shape) = systems::geometry::get_shape(world, first) else {
        return;
    };
    let mut near: Vec<(Length, Entity)> = systems::geometry::entities_in_shape(
        world,
        &Ball { radius: 6.0 },
        &shape.transform,
        &[EntityFilter::Creatures, EntityFilter::not_dead()],
        Some(actor),
    )
    .into_iter()
    .filter(|other| *other != first && *other != actor)
    .filter(|other| systems::factions::mutual_attitude(world, actor, *other) == Attitude::Hostile)
    .filter(|other| {
        systems::geometry::distance_between_entities(world, first, *other)
            .is_some_and(|distance| distance <= Length::new::<foot>(5.0 + 0.1))
    })
    .filter_map(|other| {
        systems::geometry::distance_between_entities(world, actor, other)
            .map(|distance| (distance, other))
    })
    .collect();
    near.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    for (_, second) in near {
        let attack = ActionData::new(
            action.actor.clone(),
            horde_breaker(),
            action.context.without_spell(),
            ResourceAmountMap::new(),
            vec![TargetInstance::entity(EntityIdentifier::from_world(
                &engine_state.world,
                second,
            ))],
        );
        // Out of the weapon's range, or a creature it can't attack: the next nearest
        if engine_state.validate_follow_up(&attack).is_err() {
            continue;
        }
        if !engine_state.use_once_per_turn(actor, "ranger.horde_breaker") {
            return;
        }
        let _ = engine_state
            .world
            .insert_one(actor, PendingHordeBreaker(attack));
        return;
    }
}

/// After the creature's action is over, the Horde Breaker attack it readied, if it still stands
pub fn after_action(engine_state: &mut EngineState, entity: Entity) {
    let Ok(PendingHordeBreaker(attack)) =
        engine_state.world.remove_one::<PendingHordeBreaker>(entity)
    else {
        return;
    };
    if engine_state.validate_follow_up(&attack).is_err() {
        return;
    }
    let scope = engine_state.scope_id_for_entity(entity);
    engine_state.process_event_scoped(
        scope,
        Event::new(EventKind::ActionRequested { action: attack }),
    );
}
