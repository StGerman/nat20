use core::panic;
use std::{
    collections::{HashMap, HashSet},
    str::FromStr,
};

use hecs::{Entity, World};
use serde::{Deserialize, Serialize};
use strum::IntoEnumIterator;
use tracing::error;
use uuid::Uuid;

use crate::{
    components::{
        ability::{Ability, AbilityScore, AbilityScoreDistribution, AbilityScoreMap},
        class::ClassAndSubclass,
        health::hit_points::HitPoints,
        id::{ActionId, ClassId, EffectId, FeatId, ItemId, ResourceId, SpellId, SubclassId},
        items::money::MonetaryValue,
        level::CharacterLevels,
        level_up::{ChoiceItem, ChoiceSpec, LevelUpPrompt},
        modifier::{FlatModifiable, KeyedFlatModifiable, ModifierSource},
        proficiency::{Proficiency, ProficiencyLevel},
        resource::{ResourceBudgetKind, ResourceMap, ResourceMergePolicy},
        skill::{Skill, SkillSet},
        spells::spellbook::{GrantedSpellSource, SpellSource, Spellbook},
    },
    engine::engine_state::EngineState,
    registry::registry::{BackgroundsRegistry, ClassesRegistry, SpellsRegistry},
    systems::{
        self,
        class::{ClassLevelUpError, SetSubclassError},
    },
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LevelUpDecision {
    Choice {
        id: String,
        selected: Vec<ChoiceItem>,
    },
    AbilityScores(AbilityScoreDistribution),
    AbilityScoreImprovement(HashMap<Ability, u8>),
    SkillProficiency(HashSet<Skill>),
    ReplaceSpells {
        // Old spell, new spell
        spells: Vec<(SpellId, SpellId)>,
    },
    ReplaceFeat {
        /// The id of the choice the feat was picked in
        choice: String,
        /// Old feat, new feat; none keeps what was chosen
        feat: Option<(FeatId, FeatId)>,
    },
}

impl LevelUpDecision {
    pub fn matches(&self, prompt: &LevelUpPrompt) -> bool {
        match (self, prompt) {
            (LevelUpDecision::Choice { id, .. }, LevelUpPrompt::Choice(spec)) => id == &spec.id,
            (LevelUpDecision::AbilityScores(_), LevelUpPrompt::AbilityScores(_, _)) => true,
            (
                LevelUpDecision::AbilityScoreImprovement(_),
                LevelUpPrompt::AbilityScoreImprovement { .. },
            ) => true,
            (LevelUpDecision::SkillProficiency(_), LevelUpPrompt::SkillProficiency { .. }) => true,
            (LevelUpDecision::ReplaceSpells { .. }, LevelUpPrompt::ReplaceSpells { .. }) => true,
            (
                LevelUpDecision::ReplaceFeat { choice, .. },
                LevelUpPrompt::ReplaceFeat { choice: asked, .. },
            ) => choice == asked,
            _ => false,
        }
    }

    pub fn from_choice(id: impl Into<String>, selected: Vec<ChoiceItem>) -> Self {
        LevelUpDecision::Choice {
            id: id.into(),
            selected,
        }
    }

    pub fn single_choice_with_id(id: impl Into<String>, selected: ChoiceItem) -> Self {
        LevelUpDecision::from_choice(id, vec![selected])
    }

    pub fn single_choice(selected: ChoiceItem) -> Self {
        LevelUpDecision::single_choice_with_id(selected.id(), selected)
    }

    pub fn spells(
        id: &str,
        class: &ClassId,
        subclass: &Option<SubclassId>,
        selected: Vec<SpellId>,
    ) -> Self {
        let source = SpellSource::Class(ClassAndSubclass {
            class: class.clone(),
            subclass: subclass.clone(),
        });
        LevelUpDecision::from_choice(
            id.to_string(),
            selected
                .into_iter()
                .map(|spell_id| ChoiceItem::Spell(spell_id, source.clone()))
                .collect(),
        )
    }
}

#[derive(Debug, Clone)]
pub enum LevelUpPromptError {
    InvalidDecision {
        prompt: LevelUpPrompt,
        decision: LevelUpDecision,
        message: Option<String>,
    },
    PrompDecisionMismatch {
        prompt: LevelUpPrompt,
        decision: LevelUpDecision,
    },
    MissingChoiceForDecision {
        decision: LevelUpDecision,
    },
    ClassLevelUpError(ClassLevelUpError),
    SetSubclassError(SetSubclassError),
}

pub struct LevelUpSession {
    character: Entity,
    pending_prompts: Vec<LevelUpPrompt>,
    decisions: Vec<LevelUpDecision>,
}

impl LevelUpSession {
    pub fn new(world: &World, character: Entity) -> Self {
        let mut pending_prompts = Vec::new();

        let levels = systems::helpers::get_component::<CharacterLevels>(world, character);
        if levels.total_level() == 0 {
            [LevelUpPrompt::species(), LevelUpPrompt::background()]
                .iter()
                .for_each(|prompt| {
                    pending_prompts.push(prompt.clone());
                });
        }

        pending_prompts.push(LevelUpPrompt::class());

        LevelUpSession {
            character,
            pending_prompts,
            decisions: Vec::new(),
        }
    }

    /// The change of prepared spells, and of a Druid's known form, a creature may make once it has
    /// finished a Long Rest, asked and answered as a level's swaps are; `None` when its classes
    /// give it none to make
    pub fn after_a_long_rest(world: &World, character: Entity) -> Option<Self> {
        let mut pending_prompts = systems::spells::swaps_of_a_long_rest(world, character);
        pending_prompts.extend(systems::feats::feat_changes_after_a_long_rest(
            world, character,
        ));
        (!pending_prompts.is_empty()).then(|| LevelUpSession {
            character,
            pending_prompts,
            decisions: Vec::new(),
        })
    }

    pub fn pending_prompts(&self) -> &Vec<LevelUpPrompt> {
        &self.pending_prompts
    }

    pub fn decisions(&self) -> &Vec<LevelUpDecision> {
        &self.decisions
    }

    pub fn is_complete(&self) -> bool {
        self.pending_prompts.is_empty()
    }

    pub fn advance(
        &mut self,
        engine_state: &mut EngineState,
        decision: &LevelUpDecision,
    ) -> Result<(), LevelUpPromptError> {
        let mut new_prompts = Vec::new();

        let mut resolved_prompt = None;

        for prompt in self.pending_prompts.iter() {
            if !decision.matches(prompt) {
                continue;
            }

            let max_before = systems::health::max_hit_points(&engine_state.world, self.character);
            let next_prompts = resolve_level_up_prompt(
                engine_state,
                self.character,
                prompt.clone(),
                decision.clone(),
            )?;
            // The Hit Points a level gives are the character's at once, whatever raised the
            // maximum: the level, a higher Constitution, a feat
            systems::health::gain_with_max(&mut engine_state.world, self.character, max_before);
            new_prompts.extend(next_prompts);
            resolved_prompt = Some(prompt.clone());
            break;
        }

        if resolved_prompt.is_none() {
            return Err(LevelUpPromptError::MissingChoiceForDecision {
                decision: decision.clone(),
            });
        }

        self.pending_prompts
            .retain(|c| c != resolved_prompt.as_ref().unwrap());

        self.decisions.push(decision.clone());

        self.pending_prompts.extend(new_prompts);

        self.pending_prompts.sort_by_key(|p| p.priority());

        self.offer_what_can_be_taken(&engine_state.world);
        self.offer_what_is_known(&engine_state.world);

        Ok(())
    }

    /// A choice offers only the feats the creature can take now: their prerequisites
    /// met, and none it holds unless it repeats (an Eldritch Invocation of level 2 is
    /// not offered at level 1, nor one chosen at a lower level)
    fn offer_what_can_be_taken(&mut self, world: &World) {
        for prompt in self.pending_prompts.iter_mut() {
            if let LevelUpPrompt::Choice(spec) = prompt {
                let character = self.character;
                spec.options.retain(|item| match item {
                    ChoiceItem::Feat(feat_id) => {
                        systems::feats::can_acquire_feat(world, character, feat_id).is_ok()
                    }
                    _ => true,
                });
            }
        }
    }

    /// An Expertise prompt offers the skills the creature is proficient in now,
    /// which the decisions before it may have changed; a subclass's skill prompt
    /// offers those it is not, so that no pick is lost on a skill it has. A class's
    /// first skills may still repeat its background's, as saved heroes do.
    fn offer_what_is_known(&mut self, world: &World) {
        let current = expertise_skills(world, self.character);
        let class = self.chosen_class();
        let class = class.as_ref().and_then(ClassesRegistry::get).map(|class| {
            let level = systems::class::class_level(world, self.character, &class.id);
            (class, level)
        });
        for prompt in self.pending_prompts.iter_mut() {
            match prompt {
                LevelUpPrompt::SkillProficiency {
                    skills,
                    expertise: true,
                    among,
                    ..
                } => *skills = among_or_all(&current, among),
                LevelUpPrompt::SkillProficiency {
                    skills,
                    choices,
                    source: ModifierSource::Subclass(_),
                    ..
                } => {
                    let lacked = skills_lacked(world, self.character, skills);
                    if lacked.len() >= *choices as usize {
                        *skills = lacked;
                    }
                }
                LevelUpPrompt::Choice(spec) => {
                    systems::spellbook::refresh(world, self.character, spec);
                }
                // A spell picked at this level can't be picked again, and may be given up
                LevelUpPrompt::ReplaceSpells {
                    spells,
                    options,
                    source: SpellSource::Class(class),
                    replacements,
                    cantrips,
                    ..
                } => {
                    (*spells, *options) = systems::spells::spell_swaps(
                        world,
                        self.character,
                        class,
                        *replacements,
                        *cantrips,
                    );
                }
                LevelUpPrompt::ReplaceSpells {
                    spells,
                    options,
                    source:
                        SpellSource::Granted {
                            source: GrantedSpellSource::Feat(feat),
                            ..
                        },
                    ..
                } => {
                    (*spells, *options) =
                        systems::spells::feat_spell_swaps(world, self.character, feat);
                }
                // A feat taken at this level can't be taken again in another's place, and a
                // cantrip learned at it opens the feats that need one
                LevelUpPrompt::ReplaceFeat {
                    choice, options, ..
                } => {
                    if let Some((class, level)) = class {
                        *options = systems::feats::feat_change_options(
                            world,
                            self.character,
                            class,
                            choice,
                            level,
                        );
                    }
                }
                _ => {}
            }
        }
    }

    pub fn chosen_class(&self) -> Option<ClassId> {
        self.decisions.iter().find_map(|d| match d {
            LevelUpDecision::Choice { selected, .. } => {
                selected.iter().find_map(|item| match item {
                    ChoiceItem::Class(class_id) => Some(class_id.clone()),
                    _ => None,
                })
            }
            _ => None,
        })
    }
}

fn resolve_level_up_prompt(
    engine_state: &mut EngineState,
    entity: Entity,
    prompt: LevelUpPrompt,
    decision: LevelUpDecision,
) -> Result<Vec<LevelUpPrompt>, LevelUpPromptError> {
    let resolved = match (&prompt, &decision) {
        (LevelUpPrompt::Choice(spec), LevelUpDecision::Choice { id, selected })
            if &spec.id == id =>
        {
            resolve_choice(engine_state, entity, spec, selected)
        }

        (
            LevelUpPrompt::SkillProficiency {
                skills,
                choices,
                source,
                expertise,
                among,
            },
            LevelUpDecision::SkillProficiency(selected_skills),
        ) => {
            let (skills, level) = if *expertise {
                (
                    among_or_all(&expertise_skills(&engine_state.world, entity), among),
                    ProficiencyLevel::Expertise,
                )
            } else {
                (skills.clone(), ProficiencyLevel::Proficient)
            };
            train_skills(
                engine_state,
                entity,
                (selected_skills, *choices),
                &skills,
                level,
                source,
            )
        }

        (
            LevelUpPrompt::AbilityScores(score_point_cost, num_points),
            LevelUpDecision::AbilityScores(distribution),
        ) => set_ability_scores(
            engine_state,
            entity,
            score_point_cost,
            *num_points,
            distribution,
        ),

        (
            LevelUpPrompt::AbilityScoreImprovement {
                feat,
                budget,
                abilities,
                max_score,
            },
            LevelUpDecision::AbilityScoreImprovement(decision_points),
        ) => improve_ability_scores(
            engine_state,
            entity,
            feat,
            abilities,
            (*budget, *max_score),
            decision_points,
        ),

        (
            LevelUpPrompt::ReplaceSpells {
                spells,
                options,
                source,
                replacements,
                cantrips,
                one_in_all,
            },
            LevelUpDecision::ReplaceSpells { spells: swaps },
        ) => check_swaps(swaps, (spells, options), (*replacements, *cantrips))
            .and_then(|()| check_one_in_all(swaps, *one_in_all))
            .and_then(|()| replace_spells(engine_state, entity, source, swaps)),

        (
            LevelUpPrompt::ReplaceFeat { feats, options, .. },
            LevelUpDecision::ReplaceFeat { feat, .. },
        ) if decision.matches(&prompt) => {
            replace_feat(engine_state, entity, (feats, options), feat)
        }

        _ => {
            // If the prompt and decision are called the same, and we made it here,
            // it's probably just because it hasn't been implemented yet
            if decision.matches(&prompt) {
                todo!(
                    "Implement prompt: {:?} with decision: {:?}",
                    prompt,
                    decision
                );
            }

            return Err(LevelUpPromptError::PrompDecisionMismatch { prompt, decision });
        }
    };

    resolved.map_err(|refused| match refused {
        Refused::Decision(message) => LevelUpPromptError::InvalidDecision {
            prompt,
            decision,
            message,
        },
        Refused::Error(error) => error,
    })
}

/// Why a decision is refused, before it is told which prompt and decision
enum Refused {
    /// The decision is no answer to the prompt, with what is wrong with it
    Decision(Option<String>),
    /// Something the decision asked for failed
    Error(LevelUpPromptError),
}

impl From<LevelUpPromptError> for Refused {
    fn from(error: LevelUpPromptError) -> Self {
        Refused::Error(error)
    }
}

fn resolve_choice(
    engine_state: &mut EngineState,
    entity: Entity,
    spec: &ChoiceSpec,
    selected: &[ChoiceItem],
) -> Result<Vec<LevelUpPrompt>, Refused> {
    if selected.len() as u8 != spec.picks {
        return Err(Refused::Decision(Some(format!(
            "Invalid number of choices selected: expected {}, got {}",
            spec.picks,
            selected.len()
        ))));
    }

    let mut seen = HashMap::new();
    for item in selected {
        if !spec.options.contains(item) {
            return Err(Refused::Decision(Some(format!(
                "Choice item {:?} does not exist in the options",
                item
            ))));
        }
        let count = seen.entry(item).or_insert(0);
        *count += 1;
        if !spec.allow_duplicates && *count > 1 {
            return Err(Refused::Decision(Some(format!(
                "Duplicate choice item {:?} selected but duplicates are not allowed",
                item
            ))));
        }
    }

    let mut prompts = Vec::new();
    for item in selected {
        prompts.extend(take_choice(engine_state, entity, spec, item)?);
    }
    prompts.extend(systems::spellbook::after_writing(
        &engine_state.world,
        entity,
        spec,
    ));
    Ok(prompts)
}

/// Gives the creature one chosen item, and returns what that asks next
fn take_choice(
    engine_state: &mut EngineState,
    entity: Entity,
    spec: &ChoiceSpec,
    item: &ChoiceItem,
) -> Result<Vec<LevelUpPrompt>, Refused> {
    let mut prompts = Vec::new();
    match item {
        ChoiceItem::Effect(effect_id) => {
            systems::effects::add_permanent_effect(
                engine_state,
                entity,
                effect_id.clone(),
                // TODO: Determine proper source
                &ModifierSource::Base,
                None,
            );
        }
        ChoiceItem::Feat(feat_id) => {
            let result = systems::feats::take_chosen_feat(engine_state, entity, &spec.id, feat_id);
            if let Ok(new_prompts) = result {
                prompts.extend(new_prompts);
            } else {
                return Err(Refused::Decision(None));
            }
        }
        ChoiceItem::Action(action_id) => {
            systems::actions::add_action(&mut engine_state.world, entity, action_id);
        }
        ChoiceItem::Background(background_id) => {
            // A Human may already have the background's feat from Versatile
            if let Some(background) = BackgroundsRegistry::get(background_id)
                && let Err(error) =
                    systems::feats::can_acquire_feat(&engine_state.world, entity, &background.feat)
            {
                return Err(Refused::Decision(Some(format!(
                    "Background {background_id} grants a feat this creature can't take: {error:?}"
                ))));
            }
            prompts.extend(systems::backgrounds::set_background(
                engine_state,
                entity,
                background_id,
            ));
        }
        ChoiceItem::Class(class_id) => {
            prompts.extend(take_class_level(engine_state, entity, class_id)?);
        }
        ChoiceItem::Subclass(subclass_id) => {
            // The subclass's own prompts at this level (the Hunter's Prey)
            prompts.extend(
                systems::class::set_subclass(engine_state, entity, subclass_id)
                    .map_err(LevelUpPromptError::SetSubclassError)?,
            );
        }
        ChoiceItem::Species(species_id) => {
            prompts.extend(systems::species::set_species(
                engine_state,
                entity,
                species_id,
            ));
        }
        ChoiceItem::Subspecies(subspecies_id) => {
            systems::species::set_subspecies(engine_state, entity, subspecies_id);
        }
        ChoiceItem::ToolProficiency(tool) => {
            systems::tools::set_proficient(
                &mut engine_state.world,
                entity,
                tool.clone(),
                ModifierSource::Custom(spec.id.clone()),
            );
        }
        ChoiceItem::Equipment { items, money } => {
            take_equipment(engine_state, entity, items, money);
        }
        ChoiceItem::Spell(spell_id, source) => {
            learn_chosen_spell(engine_state, entity, &spec.id, spell_id, source)?;
        }
    }
    Ok(prompts)
}

fn take_class_level(
    engine_state: &mut EngineState,
    entity: Entity,
    class_id: &ClassId,
) -> Result<Vec<LevelUpPrompt>, Refused> {
    let mut prompts = Vec::new();
    // Special prompt when creating a new character
    if systems::helpers::get_component::<CharacterLevels>(&engine_state.world, entity).total_level()
        == 0
    {
        prompts.push(LevelUpPrompt::ability_scores());
    }

    prompts.extend(
        systems::class::increment_class_level(engine_state, entity, class_id)
            .map_err(LevelUpPromptError::ClassLevelUpError)?,
    );

    // Level 1's species traits come when the species is set
    let level = systems::helpers::get_component::<CharacterLevels>(&engine_state.world, entity)
        .total_level();
    if level > 1 {
        systems::species::apply_species_level(engine_state, entity, level);
        prompts.extend(systems::feats::spell_changes_at_a_level(
            &engine_state.world,
            entity,
            class_id,
        ));
    }
    Ok(prompts)
}

fn take_equipment(
    engine_state: &mut EngineState,
    entity: Entity,
    items: &[(u8, ItemId)],
    money: &str,
) {
    for (count, item_id) in items {
        // TODO: Not the most elegant solution
        for _ in 0..*count {
            let loadout = systems::loadout::loadout_mut(&mut engine_state.world, entity);

            if loadout.can_equip(item_id) {
                match systems::loadout::equip(engine_state, entity, item_id) {
                    Ok(unequipped) => {
                        for item in unequipped {
                            systems::inventory::add_item(&mut engine_state.world, entity, item);
                        }
                        continue;
                    }
                    _ => {}
                }
            }

            // Failed to equip the item, so we add it back to the inventory
            systems::inventory::add_item(&mut engine_state.world, entity, item_id.clone());
        }
    }
    if !money.is_empty() {
        let money = MonetaryValue::from_str(money).unwrap();
        systems::inventory::add_money(&mut engine_state.world, entity, money);
    }
}

/// Learns or prepares a chosen spell; one chosen for a spellbook is written there and no more
fn learn_chosen_spell(
    engine_state: &mut EngineState,
    entity: Entity,
    choice: &str,
    spell_id: &SpellId,
    source: &SpellSource,
) -> Result<(), Refused> {
    let Some(class) = systems::spellbook::written_for(choice, spell_id, source) else {
        return learn_spell(engine_state, entity, spell_id, source);
    };
    systems::spells::write_spell(engine_state, entity, spell_id, class).map_err(|e| {
        Refused::Decision(Some(format!(
            "Failed to write spell {spell_id} into the spellbook: {e:?}"
        )))
    })
}

fn learn_spell(
    engine_state: &mut EngineState,
    entity: Entity,
    spell_id: &SpellId,
    source: &SpellSource,
) -> Result<(), Refused> {
    if let Ok((spellbook, resources)) = engine_state
        .world
        .query_one_mut::<(&mut Spellbook, &ResourceMap)>(entity)
    {
        match spellbook.add_spell(spell_id, source, resources) {
            Ok(_) => {}
            Err(e) => {
                let error_message =
                    format!("Failed to add spell {} to spellbook: {:?}", spell_id, e);
                error!("{}", error_message);
                return Err(Refused::Decision(Some(error_message)));
            }
        }
    } else {
        panic!(
            "Failed to get spellbook and resources for entity {:?}",
            entity
        );
    }
    Ok(())
}

fn train_skills(
    engine_state: &mut EngineState,
    entity: Entity,
    (selected_skills, choices): (&HashSet<Skill>, u8),
    skills: &HashSet<Skill>,
    level: ProficiencyLevel,
    source: &ModifierSource,
) -> Result<Vec<LevelUpPrompt>, Refused> {
    if selected_skills.len() != choices as usize {
        return Err(Refused::Decision(None));
    }

    for skill in selected_skills {
        if !skills.contains(skill) {
            return Err(Refused::Decision(None));
        }
        let known =
            systems::helpers::get_component_mut::<SkillSet>(&mut engine_state.world, entity);
        // A skill chosen again keeps its Expertise
        if level == ProficiencyLevel::Proficient
            && known
                .get(skill)
                .proficiency()
                .is_some_and(|held| *held.level() == ProficiencyLevel::Expertise)
        {
            continue;
        }
        let proficiency = Proficiency::new(level, source.clone());
        // One that may be taken back leaves the skill's own beside it
        if matches!(source, ModifierSource::FeatRepeatable(..)) {
            known.get_mut(skill).add_granted_proficiency(proficiency);
            continue;
        }
        known.set_proficiency(skill, proficiency);
    }
    Ok(Vec::new())
}

fn set_ability_scores(
    engine_state: &mut EngineState,
    entity: Entity,
    score_point_cost: &HashMap<u8, u8>,
    num_points: u8,
    distribution: &AbilityScoreDistribution,
) -> Result<Vec<LevelUpPrompt>, Refused> {
    if distribution.scores.len() != Ability::iter().count() {
        return Err(Refused::Decision(None));
    }

    if distribution
        .scores
        .values()
        .any(|&score| !score_point_cost.contains_key(&score))
    {
        return Err(Refused::Decision(None));
    }

    let total_cost = distribution
        .scores
        .values()
        .map(|score| *score_point_cost.get(score).expect("Invalid ability score"))
        .sum::<u8>();
    if total_cost != num_points {
        return Err(Refused::Decision(None));
    }

    let ability_score_set =
        systems::helpers::get_component_mut::<AbilityScoreMap>(&mut engine_state.world, entity);
    for (ability, score) in &distribution.scores {
        let mut final_score = *score as i32;
        if *ability == distribution.plus_2_bonus {
            final_score += 2;
        } else if *ability == distribution.plus_1_bonus {
            final_score += 1;
        }
        ability_score_set.set(*ability, AbilityScore::new(*ability, final_score));
    }

    // The level was gained before the scores were set, so its Hit Points
    // don't have the Constitution modifier yet
    systems::health::update_hit_points(&mut engine_state.world, entity);
    Ok(Vec::new())
}

fn improve_ability_scores(
    engine_state: &mut EngineState,
    entity: Entity,
    feat: &FeatId,
    abilities: &HashSet<Ability>,
    (budget, max_score): (u8, u8),
    decision_points: &HashMap<Ability, u8>,
) -> Result<Vec<LevelUpPrompt>, Refused> {
    if decision_points.values().sum::<u8>() != budget {
        return Err(Refused::Decision(None));
    }

    let ability_score_set =
        systems::helpers::get_component_mut::<AbilityScoreMap>(&mut engine_state.world, entity);

    for (ability, bonus) in decision_points {
        if !abilities.contains(ability) {
            return Err(Refused::Decision(None));
        }
        let current_score = ability_score_set.get(ability).total() as u8;
        if current_score + bonus > max_score {
            return Err(Refused::Decision(None));
        }

        // TODO: Not sure what the best way to apply the points is
        ability_score_set.add_modifier(
            ability,
            // Since some feats are repeatable, we can't use the same source
            // every time, so we'll have to make it unique
            ModifierSource::FeatRepeatable(feat.clone(), Uuid::new_v4()),
            *bonus as i32,
        );
    }

    // A higher Constitution raises the Hit Points of every level gained
    systems::health::update_hit_points(&mut engine_state.world, entity);
    // A higher Charisma gives a Bard one more Bardic Inspiration
    systems::resources::recount_by_ability(&mut engine_state.world, entity, None);
    Ok(Vec::new())
}

/// Whether the prompt allows `swaps` (old spell, new spell), all of them, before any is made:
/// each gives up one of `spells` for one of `options` of its kind, none twice, and no more than
/// `replacements` levelled spells and `cantrips` cantrips change
fn check_swaps(
    swaps: &[(SpellId, SpellId)],
    (spells, options): (&[SpellId], &[SpellId]),
    (replacements, cantrips): (u8, u8),
) -> Result<(), Refused> {
    let refuse = |why: String| Err(Refused::Decision(Some(why)));
    let is_cantrip = |id: &SpellId| SpellsRegistry::get(id).is_some_and(|s| s.is_cantrip());
    let mut seen = HashSet::new();
    for (old, new) in swaps {
        if !spells.contains(old) {
            return refuse(format!("Unexpected spell to replace: {old}"));
        }
        if !options.contains(new) {
            return refuse(format!("Unexpected spell to add: {new}"));
        }
        if is_cantrip(old) != is_cantrip(new) {
            return refuse(format!(
                "A cantrip is replaced with a cantrip only: {old} with {new}"
            ));
        }
        if !seen.insert(old) || !seen.insert(new) {
            return refuse(format!("One spell in two replacements: {old} with {new}"));
        }
    }
    let changed = swaps.iter().filter(|(old, _)| is_cantrip(old)).count();
    if changed > cantrips as usize || swaps.len() - changed > replacements as usize {
        return refuse(format!(
            "Expected up to {replacements} spell and {cantrips} cantrip replacements, but got {} \
             and {changed}",
            swaps.len() - changed
        ));
    }
    Ok(())
}

/// Whether a swap that allows one in all makes no more
fn check_one_in_all(swaps: &[(SpellId, SpellId)], one_in_all: bool) -> Result<(), Refused> {
    if one_in_all && swaps.len() > 1 {
        return Err(Refused::Decision(Some(format!(
            "Expected up to 1 replacement, but got {}",
            swaps.len()
        ))));
    }
    Ok(())
}

fn replace_spells(
    engine_state: &mut EngineState,
    entity: Entity,
    source: &SpellSource,
    swaps: &[(SpellId, SpellId)],
) -> Result<Vec<LevelUpPrompt>, Refused> {
    for (old, new) in swaps {
        let spellbook =
            systems::helpers::get_component_mut::<Spellbook>(&mut engine_state.world, entity);
        let source = &at_the_level_of(spellbook, old, source);
        systems::spellbook::give_up(spellbook, old, source)
            .map_err(|e| Refused::Decision(Some(format!("Failed to remove spell {old}: {e:?}"))))?;
        learn_spell(engine_state, entity, new, source)?;
    }
    Ok(Vec::new())
}

/// Changes a feat of an earlier choice for another, or keeps what was chosen
fn replace_feat(
    engine_state: &mut EngineState,
    entity: Entity,
    (feats, options): (&[FeatId], &[FeatId]),
    change: &Option<(FeatId, FeatId)>,
) -> Result<Vec<LevelUpPrompt>, Refused> {
    let Some((old, new)) = change else {
        return Ok(Vec::new());
    };
    if !feats.contains(old) {
        return Err(Refused::Decision(Some(format!(
            "Unexpected feat to replace: {old}"
        ))));
    }
    if !options.contains(new) {
        return Err(Refused::Decision(Some(format!(
            "Unexpected feat to take: {new}"
        ))));
    }
    systems::feats::replace_feat(engine_state, entity, old, new)
        .map_err(|e| Refused::Decision(Some(format!("Failed to replace {old}: {e:?}"))))
}

/// The source of the spell that takes `old`'s place: a granted spell is cast at the level `old`
/// was granted at, 0 for a cantrip and 1 for Magic Initiate's spell
fn at_the_level_of(spellbook: &Spellbook, old: &SpellId, source: &SpellSource) -> SpellSource {
    match source {
        SpellSource::Granted { source, level } => {
            let held = spellbook.granted_spell_set(source);
            let level = held.and_then(|set| set.spells.get(old)).unwrap_or(level);
            SpellSource::Granted {
                source: source.clone(),
                level: *level,
            }
        }
        SpellSource::Class(_) => source.clone(),
    }
}

#[derive(Debug, Clone)]
pub enum ApplyLevelUpError {
    InvalidDecision {
        level: u8,
        error: LevelUpPromptError,
    },
    Incomplete {
        level: u8,
        pending_prompts: Vec<LevelUpPrompt>,
    },
}

/// The skills an Expertise prompt offers: those it may give Expertise in, only `among` when
/// it names any
fn among_or_all(skills: &HashSet<Skill>, among: &HashSet<Skill>) -> HashSet<Skill> {
    if among.is_empty() {
        skills.clone()
    } else {
        skills.intersection(among).copied().collect()
    }
}

/// The skills `entity` is proficient in and has no Expertise in: what an Expertise
/// prompt offers
pub fn expertise_skills(world: &World, entity: Entity) -> HashSet<Skill> {
    let skills = systems::helpers::get_component::<SkillSet>(world, entity);
    Skill::iter()
        .filter(|skill| {
            skills
                .get(skill)
                .proficiency()
                .is_some_and(|proficiency| *proficiency.level() == ProficiencyLevel::Proficient)
        })
        .collect()
}

/// Those of `skills` that `entity` is not proficient in; half a Proficiency Bonus (Jack of
/// All Trades) is no proficiency
fn skills_lacked(world: &World, entity: Entity, skills: &HashSet<Skill>) -> HashSet<Skill> {
    let known = systems::helpers::get_component::<SkillSet>(world, entity);
    skills
        .iter()
        .filter(|skill| {
            known
                .get(skill)
                .proficiency()
                .is_none_or(|proficiency| *proficiency.level() == ProficiencyLevel::Half)
        })
        .copied()
        .collect()
}

/// Replays `decisions` level by level. On an error the character is left with
/// whatever levels were applied before it.
pub fn apply_level_up_decision(
    engine_state: &mut EngineState,
    entity: Entity,
    levels: u8,
    decisions: &Vec<LevelUpDecision>,
) -> Result<(), ApplyLevelUpError> {
    let mut decisions = decisions.clone();

    for level in 1..=levels {
        let mut level_up_session = LevelUpSession::new(&engine_state.world, entity);

        // Some of the responses are identical, e.g. selecting the same class
        // multiple times. Using retain would therefore remove all of them,
        // so we need to track the indices of the used responses.
        let mut used_indices = Vec::new();
        for (i, decision) in decisions.iter().enumerate() {
            match level_up_session.advance(engine_state, decision) {
                Ok(_) | Err(LevelUpPromptError::MissingChoiceForDecision { .. }) => {
                    // This is expected to happen since the responses cover all
                    // levels, but the session only advances one level at a time.
                    used_indices.push(i);
                    if level_up_session.is_complete() {
                        break;
                    }
                }
                Err(error) => return Err(ApplyLevelUpError::InvalidDecision { level, error }),
            }
        }

        // Remove the used responses from the list
        for index in used_indices.iter().rev() {
            decisions.remove(*index);
        }

        if !level_up_session.is_complete() {
            return Err(ApplyLevelUpError::Incomplete {
                level,
                pending_prompts: level_up_session.pending_prompts().clone(),
            });
        }
    }

    Ok(())
}

pub struct LevelUpGains {
    pub hit_points: HitPoints,
    pub actions: Vec<ActionId>,
    pub effects: Vec<EffectId>,
    pub resources: Vec<(ResourceId, ResourceBudgetKind, ResourceMergePolicy)>,
}

pub fn level_up_gains(
    world: &World,
    entity: Entity,
    class_id: &ClassId,
    level: u8,
) -> LevelUpGains {
    let class = ClassesRegistry::get(class_id).expect("Class should exist in the registry");

    let hit_points = systems::helpers::get_component_clone::<HitPoints>(world, entity);
    let mut effects = class
        .base
        .effects_by_level
        .get(&level)
        .cloned()
        .unwrap_or_default();
    let mut resources = class
        .base
        .resources_by_level
        .get(&level)
        .cloned()
        .unwrap_or_default();
    let mut actions = class
        .base
        .actions_by_level
        .get(&level)
        .cloned()
        .unwrap_or_default();

    if let Some(subclass) =
        systems::helpers::get_component::<CharacterLevels>(world, entity).subclass(class_id)
        && let Some(subclass) = class.subclass(subclass)
    {
        if let Some(subclass_effects) = subclass.base.effects_by_level.get(&level) {
            effects.extend(subclass_effects.clone());
        }
        if let Some(subclass_resources) = subclass.base.resources_by_level.get(&level) {
            resources.extend(subclass_resources.clone());
        }
        if let Some(subclass_actions) = subclass.base.actions_by_level.get(&level) {
            actions.extend(subclass_actions.clone());
        }
    }

    LevelUpGains {
        hit_points,
        actions,
        effects,
        resources,
    }
}
