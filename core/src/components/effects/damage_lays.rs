//! An effect that damage lays on the creature that takes it (the Troll Limb's Regeneration: "If
//! the limb takes Acid or Fire damage, this trait doesn't function on the limb's next turn").
//!
//! It asks for damage taken: a blow that a Resistance or an Immunity brings to 0 lays nothing.

use hecs::Entity;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::action::ActionConditionResolution,
        damage::{DamageMitigationResult, DamageType},
        effects::effect::{EffectInstanceTemplate, EffectLifetimeTemplate},
        id::EffectId,
        modifier::ModifierSource,
    },
    engine::engine_state::EngineState,
    systems,
};

/// What damage of some types lays on the effect's creature
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DamageLays {
    /// The damage that does it
    pub types: Vec<DamageType>,
    /// The effect it lays
    pub effect: EffectId,
    /// How long that lasts. Absent: until something ends it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifetime: Option<EffectLifetimeTemplate>,
}

/// The creature has been dealt damage
pub(crate) fn on_damage(
    engine_state: &mut EngineState,
    entity: Entity,
    damage: &DamageMitigationResult,
) {
    let took = |damage_type: &DamageType| {
        damage
            .components
            .iter()
            .any(|component| component.damage_type == *damage_type && component.after_mods > 0)
    };
    let laid: Vec<(EffectId, DamageLays)> = systems::effects::effects(&engine_state.world, entity)
        .values()
        .filter_map(|instance| {
            let lays = instance.effect().damage_lays.as_ref()?;
            lays.types
                .iter()
                .any(took)
                .then(|| (instance.effect_id.clone(), lays.clone()))
        })
        .collect();
    for (by, lays) in laid {
        systems::effects::add_effect_template(
            engine_state,
            entity,
            entity,
            ModifierSource::Effect(by),
            &EffectInstanceTemplate {
                effect_id: lays.effect,
                lifetime: lays.lifetime.unwrap_or(EffectLifetimeTemplate::Permanent),
                end_condition: None,
                grapple: None,
            },
            None,
            ActionConditionResolution::Unconditional,
        );
    }
}
