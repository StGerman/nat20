use hecs::{Entity, World};
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        id::{EntityIdentifier, ItemId},
        items::{
            equipment::{loadout::TryEquipError, slots::EquipmentSlot},
            inventory::{Inventory, InventoryItemIdentifier, ItemIdFilter, ItemInstance},
            money::{MonetaryValue, MonetaryValueError},
        },
        modifier::ModifierSource,
        vision::LightSources,
    },
    engine::{
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    entities::{
        common::EntityTemplate,
        item::{WorldItem, WorldItemTemplate},
    },
    registry::registry::ItemsRegistry,
    systems,
};

/// Where a creature is holding an item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ItemLocation {
    Inventory(InventoryItemIdentifier),
    Equipped(EquipmentSlot),
}

impl From<InventoryItemIdentifier> for ItemLocation {
    fn from(item: InventoryItemIdentifier) -> Self {
        ItemLocation::Inventory(item)
    }
}

impl From<EquipmentSlot> for ItemLocation {
    fn from(slot: EquipmentSlot) -> Self {
        ItemLocation::Equipped(slot)
    }
}

#[derive(Debug)]
pub enum TakeItemError {
    NoItemsFound(InventoryItemIdentifier),
    SlotEmpty(EquipmentSlot),
}

/// The one way an item leaves a creature. Whoever calls this owns the items
/// afterwards, and is responsible for putting them somewhere.
pub fn take(
    engine_state: &mut EngineState,
    entity: Entity,
    location: &ItemLocation,
) -> Result<Vec<ItemId>, TakeItemError> {
    if let ItemLocation::Equipped(slot) = location {
        systems::channel_divinity::leaves_the_hand(engine_state, entity, slot);
    }
    let items = take_items(engine_state, entity, location)?;
    put_out_lights(engine_state, entity, &items);
    systems::channel_divinity::end_uncarried(engine_state);
    systems::attunement::sync_carried(engine_state, entity);
    Ok(items)
}

fn take_items(
    engine_state: &mut EngineState,
    entity: Entity,
    location: &ItemLocation,
) -> Result<Vec<ItemId>, TakeItemError> {
    match location {
        ItemLocation::Inventory(item) => {
            let items = remove_item(&mut engine_state.world, entity, item.clone());
            if items.is_empty() {
                Err(TakeItemError::NoItemsFound(item.clone()))
            } else {
                Ok(items)
            }
        }

        ItemLocation::Equipped(slot) => systems::loadout::unequip(engine_state, entity, slot)
            .map(|item| vec![item])
            .ok_or_else(|| TakeItemError::SlotEmpty(slot.clone())),
    }
}

/// A light goes with its carrier (a lit Lamp, Torch or Hooded Lantern): once the creature
/// holds none of the item that lit it, the light it cast goes out. The light's effect comes
/// from the item's action; the world item on the ground casts none.
fn put_out_lights(engine_state: &mut EngineState, entity: Entity, items: &[ItemId]) {
    for item in items {
        let Some(ItemInstance::Consumable(consumable)) = ItemsRegistry::get(item) else {
            continue;
        };
        if item_count(&engine_state.world, entity, item) > 0 {
            continue;
        }
        let action = ModifierSource::Action(consumable.action.clone());
        let Ok(lights) = engine_state
            .world
            .get::<&LightSources>(entity)
            .map(|l| (*l).clone())
        else {
            continue;
        };
        systems::effects::remove_effects_by_filter(engine_state, entity, |instance| {
            instance.source == action
                && lights.contains(&ModifierSource::Effect(instance.effect_id.clone()))
        });
    }
}

/// Drops the items at the creature's feet, one world item each.
pub fn drop_item(
    engine_state: &mut EngineState,
    entity: Entity,
    location: &ItemLocation,
) -> Result<Vec<Entity>, TakeItemError> {
    let position = systems::geometry::get_foot_position(&engine_state.world, entity)
        .expect("A creature dropping an item must have a position");

    let items = take(engine_state, entity, location)?;
    Ok(items
        .into_iter()
        .map(|item| {
            WorldItemTemplate { item, position }
                .spawn(engine_state, None)
                .expect("Spawning a world item can't fail")
        })
        .collect())
}

#[derive(Debug)]
pub enum PickUpError {
    NotAWorldItem(Entity),
}

pub fn pick_up(
    engine_state: &mut EngineState,
    entity: Entity,
    world_item: Entity,
) -> Result<ItemId, PickUpError> {
    let item = engine_state
        .world
        .get::<&WorldItem>(world_item)
        .map(|world_item| world_item.item.clone())
        .map_err(|_| PickUpError::NotAWorldItem(world_item))?;

    engine_state
        .despawn(world_item)
        .expect("World item was just looked up");
    add_item(&mut engine_state.world, entity, item.clone());
    systems::attunement::sync_carried(engine_state, entity);

    engine_state.process_event(Event::new(EventKind::ItemPickedUp {
        entity: EntityIdentifier::from_world(&engine_state.world, entity),
        item: item.clone(),
    }));

    Ok(item)
}

#[derive(Debug)]
pub enum InventoryEquipError {
    TryEquipError(TryEquipError),
    NoItemsFound(InventoryItemIdentifier),
    ItemIndexOutOfBounds { index: usize, bounds: usize },
}

pub fn equip(
    engine_state: &mut EngineState,
    entity: Entity,
    item: &InventoryItemIdentifier,
) -> Result<(), InventoryEquipError> {
    let indices = match item {
        InventoryItemIdentifier::Id { id, filter } => {
            systems::helpers::get_component::<Inventory>(&engine_state.world, entity)
                .find_item(id, filter)
        }
        InventoryItemIdentifier::Index(index) => vec![*index],
    };

    if indices.is_empty() {
        return Err(InventoryEquipError::NoItemsFound(item.clone()));
    }

    let bounds = systems::helpers::get_component::<Inventory>(&engine_state.world, entity)
        .items()
        .len();
    for index in &indices {
        if *index >= bounds {
            return Err(InventoryEquipError::ItemIndexOutOfBounds {
                index: *index,
                bounds,
            });
        }
    }

    // Take everything out before equipping anything, back to front, so a removal
    // doesn't shift the indices still to be removed
    let mut inventory_items = indices
        .iter()
        .rev()
        .flat_map(|index| {
            remove_item(
                &mut engine_state.world,
                entity,
                InventoryItemIdentifier::Index(*index),
            )
        })
        .collect::<Vec<_>>();
    inventory_items.reverse();

    // Whatever doesn't end up equipped goes back in the inventory, including
    // the item that failed and the ones after it
    let mut returned_items = Vec::new();
    let mut result = Ok(());
    let mut remaining_items = inventory_items.into_iter();
    for item_id in remaining_items.by_ref() {
        match systems::loadout::equip(engine_state, entity, &item_id) {
            Ok(unequipped_items) => returned_items.extend(unequipped_items),
            Err(error) => {
                returned_items.push(item_id);
                result = Err(InventoryEquipError::TryEquipError(error));
                break;
            }
        }
    }
    returned_items.extend(remaining_items);

    for item in returned_items {
        add_item(&mut engine_state.world, entity, item);
    }

    result
}

#[derive(Debug)]
pub enum InventoryUnequipError {
    SlotEmpty(EquipmentSlot),
}

pub fn unequip(
    engine_state: &mut EngineState,
    entity: Entity,
    slot: &EquipmentSlot,
) -> Result<(), InventoryUnequipError> {
    if let Some(item_id) = systems::loadout::unequip(engine_state, entity, slot) {
        add_item(&mut engine_state.world, entity, item_id.clone());
        Ok(())
    } else {
        Err(InventoryUnequipError::SlotEmpty(slot.clone()))
    }
}

/// Adds the item and returns its index. A pack adds what it holds instead, and the
/// index is that of the last item it added (SRD 5.2.1, Equipment: a pack is
/// carried as its contents)
pub fn add_item(world: &mut World, entity: Entity, item: ItemId) -> usize {
    if let Some(ItemInstance::Pack(pack)) = ItemsRegistry::get(&item) {
        let mut last = None;
        for (count, content) in &pack.contents {
            for _ in 0..*count {
                last = Some(add_item(world, entity, content.clone()));
            }
        }
        if let Some(index) = last {
            return index;
        }
    }
    systems::helpers::get_component_mut::<Inventory>(world, entity).add_item(item)
}

pub fn remove_item(
    world: &mut World,
    entity: Entity,
    item: InventoryItemIdentifier,
) -> Vec<ItemId> {
    systems::helpers::get_component_mut::<Inventory>(world, entity).remove_item(item)
}

/// How many of this item the entity carries; none without an inventory
pub fn item_count(world: &World, entity: Entity, item: &ItemId) -> usize {
    world
        .get::<&Inventory>(entity)
        .map_or(0, |inventory| inventory.count(item))
}

/// The item an action in `item`'s context uses up: the item itself, or what it burns
/// (a Lamp's Oil)
/// Whether the item is used up by its action (a potion), not kept (a wand)
pub fn is_consumable(item: &ItemId) -> bool {
    matches!(ItemsRegistry::get(item), Some(ItemInstance::Consumable(_)))
}

pub fn spent_item(item: &ItemId) -> ItemId {
    match ItemsRegistry::get(item) {
        Some(ItemInstance::Consumable(consumable)) => consumable.spent_item().clone(),
        _ => item.clone(),
    }
}

pub fn use_up_item(world: &mut World, entity: Entity, item: &ItemId) -> bool {
    systems::helpers::get_component_mut::<Inventory>(world, entity).use_up(item)
}

pub fn add_money(world: &mut World, entity: Entity, amount: MonetaryValue) {
    systems::helpers::get_component_mut::<Inventory>(world, entity).add_money(amount);
}

pub fn remove_money(
    world: &mut World,
    entity: Entity,
    amount: MonetaryValue,
) -> Result<(), MonetaryValueError> {
    systems::helpers::get_component_mut::<Inventory>(world, entity).remove_money(amount)
}

/// Moves one of this item from one creature's inventory to another's. Returns
/// false, and moves nothing, if `from` carries none. Items worn or wielded in
/// the loadout are not in the inventory and cannot be given this way.
pub fn give_item(world: &mut World, from: Entity, to: Entity, item: &ItemId) -> bool {
    systems::helpers::get_component::<Inventory>(world, to);
    if !use_up_item(world, from, item) {
        return false;
    }
    add_item(world, to, item.clone());
    true
}

/// Moves coin from one creature to another. `from` pays with change (see
/// [`MonetaryValue::spend`]) and `to` receives the coins named in `amount`.
/// All or nothing: if `from` is short, or `to`'s purse could not hold the
/// coins ([`MonetaryValueError::Overflow`]), nothing moves.
pub fn give_money(
    world: &mut World,
    from: Entity,
    to: Entity,
    amount: MonetaryValue,
) -> Result<(), MonetaryValueError> {
    let mut received = systems::helpers::get_component::<Inventory>(world, to)
        .money()
        .clone();
    received.checked_add_value(&amount)?;
    remove_money(world, from, amount.clone())?;
    systems::helpers::get_component_mut::<Inventory>(world, to).checked_add_money(&amount)
}

pub fn get_item(world: &World, entity: Entity, item: &ItemLocation) -> Option<ItemId> {
    match item {
        ItemLocation::Inventory(inventory_item_identifier) => {
            let inventory = systems::helpers::get_component::<Inventory>(world, entity);
            let items = inventory.items();

            match inventory_item_identifier {
                InventoryItemIdentifier::Id { id, filter } => {
                    let indices = items
                        .iter()
                        .enumerate()
                        .filter_map(
                            |(index, item_id)| {
                                if item_id == id { Some(index) } else { None }
                            },
                        )
                        .collect::<Vec<_>>();

                    if indices.is_empty() {
                        return None;
                    }

                    // TODO: Not all the filters make sense here
                    match filter {
                        ItemIdFilter::All | ItemIdFilter::First | ItemIdFilter::FirstN(_) => {
                            return Some(items[indices[0]].clone());
                        }
                        ItemIdFilter::Last | ItemIdFilter::LastN(_) => {
                            return Some(items[indices[indices.len() - 1]].clone());
                        }
                    }
                }

                InventoryItemIdentifier::Index(index) => items.get(*index).cloned(),
            }
        }

        ItemLocation::Equipped(equipment_slot) => systems::loadout::loadout(world, entity)
            .item_in_slot(&equipment_slot)
            .cloned(),
    }
}
