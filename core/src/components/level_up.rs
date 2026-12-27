use std::{
    collections::{HashMap, HashSet},
    fmt::Display,
    sync::LazyLock,
};

use hecs::{Entity, World};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        ability::Ability,
        class::{ClassAndSubclass, SpellAccessModel},
        feat::FeatCategory,
        id::{
            ActionId, BackgroundId, ClassId, EffectId, FeatId, ItemId, SpeciesId, SpellId,
            SubclassId, SubspeciesId,
        },
        modifier::ModifierSource,
        resource::ResourceMap,
        skill::Skill,
        spells::spellbook::{GrantedSpellSource, SpellSource, Spellbook},
    },
    registry::registry::{
        BackgroundsRegistry, ClassesRegistry, FeatsRegistry, SpeciesRegistry, SpellsRegistry,
    },
    systems::{self},
};

static ABILITY_SCORE_POINT_COST: LazyLock<HashMap<u8, u8>> = LazyLock::new(|| {
    HashMap::from([
        (8, 0),
        (9, 1),
        (10, 2),
        (11, 3),
        (12, 4),
        (13, 5),
        (14, 7),
        (15, 9),
    ])
});

static ABILITY_SCORE_POINTS: u8 = 27;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChoiceItem {
    Action(ActionId),
    Spell(SpellId, SpellSource),
    Background(BackgroundId),
    Class(ClassId),
    Subclass(SubclassId),
    Effect(EffectId),
    Feat(FeatId),
    Species(SpeciesId),
    Subspecies(SubspeciesId),
    Equipment {
        items: Vec<(u8, ItemId)>,
        money: String, // e.g., "10 GP"
    },
    /// Proficiency with a tool, by the tool's item id (a Soldier's "one kind of
    /// Gaming Set")
    ToolProficiency(ItemId),
}

impl ChoiceItem {
    pub fn id(&self) -> &'static str {
        match self {
            ChoiceItem::Action(_) => "choice.action",
            ChoiceItem::Spell(_, _) => "choice.spell",
            ChoiceItem::Background(_) => "choice.background",
            ChoiceItem::Class(_) => "choice.class",
            ChoiceItem::Subclass(_) => "choice.subclass",
            ChoiceItem::Effect(_) => "choice.effect",
            ChoiceItem::Feat(_) => "choice.feat",
            ChoiceItem::Species(_) => "choice.species",
            ChoiceItem::Subspecies(_) => "choice.subspecies",
            ChoiceItem::Equipment { .. } => "choice.equipment",
            ChoiceItem::ToolProficiency(_) => "choice.tool_proficiency",
        }
    }

    /// Primarily used for visualization purposes.
    pub fn priority(&self) -> u8 {
        match self {
            ChoiceItem::Species(_) => 0,
            ChoiceItem::Subspecies(_) => 1,
            ChoiceItem::Background(_) => 2,
            ChoiceItem::Class(_) => 3,
            ChoiceItem::Subclass(_) => 4,
            ChoiceItem::Equipment { .. } => 5,
            ChoiceItem::ToolProficiency(_) => 5,
            ChoiceItem::Action(_) => 6,
            ChoiceItem::Spell(_, _) => 6,
            ChoiceItem::Effect(_) => 7,
            ChoiceItem::Feat(_) => 8,
        }
    }
}

impl std::fmt::Display for ChoiceItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChoiceItem::Effect(id) => write!(f, "{}", id),
            ChoiceItem::Feat(id) => write!(f, "{}", id),
            ChoiceItem::Action(id) => write!(f, "{}", id),
            ChoiceItem::Spell(id, _) => write!(f, "{}", id),
            ChoiceItem::Background(id) => write!(f, "{}", id),
            ChoiceItem::Class(id) => write!(f, "{}", id),
            ChoiceItem::Subclass(id) => write!(f, "{}", id),
            ChoiceItem::Species(id) => write!(f, "{}", id),
            ChoiceItem::Subspecies(id) => write!(f, "{}", id),
            ChoiceItem::ToolProficiency(id) => write!(f, "{}", id),
            ChoiceItem::Equipment { items, money } => {
                let mut lines: Vec<String> = items
                    .iter()
                    .map(|(count, id)| format!("{} x {}", count, id))
                    .collect();
                if !money.is_empty() {
                    lines.push(money.to_string());
                }
                write!(f, "{}", lines.join("\n"))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChoiceSpec {
    pub id: String,
    pub label: String,
    pub options: Vec<ChoiceItem>,
    pub picks: u8,
    pub allow_duplicates: bool,
}

impl ChoiceSpec {
    pub fn single(label: impl Into<String>, options: Vec<ChoiceItem>) -> Self {
        if options.is_empty() {
            panic!("ChoiceSpec must have at least one option");
        }

        Self {
            // Assuming all the options have the same type we can just infer the
            // id from the first option.
            id: options.first().map(|item| item.id().to_string()).unwrap(),
            label: label.into(),
            options,
            picks: 1,
            allow_duplicates: false,
        }
    }

    pub fn with_id(&mut self, id: impl Into<String>) -> &mut Self {
        self.id = id.into();
        self
    }

    pub fn priority(&self) -> u8 {
        self.options
            .iter()
            .map(ChoiceItem::priority)
            .max()
            .unwrap_or(0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LevelUpPrompt {
    Choice(ChoiceSpec),
    AbilityScores(HashMap<u8, u8>, u8),
    AbilityScoreImprovement {
        feat: FeatId,
        budget: u8,
        abilities: HashSet<Ability>,
        max_score: u8,
    },
    SkillProficiency {
        skills: HashSet<Skill>,
        choices: u8,
        source: ModifierSource,
        /// Expertise in the picks instead of proficiency (Deft Explorer, the Rogue's
        /// and the Bard's Expertise): only skills the creature is proficient in and
        /// has no Expertise in. A level-up session fills `skills` with them each time
        /// the prompt is asked, so the registry leaves it empty
        #[serde(default)]
        expertise: bool,
        /// Expertise only among these skills, when not empty (the Wizard's Scholar: Arcana,
        /// History, Investigation, Medicine, Nature or Religion)
        #[serde(default, skip_serializing_if = "HashSet::is_empty")]
        among: HashSet<Skill>,
    },
    /// The spells a new level lets the creature swap: up to `replacements` levelled spells and
    /// up to `cantrips` cantrips, each for another of its kind. A level-up session fills `spells`
    /// and `options` with what the creature knows and lacks each time the prompt is asked
    ReplaceSpells {
        /// What may be given up
        spells: Vec<SpellId>,
        /// What may be taken instead
        #[serde(default)]
        options: Vec<SpellId>,
        source: SpellSource,
        replacements: u8,
        #[serde(default)]
        cantrips: u8,
        /// One swap in all, of either kind (Magic Initiate: "you can replace one of the spells
        /// you chose for this feat")
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        one_in_all: bool,
    },
    /// One feat of a class's earlier choice may be changed for another of that choice (the
    /// Fighter's Fighting Style, the Sorcerer's Metamagic), at a later level of the class
    ReplaceFeat {
        /// The id of the choice the feats were picked in
        choice: String,
        label: String,
        /// What may be given up
        feats: Vec<FeatId>,
        /// What may be taken instead
        options: Vec<FeatId>,
    },
}

impl LevelUpPrompt {
    pub fn priority(&self) -> u8 {
        match self {
            LevelUpPrompt::Choice(spec) => spec.priority(),
            LevelUpPrompt::AbilityScores(_, _) => 4,
            // Expertise after the skill proficiencies of the same level
            LevelUpPrompt::SkillProficiency { expertise, .. } => {
                if *expertise {
                    6
                } else {
                    5
                }
            }
            LevelUpPrompt::ReplaceSpells { .. } | LevelUpPrompt::ReplaceFeat { .. } => 7,
            LevelUpPrompt::AbilityScoreImprovement { .. } => 8,
        }
    }

    pub fn ability_scores() -> Self {
        LevelUpPrompt::AbilityScores(ABILITY_SCORE_POINT_COST.clone(), ABILITY_SCORE_POINTS)
    }

    pub fn background() -> Self {
        LevelUpPrompt::Choice(ChoiceSpec::single(
            "Background",
            BackgroundsRegistry::keys()
                .cloned()
                .map(ChoiceItem::Background)
                .collect(),
        ))
    }

    pub fn class() -> Self {
        LevelUpPrompt::Choice(ChoiceSpec::single(
            "Class",
            ClassesRegistry::keys()
                .cloned()
                .map(ChoiceItem::Class)
                .collect(),
        ))
    }

    /// The Feat choice a class level gives (Ability Score Improvement's levels): every General
    /// and Origin feat the creature may take, and every Fighting Style it lacks when it has the
    /// Fighting Style feature, i.e. holds a style already. Never a class's option written as a
    /// feat, such as Divine Order's Protector. Ability Score Improvement comes first.
    pub fn feats(world: &World, entity: Entity) -> Self {
        let has_fighting_style = systems::feats::feats(world, entity).iter().any(|id| {
            FeatsRegistry::get(id).and_then(|feat| feat.category())
                == Some(FeatCategory::FightingStyle)
        });
        let mut feats: Vec<(FeatCategory, FeatId)> = FeatsRegistry::keys()
            .filter_map(|feat_id| {
                let category = FeatsRegistry::get(feat_id)?.category()?;
                if category == FeatCategory::FightingStyle && !has_fighting_style {
                    return None;
                }
                systems::feats::can_acquire_feat(world, entity, feat_id).ok()?;
                Some((category, feat_id.clone()))
            })
            .collect();
        feats.sort_by(|a, b| {
            let first = |id: &FeatId| id.id() != "feat.ability_score_improvement";
            (first(&a.1), a.0, a.1.id()).cmp(&(first(&b.1), b.0, b.1.id()))
        });
        LevelUpPrompt::Choice(ChoiceSpec::single(
            "Feat",
            feats
                .into_iter()
                .map(|(_, feat_id)| ChoiceItem::Feat(feat_id))
                .collect(),
        ))
    }

    pub fn species() -> Self {
        LevelUpPrompt::Choice(ChoiceSpec::single(
            "Species",
            SpeciesRegistry::keys()
                .cloned()
                .map(ChoiceItem::Species)
                .collect(),
        ))
    }

    pub fn subspecies(species: &SpeciesId) -> Self {
        let subspecies =
            SpeciesRegistry::get(species).map_or_else(HashSet::new, |r| r.subspecies.clone());
        LevelUpPrompt::Choice(ChoiceSpec::single(
            "Subspecies",
            subspecies.into_iter().map(ChoiceItem::Subspecies).collect(),
        ))
    }

    pub fn spells(
        world: &World,
        entity: Entity,
        class_and_subclass: &ClassAndSubclass,
        cantrips: bool,
        number_of_spells: u8,
    ) -> Self {
        let source = SpellSource::Class(class_and_subclass.clone());
        if let Some(class) = ClassesRegistry::get(&class_and_subclass.class)
            && let Some(spellcasting_rules) = class.spellcasting_rules(&class_and_subclass.subclass)
        {
            let spellbook = systems::helpers::get_component::<Spellbook>(world, entity);
            let resources = systems::helpers::get_component::<ResourceMap>(world, entity);
            let max_spell_level =
                Spellbook::max_spell_level(&spellcasting_rules.spellcasting_resource, &resources);
            // A class with a spellbook prepares only what is written in it
            let in_reach = |spell_id: &SpellId| {
                cantrips
                    || !spellcasting_rules.has_spellbook()
                    || spellbook
                        .class_state(class_and_subclass)
                        .is_some_and(|state| state.selections.learned_spells.contains(spell_id))
            };
            // A class that knows its entire list, or prepares from a spellbook, chooses among
            // the cantrips it hasn't picked and the spells it hasn't prepared
            let known_spells = if spellcasting_rules.access_model
                == SpellAccessModel::EntireClassList
                || spellcasting_rules.has_spellbook()
            {
                spellbook
                    .castable_spells_for_class(class_and_subclass, &resources)
                    .unwrap()
            } else {
                spellbook
                    .known_spells_for_class(class_and_subclass, &resources)
                    .unwrap()
            };

            let options = spellcasting_rules
                .spell_list
                .iter()
                .filter_map(|spell_id| {
                    if known_spells.contains(spell_id) || !in_reach(spell_id) {
                        return None;
                    }
                    let spell = SpellsRegistry::get(spell_id)?;
                    if spell.base_level() > max_spell_level {
                        None
                    } else if cantrips && spell.is_cantrip() {
                        Some(ChoiceItem::Spell(spell_id.clone(), source.clone()))
                    } else if !cantrips && !spell.is_cantrip() {
                        Some(ChoiceItem::Spell(spell_id.clone(), source.clone()))
                    } else {
                        None
                    }
                })
                .collect();
            let (id, label) = if cantrips {
                (
                    "choice.cantrips".to_string(),
                    "Cantrip Selection".to_string(),
                )
            } else {
                (
                    systems::spellbook::SPELLS_CHOICE.to_string(),
                    "Spell Selection".to_string(),
                )
            };

            LevelUpPrompt::Choice(ChoiceSpec {
                id,
                label,
                options,
                picks: number_of_spells,
                allow_duplicates: false,
            })
        } else {
            panic!(
                "Class {:?} does not have spellcasting capabilities",
                class_and_subclass
            );
        }
    }

    pub fn spell_replacement(
        world: &World,
        entity: Entity,
        class_and_subclass: &ClassAndSubclass,
        replacements: u8,
        cantrips: u8,
    ) -> Self {
        let (spells, options) =
            systems::spells::spell_swaps(world, entity, class_and_subclass, replacements, cantrips);
        LevelUpPrompt::ReplaceSpells {
            spells,
            options,
            source: SpellSource::Class(class_and_subclass.clone()),
            replacements,
            cantrips,
            one_in_all: false,
        }
    }

    /// The swap of one spell a feat granted for another it offers
    pub fn feat_spell_replacement(world: &World, entity: Entity, feat: &FeatId) -> Self {
        let (spells, options) = systems::spells::feat_spell_swaps(world, entity, feat);
        LevelUpPrompt::ReplaceSpells {
            spells,
            options,
            source: SpellSource::Granted {
                source: GrantedSpellSource::Feat(feat.clone()),
                level: 0,
            },
            replacements: 1,
            cantrips: 1,
            one_in_all: true,
        }
    }
}

impl Display for LevelUpPrompt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LevelUpPrompt::Choice(spec) => write!(f, "{}", spec.label),
            LevelUpPrompt::AbilityScores(_, _) => write!(f, "Ability Scores"),
            LevelUpPrompt::AbilityScoreImprovement { .. } => {
                write!(f, "Ability Score Improvement")
            }
            LevelUpPrompt::SkillProficiency { expertise, .. } => {
                if *expertise {
                    write!(f, "Expertise")
                } else {
                    write!(f, "Skill Proficiency")
                }
            }
            LevelUpPrompt::ReplaceSpells { .. } => {
                write!(f, "Replace Spells")
            }
            LevelUpPrompt::ReplaceFeat { label, .. } => write!(f, "Replace {label}"),
        }
    }
}
