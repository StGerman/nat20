use schemars::JsonSchema;
use serde::Deserialize;

use crate::components::{
    id::{ActionId, ItemId},
    items::item::Item,
};

/// An item used up when its action is performed, e.g. a Potion of Healing.
/// Carrying one grants its action, with the item in the action's context.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
pub struct ConsumableItem {
    pub item: Item,
    pub action: ActionId,
    /// The item the action uses up in place of this one, e.g. a Lamp burns a flask of
    /// Oil and stays. The action can't be taken without one
    #[serde(default)]
    pub uses_up: Option<ItemId>,
    /// What the item can do only once its action has been taken, e.g. a Torch strikes
    /// only while it burns. Carrying the item lists these actions too, each refused by
    /// its own usability until then; the effect of the item's action grants them on
    #[serde(default)]
    pub once_used: Vec<ActionId>,
}

impl ConsumableItem {
    /// The item its action uses up
    pub fn spent_item(&self) -> &ItemId {
        self.uses_up.as_ref().unwrap_or(&self.item.id)
    }
}
