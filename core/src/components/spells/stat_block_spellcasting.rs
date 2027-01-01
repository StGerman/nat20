//! The spells a monster's stat block lists (SRD 5.2.1, Monsters, Spellcasting):
//!
//! - It casts with the ability the block names; the save DC and the attack bonus
//!   follow from that ability and its Proficiency Bonus.
//! - A spell is cast at its lowest level unless the block names another ("level 3
//!   version"), with no spell slot.
//! - It is cast at will, or X times a day: each cast spends a use, and a Long Rest
//!   brings them back.
//! - The block may change the spell's own terms: cast as a Bonus Action (the
//!   Priest's Divine Aid), with a duration of its own ("24-hour duration"), on the
//!   caster only ("self only"), or ending when the creature casts it again (the
//!   Dryad's Charm Monster).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        ability::Ability,
        id::{ResourceId, SpellId},
        time::TimeDuration,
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
    /// Whether the creature casts it as a Bonus Action, whatever its casting time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bonus_action: bool,
    /// How long its effects last ("24-hour duration"); the spell's own when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<TimeDuration>,
    /// Whether the creature casts it on itself alone ("self only").
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub self_only: bool,
    /// Whether the spell ends early when the creature casts it again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ends_when_cast_again: bool,
}

/// "X/Day". Spells that share their uses name the same resource.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StatBlockSpellUses {
    /// A flat resource that recharges on a Long Rest; each cast spends one.
    pub resource: ResourceId,
    pub per_day: u8,
}

impl StatBlockSpell {
    /// The spell on its own terms: at will and at its lowest level
    pub fn new(id: SpellId) -> Self {
        Self {
            id,
            level: None,
            uses: None,
            bonus_action: false,
            duration: None,
            self_only: false,
            ends_when_cast_again: false,
        }
    }

    pub fn cast_level(&self) -> u8 {
        self.level.unwrap_or_else(|| {
            SpellsRegistry::get(&self.id)
                .unwrap_or_else(|| panic!("Missing spell in registry: {}", self.id))
                .base_level()
        })
    }
}

impl StatBlockSpellcasting {
    /// The block's entry for a cast of `spell` at `level`
    pub fn entry(&self, spell: &SpellId, level: u8) -> Option<&StatBlockSpell> {
        self.spells
            .iter()
            .find(|entry| entry.id == *spell && entry.cast_level() == level)
    }
}
