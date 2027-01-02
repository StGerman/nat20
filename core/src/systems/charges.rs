//! Charges (SRD 5.2.1, Magic Items, Charges; nat20-table's Things design, rules
//! Ch1 to Ch4).
//!
//! - The charges spent are one count per item id for the whole game, on the
//!   engine state (`EngineState::item_charges`): wearing, taking off, giving,
//!   dropping and picking up leave it as it was. Two copies of one item share it
//!   (decision 0154, option C) (Ch1).
//! - An action with `item_charges` is offered only while its item has that many
//!   left, and spends them as it starts (`systems::actions`) (Ch2).
//! - At dawn each item that regains charges rolls its dice and regains that
//!   many, up to its maximum; the caller says when dawn is ([`regain_at_dawn`])
//!   (Ch3).
//! - Where the item says so, spending its last charge rolls 1d20; on the stated
//!   number the item is destroyed and leaves its holder (Ch4). A destroyed
//!   item's count starts afresh, so the next one found is full.
//! - An action with `item_uses` can be taken that many times with its item, ever
//!   (the patches of the Robe of Useful Items). Dice in the number are rolled at
//!   the first use, as an event; until then nobody knows it. When an item with
//!   `spent_becomes` has no use left, the ordinary item takes its place and the
//!   next one found is whole.

use hecs::Entity;
use strum::IntoEnumIterator;

use crate::{
    components::{
        actions::{
            action::{Action, ActionContext},
            make::ItemUses,
        },
        dice::{DiceSet, DieSize},
        id::{ActionId, EntityIdentifier, ItemId},
        items::{
            charges::ChargesDefinition,
            equipment::slots::EquipmentSlot,
            inventory::{ItemContainer, ItemInstance},
        },
    },
    engine::{
        engine_state::EngineState,
        event::{Event, EventKind, EventScope},
    },
    registry::registry::ItemsRegistry,
    systems,
};

/// The item's charges, if it has any
pub fn definition(item: &ItemId) -> Option<ChargesDefinition> {
    ItemsRegistry::get(item).and_then(|instance| instance.item().charges.clone())
}

/// How many charges the item has left, if it has charges
pub fn left(engine_state: &EngineState, item: &ItemId) -> Option<u32> {
    let definition = definition(item)?;
    Some(
        definition
            .max
            .saturating_sub(engine_state.item_charges.spent(item)),
    )
}

/// Whether the item has `amount` charges left
pub fn can_spend(engine_state: &EngineState, item: &ItemId, amount: u32) -> bool {
    left(engine_state, item).is_some_and(|left| left >= amount)
}

/// Spends the item's charges for the creature's action. Its last, if the item
/// says so, rolls 1d20 that may destroy it
pub fn spend(engine_state: &mut EngineState, entity: Entity, item: &ItemId, amount: u32) {
    if let Some(definition) = definition(item) {
        spend_from(engine_state, entity, item, amount, &definition);
    }
}

fn spend_from(
    engine_state: &mut EngineState,
    entity: Entity,
    item: &ItemId,
    amount: u32,
    definition: &ChargesDefinition,
) {
    engine_state.item_charges.spend(item, amount);
    let left = definition
        .max
        .saturating_sub(engine_state.item_charges.spent(item));
    engine_state.process_event(Event::new(EventKind::ChargesSpent {
        entity: EntityIdentifier::from_world(&engine_state.world, entity),
        item: item.clone(),
        spent: amount,
        left,
    }));
    if left > 0 {
        return;
    }
    if definition.destroyed_with_last_charge {
        destroy(engine_state, entity, item);
        return;
    }
    let Some(destroyed_on) = definition.last_charge_destroyed_on else {
        return;
    };
    let roll = DiceSet::new(1, DieSize::D20).roll();
    let destroyed = roll.total() <= destroyed_on;
    if destroyed {
        destroy(engine_state, entity, item);
    }
    engine_state.process_event(Event::new(EventKind::LastChargeRolled {
        entity: EntityIdentifier::from_world(&engine_state.world, entity),
        item: item.clone(),
        roll,
        destroyed_on,
        destroyed,
    }));
}

/// The item in the action's context and the number of uses the action has with it
fn uses_of(action: &Action, context: &ActionContext) -> Option<(ItemId, ItemUses)> {
    let item = context.carried_item().or(context.worn_item())?;
    Some((item.clone(), action.item_uses.clone()?))
}

/// How many times more the action can be taken with its item; `None` for one without a
/// number, or whose dice are not rolled yet
pub fn uses_left(engine_state: &EngineState, item: &ItemId, action: &ActionId) -> Option<u32> {
    let uses = systems::actions::get_action(action)?.item_uses.as_ref()?;
    engine_state
        .item_charges
        .uses_left(item, action)
        .or(uses.fixed())
}

/// The item whose action has no use left, if that keeps the action from being taken
pub fn used_out(
    engine_state: &EngineState,
    action: &Action,
    context: &ActionContext,
) -> Option<ItemId> {
    let (item, _) = uses_of(action, context)?;
    (uses_left(engine_state, &item, action.id()) == Some(0)).then_some(item)
}

/// Spends one use of the action with its item, rolling first for how many there are when
/// dice decide it
pub fn spend_use(
    engine_state: &mut EngineState,
    entity: Entity,
    action: &Action,
    context: &ActionContext,
) {
    let Some((item, uses)) = uses_of(action, context) else {
        return;
    };
    let left = uses_left(engine_state, &item, action.id()).unwrap_or_else(|| {
        let (uses, rolls) = uses.roll();
        engine_state.process_event(Event::new(EventKind::ItemUsesRolled {
            entity: EntityIdentifier::from_world(&engine_state.world, entity),
            item: item.clone(),
            action: action.id().clone(),
            rolls,
            uses,
        }));
        uses
    });
    engine_state
        .item_charges
        .set_uses_left(&item, action.id(), left.saturating_sub(1));
    become_ordinary(engine_state, entity, &item);
}

/// "Once the last patch is removed, the robe becomes an ordinary garment", which goes into
/// the pack
fn become_ordinary(engine_state: &mut EngineState, entity: Entity, item: &ItemId) {
    let Some(instance) = ItemsRegistry::get(item) else {
        return;
    };
    let Some(ordinary) = instance.item().spent_becomes.clone() else {
        return;
    };
    let ItemInstance::Equipment(equipment) = instance else {
        return;
    };
    let any_left = equipment
        .actions
        .iter()
        .any(|action| uses_left(engine_state, item, action) != Some(0));
    if !any_left {
        // The one worn is the one used, whatever lies in the pack
        if take_off(engine_state, entity, item) {
            engine_state.item_charges.start_afresh(item);
        } else {
            destroy(engine_state, entity, item);
        }
        systems::inventory::add_item(&mut engine_state.world, entity, ordinary);
    }
}

/// One copy of the item leaves the creature, from its pack or from where it
/// wears it, and the item's count starts afresh
pub fn destroy(engine_state: &mut EngineState, entity: Entity, item: &ItemId) {
    if systems::inventory::item_count(&engine_state.world, entity, item) > 0 {
        systems::inventory::use_up_item(&mut engine_state.world, entity, item);
        systems::attunement::sync_carried(engine_state, entity);
    } else {
        take_off(engine_state, entity, item);
    }
    engine_state.item_charges.start_afresh(item);
}

/// Takes the item from where the creature wears or holds it, if it does
pub(crate) fn take_off(engine_state: &mut EngineState, entity: Entity, item: &ItemId) -> bool {
    let slot = EquipmentSlot::iter().find(|slot| {
        systems::loadout::loadout(&engine_state.world, entity).item_in_slot(slot) == Some(item)
    });
    if let Some(slot) = &slot {
        systems::channel_divinity::leaves_the_hand(engine_state, entity, slot);
        systems::loadout::unequip(engine_state, entity, slot);
    }
    slot.is_some()
}

/// Dawn: each item with charges spent that regains some at dawn rolls for them,
/// in a fixed order so a seeded game repeats; each once a day spell of an item
/// can be cast from it again. A creature called until dawn is gone
pub fn regain_at_dawn(engine_state: &mut EngineState) {
    systems::called::on_dawn(engine_state);
    systems::made_items::on_dawn(engine_state);
    engine_state.item_charges.regain_spells();
    for item in engine_state.item_charges.spent_items() {
        let Some(regain) = definition(&item).and_then(|definition| definition.regain_at_dawn)
        else {
            continue;
        };
        let (amount, roll) = regain.roll(engine_state.item_charges.spent(&item));
        let regained = engine_state.item_charges.regain(&item, amount);
        let left = left(engine_state, &item).unwrap_or(0);
        // Dawn belongs to no creature and no fight
        engine_state.process_event_scoped(
            EventScope::Global,
            Event::new(EventKind::ChargesRegained {
                item,
                roll,
                regained,
                left,
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_utils::scenario::Scenario;

    /// No item in core yet has a last-charge roll (the Wand of Magic Missiles
    /// comes with casting from an item), so these give the pipes one
    fn last_charge(destroyed_on: u32) -> (Scenario, ItemId, ChargesDefinition) {
        let mut scenario = Scenario::new();
        scenario
            .spawn_hero("hero", "hero.fighter")
            .position([0.0, 0.0, 0.0], true)
            .spawn();
        let item = ItemId::from("item.pipes_of_haunting");
        scenario.probe("hero").give_item(item.clone());
        let definition = ChargesDefinition {
            max: 1,
            regain_at_dawn: None,
            last_charge_destroyed_on: Some(destroyed_on),
            destroyed_with_last_charge: false,
        };
        (scenario, item, definition)
    }

    fn rolled(scenario: &Scenario) -> Vec<(u32, bool)> {
        scenario
            .engine_state
            .event_log
            .events
            .iter()
            .filter_map(|event| match &event.kind {
                EventKind::LastChargeRolled {
                    roll, destroyed, ..
                } => Some((roll.total(), *destroyed)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_last_charge_rolls_a_d20_that_can_destroy_the_item() {
        let (mut scenario, item, definition) = last_charge(20);
        let hero = scenario.entity("hero");
        spend_from(&mut scenario.engine_state, hero, &item, 1, &definition);
        let rolls = rolled(&scenario);
        assert_eq!(rolls.len(), 1);
        assert!(rolls[0].1, "every d20 roll is 20 or less");
        assert_eq!(
            systems::inventory::item_count(&scenario.engine_state.world, hero, &item),
            0
        );
        // The next one found is full
        assert_eq!(scenario.engine_state.item_charges.spent(&item), 0);
    }

    #[test]
    fn an_item_destroyed_with_its_last_charge_rolls_nothing() {
        let (mut scenario, item, mut definition) = last_charge(20);
        definition.last_charge_destroyed_on = None;
        definition.destroyed_with_last_charge = true;
        let hero = scenario.entity("hero");
        spend_from(&mut scenario.engine_state, hero, &item, 1, &definition);
        assert!(rolled(&scenario).is_empty());
        assert_eq!(
            systems::inventory::item_count(&scenario.engine_state.world, hero, &item),
            0
        );
        assert_eq!(scenario.engine_state.item_charges.spent(&item), 0);
    }

    #[test]
    fn a_last_charge_roll_above_the_number_keeps_the_item() {
        let (mut scenario, item, definition) = last_charge(0);
        let hero = scenario.entity("hero");
        spend_from(&mut scenario.engine_state, hero, &item, 1, &definition);
        assert_eq!(rolled(&scenario).len(), 1);
        assert!(!rolled(&scenario)[0].1);
        assert_eq!(
            systems::inventory::item_count(&scenario.engine_state.world, hero, &item),
            1
        );
        assert_eq!(scenario.engine_state.item_charges.spent(&item), 1);
    }

    #[test]
    fn a_charge_short_of_the_last_rolls_nothing() {
        let (mut scenario, item, mut definition) = last_charge(20);
        definition.max = 2;
        let hero = scenario.entity("hero");
        spend_from(&mut scenario.engine_state, hero, &item, 1, &definition);
        assert!(rolled(&scenario).is_empty());
    }
}
