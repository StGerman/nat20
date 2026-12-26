//! Casting a spell from an item (SRD 5.2.1, Magic Items, Spells): "Some magic items
//! allow the user to cast a spell from the item." The spell is cast at the level
//! the item states, spends no spell slot and needs no components; its save DC and
//! attack bonus are the item's when the item states them, otherwise the user's
//! (`systems::item_spells`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::components::id::SpellId;

/// One way an item casts a spell: "for 1 charge, you cast the level 1 version of
/// the spell". An item that casts one spell at several levels (the Wand of Magic
/// Missiles) lists it once for each level
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ItemSpell {
    /// The registry spell it casts
    pub spell: SpellId,
    /// The level the spell is cast at; 0 for a cantrip
    #[serde(default)]
    pub level: u8,
    /// The item's charges a cast spends (`systems::charges`)
    #[serde(default, skip_serializing_if = "is_zero")]
    pub charges: u32,
    /// Once cast from the item, the spell can't be cast from it again until the
    /// next dawn, whatever else the item still casts (the Helm of Telepathy)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub once_a_day: bool,
    /// The spell save DC the item states ("save DC 13"), else the user's
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_dc: Option<i32>,
    /// The spell attack bonus the item states ("+5 to hit"), else the user's
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attack_bonus: Option<i32>,
    /// Only a creature that has the spell on a class's spell list can cast it
    /// (a Spell Scroll: "if the spell is on your spell list, you can read the
    /// scroll")
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spell_list_only: bool,
    /// The item is gone once the spell is cast ("the scroll crumbles to dust")
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub used_up: bool,
    /// The spell ends when the item is taken off (the Hat of Disguise: "The spell
    /// ends if the hat is removed")
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ends_when_removed: bool,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}
