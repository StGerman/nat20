use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

use hecs::{Entity, World};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        ability::Ability,
        id::{EffectId, FeatId, IdProvider},
        items::equipment::{armor::ArmorType, weapon::WeaponCategory},
        level_up::LevelUpPrompt,
        resource::ResourceAmountMap,
    },
    registry::serialize::feat::FeatDefinition,
};

pub type FeatPrerequisite = dyn Fn(&World, Entity) -> bool + Send + Sync;

/// The kinds of feat of the SRD 5.2.1 a hero can take by level 4 (Epic Boon, from level 19, is not
/// here). A feat without one is a class's option written as a feat (Divine
/// Order's Protector), which only its class's own choice offers.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FeatCategory {
    /// Ability Score Improvement and the feats like it, from level 4
    General,
    /// Taken at level 1 from a background or a species; also open at level 4
    Origin,
    /// Open at level 4 only to a creature with the Fighting Style feature
    FightingStyle,
}

#[derive(Clone, Deserialize)]
#[serde(try_from = "FeatDefinition")]
pub struct Feat {
    id: FeatId,
    description: String,
    prerequisite: Option<Arc<FeatPrerequisite>>,
    effects: Vec<EffectId>,
    /// Some feats might require a choice to be made when selected.
    /// In most cases this will be some kind of ability score increase, but could
    /// also be a choice between learning a new spell etc.
    // TODO: Is it ever more than one?
    prompts: Vec<LevelUpPrompt>,
    /// Most feats are single-use, but some can be taken multiple times.
    /// This mostly applies to Ability Score Improvement.
    repeatable: bool,
    /// Armor training the feat grants, e.g. Heavy armor for the Cleric's Protector.
    armor_training: HashSet<ArmorType>,
    /// Weapon proficiencies the feat grants, e.g. Martial weapons for the Protector.
    weapon_proficiencies: HashSet<WeaponCategory>,
    /// The feat's kind, which decides when a level's Feat choice offers it
    category: Option<FeatCategory>,
    /// Extra cost of casting a levelled spell this feat grants, by spell level
    granted_spell_costs: BTreeMap<u8, ResourceAmountMap>,
    /// Whether a levelled spell this feat grants can also be cast with spell slots
    granted_spells_use_slots: bool,
    granted_spells_only_with_slots: bool,
    /// The ability the spells this feat grants are cast with; without one they use the
    /// highest of Intelligence, Wisdom and Charisma
    spellcasting_ability: Option<Ability>,
}

impl Feat {
    pub fn new(
        id: FeatId,
        description: String,
        prerequisite: Option<Arc<FeatPrerequisite>>,
        effects: Vec<EffectId>,
        prompts: Vec<LevelUpPrompt>,
        repeatable: bool,
    ) -> Self {
        Self {
            id,
            description,
            prerequisite,
            effects,
            prompts,
            repeatable,
            armor_training: HashSet::new(),
            weapon_proficiencies: HashSet::new(),
            category: None,
            granted_spell_costs: BTreeMap::new(),
            granted_spells_use_slots: false,
            granted_spells_only_with_slots: false,
            spellcasting_ability: None,
        }
    }

    /// Adds armor training and weapon proficiencies the feat grants.
    pub fn with_training(
        mut self,
        armor_training: HashSet<ArmorType>,
        weapon_proficiencies: HashSet<WeaponCategory>,
    ) -> Self {
        self.armor_training = armor_training;
        self.weapon_proficiencies = weapon_proficiencies;
        self
    }

    /// Sets the feat's kind.
    pub fn with_category(mut self, category: Option<FeatCategory>) -> Self {
        self.category = category;
        self
    }

    pub fn category(&self) -> Option<FeatCategory> {
        self.category
    }

    /// Sets the extra cost of casting the levelled spells the feat grants.
    pub fn with_granted_spell_costs(
        mut self,
        granted_spell_costs: BTreeMap<u8, ResourceAmountMap>,
    ) -> Self {
        self.granted_spell_costs = granted_spell_costs;
        self
    }

    /// Lets the levelled spells the feat grants be cast with spell slots too.
    pub fn with_granted_spells_use_slots(mut self, granted_spells_use_slots: bool) -> Self {
        self.granted_spells_use_slots = granted_spells_use_slots;
        self
    }

    pub fn granted_spells_use_slots(&self) -> bool {
        self.granted_spells_use_slots || self.granted_spells_only_with_slots
    }

    /// Makes the levelled spells the feat grants castable only with spell slots (or as a
    /// Ritual), never without one.
    pub fn with_granted_spells_only_with_slots(mut self, only: bool) -> Self {
        self.granted_spells_only_with_slots = only;
        self
    }

    pub fn granted_spells_only_with_slots(&self) -> bool {
        self.granted_spells_only_with_slots
    }

    /// Sets the ability the spells the feat grants are cast with.
    pub fn with_spellcasting_ability(mut self, spellcasting_ability: Option<Ability>) -> Self {
        self.spellcasting_ability = spellcasting_ability;
        self
    }

    /// The ability the spells the feat grants are cast with, if the feat names one
    pub fn spellcasting_ability(&self) -> Option<Ability> {
        self.spellcasting_ability
    }

    /// The extra cost of casting a spell of `level` that this feat grants
    pub fn granted_spell_cost(&self, level: u8) -> Option<&ResourceAmountMap> {
        self.granted_spell_costs.get(&level)
    }

    pub fn armor_training(&self) -> &HashSet<ArmorType> {
        &self.armor_training
    }

    pub fn weapon_proficiencies(&self) -> &HashSet<WeaponCategory> {
        &self.weapon_proficiencies
    }

    pub fn id(&self) -> &FeatId {
        &self.id
    }

    pub fn meets_prerequisite(&self, world: &World, entity: Entity) -> bool {
        if let Some(prerequisite) = &self.prerequisite {
            prerequisite(world, entity)
        } else {
            true
        }
    }

    pub fn effects(&self) -> &Vec<EffectId> {
        &self.effects
    }

    pub fn prompts(&self) -> &[LevelUpPrompt] {
        &self.prompts
    }

    pub fn is_repeatable(&self) -> bool {
        self.repeatable
    }

    pub fn description(&self) -> &str {
        &self.description
    }
}

impl IdProvider for Feat {
    type Id = FeatId;

    fn id(&self) -> &Self::Id {
        &self.id
    }
}
