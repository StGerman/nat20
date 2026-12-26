use std::{cmp::max, collections::HashMap, hash::Hash};

use hecs::Entity;
use indexmap::IndexMap;
use rand::RngExt;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::{Display, EnumDiscriminants, IntoEnumIterator};

use crate::{
    components::{
        ability::Ability,
        damage::AttackSource,
        dice::DiceSet,
        id::{ActionId, EffectId, EntityIdentifier},
        items::equipment::armor::ArmorClass,
        modifier::{
            FlatModifiable, FlatModifierMap, KeyedModifiable, Modifiable, ModifierKind,
            ModifierMap, ModifierResult, ModifierSource,
        },
        proficiency::Proficiency,
        range::Range,
        rng,
        saving_throw::SavingThrowKind,
        skill::Skill,
    },
    engine::engine_state::EngineState,
    systems::{self},
};

/// Trait describing rolls that can have advantage or disadvantage, currently only
/// relevant for D20Check and D20CheckResult, but could be expanded to other roll
/// types in the future?
/// Mostly a convenience trait to avoid duplication in the Lua API, though worth
/// noting that there's a difference applying it to a D20Check vs a D20CheckResult.
/// For the check itself it will affect the next roll, while for the result it will
/// have to take into account the previous roll and potentially reroll if the advantage
/// state changes.
pub trait AdvantageAware {
    fn add_advantage(&mut self, kind: AdvantageType, source: ModifierSource);
    fn remove_advantage(&mut self, source: &ModifierSource);
    fn get_advantage(&self, source: &ModifierSource) -> Option<&AdvantageType>;
    fn roll_mode(&self) -> RollMode;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RollMode {
    Normal,
    Advantage,
    Disadvantage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdvantageType {
    Advantage,
    Disadvantage,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdvantageTracker {
    sources: IndexMap<ModifierSource, AdvantageType>,
    /// Set when the roll deliberately gives up Advantage (e.g. Brutal Strike).
    /// The entries stay in the list so the breakdown can still show what was given up.
    /// TODO: Think of a nicer way to do this
    forgone: Option<ModifierSource>,
}

impl AdvantageTracker {
    pub fn new() -> Self {
        Self {
            sources: IndexMap::new(),
            forgone: None,
        }
    }

    pub fn add(&mut self, kind: AdvantageType, source: ModifierSource) {
        self.sources.insert(source, kind);
    }

    pub fn remove(&mut self, source: &ModifierSource) {
        self.sources.shift_remove(source);
    }

    /// Give up any Advantage on this roll (e.g. "Brutal Strike: you can forgo any
    /// Advantage on one attack roll"). Entries are kept rather than removed to
    /// make it independent of the order the hooks are run in
    pub fn forgo_advantage(&mut self, source: ModifierSource) {
        self.forgone = Some(source);
    }

    pub fn forgone(&self) -> Option<&ModifierSource> {
        self.forgone.as_ref()
    }

    pub fn roll_mode(&self) -> RollMode {
        // Advantage and Disadvantage cancel however many sources each has
        // (SRD 5.2.1, D20 Tests > Advantage/Disadvantage).
        let advantage = self.forgone.is_none()
            && self
                .sources
                .values()
                .any(|advantage| *advantage == AdvantageType::Advantage);
        let disadvantage = self
            .sources
            .values()
            .any(|advantage| *advantage == AdvantageType::Disadvantage);
        match (advantage, disadvantage) {
            (true, false) => RollMode::Advantage,
            (false, true) => RollMode::Disadvantage,
            _ => RollMode::Normal,
        }
    }

    pub fn summary(&self) -> &IndexMap<ModifierSource, AdvantageType> {
        &self.sources
    }
}

pub const D20_CRITICAL_SUCCESS: u8 = 20;
pub const D20_CRITICAL_FAILURE: u8 = 1;
pub const D20_MIN_CRIT_THRESHOLD: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum D20CheckOutcome {
    Success,
    Failure,
    CriticalSuccess,
    CriticalFailure,
}

impl D20CheckOutcome {
    pub fn is_success(&self) -> bool {
        match self {
            D20CheckOutcome::Success | D20CheckOutcome::CriticalSuccess => true,
            D20CheckOutcome::Failure | D20CheckOutcome::CriticalFailure => false,
        }
    }
}

// TODO: Why do we call it SavingTHROW and AttackROLL, but not SkillCHECK?
#[derive(Debug, Clone, PartialEq, Eq, EnumDiscriminants, Serialize, Deserialize)]
#[strum_discriminants(
    name(D20CheckKindTag),
    derive(Hash, Serialize, Deserialize, JsonSchema),
    serde(rename_all = "snake_case")
)]
#[serde(rename_all = "snake_case")]
pub enum D20CheckKind {
    SavingThrow(SavingThrowKind),
    Skill(Skill),
    AttackRoll(AttackSource),
    /// An ability check with no skill (SRD 5.2.1, Rules Glossary, Ability Check):
    /// a Spell Scroll's reading check (`systems::d20::ability_check`)
    Ability(Ability),
}

impl D20CheckKind {
    pub fn ability(&self) -> Option<Ability> {
        match self {
            D20CheckKind::SavingThrow(kind) => kind.ability(),
            D20CheckKind::Skill(skill) => Some(skill.ability()),
            D20CheckKind::AttackRoll(_) => None,
            D20CheckKind::Ability(ability) => Some(*ability),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct D20Check {
    kind: D20CheckKind,
    action: Option<ActionId>,
    ability: Option<Ability>,
    modifiers: ModifierMap,
    proficiency: Option<Proficiency>,
    /// Proficiencies effects grant on top of `proficiency` (e.g. Alert's in
    /// Initiative); the best of them all applies, and each leaves with its source
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    granted_proficiencies: Vec<Proficiency>,
    advantage_tracker: AdvantageTracker,
    forced_outcome: Option<(ModifierSource, D20CheckOutcome)>,
    crit_threshold_reduction: FlatModifierMap,
    /// The creature an attack roll is made against, so the attacker's hooks can see it
    target: Option<Entity>,
    /// For a saving throw, the effects a failure lays (or the one a repeat save
    /// would end), so a trait that guards against a condition can tell
    /// (Antitoxin, Dwarven Resilience: "saving throws to avoid or end the
    /// Poisoned condition")
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    guards: Vec<EffectId>,
    /// What makes a Critical Hit on this check a normal hit (Adamantine Armor):
    /// a natural 20 or a forced Critical Hit then hits with no extra dice
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    no_critical: Vec<ModifierSource>,
    /// What makes an attack roll that hits a Critical Hit, without making it hit
    /// (Unconscious: "Any attack roll that hits you is a Critical Hit if the
    /// attacker is within 5 feet of you")
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    critical_on_hit: Vec<ModifierSource>,
}

impl D20Check {
    pub fn new(kind: D20CheckKind, proficiency: Option<Proficiency>) -> Self {
        Self {
            kind,
            action: None,
            ability: None,
            modifiers: ModifierMap::default(),
            proficiency,
            granted_proficiencies: Vec::new(),
            advantage_tracker: AdvantageTracker::new(),
            forced_outcome: None,
            crit_threshold_reduction: FlatModifierMap::default(),
            target: None,
            guards: Vec::new(),
            no_critical: Vec::new(),
            critical_on_hit: Vec::new(),
        }
    }

    pub fn kind(&self) -> &D20CheckKind {
        &self.kind
    }

    pub fn action(&self) -> Option<&ActionId> {
        self.action.as_ref()
    }

    pub fn set_action(&mut self, action: ActionId) {
        self.action = Some(action);
    }

    pub fn target(&self) -> Option<Entity> {
        self.target
    }

    /// The effects this saving throw guards against
    pub fn guards(&self) -> &[EffectId] {
        &self.guards
    }

    pub fn add_guards(&mut self, guards: impl IntoIterator<Item = EffectId>) {
        for guard in guards {
            if !self.guards.contains(&guard) {
                self.guards.push(guard);
            }
        }
    }

    pub fn set_target(&mut self, target: Entity) {
        self.target = Some(target);
    }

    pub fn ability(&self) -> Option<Ability> {
        if let Some(ability) = self.ability {
            return Some(ability);
        }
        self.kind.ability()
    }

    pub fn set_ability(&mut self, ability: Option<Ability>) {
        self.ability = ability;
    }

    pub fn crit_threshold(&self) -> u8 {
        let reduction = self.crit_threshold_reduction.total().max(0) as u8;
        D20_CRITICAL_SUCCESS
            .saturating_sub(reduction)
            .max(D20_MIN_CRIT_THRESHOLD)
    }

    pub fn add_crit_threshold_reduction(&mut self, source: ModifierSource, reduction: u8) {
        self.crit_threshold_reduction
            .add_modifier(source, reduction as i32);
    }

    pub fn remove_crit_threshold_reduction(&mut self, source: &ModifierSource) {
        self.crit_threshold_reduction.remove_modifier(source);
    }

    pub fn crit_threshold_reduction(&self) -> &FlatModifierMap {
        &self.crit_threshold_reduction
    }

    pub fn crit_threshold_reduction_mut(&mut self) -> &mut FlatModifierMap {
        &mut self.crit_threshold_reduction
    }

    pub fn advantage_tracker(&self) -> &AdvantageTracker {
        &self.advantage_tracker
    }

    pub fn advantage_tracker_mut(&mut self) -> &mut AdvantageTracker {
        &mut self.advantage_tracker
    }

    pub fn forgo_advantage(&mut self, source: ModifierSource) {
        self.advantage_tracker.forgo_advantage(source);
    }

    pub fn set_forced_outcome(&mut self, source: ModifierSource, outcome: D20CheckOutcome) {
        self.forced_outcome = Some((source, outcome));
    }

    pub fn clear_forced_outcome(&mut self) {
        self.forced_outcome = None;
    }

    /// A Critical Hit on this check becomes a normal hit while `source` holds
    pub fn add_no_critical(&mut self, source: ModifierSource) {
        if !self.no_critical.contains(&source) {
            self.no_critical.push(source);
        }
    }

    pub fn remove_no_critical(&mut self, source: &ModifierSource) {
        self.no_critical.retain(|held| held != source);
    }

    pub fn no_critical(&self) -> &[ModifierSource] {
        &self.no_critical
    }

    pub fn add_critical_on_hit(&mut self, source: ModifierSource) {
        if !self.critical_on_hit.contains(&source) {
            self.critical_on_hit.push(source);
        }
    }

    pub fn remove_critical_on_hit(&mut self, source: &ModifierSource) {
        self.critical_on_hit.retain(|held| held != source);
    }

    /// What makes a hit with this attack roll a Critical Hit, if anything does
    pub fn critical_on_hit(&self) -> &[ModifierSource] {
        &self.critical_on_hit
    }

    pub fn forced_outcome(&self) -> Option<&(ModifierSource, D20CheckOutcome)> {
        self.forced_outcome.as_ref()
    }

    /// The best proficiency the check has, its own or one an effect grants
    pub fn proficiency(&self) -> Option<&Proficiency> {
        self.proficiency
            .iter()
            .chain(self.granted_proficiencies.iter())
            .max_by(|a, b| a.level().multiplier().total_cmp(&b.level().multiplier()))
    }

    pub fn set_proficiency(&mut self, proficiency: Proficiency) {
        self.proficiency = Some(proficiency);
    }

    /// Adds a proficiency from `proficiency.source()`, replacing an earlier one
    /// from the same source; the check uses the best it has
    pub fn add_granted_proficiency(&mut self, proficiency: Proficiency) {
        self.granted_proficiencies
            .retain(|granted| granted.source() != proficiency.source());
        self.granted_proficiencies.push(proficiency);
    }

    /// Removes the proficiency `source` granted, leaving any other
    pub fn clear_proficiency_from(&mut self, source: &ModifierSource) {
        self.granted_proficiencies
            .retain(|granted| granted.source() != source);
        if self
            .proficiency
            .as_ref()
            .is_some_and(|proficiency| proficiency.source() == source)
        {
            self.proficiency = None;
        }
    }

    pub fn roll(&self) -> D20CheckResult {
        let check: D20Check = self.clone();

        let mut rng = rng::rng();
        let roll_mode = self.advantage_tracker.roll_mode();
        let rolls = match roll_mode {
            RollMode::Normal => vec![rng.random_range(1..=20) as u8],
            _ => vec![
                rng.random_range(1..=20) as u8,
                rng.random_range(1..=20) as u8,
            ],
        };

        let selected_roll = match roll_mode {
            RollMode::Normal => rolls[0],
            RollMode::Advantage => *rolls.iter().max().unwrap(),
            RollMode::Disadvantage => *rolls.iter().min().unwrap(),
        };

        let modifier_result = check.modifiers.evaluate();
        let crit_threshold = self.crit_threshold();

        let outcome = self.determine_outcome(selected_roll, crit_threshold);

        D20CheckResult {
            check,
            rolls,
            rerolled: Vec::new(),
            raised_from: None,
            selected_roll,
            diverted: None,
            not_diverted: None,
            outcome,
            crit_threshold,
            modifier_result,
        }
    }

    fn determine_outcome(&self, selected_roll: u8, crit_threshold: u8) -> Option<D20CheckOutcome> {
        let outcome = self.determine_raw_outcome(selected_roll, crit_threshold);
        if outcome == Some(D20CheckOutcome::CriticalSuccess) && !self.no_critical.is_empty() {
            Some(D20CheckOutcome::Success)
        } else {
            outcome
        }
    }

    fn determine_raw_outcome(
        &self,
        selected_roll: u8,
        crit_threshold: u8,
    ) -> Option<D20CheckOutcome> {
        if let Some((_, forced_outcome)) = &self.forced_outcome {
            Some(*forced_outcome)
        } else if !self.natural_roll_decides() {
            None
        } else if selected_roll >= crit_threshold {
            Some(D20CheckOutcome::CriticalSuccess)
        } else if selected_roll == D20_CRITICAL_FAILURE {
            Some(D20CheckOutcome::CriticalFailure)
        } else {
            None
        }
    }

    /// Only attack rolls and Death Saving Throws care about a natural 20 or 1. Ability
    /// checks and other saving throws just compare the total against the DC
    fn natural_roll_decides(&self) -> bool {
        matches!(
            self.kind,
            D20CheckKind::AttackRoll(_) | D20CheckKind::SavingThrow(SavingThrowKind::Death)
        )
    }

    pub fn apply_pre_roll_hooks(&mut self, engine_state: &EngineState, entity: Entity) {
        let proficiency_bonus = systems::helpers::level(&engine_state.world, entity)
            .unwrap()
            .proficiency_bonus();

        if let Some(proficiency) = self.proficiency().cloned() {
            self.replace_modifier(
                ModifierSource::Proficiency(*proficiency.level()),
                proficiency.bonus(proficiency_bonus) as i32,
            );
        }

        systems::effects::effects(&engine_state.world, entity).pre_d20_check(
            engine_state,
            entity,
            self,
        );
    }

    pub fn roll_hooks(&self, engine_state: &EngineState, entity: Entity) -> D20CheckResult {
        let mut check = self.clone();
        check.apply_pre_roll_hooks(engine_state, entity);

        let mut result = check.roll();

        systems::effects::effects(&engine_state.world, entity).post_d20_check(
            engine_state,
            entity,
            &mut result,
        );

        result
    }

    pub fn roll_dc(
        &self,
        engine_state: &EngineState,
        entity: Entity,
        dc: &D20CheckDC,
    ) -> Result<D20CheckResult, D20Error> {
        if !self.matches_kind(&dc.kind()) {
            return Err(D20Error::KindMismatch {
                check_kind: self.kind.clone(),
                dc_kind: dc.kind().clone(),
            });
        }

        let mut result = self.roll_hooks(engine_state, entity);

        if result.outcome.is_none() {
            result.outcome = if result.total() >= dc.total() {
                Some(D20CheckOutcome::Success)
            } else {
                Some(D20CheckOutcome::Failure)
            };
        }

        Ok(result)
    }

    /// The check of `kind` that has only what this check and every one of
    /// `others` share: each modifier, Advantage or Disadvantage and forced outcome
    /// from the same source with the same value, and no proficiency. A plain
    /// ability check is what every check of the ability's skills shares
    /// (Poisoned's Disadvantage, a Stone of Good Luck's +1), and not what one
    /// skill has alone
    pub fn shared<'a>(
        &self,
        kind: D20CheckKind,
        others: impl IntoIterator<Item = &'a D20Check>,
    ) -> D20Check {
        let others: Vec<&D20Check> = others.into_iter().collect();
        let mut shared = D20Check::new(kind, None);
        shared.ability = self.ability;
        for (source, value) in self.modifiers.iter() {
            if others
                .iter()
                .all(|other| other.modifiers.get(source) == Some(value))
            {
                shared.modifiers.add_modifier(source.clone(), value.clone());
            }
        }
        for (source, advantage) in self.advantage_tracker.summary() {
            if others
                .iter()
                .all(|other| other.advantage_tracker.summary().get(source) == Some(advantage))
            {
                shared.advantage_tracker.add(*advantage, source.clone());
            }
        }
        if others
            .iter()
            .all(|other| other.forced_outcome == self.forced_outcome)
        {
            shared.forced_outcome = self.forced_outcome.clone();
        }
        shared
    }

    pub fn matches_kind(&self, other: &D20CheckKind) -> bool {
        match (&self.kind, other) {
            (D20CheckKind::SavingThrow(a), D20CheckKind::SavingThrow(b)) => a == b,
            (D20CheckKind::Skill(a), D20CheckKind::Skill(b)) => a == b,
            (D20CheckKind::AttackRoll(a), D20CheckKind::AttackRoll(b)) => a == b,
            (D20CheckKind::Ability(a), D20CheckKind::Ability(b)) => a == b,
            _ => false,
        }
    }

    /// Folds another check's persistent state (modifiers, advantage, crit
    /// threshold, forced outcome) into this one — used to combine a stored
    /// attack roll template with the weapon-derived check. Proficiencies
    /// granted by effects are carried over; the check's own proficiency is
    /// kept.
    pub fn merge_from(&mut self, other: &D20Check) {
        self.modifiers.add_modifier_map(&other.modifiers);

        for (source, advantage) in other.advantage_tracker.summary() {
            self.advantage_tracker.add(*advantage, source.clone());
        }

        self.crit_threshold_reduction
            .add_modifier_map(&other.crit_threshold_reduction);

        if let Some((source, forced_outcome)) = &other.forced_outcome {
            self.set_forced_outcome(source.clone(), *forced_outcome);
        }

        for proficiency in &other.granted_proficiencies {
            self.add_granted_proficiency(proficiency.clone());
        }

        for source in &other.no_critical {
            self.add_no_critical(source.clone());
        }

        for source in &other.critical_on_hit {
            self.add_critical_on_hit(source.clone());
        }
    }

    /// Expects a check that has been through `apply_pre_roll_hooks`, which is where
    /// the proficiency bonus enters the modifier map
    pub fn success_probability(&self, target_dc: u32) -> Range<f32> {
        if let Some(forced_outcome) = &self.forced_outcome {
            return match forced_outcome.1 {
                D20CheckOutcome::Success | D20CheckOutcome::CriticalSuccess => Range::single(1.0),
                D20CheckOutcome::Failure | D20CheckOutcome::CriticalFailure => Range::single(0.0),
            };
        }

        let total_modifier = self.modifiers.range();

        let roll_mode = self.advantage_tracker.roll_mode();

        // A natural 1 always misses and a natural 20 always hits, but only for attacks
        let (min_needed, max_needed) = if self.natural_roll_decides() {
            (2, 20)
        } else {
            (1, 21)
        };

        let roll_p = [total_modifier.min, total_modifier.max].map(|modifier| {
            let needed = (target_dc as i32 - modifier).clamp(min_needed, max_needed);

            let single_roll_p = (21 - needed) as f64 / 20.0;

            match roll_mode {
                RollMode::Normal => single_roll_p,
                RollMode::Advantage => 1.0 - (1.0 - single_roll_p).powi(2),
                RollMode::Disadvantage => single_roll_p.powi(2),
            }
        });

        Range {
            min: roll_p[0] as f32,
            max: roll_p[1] as f32,
        }
    }
}

impl AdvantageAware for D20Check {
    fn add_advantage(&mut self, kind: AdvantageType, source: ModifierSource) {
        self.advantage_tracker.add(kind, source);
    }

    fn remove_advantage(&mut self, source: &ModifierSource) {
        self.advantage_tracker.remove(source);
    }

    fn get_advantage(&self, source: &ModifierSource) -> Option<&AdvantageType> {
        self.advantage_tracker.sources.get(source)
    }

    fn roll_mode(&self) -> RollMode {
        self.advantage_tracker.roll_mode()
    }
}

impl Modifiable for D20Check {
    fn modifiers(&self) -> &ModifierMap {
        &self.modifiers
    }

    fn modifiers_mut(&mut self) -> &mut ModifierMap {
        &mut self.modifiers
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum D20Error {
    KindMismatch {
        check_kind: D20CheckKind,
        dc_kind: D20CheckKind,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct D20CheckResult {
    pub check: D20Check,
    pub rolls: Vec<u8>,
    /// Faces rolled and then rerolled away (a 1 under the Halfling's Luck, a failed
    /// save under Indomitable), in order. A die dropped because Advantage or
    /// Disadvantage was lost after the roll is not kept
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rerolled: Vec<u8>,
    /// The face the kept die showed before a rule raised it (the Periapt of Wound
    /// Closure turns a Death Saving Throw of 9 or lower into a 10): the die now
    /// reads the raised face, and this is what was rolled
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raised_from: Option<u8>,
    pub selected_roll: u8,
    /// The d6s of an attack roll that hit something else in its target's place, one of
    /// Mirror Image's duplicates: the attack counts as a miss, and nothing of a miss's
    /// (half damage, Graze) touches the target ([`crate::systems::mirror_image`])
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diverted: Option<Vec<u8>>,
    /// The d6s of an attack roll that could have struck one of Mirror Image's duplicates and
    /// did not, since none shows a 3 or higher: the hit stands
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_diverted: Option<Vec<u8>>,
    pub outcome: Option<D20CheckOutcome>,
    pub crit_threshold: u8,
    pub modifier_result: ModifierResult,
}

impl D20CheckResult {
    pub fn modifiers(&self) -> &ModifierResult {
        &self.modifier_result
    }

    pub fn total_modifier(&self) -> i32 {
        self.modifier_result.total()
    }

    pub fn total(&self) -> i32 {
        max(self.selected_roll as i32 + self.total_modifier(), 0)
    }

    pub fn advantage_tracker(&self) -> &AdvantageTracker {
        &self.check.advantage_tracker
    }

    pub fn is_success(&self, dc: &D20CheckDC) -> bool {
        self.check.matches_kind(&dc.kind()) && self.is_success_vs(dc.total())
    }

    pub fn is_success_vs(&self, dc_total: i32) -> bool {
        if let Some(outcome) = &self.outcome {
            return outcome.is_success();
        }
        self.total() >= dc_total
    }

    pub fn add_modifier<T>(&mut self, source: ModifierSource, value: T)
    where
        T: Into<ModifierKind>,
    {
        let modifier = value.into();
        let result = modifier.evaluate();
        self.check.add_modifier(source.clone(), modifier);
        self.modifier_result.add_modifier_result(source, result);

        // The total changed, so an outcome decided against the DC no longer holds
        self.outcome = self
            .check
            .determine_outcome(self.selected_roll, self.crit_threshold);
    }

    /// Rolls `dice` and takes the number rolled off the total, as its own entry
    /// under `source` (Cutting Words: "subtract the number rolled from the
    /// creature's roll"). The number taken
    pub fn subtract_roll(&mut self, source: ModifierSource, dice: &DiceSet) -> i32 {
        let rolled = dice.roll().total() as i32;
        self.add_modifier(source, ModifierKind::Flat(-rolled));
        rolled
    }

    pub fn reroll(&self) -> D20CheckResult {
        self.check.roll()
    }

    /// Rolls again the one d20 that shows `face` and keeps the new die in its place,
    /// e.g. the Halfling's Luck on a 1. The kept roll follows the roll mode again;
    /// the modifiers stay as rolled. False when no die shows `face`
    /// Raises the kept die to `face` when it shows less, and decides the outcome
    /// again from the new face (a natural 1 raised is no longer one). Returns
    /// whether it was raised; `raised_from` keeps the face rolled
    pub fn raise_roll_to(&mut self, face: u8) -> bool {
        if self.selected_roll >= face {
            return false;
        }
        if let Some(kept) = self
            .rolls
            .iter_mut()
            .find(|roll| **roll == self.selected_roll)
        {
            *kept = face;
        }
        self.raised_from.get_or_insert(self.selected_roll);
        self.selected_roll = face;
        self.outcome = self
            .check
            .determine_outcome(self.selected_roll, self.crit_threshold);
        true
    }

    pub fn reroll_die_showing(&mut self, face: u8) -> bool {
        let Some(index) = self.rolls.iter().position(|roll| *roll == face) else {
            return false;
        };
        self.rerolled.push(face);
        self.rolls[index] = rng::rng().random_range(1..=20) as u8;
        self.selected_roll = match self.check.advantage_tracker.roll_mode() {
            RollMode::Advantage => *self.rolls.iter().max().unwrap(),
            RollMode::Disadvantage => *self.rolls.iter().min().unwrap(),
            RollMode::Normal => self.rolls[index],
        };
        self.outcome = self
            .check
            .determine_outcome(self.selected_roll, self.crit_threshold);
        true
    }

    fn update_roll_based_on_mode(&mut self, original_roll_mode: RollMode, new_roll_mode: RollMode) {
        if new_roll_mode == original_roll_mode {
            return;
        }

        match (new_roll_mode, original_roll_mode) {
            (RollMode::Normal, RollMode::Advantage) => {
                // We had advantage before, but now we don't. Keep the highest roll.
                self.rolls.iter().max().map(|&r| self.selected_roll = r);
                self.rolls = vec![self.selected_roll];
            }
            (RollMode::Normal, RollMode::Disadvantage) => {
                // We had disadvantage before, but now we don't. Keep the lowest roll.
                self.rolls.iter().min().map(|&r| self.selected_roll = r);
                self.rolls = vec![self.selected_roll];
            }
            (RollMode::Advantage, RollMode::Normal) => {
                // We had no advantage before, but now we do. Reroll and keep the highest.
                let mut rng = rng::rng();
                let new_roll = rng.random_range(1..=20) as u8;
                self.rolls.push(new_roll);
                self.selected_roll = *self.rolls.iter().max().unwrap();
            }
            (RollMode::Disadvantage, RollMode::Normal) => {
                // We had no disadvantage before, but now we do. Reroll and keep the lowest.
                let mut rng = rng::rng();
                let new_roll = rng.random_range(1..=20) as u8;
                self.rolls.push(new_roll);
                self.selected_roll = *self.rolls.iter().min().unwrap();
            }
            _ => {}
        }

        self.outcome = self
            .check
            .determine_outcome(self.selected_roll, self.crit_threshold);
    }
}

impl AdvantageAware for D20CheckResult {
    fn add_advantage(&mut self, kind: AdvantageType, source: ModifierSource) {
        let original_roll_mode = self.check.advantage_tracker.roll_mode();

        self.check.advantage_tracker_mut().add(kind, source);

        let new_roll_mode = self.check.advantage_tracker().roll_mode();

        self.update_roll_based_on_mode(original_roll_mode, new_roll_mode);
    }

    fn remove_advantage(&mut self, source: &ModifierSource) {
        let original_roll_mode = self.check.advantage_tracker.roll_mode();

        self.check.advantage_tracker_mut().remove(source);

        let new_roll_mode = self.check.advantage_tracker().roll_mode();

        self.update_roll_based_on_mode(original_roll_mode, new_roll_mode);
    }

    fn get_advantage(&self, source: &ModifierSource) -> Option<&AdvantageType> {
        self.check.advantage_tracker().sources.get(source)
    }

    fn roll_mode(&self) -> RollMode {
        self.check.advantage_tracker().roll_mode()
    }
}

pub trait D20CheckKey: Eq + Hash + IntoEnumIterator + Copy {}

impl<T: Eq + Hash + IntoEnumIterator + Copy> D20CheckKey for T {}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct D20CheckMap<K>
where
    K: D20CheckKey,
{
    checks: HashMap<K, D20Check>,
}

impl<K> D20CheckMap<K>
where
    K: D20CheckKey,
{
    pub fn new(kind_mapper: fn(&K) -> D20CheckKind) -> Self {
        let checks = K::iter()
            .map(|k| (k, D20Check::new(kind_mapper(&k), None)))
            .collect();
        Self { checks }
    }

    pub fn get(&self, key: &K) -> &D20Check {
        self.checks.get(key).unwrap()
    }

    pub fn get_mut(&mut self, key: &K) -> &mut D20Check {
        self.checks.get_mut(key).unwrap()
    }

    pub fn set_proficiency(&mut self, key: &K, proficiency: Proficiency) {
        self.get_mut(key).set_proficiency(proficiency);
    }

    pub fn add_advantage(&mut self, key: &K, kind: AdvantageType, source: ModifierSource) {
        self.get_mut(key).advantage_tracker_mut().add(kind, source);
    }

    pub fn remove_advantage(&mut self, key: &K, source: &ModifierSource) {
        self.get_mut(key).advantage_tracker_mut().remove(source);
    }

    pub fn set_forced_outcome(
        &mut self,
        key: &K,
        source: ModifierSource,
        outcome: D20CheckOutcome,
    ) {
        self.get_mut(key).set_forced_outcome(source, outcome);
    }

    pub fn clear_forced_outcome(&mut self, key: &K) {
        self.get_mut(key).clear_forced_outcome();
    }

    pub fn add_crit_threshold_reduction(&mut self, key: &K, source: ModifierSource, reduction: u8) {
        self.get_mut(key)
            .add_crit_threshold_reduction(source, reduction);
    }

    pub fn remove_crit_threshold_reduction(&mut self, key: &K, source: &ModifierSource) {
        self.get_mut(key).remove_crit_threshold_reduction(source);
    }

    pub fn check(&self, key: &K, engine_state: &EngineState, entity: Entity) -> D20CheckResult {
        self.get(key).clone().roll_hooks(engine_state, entity)
    }
}

impl<K> KeyedModifiable<K> for D20CheckMap<K>
where
    K: D20CheckKey,
{
    type Entry = D20Check;

    fn entry_mut(&mut self, key: &K) -> &mut D20Check {
        self.get_mut(key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum D20CheckDC {
    SavingThrow {
        saving_throw: SavingThrowKind,
        dc: ModifierResult,
    },
    Skill {
        skill: Skill,
        dc: ModifierResult,
    },
    AttackRoll {
        target: EntityIdentifier,
        source: AttackSource,
        armor_class: ArmorClass,
    },
    /// An ability check with no skill against a DC
    Ability {
        ability: Ability,
        dc: ModifierResult,
    },
}

impl D20CheckDC {
    pub fn kind(&self) -> D20CheckKind {
        match self {
            D20CheckDC::SavingThrow { saving_throw, .. } => {
                D20CheckKind::SavingThrow(*saving_throw)
            }
            D20CheckDC::Skill { skill, .. } => D20CheckKind::Skill(*skill),
            D20CheckDC::AttackRoll { source, .. } => D20CheckKind::AttackRoll(*source),
            D20CheckDC::Ability { ability, .. } => D20CheckKind::Ability(*ability),
        }
    }

    pub fn total(&self) -> i32 {
        match self {
            D20CheckDC::SavingThrow { dc, .. } => dc.total(),
            D20CheckDC::Skill { dc, .. } => dc.total(),
            D20CheckDC::AttackRoll { armor_class, .. } => armor_class.total(),
            D20CheckDC::Ability { dc, .. } => dc.total(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::components::{id::ItemId, proficiency::ProficiencyLevel};

    use super::*;

    #[test]
    fn a_granted_proficiency_applies_while_better_and_leaves_the_own_one() {
        let mut check = D20Check::new(
            D20CheckKind::Skill(Skill::Stealth),
            Some(Proficiency::new(
                ProficiencyLevel::Proficient,
                ModifierSource::Base,
            )),
        );
        let effect = ModifierSource::Custom("Expertise effect".to_string());

        check.add_granted_proficiency(Proficiency::new(
            ProficiencyLevel::Expertise,
            effect.clone(),
        ));
        assert_eq!(
            check.proficiency().map(Proficiency::level),
            Some(&ProficiencyLevel::Expertise)
        );

        check.clear_proficiency_from(&effect);
        assert_eq!(
            check.proficiency(),
            Some(&Proficiency::new(
                ProficiencyLevel::Proficient,
                ModifierSource::Base
            ))
        );

        // A lower one never hides the better one, and leaves without taking it along
        check.add_granted_proficiency(Proficiency::new(ProficiencyLevel::Half, effect.clone()));
        assert_eq!(
            check.proficiency().map(Proficiency::level),
            Some(&ProficiencyLevel::Proficient)
        );
        check.clear_proficiency_from(&effect);
        assert_eq!(
            check.proficiency().map(Proficiency::level),
            Some(&ProficiencyLevel::Proficient)
        );
    }

    /// A weapon attack is built fresh and takes its template's modifiers, so an
    /// effect's proficiency on the template has to come along
    #[test]
    fn merge_from_carries_a_granted_proficiency() {
        let effect = ModifierSource::Custom("Effect".to_string());
        let mut template = D20Check::new(D20CheckKind::Skill(Skill::Athletics), None);
        template.add_granted_proficiency(Proficiency::new(ProficiencyLevel::Proficient, effect));

        let mut check = D20Check::new(D20CheckKind::Skill(Skill::Athletics), None);
        check.merge_from(&template);

        assert_eq!(
            check.proficiency().map(Proficiency::level),
            Some(&ProficiencyLevel::Proficient)
        );
    }

    #[test]
    fn d20_check() {
        let mut check = D20Check::new(
            D20CheckKind::Skill(Skill::Athletics),
            Some(Proficiency::new(
                ProficiencyLevel::Proficient,
                ModifierSource::Base,
            )),
        );
        check.modifiers.add_modifier(
            ModifierSource::Item(ItemId::new("nat20_core", "item.ring_of_rolling")),
            2,
        );
        println!("Check: {:?}", check);
        let result = check.roll();

        // 1d20 + 2
        // Min: 1 + 2 = 3
        // Max: 20 + 2 = 22
        assert!(result.total() >= 3 && result.total() <= 22);
        assert_eq!(result.rolls.len(), 1);
        assert_eq!(result.check.advantage_tracker.roll_mode(), RollMode::Normal);
        println!("Result: {:?}", result);
    }

    #[test]
    fn d20_check_with_advantage() {
        let mut check = D20Check::new(
            D20CheckKind::Skill(Skill::Athletics),
            Some(Proficiency::new(
                ProficiencyLevel::Proficient,
                ModifierSource::Base,
            )),
        );
        check.modifiers.add_modifier(
            ModifierSource::Item(ItemId::new("nat20_core", "item.ring_of_rolling")),
            2,
        );
        check.advantage_tracker.add(
            AdvantageType::Advantage,
            ModifierSource::Item(ItemId::new("nat20_core", "item.lucky_charm")),
        );
        let result = check.roll();

        // 1d20 + 2
        // Min: 1 + 2 = 3
        // Max: 20 + 2 = 22
        assert!(result.total() >= 3 && result.total() <= 22);
        assert_eq!(result.rolls.len(), 2);
        assert_eq!(
            result.check.advantage_tracker.roll_mode(),
            RollMode::Advantage
        );
        // Check if the selected roll is the maximum
        assert_eq!(
            result.selected_roll,
            result.rolls.iter().max().unwrap().clone()
        );
        println!("Result: {:?}", result);
    }

    #[test]
    fn d20_check_with_disadvantage() {
        let mut check = D20Check::new(
            D20CheckKind::Skill(Skill::Athletics),
            Some(Proficiency::new(
                ProficiencyLevel::Expertise,
                ModifierSource::Custom("Somewhere".to_string()),
            )),
        );
        check.advantage_tracker.add(
            AdvantageType::Disadvantage,
            ModifierSource::Item(ItemId::new("nat20_core", "item.cursed_ring")),
        );
        let result = check.roll();

        assert_eq!(result.rolls.len(), 2);
        assert_eq!(
            result.check.advantage_tracker.roll_mode(),
            RollMode::Disadvantage
        );
        // Check if the selected roll is the minimum
        assert_eq!(
            result.selected_roll,
            result.rolls.iter().min().unwrap().clone()
        );
        println!("Result: {:?}", result);
    }

    #[test]
    fn d20_check_with_advantage_and_disadvantage() {
        let mut check = D20Check::new(
            D20CheckKind::Skill(Skill::Athletics),
            Some(Proficiency::new(
                ProficiencyLevel::Expertise,
                ModifierSource::Custom("Genetics".to_string()),
            )),
        );
        check.advantage_tracker.add(
            AdvantageType::Advantage,
            ModifierSource::Item(ItemId::new("nat20_core", "item.lucky_charm")),
        );
        check.advantage_tracker.add(
            AdvantageType::Disadvantage,
            ModifierSource::Item(ItemId::new("nat20_core", "item.cursed_ring")),
        );
        let result = check.roll();

        assert_eq!(result.rolls.len(), 1);
        assert_eq!(result.check.advantage_tracker.roll_mode(), RollMode::Normal);
        println!("Result: {:?}", result);
    }

    #[test]
    fn d20_check_critical_success() {
        let mut check = D20Check::new(
            D20CheckKind::AttackRoll(AttackSource::Spell),
            Some(Proficiency::new(
                ProficiencyLevel::Proficient,
                ModifierSource::Base,
            )),
        );
        check.modifiers.add_modifier(
            ModifierSource::Item(ItemId::new("nat20_core", "item.ring_of_rolling")),
            2,
        );
        let mut result = check.roll();
        while result.selected_roll != 20 {
            // Simulate rolling again until we get a critical success
            result = check.roll();
        }

        assert!(matches!(
            result.outcome,
            Some(D20CheckOutcome::CriticalSuccess)
        ));
        println!("Result: {:?}", result);
    }

    #[test]
    fn d20_check_critical_failure() {
        let mut check = D20Check::new(
            D20CheckKind::AttackRoll(AttackSource::Spell),
            Some(Proficiency::new(
                ProficiencyLevel::Proficient,
                ModifierSource::Base,
            )),
        );
        check.modifiers.add_modifier(
            ModifierSource::Item(ItemId::new("nat20_core", "item.ring_of_rolling")),
            2,
        );
        let mut result = check.roll();
        while result.selected_roll != 1 {
            // Simulate rolling again until we get a critical failure
            result = check.roll();
        }

        println!("Result: {:?}", result);
        assert!(matches!(
            result.outcome,
            Some(D20CheckOutcome::CriticalFailure)
        ));
    }

    #[test]
    fn d20_check_success_probability() {
        let mut check = D20Check::new(
            D20CheckKind::Skill(Skill::Athletics),
            Some(Proficiency::new(
                ProficiencyLevel::Proficient,
                ModifierSource::Base,
            )),
        );
        check.modifiers.add_modifier(
            ModifierSource::Item(ItemId::new("nat20_core", "item.ring_of_rolling")),
            2,
        );

        let proficiency_bonus = 2;
        let target_dc = 15;

        // Proficiency reaches the modifier map in `apply_pre_roll_hooks`, which needs
        // a EngineState, so add it here manually for the test
        check.modifiers.add_modifier(
            ModifierSource::Proficiency(ProficiencyLevel::Proficient),
            ProficiencyLevel::Proficient.bonus(proficiency_bonus) as i32,
        );

        let success_probability = check.success_probability(target_dc);
        println!(
            "Success probability against DC {}: {:.2}%",
            target_dc,
            success_probability.min * 100.0
        );

        assert!(success_probability.is_single());
        assert!(success_probability.min == 0.5);
    }

    #[test]
    fn d20_forced_outcome() {
        let mut check = D20Check::new(
            D20CheckKind::Skill(Skill::Athletics),
            Some(Proficiency::new(
                ProficiencyLevel::Proficient,
                ModifierSource::Base,
            )),
        );
        check.set_forced_outcome(
            ModifierSource::Custom("Test".to_string()),
            D20CheckOutcome::CriticalSuccess,
        );
        let result = check.roll();

        assert!(matches!(
            result.outcome,
            Some(D20CheckOutcome::CriticalSuccess)
        ));
        println!("Result with forced critical success: {:?}", result);
    }

    #[test]
    fn d20_check_crit_threshold_reduction() {
        let mut check = D20Check::new(
            D20CheckKind::AttackRoll(AttackSource::Spell),
            Some(Proficiency::new(
                ProficiencyLevel::Proficient,
                ModifierSource::Base,
            )),
        );
        check.add_crit_threshold_reduction(ModifierSource::Custom("Test".to_string()), 2);

        let mut result = check.roll();
        while result.selected_roll < 18 {
            // Simulate rolling again until we get a critical success with reduced threshold
            result = check.roll();
        }

        assert!(matches!(
            result.outcome,
            Some(D20CheckOutcome::CriticalSuccess)
        ));
    }

    #[test]
    fn d20_check_crit_threshold_reduction_above_20() {
        let mut check = D20Check::new(
            D20CheckKind::AttackRoll(AttackSource::Spell),
            Some(Proficiency::new(
                ProficiencyLevel::Proficient,
                ModifierSource::Base,
            )),
        );
        check.add_crit_threshold_reduction(ModifierSource::Custom("Test".to_string()), 100);

        let result = check.roll();

        println!(
            "Result with crit threshold reduction above 20: {:?}",
            result
        );
        assert!(matches!(
            result.outcome,
            Some(D20CheckOutcome::CriticalSuccess)
        ));
    }
}
