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
//!
//! A Multiattack may also take uses of named actions (ENG-68 part 5): "The snake
//! makes one Bite attack and uses Constrict", "two Pincer attacks and uses
//! Paralyzing Tentacles". Each listed action is one more part of the
//! Multiattack, made with a charge in place of the action like an attack, and
//! starts the Multiattack when it spends the action itself. A use that
//! `replaces_attack` stands in for one of the attacks instead ("It can replace
//! one attack with a use of Life Drain"): it counts against the attacks, so the
//! Multiattack makes no more parts with it than without it. `total` caps the
//! attacks over all listed weapons ("two attacks, using Necrotic Sword or
//! Necrotic Bow in any combination"); with none, it is the sum of their counts.

use std::{str::FromStr, sync::Arc};

use hecs::Entity;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::action::ActionContext,
        effects::hooks::{ActionHook, ResourceCostHook, TurnStartHook},
        id::{ActionId, EffectId, ItemId, ResourceId},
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

/// The attacks a Multiattack is made of, e.g. one Bite and one Claw, and the uses
/// of named actions it takes, e.g. Constrict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MultiattackDefinition {
    #[serde(default)]
    pub attacks: Vec<MultiattackAttack>,
    /// How many attacks the Multiattack makes in all, with the listed weapons in
    /// any combination ("two attacks, using Necrotic Sword or Necrotic Bow in any
    /// combination"); the sum of the attacks' counts when absent
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u8>,
    /// The uses of named actions the Multiattack takes ("and uses Constrict") or
    /// may take in place of an attack ("It can replace one attack with a use of
    /// Life Drain")
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<MultiattackAction>,
}

/// One named action of a Multiattack: the action, how many times the
/// Multiattack uses it, and whether each use replaces an attack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MultiattackAction {
    pub action: ActionId,
    #[serde(default = "one")]
    pub count: u8,
    /// When true a use takes the place of one of the attacks and the Multiattack
    /// makes one attack fewer ("It can replace one attack with a use of Life
    /// Drain"); when false it is made besides the attacks ("and uses Constrict")
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub replaces_attack: bool,
}

/// What one action of a creature is to a Multiattack: an attack with a listed
/// weapon, or a use of a listed action.
#[derive(Debug, Clone)]
enum Part {
    Weapon(ItemId),
    Action {
        action: ActionId,
        replaces_attack: bool,
    },
}

impl Part {
    /// The scratchpad key of how many of this part have been made.
    fn key(&self, key_prefix: &str) -> String {
        match self {
            Part::Weapon(weapon) => format!("{key_prefix}{weapon}"),
            Part::Action { action, .. } => format!("{key_prefix}{action}"),
        }
    }

    /// Whether the part counts against the attacks.
    fn is_attack(&self) -> bool {
        match self {
            Part::Weapon(_) => true,
            Part::Action {
                replaces_attack, ..
            } => *replaces_attack,
        }
    }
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
    /// How many attacks the Multiattack makes.
    fn attack_total(&self) -> u8 {
        self.total
            .unwrap_or_else(|| self.attacks.iter().map(|attack| attack.count).sum())
    }

    /// How many parts the Multiattack makes: its attacks and the uses of actions
    /// made besides them.
    fn total(&self) -> u8 {
        self.attack_total()
            + self
                .actions
                .iter()
                .filter(|action| !action.replaces_attack)
                .map(|action| action.count)
                .sum::<u8>()
    }

    fn count(&self, weapon: &ItemId) -> u8 {
        self.attacks
            .iter()
            .filter(|attack| &attack.weapon == weapon)
            .map(|attack| attack.count)
            .sum()
    }

    fn part_count(&self, part: &Part) -> u8 {
        match part {
            Part::Weapon(weapon) => self.count(weapon),
            Part::Action { action, .. } => self
                .actions
                .iter()
                .filter(|listed| &listed.action == action)
                .map(|listed| listed.count)
                .sum(),
        }
    }

    /// The part the action is of this Multiattack: an attack with a listed weapon,
    /// or a listed action.
    fn part(
        &self,
        engine_state: &EngineState,
        entity: Entity,
        action_id: &ActionId,
        context: &ActionContext,
    ) -> Option<Part> {
        if let Some(weapon) = listed_weapon(engine_state, self, entity, context) {
            return Some(Part::Weapon(weapon));
        }
        self.actions
            .iter()
            .find(|listed| &listed.action == action_id)
            .map(|listed| Part::Action {
                action: listed.action.clone(),
                replaces_attack: listed.replaces_attack,
            })
    }

    /// Whether the Multiattack has this part left to make: its own count, and,
    /// for an attack, the attacks in all.
    fn has_left(
        &self,
        engine_state: &EngineState,
        entity: Entity,
        part: &Part,
        key_prefix: &str,
    ) -> bool {
        let made_part = made(engine_state, entity, &part.key(key_prefix));
        if i32::from(self.part_count(part)) <= made_part {
            return false;
        }
        !part.is_attack()
            || i32::from(self.attack_total()) > made(engine_state, entity, &attacks_key(key_prefix))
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
                let Some(part) =
                    definition.part(engine_state, actor, &data.action_id, &data.context)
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
                let mut keys = vec![part.key(&key_prefix)];
                if part.is_attack() {
                    keys.push(attacks_key(&key_prefix));
                }
                for key in keys {
                    let made = made(engine_state, actor, &key);
                    systems::helpers::get_component_mut::<Scratchpad>(
                        &mut engine_state.world,
                        actor,
                    )
                    .insert(key, made + 1);
                }
            })
        };

        let on_resource_cost: ResourceCostHook = {
            let definition = self.clone();
            let (action, extra_attack) = (action.clone(), extra_attack.clone());
            let key_prefix = key_prefix.clone();
            Arc::new(move |engine_state, entity, action_id, context, cost| {
                if !cost.contains_key(&action) {
                    return;
                }
                let Some(part) = definition.part(engine_state, entity, action_id, context) else {
                    return;
                };
                let charge = ResourceAmount::Flat(1);
                let has_charge =
                    systems::helpers::get_component::<ResourceMap>(&engine_state.world, entity)
                        .can_afford(&extra_attack, &charge);
                if has_charge && definition.has_left(engine_state, entity, &part, &key_prefix) {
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
    let slot = *context.equipped_slot()?;
    let loadout = systems::loadout::loadout(&engine_state.world, entity);
    let weapon = systems::wear::unworn(loadout.item_in_slot(&slot)?);
    (definition.count(&weapon) > 0).then_some(weapon)
}

/// The scratchpad key of how many attacks this Multiattack has made in all.
fn attacks_key(key_prefix: &str) -> String {
    format!("{key_prefix}attacks")
}

/// How many parts under `key` this Multiattack has made.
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
            total: None,
            actions: vec![],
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
