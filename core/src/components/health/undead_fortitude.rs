//! Undead Fortitude (SRD 5.2.1, Zombie and Ogre Zombie): "If damage reduces the
//! zombie to 0 Hit Points, it makes a Constitution saving throw (DC 5 plus the
//! damage taken) unless the damage is Radiant or from a Critical Hit. On a
//! successful save, the zombie drops to 1 Hit Point instead."
//!
//! An effect's `undead_fortitude` names the save, the DC before the damage is
//! added and what never calls for it. Damage that takes the creature from above 0
//! to 0 Hit Points calls for the save before any pre-death hook runs; the save is
//! rolled and logged like any other, at the stated DC plus the damage taken after
//! resistances and immunities. Damage of a listed type (any part of it that still
//! deals damage) or from a Critical Hit calls for none. On a success the creature
//! is at 1 Hit Point, so it never falls or dies: the damage leaves it there,
//! which is not healing, so an effect that stops healing doesn't stop it. The
//! save settles at once: it does not yet wait for a reaction that would change
//! it, as the saves of riders and auras do.

use hecs::Entity;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        d20::D20CheckDC,
        damage::{DamageMitigationResult, DamageType},
        health::hit_points::HitPoints,
        modifier::{ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
    },
    engine::{engine_state::EngineState, event::EventKind},
    systems,
};

/// A save that leaves a creature at 1 Hit Point instead of 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UndeadFortitudeDefinition {
    /// The saving throw ("a Constitution saving throw")
    pub saving_throw: SavingThrowKind,
    /// The DC before the damage taken is added ("DC 5 plus the damage taken")
    pub dc_base: i32,
    /// Damage of these types calls for no save ("unless the damage is Radiant")
    #[serde(default)]
    pub unless_damage_types: Vec<DamageType>,
    /// Damage from a Critical Hit calls for no save
    #[serde(default)]
    pub unless_critical_hit: bool,
}

impl UndeadFortitudeDefinition {
    /// Whether this damage calls for the save at all.
    pub fn applies(&self, mitigation: &DamageMitigationResult, critical_hit: bool) -> bool {
        if critical_hit && self.unless_critical_hit {
            return false;
        }
        !mitigation.components.iter().any(|component| {
            component.after_mods > 0 && self.unless_damage_types.contains(&component.damage_type)
        })
    }
}

/// Damage has just reduced `target` from above 0 to 0 Hit Points: each Undead
/// Fortitude it has that this damage calls for rolls its save, and the first
/// success leaves it at 1 Hit Point.
pub(crate) fn on_reduced_to_zero(
    engine_state: &mut EngineState,
    target: Entity,
    damage_taken: u32,
    mitigation: &DamageMitigationResult,
    critical_hit: bool,
) {
    let fortitudes: Vec<_> = systems::effects::effects(&engine_state.world, target)
        .values()
        .filter_map(|instance| {
            instance
                .effect()
                .undead_fortitude
                .as_ref()
                .map(|fortitude| (instance.effect_id.clone(), fortitude.clone()))
        })
        .collect();

    for (effect_id, fortitude) in fortitudes {
        if systems::health::is_alive(&engine_state.world, target)
            || !fortitude.applies(mitigation, critical_hit)
        {
            continue;
        }
        let dc = D20CheckDC::SavingThrow {
            saving_throw: fortitude.saving_throw,
            dc: ModifierMap::from_iter([
                (ModifierSource::Base, fortitude.dc_base),
                (
                    ModifierSource::Effect(effect_id.clone()),
                    damage_taken as i32,
                ),
            ])
            .evaluate(),
        };
        let event = systems::d20::check(engine_state, target, &dc);
        let EventKind::D20CheckPerformed { result, .. } = &event.kind else {
            unreachable!("systems::d20::check always produces a D20CheckPerformed");
        };
        let success = result.is_success(&dc);
        // Logged first so the event log reads save-then-consequences
        engine_state.process_event(event);
        if success {
            // "drops to 1 Hit Point instead": the damage leaves it at 1, which is
            // no healing, so what keeps a creature from regaining Hit Points (the
            // Mummy's curse) doesn't stop it
            if let Ok(mut hit_points) = engine_state.world.get::<&mut HitPoints>(target) {
                hit_points.restore(1);
            }
        }
    }
}
