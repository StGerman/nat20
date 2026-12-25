//! Chromatic Orb's leap (SRD 5.2.1): "If you roll the same number on two or more of the d8s,
//! the orb leaps to a different target of your choice within 30 feet of the target. Make an
//! attack roll against the new target, and make a new damage roll. The orb can't leap again
//! unless you cast the spell with a level 2+ spell slot. ... The orb can leap a maximum number
//! of times equal to the level of the slot expended, and a creature can be targeted only once
//! by each casting of this spell."
//!
//! Made as the Cleave mastery is: once the hit's own action is over, the engine casts
//! `spell.chromatic_orb_leap` at the hostile creature nearest the last target, of the same
//! damage type and slot level and at no cost. With no enemy in reach the orb goes out.

use hecs::Entity;
use parry3d::shape::Ball;
use uom::si::{f32::Length, length::foot};

use crate::{
    components::{
        actions::{
            action::{ActionResult, ActionResultComponent},
            targeting::{EntityFilter, TargetInstance},
        },
        damage::DamageRollResult,
        faction::Attitude,
        id::{ActionId, EntityIdentifier},
        modifier::{ModifierKindResult, ModifierSource},
        resource::ResourceAmountMap,
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventId, EventKind},
    },
    systems,
};

const LEAP_FEET: f32 = 30.0;

fn chromatic_orb() -> ActionId {
    ActionId::new("nat20_core", "action.chromatic_orb")
}

/// The attack on a target the orb leaps to
pub fn leap() -> ActionId {
    ActionId::new("nat20_core", "action.chromatic_orb_leap")
}

/// The creatures one cast's orb has been hurled at, in order
struct OrbPath(Vec<Entity>);

/// The leap the engine makes once the caster's current action is over, and the event of the
/// hit it follows
pub struct PendingLeap(ActionData, EventId);

/// "the same number on two or more of the d8s"
fn rolled_a_pair(roll: &DamageRollResult) -> bool {
    roll.components.iter().any(|component| {
        component
            .result
            .iter()
            .filter(|(source, _)| **source == ModifierSource::Base)
            .any(|(_, kind)| match kind {
                ModifierKindResult::Dice(dice) => {
                    let mut rolls = dice.rolls().to_vec();
                    rolls.sort_unstable();
                    rolls.windows(2).any(|pair| pair[0] == pair[1])
                }
                _ => false,
            })
    })
}

/// The hostile creatures within 30 feet of `from`, the nearest to it first
fn foes_near(engine_state: &EngineState, caster: Entity, from: Entity) -> Vec<Entity> {
    let world = &engine_state.world;
    let Some(shape) = systems::geometry::get_shape(world, from) else {
        return Vec::new();
    };
    let reach = Length::new::<foot>(LEAP_FEET + 0.1);
    let mut near: Vec<(Length, Entity)> = systems::geometry::entities_in_shape(
        world,
        // Wide enough for the bodies at both ends of the 30 feet
        &Ball {
            radius: reach.value + 6.0,
        },
        &shape.transform,
        &[EntityFilter::Creatures, EntityFilter::not_dead()],
        Some(caster),
    )
    .into_iter()
    .filter(|other| *other != from && *other != caster)
    .filter(|other| systems::factions::mutual_attitude(world, caster, *other) == Attitude::Hostile)
    .filter_map(|other| {
        systems::geometry::distance_between_entities(world, from, other)
            .filter(|distance| *distance <= reach)
            .map(|distance| (distance, other))
    })
    .collect();
    near.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    near.into_iter().map(|(_, other)| other).collect()
}

/// Readies the orb's leap after a hit that rolled a pair
pub fn on_action_result(
    engine_state: &mut EngineState,
    action: &ActionData,
    result: &ActionResult,
    event: &EventId,
) {
    let leaps = action.action_id == leap();
    if !leaps && action.action_id != chromatic_orb() {
        return;
    }
    let (caster, target) = (action.actor.id(), result.target.id());
    let mut path = match engine_state.world.remove_one::<OrbPath>(caster) {
        Ok(OrbPath(path)) if leaps => path,
        _ => Vec::new(),
    };
    path.push(target);
    let pair = result.components.iter().any(|component| {
        matches!(component, ActionResultComponent::Damage(damage)
            if damage.damage_roll.as_ref().is_some_and(rolled_a_pair))
    });
    let level = action.context.spell.as_ref().map_or(1, |spell| spell.level);
    if !result.resolution().is_success() || !pair || path.len() > usize::from(level) {
        return;
    }
    for next in foes_near(engine_state, caster, target) {
        if path.contains(&next) {
            continue;
        }
        let mut orb = ActionData::new(
            action.actor,
            leap(),
            action.context.clone(),
            ResourceAmountMap::new(),
            vec![TargetInstance::entity(EntityIdentifier::from_world(
                &engine_state.world,
                next,
            ))],
        );
        orb.variant = action.variant.clone();
        // A creature the spell can't be cast at: the next nearest
        if engine_state.validate_follow_up(&orb).is_err() {
            continue;
        }
        // Made once the hit's own action is over: one action runs at a time
        let _ = engine_state
            .world
            .insert(caster, (OrbPath(path), PendingLeap(orb, *event)));
        return;
    }
}

/// After the caster's action is over, the leap its hit readied, if it still stands
pub fn after_action(engine_state: &mut EngineState, entity: Entity) {
    let Ok(PendingLeap(orb, hit)) = engine_state.world.remove_one::<PendingLeap>(entity) else {
        return;
    };
    if engine_state.validate_follow_up(&orb).is_err() {
        return;
    }
    let scope = engine_state.scope_id_for_entity(entity);
    engine_state.process_event_scoped(
        scope,
        Event::new(EventKind::ActionRequested { action: orb }).with_parent(Some(&hit)),
    );
}
