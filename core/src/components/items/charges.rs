//! Charges (SRD 5.2.1, Magic Items, Charges): an item that has them spends them on
//! its actions and regains them, most often at dawn.
//!
//! Core keeps no item instances, so the charges spent are one count per item id
//! for the whole game, in [`ItemCharges`] on the engine state, not on a creature:
//! taking a wand off, handing it on or dropping it leaves its count as it was.
//! Two copies of one item share their count (nat20-table's decision 0154,
//! option C; instances wait for v2).

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    str::FromStr,
};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        dice::{DiceSet, DiceSetResult},
        id::{ActionId, ItemId, SpellId},
    },
    registry::serialize::schema::impl_string_schema,
};

/// The charges an item holds: "has 3 charges and regains 1d3 expended charges
/// daily at dawn"
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ChargesDefinition {
    /// How many it holds when none is spent
    pub max: u32,
    /// What comes back at dawn, if anything does
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regain_at_dawn: Option<ChargeRegain>,
    /// "If you expend the item's last charge, roll 1d20. On a 1, the item is
    /// destroyed": the highest d20 roll that destroys it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_charge_destroyed_on: Option<u32>,
    /// The item is gone with its last charge, with no roll (the A5E Fizzy Rocks:
    /// a packet of a dozen, eaten)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub destroyed_with_last_charge: bool,
}

/// What an item regains at dawn
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum ChargeRegain {
    /// Every expended charge ("regains all expended charges"), and the one
    /// charge of an item used once a day
    All,
    /// A set number ("regains 1 charge each dawn", the A5E Flask of
    /// Inebriation): `1`
    Count(u32),
    /// A roll: `1d3`, or `1d6 + 1`
    Dice { dice: DiceSet, bonus: u32 },
}

impl ChargeRegain {
    /// How many come back, with the roll, if there is one
    pub fn roll(&self, spent: u32) -> (u32, Option<DiceSetResult>) {
        match self {
            ChargeRegain::All => (spent, None),
            ChargeRegain::Count(count) => (*count, None),
            ChargeRegain::Dice { dice, bonus } => {
                let roll = dice.roll();
                (roll.total() + bonus, Some(roll))
            }
        }
    }
}

impl fmt::Display for ChargeRegain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChargeRegain::All => write!(f, "all"),
            ChargeRegain::Count(count) => write!(f, "{count}"),
            ChargeRegain::Dice { dice, bonus: 0 } => write!(f, "{dice}"),
            ChargeRegain::Dice { dice, bonus } => write!(f, "{dice} + {bonus}"),
        }
    }
}

impl FromStr for ChargeRegain {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s == "all" {
            return Ok(ChargeRegain::All);
        }
        if let Ok(count) = s.trim().parse() {
            return Ok(ChargeRegain::Count(count));
        }
        let (dice, bonus) = match s.split_once('+') {
            Some((dice, bonus)) => (
                dice.trim(),
                bonus
                    .trim()
                    .parse()
                    .map_err(|_| format!("Invalid charge regain bonus: {s}"))?,
            ),
            None => (s.trim(), 0),
        };
        Ok(ChargeRegain::Dice {
            dice: dice.parse()?,
            bonus,
        })
    }
}

impl TryFrom<String> for ChargeRegain {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl From<ChargeRegain> for String {
    fn from(regain: ChargeRegain) -> Self {
        regain.to_string()
    }
}

impl_string_schema!(
    ChargeRegain,
    "ChargeRegain",
    "description": "What an item regains at dawn: `all`, a number, or dice as `<count>d<size>` with an optional ` + <n>`.",
    "examples": ["all", "1", "1d3", "1d6 + 1"]
);

/// The charges spent of each item id, and the once a day spells cast from it
/// since the last dawn, for the whole game
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ItemCharges {
    spent: BTreeMap<ItemId, u32>,
    /// `ItemSpell::once_a_day`
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    cast: BTreeMap<ItemId, BTreeSet<SpellId>>,
    /// The uses left of each action with a number of them ([`ItemUses`]), from its
    /// first use on
    ///
    /// [`ItemUses`]: crate::components::actions::make::ItemUses
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    uses: BTreeMap<ItemId, BTreeMap<ActionId, u32>>,
}

impl ItemCharges {
    pub fn spent(&self, item: &ItemId) -> u32 {
        self.spent.get(item).copied().unwrap_or(0)
    }

    /// The once a day spells cast from the item since the last dawn, in a fixed
    /// order
    pub fn cast_today(&self, item: &ItemId) -> impl Iterator<Item = &SpellId> {
        self.cast.get(item).into_iter().flatten()
    }

    /// The item ids with charges spent or a once a day spell cast, in a fixed
    /// order
    pub fn spent_items(&self) -> Vec<ItemId> {
        let items: BTreeSet<&ItemId> = self.spent.keys().chain(self.cast.keys()).collect();
        items.into_iter().cloned().collect()
    }

    pub(crate) fn cast(&mut self, item: &ItemId, spell: &SpellId) {
        self.cast
            .entry(item.clone())
            .or_default()
            .insert(spell.clone());
    }

    /// Every once a day spell can be cast again
    pub(crate) fn regain_spells(&mut self) {
        self.cast.clear();
    }

    /// The uses left of the item's action, once it has been used
    pub fn uses_left(&self, item: &ItemId, action: &ActionId) -> Option<u32> {
        self.uses.get(item)?.get(action).copied()
    }

    pub(crate) fn set_uses_left(&mut self, item: &ItemId, action: &ActionId, left: u32) {
        self.uses
            .entry(item.clone())
            .or_default()
            .insert(action.clone(), left);
    }

    /// The item is as new: no charge spent, no spell cast and no action used
    pub(crate) fn start_afresh(&mut self, item: &ItemId) {
        self.spent.remove(item);
        self.cast.remove(item);
        self.uses.remove(item);
    }

    pub(crate) fn spend(&mut self, item: &ItemId, amount: u32) {
        *self.spent.entry(item.clone()).or_default() += amount;
    }

    /// Takes back up to `amount` spent charges, and returns how many
    pub(crate) fn regain(&mut self, item: &ItemId, amount: u32) -> u32 {
        let spent = self.spent(item);
        let regained = amount.min(spent);
        if spent == regained {
            self.spent.remove(item);
        } else {
            self.spent.insert(item.clone(), spent - regained);
        }
        regained
    }
}
