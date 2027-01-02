use std::str::FromStr;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::Display;
use uom::si::{f32::Mass, mass::kilogram};

use crate::{
    components::{
        id::ItemId,
        items::{
            attunement::AttunementRequirement, charges::ChargesDefinition, item_spell::ItemSpell,
            money::MonetaryValue,
        },
    },
    registry::serialize::{item::ItemDefinition, schema::impl_schema_via},
};

#[derive(Debug, Clone, PartialEq, Display, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ItemRarity {
    Common,
    Uncommon,
    Rare,
    VeryRare,
    Legendary,
}

impl_schema_via!(Item, ItemDefinition);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "ItemDefinition")]
pub struct Item {
    pub id: ItemId,
    pub name: String,
    pub description: String,
    pub weight: Mass,
    pub value: MonetaryValue,
    pub rarity: ItemRarity,
    /// Who can attune to the item, for an item that requires attunement: its
    /// effects then work only for a creature attuned to it
    /// (`systems::attunement`)
    pub attunement: Option<AttunementRequirement>,
    /// The charges it holds, for an item whose actions spend them
    /// (`systems::charges`)
    pub charges: Option<ChargesDefinition>,
    /// The ordinary item left once its actions have no uses (`systems::charges`)
    pub spent_becomes: Option<ItemId>,
    /// The spells it casts (`systems::item_spells`)
    pub spells: Vec<ItemSpell>,
    /// The item a magic weapon, armour, shield or ammunition is made from: a
    /// +1 Longbow is still a Longbow for "attacks made with a Longbow". For a
    /// worn thing, the thing it was whole
    pub base: Option<ItemId>,
    /// The steps corrosion has worn it down (`systems::wear`): each takes 1 from
    /// a weapon's attack rolls; a suit of armor states its lower Armor Class
    pub worn: u32,
}

impl Default for Item {
    fn default() -> Self {
        Self {
            id: ItemId::new("nat20_core", "item.default"),
            name: "Unnamed Item".to_string(),
            description: "No description provided.".to_string(),
            weight: Mass::new::<kilogram>(0.0),
            value: MonetaryValue::from_str("0 GP").unwrap(),
            rarity: ItemRarity::Common,
            attunement: None,
            charges: None,
            spent_becomes: None,
            spells: Vec::new(),
            base: None,
            worn: 0,
        }
    }
}
