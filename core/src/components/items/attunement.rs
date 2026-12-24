//! Attunement (SRD 5.2.1, Magic Items, Attunement): a creature bonds with a magic
//! item over a Short Rest, and an item that requires it works only for a creature
//! attuned to it. A creature is attuned to at most three items, and to one copy
//! of an item.
//!
//! Core keeps no item instances, so attunement is a set of item ids on the
//! creature: a fact about the creature and the kind of item. Two copies of one
//! item can't be told apart, so another creature's attunement can't end the
//! first one's; that ends at the first holder's next rest without the item
//! instead (nat20-table's decision 0154, option C).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::components::id::{ClassId, ItemId};

/// "No more than three magic items at a time"
pub const MAX_ATTUNED_ITEMS: usize = 3;

/// Who can attune to an item: "Requires Attunement", "by a Spellcaster", "by a
/// Bard, Cleric, or Druid"
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AttunementRequirement {
    /// Any creature
    Any,
    /// A creature with the Spellcasting or Pact Magic feature (SRD 5.2.1, Rules
    /// Glossary, Spellcaster)
    Spellcaster,
    /// A creature with a level in one of these classes
    Classes(Vec<ClassId>),
}

/// Why an attunement ended
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AttunementEnd {
    /// The creature ended it, at a Short Rest
    Choice,
    /// A rest ended with the item no longer on the creature (the SRD's "more than
    /// 100 feet away for at least 24 hours")
    NotCarried,
    /// The creature died
    Death,
}

/// The items a creature is attuned to, at most three
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Attunements {
    items: Vec<ItemId>,
}

impl Attunements {
    pub fn items(&self) -> &[ItemId] {
        &self.items
    }

    pub fn contains(&self, item: &ItemId) -> bool {
        self.items.contains(item)
    }

    pub fn is_full(&self) -> bool {
        self.items.len() >= MAX_ATTUNED_ITEMS
    }

    pub(crate) fn add(&mut self, item: ItemId) {
        if !self.contains(&item) {
            self.items.push(item);
        }
    }

    pub(crate) fn remove(&mut self, item: &ItemId) -> bool {
        let before = self.items.len();
        self.items.retain(|held| held != item);
        self.items.len() != before
    }
}
