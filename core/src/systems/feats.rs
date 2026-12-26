use hecs::{Entity, World};

use crate::{
    components::{
        class::Class,
        id::{ClassId, FeatId},
        items::equipment::{armor::ArmorTrainingMap, weapon::WeaponProficiencyMap},
        level_up::{ChoiceItem, ChoiceSpec, LevelUpPrompt},
        modifier::ModifierSource,
    },
    engine::engine_state::EngineState,
    registry::registry::FeatsRegistry,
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
        .filter_map(|choice| feat_change(world, entity, &earlier_choices(class, choice, level)))
        .collect()
}

/// Every time `class` asked `choice` below `level`
fn earlier_choices<'a>(class: &'a Class, choice: &str, level: u8) -> Vec<&'a ChoiceSpec> {
    let mut asked: Vec<(u8, &ChoiceSpec)> = class
        .base
        .prompts_by_level
        .iter()
        .filter(|(at, _)| **at < level)
        .flat_map(|(at, prompts)| prompts.iter().map(|prompt| (*at, prompt)))
        .filter_map(|(at, prompt)| match prompt {
            LevelUpPrompt::Choice(spec) if spec.id == choice => Some((at, spec)),
            _ => None,
        })
        .collect();
    asked.sort_by_key(|(at, _)| *at);
    asked.into_iter().map(|(_, spec)| spec).collect()
}

/// The change of one feat picked in `asked`, if there is one to give up and one to take
fn feat_change(world: &World, entity: Entity, asked: &[&ChoiceSpec]) -> Option<LevelUpPrompt> {
    let spec = asked.last()?;
    let offered: Vec<FeatId> = spec
        .options
        .iter()
        .filter_map(|item| match item {
            ChoiceItem::Feat(feat) => Some(feat.clone()),
            _ => None,
        })
        .collect();
    let picks: usize = asked.iter().map(|spec| spec.picks as usize).sum();
    let held: Vec<FeatId> = feats(world, entity)
        .iter()
        .filter(|feat| offered.contains(feat))
        .take(picks)
        .cloned()
        .collect();
    let options: Vec<FeatId> = offered
        .into_iter()
        .filter(|feat| can_acquire_feat(world, entity, feat).is_ok())
        .collect();
    (!held.is_empty() && !options.is_empty()).then(|| LevelUpPrompt::ReplaceFeat {
        choice: spec.id.clone(),
        label: spec.label.clone(),
        feats: held,
        options,
    })
}

/// Takes `old` from the creature, with its effects, training and proficiencies, and gives it
/// `new` in its place. What a prompt of `old` gave stays, so no such feat is changeable
pub fn replace_feat(
    engine_state: &mut EngineState,
    entity: Entity,
    old: &FeatId,
    new: &FeatId,
) -> Result<Vec<LevelUpPrompt>, FeatError> {
    can_acquire_feat(&engine_state.world, entity, new)?;
    let place = feats(&engine_state.world, entity)
        .iter()
        .position(|feat| feat == old)
        .ok_or_else(|| FeatError::NotHeld {
            feat_id: old.clone(),
            entity,
        })?;

    let source = ModifierSource::Feat(old.clone());
    systems::effects::remove_effects_by_source(engine_state, entity, &source);
    let world = &mut engine_state.world;
    systems::helpers::get_component_mut::<ArmorTrainingMap>(world, entity).remove_source(&source);
    systems::helpers::get_component_mut::<WeaponProficiencyMap>(world, entity)
        .remove_source(&source);
    feats_mut(world, entity).remove(place);

    let prompts = add_feat(engine_state, entity, new)?;
    // The order tells which feats the class's choice gave
    let held = feats_mut(&mut engine_state.world, entity);
    if let Some(taken) = held.pop() {
        held.insert(place, taken);
    }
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
