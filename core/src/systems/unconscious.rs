//! The Unconscious condition (SRD 5.2.1, Conditions > Unconscious): "You have the
//! Incapacitated and Prone conditions, and you drop whatever you're holding. When
//! this condition ends, you remain Prone."
//!
//! Unconscious is the effect `effect.condition.unconscious`, with Incapacitated
//! its child. Prone is laid beside it, on its own, whenever an effect that holds
//! Unconscious is laid ([`on_added`]), so it stays when Unconscious ends.
//!
//! A creature at 0 Hit Points has the condition: "If you drop to 0 Hit Points and
//! don't die outright, you have the Unconscious condition", and "a Stable
//! creature ... still has the Unconscious condition". Its life state says when
//! (`Unconscious` or `Stable`), and [`settle`] keeps the effect in step with it
//! after every event, whatever path changed the life state (damage, healing, a
//! death save, a Long Rest, a script). Dropping what it holds and being unaware
//! of its surroundings are not modelled.

use hecs::{Entity, World};

use crate::{
    components::{
        actions::action::ActionConditionResolution,
        effects::{
            effect::{EffectInstanceId, EffectInstanceTemplate, EffectLifetimeTemplate},
            effect_manager::EffectManager,
        },
        health::life_state::LifeState,
        id::EffectId,
        modifier::ModifierSource,
    },
    engine::engine_state::EngineState,
    systems,
};

/// The Unconscious condition's effect id
pub fn unconscious() -> EffectId {
    EffectId::new("nat20_core", "effect.condition.unconscious")
}

fn prone() -> EffectId {
    EffectId::new("nat20_core", "effect.condition.prone")
}

/// The source of the Unconscious condition a creature has at 0 Hit Points
pub fn zero_hit_points() -> ModifierSource {
    ModifierSource::Custom("0 Hit Points".to_string())
}

/// Whether the life state is one in which the creature has the Unconscious
/// condition: at 0 Hit Points, making Death Saving Throws or Stable.
fn is_down(life_state: &LifeState) -> bool {
    matches!(life_state, LifeState::Unconscious(_) | LifeState::Stable)
}

/// The instance of the condition `entity` has for being at 0 Hit Points
fn from_zero_hit_points(world: &World, entity: Entity) -> Option<EffectInstanceId> {
    let unconscious = unconscious();
    let source = zero_hit_points();
    world
        .get::<&EffectManager>(entity)
        .ok()
        .and_then(|manager| {
            manager
                .iter()
                .find(|(_, instance)| {
                    instance.effect_id == unconscious && instance.source == source
                })
                .map(|(id, _)| *id)
        })
}

/// Lays or ends the Unconscious condition of 0 Hit Points on every creature
/// whose life state no longer matches it: laid on a creature at 0 Hit Points that
/// lacks it, ended on one that is up again or dead. A creature already in step
/// costs nothing.
pub fn settle(engine_state: &mut EngineState) {
    let out_of_step: Vec<(Entity, bool)> = {
        let world = &engine_state.world;
        let mut query = world.query::<(Entity, &LifeState)>();
        query
            .iter()
            .filter_map(|(entity, life_state)| {
                let down = is_down(life_state);
                let has = from_zero_hit_points(world, entity).is_some();
                (down != has).then_some((entity, down))
            })
            .collect()
    };
    for (entity, down) in out_of_step {
        sync(engine_state, entity, down);
    }
}

/// [`settle`] for one creature, as soon as its life state changed
pub fn sync_one(engine_state: &mut EngineState, entity: Entity) {
    let Ok(down) = engine_state
        .world
        .get::<&LifeState>(entity)
        .map(|state| is_down(&state))
    else {
        return;
    };
    sync(engine_state, entity, down);
}

fn sync(engine_state: &mut EngineState, entity: Entity, down: bool) {
    if !down {
        if let Some(id) = from_zero_hit_points(&engine_state.world, entity) {
            systems::effects::remove_effect(engine_state, entity, &id);
        }
        return;
    }
    if from_zero_hit_points(&engine_state.world, entity).is_some() {
        return;
    }
    systems::effects::add_effect_template(
        engine_state,
        entity,
        entity,
        zero_hit_points(),
        &EffectInstanceTemplate {
            effect_id: unconscious(),
            lifetime: EffectLifetimeTemplate::Permanent,
            end_condition: None,
            grapple: None,
        },
        None,
        ActionConditionResolution::Unconditional,
    );
}

/// After `effect_id` was laid on `target` by `applier`: an effect that holds the
/// Unconscious condition lays Prone too, on its own and permanent, so that the
/// creature "remain[s] Prone" when it ends. A creature already Prone keeps the
/// Prone it has.
pub fn on_added(
    engine_state: &mut EngineState,
    applier: Entity,
    target: Entity,
    effect_id: &EffectId,
) {
    let unconscious = unconscious();
    if !systems::effects::effect_id_and_children(effect_id).contains(&unconscious) {
        return;
    }
    let prone = prone();
    if systems::effects::has_effect(engine_state, target, &prone) {
        return;
    }
    systems::effects::add_effect_template(
        engine_state,
        applier,
        target,
        ModifierSource::Effect(unconscious),
        &EffectInstanceTemplate {
            effect_id: prone,
            lifetime: EffectLifetimeTemplate::Permanent,
            end_condition: None,
            grapple: None,
        },
        None,
        ActionConditionResolution::Unconditional,
    );
}
