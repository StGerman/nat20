use hecs::{Entity, Ref, World};

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::{
            action::{ActionAttackKind, ActionContext},
            targeting::TargetingRange,
        },
        damage::DamageRoll,
        id::{EntityIdentifier, ItemId},
        items::equipment::{
            armor::{ArmorClass, ArmorType},
            loadout::{Loadout, TryEquipError},
            slots::EquipmentSlot,
            weapon::{MELEE_RANGE_DEFAULT, Weapon, WeaponItemProficiencyMap, WeaponProficiencyMap},
        },
        items::inventory::ItemInstance,
        modifier::{ModifierMap, ModifierSource},
        proficiency::Proficiency,
        riding::TrainedMount,
        species::CreatureType,
    },
    engine::{
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    registry::registry::ItemsRegistry,
    systems,
};

pub fn loadout(world: &World, entity: Entity) -> Ref<'_, Loadout> {
    systems::helpers::get_component::<Loadout>(world, entity)
}

pub fn loadout_mut(world: &mut World, entity: Entity) -> &mut Loadout {
    systems::helpers::get_component_mut::<Loadout>(world, entity)
}

pub fn equip_in_slot(
    engine_state: &mut EngineState,
    entity: Entity,
    slot: &EquipmentSlot,
    item_id: &ItemId,
) -> Result<Vec<ItemId>, TryEquipError> {
    if !fits(&engine_state.world, entity, item_id) {
        let item = item_id.clone();
        return Err(TryEquipError::DoesNotFit { item });
    }
    let unequipped_items =
        loadout_mut(&mut engine_state.world, entity).equip_in_slot(slot, item_id)?;

    update_equipment_effects(engine_state, entity, item_id, unequipped_items)
}

pub fn equip(
    engine_state: &mut EngineState,
    entity: Entity,
    item_id: &ItemId,
) -> Result<Vec<ItemId>, TryEquipError> {
    if !fits(&engine_state.world, entity, item_id) {
        let item = item_id.clone();
        return Err(TryEquipError::DoesNotFit { item });
    }
    let unequipped_items = loadout_mut(&mut engine_state.world, entity).equip(item_id)?;

    update_equipment_effects(engine_state, entity, item_id, unequipped_items)
}

fn update_equipment_effects(
    engine_state: &mut EngineState,
    entity: Entity,
    equipped_item_id: &ItemId,
    unequipped_items: Vec<ItemId>,
) -> Result<Vec<ItemId>, TryEquipError> {
    for unequipped_item in &unequipped_items {
        taken_off(engine_state, entity, unequipped_item);
    }

    if let Some(equipped_item) = ItemsRegistry::get(&equipped_item_id) {
        // An item that requires attunement works only for a creature attuned to it
        if systems::attunement::works_for(&engine_state.world, entity, equipped_item_id) {
            systems::effects::add_permanent_effects(
                engine_state,
                entity,
                equipped_item.effects(),
                &ModifierSource::Item(equipped_item_id.clone()),
                None,
            );
        }
        equipment_changed_event(engine_state, entity, equipped_item_id.clone(), true);
    }

    Ok(unequipped_items)
}

pub fn unequip(
    engine_state: &mut EngineState,
    entity: Entity,
    slot: &EquipmentSlot,
) -> Option<ItemId> {
    let unequipped_item = loadout_mut(&mut engine_state.world, entity).unequip(slot);
    if let Some(item) = &unequipped_item {
        taken_off(engine_state, entity, item);
    }
    unequipped_item
}

/// What an item leaves behind as it comes out of its slot: its own effects end, and so
/// does a spell cast from it that lasts only while it is worn
fn taken_off(engine_state: &mut EngineState, entity: Entity, item: &ItemId) {
    systems::effects::remove_effects_by_source(
        engine_state,
        entity,
        &ModifierSource::Item(item.clone()),
    );
    systems::item_spells::end_with_item(engine_state, entity, item);
    equipment_changed_event(engine_state, entity, item.clone(), false);
}

fn equipment_changed_event(
    engine_state: &mut EngineState,
    entity: Entity,
    item: ItemId,
    equipped: bool,
) {
    engine_state.process_event(Event::new(EventKind::EquipmentChanged {
        entity: EntityIdentifier::from_world(&engine_state.world, entity),
        item,
        equipped,
    }));
}

/// Whether the creature wears no armor; clothes are none
pub fn is_unarmored(world: &World, entity: Entity) -> bool {
    world.get::<&Loadout>(entity).is_ok_and(|loadout| {
        loadout
            .armor()
            .is_none_or(|armor| armor.armor_type == ArmorType::Clothing)
    })
}

pub fn armor_class(engine_state: &EngineState, entity: Entity) -> ArmorClass {
    loadout(&engine_state.world, entity).armor_class(engine_state, entity)
}

pub fn can_equip(world: &World, entity: Entity, item: &ItemId) -> bool {
    fits(world, entity, item) && loadout(world, entity).can_equip(item)
}

/// Whether the item, if it is armor, is cut for a creature of that build: "Barding is armor built
/// for an animal"
fn fits(world: &World, entity: Entity, item: &ItemId) -> bool {
    let Some(ItemInstance::Armor(armor)) = ItemsRegistry::get(item) else {
        return true;
    };
    let is_mount = world.get::<&TrainedMount>(entity).is_ok();
    let is_beast = world
        .get::<&CreatureType>(entity)
        .is_ok_and(|kind| *kind == CreatureType::Beast);
    if armor.barding {
        is_mount || is_beast
    } else {
        !is_mount || armor.armor_type == ArmorType::Clothing
    }
}

pub fn weapon_damage_roll(world: &World, entity: Entity, slot: &EquipmentSlot) -> DamageRoll {
    loadout(world, entity).weapon_damage_roll(world, entity, slot)
}

pub fn attack_damage_roll(world: &World, entity: Entity, context: &ActionContext) -> DamageRoll {
    loadout(world, entity).damage_roll_from_context(world, entity, context)
}

pub fn attack_targeting_range(
    world: &World,
    entity: Entity,
    context: &ActionContext,
) -> TargetingRange {
    let loadout = loadout(world, entity);
    let attack = context
        .attack
        .as_ref()
        .expect("Attack targeting requires an attack context");

    match attack.kind {
        // Only a weapon with the Thrown property is thrown, at its Thrown range
        ActionAttackKind::ThrownWeapon => loadout
            .context_weapon(context)
            .thrown_range()
            .expect("No thrown weapon equipped in the specified slot")
            .clone(),
        ActionAttackKind::MeleeWeapon | ActionAttackKind::RangedWeapon => {
            loadout.context_weapon(context).range().clone()
        }
        ActionAttackKind::Unarmed => MELEE_RANGE_DEFAULT.clone(),
    }
}

/// `ability` in place of the Strength or Dexterity in an attack's `modifiers`, when its modifier
/// is the higher: Charisma with a Warlock's pact weapon, Dexterity with a Monk's Martial Arts
pub fn use_ability_if_higher(
    world: &World,
    entity: Entity,
    ability: Ability,
    modifiers: &mut ModifierMap,
) {
    let scores = systems::helpers::get_component::<AbilityScoreMap>(world, entity);
    let used = [Ability::Strength, Ability::Dexterity]
        .into_iter()
        .find(|used| modifiers.get(&ModifierSource::Ability(*used)).is_some());
    let Some(used) = used else {
        return;
    };
    let modifier = scores.ability_modifier(&ability).total();
    if modifier > scores.ability_modifier(&used).total() {
        modifiers.remove_modifier(&ModifierSource::Ability(used));
        modifiers.add_modifier(ModifierSource::Ability(ability), modifier);
    }
}

/// The creature's proficiency with `weapon`: by its category, or by name, a magic weapon by the
/// one it is made from
pub fn weapon_proficiency(world: &World, entity: Entity, weapon: &Weapon) -> Option<Proficiency> {
    systems::helpers::get_component::<WeaponProficiencyMap>(world, entity)
        .proficiency(weapon.category())
        .or_else(|| {
            let named = world.get::<&WeaponItemProficiencyMap>(entity).ok()?;
            named
                .categories()
                .find(|named_weapon| weapon.is_a(named_weapon))
                .and_then(|named_weapon| named.proficiency(named_weapon))
        })
}
