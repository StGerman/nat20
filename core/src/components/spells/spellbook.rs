//! spellbook.rs
//!
//! A class-agnostic Spellbook that supports:
//! - Learned casters (e.g., Sorcerer/Bard/Warlock) with optional "prepared" step
//! - Prepared casters that know "entire class list up to max level" (e.g., Cleric/Paladin)
//! - Always-prepared/granted spells that do not count against preparation limits
//! - Clean "known vs castable" queries
//! - ActionProvider implementation that generates spell actions with upcasting and slot costs
//!
//! Design principles:
//! 1) Rules are per-class (ability, spell list, access model, readiness model).
//! 2) Selections are per-class (chosen cantrips / learned / prepared / always-prepared).
//! 3) "Known" is computed on demand for EntireClassList casters (not stored).

use std::{
    cmp::max,
    collections::{BTreeSet, HashMap, HashSet},
};

use hecs::{Entity, World};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::Display;

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::action::{
            ActionContext, ActionMap, ActionProvider, AttackRollProvider, SavingThrowProvider,
        },
        class::{CastingReadinessModel, ClassAndSubclass, SpellAccessModel},
        d20::{D20Check, D20CheckDC, D20CheckKind},
        damage::AttackSource,
        effects::effect::EffectGrantedAction,
        id::{ClassId, EffectId, FeatId, ItemId, ResourceId, SpeciesId, SpellId},
        modifier::{Modifiable, ModifierKind, ModifierMap, ModifierSource},
        proficiency::{Proficiency, ProficiencyLevel},
        resource::{ResourceAmount, ResourceAmountMap, ResourceBudgetKind, ResourceMap},
        saving_throw::SavingThrowKind,
        spells::{
            concentration::ConcentrationTracker,
            spell::Spell,
            stat_block_spellcasting::{StatBlockSpell, StatBlockSpellcasting},
        },
    },
    registry::registry::{ClassesRegistry, EffectsRegistry, FeatsRegistry, SpellsRegistry},
    systems,
};

const BASE_SPELL_SAVE_DC: i32 = 8;

pub const SPELL_CASTING_ABILITIES: &[Ability; 3] =
    &[Ability::Intelligence, Ability::Wisdom, Ability::Charisma];

/// A deterministic bounded set:
/// - stable iteration order (insertion order)
/// - stable truncation behavior when shrinking caps
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoundedSpellSet {
    max_size: usize,
    spell_ids: Vec<SpellId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundedSpellSetError {
    MaxSizeReached,
    SpellAlreadyPresent,
    SpellNotFound,
}

impl BoundedSpellSet {
    pub fn new(max_size: usize) -> Self {
        Self {
            max_size,
            spell_ids: Vec::new(),
        }
    }

    pub fn max_size(&self) -> usize {
        self.max_size
    }

    pub fn len(&self) -> usize {
        self.spell_ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.spell_ids.is_empty()
    }

    pub fn as_slice(&self) -> &[SpellId] {
        &self.spell_ids
    }

    pub fn iter(&self) -> impl Iterator<Item = &SpellId> {
        self.spell_ids.iter()
    }

    pub fn contains(&self, spell_id: &SpellId) -> bool {
        self.spell_ids.iter().any(|id| id == spell_id)
    }

    pub fn try_add(&mut self, spell_id: SpellId) -> Result<(), BoundedSpellSetError> {
        if self.contains(&spell_id) {
            return Err(BoundedSpellSetError::SpellAlreadyPresent);
        }
        if self.spell_ids.len() >= self.max_size {
            return Err(BoundedSpellSetError::MaxSizeReached);
        }
        self.spell_ids.push(spell_id);
        Ok(())
    }

    pub fn remove(&mut self, spell_id: &SpellId) -> Result<(), BoundedSpellSetError> {
        let index = self
            .spell_ids
            .iter()
            .position(|id| id == spell_id)
            .ok_or(BoundedSpellSetError::SpellNotFound)?;
        self.spell_ids.remove(index);
        Ok(())
    }

    pub fn set_max_size(&mut self, new_max_size: usize) {
        self.max_size = new_max_size;
        if self.spell_ids.len() > self.max_size {
            // Deterministic: remove newest picks first
            self.spell_ids.truncate(self.max_size);
        }
    }
}

/// The per-class *mutable choices* the player (or progression) makes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassSpellSelections {
    pub cantrips: BoundedSpellSet,

    /// Used when access_model == Learned
    pub learned_spells: BoundedSpellSet,

    /// Used when readiness_model == PreparedCaster
    pub prepared_spells: BoundedSpellSet,

    /// Always available, does not count against prepared cap.
    pub always_prepared: HashSet<SpellId>,
}

impl ClassSpellSelections {
    pub fn new(max_cantrips: usize, max_learned_spells: usize, max_prepared_spells: usize) -> Self {
        Self {
            cantrips: BoundedSpellSet::new(max_cantrips),
            learned_spells: BoundedSpellSet::new(max_learned_spells),
            prepared_spells: BoundedSpellSet::new(max_prepared_spells),
            always_prepared: HashSet::new(),
        }
    }
}

/// The per-class caster state (rules + caps + level-derived info).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassSpellcastingState {
    pub selections: ClassSpellSelections,
}

impl ClassSpellcastingState {
    pub fn new(max_cantrips: usize, max_learned_spells: usize, max_prepared_spells: usize) -> Self {
        Self {
            selections: ClassSpellSelections::new(
                max_cantrips,
                max_learned_spells,
                max_prepared_spells,
            ),
        }
    }

    pub fn set_caps(
        &mut self,
        max_cantrips: usize,
        max_learned_spells: usize,
        max_prepared_spells: usize,
    ) {
        self.selections.cantrips.set_max_size(max_cantrips);
        self.selections
            .learned_spells
            .set_max_size(max_learned_spells);
        self.selections
            .prepared_spells
            .set_max_size(max_prepared_spells);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum GrantedSpellSource {
    Item(ItemId),
    Feat(FeatId),
    Species(SpeciesId),
    Effect(EffectId),
    /// The Spellcasting of the creature's own stat block ([`StatBlockSpellcasting`])
    StatBlock,
}

/// A class-independent spell source (items/feats/race/boons).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GrantedSpellMap {
    /// Spells that are castable without being prepared/known by any class state.
    /// These do not consume spell slots, except the extra casts of a feat that
    /// allows them (`Feat::granted_spells_use_slots`). The value is the level at
    /// which they are castable
    pub spells: HashMap<SpellId, u8>,
}

impl Default for GrantedSpellMap {
    fn default() -> Self {
        Self::new()
    }
}

impl GrantedSpellMap {
    pub fn new() -> Self {
        Self {
            spells: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum SpellSource {
    Class(ClassAndSubclass),
    Granted {
        source: GrantedSpellSource,
        level: u8,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
pub enum SpellbookError {
    ClassNotFound,
    SpellNotOnClassList,
    SpellTooHighLevel,
    CannotLearnForThisClass,
    CannotPrepareForThisClass,
    NotKnownSoCannotPrepare,
    NotACantrip,
    NotALevelledSpell,
    CapacityReached,
    AlreadyPresent,
    NotFound,
}

/// Adds a feat's extra cost for a spell it grants to the spell's own cost. A
/// feat's costs are flat (checked when it loads), so a resource both name is
/// summed when the spell's is flat too, and the feat's amount wins otherwise
pub(crate) fn add_granted_spell_cost(cost: &mut ResourceAmountMap, extra: &ResourceAmountMap) {
    for (resource, amount) in extra.iter() {
        let total = match (cost.get(resource), amount) {
            (Some(ResourceAmount::Flat(own)), ResourceAmount::Flat(extra)) => {
                ResourceAmount::Flat(own.saturating_add(*extra))
            }
            _ => amount.clone(),
        };
        cost.insert(resource.clone(), total);
    }
}

/// The resource an effect spends when it lets a creature cast `spell` (one use per cast)
fn granted_spell_uses(effect_id: &EffectId, spell: &SpellId) -> Option<ResourceId> {
    EffectsRegistry::get(effect_id)?
        .actions
        .iter()
        .find_map(|action| match action {
            EffectGrantedAction::Spell { id, uses, .. } if id == spell => uses.clone(),
            _ => None,
        })
}

fn granted_as_pairs<S: serde::Serializer>(
    granted: &HashMap<GrantedSpellSource, GrantedSpellMap>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(granted.iter())
}

fn granted_from_pairs_or_map<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<HashMap<GrantedSpellSource, GrantedSpellMap>, D::Error> {
    use serde::de::Error;

    match serde_json::Value::deserialize(deserializer)? {
        pairs @ serde_json::Value::Array(_) => {
            serde_json::from_value::<Vec<(GrantedSpellSource, GrantedSpellMap)>>(pairs)
                .map(|pairs| pairs.into_iter().collect())
                .map_err(D::Error::custom)
        }
        // Saves written before the pairs could only hold an empty map
        serde_json::Value::Object(map) if map.is_empty() => Ok(HashMap::new()),
        other => Err(D::Error::custom(format!(
            "granted spells: expected a list of pairs, got {other}"
        ))),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Spellbook {
    /// Per-class spellcasting state.
    class_states: HashMap<ClassAndSubclass, ClassSpellcastingState>,
    /// External sources (items/feats/race). Saved as a list of pairs, since a
    /// source is not a string and JSON map keys have to be; an older save's
    /// `{}` still loads
    #[serde(
        serialize_with = "granted_as_pairs",
        deserialize_with = "granted_from_pairs_or_map"
    )]
    granted: HashMap<GrantedSpellSource, GrantedSpellMap>,
    /// What a monster casts by its stat block
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stat_block: Option<StatBlockSpellcasting>,
    concentration: ConcentrationTracker,

    saving_throw: ModifierMap,
    attack_roll: D20Check,
}

impl Default for Spellbook {
    fn default() -> Self {
        Self::new()
    }
}

impl Spellbook {
    pub fn new() -> Self {
        Self {
            class_states: HashMap::new(),
            granted: HashMap::new(),
            stat_block: None,
            concentration: ConcentrationTracker::default(),
            saving_throw: ModifierMap::from(
                ModifierSource::Base,
                ModifierKind::Flat(BASE_SPELL_SAVE_DC),
            ),
            attack_roll: D20Check::new(
                D20CheckKind::AttackRoll(AttackSource::Spell),
                Some(Proficiency::new(
                    ProficiencyLevel::Proficient,
                    ModifierSource::Base,
                )),
            ),
        }
    }

    pub fn insert_granted_spell_source(
        &mut self,
        source: GrantedSpellSource,
        spell_set: GrantedSpellMap,
    ) {
        self.granted.insert(source, spell_set);
    }

    pub fn granted_spell_set(&self, source: &GrantedSpellSource) -> Option<&GrantedSpellMap> {
        self.granted.get(source)
    }

    pub fn granted_spell_set_mut(
        &mut self,
        source: &GrantedSpellSource,
    ) -> Option<&mut GrantedSpellMap> {
        self.granted.get_mut(source)
    }

    pub fn granted_spells(&self) -> &HashMap<GrantedSpellSource, GrantedSpellMap> {
        &self.granted
    }

    pub fn granted_spells_mut(&mut self) -> &mut HashMap<GrantedSpellSource, GrantedSpellMap> {
        &mut self.granted
    }

    pub fn set_stat_block(&mut self, spellcasting: StatBlockSpellcasting) {
        self.stat_block = Some(spellcasting);
    }

    pub fn stat_block(&self) -> Option<&StatBlockSpellcasting> {
        self.stat_block.as_ref()
    }

    /// The stat block's own terms for a cast of `spell`; `None` when `source` isn't the block
    pub fn stat_block_entry(
        &self,
        spell: &SpellId,
        source: &SpellSource,
    ) -> Option<&StatBlockSpell> {
        let SpellSource::Granted {
            source: GrantedSpellSource::StatBlock,
            level,
        } = source
        else {
            return None;
        };
        self.stat_block.as_ref()?.entry(spell, *level)
    }

    pub fn stat_block_mut(&mut self) -> Option<&mut StatBlockSpellcasting> {
        self.stat_block.as_mut()
    }

    pub fn insert_class_state(
        &mut self,
        class_and_subclass: ClassAndSubclass,
        state: ClassSpellcastingState,
    ) {
        self.class_states.insert(class_and_subclass, state);
    }

    pub fn class_state(
        &self,
        class_and_subclass: &ClassAndSubclass,
    ) -> Option<&ClassSpellcastingState> {
        self.class_states.get(class_and_subclass)
    }

    pub fn class_states(&self) -> &HashMap<ClassAndSubclass, ClassSpellcastingState> {
        &self.class_states
    }

    pub fn class_state_mut(
        &mut self,
        class_and_subclass: &ClassAndSubclass,
    ) -> Option<&mut ClassSpellcastingState> {
        self.class_states.get_mut(class_and_subclass)
    }

    /// Computed known spells for a class:
    /// - Learned: learned_spells (+ cantrips, always_prepared)
    /// - EntireClassList: all spells from class list up to max_spell_level (+ cantrips, always_prepared)
    pub fn known_spells_for_class(
        &self,
        class_and_subclass: &ClassAndSubclass,
        resources: &ResourceMap,
    ) -> Result<HashSet<SpellId>, SpellbookError> {
        let state = self
            .class_states
            .get(class_and_subclass)
            .ok_or(SpellbookError::ClassNotFound)?;

        let mut known = HashSet::<SpellId>::new();

        // Cantrips are always "known" in practice.
        for cantrip_id in state.selections.cantrips.iter() {
            known.insert(cantrip_id.clone());
        }

        // Always prepared is at least known.
        known.extend(state.selections.always_prepared.iter().cloned());

        if let Some(class) = ClassesRegistry::get(&class_and_subclass.class)
            && let Some(spellcasting_rules) = class.spellcasting_rules(&class_and_subclass.subclass)
        {
            match spellcasting_rules.access_model {
                SpellAccessModel::Learned => {
                    for spell_id in state.selections.learned_spells.iter() {
                        known.insert(spell_id.clone());
                    }
                }
                SpellAccessModel::EntireClassList => {
                    // Compute: all spells on the class list that are within max spell level.
                    for spell_id in spellcasting_rules.spell_list.iter() {
                        let spell = SpellsRegistry::get(spell_id)
                            .unwrap_or_else(|| panic!("Missing spell in registry: {}", spell_id));

                        if spell.base_level()
                            <= Self::max_spell_level(
                                &spellcasting_rules.spellcasting_resource,
                                resources,
                            )
                        {
                            known.insert(spell_id.clone());
                        }
                    }
                }
            }
        }

        Ok(known)
    }

    /// Computed castable spells for a class:
    /// - PreparedCaster: prepared_spells + always_prepared + cantrips
    /// - KnownCaster: known spells directly
    pub fn castable_spells_for_class(
        &self,
        class_and_subclass: &ClassAndSubclass,
        resources: &ResourceMap,
    ) -> Result<HashSet<SpellId>, SpellbookError> {
        let state = self
            .class_states
            .get(class_and_subclass)
            .ok_or(SpellbookError::ClassNotFound)?;

        let mut castable = HashSet::<SpellId>::new();

        // Cantrips are castable once known/chosen.
        for cantrip_id in state.selections.cantrips.iter() {
            castable.insert(cantrip_id.clone());
        }

        // Always prepared spells are castable.
        castable.extend(state.selections.always_prepared.iter().cloned());

        if let Some(class) = ClassesRegistry::get(&class_and_subclass.class)
            && let Some(spellcasting_rules) = class.spellcasting_rules(&class_and_subclass.subclass)
        {
            match spellcasting_rules.readiness_model {
                CastingReadinessModel::Prepared => {
                    for prepared_id in state.selections.prepared_spells.iter() {
                        castable.insert(prepared_id.clone());
                    }
                }
                CastingReadinessModel::Known => {
                    let known = self.known_spells_for_class(class_and_subclass, resources)?;
                    castable.extend(known);
                }
            }
        }

        Ok(castable)
    }

    /// Choose a cantrip for a class.
    pub fn try_choose_cantrip(
        &mut self,
        class_and_subclass: &ClassAndSubclass,
        spell_id: &SpellId,
    ) -> Result<(), SpellbookError> {
        let state = self
            .class_states
            .get_mut(class_and_subclass)
            .ok_or(SpellbookError::ClassNotFound)?;

        if let Some(class) = ClassesRegistry::get(&class_and_subclass.class)
            && let Some(spellcasting_rules) = class.spellcasting_rules(&class_and_subclass.subclass)
            && !spellcasting_rules.spell_list.contains(spell_id)
        {
            return Err(SpellbookError::SpellNotOnClassList);
        }

        let spell = SpellsRegistry::get(spell_id)
            .unwrap_or_else(|| panic!("Missing spell in registry: {}", spell_id));
        if !spell.is_cantrip() {
            return Err(SpellbookError::NotACantrip);
        }

        match state.selections.cantrips.try_add(spell_id.clone()) {
            Ok(()) => Ok(()),
            Err(BoundedSpellSetError::MaxSizeReached) => Err(SpellbookError::CapacityReached),
            Err(BoundedSpellSetError::SpellAlreadyPresent) => Err(SpellbookError::AlreadyPresent),
            Err(_) => Err(SpellbookError::NotFound),
        }
    }

    /// Learn a levelled spell (only meaningful for Learned access model).
    pub fn try_learn_spell(
        &mut self,
        class_and_subclass: &ClassAndSubclass,
        spell_id: &SpellId,
        resources: &ResourceMap,
    ) -> Result<(), SpellbookError> {
        let state = self
            .class_states
            .get_mut(class_and_subclass)
            .ok_or(SpellbookError::ClassNotFound)?;

        if let Some(class) = ClassesRegistry::get(&class_and_subclass.class)
            && let Some(spellcasting_rules) = class.spellcasting_rules(&class_and_subclass.subclass)
        {
            if spellcasting_rules.access_model != SpellAccessModel::Learned {
                return Err(SpellbookError::CannotLearnForThisClass);
            }
            if !spellcasting_rules.spell_list.contains(spell_id) {
                return Err(SpellbookError::SpellNotOnClassList);
            }

            let spell = SpellsRegistry::get(spell_id)
                .unwrap_or_else(|| panic!("Missing spell in registry: {}", spell_id));
            if spell.is_cantrip() {
                return Err(SpellbookError::NotALevelledSpell);
            }
            if spell.base_level()
                > Self::max_spell_level(&spellcasting_rules.spellcasting_resource, resources)
            {
                return Err(SpellbookError::SpellTooHighLevel);
            }
        }

        match state.selections.learned_spells.try_add(spell_id.clone()) {
            Ok(()) => Ok(()),
            Err(BoundedSpellSetError::MaxSizeReached) => Err(SpellbookError::CapacityReached),
            Err(BoundedSpellSetError::SpellAlreadyPresent) => Err(SpellbookError::AlreadyPresent),
            Err(_) => Err(SpellbookError::NotFound),
        }
    }

    /// Prepare a spell (only meaningful for PreparedCaster readiness model).
    pub fn try_prepare_spell(
        &mut self,
        class_and_subclass: &ClassAndSubclass,
        spell_id: &SpellId,
        resources: &ResourceMap,
    ) -> Result<(), SpellbookError> {
        let state = self
            .class_states
            .get_mut(class_and_subclass)
            .ok_or(SpellbookError::ClassNotFound)?;
        if let Some(class) = ClassesRegistry::get(&class_and_subclass.class)
            && let Some(spellcasting_rules) = class.spellcasting_rules(&class_and_subclass.subclass)
        {
            if spellcasting_rules.readiness_model != CastingReadinessModel::Prepared {
                return Err(SpellbookError::CannotPrepareForThisClass);
            }
            if !spellcasting_rules.spell_list.contains(spell_id) {
                return Err(SpellbookError::SpellNotOnClassList);
            }
            // Must be "known" in the sense of your access model:
            // - EntireClassList: anything on list within max level is known
            // - Learned: must have been learned
            let is_known_for_class = match spellcasting_rules.access_model {
                SpellAccessModel::EntireClassList => true,
                SpellAccessModel::Learned => state.selections.learned_spells.contains(spell_id),
            };
            if !is_known_for_class {
                return Err(SpellbookError::NotKnownSoCannotPrepare);
            }

            let spell = SpellsRegistry::get(spell_id)
                .unwrap_or_else(|| panic!("Missing spell in registry: {}", spell_id));
            if spell.is_cantrip() {
                // Cantrips are chosen, not prepared
                return Err(SpellbookError::NotALevelledSpell);
            }
            if spell.base_level()
                > Self::max_spell_level(&spellcasting_rules.spellcasting_resource, resources)
            {
                return Err(SpellbookError::SpellTooHighLevel);
            }
        }

        // Always-prepared spells don't need to be in prepared_spells set.
        if state.selections.always_prepared.contains(spell_id) {
            return Ok(());
        }

        match state.selections.prepared_spells.try_add(spell_id.clone()) {
            Ok(()) => Ok(()),
            Err(BoundedSpellSetError::MaxSizeReached) => Err(SpellbookError::CapacityReached),
            Err(BoundedSpellSetError::SpellAlreadyPresent) => Err(SpellbookError::AlreadyPresent),
            Err(_) => Err(SpellbookError::NotFound),
        }
    }

    pub fn add_spell(
        &mut self,
        spell_id: &SpellId,
        source: &SpellSource,
        resources: &ResourceMap,
    ) -> Result<(), SpellbookError> {
        match source {
            SpellSource::Class(class_and_subclass) => {
                if let Some(class) = ClassesRegistry::get(&class_and_subclass.class)
                    && let Some(spellcasting_rules) =
                        class.spellcasting_rules(&class_and_subclass.subclass)
                {
                    if SpellsRegistry::get(spell_id).unwrap().is_cantrip() {
                        self.try_choose_cantrip(class_and_subclass, spell_id)?;
                        return Ok(());
                    }

                    match spellcasting_rules.access_model {
                        SpellAccessModel::Learned => {
                            // A spell already in the Wizard's book is only prepared
                            let written = spellcasting_rules.has_spellbook()
                                && self.class_state(class_and_subclass).is_some_and(|s| {
                                    s.selections.learned_spells.contains(spell_id)
                                });
                            if !written {
                                self.try_learn_spell(class_and_subclass, spell_id, resources)?;
                            }
                        }
                        SpellAccessModel::EntireClassList => {
                            // No action needed; all spells on class list are known.
                        }
                    }

                    match spellcasting_rules.readiness_model {
                        CastingReadinessModel::Prepared => {
                            // TODO: Not sure if it's correct to (potentially) error here?
                            self.try_prepare_spell(class_and_subclass, spell_id, resources)?;
                        }
                        CastingReadinessModel::Known => {
                            // No action needed; all known spells are castable.
                        }
                    }
                }
            }

            SpellSource::Granted { source, level } => {
                // TODO: Is this all we need here?
                self.granted
                    .entry(source.clone())
                    .or_default()
                    .spells
                    .insert(spell_id.clone(), *level);
            }
        }

        Ok(())
    }

    pub fn unprepare_spell(
        &mut self,
        class_and_subclass: &ClassAndSubclass,
        spell_id: &SpellId,
    ) -> Result<(), SpellbookError> {
        let state = self
            .class_states
            .get_mut(class_and_subclass)
            .ok_or(SpellbookError::ClassNotFound)?;
        if let Some(class) = ClassesRegistry::get(&class_and_subclass.class)
            && let Some(spellcasting_rules) = class.spellcasting_rules(&class_and_subclass.subclass)
            && spellcasting_rules.readiness_model != CastingReadinessModel::Prepared
        {
            return Err(SpellbookError::CannotPrepareForThisClass);
        }
        if state.selections.always_prepared.contains(spell_id) {
            // Always-prepared isn't removed here
            return Ok(());
        }
        match state.selections.prepared_spells.remove(spell_id) {
            Ok(()) => Ok(()),
            Err(BoundedSpellSetError::SpellNotFound) => Err(SpellbookError::NotFound),
            _ => Err(SpellbookError::NotFound),
        }
    }

    pub fn remove_spell(
        &mut self,
        spell_id: &SpellId,
        source: &SpellSource,
    ) -> Result<(), SpellbookError> {
        match source {
            SpellSource::Class(class_and_subclass) => {
                let state = self
                    .class_states
                    .get_mut(class_and_subclass)
                    .ok_or(SpellbookError::ClassNotFound)?;

                if state.selections.cantrips.contains(spell_id) {
                    match state.selections.cantrips.remove(spell_id) {
                        Ok(()) => return Ok(()),
                        Err(BoundedSpellSetError::SpellNotFound) => {
                            return Err(SpellbookError::NotFound);
                        }
                        _ => return Err(SpellbookError::NotFound),
                    }
                }

                if state.selections.learned_spells.contains(spell_id) {
                    match state.selections.learned_spells.remove(spell_id) {
                        Ok(()) => return Ok(()),
                        Err(BoundedSpellSetError::SpellNotFound) => {
                            return Err(SpellbookError::NotFound);
                        }
                        _ => return Err(SpellbookError::NotFound),
                    }
                }

                if state.selections.prepared_spells.contains(spell_id) {
                    match state.selections.prepared_spells.remove(spell_id) {
                        Ok(()) => return Ok(()),
                        Err(BoundedSpellSetError::SpellNotFound) => {
                            return Err(SpellbookError::NotFound);
                        }
                        _ => return Err(SpellbookError::NotFound),
                    }
                }

                Ok(())
            }

            SpellSource::Granted { source, level: _ } => {
                if let Some(granted_set) = self.granted.get_mut(source) {
                    if granted_set.spells.remove(spell_id).is_some() {
                        return Ok(());
                    } else {
                        return Err(SpellbookError::NotFound);
                    }
                }
                Err(SpellbookError::NotFound)
            }
        }
    }

    /// Global list of castable spells across:
    /// - all class states
    /// - granted sources (items/feats)
    /// - the stat block of a monster
    pub fn all_castable_spells(&self, resources: &ResourceMap) -> HashSet<(SpellId, SpellSource)> {
        let mut castable = HashSet::new();

        // Granted cantrips/spells
        for (source, granted_set) in self.granted.iter() {
            for (spell_id, level) in granted_set.spells.iter() {
                castable.insert((
                    spell_id.clone(),
                    SpellSource::Granted {
                        source: source.clone(),
                        level: *level,
                    },
                ));
            }
        }

        for spell in self.stat_block.iter().flat_map(|block| &block.spells) {
            castable.insert((
                spell.id.clone(),
                SpellSource::Granted {
                    source: GrantedSpellSource::StatBlock,
                    level: spell.cast_level(),
                },
            ));
        }

        // Per-class castables
        for (class_and_subclass, _state) in self.class_states.iter() {
            if let Ok(class_castable) =
                self.castable_spells_for_class(class_and_subclass, resources)
            {
                for spell_id in class_castable.iter() {
                    castable.insert((
                        spell_id.clone(),
                        SpellSource::Class(class_and_subclass.clone()),
                    ));
                }
            }
        }

        castable
    }

    /// The Rituals a class that casts them unprepared (the Wizard's Ritual Adept) has learned
    /// and not prepared: the castable ones already get their Ritual casting
    fn unprepared_rituals(
        &self,
        resources: &ResourceMap,
        castable: &HashSet<(SpellId, SpellSource)>,
    ) -> Vec<(SpellId, SpellSource)> {
        let mut rituals = Vec::new();
        for class_and_subclass in self.class_states.keys() {
            let unprepared = ClassesRegistry::get(&class_and_subclass.class)
                .and_then(|class| {
                    class
                        .spellcasting_rules(&class_and_subclass.subclass)
                        .map(|rules| rules.rituals_unprepared)
                })
                .unwrap_or(false);
            if !unprepared {
                continue;
            }
            let Ok(known) = self.known_spells_for_class(class_and_subclass, resources) else {
                continue;
            };
            let source = SpellSource::Class(class_and_subclass.clone());
            for spell_id in known {
                let is_ritual =
                    SpellsRegistry::get(&spell_id).is_some_and(|spell| spell.is_ritual());
                if is_ritual && !castable.contains(&(spell_id.clone(), source.clone())) {
                    rituals.push((spell_id, source.clone()));
                }
            }
        }
        rituals.sort_by_key(|(spell_id, _)| spell_id.to_string());
        rituals
    }

    /// The spell slots of every class that casts, e.g. a Warlock's Pact Magic
    fn spellcasting_resources(&self) -> BTreeSet<ResourceId> {
        self.class_states
            .keys()
            .filter_map(|class_and_subclass| {
                ClassesRegistry::get(&class_and_subclass.class)?
                    .spellcasting_rules(&class_and_subclass.subclass)
                    .map(|rules| rules.spellcasting_resource.clone())
            })
            .collect()
    }

    /// The highest level of spell the creature can normally cast: the highest
    /// level of its classes' spell slots, 0 with none
    pub fn highest_slot_level(&self, resources: &ResourceMap) -> u8 {
        self.spellcasting_resources()
            .iter()
            .map(|resource| Self::max_spell_level(resource, resources))
            .max()
            .unwrap_or(0)
    }

    pub fn max_spell_level(spellcasting_resource: &ResourceId, resources: &ResourceMap) -> u8 {
        resources
            .get(spellcasting_resource)
            .and_then(|budget| match budget {
                ResourceBudgetKind::Tiered(tiers) => tiers.keys().cloned().max(),
                _ => None,
            })
            .unwrap_or(0)
    }

    pub fn concentration_tracker(&self) -> &ConcentrationTracker {
        &self.concentration
    }

    pub fn concentration_tracker_mut(&mut self) -> &mut ConcentrationTracker {
        &mut self.concentration
    }

    pub fn spellcasting_ability(
        &self,
        world: &World,
        entity: Entity,
        source: &SpellSource,
    ) -> Ability {
        match source {
            SpellSource::Class(class_and_subclass) => {
                if let Some(class) = ClassesRegistry::get(&class_and_subclass.class)
                    && let Some(spellcasting_rules) =
                        class.spellcasting_rules(&class_and_subclass.subclass)
                {
                    spellcasting_rules.spellcasting_ability
                } else {
                    panic!(
                        "Class {:?} does not have spellcasting capabilities",
                        class_and_subclass
                    );
                }
            }
            SpellSource::Granted { .. } => self
                .casting_ability(world, entity, source)
                .unwrap_or_else(|| {
                    // Use the highest spellcasting ability
                    systems::helpers::get_component::<AbilityScoreMap>(world, entity)
                        .get_max_score(SPELL_CASTING_ABILITIES)
                        .0
                }),
        }
    }

    /// The ability a spell from `source` is cast with, if any: a class's own; for
    /// a spell cast from an item, the user's best casting class's, and none
    /// without one (+0, rule Cs1 of `systems::item_spells`); for a monster's, the one
    /// its stat block names; for another granted spell, the highest spellcasting ability
    pub fn casting_ability(
        &self,
        world: &World,
        entity: Entity,
        source: &SpellSource,
    ) -> Option<Ability> {
        match source {
            SpellSource::Granted {
                source: GrantedSpellSource::Item(_),
                ..
            } => systems::item_spells::casting_ability(world, entity),
            SpellSource::Granted {
                source: GrantedSpellSource::Feat(feat),
                ..
            } if let Some(ability) =
                FeatsRegistry::get(feat).and_then(|feat| feat.spellcasting_ability()) =>
            {
                Some(ability)
            }
            SpellSource::Granted {
                source: GrantedSpellSource::StatBlock,
                ..
            } if let Some(block) = &self.stat_block => Some(block.ability),
            // A step of a spell the creature knows (the flame Produce Flame lets it hurl)
            SpellSource::Granted {
                source: GrantedSpellSource::Effect(effect),
                ..
            } if let Some(ability) =
                systems::spells::effect_spell_ability(world, entity, effect) =>
            {
                Some(ability)
            }
            SpellSource::Granted { .. } => Some(
                systems::helpers::get_component::<AbilityScoreMap>(world, entity)
                    .get_max_score(SPELL_CASTING_ABILITIES)
                    .0,
            ),
            SpellSource::Class(_) => Some(self.spellcasting_ability(world, entity, source)),
        }
    }

    pub fn saving_throw_modifiers_mut(&mut self) -> &mut ModifierMap {
        &mut self.saving_throw
    }

    pub fn attack_roll_template(&self) -> &D20Check {
        &self.attack_roll
    }

    pub fn attack_roll_template_mut(&mut self) -> &mut D20Check {
        &mut self.attack_roll
    }
}

impl Spellbook {
    /// A spell attack that no spell of the creature's makes, with the highest of its
    /// Intelligence, Wisdom and Charisma (the A5E Friendly Joybuzzer's shock)
    pub fn mental_attack_roll(&self, world: &World, entity: Entity) -> (AttackSource, D20Check) {
        let scores = systems::helpers::get_component::<AbilityScoreMap>(world, entity);
        let (ability, _) = scores.get_max_score(SPELL_CASTING_ABILITIES);
        let mut attack_roll = self.attack_roll.clone();
        attack_roll.add_modifier(
            ModifierSource::Ability(ability),
            scores.ability_modifier(&ability).total(),
        );
        (AttackSource::Spell, attack_roll)
    }

    /// An attack with the bonus its source states ("+5 to hit"), in place of the creature's
    /// ability and Proficiency Bonus
    pub fn stated_attack_roll(
        &self,
        source: ModifierSource,
        bonus: i32,
    ) -> (AttackSource, D20Check) {
        let mut attack_roll = self.attack_roll.clone();
        attack_roll.clear_proficiency_from(&ModifierSource::Base);
        attack_roll.add_modifier(source, bonus);
        (AttackSource::Spell, attack_roll)
    }
}

impl AttackRollProvider for Spellbook {
    fn attack_roll(
        &self,
        world: &World,
        entity: Entity,
        target: Entity,
        context: &ActionContext,
    ) -> (AttackSource, D20Check) {
        let spell_context = context
            .spell
            .as_ref()
            .expect("Action context must contain spell metadata");

        // An item that states its attack bonus gives it in place of the caster's
        if let Some((item, entry)) = systems::item_spells::cast_of(context)
            && let Some(bonus) = entry.attack_bonus
        {
            return self.stated_attack_roll(ModifierSource::Item(item), bonus);
        }
        // A later step of a spell strikes as the spell was cast: from a scroll, with the scroll's
        // bonus (Spiritual Weapon)
        if let Some((caster, spell)) =
            systems::spells::cast_behind(world, entity, &spell_context.source)
        {
            let cast = ActionContext {
                spell: Some(spell),
                ..ActionContext::empty()
            };
            return systems::helpers::get_component::<Spellbook>(world, caster)
                .attack_roll(world, caster, target, &cast);
        }
        let mut attack_roll = self.attack_roll.clone();

        if let Some(spellcasting_ability) =
            self.casting_ability(world, entity, &spell_context.source)
        {
            let spellcasting_modifier =
                systems::helpers::get_component::<AbilityScoreMap>(world, entity)
                    .ability_modifier(&spellcasting_ability)
                    .total();
            attack_roll.add_modifier(
                ModifierSource::Ability(spellcasting_ability),
                spellcasting_modifier,
            );
        }
        (AttackSource::Spell, attack_roll)
    }
}

impl SavingThrowProvider for Spellbook {
    fn saving_throw(
        &self,
        world: &World,
        entity: Entity,
        context: &ActionContext,
        kind: SavingThrowKind,
    ) -> D20CheckDC {
        // An item that states its save DC ("save DC 13") gives it as it is
        if let Some((item, entry)) = systems::item_spells::cast_of(context)
            && let Some(dc) = entry.save_dc
        {
            return D20CheckDC::SavingThrow {
                saving_throw: kind,
                dc: ModifierMap::from(ModifierSource::Item(item), dc).evaluate(),
            };
        }
        let source = &context
            .spell
            .as_ref()
            .expect("Action context must contain spell metadata")
            .source;
        // A step of a spell another creature cast on this one (the breath of Dragon's
        // Breath) is saved against with the caster's own DC
        if let Some((caster, spell)) = systems::spells::cast_behind(world, entity, source) {
            let cast = ActionContext {
                spell: Some(spell),
                ..ActionContext::empty()
            };
            return systems::helpers::get_component::<Spellbook>(world, caster)
                .saving_throw(world, caster, &cast, kind);
        }
        self.saving_throw_for_source(world, entity, source, kind)
    }
}

impl Spellbook {
    /// The spell save DC of a class's Spellcasting feature, for class features that use it
    /// outside a spell, e.g. the Cleric's Channel Divinity.
    pub fn class_saving_throw(
        &self,
        world: &World,
        entity: Entity,
        class: &ClassId,
        kind: SavingThrowKind,
    ) -> D20CheckDC {
        let source = SpellSource::Class(ClassAndSubclass {
            class: class.clone(),
            subclass: None,
        });
        self.saving_throw_for_source(world, entity, &source, kind)
    }

    fn saving_throw_for_source(
        &self,
        world: &World,
        entity: Entity,
        source: &SpellSource,
        kind: SavingThrowKind,
    ) -> D20CheckDC {
        let proficiency_bonus = systems::helpers::level(world, entity)
            .unwrap()
            .proficiency_bonus();

        let mut spell_save_dc = self.saving_throw.clone();
        if let Some(spellcasting_ability) = self.casting_ability(world, entity, source) {
            let spellcasting_modifier =
                systems::helpers::get_component::<AbilityScoreMap>(world, entity)
                    .ability_modifier(&spellcasting_ability)
                    .total();
            spell_save_dc.add_modifier(
                ModifierSource::Ability(spellcasting_ability),
                spellcasting_modifier,
            );
        }
        // TODO: Not sure if Proficiency is the correct modifier source here, since I don't think
        // you can have e.g. Expertise in spell save DCs.
        spell_save_dc.add_modifier(
            ModifierSource::Proficiency(ProficiencyLevel::Proficient),
            proficiency_bonus as i32,
        );

        D20CheckDC::SavingThrow {
            saving_throw: kind,
            dc: spell_save_dc.evaluate(),
        }
    }
}

/// Adds a cast of `spell` for each slot level of `spellcasting_resource` that can hold it
/// A Ritual takes ten minutes more than its casting time, which a fight has no
/// room for
fn in_a_fight(world: &World, entity: Entity) -> bool {
    world
        .get::<&crate::systems::combat::CombatState>(entity)
        .is_ok_and(|state| state.is_in_combat())
}

fn add_slot_casts(
    actions: &mut ActionMap,
    spell: &Spell,
    source: &SpellSource,
    spellcasting_resource: &ResourceId,
    resources: &ResourceMap,
) {
    let Some(ResourceBudgetKind::Tiered(tiers)) = resources.get(spellcasting_resource) else {
        return;
    };
    let min_spell_level = max(tiers.keys().copied().min().unwrap_or(0), spell.base_level());
    let max_spell_level = tiers.keys().copied().max().unwrap_or(0);

    for cast_level in min_spell_level..=max_spell_level {
        let context = ActionContext::spell(spell.id().clone(), source.clone(), cast_level);

        let mut resource_cost: ResourceAmountMap = spell.action().resource_cost().clone();
        resource_cost.insert(
            spellcasting_resource.clone(),
            ResourceAmount::Tiered {
                tier: cast_level,
                amount: 1,
            },
        );

        systems::actions::add_action_to_map(actions, spell.action().id(), &context, &resource_cost);
    }
}

/// The castable spells in the same order every time, a grant's cast before a class's: a caster
/// who has both picks a cast by its place in the list, so the place must hold still
fn in_order(castable: &HashSet<(SpellId, SpellSource)>) -> Vec<&(SpellId, SpellSource)> {
    let mut castable: Vec<_> = castable.iter().collect();
    castable.sort_by_cached_key(|(spell_id, source)| {
        let of_a_class = matches!(source, SpellSource::Class(_));
        (spell_id.to_string(), of_a_class, format!("{source:?}"))
    });
    castable
}

/// The contexts of a spell cast at one level with no slot: a cantrip, or a spell whose
/// action fixes its own. `None` for a spell cast with a slot or as a granted one
fn contexts_without_slots(
    world: &World,
    entity: Entity,
    spell: &Spell,
    source: &SpellSource,
) -> Option<Vec<ActionContext>> {
    let cast = || ActionContext::spell(spell.id().clone(), source.clone(), 0);
    let fixed = &spell.action().contexts;

    // A cantrip that makes a weapon attack is cast with each weapon in hand
    if spell.is_cantrip() && fixed.iter().any(|c| c.is_weapon_attack()) {
        return Some(systems::cantrips::casts_with_weapons(
            world,
            entity,
            spell.action(),
            &cast(),
        ));
    }
    // If the spell has a fixed context use that
    if !fixed.is_empty() {
        return Some(fixed.clone());
    }
    // Cantrips: single context, level 0.
    spell.is_cantrip().then(|| vec![cast()])
}

/// A spell whose stat block casts it as a Bonus Action costs one in place of its action
fn take_bonus_action(resource_cost: &mut ResourceAmountMap, entry: Option<&StatBlockSpell>) {
    if entry.is_some_and(|entry| entry.bonus_action) {
        let bonus_action = ResourceId::new("nat20_core", "resource.bonus_action");
        resource_cost.remove(&ResourceId::new("nat20_core", "resource.action"));
        resource_cost.insert(bonus_action, ResourceAmount::Flat(1));
    }
}

/// The cast of a spell a feat, an effect, a stat block or the like grants, at the granted
/// level and for the price the grant sets. `entry` is a stat block's own terms for it
fn add_granted_cast(
    actions: &mut ActionMap,
    spell: &Spell,
    source: &SpellSource,
    granted_source: &GrantedSpellSource,
    level: u8,
    entry: Option<&StatBlockSpell>,
) {
    let spell_id = spell.id();
    let context = ActionContext::spell(spell_id.clone(), source.clone(), level);

    let mut resource_cost = spell.action().resource_cost().clone();
    if let GrantedSpellSource::Feat(feat_id) = granted_source
        && let Some(cost) =
            FeatsRegistry::get(feat_id).and_then(|feat| feat.granted_spell_cost(level))
    {
        add_granted_spell_cost(&mut resource_cost, cost);
    }
    let uses = match granted_source {
        GrantedSpellSource::Effect(effect_id) => granted_spell_uses(effect_id, spell_id),
        GrantedSpellSource::StatBlock => entry
            .and_then(|entry| entry.uses.as_ref())
            .map(|uses| uses.resource.clone()),
        _ => None,
    };
    take_bonus_action(&mut resource_cost, entry);
    if let Some(uses) = uses {
        let mut cost = ResourceAmountMap::new();
        cost.insert(uses, ResourceAmount::Flat(1));
        add_granted_spell_cost(&mut resource_cost, &cost);
    }

    // A levelled spell some feats grant has no cast without a slot (the
    // Book of Shadows' Rituals)
    let only_with_slots = level > 0
        && matches!(
            granted_source,
            GrantedSpellSource::Feat(feat_id) if FeatsRegistry::get(feat_id)
                .is_some_and(|feat| feat.granted_spells_only_with_slots())
        );

    // Added beside, not over, the class's contexts for the same spell
    if !only_with_slots {
        systems::actions::add_action_to_map(actions, spell.action().id(), &context, &resource_cost);
    }
}

impl Spellbook {
    /// Ritual Adept: a learned Ritual the class lets her cast unprepared, out of a fight
    fn add_unprepared_rituals(
        &self,
        world: &World,
        entity: Entity,
        resources: &ResourceMap,
        castable: &HashSet<(SpellId, SpellSource)>,
        actions: &mut ActionMap,
    ) {
        if !in_a_fight(world, entity) {
            for (spell_id, source) in self.unprepared_rituals(resources, castable) {
                let spell = SpellsRegistry::get(&spell_id)
                    .unwrap_or_else(|| panic!("Missing spell in registry: {}", spell_id));
                systems::actions::add_action_to_map(
                    actions,
                    spell.action().id(),
                    &ActionContext::ritual(spell_id.clone(), source, spell.base_level()),
                    spell.action().resource_cost(),
                );
            }
        }
    }
}

impl ActionProvider for Spellbook {
    fn actions(&self, world: &World, entity: Entity) -> ActionMap {
        let mut actions = ActionMap::new();

        // 1) Build a set of all castable spells (class + granted).
        let resources = systems::helpers::get_component::<ResourceMap>(world, entity);
        let castable_spell_ids = self.all_castable_spells(&resources);

        self.add_unprepared_rituals(world, entity, &resources, &castable_spell_ids, &mut actions);

        // 2) Emit actions for each spell.
        for (spell_id, source) in in_order(&castable_spell_ids) {
            let spell = SpellsRegistry::get(spell_id)
                .unwrap_or_else(|| panic!("Missing spell in registry: {}", spell_id));

            if let Some(contexts) = contexts_without_slots(world, entity, spell, source) {
                let mut resource_cost = spell.action().resource_cost().clone();
                take_bonus_action(&mut resource_cost, self.stat_block_entry(spell_id, source));
                for context in &contexts {
                    systems::actions::add_action_to_map(
                        &mut actions,
                        spell.action().id(),
                        context,
                        &resource_cost,
                    );
                }
                continue;
            }

            // "If a spell has the Ritual tag, you can cast it as a Ritual" when it
            // is ready: out of a fight, at its own level, with no slot or use
            // A stat block states how often its spells are cast, and prepares none
            let prepared = !matches!(
                source,
                SpellSource::Granted {
                    source: GrantedSpellSource::StatBlock,
                    ..
                }
            );
            if spell.is_ritual() && prepared && !in_a_fight(world, entity) {
                systems::actions::add_action_to_map(
                    &mut actions,
                    spell.action().id(),
                    &ActionContext::ritual(spell_id.clone(), source.clone(), spell.base_level()),
                    spell.action().resource_cost(),
                );
            }

            match source {
                SpellSource::Granted {
                    source: granted_source,
                    level,
                } => {
                    add_granted_cast(
                        &mut actions,
                        spell,
                        source,
                        granted_source,
                        *level,
                        self.stat_block_entry(spell_id, source),
                    );

                    // "You can also cast the spell using any spell slots you have":
                    // a class that readies the same spell already offers those casts
                    let cast_by_a_class = castable_spell_ids.iter().any(|(id, source)| {
                        id == spell_id && matches!(source, SpellSource::Class(_))
                    });
                    let slots_of_the_feat = matches!(
                        granted_source,
                        GrantedSpellSource::Feat(feat_id) if FeatsRegistry::get(feat_id)
                            .is_some_and(|feat| feat.granted_spells_use_slots())
                    );
                    if slots_of_the_feat && !cast_by_a_class {
                        for slot in self.spellcasting_resources() {
                            add_slot_casts(&mut actions, spell, source, &slot, &resources);
                        }
                    }
                }

                SpellSource::Class(class_and_subclass) => {
                    let class = ClassesRegistry::get(&class_and_subclass.class).unwrap();
                    let spellcasting_rules = class
                        .spellcasting_rules(&class_and_subclass.subclass)
                        .unwrap();
                    add_slot_casts(
                        &mut actions,
                        spell,
                        source,
                        &spellcasting_rules.spellcasting_resource,
                        &resources,
                    );
                }
            }
        }

        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feats_granted_spell_cost_adds_to_the_spells_own() {
        let action: ResourceId = "nat20_core::resource.action".parse().unwrap();
        let free_cast: ResourceId = "nat20_core::resource.feat.magic_initiate.cleric"
            .parse()
            .unwrap();
        let mut cost = ResourceAmountMap::from_iter([(action.clone(), ResourceAmount::Flat(1))]);
        let extra = ResourceAmountMap::from_iter([
            (action.clone(), ResourceAmount::Flat(1)),
            (free_cast.clone(), ResourceAmount::Flat(1)),
        ]);

        add_granted_spell_cost(&mut cost, &extra);

        assert_eq!(cost.get(&action), Some(&ResourceAmount::Flat(2)));
        assert_eq!(cost.get(&free_cast), Some(&ResourceAmount::Flat(1)));
    }
}
