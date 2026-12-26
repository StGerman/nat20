use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        ability::Ability,
        feat::{Feat, FeatCategory, FeatPrerequisite, SpellChange},
        id::{ClassId, EffectId, FeatId, SpellId},
        items::equipment::{armor::ArmorType, weapon::WeaponCategory},
        level::CharacterLevels,
        level_up::LevelUpPrompt,
        resource::{ResourceAmount, ResourceAmountMap},
        spells::spellbook::Spellbook,
    },
    systems,
};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum FeatPrerequisiteDefinition {
    MinimumLevel {
        minimum_level: u8,
    },
    HasFeat {
        feat: FeatId,
    },
    /// A level in one class, e.g. an Eldritch Invocation's "Level 2+ Warlock"
    ClassLevel {
        class: ClassId,
        class_level: u8,
    },
    /// A cantrip the creature knows as a spell of `class`, e.g. Agonizing Blast's "a Warlock
    /// Cantrip That Deals Damage", written for each such cantrip
    KnowsCantrip {
        cantrip: SpellId,
        of_class: ClassId,
    },
    /// Every one of these
    All {
        all: Vec<FeatPrerequisiteDefinition>,
    },
}

impl FeatPrerequisiteDefinition {
    pub fn to_function(&self) -> Arc<FeatPrerequisite> {
        match self {
            FeatPrerequisiteDefinition::MinimumLevel { minimum_level } => {
                let min_level = *minimum_level;
                Arc::new(move |world, entity| {
                    systems::helpers::get_component::<CharacterLevels>(world, entity).total_level()
                        >= min_level
                })
            }
            FeatPrerequisiteDefinition::HasFeat { feat } => {
                let feat_id = feat.clone();
                Arc::new(move |world, entity| {
                    systems::helpers::get_component::<Vec<FeatId>>(world, entity).contains(&feat_id)
                })
            }
            FeatPrerequisiteDefinition::ClassLevel { class, class_level } => {
                let (class, minimum) = (class.clone(), *class_level);
                Arc::new(move |world, entity| {
                    systems::helpers::get_component::<CharacterLevels>(world, entity)
                        .class_level(&class)
                        .is_some_and(|level| level.level() >= minimum)
                })
            }
            FeatPrerequisiteDefinition::KnowsCantrip { cantrip, of_class } => {
                let (cantrip, class) = (cantrip.clone(), of_class.clone());
                Arc::new(move |world, entity| {
                    systems::helpers::get_component::<Spellbook>(world, entity)
                        .class_states()
                        .iter()
                        .any(|(key, state)| {
                            key.class == class && state.selections.cantrips.contains(&cantrip)
                        })
                })
            }
            FeatPrerequisiteDefinition::All { all } => {
                let all: Vec<_> = all.iter().map(|p| p.to_function()).collect();
                Arc::new(move |world, entity| all.iter().all(|p| p(world, entity)))
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FeatDefinition {
    pub id: FeatId,
    pub description: String,
    #[serde(default)]
    pub prerequisite: Option<FeatPrerequisiteDefinition>,
    #[serde(default)]
    pub effects: Vec<EffectId>,
    #[serde(default)]
    pub prompts: Vec<LevelUpPrompt>,
    #[serde(default)]
    pub repeatable: bool,
    /// The SRD's kind of feat: `general`, `origin` or `fighting_style`. A level's Feat choice
    /// offers only feats with a kind; leave it out for a class's option written as a feat
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<FeatCategory>,
    /// Armor training the feat grants.
    #[serde(default, skip_serializing_if = "HashSet::is_empty")]
    pub armor_training: HashSet<ArmorType>,
    /// Weapon proficiencies the feat grants.
    #[serde(default, skip_serializing_if = "HashSet::is_empty")]
    pub weapon_proficiencies: HashSet<WeaponCategory>,
    /// What casting a levelled spell this feat grants costs on top of the
    /// spell's own cost, keyed by spell level, e.g. Magic Initiate's level 1
    /// spell spending its once-per-Long-Rest use. Flat amounts only; a feat
    /// with any other amount fails to load. Cantrips are always free
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub granted_spell_costs: BTreeMap<u8, ResourceAmountMap>,
    /// Whether a levelled spell this feat grants can also be cast with any spell
    /// slots the creature has, e.g. Magic Initiate's level 1 spell
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub granted_spells_use_slots: bool,
    /// Whether a levelled spell this feat grants is cast only with the creature's spell
    /// slots, or as a Ritual, and never without a slot, e.g. the level 1 Rituals of the
    /// Warlock's Book of Shadows (Pact of the Tome). Implies `granted_spells_use_slots`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub granted_spells_only_with_slots: bool,
    /// When the holder may replace one of the spells they chose for this feat with another it
    /// offers, a cantrip for a cantrip: `new_level` (Magic Initiate), or a new level in one class,
    /// e.g. `{"class_level": "nat20_core::class.ranger"}` (Druidic Warrior)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell_change: Option<SpellChange>,
    /// The ability the spells this feat grants are cast with, e.g. Wisdom for the
    /// Ranger's Druidic Warrior. Leave it out for the highest of Intelligence, Wisdom
    /// and Charisma
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spellcasting_ability: Option<Ability>,
}

impl TryFrom<FeatDefinition> for Feat {
    type Error = String;

    fn try_from(value: FeatDefinition) -> Result<Self, Self::Error> {
        for (level, cost) in &value.granted_spell_costs {
            for (resource, amount) in cost.iter() {
                if !matches!(amount, ResourceAmount::Flat(_)) {
                    return Err(format!(
                        "{}: granted_spell_costs for level {} spends {} as {:?}; use a flat amount",
                        value.id, level, resource, amount
                    ));
                }
            }
        }

        Ok(Feat::new(
            value.id,
            value.description,
            value.prerequisite.map(|p| p.to_function()),
            value.effects,
            value.prompts,
            value.repeatable,
        )
        .with_training(value.armor_training, value.weapon_proficiencies)
        .with_category(value.category)
        .with_granted_spell_costs(value.granted_spell_costs)
        .with_granted_spells_use_slots(value.granted_spells_use_slots)
        .with_granted_spells_only_with_slots(value.granted_spells_only_with_slots)
        .with_spell_change(value.spell_change)
        .with_spellcasting_ability(value.spellcasting_ability))
    }
}

#[cfg(test)]
mod tests {
    use crate::components::feat::Feat;

    #[test]
    fn a_feat_with_a_tiered_granted_spell_cost_fails_to_load() {
        let json = r#"{
            "id": "nat20_core::feat.test_tiered_cost",
            "description": "",
            "granted_spell_costs": {"1": {"nat20_core::resource.spell_slot": "1:1"}}
        }"#;
        let error = serde_json::from_str::<Feat>(json)
            .err()
            .expect("a tiered cost is refused");
        assert!(error.to_string().contains("use a flat amount"), "{error}");
    }
}
