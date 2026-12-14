//! Bloodied (SRD 5.2.1 Rules Glossary): "A creature is Bloodied while it has half
//! its Hit Points or fewer remaining."
//!
//! A state, not a condition: nothing applies or removes it, it holds while the Hit
//! Points say so ([`HitPoints::is_bloodied`]), so healing above half ends it at
//! once. Effects ask for it through [`CreatureState`] (Bloodied Fury: "While
//! Bloodied, the boar has Advantage on attack rolls"), scripts through
//! `engine_state:bloodied(entity)`, and Rampage through
//! [`was_bloodied_before_damage`] ("Immediately after dealing damage to a
//! creature that is already Bloodied").
//!
//! [`HitPoints::is_bloodied`]: crate::components::health::hit_points::HitPoints::is_bloodied

use hecs::{Entity, World};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::components::{health::hit_points::HitPoints, scratchpad::Scratchpad};

/// The scratchpad key under which damage records whether its target was Bloodied
/// just before it.
pub const BLOODIED_BEFORE_DAMAGE: &str = "health.bloodied_before_damage";

/// A state of the creature a trait holds only while it is in (the Boar's Bloodied
/// Fury: "While Bloodied, the boar has Advantage on attack rolls").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CreatureState {
    /// Half its Hit Points or fewer remaining
    Bloodied,
    /// In the first round of the combat it is in (the Doppelganger's Slam: "with
    /// Advantage during the first round of each combat"); never out of combat
    FirstRoundOfCombat,
}

impl CreatureState {
    /// Whether `entity` is in this state now.
    pub fn holds(
        &self,
        engine_state: &crate::engine::engine_state::EngineState,
        entity: Entity,
    ) -> bool {
        match self {
            CreatureState::Bloodied => is_bloodied(&engine_state.world, entity),
            CreatureState::FirstRoundOfCombat => engine_state
                .encounter_for_entity(entity)
                .is_some_and(|encounter| encounter.round() == 1),
        }
    }
}

/// Whether `entity` is Bloodied now; a creature without Hit Points never is.
pub fn is_bloodied(world: &World, entity: Entity) -> bool {
    world
        .get::<&HitPoints>(entity)
        .is_ok_and(|hit_points| hit_points.is_bloodied())
}

/// Called as damage reaches `target`, before it lowers the Hit Points: records
/// whether the target was already Bloodied.
pub(crate) fn record_before_damage(world: &mut World, target: Entity) {
    let bloodied = is_bloodied(world, target);
    if let Ok(mut scratchpad) = world.get::<&mut Scratchpad>(target) {
        scratchpad.insert(BLOODIED_BEFORE_DAMAGE.to_string(), bloodied);
    }
}

/// Whether `target` was already Bloodied when the last damage to it arrived.
pub fn was_bloodied_before_damage(world: &World, target: Entity) -> bool {
    world.get::<&Scratchpad>(target).is_ok_and(|scratchpad| {
        scratchpad
            .get::<bool>(BLOODIED_BEFORE_DAMAGE)
            .copied()
            .unwrap_or(false)
    })
}
