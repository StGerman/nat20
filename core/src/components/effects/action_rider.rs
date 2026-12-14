//! What a failed saving throw against one of a creature's actions does besides
//! the action's own payload (SRD 5.2.1 monster stat blocks), e.g. the Wight's
//! Life Drain: "Constitution Saving Throw: DC 13, one creature within 5 feet.
//! Failure: 6 (1d8 + 2) Necrotic damage, and the target's Hit Point maximum
//! decreases by an amount equal to the damage taken."
//!
//! The action states the save, the target and the damage; the rider, bound to
//! the action by id, decreases the target's Hit Point maximum by the damage that
//! failure dealt it after resistances and immunities, as the attack rider's
//! `hit_point_maximum_drain` does on a hit (the Specter's Life Drain), with the
//! same event. A successful save leaves the maximum as it is. A Long Rest
//! returns it to normal ([`HitPoints::restore_max`]).
//!
//! A rider may also lay an effect on a successful save (the Mummy's Dreadful
//! Glare: "Success: The target is immune to this mummy's Dreadful Glare for 24
//! hours"): `on_success` names the effect and its lifetime, and the creature that
//! acted is its applier. The action's targets then refuse a creature that carries
//! that effect from the actor (an inverted `condition` filter with `by_actor`), so
//! the immunity holds against this one creature's action only. A lifetime in hours
//! runs down on the creature's clock, turns included, and ends with it.
//!
//! [`HitPoints::restore_max`]: crate::components::health::hit_points::HitPoints::restore_max

use std::sync::Arc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::action::{ActionResultComponent, EffectResult, EffectResultKind},
        effects::{
            attack_rider::drain_hit_point_maximum,
            effect::{EffectInstanceTemplate, EffectLifetimeTemplate},
            hooks::ActionResultHook,
        },
        id::{ActionId, EffectId, EntityIdentifier},
        modifier::ModifierSource,
    },
    engine::event::Event,
    systems::{self, effects::EffectApplicationResult},
};

/// What a failed saving throw against one of the creature's actions does besides
/// the action's payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ActionRiderDefinition {
    /// The action whose failed saves carry the rider, e.g. the Wight's Life Drain
    pub action: ActionId,
    /// When true a failed save decreases the target's Hit Point maximum by the
    /// damage the action dealt it ("the target's Hit Point maximum decreases by
    /// an amount equal to the damage taken")
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hit_point_maximum_drain: bool,
    /// The effect a successful save lays on the target, the actor its applier
    /// (the Mummy's Dreadful Glare: "Success: The target is immune to this
    /// mummy's Dreadful Glare for 24 hours")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_success: Option<RiderEffect>,
}

/// An effect a rider lays, and how long it lasts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RiderEffect {
    /// The effect, e.g. `effect.monster.mummy_dreadful_glare_immunity`
    pub effect: EffectId,
    /// How long it lasts, e.g. 24 hours
    pub lifetime: EffectLifetimeTemplate,
}

impl ActionRiderDefinition {
    /// The hook that applies the rider, built when the registry loads.
    ///
    /// # Panics
    ///
    /// When the rider does nothing, so a malformed entry fails at load.
    pub fn on_action_result(&self, effect_id: &EffectId) -> ActionResultHook {
        assert!(
            self.hit_point_maximum_drain || self.on_success.is_some(),
            "{effect_id}: an action rider needs a drain or an effect on a success"
        );
        let rider = self.clone();
        Arc::new(move |engine_state, data, result| {
            if data.action_id != rider.action {
                return;
            }
            let resolution = result.resolution();
            if !resolution.is_saving_throw() {
                return;
            }
            // For a saving throw, a "success" of the action is a failed save
            if !resolution.is_success() {
                if let Some(on_success) = &rider.on_success {
                    lay(engine_state, data, result, on_success);
                }
                return;
            }
            if rider.hit_point_maximum_drain {
                drain_hit_point_maximum(engine_state, data.actor.id(), result.target.id(), result);
            }
        })
    }
}

/// Lays the rider's effect on a successful save's target, the actor its applier.
fn lay(
    engine_state: &mut crate::engine::engine_state::EngineState,
    data: &crate::engine::action_prompt::ActionData,
    result: &crate::components::actions::action::ActionResult,
    rider_effect: &RiderEffect,
) {
    let target = result.target.id();
    let resolution = result.resolution().clone();
    let applied = systems::effects::add_effect_template(
        engine_state,
        data.actor.id(),
        target,
        ModifierSource::Action(data.action_id.clone()),
        &EffectInstanceTemplate {
            effect_id: rider_effect.effect.clone(),
            lifetime: rider_effect.lifetime,
            end_condition: None,
            grapple: None,
        },
        Some(&data.context),
        resolution.clone(),
    );
    if let EffectApplicationResult::Added(_) = applied {
        engine_state.process_event(Event::action_result_event(
            EntityIdentifier::from_world(&engine_state.world, target),
            ActionResultComponent::Effect(EffectResult {
                resolution,
                effects: vec![rider_effect.effect.clone()],
                result: EffectResultKind::Applied,
            }),
        ));
    }
}
