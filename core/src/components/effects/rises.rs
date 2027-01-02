//! What some attacks leave on a corpse: it will rise (the Wight's Life Drain: "A Humanoid slain by
//! this attack rises 24 hours later as a Zombie under the wight's control, unless the Humanoid is
//! restored to life or its body is destroyed"; the Shadow's Draining Swipe: "If a Humanoid is slain
//! by this attack, a Shadow rises from the corpse 1d4 hours later").
//!
//! Hours later the fight is over, so nothing rises here: the corpse has an effect that says what
//! it will be, and whoever runs the game counts the hours and brings it in. A hero at 0 Hit Points
//! is dying, not slain; one this kills outright is.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::action::ActionResult,
        effects::effect::{EffectInstanceTemplate, EffectLifetimeTemplate},
        health::life_state::LifeState,
        id::{ActionId, EffectId, ItemId},
        modifier::ModifierSource,
        species::CreatureType,
    },
    engine::{action_prompt::ActionData, engine_state::EngineState},
    systems,
};

/// The attack that does it, whom it does it to, and the effect it leaves
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SlainRise {
    /// The weapon that slays (the Shadow's Draining Swipe)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapon: Option<ItemId>,
    /// Or the action (the Wight's Life Drain)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<ActionId>,
    /// Whose corpses rise
    pub creature_types: Vec<CreatureType>,
    /// The effect left on the corpse
    pub effect: EffectId,
}

impl SlainRise {
    fn slew_with(&self, engine_state: &EngineState, data: &ActionData) -> bool {
        if self.action.as_ref() == Some(&data.action_id) {
            return true;
        }
        let Some(weapon) = &self.weapon else {
            return false;
        };
        data.context.equipped_slot().is_some_and(|slot| {
            systems::loadout::loadout(&engine_state.world, data.actor.id())
                .item_in_slot(slot)
                .is_some_and(|held| held == weapon)
        })
    }
}

/// An action had its result, and whatever rode on it has happened
pub(crate) fn on_action_result(
    engine_state: &mut EngineState,
    data: &ActionData,
    result: &ActionResult,
) {
    let target = result.target.id();
    let slain = engine_state
        .world
        .get::<&LifeState>(target)
        .is_ok_and(|state| *state == LifeState::Dead);
    let Ok(creature_type) = engine_state
        .world
        .get::<&CreatureType>(target)
        .map(|creature_type| (*creature_type).clone())
    else {
        return;
    };
    if !slain {
        return;
    }
    let left: Vec<(EffectId, EffectId)> =
        systems::effects::effects(&engine_state.world, data.actor.id())
            .values()
            .filter_map(|instance| {
                let rise = instance.effect().slain_rise.as_ref()?;
                (rise.creature_types.contains(&creature_type) && rise.slew_with(engine_state, data))
                    .then(|| (instance.effect_id.clone(), rise.effect.clone()))
            })
            .collect();
    for (by, effect) in left {
        // Its slayer is its applier: what rises is "under the wight's control"
        systems::effects::add_effect_template(
            engine_state,
            data.actor.id(),
            target,
            ModifierSource::Effect(by),
            &EffectInstanceTemplate {
                effect_id: effect,
                lifetime: EffectLifetimeTemplate::Permanent,
                end_condition: None,
                grapple: None,
            },
            Some(&data.context),
            result.resolution().clone(),
        );
    }
}
