use hecs::{Entity, World};
use strum::IntoEnumIterator;
use uuid::Uuid;

use crate::{
    components::{
        class::Class,
        feat::{FeatCategory, FeatGiven, FeatsGiven},
        id::{ClassId, FeatId},
        items::equipment::{armor::ArmorTrainingMap, weapon::WeaponProficiencyMap},
        level::CharacterLevels,
        level_up::{ChoiceItem, ChoiceSpec, LevelUpPrompt},
        modifier::ModifierSource,
        skill::{Skill, SkillSet},
        spells::spellbook::{GrantedSpellSource, Spellbook},
    },
    engine::engine_state::EngineState,
    registry::registry::{ClassesRegistry, FeatsRegistry},
    systems,
};

#[derive(Debug, Clone)]
pub enum FeatError {
    RegistryMissing(String),
    PrequisiteNotMet { feat_id: FeatId, entity: Entity },
    AlreadyHasUnrepeatableFeat { feat_id: FeatId, entity: Entity },
    NotHeld { feat_id: FeatId, entity: Entity },
}

pub fn feats(world: &World, entity: Entity) -> hecs::Ref<'_, Vec<FeatId>> {
    systems::helpers::get_component::<Vec<FeatId>>(world, entity)
}

pub fn feats_mut(world: &mut World, entity: Entity) -> &mut Vec<FeatId> {
    systems::helpers::get_component_mut::<Vec<FeatId>>(world, entity)
}

/// Whether a class of the creature's has given it the Fighting Style feature: a choice that
/// offers styles, at a level it has reached. What it took there may be no style (the Ranger's
/// Druidic Warrior)
pub fn has_fighting_style(world: &World, entity: Entity) -> bool {
    let offers_a_style = |prompt: &LevelUpPrompt| {
        matches!(prompt, LevelUpPrompt::Choice(spec) if spec.options.iter().any(|item| {
            matches!(item, ChoiceItem::Feat(id) if FeatsRegistry::get(id)
                .is_some_and(|feat| feat.category() == Some(FeatCategory::FightingStyle)))
        }))
    };
    let levels = systems::helpers::get_component::<CharacterLevels>(world, entity);
    levels.all_classes().iter().any(|(id, progression)| {
        ClassesRegistry::get(id).is_some_and(|class| {
            let prompts = &class.base().prompts_by_level;
            prompts
                .iter()
                .filter(|(level, _)| **level <= progression.level())
                .any(|(_, asked)| asked.iter().any(offers_a_style))
        })
    })
}

pub fn can_acquire_feat(world: &World, entity: Entity, feat_id: &FeatId) -> Result<(), FeatError> {
    let feat = FeatsRegistry::get(feat_id);
    if feat.is_none() {
        return Err(FeatError::RegistryMissing(feat_id.to_string()));
    }

    let feat = feat.unwrap();

    if !feat.meets_prerequisite(world, entity) {
        return Err(FeatError::PrequisiteNotMet {
            feat_id: feat.id().clone(),
            entity,
        });
    }

    if !feat.is_repeatable() && feats(world, entity).contains(feat_id) {
        return Err(FeatError::AlreadyHasUnrepeatableFeat {
            feat_id: feat.id().clone(),
            entity,
        });
    }

    Ok(())
}

/// The swaps a new level in `class` brings by the feats the creature holds already: one spell of
/// each feat that lets its holder change one (Magic Initiate at any level, Druidic Warrior at a
/// Ranger's). A feat taken at this level has just had its spells chosen
pub fn spell_changes_at_a_level(
    world: &World,
    entity: Entity,
    class: &ClassId,
) -> Vec<LevelUpPrompt> {
    feats(world, entity)
        .iter()
        .filter(|id| {
            FeatsRegistry::get(id).is_some_and(|feat| feat.changes_a_spell_at_a_level_of(class))
        })
        .map(|id| LevelUpPrompt::feat_spell_replacement(world, entity, id))
        .collect()
}

/// The changes of a chosen feat that `level` in `class` brings: one for each of the class's
/// changeable choices made at an earlier level. As many of the creature's feats may be given up
/// as the choice gave, the first it took: a Fighting Style taken later with the feat of level 4
/// is not the one the Fighter's feature gave
pub fn feat_changes_at_a_level(
    world: &World,
    entity: Entity,
    class: &Class,
    level: u8,
) -> Vec<LevelUpPrompt> {
    let mut choices: Vec<&String> = class.changeable_choices.iter().collect();
    choices.sort();
    choices
        .into_iter()
        .filter_map(|choice| feat_change(world, entity, class, choice, level))
        .collect()
}

/// The change of one feat each of the creature's classes allows after a Long Rest, sorted by class
/// id. Whether the creature did finish one is the caller's to know
pub fn feat_changes_after_a_long_rest(world: &World, entity: Entity) -> Vec<LevelUpPrompt> {
    let levels = systems::helpers::get_component::<CharacterLevels>(world, entity);
    let mut classes: Vec<_> = levels.all_classes().iter().collect();
    classes.sort_by_key(|(class, _)| *class);
    classes
        .into_iter()
        .filter_map(|(class, progression)| {
            let class = ClassesRegistry::get(class)?;
            let choices = &class.choices_changed_after_a_long_rest;
            let level = progression.level();
            let label = choices
                .iter()
                .find_map(|choice| Some(asked(class, choice, level).first()?.1.label.clone()))?;
            let mut listed: Vec<FeatId> = Vec::new();
            for feat in choices.iter().flat_map(|id| offered(class, id, level)) {
                if !listed.contains(&feat) {
                    listed.push(feat);
                }
            }
            let held = feats(world, entity);
            let (feats, mut options): (Vec<_>, Vec<_>) =
                listed.into_iter().partition(|feat| held.contains(feat));
            options.retain(|feat| can_acquire_feat(world, entity, feat).is_ok());
            (!feats.is_empty() && !options.is_empty()).then(|| LevelUpPrompt::ReplaceFeat {
                choice: choices[0].clone(),
                label,
                feats,
                options,
            })
        })
        .collect()
}

/// Every time `class` asks `choice` up to `level`, with the level it does
fn asked<'a>(class: &'a Class, choice: &str, level: u8) -> Vec<(u8, &'a ChoiceSpec)> {
    let mut asked: Vec<(u8, &ChoiceSpec)> = class
        .base
        .prompts_by_level
        .iter()
        .filter(|(at, _)| **at <= level)
        .flat_map(|(at, prompts)| prompts.iter().map(|prompt| (*at, prompt)))
        .filter_map(|(at, prompt)| match prompt {
            LevelUpPrompt::Choice(spec) if spec.id == choice => Some((at, spec)),
            _ => None,
        })
        .collect();
    asked.sort_by_key(|(at, _)| *at);
    asked
}

/// The feats `class` offers by `level` for `choice`, by its latest list
fn offered(class: &Class, choice: &str, level: u8) -> Vec<FeatId> {
    let latest = asked(class, choice, level);
    let options = latest.last().map_or(&[][..], |(_, spec)| &spec.options);
    options
        .iter()
        .filter_map(|item| match item {
            ChoiceItem::Feat(feat) => Some(feat.clone()),
            _ => None,
        })
        .collect()
}

/// What a feat of `choice` can be changed for now: those the class offers by `level` that the
/// creature can take
pub fn feat_change_options(
    world: &World,
    entity: Entity,
    class: &Class,
    choice: &str,
    level: u8,
) -> Vec<FeatId> {
    let mut options = offered(class, choice, level);
    options.retain(|feat| can_acquire_feat(world, entity, feat).is_ok());
    options
}

/// The change of one feat picked in `choice` before `level`, if there is one to give up and one
/// to take
fn feat_change(
    world: &World,
    entity: Entity,
    class: &Class,
    choice: &str,
    level: u8,
) -> Option<LevelUpPrompt> {
    let earlier: Vec<&ChoiceSpec> = asked(class, choice, level)
        .into_iter()
        .filter(|(at, _)| *at < level)
        .map(|(_, spec)| spec)
        .collect();
    let label = earlier.last()?.label.clone();
    let picks: usize = earlier.iter().map(|spec| spec.picks as usize).sum();
    let offered = offered(class, choice, level);
    let mut held: Vec<FeatId> = Vec::new();
    for feat in feats(world, entity)
        .iter()
        .filter(|feat| offered.contains(feat))
        .take(picks)
    {
        // Lessons of the First Ones may be held twice
        if !held.contains(feat) {
            held.push(feat.clone());
        }
    }
    held.retain(|feat| !another_needs(world, entity, feat));
    let options = feat_change_options(world, entity, class, choice, level);
    (!held.is_empty() && !options.is_empty()).then(|| LevelUpPrompt::ReplaceFeat {
        choice: choice.to_string(),
        label,
        feats: held,
        options,
    })
}

/// Whether the creature has a feat it would no longer qualify for without `feat`: "You can't
/// replace an invocation if it's a prerequisite for another invocation that you have"
fn another_needs(world: &World, entity: Entity, feat: &FeatId) -> bool {
    let others: Vec<FeatId> = feats(world, entity)
        .iter()
        .filter(|held| *held != feat)
        .cloned()
        .collect();
    let lost = |id: &FeatId| {
        FeatsRegistry::get(id).is_some_and(|other| !other.meets_prerequisite(world, entity))
    };
    let lost_already = others.iter().filter(|id| lost(id)).count();
    without(world, entity, feat, || {
        others.iter().filter(|id| lost(id)).count() > lost_already
    })
}

/// What `asks` answers while the creature is without one `feat`
fn without<T>(world: &World, entity: Entity, feat: &FeatId, asks: impl FnOnce() -> T) -> T {
    let list = || world.get::<&mut Vec<FeatId>>(entity);
    let place = last_place(&feats(world, entity), feat);
    if let (Some(place), Ok(mut held)) = (place, list()) {
        held.remove(place);
    }
    let answer = asks();
    if let (Some(place), Ok(mut held)) = (place, list()) {
        held.insert(place, feat.clone());
    }
    answer
}

/// Where `feat` stands in `feats`, the last time it was taken
fn last_place(feats: &[FeatId], feat: &FeatId) -> Option<usize> {
    feats.iter().rposition(|held| held == feat)
}

/// Takes `old` from the creature with all it gave, and gives it `new` in its place
pub fn replace_feat(
    engine_state: &mut EngineState,
    entity: Entity,
    old: &FeatId,
    new: &FeatId,
) -> Result<Vec<LevelUpPrompt>, FeatError> {
    let world = &engine_state.world;
    without(world, entity, old, || can_acquire_feat(world, entity, new))?;
    let place = remove_feat(engine_state, entity, old)?;

    let prompts = add_feat(engine_state, entity, new)?;
    // The order tells which feats the class's choice gave
    let held = feats_mut(&mut engine_state.world, entity);
    if let Some(taken) = held.pop() {
        held.insert(place, taken);
    }
    Ok(prompts)
}

/// Takes `feat` from the creature, the last one taken if it has more: its effects, training and
/// proficiencies, the spells chosen for it, and the feat its choice gave. Returns the place it
/// had in the list
fn remove_feat(
    engine_state: &mut EngineState,
    entity: Entity,
    feat: &FeatId,
) -> Result<usize, FeatError> {
    let place = last_place(&feats(&engine_state.world, entity), feat).ok_or_else(|| {
        FeatError::NotHeld {
            feat_id: feat.clone(),
            entity,
        }
    })?;

    let source = ModifierSource::Feat(feat.clone());
    systems::effects::remove_effects_by_source(engine_state, entity, &source);
    systems::invocations::end_bond_without_the_pact(engine_state, entity);
    let world = &mut engine_state.world;
    systems::helpers::get_component_mut::<ArmorTrainingMap>(world, entity).remove_source(&source);
    systems::helpers::get_component_mut::<WeaponProficiencyMap>(world, entity)
        .remove_source(&source);
    systems::helpers::get_component_mut::<Spellbook>(world, entity)
        .granted_spells_mut()
        .remove(&GrantedSpellSource::Feat(feat.clone()));
    feats_mut(world, entity).remove(place);

    if let Some(given) = forget_given_by(world, entity, feat) {
        let skills = systems::helpers::get_component_mut::<SkillSet>(world, entity);
        for skill in Skill::iter() {
            skills.get_mut(&skill).clear_proficiency_from(&given.skills);
        }
        remove_feat(engine_state, entity, &given.feat)?;
    }
    Ok(place)
}

/// The last feat the choice of `by` gave, no longer kept as given
fn forget_given_by(world: &mut World, entity: Entity, by: &FeatId) -> Option<FeatGiven> {
    let mut given = world.get::<&mut FeatsGiven>(entity).ok()?;
    let place = given.0.iter().rposition(|given| given.by == *by)?;
    Some(given.0.remove(place))
}

/// Gives the creature the feat it chose in `choice`. If a feat it holds asked that choice, the
/// new one goes when that one does, and so do the skills chosen for it
pub fn take_chosen_feat(
    engine_state: &mut EngineState,
    entity: Entity,
    choice: &str,
    feat: &FeatId,
) -> Result<Vec<LevelUpPrompt>, FeatError> {
    let asks = |id: &&FeatId| {
        let prompts = FeatsRegistry::get(id).map_or(&[][..], |held| held.prompts());
        prompts
            .iter()
            .any(|prompt| matches!(prompt, LevelUpPrompt::Choice(spec) if spec.id == choice))
    };
    let by = feats(&engine_state.world, entity)
        .iter()
        .find(asks)
        .cloned();
    let mut prompts = add_feat(engine_state, entity, feat)?;
    let Some(by) = by else {
        return Ok(prompts);
    };

    let skills = ModifierSource::FeatRepeatable(feat.clone(), Uuid::new_v4());
    for prompt in &mut prompts {
        if let LevelUpPrompt::SkillProficiency { source, .. } = prompt {
            *source = skills.clone();
        }
    }
    let given = FeatGiven {
        by,
        feat: feat.clone(),
        skills,
    };
    let world = &mut engine_state.world;
    if let Ok(mut kept) = world.get::<&mut FeatsGiven>(entity) {
        kept.0.push(given);
        return Ok(prompts);
    }
    let _ = world.insert_one(entity, FeatsGiven(vec![given]));
    Ok(prompts)
}

pub fn add_feat(
    engine_state: &mut EngineState,
    entity: Entity,
    feat_id: &FeatId,
) -> Result<Vec<LevelUpPrompt>, FeatError> {
    let mut prompts = Vec::new();

    can_acquire_feat(&engine_state.world, entity, feat_id)?;
    let feat = FeatsRegistry::get(feat_id).unwrap();

    systems::effects::add_permanent_effects(
        engine_state,
        entity,
        feat.effects(),
        &ModifierSource::Feat(feat.id().clone()),
        None,
    );

    let source = ModifierSource::Feat(feat.id().clone());
    let armor_training =
        systems::helpers::get_component_mut::<ArmorTrainingMap>(&mut engine_state.world, entity);
    for armor_type in feat.armor_training() {
        armor_training.set_proficient(armor_type.clone(), source.clone());
    }
    let weapon_proficiencies = systems::helpers::get_component_mut::<WeaponProficiencyMap>(
        &mut engine_state.world,
        entity,
    );
    for category in feat.weapon_proficiencies() {
        weapon_proficiencies.set_proficient(category.clone(), source.clone());
    }

    prompts.extend(feat.prompts().iter().cloned());

    feats_mut(&mut engine_state.world, entity).push(feat.id().clone());

    Ok(prompts)
}
