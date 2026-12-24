use schemars::JsonSchema;
use serde::Deserialize;

use crate::components::{id::ItemId, items::item::Item};

/// An equipment pack (SRD 5.2.1, Equipment, Adventuring Gear), e.g. an
/// Explorer's Pack: bought or granted as one thing, carried as what it holds.
/// Adding a pack to an inventory adds its contents instead, so a pack is never
/// in an inventory or on the ground.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
pub struct PackItem {
    pub item: Item,
    /// What the pack holds: how many of each item
    pub contents: Vec<(u8, ItemId)>,
}
