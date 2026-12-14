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
//! [`HitPoints::restore_max`]: crate::components::health::hit_points::HitPoints::restore_max

use std::sync::Arc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::components::{
    effects::{attack_rider::drain_hit_point_maximum, hooks::ActionResultHook},
    id::{ActionId, EffectId},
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
}

impl ActionRiderDefinition {
    /// The hook that applies the rider, built when the registry loads.
    ///
    /// # Panics
    ///
    /// When the rider does nothing, so a malformed entry fails at load.
    pub fn on_action_result(&self, effect_id: &EffectId) -> ActionResultHook {
        assert!(
            self.hit_point_maximum_drain,
            "{effect_id}: an action rider needs a drain"
        );
        let rider = self.clone();
        Arc::new(move |engine_state, data, result| {
            if data.action_id != rider.action {
                return;
            }
            let resolution = result.resolution();
            // For a saving throw, a "success" of the action is a failed save
            if !resolution.is_saving_throw() || !resolution.is_success() {
                return;
            }
            if rider.hit_point_maximum_drain {
                drain_hit_point_maximum(engine_state, data.actor.id(), result.target.id(), result);
            }
        })
    }
}
