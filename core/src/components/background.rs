use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::components::{
    ability::Ability,
    id::{BackgroundId, FeatId, IdProvider, ItemId},
    level_up::ChoiceSpec,
    skill::Skill,
};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Background {
    pub id: BackgroundId,
    // TODO: Not sure if we want to use this?
    pub ability_scores: [Ability; 3],
    pub feat: FeatId,
    pub skill_proficiencies: [Skill; 2],
    /// Tools the background makes the character proficient with, by item id
    #[serde(default)]
    pub tool_proficiencies: Vec<ItemId>,
    /// A tool proficiency the player chooses, e.g. the Soldier's one kind of
    /// Gaming Set: a choice of `tool_proficiency` items
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_proficiency_choice: Option<ChoiceSpec>,
    pub equipment: ChoiceSpec,
}

impl IdProvider for Background {
    type Id = BackgroundId;

    fn id(&self) -> &Self::Id {
        &self.id
    }
}
