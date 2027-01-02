use std::{
    collections::{HashMap, HashSet},
    hash::Hash,
};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        ability::{Ability, AbilityScoreDistribution},
        dice::DieSize,
        id::{ActionId, ClassId, EffectId, IdProvider, ItemId, ResourceId, SpellId, SubclassId},
        items::equipment::{armor::ArmorType, weapon::WeaponCategory},
        level_up::{ChoiceItem, ChoiceSpec, LevelUpPrompt},
        modifier::ModifierSource,
        resource::{ResourceBudgetKind, ResourceMergePolicy},
        skill::Skill,
        spells::spell::MagicSchool,
    },
    registry::{registry::SubclassesRegistry, serialize::class::ClassDefinition},
};

// TODO: Is this ever (de)serialized directly?
/// Classes and subclasses share a lot of common properties, so we define a base struct
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ClassBase {
    /// Skills that can be chosen from when gaining the (sub)class
    #[serde(default)]
    pub skill_proficiencies: HashSet<Skill>,
    /// The number of skill proficiencies the character can choose
    #[serde(default)]
    pub skill_prompts: u8,

    #[serde(default)]
    pub armor_proficiencies: HashSet<ArmorType>,
    #[serde(default)]
    pub weapon_proficiencies: HashSet<WeaponCategory>,
    /// Tools the (sub)class makes the character proficient with, by item id, e.g.
    /// the Rogue's Thieves' Tools. A choice of tools is a `tool_proficiency`
    /// choice in `prompts_by_level`
    #[serde(default)]
    pub tool_proficiencies: HashSet<ItemId>,

    /// Spellcasting progression, defining how many spells slots are available per level, if any.
    /// This is usually defined by the class, but certain subclasses might want to override it.
    /// For example, a subclass of a Fighter might gain some spellcasting abilities.
    #[serde(default)]
    pub spellcasting: Option<SpellcastingRules>,
    /// Passive effects that are always active for the class or subclass.
    #[serde(default)]
    pub effects_by_level: HashMap<u8, Vec<EffectId>>,
    #[serde(default)]
    pub resources_by_level: HashMap<u8, Vec<(ResourceId, ResourceBudgetKind, ResourceMergePolicy)>>,
    /// Class specific prompts that can be made at each level.
    /// For example, a Fighter might choose a fighting style at level 1.
    /// TODO: Include subclass prompts?
    #[serde(default)]
    pub prompts_by_level: HashMap<u8, Vec<LevelUpPrompt>>,
    /// Actions that are available at each level.
    #[serde(default)]
    pub actions_by_level: HashMap<u8, Vec<ActionId>>,
    /// Spells that are always prepared from each level, e.g. a Cleric domain's
    /// spells or the Paladin's Divine Smite. They don't count against the number of
    /// spells the class prepares.
    #[serde(default)]
    pub spells_by_level: HashMap<u8, Vec<SpellId>>,
    /// Spells a subclass writes into the class's spellbook for free when it is taken, beside
    /// the class's own `spellbook_per_level` (the Evoker's Evocation Savant)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spellbook_gift: Option<SpellbookGift>,
}

/// Spells written into a spellbook for free, chosen among one school of the class's list
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SpellbookGift {
    /// The id of the choice, e.g. `choice.evocation_savant`
    pub choice: String,
    pub label: String,
    pub school: MagicSchool,
    /// The highest level of spell it may be, whatever slots the creature has
    pub max_level: u8,
    pub spells: u8,
}

/// How a class gets access to spells (i.e., what the "known pool" means).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpellAccessModel {
    /// Known spells are explicitly selected over time (e.g. Sorcerer).
    Learned,
    /// Known spells are all spells on the class list, filtered by max spell level (e.g. Cleric/Paladin).
    EntireClassList,
}

/// Whether a class must "prepare" a subset before casting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CastingReadinessModel {
    /// Must prepare a subset before casting.
    Prepared,
    /// Can cast from known spells directly.
    Known,
}

/// Defines how a class gains spellcasting abilities.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpellcastingProgression {
    /// Full spellcasting progression, e.g. Wizard.
    Full,
    /// Half spellcasting progression, rounded up, e.g. Paladin.
    Half,
    /// Third spellcasting progression, e.g. Bard.
    Third,
    /// No spellcasting progression.
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpellReplacementModel {
    LevelUp,
    LongRest,
}

/// Rules that define a class’ spellcasting *mechanics*.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SpellcastingRules {
    pub progression: SpellcastingProgression,
    pub spellcasting_ability: Ability,
    pub spellcasting_resource: ResourceId,
    pub access_model: SpellAccessModel,
    pub readiness_model: CastingReadinessModel,
    pub cantrips_per_level: HashMap<u8, usize>,
    pub prepared_spells_per_level: HashMap<u8, usize>,
    /// How many levelled spells the class's spellbook holds, for a class that prepares from a
    /// book of its own (the Wizard: "containing six level 1 Wizard spells of your choice", and
    /// two more at each level). Empty for a class without one
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub spellbook_per_level: HashMap<u8, usize>,
    pub spell_replacement_model: SpellReplacementModel,
    /// How many prepared spells a Long Rest lets the creature replace, for a class that changes
    /// them then: one for a Paladin and a Ranger. Absent: any of them
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spells_replaced_per_long_rest: Option<u8>,
    /// When one cantrip can be replaced with another of the class's; absent for a class whose
    /// Spellcasting gives no cantrips (Paladin, Ranger)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cantrip_replacement_model: Option<SpellReplacementModel>,
    /// A spell with the Ritual tag the class has learned can be cast as a Ritual without
    /// being prepared (the Wizard's Ritual Adept: "if that spell has the Ritual tag and the
    /// spell is in your spellbook. You needn't have the spell prepared")
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rituals_unprepared: bool,
    /// The universe of spells this class can ever touch.
    pub spell_list: HashSet<SpellId>,
}

impl SpellcastingRules {
    /// Whether the class writes spells into a book and prepares from it
    pub fn has_spellbook(&self) -> bool {
        !self.spellbook_per_level.is_empty()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(from = "ClassDefinition")]
pub struct Class {
    pub id: ClassId,
    pub hit_die: DieSize,
    pub hp_per_level: u8,

    pub default_abilities: AbilityScoreDistribution,

    /// Saving throw proficiencies granted at level 1 (e.g. STR + CON for Fighter)
    pub saving_throw_proficiencies: [Ability; 2],

    pub subclasses: HashSet<SubclassId>,

    /// The levels at which the class can pick a new feat.
    pub feat_levels: HashSet<u8>,

    /// The class's choices of feats of which one can be changed at each later level of the
    /// class, by their ids: the Fighter's Fighting Style ("Whenever you gain a Fighter level,
    /// you can replace the feat you chose"), the Sorcerer's Metamagic, the Warlock's
    /// Eldritch Invocations
    pub changeable_choices: HashSet<String>,

    /// The class's choices of feats, by their ids, of which one feat can be changed after each
    /// Long Rest: the Druid's known forms ("Whenever you finish a Long Rest, you can replace one
    /// of your known forms with another eligible form")
    pub choices_changed_after_a_long_rest: Vec<String>,

    pub base: ClassBase,
}

impl Class {
    pub fn new(
        id: ClassId,
        hit_die: DieSize,
        hp_per_level: u8,
        default_abilities: AbilityScoreDistribution,
        saving_throw_proficiencies: [Ability; 2],
        subclass_level: u8,
        subclasses: HashSet<SubclassId>,
        feat_levels: HashSet<u8>,
        skill_proficiencies: HashSet<Skill>,
        skill_prompts: u8,
        armor_proficiencies: HashSet<ArmorType>,
        weapon_proficiencies: HashSet<WeaponCategory>,
        spellcasting: Option<SpellcastingRules>,
        effects_by_level: HashMap<u8, Vec<EffectId>>,
        resources_by_level: HashMap<u8, Vec<(ResourceId, ResourceBudgetKind, ResourceMergePolicy)>>,
        mut prompts_by_level: HashMap<u8, Vec<LevelUpPrompt>>,
        actions_by_level: HashMap<u8, Vec<ActionId>>,
    ) -> Self {
        // Add skill proficiencies
        prompts_by_level
            .entry(1)
            .or_default()
            .push(LevelUpPrompt::SkillProficiency {
                skills: skill_proficiencies.clone(),
                choices: skill_prompts,
                source: ModifierSource::Class(id.clone()),
                expertise: false,
                among: HashSet::new(),
            });

        // Add subclass prompt
        // NOTE: *DON'T* make a helper method in LevelUpPrompt for subclass prompts.
        // you've done it twice, and every time it creates a lookup in the class
        // registry while it's being initialized, so it just creates an infinite loop.
        // A class whose subclasses aren't in the registry yet asks nothing.
        if !subclasses.is_empty() {
            prompts_by_level
                .entry(subclass_level)
                .or_default()
                .push(LevelUpPrompt::Choice(ChoiceSpec::single(
                    "Subclass",
                    subclasses
                        .clone()
                        .into_iter()
                        .map(ChoiceItem::Subclass)
                        .collect(),
                )));
        }

        // TODO: What if the subclass triggers its own prompts?

        Self {
            id,
            hit_die,
            hp_per_level,
            default_abilities,
            saving_throw_proficiencies,
            subclasses,
            feat_levels,
            changeable_choices: HashSet::new(),
            choices_changed_after_a_long_rest: Vec::new(),
            base: ClassBase {
                skill_proficiencies,
                skill_prompts,
                armor_proficiencies,
                weapon_proficiencies,
                spellcasting,
                effects_by_level,
                resources_by_level,
                prompts_by_level,
                actions_by_level,
                spells_by_level: HashMap::new(),
                spellbook_gift: None,
                tool_proficiencies: HashSet::new(),
            },
        }
    }

    /// Sets the choices of feats that a later level of the class can change
    pub fn with_changeable_choices(mut self, choices: HashSet<String>) -> Self {
        self.changeable_choices = choices;
        self
    }

    /// Sets the choices of feats of which one feat can be changed after a Long Rest
    pub fn with_choices_changed_after_a_long_rest(mut self, choices: Vec<String>) -> Self {
        self.choices_changed_after_a_long_rest = choices;
        self
    }

    /// Sets the tools the class makes the character proficient with
    pub fn with_tool_proficiencies(mut self, tools: HashSet<ItemId>) -> Self {
        self.base.tool_proficiencies = tools;
        self
    }

    /// Sets the spells the class always has prepared, e.g. the Paladin's Divine Smite.
    pub fn with_spells_by_level(mut self, spells_by_level: HashMap<u8, Vec<SpellId>>) -> Self {
        self.base.spells_by_level = spells_by_level;
        self
    }

    pub fn subclass(&self, subclass_id: &SubclassId) -> Option<&Subclass> {
        if !self.subclasses.contains(subclass_id) {
            return None;
        }
        SubclassesRegistry::get(subclass_id)
    }

    pub fn spellcasting_rules(
        &self,
        subclass_id: &Option<SubclassId>,
    ) -> Option<&SpellcastingRules> {
        // If the subclass has its own spellcasting rules, use those.
        // Otherwise, fall back to the base class rules.
        if let Some(subclass_id) = subclass_id
            && let Some(subclass) = self.subclass(subclass_id)
            && let Some(rules) = &subclass.base.spellcasting
        {
            return Some(rules);
        }
        self.base.spellcasting.as_ref()
    }

    pub fn base(&self) -> &ClassBase {
        &self.base
    }
}

impl IdProvider for Class {
    type Id = ClassId;

    fn id(&self) -> &Self::Id {
        &self.id
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Subclass {
    pub id: SubclassId,
    pub base: ClassBase,
}

impl Subclass {
    pub fn base(&self) -> &ClassBase {
        &self.base
    }
}

impl IdProvider for Subclass {
    type Id = SubclassId;

    fn id(&self) -> &Self::Id {
        &self.id
    }
}

// TODO: Not the most elegant solution to just ignore the subclass in equality
// and hashing, but it creates some problems in the spellbook where we use
// ClassAndSubclass as a key but only really care about the class. When leveling
// up and choosing a subclass, it breaks the subsequent lookups (e.g. determining
// how many spells to select in a level up prompt) because the subclass (and thus
// the key) is now different.
#[derive(Debug, Clone, JsonSchema)]
pub struct ClassAndSubclass {
    pub class: ClassId,
    pub subclass: Option<SubclassId>,
}

impl PartialEq for ClassAndSubclass {
    fn eq(&self, other: &Self) -> bool {
        self.class == other.class
    }
}

impl Eq for ClassAndSubclass {}

impl Hash for ClassAndSubclass {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.class.hash(state);
    }
}

/// More hacks to allow using ClassAndSubclass as a key in a HashMap
impl Serialize for ClassAndSubclass {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&format!(
            "{}{}",
            self.class,
            self.subclass
                .as_ref()
                .map(|subclass| format!("#{}", subclass))
                .unwrap_or_default()
        ))
    }
}

impl<'de> Deserialize<'de> for ClassAndSubclass {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        let mut parts = s.splitn(2, '#');
        let class = parts
            .next()
            .ok_or_else(|| serde::de::Error::custom("Missing class"))?
            .parse()
            .map_err(serde::de::Error::custom)?;
        let subclass = match parts.next() {
            Some(subclass_str) => Some(subclass_str.parse().map_err(serde::de::Error::custom)?),
            None => None,
        };
        Ok(ClassAndSubclass { class, subclass })
    }
}
