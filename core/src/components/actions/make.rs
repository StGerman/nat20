//! What an action makes: items and coin put into a pack, and the table one row of which is
//! rolled for (SRD 5.2.1, Robe of Useful Items: "the robe has 4d4 other patches ... by rolling
//! on the following table"; Deck of Illusions: "An illusion of a creature, determined by rolling
//! on the Deck of Illusions table").

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::components::{
    called::Summon,
    dice::{DiceSet, DiceSetResult},
    id::ItemId,
    items::money::MonetaryValue,
};

/// Items and coin that come into being in the pack of the action's target
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Made {
    /// How many of each item
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub items: BTreeMap<ItemId, u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub money: Option<MonetaryValue>,
}

impl Made {
    pub fn is_nothing(&self) -> bool {
        self.items.is_empty() && self.money.is_none()
    }
}

/// One row of a table
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TableRow {
    /// The highest roll that draws the row; it starts after the row before it
    pub to: u32,
    /// What the row is, for whoever tells the story
    pub name: String,
    /// What it puts in the pack. A row that makes nothing and calls nobody is told
    #[serde(default, skip_serializing_if = "Made::is_nothing")]
    pub make: Made,
    /// The creatures it calls to the side of the action's maker
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<Summon>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RollTableDefinition {
    /// The dice rolled, once: `1d100`
    pub dice: DiceSet,
    /// The rows, from the lowest roll to the highest the dice can show
    pub rows: Vec<TableRow>,
}

/// A table the engine rolls on
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RollTableDefinition", into = "RollTableDefinition")]
pub struct RollTable {
    dice: DiceSet,
    rows: Vec<TableRow>,
}

crate::registry::serialize::schema::impl_schema_via!(RollTable, RollTableDefinition);

impl TryFrom<RollTableDefinition> for RollTable {
    type Error = String;

    /// Each roll the dice can show draws one row
    fn try_from(table: RollTableDefinition) -> Result<Self, String> {
        let RollTableDefinition { dice, rows } = table;
        if !rows.is_sorted_by(|row, next| row.to < next.to) {
            return Err("a table's rows go up, each to a higher roll than the last".into());
        }
        if rows.last().map(|row| row.to) != Some(dice.max_roll()) {
            return Err(format!("a table's last row goes to the highest {dice}"));
        }
        Ok(Self { dice, rows })
    }
}

impl From<RollTable> for RollTableDefinition {
    fn from(table: RollTable) -> Self {
        Self {
            dice: table.dice,
            rows: table.rows,
        }
    }
}

impl RollTable {
    pub fn rows(&self) -> &[TableRow] {
        &self.rows
    }

    /// The row `total` draws
    pub fn row(&self, total: u32) -> &TableRow {
        self.rows
            .iter()
            .find(|row| total <= row.to)
            .expect("the last row takes the highest roll")
    }

    pub fn roll(&self) -> TableResult {
        let roll = self.dice.roll();
        let row = self.row(roll.total()).clone();
        TableResult { roll, row }
    }
}

/// A roll on a table and the row it drew
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableResult {
    pub roll: DiceSetResult,
    pub row: TableRow,
}

/// How many times an action can be taken with its item, ever: "two of each of the following
/// patches", "4d4 other patches", "missing 1d20 − 1 cards". The dice are rolled at its first use
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ItemUses {
    #[serde(default, skip_serializing_if = "is_zero")]
    pub count: u32,
    /// Dice added to `count`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plus: Option<DiceSet>,
    /// Dice taken from `count`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minus: Option<DiceSet>,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

impl ItemUses {
    /// The number when no dice decide it
    pub fn fixed(&self) -> Option<u32> {
        (self.plus.is_none() && self.minus.is_none()).then_some(self.count)
    }

    /// The number, with the rolls that decide it
    pub fn roll(&self) -> (u32, Vec<DiceSetResult>) {
        let plus = self.plus.as_ref().map(DiceSet::roll);
        let minus = self.minus.as_ref().map(DiceSet::roll);
        let total = |roll: &Option<DiceSetResult>| roll.as_ref().map_or(0, DiceSetResult::total);
        let uses = (self.count + total(&plus)).saturating_sub(total(&minus));
        (uses, plus.into_iter().chain(minus).collect())
    }
}
