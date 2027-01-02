use std::{collections::HashMap, path::Path};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        id::{ActionId, FactionId},
        level::ChallengeRating,
        resource::ResourceAmountMap,
    },
    registry::registry::{self, RegistryError},
};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Rules {
    /// The actions which are available to all creatures by default, and which
    /// don't require any special conditions to be used. Usually something like
    /// Dash or Disengage
    pub default_actions: Vec<ActionId>,
    /// The underlying actions which are actually performed when making an attack,
    /// i.e. melee_attack, ranged_attack, unarmed_attack, etc.
    /// These are granted to all creatures with a `Loadout`.
    pub loadout_attack_actions: Vec<ActionId>,
    /// The default faction assigned to all (player) characters.
    pub default_character_faction: FactionId,
    /// The default resources available to all creatures.
    pub default_resources: ResourceAmountMap,
    /// The amount of experience required to reach each character level.
    pub experience_per_level: HashMap<u8, u32>,
    /// The amount of experience awarded for defeating a creature of a given challenge
    /// rating.
    pub experience_by_challenge_rating: HashMap<ChallengeRating, u32>,
    /// The XP Budget per Character (SRD 5.2.1, Combat Encounters) at each character level: what
    /// the foes of a fight of a given difficulty are worth together, for each character in it.
    pub encounter_budget_per_character: HashMap<u8, EncounterBudget>,
    /// Who receives the experience for defeating a creature, and how it's split
    pub experience_distribution: ExperienceDistribution,
}

/// One level's row of the XP Budget per Character table
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EncounterBudget {
    pub low: u32,
    pub moderate: u32,
    pub high: u32,
}

/// How hard a fight is meant to be (SRD 5.2.1, Combat Encounter Difficulty)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncounterDifficulty {
    Low,
    Moderate,
    High,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ExperienceDistribution {
    pub recipients: ExperienceRecipients,
    pub split: ExperienceSplit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExperienceRecipients {
    /// Every character in the party
    Party,
    /// The characters participating in the defeated creature's encounter, or the
    /// party if it wasn't in one
    EncounterParticipants,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExperienceSplit {
    /// The experience is divided evenly between the recipients, rounding down
    Divided,
    /// Every recipient gets the full amount
    Full,
}

impl Rules {
    pub fn load(path: &Path, errors: &mut Vec<RegistryError>) -> Option<Self> {
        match registry::load_file(path) {
            Ok(rules) => Some(rules),
            Err(error) => {
                error.clone().push_into(errors);
                None
            }
        }
    }

    pub fn max_level(&self) -> u8 {
        self.experience_per_level.keys().cloned().max().unwrap_or(0)
    }

    pub fn max_challenge_rating(&self) -> ChallengeRating {
        self.experience_by_challenge_rating
            .keys()
            .cloned()
            .max()
            .unwrap_or(ChallengeRating::Full(0))
    }
}
