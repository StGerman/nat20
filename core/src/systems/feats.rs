use hecs::{Entity, World};

use crate::{
    components::{
        id::{ClassId, FeatId},
        items::equipment::{armor::ArmorTrainingMap, weapon::WeaponProficiencyMap},
        level_up::LevelUpPrompt,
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
