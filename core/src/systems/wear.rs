//! Weapons and armor that corrosion wears down (SRD 5.2.1: the Gray Ooze's Corrosive Form and
//! Pseudopod, the Rust Monster's Antennae), and the Mending that makes them whole.
//!
//! - "Any nonmagical weapon takes a cumulative −1 penalty to attack rolls [...] The weapon is
//!   destroyed if the penalty reaches −5."
//! - "Nonmagical armor worn by the target takes a −1 penalty to the AC it offers. The armor is
//!   destroyed if the penalty reduces its AC to 10."
//! - "The penalty can be removed by casting the Mending spell on the weapon" or the armor.
//!
//! Core knows an item by its kind, so a worn thing is an item of its own:
//! `item.longsword_worn_2` is a Longsword two steps worn. It names the Longsword as its `base`
//! and its steps as `worn`; the files are written by `core/tests/data/gen_worn_families.py`.
//! Whoever asks what kind of thing a creature has asks [`unworn`].
//!
//! What corrodes is a plain weapon or suit of the SRD's tables: never a magic one (a weapon
//! under Magic Weapon included), a natural weapon, or a Shield, which offers no Armor Class of
//! its own that could fall to 10. A weapon that only one stat block has, such as the Guard
//! Captain's Longsword, doesn't wear either.

use hecs::{Entity, World};

use crate::{
    components::{
        actions::action::{ActionAttackKind, ActionResult},
        effects::effect::EffectInstanceId,
        id::{EntityIdentifier, ItemId},
        items::{
            equipment::{loadout::Loadout, slots::EquipmentSlot},
            inventory::{Inventory, InventoryItemIdentifier, ItemContainer, ItemInstance},
        },
        modifier::ModifierSource,
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    registry::registry::ItemsRegistry,
    systems::{self, inventory::ItemLocation, invocations::PactWeapon},
};

/// Armor of AC 11, which its first step destroys, so that it has no worn version
const DESTROYED_AT_ONCE: [&str; 2] = ["item.leather_armor", "item.padded_armor"];

/// What one more step does to a thing
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Worn(ItemId),
    Destroyed,
}

/// The steps an item has taken: 0 for one that is whole
pub fn steps(item: &ItemId) -> u32 {
    ItemsRegistry::get(item).map_or(0, |instance| instance.item().worn)
}

/// The item as it was before it wore: a Longsword for a worn Longsword, and any other item itself
pub fn unworn(item: &ItemId) -> ItemId {
    ItemsRegistry::get(item)
        .map(ItemContainer::item)
        .filter(|item| item.worn > 0)
        .and_then(|item| item.base.clone())
        .unwrap_or_else(|| item.clone())
}

/// What a step does to the item, or `None` for a thing that corrosion leaves alone
pub fn next_step(item: &ItemId) -> Option<Step> {
    let base = unworn(item);
    let worn = |steps: u32| ItemId::new(base.namespace(), format!("{}_worn_{steps}", base.id()));
    let next = worn(steps(item) + 1);
    if ItemsRegistry::get(&next).is_some() {
        return Some(Step::Worn(next));
    }
    let at_once = DESTROYED_AT_ONCE
        .iter()
        .any(|id| base == ItemId::new("nat20_core", *id));
    (at_once || steps(item) > 0).then_some(Step::Destroyed)
}

/// Whether Magic Weapon makes the weapon in `slot` a magic one
fn is_under_magic(world: &World, entity: Entity, slot: EquipmentSlot) -> bool {
    systems::effects::effects(world, entity)
        .values()
        .any(|instance| {
            systems::enchanted_items::is_magic_weapon(&instance.effect_id)
                && instance
                    .item
                    .as_ref()
                    .and_then(|item| systems::enchanted_items::slot_of(world, entity, item))
                    == Some(slot)
        })
}

/// Whether what the creature has at `location` can take a step
pub fn can_wear(world: &World, entity: Entity, location: &ItemLocation) -> bool {
    let magic =
        matches!(location, ItemLocation::Equipped(slot) if is_under_magic(world, entity, *slot));
    !magic
        && systems::inventory::get_item(world, entity, location)
            .is_some_and(|item| next_step(&item).is_some())
}

// -- A step, and the steps off --

/// Takes a step from the thing at `location`: −1 to the weapon's attack rolls or to the armor's
/// AC, or its end. Nothing happens to a thing that corrosion leaves alone
pub fn add_step(engine_state: &mut EngineState, entity: Entity, location: &ItemLocation) {
    if !can_wear(&engine_state.world, entity, location) {
        return;
    }
    let Some(item) = systems::inventory::get_item(&engine_state.world, entity, location) else {
        return;
    };
    let becomes = match next_step(&item) {
        Some(Step::Worn(next)) => {
            replace(engine_state, entity, location, &next);
            Some(next)
        }
        // It leaves the creature as a thing taken from it does, and nobody gets it
        Some(Step::Destroyed) => {
            let _ = systems::inventory::take(engine_state, entity, location);
            None
        }
        None => return,
    };
    engine_state.process_event(Event::new(EventKind::ItemWorn {
        entity: EntityIdentifier::from_world(&engine_state.world, entity),
        item,
        becomes,
    }));
}

/// Takes every step off the thing at `location`, by the Mending spell or a smith's work.
/// Returns whether there was one to take off
pub fn mend(engine_state: &mut EngineState, entity: Entity, location: &ItemLocation) -> bool {
    let item = systems::inventory::get_item(&engine_state.world, entity, location);
    let Some(item) = item.filter(|item| steps(item) > 0) else {
        return false;
    };
    let becomes = unworn(&item);
    replace(engine_state, entity, location, &becomes);
    engine_state.process_event(Event::new(EventKind::ItemMended {
        entity: EntityIdentifier::from_world(&engine_state.world, entity),
        item,
        becomes,
    }));
    true
}

/// Where the creature has its most worn thing: of two alike, the one it wears or holds
pub fn most_worn(world: &World, entity: Entity) -> Option<ItemLocation> {
    let mut most = None;
    for (location, item) in things(world, entity) {
        let steps = steps(&item);
        if steps > most.as_ref().map_or(0, |(most, _)| *most) {
            most = Some((steps, location));
        }
    }
    most.map(|(_, location)| location)
}

/// The Mending spell on what the creature has: its most worn thing is whole again
pub fn mend_most_worn(engine_state: &mut EngineState, entity: Entity) -> bool {
    most_worn(&engine_state.world, entity)
        .is_some_and(|location| mend(engine_state, entity, &location))
}

/// The creature's armor and weapons at hand, then what its pack holds
fn things(world: &World, entity: Entity) -> Vec<(ItemLocation, ItemId)> {
    let mut things = Vec::new();
    if let Ok(loadout) = world.get::<&Loadout>(entity) {
        let weapons = EquipmentSlot::weapon_slots().iter().copied();
        for slot in std::iter::once(EquipmentSlot::Armor).chain(weapons) {
            if let Some(item) = loadout.item_in_slot(&slot) {
                things.push((slot.into(), item.clone()));
            }
        }
    }
    if let Ok(inventory) = world.get::<&Inventory>(entity) {
        for (index, item) in inventory.items().iter().enumerate() {
            things.push((InventoryItemIdentifier::Index(index).into(), item.clone()));
        }
    }
    things
}

/// Puts `new` in the place of the thing at `location`. It is the same thing still: a spell on it
/// and a Warlock's bond with it stay
fn replace(engine_state: &mut EngineState, entity: Entity, location: &ItemLocation, new: &ItemId) {
    let Some(old) = systems::inventory::get_item(&engine_state.world, entity, location) else {
        return;
    };
    let laid = laid_on(&engine_state.world, entity, location, &old);
    let bonded = is_bonded(&engine_state.world, entity, location, &old);
    match location {
        ItemLocation::Equipped(slot) => {
            systems::effects::remove_effects_by_source(
                engine_state,
                entity,
                &ModifierSource::Item(old),
            );
            systems::loadout::loadout_mut(&mut engine_state.world, entity).replace(slot, new);
            if let Some(instance) = ItemsRegistry::get(new) {
                systems::effects::add_permanent_effects(
                    engine_state,
                    entity,
                    instance.effects(),
                    &ModifierSource::Item(new.clone()),
                    None,
                );
            }
        }
        ItemLocation::Inventory(item) => {
            systems::helpers::get_component_mut::<Inventory>(&mut engine_state.world, entity)
                .replace(item, new);
        }
    }
    let effects = systems::effects::effects_mut(&mut engine_state.world, entity);
    for id in laid {
        if let Some(instance) = effects.get_mut(&id) {
            instance.item = Some(new.clone());
        }
    }
    if bonded && let Ok(mut bond) = engine_state.world.get::<&mut PactWeapon>(entity) {
        bond.item = new.clone();
    }
}

/// Whether the thing named `item` is the one at `location`: the creature knows its things by
/// kind alone, so of two of a kind the one in hand is meant before the one in the pack
fn is_at(world: &World, entity: Entity, location: &ItemLocation, item: &ItemId) -> bool {
    let slot = systems::enchanted_items::slot_of(world, entity, item);
    match location {
        ItemLocation::Equipped(at) => slot == Some(*at),
        ItemLocation::Inventory(_) => slot.is_none(),
    }
}

/// The effects laid on the thing at `location` (Sacred Weapon), which name it
fn laid_on(
    world: &World,
    entity: Entity,
    location: &ItemLocation,
    item: &ItemId,
) -> Vec<EffectInstanceId> {
    if !is_at(world, entity, location, item) {
        return Vec::new();
    }
    systems::effects::effects(world, entity)
        .iter()
        .filter(|(_, instance)| instance.item.as_ref() == Some(item))
        .map(|(id, _)| *id)
        .collect()
}

fn is_bonded(world: &World, entity: Entity, location: &ItemLocation, item: &ItemId) -> bool {
    world
        .get::<&PactWeapon>(entity)
        .is_ok_and(|bond| bond.item == *item)
        && is_at(world, entity, location, item)
}

// -- What corrodes --

/// After an attack's result on its target: a weapon that dealt damage to a creature of corrosive
/// form, and came into contact with it (in melee or thrown), takes a step
pub fn on_hit(engine_state: &mut EngineState, action: &ActionData, result: &ActionResult) {
    let resolution = result.resolution();
    if !resolution.is_attack_roll() || !resolution.is_success() || !dealt_damage(result) {
        return;
    }
    let contact = action.context.attack.as_ref().is_some_and(|attack| {
        matches!(
            attack.kind,
            ActionAttackKind::MeleeWeapon | ActionAttackKind::ThrownWeapon
        )
    });
    let Some(slot) = action.context.equipped_slot().copied().filter(|_| contact) else {
        return;
    };
    let corrosive = systems::effects::effects(&engine_state.world, result.target.id())
        .values()
        .any(|instance| instance.effect().corrosive_form);
    if corrosive {
        add_step(engine_state, action.actor.id(), &slot.into());
    }
}

fn dealt_damage(result: &ActionResult) -> bool {
    result.components().iter().any(|component| {
        matches!(component, crate::components::actions::action::ActionResultComponent::Damage(damage)
            if damage.damage_taken.as_ref().is_some_and(|taken| taken.total > 0))
    })
}

/// "Nonmagical armor worn by the target takes a −1 penalty to the AC it offers"
pub fn corrode_armor(engine_state: &mut EngineState, target: Entity) {
    add_step(engine_state, target, &EquipmentSlot::Armor.into());
}

// -- The Rust Monster's Antennae --

/// What the antennae reach for first
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The armor worn
    Armor,
    /// A weapon in hand
    Weapon,
    /// A weapon or armor in the pack
    Pack,
}

impl Reach {
    /// By the word a script gives
    pub fn from_word(word: &str) -> Option<Self> {
        match word {
            "armor" => Some(Self::Armor),
            "weapon" => Some(Self::Weapon),
            "pack" => Some(Self::Pack),
            _ => None,
        }
    }

    fn reaches(self, location: &ItemLocation) -> bool {
        match location {
            ItemLocation::Equipped(EquipmentSlot::Armor) => self == Self::Armor,
            ItemLocation::Equipped(_) => self == Self::Weapon,
            ItemLocation::Inventory(_) => self == Self::Pack,
        }
    }
}

fn is_metal(item: &ItemId) -> bool {
    match ItemsRegistry::get(item) {
        Some(ItemInstance::Weapon(weapon)) => systems::enchanted_items::is_metal(weapon),
        Some(ItemInstance::Armor(armor)) => systems::enchanted_items::is_metal_armor(armor),
        _ => false,
    }
}

/// The nonmagical metal weapons and armor the creature wears or carries
fn metal(world: &World, entity: Entity) -> Vec<ItemLocation> {
    things(world, entity)
        .into_iter()
        .filter(|(location, item)| is_metal(item) && can_wear(world, entity, location))
        .map(|(location, _)| location)
        .collect()
}

/// Whether the creature wears or carries metal the antennae can touch, at `reach` when given
pub fn bears_rustable(world: &World, entity: Entity, reach: Option<Reach>) -> bool {
    metal(world, entity)
        .iter()
        .any(|location| reach.is_none_or(|reach| reach.reaches(location)))
}

/// "The object takes a −1 penalty to the AC it offers (armor) or to its attack rolls (weapon)":
/// the object is the first at `reach`, or the first of all when there is none there. As a
/// Reaction to a hit, a weapon is the one that hit, when it is metal
pub fn rust(engine_state: &mut EngineState, touch: &ActionData, target: Entity, reach: Reach) {
    let metal = metal(&engine_state.world, target);
    let struck_with = struck_with(engine_state, touch, target)
        .filter(|_| reach == Reach::Weapon)
        .and_then(|slot| {
            metal
                .iter()
                .find(|at| matches!(at, ItemLocation::Equipped(equipped) if *equipped == slot))
        });
    let object = struck_with
        .or_else(|| metal.iter().find(|location| reach.reaches(location)))
        .or(metal.first())
        .cloned();
    if let Some(object) = object {
        add_step(engine_state, target, &object);
    }
}

/// The hand that held the weapon of the hit `touch` answers, when `target` made it
fn struck_with(
    engine_state: &EngineState,
    touch: &ActionData,
    target: Entity,
) -> Option<EquipmentSlot> {
    let hit = engine_state.event_log.get(&touch.trigger_event?)?;
    let attack = engine_state.event_log.action_behind(hit)?;
    (attack.actor.id() == target)
        .then(|| attack.context.equipped_slot().copied())
        .flatten()
}
