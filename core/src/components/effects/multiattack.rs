//! Multiattack over named attacks (SRD 5.2.1 monster stat blocks): "The bear makes
//! one Bite attack and one Claw attack", "two Claw attacks and one Bite attack".
//!
//! An effect lists the attacks by weapon item with a count each. The first attack
//! with a listed weapon that spends the creature's action starts the Multiattack:
//! it grants the rest of the listed attacks as charges of the Extra Attack
//! resource, and every later attack with a listed weapon spends one of them in
//! place of the action, but only while that weapon has attacks left in the list.
//! An attack with a weapon that has none left still costs the action, which is
//! spent, so it can't be made. Like Extra Attack, the charges lapse at the start
//! of the creature's next turn.

use std::{str::FromStr, sync::Arc};

use hecs::Entity;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::action::ActionContext,
        effects::hooks::{ActionHook, ResourceCostHook, TurnStartHook},
        id::{EffectId, ItemId, ResourceId},
        modifier::ModifierSource,
        resource::{
            ResourceAmount, ResourceBudgetKind, ResourceMap, ResourceMergeOperation,
            ResourceMergePolicy,
        },
        scratchpad::Scratchpad,
    },
    engine::engine_state::EngineState,
    systems,
};

const ACTION: &str = "nat20_core::resource.action";
const EXTRA_ATTACK: &str = "nat20_core::resource.extra_attack";

/// The attacks a Multiattack is made of, e.g. one Bite and one Claw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MultiattackDefinition {
    pub attacks: Vec<MultiattackAttack>,
}

/// One named attack of a Multiattack: the weapon item it is made with and how
/// many times the Multiattack makes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MultiattackAttack {
    pub weapon: ItemId,
    #[serde(default = "one")]
    pub count: u8,
}

fn one() -> u8 {
    1
}

/// The hooks that carry a Multiattack on an effect.
pub struct MultiattackHooks {
    pub on_action: ActionHook,
    pub on_resource_cost: ResourceCostHook,
    pub on_turn_start: TurnStartHook,
}

impl MultiattackDefinition {
    fn total(&self) -> u8 {
        self.attacks.iter().map(|attack| attack.count).sum()
    }

    fn count(&self, weapon: &ItemId) -> u8 {
        self.attacks
            .iter()
            .filter(|attack| &attack.weapon == weapon)
            .map(|attack| attack.count)
            .sum()
    }

    pub fn hooks(&self, effect_id: &EffectId) -> MultiattackHooks {
        let action = ResourceId::from_str(ACTION).unwrap();
        let extra_attack = ResourceId::from_str(EXTRA_ATTACK).unwrap();
        let key_prefix = format!("multiattack.{effect_id}.");

        let on_action: ActionHook = {
            let definition = self.clone();
            let (action, extra_attack) = (action.clone(), extra_attack.clone());
            let key_prefix = key_prefix.clone();
            let source = ModifierSource::Effect(effect_id.clone());
            Arc::new(move |engine_state, data| {
                let actor = data.actor.id();
                let Some(weapon) = listed_weapon(engine_state, &definition, actor, &data.context)
                else {
                    return;
                };
                if data.resource_cost.contains_key(&action) {
                    // The attack that spends the action starts the Multiattack
                    clear_counts(engine_state, actor, &key_prefix);
                    let rest = definition.total().saturating_sub(1);
                    let resources = systems::helpers::get_component_mut::<ResourceMap>(
                        &mut engine_state.world,
                        actor,
                    );
                    resources.remove(&extra_attack);
                    if rest > 0 {
                        resources
                            .add(
                                extra_attack.clone(),
                                ResourceBudgetKind::from_amount(
                                    &ResourceAmount::Flat(rest),
                                    source.clone(),
                                ),
                                &ResourceMergePolicy {
                                    current_uses: ResourceMergeOperation::Add,
                                    max_uses: ResourceMergeOperation::Add,
                                },
                            )
                            .expect("Multiattack charges are flat");
                    }
                } else if !data.resource_cost.contains_key(&extra_attack) {
                    // Neither the action nor a Multiattack charge, e.g. an
                    // opportunity attack: not part of the Multiattack
                    return;
                }
                let key = format!("{key_prefix}{weapon}");
                let made = made(engine_state, actor, &key);
                systems::helpers::get_component_mut::<Scratchpad>(&mut engine_state.world, actor)
                    .insert(key, made + 1);
            })
        };

        let on_resource_cost: ResourceCostHook = {
            let definition = self.clone();
            let (action, extra_attack) = (action.clone(), extra_attack.clone());
            let key_prefix = key_prefix.clone();
            Arc::new(move |engine_state, entity, _action_id, context, cost| {
                if !cost.contains_key(&action) {
                    return;
                }
                let Some(weapon) = listed_weapon(engine_state, &definition, entity, context) else {
                    return;
                };
                let charge = ResourceAmount::Flat(1);
                let has_charge =
                    systems::helpers::get_component::<ResourceMap>(&engine_state.world, entity)
                        .can_afford(&extra_attack, &charge);
                let made = made(engine_state, entity, &format!("{key_prefix}{weapon}"));
                if has_charge && i32::from(definition.count(&weapon)) > made {
                    cost.replace_resource(&action, &extra_attack, &charge);
                }
            })
        };

        let on_turn_start: TurnStartHook = Arc::new(move |engine_state, entity| {
            systems::helpers::get_component_mut::<ResourceMap>(&mut engine_state.world, entity)
                .remove(&extra_attack);
            clear_counts(engine_state, entity, &key_prefix);
        });

        MultiattackHooks {
            on_action,
            on_resource_cost,
            on_turn_start,
        }
    }
}

/// The weapon a weapon attack is made with, when the Multiattack lists it.
fn listed_weapon(
    engine_state: &EngineState,
    definition: &MultiattackDefinition,
    entity: Entity,
    context: &ActionContext,
) -> Option<ItemId> {
    if !context.is_weapon_attack() {
        return None;
    }
    let slot = context.attack.as_ref()?.slot?;
    let loadout = systems::loadout::loadout(&engine_state.world, entity);
    let weapon = loadout.item_in_slot(&slot)?;
    (definition.count(weapon) > 0).then(|| weapon.clone())
}

/// How many attacks with the weapon under `key` this Multiattack has made.
fn made(engine_state: &EngineState, entity: Entity, key: &str) -> i32 {
    systems::helpers::get_component::<Scratchpad>(&engine_state.world, entity)
        .get::<i32>(key)
        .copied()
        .unwrap_or(0)
}

fn clear_counts(engine_state: &mut EngineState, entity: Entity, key_prefix: &str) {
    let scratchpad =
        systems::helpers::get_component_mut::<Scratchpad>(&mut engine_state.world, entity);
    let keys: Vec<String> = scratchpad
        .keys()
        .filter(|key| key.starts_with(key_prefix))
        .cloned()
        .collect();
    for key in keys {
        scratchpad.remove(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        components::{
            id::{ActionId, EntityIdentifier, MonsterId},
            items::equipment::slots::EquipmentSlot,
            resource::ResourceAmountMap,
            time::{TimeStep, TurnBoundary},
        },
        engine::action_prompt::ActionData,
        test_utils::fixtures,
    };

    /// "Two Claw attacks and one Bite attack", on the Brown Bear's weapons: Bite in
    /// the main hand, Claw in the off hand.
    #[test]
    fn counts_limit_each_weapon() {
        let mut engine_state = fixtures::engine::engine_state();
        let bear = systems::monsters::spawn(
            &mut engine_state,
            &MonsterId::new("nat20_core", "monster.brown_bear"),
        )
        .unwrap();
        let bite = ItemId::new("nat20_core", "item.brown_bear_bite");
        let claw = ItemId::new("nat20_core", "item.brown_bear_claw");
        let definition = MultiattackDefinition {
            attacks: vec![
                MultiattackAttack {
                    weapon: claw,
                    count: 2,
                },
                MultiattackAttack {
                    weapon: bite,
                    count: 1,
                },
            ],
        };
        let hooks = definition.hooks(&EffectId::new("nat20_core", "effect.test.multiattack"));
        let action = ResourceId::from_str(ACTION).unwrap();
        let extra_attack = ResourceId::from_str(EXTRA_ATTACK).unwrap();
        let melee_attack = ActionId::new("nat20_core", "action.melee_attack");
        let claw = ActionContext::melee_weapon(EquipmentSlot::MeleeOffHand);
        let bite = ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand);

        // What the attack costs once the hook has run
        let cost = |engine_state: &EngineState, context: &ActionContext| {
            let mut cost =
                ResourceAmountMap::from_iter([(action.clone(), ResourceAmount::Flat(1))]);
            (hooks.on_resource_cost)(engine_state, bear, &melee_attack, context, &mut cost);
            cost
        };
        // Makes the attack: spends its cost, then runs the action hook
        let attack = |engine_state: &mut EngineState, context: &ActionContext| {
            let cost = cost(engine_state, context);
            systems::helpers::get_component_mut::<ResourceMap>(&mut engine_state.world, bear)
                .spend_all(&cost)
                .unwrap();
            let data = ActionData::new(
                EntityIdentifier::from_world(&engine_state.world, bear),
                melee_attack.clone(),
                context.clone(),
                cost,
                vec![],
            );
            (hooks.on_action)(engine_state, &data);
        };
        let start_turn = |engine_state: &mut EngineState| {
            systems::time::advance_time(
                engine_state,
                bear,
                TimeStep::TurnBoundary {
                    entity: bear,
                    boundary: TurnBoundary::Start,
                },
            );
            (hooks.on_turn_start)(engine_state, bear);
        };
        let charges = |engine_state: &EngineState| {
            let resources =
                systems::helpers::get_component::<ResourceMap>(&engine_state.world, bear);
            (1..=3)
                .rev()
                .find(|n| resources.can_afford(&extra_attack, &ResourceAmount::Flat(*n)))
                .unwrap_or(0)
        };

        start_turn(&mut engine_state);
        attack(&mut engine_state, &claw);
        assert_eq!(charges(&engine_state), 2);
        attack(&mut engine_state, &claw);
        assert_eq!(charges(&engine_state), 1);
        // Both Claws are made: a third would cost the spent action
        assert!(cost(&engine_state, &claw).contains_key(&action));
        assert!(cost(&engine_state, &bite).contains_key(&extra_attack));
        attack(&mut engine_state, &bite);
        assert_eq!(charges(&engine_state), 0);
        assert!(cost(&engine_state, &bite).contains_key(&action));

        // The next turn starts afresh
        start_turn(&mut engine_state);
        attack(&mut engine_state, &bite);
        assert_eq!(charges(&engine_state), 2);
        assert!(cost(&engine_state, &bite).contains_key(&action));
        assert!(cost(&engine_state, &claw).contains_key(&extra_attack));
    }
}
