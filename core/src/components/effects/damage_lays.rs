//! An effect that damage lays on the creature that takes it (the Troll Limb's Regeneration: "If
//! the limb takes Acid or Fire damage, this trait doesn't function on the limb's next turn").
//!
//! It asks for damage taken: a blow that a Resistance or an Immunity brings to 0 lays nothing.

use hecs::Entity;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        damage::{DamageMitigationResult, DamageType},
        id::EffectId,
        modifier::ModifierSource,
    },
    engine::engine_state::EngineState,
    systems,
};

/// What damage of some types lays on the effect's creature
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DamageLays {
    /// The damage that does it
    pub types: Vec<DamageType>,
    /// The effect it lays, until something ends it
    pub effect: EffectId,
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
    let laid: Vec<(EffectId, EffectId)> = systems::effects::effects(&engine_state.world, entity)
        .values()
        .filter_map(|instance| {
            let lays = instance.effect().damage_lays.as_ref()?;
            lays.types
                .iter()
                .any(took)
                .then(|| (instance.effect_id.clone(), lays.effect.clone()))
        })
        .collect();
    for (by, effect) in laid {
        systems::effects::add_permanent_effect(
            engine_state,
            entity,
            effect,
            &ModifierSource::Effect(by),
            None,
        );
    }
}
