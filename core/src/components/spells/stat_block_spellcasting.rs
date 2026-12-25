//! The spells a monster's stat block lists (SRD 5.2.1, Monsters, Spellcasting):
//!
//! - It casts with the ability the block names; the save DC and the attack bonus
//!   follow from that ability and its Proficiency Bonus.
//! - A spell is cast at its lowest level unless the block names another ("level 3
//!   version"), with no spell slot.
//! - It is cast at will, or X times a day: each cast spends a use, and a Long Rest
//!   brings them back.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        ability::Ability,
        id::{ResourceId, SpellId},
    },
    registry::registry::SpellsRegistry,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StatBlockSpellcasting {
    /// The spellcasting ability the stat block names.
    pub ability: Ability,
    pub spells: Vec<StatBlockSpell>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StatBlockSpell {
    pub id: SpellId,
    /// The level it is cast at ("level 3 version"); its lowest when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    /// How often it is cast; at will when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uses: Option<StatBlockSpellUses>,
}

/// "X/Day". Spells that share their uses name the same resource.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StatBlockSpellUses {
    /// A flat resource that recharges on a Long Rest; each cast spends one.
    pub resource: ResourceId,
    pub per_day: u8,
}

impl StatBlockSpell {
    pub fn cast_level(&self) -> u8 {
        self.level.unwrap_or_else(|| {
            SpellsRegistry::get(&self.id)
                .unwrap_or_else(|| panic!("Missing spell in registry: {}", self.id))
                .base_level()
        })
    }
}

impl StatBlockSpellcasting {
    /// What a cast of `spell` at `level` spends a use of; `None` at will
    pub fn uses(&self, spell: &SpellId, level: u8) -> Option<ResourceId> {
        self.spells
            .iter()
            .find(|entry| entry.id == *spell && entry.cast_level() == level)
            .and_then(|entry| entry.uses.as_ref())
            .map(|uses| uses.resource.clone())
    }
}
