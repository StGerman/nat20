//! Rampage (SRD 5.2.1, Gnoll Warrior and Giant Hyena, a Bonus Action): "Immediately
//! after dealing damage to a creature that was already Bloodied, the hyena can move
//! up to half its Speed, and it makes one Bite attack."
//!
//! The effect names the Bonus Action that starts the Rampage and the weapon of its
//! one attack. Damage this creature's action deals to a target that was Bloodied
//! before it arrived ([`was_bloodied_before_damage`]) makes the Rampage ready; any
//! other action of this creature, or the start of its next turn, ends that, so it
//! is usable only right after. Taking the Rampage action spends the Bonus Action,
//! lays its movement (an effect of the action, e.g. half Speed of extra movement)
//! and grants one attack with the named weapon that costs no Action. Another
//! action before that attack forfeits it. The Bonus Action keeps it to one a turn;
//! a use limit (1/Day) is a cost on the action.
//!
//! [`was_bloodied_before_damage`]: crate::components::health::bloodied::was_bloodied_before_damage

use std::{str::FromStr, sync::Arc};

use hecs::Entity;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::action::{ActionContext, ActionResultComponent},
        effects::hooks::{
            ActionHook, ActionResultHook, ActionUsabilityHook, ResourceCostHook, TurnStartHook,
        },
        health::bloodied::was_bloodied_before_damage,
        id::{ActionId, EffectId, ItemId, ResourceId},
        scratchpad::Scratchpad,
    },
    engine::engine_state::EngineState,
    systems,
};

const ACTION: &str = "nat20_core::resource.action";

/// A Rampage: the Bonus Action that starts it and the weapon of its one attack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RampageDefinition {
    /// The action that starts the Rampage, a Bonus Action that lays its movement,
    /// e.g. `action.monster.giant_hyena_rampage`
    pub action: ActionId,
    /// The weapon of the Rampage's one attack ("it makes one Bite attack")
    pub weapon: ItemId,
}

/// The hooks that carry a Rampage on an effect.
pub struct RampageHooks {
    pub on_action: ActionHook,
    pub on_action_result: ActionResultHook,
    pub on_action_usability: ActionUsabilityHook,
    pub on_resource_cost: ResourceCostHook,
    pub on_turn_start: TurnStartHook,
}

/// The Rampage is ready: this creature has just damaged a creature that was
/// already Bloodied.
fn ready_key(effect_id: &EffectId) -> String {
    format!("rampage.{effect_id}.ready")
}

/// The Rampage was taken and its attack is still to be made.
fn attack_key(effect_id: &EffectId) -> String {
    format!("rampage.{effect_id}.attack")
}

fn flag(engine_state: &EngineState, entity: Entity, key: &str) -> bool {
    systems::helpers::get_component::<Scratchpad>(&engine_state.world, entity)
        .get::<bool>(key)
        .copied()
        .unwrap_or(false)
}

fn set_flag(engine_state: &mut EngineState, entity: Entity, key: &str, value: bool) {
    let scratchpad =
        systems::helpers::get_component_mut::<Scratchpad>(&mut engine_state.world, entity);
    if value {
        scratchpad.insert(key.to_string(), true);
    } else {
        scratchpad.remove(key);
    }
}

/// Whether `context` is an attack with `weapon`.
fn attacks_with(
    engine_state: &EngineState,
    entity: Entity,
    context: &ActionContext,
    weapon: &ItemId,
) -> bool {
    if !context.is_weapon_attack() {
        return false;
    }
    let Some(slot) = context.attack.as_ref().and_then(|attack| attack.slot) else {
        return false;
    };
    systems::loadout::loadout(&engine_state.world, entity).item_in_slot(&slot) == Some(weapon)
}

impl RampageDefinition {
    pub fn hooks(&self, effect_id: &EffectId) -> RampageHooks {
        let ready = ready_key(effect_id);
        let attack = attack_key(effect_id);

        let on_action: ActionHook = {
            let (definition, ready, attack) = (self.clone(), ready.clone(), attack.clone());
            Arc::new(move |engine_state, data| {
                let actor = data.actor.id();
                let starts = data.action_id == definition.action;
                if starts {
                    // The Rampage is taken: its one attack is now to be made
                    set_flag(engine_state, actor, &attack, true);
                } else if flag(engine_state, actor, &attack) {
                    // The Rampage's attack, or another action that forfeits it
                    set_flag(engine_state, actor, &attack, false);
                }
                // Anything after the damage ends "immediately after"; damage this
                // action deals makes it ready again
                set_flag(engine_state, actor, &ready, false);
            })
        };

        let on_action_result: ActionResultHook = {
            let (definition, ready) = (self.clone(), ready.clone());
            Arc::new(move |engine_state, data, result| {
                if data.action_id == definition.action {
                    return;
                }
                let damaged = result.components.iter().any(|component| {
                    matches!(component, ActionResultComponent::Damage(damage)
                        if damage.damage_taken.as_ref().is_some_and(|taken| taken.total > 0))
                });
                if damaged && was_bloodied_before_damage(&engine_state.world, result.target.id()) {
                    set_flag(engine_state, data.actor.id(), &ready, true);
                }
            })
        };

        let on_action_usability: ActionUsabilityHook = {
            let (definition, ready) = (self.clone(), ready.clone());
            Arc::new(move |engine_state, entity, action_id, _context| {
                (*action_id == definition.action && !flag(engine_state, entity, &ready)).then(
                    || {
                        "Rampage follows only damage to a creature that was already Bloodied"
                            .to_string()
                    },
                )
            })
        };

        let on_resource_cost: ResourceCostHook = {
            let (definition, attack) = (self.clone(), attack.clone());
            let action = ResourceId::from_str(ACTION).unwrap();
            Arc::new(move |engine_state, entity, _action_id, context, cost| {
                if cost.contains_key(&action)
                    && flag(engine_state, entity, &attack)
                    && attacks_with(engine_state, entity, context, &definition.weapon)
                {
                    // Part of the Rampage's Bonus Action
                    cost.remove(&action);
                }
            })
        };

        let on_turn_start: TurnStartHook = Arc::new(move |engine_state, entity| {
            set_flag(engine_state, entity, &ready, false);
            set_flag(engine_state, entity, &attack, false);
        });

        RampageHooks {
            on_action,
            on_action_result,
            on_action_usability,
            on_resource_cost,
            on_turn_start,
        }
    }
}
