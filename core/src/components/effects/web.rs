//! A web that holds a creature until it is destroyed (the Giant Spider's Web, the
//! Ettercap's Web Strand).
//!
//! SRD 5.2.1 (CC-BY-4.0), Giant Spider, Web: "Failure: The target has the
//! Restrained condition until the web is destroyed (AC 10; HP 5; Vulnerability
//! to Fire damage; Immunity to Poison and Psychic damage)." Core has no objects,
//! so the web is the narrowest honest thing it can carry: the effect laid on the
//! held creature, with the web's Armor Class, Hit Points, Vulnerabilities and
//! Immunities ([`WebDefinition`]). Any creature can attack the web with a weapon
//! it wields ([`ATTACK_WEB`], a loadout attack action whose targeting takes only
//! a creature a web holds): the attack roll is made against the web's AC, and
//! the damage, after the web's Vulnerabilities and Immunities, goes to the web,
//! not to the creature. When the web's damage reaches its Hit Points the web is
//! destroyed and the effect ends, the Restrained condition (its child) with it.

use std::sync::LazyLock;

use hecs::{Entity, World};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        damage::{
            DamageMitigationEffect, DamageMitigationResult, DamageResistances, DamageRollResult,
            DamageType, MitigationOperation,
        },
        effects::{effect::EffectInstanceId, effect_manager::EffectManager},
        id::{ActionId, EffectId},
        items::equipment::armor::{ArmorClass, ArmorDexterityBonus},
        modifier::ModifierSource,
    },
    engine::engine_state::EngineState,
    systems,
};

/// The loadout attack action that attacks the web holding a creature.
pub static ATTACK_WEB: LazyLock<ActionId> =
    LazyLock::new(|| ActionId::new("nat20_core", "action.attack_web"));

/// The web an effect holds its creature with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WebDefinition {
    /// The web's Armor Class, e.g. 10 ("AC 10")
    pub armor_class: u8,
    /// The web's Hit Points, e.g. 5 ("HP 5"); the web is destroyed when the
    /// damage dealt to it reaches them
    pub hit_points: u32,
    /// Damage types the web takes double damage from ("Vulnerability to Fire
    /// damage")
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vulnerabilities: Vec<DamageType>,
    /// Damage types the web takes no damage from ("Immunity to Poison and
    /// Psychic damage")
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub immunities: Vec<DamageType>,
}

/// The web holding `entity`: the effect instance, the effect, its web and the
/// damage the web has taken so far.
fn web(world: &World, entity: Entity) -> Option<(EffectInstanceId, EffectId, WebDefinition, u32)> {
    let manager = world.get::<&EffectManager>(entity).ok()?;
    manager.values().find_map(|instance| {
        instance.effect().web.clone().map(|web| {
            (
                instance.instance_id,
                instance.effect_id.clone(),
                web,
                instance.web_damage,
            )
        })
    })
}

/// Whether `action_id` attacks the web holding its target rather than the target.
pub fn attacks_web(action_id: &ActionId) -> bool {
    *action_id == *ATTACK_WEB
}

/// Whether a web holds `entity`: [`ATTACK_WEB`]'s targeting takes only such a
/// creature (`EntityFilter::HeldByWeb`).
pub fn holds(world: &World, entity: Entity) -> bool {
    web(world, entity).is_some()
}

/// The Armor Class an attack with `action_id` on `target` is made against: the
/// web's, when the action attacks the web holding it.
pub fn armor_class(world: &World, action_id: &ActionId, target: Entity) -> Option<ArmorClass> {
    if !attacks_web(action_id) {
        return None;
    }
    let (_, effect_id, web, _) = web(world, target)?;
    Some(ArmorClass::new(
        web.armor_class as i32,
        ModifierSource::Effect(effect_id),
        ArmorDexterityBonus::Limited(0),
    ))
}

/// Deals `roll` to the web holding `target`, after the web's Vulnerabilities
/// and Immunities; a web whose damage reaches its Hit Points is destroyed and
/// its effect ends. Returns the damage the web took.
pub fn damage(
    engine_state: &mut EngineState,
    target: Entity,
    roll: &DamageRollResult,
) -> Option<DamageMitigationResult> {
    let (instance_id, effect_id, web, taken) = web(&engine_state.world, target)?;
    let mut resistances = DamageResistances::new();
    for (types, operation) in [
        (&web.vulnerabilities, MitigationOperation::Vulnerability),
        (&web.immunities, MitigationOperation::Immunity),
    ] {
        for damage_type in types {
            resistances.add_effect(
                *damage_type,
                DamageMitigationEffect {
                    source: ModifierSource::Effect(effect_id.clone()),
                    operation: operation.clone(),
                },
            );
        }
    }
    let result = resistances.apply(roll);
    let taken = taken + result.total.max(0) as u32;
    if taken >= web.hit_points {
        systems::effects::remove_effect(engine_state, target, &instance_id);
    } else if let Ok(mut manager) = engine_state.world.get::<&mut EffectManager>(target)
        && let Some(instance) = manager.get_mut(&instance_id)
    {
        instance.web_damage = taken;
    }
    Some(result)
}
