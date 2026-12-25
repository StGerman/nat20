use schemars::JsonSchema;
use serde::Deserialize;

use crate::components::{
    ability::Ability, dice::DiceSet, id::ItemId, items::item::Item,
    proficiency::BinaryProficiencyMap,
};

/// A tool (SRD 5.2.1, Equipment, Tools): a set of instruments for making some
/// ability checks. Each variant of a tool with variants (a Gaming Set, a
/// Musical Instrument) is a tool of its own and needs its own proficiency.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
pub struct ToolItem {
    pub item: Item,
    /// The ability an ability check made with the tool uses
    pub ability: Ability,
    /// The category the tool belongs to, for a feature that grants "one kind of"
    /// it; none for a tool of its own (Thieves' Tools, a Disguise Kit)
    #[serde(default)]
    pub group: Option<ToolGroup>,
    /// What the Utilize action can do with the tool, each with its DC
    #[serde(default)]
    pub utilize: Vec<ToolUse>,
    /// Whoever uses the tool is proficient with it (the A5E Cunning Tools: "While
    /// using these thieves' tools you are proficient with them")
    #[serde(default)]
    pub proficient: bool,
    /// Dice added to every ability check made with the tool (the Cunning Tools'
    /// expertise die, a 1d4 here)
    #[serde(default)]
    pub check_bonus: Option<DiceSet>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ToolGroup {
    ArtisansTools,
    GamingSet,
    MusicalInstrument,
}

/// One thing the Utilize action can do with a tool, e.g. "Pick a lock" at DC 15
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
pub struct ToolUse {
    pub description: String,
    pub dc: u32,
}

/// The tools a creature is proficient with, by the tool's item id. A class, a
/// background or a feat grants them; an ability check that uses a proficient
/// tool adds the Proficiency Bonus
pub type ToolProficiencyMap = BinaryProficiencyMap<ItemId>;
