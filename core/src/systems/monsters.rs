use std::fmt;

use hecs::Entity;

use crate::{
    components::{
        effects::condition_immunity::ConditionImmunities,
        faction::FactionSet,
        health::hit_points::HitPoints,
        id::{ItemId, MonsterId, Name},
        items::{
            equipment::{
                armor::{ArmorTrainingMap, ArmorType},
                loadout::TryEquipError,
                weapon::WeaponProficiencyMap,
            },
            inventory::{InventoryItemIdentifier, ItemInstance},
        },
        level::StatedExperience,
        modifier::ModifierSource,
        proficiency::Proficiency,
        resource::{
            ResourceAmount, ResourceBudgetKind, ResourceMap, ResourceMergeOperation,
            ResourceMergePolicy,
        },
        riding::TrainedMount,
        saving_throw::{SavingThrowKind, SavingThrowSet},
        skill::SkillSet,
        speed::Speed,
        spells::{spellbook::Spellbook, stat_block_spellcasting::StatBlockSpellcasting},
    },
    engine::engine_state::EngineState,
    entities::{common::spawn_bundle, creature::Monster},
    registry::{
        self,
        registry::{ItemsRegistry, MonstersRegistry},
        serialize::{monster::MonsterDefinition, quantity::LengthExpressionDefinition},
    },
    systems::{self, inventory::InventoryEquipError},
};

#[derive(Debug, Clone, PartialEq)]
pub enum SpawnMonsterError {
    UnknownMonster(MonsterId),
    InvalidSpeed { monster: MonsterId, message: String },
    Equip { item: ItemId, error: TryEquipError },
}

impl fmt::Display for SpawnMonsterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SpawnMonsterError::UnknownMonster(id) => write!(f, "Unknown monster {}", id),
            SpawnMonsterError::InvalidSpeed { monster, message } => {
                write!(f, "Invalid speed for {}: {}", monster, message)
            }
            SpawnMonsterError::Equip { item, error } => {
                write!(f, "Failed to equip {}: {:?}", item, error)
            }
        }
    }
}

impl std::error::Error for SpawnMonsterError {}

/// Spawns the monster with the stat block `monster_id` from the registry: its
/// numbers, its gear (see [`equip_gear`]), its
/// skill and saving throw proficiencies, its spells and its permanent effects, at full Hit
/// Points. It is controlled by the stat block's AI (the random one if it names
/// none) until the caller says otherwise. Nothing is left in the world if
/// spawning fails.
pub fn spawn(
    engine_state: &mut EngineState,
    monster_id: &MonsterId,
) -> Result<Entity, SpawnMonsterError> {
    spawn_at(engine_state, monster_id, None)
}

/// [`spawn`], into the reserved entity `id` when there is one
/// ([`EntityTemplate`](crate::entities::common::EntityTemplate)).
pub fn spawn_at(
    engine_state: &mut EngineState,
    monster_id: &MonsterId,
    id: Option<Entity>,
) -> Result<Entity, SpawnMonsterError> {
    let definition = MonstersRegistry::get(monster_id)
        .ok_or_else(|| SpawnMonsterError::UnknownMonster(monster_id.clone()))?;
    spawn_definition_at(engine_state, definition, id)
}

/// [`spawn_at`] from a stat block that needn't be in the registry, e.g. one
/// loaded from another registry root. Its references must be in the registry.
pub fn spawn_definition_at(
    engine_state: &mut EngineState,
    definition: &MonsterDefinition,
    id: Option<Entity>,
) -> Result<Entity, SpawnMonsterError> {
    let monster_id = &definition.id;

    let length = |speed: &LengthExpressionDefinition| {
        speed
            .evaluate_without_variables()
            .map_err(|error| SpawnMonsterError::InvalidSpeed {
                monster: monster_id.clone(),
                message: format!("{:?}", error),
            })
    };
    let speed = length(&definition.speed)?;
    let fly_speed = definition.fly_speed.as_ref().map(length).transpose()?;

    let monster = Monster::new(
        Name::new(definition.name.clone()),
        definition
            .brain
            .clone()
            .unwrap_or_else(|| registry::ai::RANDOM_CONTROLLER_ID.clone()),
        definition.challenge_rating.clone(),
        HitPoints::new(definition.hit_points.average),
        definition.size.clone(),
        definition.creature_type.clone(),
        Speed::new(speed).with_fly_speed(fly_speed),
        (&definition.abilities).into(),
        definition.factions.iter().cloned().collect::<FactionSet>(),
    );
    let entity = spawn_bundle(engine_state, monster, id);

    if let Err(error) = fill_in(engine_state, entity, definition) {
        let _ = engine_state.despawn(entity);
        return Err(error);
    }

    Ok(entity)
}

fn fill_in(
    engine_state: &mut EngineState,
    entity: Entity,
    definition: &MonsterDefinition,
) -> Result<(), SpawnMonsterError> {
    let source = ModifierSource::Custom(format!("{} stat block", definition.name));

    if !definition.condition_immunities.is_empty() {
        engine_state
            .world
            .insert_one(
                entity,
                ConditionImmunities(definition.condition_immunities.clone()),
            )
            .expect("the monster was just spawned");
    }
    if let Some(experience) = definition.experience {
        engine_state
            .world
            .insert_one(entity, StatedExperience(experience))
            .expect("the monster was just spawned");
    }

    if definition.trained_mount {
        engine_state
            .world
            .insert_one(entity, TrainedMount)
            .expect("the monster was just spawned");
    }

    {
        let skills =
            systems::helpers::get_component_mut::<SkillSet>(&mut engine_state.world, entity);
        for (skill, level) in &definition.skills {
            skills.set_proficiency(skill, Proficiency::new(*level, source.clone()));
        }
    }
    {
        let saving_throws =
            systems::helpers::get_component_mut::<SavingThrowSet>(&mut engine_state.world, entity);
        for (ability, level) in &definition.saving_throws {
            saving_throws.set_proficiency(
                &SavingThrowKind::Ability(*ability),
                Proficiency::new(*level, source.clone()),
            );
        }
    }

    equip_gear(engine_state, entity, &definition.gear, &source)?;

    for action in &definition.actions {
        systems::actions::add_action(&mut engine_state.world, entity, action);
    }

    if let Some(spellcasting) = &definition.spellcasting {
        add_spellcasting(engine_state, entity, spellcasting, &source);
    }

    systems::effects::add_permanent_effects(
        engine_state,
        entity,
        &definition.effects,
        &source,
        None,
    );

    let _ = systems::health::heal_full(&mut engine_state.world, entity);

    Ok(())
}

/// Gives a monster the spells of its stat block, with every use a day unspent
fn add_spellcasting(
    engine_state: &mut EngineState,
    entity: Entity,
    spellcasting: &StatBlockSpellcasting,
    source: &ModifierSource,
) {
    let resources =
        systems::helpers::get_component_mut::<ResourceMap>(&mut engine_state.world, entity);
    for uses in spellcasting
        .spells
        .iter()
        .filter_map(|spell| spell.uses.as_ref())
    {
        resources
            .add(
                uses.resource.clone(),
                ResourceBudgetKind::from_amount(
                    &ResourceAmount::Flat(uses.per_day),
                    source.clone(),
                ),
                // Spells that share their uses share one budget
                &ResourceMergePolicy {
                    current_uses: ResourceMergeOperation::Replace,
                    max_uses: ResourceMergeOperation::Replace,
                },
            )
            .expect("a stat block's spell uses are a flat resource");
    }
    systems::helpers::get_component_mut::<Spellbook>(&mut engine_state.world, entity)
        .set_stat_block(spellcasting.clone());
}

/// Gives a monster its stat block's `gear`, in order, with training in each armour
/// and proficiency with each weapon. Each item is carried, then equipped into a free
/// slot when one fits it: an item that finds no free slot never displaces one
/// equipped before it, and one that can't be equipped at all stays carried. An
/// unknown item id fails, leaving the items before it in place: [`spawn`] then
/// despawns the monster, a direct caller rolls nothing back. `entity` must be a
/// creature (inventory, loadout, training and proficiency maps), or this panics.
pub fn equip_gear(
    engine_state: &mut EngineState,
    entity: Entity,
    gear: &[ItemId],
    source: &ModifierSource,
) -> Result<(), SpawnMonsterError> {
    for item_id in gear {
        let Some(item) = ItemsRegistry::get(item_id) else {
            return Err(SpawnMonsterError::Equip {
                item: item_id.clone(),
                error: TryEquipError::ItemDoesNotExist {
                    item: item_id.clone(),
                },
            });
        };
        // Monsters are trained in their armour and proficient with their weapons,
        // the carried ones too: the stat block lists them.
        match item {
            ItemInstance::Armor(armor) => {
                systems::helpers::get_component_mut::<ArmorTrainingMap>(
                    &mut engine_state.world,
                    entity,
                )
                .set_proficient(armor.armor_type.clone(), source.clone());
            }
            ItemInstance::Shield(_) => {
                systems::helpers::get_component_mut::<ArmorTrainingMap>(
                    &mut engine_state.world,
                    entity,
                )
                .set_proficient(ArmorType::Shield, source.clone());
            }
            ItemInstance::Weapon(weapon) => {
                systems::helpers::get_component_mut::<WeaponProficiencyMap>(
                    &mut engine_state.world,
                    entity,
                )
                .set_proficient(weapon.category().clone(), source.clone());
            }
            _ => {}
        }

        // Carried first, then equipped from the inventory when a slot is free: an
        // item with no free slot left (a third dagger) never displaces one equipped
        // before it, and one that can't be equipped at all (a potion) stays carried
        let index = systems::inventory::add_item(&mut engine_state.world, entity, item_id.clone());
        if !systems::loadout::can_equip(&engine_state.world, entity, item_id) {
            continue;
        }
        match systems::inventory::equip(
            engine_state,
            entity,
            &InventoryItemIdentifier::Index(index),
        ) {
            Ok(()) => {}
            Err(InventoryEquipError::TryEquipError(error)) => {
                return Err(SpawnMonsterError::Equip {
                    item: item_id.clone(),
                    error,
                });
            }
            Err(error) => unreachable!("{item_id} was just added at {index}: {error:?}"),
        }
    }
    Ok(())
}
