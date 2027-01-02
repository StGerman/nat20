//! Monster stat blocks (`assets/registries/monsters/`). A stat block holds the
//! numbers the [`Monster`](crate::entities::creature::Monster) bundle holds,
//! plus references to existing item, effect and faction ids; behaviour comes
//! only from those references. [`systems::monsters::spawn`](crate::systems::monsters::spawn)
//! builds the creature from it.

use std::collections::HashMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        id::{AIControllerId, ActionId, EffectId, FactionId, IdProvider, ItemId, MonsterId},
        level::ChallengeRating,
        proficiency::ProficiencyLevel,
        skill::Skill,
        species::{CreatureSize, CreatureType},
        spells::stat_block_spellcasting::StatBlockSpellcasting,
    },
    registry::serialize::quantity::LengthExpressionDefinition,
};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MonsterDefinition {
    pub id: MonsterId,
    pub name: String,
    pub size: CreatureSize,
    pub creature_type: CreatureType,
    pub challenge_rating: ChallengeRating,
    /// The XP the stat block states, allowed only at Challenge Rating 0, where
    /// the SRD gives some blocks 0 XP and most 10 (the rules' table pays 0).
    /// Left out, the monster is worth its Challenge Rating's XP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub experience: Option<u32>,
    pub hit_points: MonsterHitPoints,
    /// Whether it is trained to carry a rider and can be steered in a fight ("Domesticated horses,
    /// mules, and similar creatures have such training").
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trained_mount: bool,
    pub speed: LengthExpressionDefinition,
    /// The Fly Speed. Until core has flying, the monster moves up to the larger of its two speeds
    /// and is on the ground whenever it isn't moving; only the blocks that lose little by it have
    /// one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fly_speed: Option<LengthExpressionDefinition>,
    pub abilities: MonsterAbilityScores,
    /// Skill proficiencies, e.g. `"stealth": "expertise"`.
    #[serde(default)]
    pub skills: HashMap<Skill, ProficiencyLevel>,
    /// Saving throw proficiencies, e.g. `"dexterity": "proficient"`.
    #[serde(default)]
    pub saving_throws: HashMap<Ability, ProficiencyLevel>,
    /// Items carried and equipped in this order, each in the slot core picks for
    /// it; one with no free slot left stays carried. The monster is trained in
    /// all of its armour and shields and proficient with all of its weapons.
    #[serde(default)]
    pub gear: Vec<ItemId>,
    /// Permanent effects, e.g. traits.
    #[serde(default)]
    pub effects: Vec<EffectId>,
    /// Condition immunities by word, in lowercase, e.g. `["poisoned", "prone"]`:
    /// the effect `effect.condition.<word>` is never added to the monster. A word
    /// core has no condition effect for yet is kept and holds once it has one;
    /// `"exhaustion"` is accepted and not enforced.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub condition_immunities: Vec<String>,
    /// Actions the monster has besides the default ones and those its gear and
    /// effects give it.
    #[serde(default)]
    pub actions: Vec<ActionId>,
    /// The spells the stat block casts, under Spellcasting or under a name of their
    /// own ("Spiritual Weapon (2/Day)").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spellcasting: Option<StatBlockSpellcasting>,
    /// The AI that controls the monster; the random one when left out.
    #[serde(default)]
    pub brain: Option<AIControllerId>,
    pub factions: Vec<FactionId>,
}

impl IdProvider for MonsterDefinition {
    type Id = MonsterId;

    fn id(&self) -> &Self::Id {
        &self.id
    }
}

/// The stat block's Hit Points: the fixed average the monster spawns with, and
/// the dice it comes from.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MonsterHitPoints {
    pub average: u32,
    /// The Hit Point dice as the stat block writes them, e.g. `2d8 + 2`.
    pub dice: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MonsterAbilityScores {
    pub strength: u8,
    pub dexterity: u8,
    pub constitution: u8,
    pub intelligence: u8,
    pub wisdom: u8,
    pub charisma: u8,
}

impl From<&MonsterAbilityScores> for AbilityScoreMap {
    fn from(value: &MonsterAbilityScores) -> Self {
        AbilityScoreMap::from(HashMap::from([
            (Ability::Strength, value.strength),
            (Ability::Dexterity, value.dexterity),
            (Ability::Constitution, value.constitution),
            (Ability::Intelligence, value.intelligence),
            (Ability::Wisdom, value.wisdom),
            (Ability::Charisma, value.charisma),
        ]))
    }
}
