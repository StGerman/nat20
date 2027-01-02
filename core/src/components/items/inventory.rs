use hecs::{Entity, World};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::action::{ActionMap, ActionProvider},
        id::{ActionId, EffectId, IdProvider, ItemId},
        items::{
            consumable::ConsumableItem,
            equipment::{
                armor::{Armor, Shield},
                equipment::{EquipmentItem, EquipmentKind},
                slots::{EquipmentSlot, SlotProvider},
                weapon::Weapon,
            },
            item::Item,
            money::{MonetaryValue, MonetaryValueError},
            pack::PackItem,
            tool::ToolItem,
        },
    },
    registry::registry::ItemsRegistry,
    systems,
};

#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ItemInstance {
    Item(Item),
    Armor(Armor),
    Shield(Shield),
    Weapon(Weapon),
    Equipment(EquipmentItem),
    Consumable(ConsumableItem),
    Tool(ToolItem),
    Pack(PackItem),
}

impl ItemInstance {
    pub fn is_equippable(&self) -> bool {
        match self {
            ItemInstance::Armor(_) | ItemInstance::Shield(_) | ItemInstance::Weapon(_) => true,
            ItemInstance::Equipment(equipment) => equipment.kind != EquipmentKind::Carried,
            _ => false,
        }
    }

    pub fn effects(&self) -> &[EffectId] {
        match self {
            ItemInstance::Armor(armor) => armor.effects(),
            ItemInstance::Shield(shield) => &shield.effects,
            ItemInstance::Weapon(weapon) => weapon.effects(),
            ItemInstance::Equipment(equipment) => &equipment.effects,
            _ => &[],
        }
    }
}

impl SlotProvider for ItemInstance {
    fn valid_slots(&self) -> &'static [EquipmentSlot] {
        match self {
            ItemInstance::Armor(armor) => armor.valid_slots(),
            ItemInstance::Shield(shield) => shield.valid_slots(),
            ItemInstance::Weapon(weapon) => weapon.valid_slots(),
            ItemInstance::Equipment(equipment) => equipment.valid_slots(),
            _ => &[],
        }
    }

    fn required_slots(&self) -> &'static [EquipmentSlot] {
        match self {
            ItemInstance::Armor(armor) => armor.required_slots(),
            ItemInstance::Shield(shield) => shield.required_slots(),
            ItemInstance::Weapon(weapon) => weapon.required_slots(),
            ItemInstance::Equipment(equipment) => equipment.required_slots(),
            _ => &[],
        }
    }
}

impl IdProvider for ItemInstance {
    type Id = ItemId;

    fn id(&self) -> &Self::Id {
        match self {
            ItemInstance::Item(item) => &item.id,
            ItemInstance::Armor(armor) => &armor.item.id,
            ItemInstance::Shield(shield) => &shield.item.id,
            ItemInstance::Weapon(weapon) => &weapon.item().id,
            ItemInstance::Equipment(equipment) => &equipment.item.id,
            ItemInstance::Consumable(consumable) => &consumable.item.id,
            ItemInstance::Tool(tool) => &tool.item.id,
            ItemInstance::Pack(pack) => &pack.item.id,
        }
    }
}

pub trait ItemContainer {
    fn item(&self) -> &Item;
}

impl ItemContainer for ItemInstance {
    fn item(&self) -> &Item {
        match self {
            ItemInstance::Item(item) => item,
            ItemInstance::Armor(armor) => &armor.item,
            ItemInstance::Shield(shield) => &shield.item,
            ItemInstance::Weapon(weapon) => weapon.item(),
            ItemInstance::Equipment(equipment) => &equipment.item,
            ItemInstance::Consumable(consumable) => &consumable.item,
            ItemInstance::Tool(tool) => &tool.item,
            ItemInstance::Pack(pack) => &pack.item,
        }
    }
}

macro_rules! impl_into_item_instance {
    ($($ty:ty => $variant:ident),* $(,)?) => {
        $(
            impl From<$ty> for ItemInstance {
                fn from(value: $ty) -> Self {
                    ItemInstance::$variant(value)
                }
            }
        )*
    };
}

impl_into_item_instance! {
    Item => Item,
    Armor => Armor,
    Shield => Shield,
    Weapon => Weapon,
    EquipmentItem => Equipment,
    ConsumableItem => Consumable,
    ToolItem => Tool,
    PackItem => Pack,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Inventory {
    items: Vec<ItemId>,
    money: MonetaryValue,
}

impl Default for Inventory {
    fn default() -> Self {
        Self::new()
    }
}

impl Inventory {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            money: MonetaryValue::new(),
        }
    }

    pub fn add_item(&mut self, item: ItemId) -> usize {
        self.items.push(item);
        self.items.len() - 1
    }

    pub fn remove_item(&mut self, item: InventoryItemIdentifier) -> Vec<ItemId> {
        let mut removed_items = Vec::new();
        match item {
            InventoryItemIdentifier::Id { id, filter } => {
                let indices = self.find_item(&id, &filter);
                for &index in indices.iter().rev() {
                    removed_items.push(self.items.remove(index));
                }
            }
            InventoryItemIdentifier::Index(index) => {
                if index < self.items.len() {
                    removed_items.push(self.items.remove(index));
                }
            }
        }
        removed_items
    }

    pub fn items(&self) -> &[ItemId] {
        &self.items
    }

    pub fn find_item(&self, id: &ItemId, filter: &ItemIdFilter) -> Vec<usize> {
        let mut indices = Vec::new();

        match filter {
            ItemIdFilter::First => {
                if let Some(index) = self.items.iter().position(|item_id| item_id == id) {
                    indices.push(index);
                }
            }
            ItemIdFilter::Last => {
                if let Some(index) = self.items.iter().rposition(|item_id| item_id == id) {
                    indices.push(index);
                }
            }
            ItemIdFilter::All => {
                for (index, item_id) in self.items.iter().enumerate() {
                    if item_id == id {
                        indices.push(index);
                    }
                }
            }
            ItemIdFilter::FirstN(count) => {
                for (index, item_id) in self.items.iter().enumerate() {
                    if item_id == id {
                        indices.push(index);
                        if indices.len() == *count {
                            break;
                        }
                    }
                }
            }
            ItemIdFilter::LastN(count) => {
                for (index, item_id) in self.items.iter().enumerate().rev() {
                    if item_id == id {
                        indices.push(index);
                        if indices.len() == *count {
                            break;
                        }
                    }
                }
                indices.reverse();
            }
        }

        indices
    }

    /// Puts `new` in the place of the item: the same thing, worn down or mended
    pub fn replace(&mut self, item: &InventoryItemIdentifier, new: &ItemId) {
        let index = match item {
            InventoryItemIdentifier::Id { id, filter } => {
                self.find_item(id, filter).first().copied()
            }
            InventoryItemIdentifier::Index(index) => Some(*index),
        };
        if let Some(item) = index.and_then(|index| self.items.get_mut(index)) {
            *item = new.clone();
        }
    }

    /// How many of this item are carried
    pub fn count(&self, item: &ItemId) -> usize {
        self.items.iter().filter(|carried| *carried == item).count()
    }

    /// Removes one of this item, returning false if none is carried
    pub fn use_up(&mut self, item: &ItemId) -> bool {
        match self.items.iter().position(|carried| carried == item) {
            Some(index) => {
                self.items.remove(index);
                true
            }
            None => false,
        }
    }

    /// Optional: find by name
    // pub fn find_by_name(&self, name: &str) -> Option<&ItemInstance> {
    //     self.items.iter().find(|i| i.item().name == name)
    // }

    pub fn money(&self) -> &MonetaryValue {
        &self.money
    }

    pub fn add_money(&mut self, amount: MonetaryValue) {
        for (currency, value) in amount.values.into_iter() {
            self.money.add(currency, value);
        }
    }

    /// Empties the purse and gives what was in it
    pub fn take_money(&mut self) -> MonetaryValue {
        std::mem::take(&mut self.money)
    }

    /// Adds `amount` to the purse; on [`MonetaryValueError::Overflow`] nothing
    /// is added (see [`MonetaryValue::checked_add_value`])
    pub fn checked_add_money(&mut self, amount: &MonetaryValue) -> Result<(), MonetaryValueError> {
        self.money.checked_add_value(amount)
    }

    /// Pays `amount`, making change; nothing is spent if the purse is short
    /// (see [`MonetaryValue::spend`])
    pub fn remove_money(&mut self, amount: MonetaryValue) -> Result<(), MonetaryValueError> {
        self.money.spend(&amount)
    }
}

/// Lists an action the carrier takes with nothing used up (see
/// [`ConsumableItem::once_used`])
fn add_actions_without_item(action_map: &mut ActionMap, action_id: &ActionId) {
    let Some(action) = systems::actions::get_action(action_id) else {
        return;
    };
    for context in &action.contexts {
        systems::actions::add_action_to_map(action_map, action_id, context, &action.resource_cost);
    }
}

/// Each consumable carried grants its action, once per distinct item, in the
/// action's context for that item. Using the last one removes the action.
impl ActionProvider for Inventory {
    fn actions(&self, world: &World, entity: Entity) -> ActionMap {
        let mut action_map = ActionMap::new();

        for (index, item_id) in self.items.iter().enumerate() {
            if self.items[..index].contains(item_id) {
                continue;
            }
            // A consumable's action, and the actions of a magic item that works
            // while carried (for a creature attuned to it, if it needs that)
            let action_ids = match ItemsRegistry::get(item_id) {
                Some(ItemInstance::Consumable(consumable)) => vec![consumable.action.clone()],
                Some(ItemInstance::Equipment(equipment))
                    if equipment.kind == EquipmentKind::Carried
                        && systems::attunement::works_for(world, entity, item_id) =>
                {
                    equipment.actions.clone()
                }
                _ => continue,
            };
            // They spend nothing carried, so no item is in their context
            if let Some(ItemInstance::Consumable(consumable)) = ItemsRegistry::get(item_id) {
                for action_id in &consumable.once_used {
                    add_actions_without_item(&mut action_map, action_id);
                }
            }
            for action_id in &action_ids {
                let Some(action) = systems::actions::get_action(action_id) else {
                    continue;
                };
                for context in &action.contexts {
                    if context.carried_item() == Some(item_id) {
                        systems::actions::add_action_to_map(
                            &mut action_map,
                            action_id,
                            context,
                            &action.resource_cost,
                        );
                    }
                }
            }
        }

        // The spells of the things carried (a wand, a scroll)
        systems::item_spells::add_carried_casts(world, entity, &self.items, &mut action_map);

        action_map
    }
}

// TODO: Pretty long name?
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InventoryItemIdentifier {
    Id { id: ItemId, filter: ItemIdFilter },
    Index(usize),
}

impl InventoryItemIdentifier {
    pub fn id(id: ItemId) -> Self {
        Self::Id {
            id,
            filter: ItemIdFilter::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub enum ItemIdFilter {
    #[default]
    First,
    Last,
    All,
    FirstN(usize),
    LastN(usize),
}
