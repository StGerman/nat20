//! Attunement (SRD 5.2.1, Magic Items, Attunement; nat20-table's Things design,
//! rules At1 to At5 and W1).
//!
//! - An item that requires attunement gives its effects only to a creature
//!   attuned to it (At1). What its base gives, a shield's Armor Class bonus,
//!   needs none.
//! - A creature is attuned to at most three items, and to one copy of an item
//!   (At2).
//! - Attuning, or ending an attunement by choice, is the work of a Short Rest
//!   that names the item, one item per creature per rest. The caller makes the
//!   rest and calls [`attune`] or [`end_by_choice`] at its end (At3).
//! - An attunement ends when the creature dies, and at the end of any rest at
//!   which the creature no longer carries the item. It survives taking the item
//!   off, and dropping and picking it up between rests (At4).
//! - An item may require a spellcaster or a class (At5).
//! - An item with a slot works in its slot; a magic item core has no slot for
//!   works while carried (W1). Carried items' effects follow the inventory: core
//!   syncs them when an item leaves or is picked up, at attunement and at a
//!   rest's end, and a caller that moves items with world-only calls
//!   (`systems::inventory::give_item`, `add_item`) calls [`sync_carried`] after.

use hecs::{Entity, World};
use strum::IntoEnumIterator;

use crate::{
    components::{
        effects::form,
        id::{EntityIdentifier, ItemId},
        items::{
            attunement::{AttunementEnd, AttunementRequirement, Attunements},
            equipment::{equipment::EquipmentKind, slots::EquipmentSlot},
            inventory::{Inventory, ItemContainer, ItemInstance},
        },
        level::CharacterLevels,
        modifier::ModifierSource,
    },
    engine::{
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    registry::registry::{ClassesRegistry, ItemsRegistry},
    systems,
};

/// Why a creature can't attune to an item
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttunementError {
    /// The item doesn't require attunement
    NotRequired,
    /// The creature neither carries nor wears the item
    NotCarried,
    /// The creature is already attuned to it
    AlreadyAttuned,
    /// The creature is attuned to three items
    Full,
    /// The item requires a spellcaster, or a class, the creature isn't
    RequirementNotMet,
    /// The creature isn't attuned to it
    NotAttuned,
}

/// Who can attune to the item, if it requires attunement
pub fn requirement(item: &ItemId) -> Option<AttunementRequirement> {
    ItemsRegistry::get(item).and_then(|instance| instance.item().attunement.clone())
}

pub fn requires_attunement(item: &ItemId) -> bool {
    requirement(item).is_some()
}

/// The items the creature is attuned to
pub fn attuned(world: &World, entity: Entity) -> Vec<ItemId> {
    world
        .get::<&Attunements>(entity)
        .map(|attunements| attunements.items().to_vec())
        .unwrap_or_default()
}

pub fn is_attuned(world: &World, entity: Entity, item: &ItemId) -> bool {
    world
        .get::<&Attunements>(entity)
        .is_ok_and(|attunements| attunements.contains(item))
}

/// Whether the item's effects work for the creature: it needs no attunement, or
/// the creature is attuned to it
pub fn works_for(world: &World, entity: Entity, item: &ItemId) -> bool {
    !requires_attunement(item) || is_attuned(world, entity, item)
}

/// Whether the creature carries the item or wears or wields it
pub fn has_item(world: &World, entity: Entity, item: &ItemId) -> bool {
    systems::inventory::item_count(world, entity, item) > 0 || is_equipped(world, entity, item)
}

fn is_equipped(world: &World, entity: Entity, item: &ItemId) -> bool {
    let loadout = systems::loadout::loadout(world, entity);
    EquipmentSlot::iter().any(|slot| loadout.item_in_slot(&slot) == Some(item))
}

/// "A creature with the Spellcasting or Pact Magic feature": a level in a class
/// with spellcasting rules
fn is_spellcaster(world: &World, entity: Entity) -> bool {
    world.get::<&CharacterLevels>(entity).is_ok_and(|levels| {
        levels.all_classes().iter().any(|(class_id, progression)| {
            ClassesRegistry::get(class_id).is_some_and(|class| {
                class
                    .spellcasting_rules(&progression.subclass().cloned())
                    .is_some()
            })
        })
    })
}

/// Whether the creature meets the requirement (At5)
pub fn meets(world: &World, entity: Entity, requirement: &AttunementRequirement) -> bool {
    match requirement {
        AttunementRequirement::Any => true,
        AttunementRequirement::Spellcaster => is_spellcaster(world, entity),
        AttunementRequirement::Classes(classes) => {
            world.get::<&CharacterLevels>(entity).is_ok_and(|levels| {
                classes
                    .iter()
                    .any(|class| levels.all_classes().contains_key(class))
            })
        }
    }
}

/// Whether the creature can attune to the item now (At2, At3, At5)
pub fn can_attune(world: &World, entity: Entity, item: &ItemId) -> Result<(), AttunementError> {
    let requirement = requirement(item).ok_or(AttunementError::NotRequired)?;
    if !has_item(world, entity, item) {
        return Err(AttunementError::NotCarried);
    }
    if let Ok(attunements) = world.get::<&Attunements>(entity) {
        if attunements.contains(item) {
            return Err(AttunementError::AlreadyAttuned);
        }
        if attunements.is_full() {
            return Err(AttunementError::Full);
        }
    }
    if !meets(world, entity, &requirement) {
        return Err(AttunementError::RequirementNotMet);
    }
    Ok(())
}

/// Attunes the creature to the item, at the end of a Short Rest that names it:
/// its effects start to work, in its slot or carried
pub fn attune(
    engine_state: &mut EngineState,
    entity: Entity,
    item: &ItemId,
) -> Result<(), AttunementError> {
    can_attune(&engine_state.world, entity, item)?;
    if engine_state.world.get::<&Attunements>(entity).is_err() {
        let _ = engine_state
            .world
            .insert_one(entity, Attunements::default());
    }
    systems::helpers::get_component_mut::<Attunements>(&mut engine_state.world, entity)
        .add(item.clone());
    if is_equipped(&engine_state.world, entity, item) {
        apply_item_effects(engine_state, entity, item);
    }
    sync_carried(engine_state, entity);
    changed(engine_state, entity, item, true, None);
    Ok(())
}

/// Ends an attunement by the creature's choice, at the end of a Short Rest
pub fn end_by_choice(
    engine_state: &mut EngineState,
    entity: Entity,
    item: &ItemId,
) -> Result<(), AttunementError> {
    if !is_attuned(&engine_state.world, entity, item) {
        return Err(AttunementError::NotAttuned);
    }
    end(engine_state, entity, item, AttunementEnd::Choice);
    Ok(())
}

fn end(engine_state: &mut EngineState, entity: Entity, item: &ItemId, reason: AttunementEnd) {
    let removed = engine_state
        .world
        .get::<&mut Attunements>(entity)
        .is_ok_and(|mut attunements| attunements.remove(item));
    if !removed {
        return;
    }
    systems::effects::remove_effects_by_source(
        engine_state,
        entity,
        &ModifierSource::Item(item.clone()),
    );
    changed(engine_state, entity, item, false, Some(reason));
}

/// At the end of any rest: an attunement to an item the creature no longer
/// carries or wears ends (At4)
pub fn on_rest_end(engine_state: &mut EngineState, entity: Entity) {
    for item in attuned(&engine_state.world, entity) {
        let world = &engine_state.world;
        // What merged into a Beast's form is still the creature's own
        if !has_item(world, entity, &item) && !form::is_set_aside(world, entity, &item) {
            end(engine_state, entity, &item, AttunementEnd::NotCarried);
        }
    }
    sync_carried(engine_state, entity);
}

/// A creature that dies is attuned to nothing (At4)
pub fn on_death(engine_state: &mut EngineState, entity: Entity) {
    for item in attuned(&engine_state.world, entity) {
        end(engine_state, entity, &item, AttunementEnd::Death);
    }
}

fn is_carried_kind(item: &ItemId) -> bool {
    matches!(
        ItemsRegistry::get(item),
        Some(ItemInstance::Equipment(equipment)) if equipment.kind == EquipmentKind::Carried
    )
}

fn apply_item_effects(engine_state: &mut EngineState, entity: Entity, item: &ItemId) {
    let Some(instance) = ItemsRegistry::get(item) else {
        return;
    };
    let source = ModifierSource::Item(item.clone());
    let already = systems::effects::effects(&engine_state.world, entity)
        .iter()
        .any(|(_, effect)| effect.source == source);
    if !already {
        systems::effects::add_permanent_effects(
            engine_state,
            entity,
            instance.effects(),
            &source,
            None,
        );
    }
}

/// Brings the effects of the slotless magic items the creature carries in line
/// with its pack: each works while carried and, if it requires attunement, while
/// the creature is attuned to it (W1, At1). An effect laid on a weapon that has to be carried
/// ends here too, once the weapon is gone (Sacred Weapon)
pub fn sync_carried(engine_state: &mut EngineState, entity: Entity) {
    if engine_state.world.get::<&Inventory>(entity).is_err() {
        return;
    }
    systems::channel_divinity::end_uncarried(engine_state);
    let carried: Vec<ItemId> = engine_state
        .world
        .get::<&Inventory>(entity)
        .map(|inventory| {
            inventory
                .items()
                .iter()
                .filter(|item| is_carried_kind(item))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let working: Vec<ItemId> = systems::effects::effects(&engine_state.world, entity)
        .iter()
        .filter_map(|(_, effect)| match &effect.source {
            ModifierSource::Item(item) if is_carried_kind(item) => Some(item.clone()),
            _ => None,
        })
        .collect();
    for item in &working {
        if !carried.contains(item) || !works_for(&engine_state.world, entity, item) {
            systems::effects::remove_effects_by_source(
                engine_state,
                entity,
                &ModifierSource::Item(item.clone()),
            );
        }
    }
    for item in &carried {
        if works_for(&engine_state.world, entity, item) {
            apply_item_effects(engine_state, entity, item);
        }
    }
}

fn changed(
    engine_state: &mut EngineState,
    entity: Entity,
    item: &ItemId,
    attuned: bool,
    ended: Option<AttunementEnd>,
) {
    engine_state.process_event(Event::new(EventKind::AttunementChanged {
        entity: EntityIdentifier::from_world(&engine_state.world, entity),
        item: item.clone(),
        attuned,
        ended,
    }));
}
