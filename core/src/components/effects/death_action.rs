//! A save action a creature's death sets off (the Magmin's Death Burst: "The
//! magmin explodes when it dies. Dexterity Saving Throw: DC 11, each creature in
//! a 10-foot Emanation originating from the magmin. Failure: 7 (2d6) Fire
//! damage. Success: Half damage.").
//!
//! The action is an ordinary save action in the registry, with the dead creature
//! as its actor: its targeting (an Emanation fixed on the actor) picks the
//! creatures, each makes the action's saving throw against the action's DC, and
//! its damage is rolled once for them all, as an area's damage is. A creature
//! that fails takes the damage; one that succeeds takes half of it when the
//! action says so (`damage_on_failure: half`), none otherwise. The death runs it
//! at once, out of turn and with no resource spent, so the saves and the damage
//! are resolved here, not by the action's timeline (a dead creature acts no
//! more). Only damage is dealt: a death action's other payloads are not run.
//!
//! A creature at 0 Hit Points that is still conscious in its life state is
//! dying itself (two magmins that die together), and is passed over.

use hecs::Entity;
use tracing::debug;

use crate::{
    components::{
        actions::{
            action::{
                ActionCondition, ActionConditionResolution, ActionContext, ActionPayloadComponent,
                ActionResultComponent, DamageOnFailure, DamageResult,
            },
            targeting::TargetInstance,
        },
        d20::D20CheckDC,
        effects::hooks::DeathHook,
        health::{hit_points::HitPoints, life_state::LifeState},
        id::{ActionId, EntityIdentifier},
        modifier::{ModifierKindResult, ModifierSource},
        resource::ResourceAmountMap,
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    systems,
};

/// The hook that runs `action_id` when the creature that has the effect dies.
pub fn on_death(action_id: ActionId) -> DeathHook {
    std::sync::Arc::new(move |engine_state, dead, _killer, _applier| {
        run(engine_state, dead, &action_id);
    })
}

/// Whether `entity` is at 0 Hit Points but not yet down in its life state: it is
/// dying in the same moment as the actor.
fn dying(engine_state: &EngineState, entity: Entity) -> bool {
    let at_zero = engine_state
        .world
        .get::<&HitPoints>(entity)
        .is_ok_and(|hit_points| hit_points.current() == 0);
    let normal = engine_state
        .world
        .get::<&LifeState>(entity)
        .is_ok_and(|life_state| *life_state == LifeState::Normal);
    at_zero && normal
}

fn run(engine_state: &mut EngineState, actor: Entity, action_id: &ActionId) {
    let Some(action) = systems::actions::get_action(action_id) else {
        debug!("Death action {action_id} is not in the registry");
        return;
    };
    let context = ActionContext::empty();
    let action_data = ActionData::new(
        EntityIdentifier::from_world(&engine_state.world, actor),
        action_id.clone(),
        context.clone(),
        ResourceAmountMap::new(),
        vec![TargetInstance::entity(EntityIdentifier::from_world(
            &engine_state.world,
            actor,
        ))],
    );
    let targets: Vec<Entity> =
        systems::actions::get_targeted_entities(engine_state, &action_data, None)
            .into_iter()
            .filter(|target| *target != actor && !dying(engine_state, *target))
            .collect();
    if targets.is_empty() {
        return;
    }

    for phase in action.kind.phases(None) {
        let ActionCondition::SavingThrow(saving_throw) = &phase.condition else {
            debug!("Death action {action_id}: a phase without a saving throw is not run");
            continue;
        };
        let dc = saving_throw(&engine_state.world, actor, &context);
        for component in phase.payload.components() {
            let ActionPayloadComponent::Damage {
                damage,
                damage_on_failure,
                ..
            } = component
            else {
                continue;
            };
            // Rolled once for every creature in the area
            let roll = damage(&engine_state.world, actor, &context).roll(false);
            let half = matches!(damage_on_failure, Some(DamageOnFailure::Half));
            for &target in &targets {
                save_and_damage(engine_state, actor, target, action_id, &dc, &roll, half);
            }
        }
    }
}

/// `target`'s save against `dc`, then the damage: all of `roll` on a failure,
/// half of it (rounded down) on a success when `half`, none otherwise.
fn save_and_damage(
    engine_state: &mut EngineState,
    actor: Entity,
    target: Entity,
    action_id: &ActionId,
    dc: &D20CheckDC,
    roll: &crate::components::damage::DamageRollResult,
    half: bool,
) {
    let event = systems::d20::check_with_action(engine_state, target, dc, Some(action_id));
    let EventKind::D20CheckPerformed { result: save, .. } = &event.kind else {
        unreachable!("systems::d20::check always produces a D20CheckPerformed");
    };
    let save = save.clone();
    // Logged first so the event log reads save-then-damage
    engine_state.process_event(event);
    let saved = save.is_success(dc);
    if saved && !half {
        return;
    }
    let resolution = ActionConditionResolution::Conditional {
        dc: dc.clone(),
        result: save,
    };
    let mut damage_roll = roll.clone();
    if saved {
        for component in damage_roll.components.iter_mut() {
            let total = component.result.total();
            component.result.add_modifier_result(
                ModifierSource::Custom("Successful Save".to_string()),
                ModifierKindResult::Flat(-(total as f32 / 2.0).ceil() as i32),
            );
        }
        damage_roll.recalculate_total();
    }
    let (damage_taken, new_life_state) = systems::health::damage(
        engine_state,
        target,
        &mut damage_roll,
        None,
        Some(&resolution),
    );
    engine_state.process_event(Event::new(EventKind::ActionResult {
        result: crate::components::actions::action::ActionResult {
            target: EntityIdentifier::from_world(&engine_state.world, target),
            components: vec![ActionResultComponent::Damage(DamageResult {
                resolution,
                damage_roll: Some(damage_roll),
                damage_taken,
                new_life_state,
            })],
        },
        actor: Some(EntityIdentifier::from_world(&engine_state.world, actor)),
        action: Some(action_id.clone()),
    }));
}
