//! Two spells of level 2 laid on what a creature holds or wears (SRD 5.2.1).
//!
//! - Magic Weapon: "You touch a nonmagical weapon. Until the spell ends, that weapon becomes a
//!   magic weapon with a +1 bonus to attack rolls and damage rolls", +2 with a slot of level 3
//!   to 5 and +3 with a higher one.
//! - Heat Metal: "Choose a manufactured metal object, such as a metal weapon or a suit of Heavy
//!   or Medium metal armor". What it burns "must succeed on a Constitution saving throw or drop
//!   the object if it can. If it doesn't drop the object, it has Disadvantage on attack rolls
//!   and ability checks until the start of your next turn."
//!
//! Core knows an object by the creature that has it, so each spell is an effect on that creature
//! that names the item ([`EffectInstance::item`]), and it ends when the creature lets go of it: a
//! weapon handed over is no longer enchanted, and one dropped cools. An item is metal, or a
//! weapon somebody made, by the name it carries ([`METAL_WEAPONS`]): core's items don't say what
//! they are made of, and its creatures' claws and teeth are weapons to it as well.

use hecs::{Entity, World};

use crate::{
    components::{
        ability::Ability,
        actions::action::{ActionConditionResolution, ActionContext},
        d20::D20Check,
        damage::{DamageResistances, DamageRoll, DamageType, MitigationOperation},
        effects::effect::{
            EffectEntiyReference, EffectInstance, EffectInstanceTemplate, EffectLifetimeTemplate,
        },
        id::{EffectId, ItemId},
        items::{
            equipment::{armor::Armor, loadout::Loadout, slots::EquipmentSlot, weapon::Weapon},
            item::ItemRarity,
        },
        modifier::{Modifiable, ModifierSource},
        time::{TimeDuration, TurnBoundary},
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    systems,
};

/// The last word of a metal weapon's id, a creature's own included (`knight_greatsword`)
const METAL_WEAPONS: [&str; 27] = [
    "battleaxe",
    "dagger",
    "flail",
    "glaive",
    "greataxe",
    "greatsword",
    "halberd",
    "handaxe",
    "javelin",
    "hammer",
    "lance",
    "longsword",
    "mace",
    "maul",
    "morningstar",
    "musket",
    "pick",
    "pike",
    "pistol",
    "rapier",
    "scimitar",
    "shortsword",
    "sickle",
    "spear",
    "sword",
    "trident",
    "warhammer",
];
/// The last word of the id of any other weapon somebody made
const OTHER_WEAPONS: [&str; 13] = [
    "blowgun",
    "bow",
    "club",
    "crossbow",
    "cudgel",
    "dart",
    "greatclub",
    "longbow",
    "quarterstaff",
    "shortbow",
    "sling",
    "staff",
    "whip",
];
const METAL_ARMOR: [&str; 8] = [
    "breastplate",
    "chain_mail",
    "chain_shirt",
    "half_plate_armor",
    "plate_armor",
    "ring_mail",
    "scale_mail",
    "splint_armor",
];
const WEAPON_SLOTS: [EquipmentSlot; 4] = [
    EquipmentSlot::MeleeMainHand,
    EquipmentSlot::MeleeOffHand,
    EquipmentSlot::RangedMainHand,
    EquipmentSlot::RangedOffHand,
];

fn effect(name: &str) -> EffectId {
    EffectId::new("nat20_core", format!("effect.spell.{name}"))
}

/// The name an item goes by: that of what it is made from, when it says so
fn name(item: &ItemId, base: Option<&ItemId>) -> String {
    let id = base.unwrap_or(item).to_string();
    id.rsplit('.').next().unwrap_or_default().to_string()
}

fn is_one_of(weapon: &Weapon, names: &[&str]) -> bool {
    let name = name(&weapon.item().id, weapon.item().base.as_ref());
    name.rsplit('_')
        .next()
        .is_some_and(|word| names.contains(&word))
}

pub(crate) fn is_metal(weapon: &Weapon) -> bool {
    is_one_of(weapon, &METAL_WEAPONS)
}

fn is_nonmagical(weapon: &Weapon) -> bool {
    weapon.item().rarity == ItemRarity::Common
        && (is_metal(weapon) || is_one_of(weapon, &OTHER_WEAPONS))
}

/// The first weapon in hand that `is_it`, one of `first`'s slots before the others
fn weapon(
    loadout: &Loadout,
    first: impl Fn(&EquipmentSlot) -> bool,
    is_it: impl Fn(&Weapon) -> bool,
) -> Option<ItemId> {
    let (before, after): (Vec<_>, Vec<_>) = WEAPON_SLOTS.iter().partition(|slot| first(slot));
    before
        .into_iter()
        .chain(after)
        .filter_map(|slot| loadout.weapon_in_hand(slot))
        .find(|weapon| is_it(weapon))
        .map(|weapon| weapon.item().id.clone())
}

pub(crate) fn is_metal_armor(armor: &Armor) -> bool {
    METAL_ARMOR.contains(&name(&armor.item.id, armor.item.base.as_ref()).as_str())
}

fn metal_armor(loadout: &Loadout) -> Option<ItemId> {
    let armor = loadout.armor()?;
    is_metal_armor(armor).then(|| armor.item.id.clone())
}

/// Whether the effect is Magic Weapon's, under which a weapon is a magic one
pub(crate) fn is_magic_weapon(effect_id: &EffectId) -> bool {
    *effect_id == effect("magic_weapon.melee") || *effect_id == effect("magic_weapon.ranged")
}

/// What `effect_id` is laid on when it is laid on `holder`: the caster names a melee or a
/// ranged weapon for Magic Weapon, a weapon or armor for Heat Metal, and gets the other when
/// `holder` has no such one, and a Paladin's Sacred Weapon imbues the Melee weapon in hand. `None`
/// for any other effect
pub fn object(world: &World, holder: Entity, effect_id: &EffectId) -> Option<ItemId> {
    let loadout = world.get::<&Loadout>(holder).ok()?;
    let metal_weapon = || weapon(&loadout, |_| true, is_metal);
    if *effect_id == effect("magic_weapon.melee") {
        weapon(&loadout, EquipmentSlot::is_melee, is_nonmagical)
    } else if *effect_id == effect("magic_weapon.ranged") {
        weapon(&loadout, |slot| !slot.is_melee(), is_nonmagical)
    } else if *effect_id == effect("heat_metal.weapon") {
        metal_weapon().or_else(|| metal_armor(&loadout))
    } else if *effect_id == effect("heat_metal.armor") {
        metal_armor(&loadout).or_else(metal_weapon)
    } else {
        systems::channel_divinity::imbued(&loadout, effect_id)
    }
}

/// Whether the creature has metal Heat Metal can be cast on
pub fn bears_metal(world: &World, entity: Entity) -> bool {
    object(world, entity, &effect("heat_metal.weapon")).is_some()
}

/// Whether the creature holds a weapon Magic Weapon can be cast on
pub fn holds_nonmagical_weapon(world: &World, entity: Entity) -> bool {
    object(world, entity, &effect("magic_weapon.melee")).is_some()
}

/// The slot the creature has `item` in
pub(crate) fn slot_of(world: &World, entity: Entity, item: &ItemId) -> Option<EquipmentSlot> {
    let loadout = world.get::<&Loadout>(entity).ok()?;
    WEAPON_SLOTS
        .into_iter()
        .chain([EquipmentSlot::Armor])
        .find(|slot| loadout.item_in_slot(slot) == Some(item))
}

/// The spell ends when its creature lets go of the object
pub fn on_event(engine_state: &mut EngineState, event: &Event) {
    let EventKind::EquipmentChanged {
        entity,
        item,
        equipped: false,
    } = &event.kind
    else {
        return;
    };
    let entity = entity.id();
    if slot_of(&engine_state.world, entity, item).is_none() {
        // Sacred Weapon ends when its weapon is no longer carried (systems::channel_divinity)
        systems::effects::remove_effects_by_filter(engine_state, entity, |instance| {
            instance.item.as_ref() == Some(item)
                && !systems::channel_divinity::outlasts_the_hand(&instance.effect_id)
        });
    }
}

// -- Magic Weapon --

/// The bonus of the weapon an attack in `context` is made with, and the spell's effect
fn bonus(world: &World, entity: Entity, context: &ActionContext) -> Option<(ModifierSource, i32)> {
    if !context.is_weapon_attack() {
        return None;
    }
    let slot = context.equipped_slot()?;
    systems::effects::effects(world, entity)
        .values()
        .filter(|instance| is_magic_weapon(&instance.effect_id))
        // One of a pair of daggers is enchanted, not both
        .find(|instance| {
            instance
                .item
                .as_ref()
                .and_then(|item| slot_of(world, entity, item))
                .as_ref()
                == Some(slot)
        })
        .map(|instance| {
            let bonus = match instance.spell.as_ref().map_or(2, |spell| spell.level) {
                0..=2 => 1,
                3..=5 => 2,
                _ => 3,
            };
            (ModifierSource::Effect(instance.effect_id.clone()), bonus)
        })
}

/// Magic Weapon's bonus to the attack roll
pub fn attack_roll(world: &World, entity: Entity, context: &ActionContext, roll: &mut D20Check) {
    if let Some((source, bonus)) = bonus(world, entity, context) {
        roll.add_modifier(source, bonus);
    }
}

/// Magic Weapon's bonus to the damage roll
pub fn damage_roll(world: &World, entity: Entity, context: &ActionContext, roll: &mut DamageRoll) {
    if let Some((source, bonus)) = bonus(world, entity, context)
        && let Some(component) = roll.components.first_mut()
    {
        component.modifiers_mut().add_modifier(source, bonus);
    }
}

// -- Heat Metal --

/// The metal `caster` heats on `target`
fn heated(world: &World, caster: Entity, target: Entity) -> Option<ItemId> {
    systems::effects::effects(world, target)
        .values()
        .filter(|instance| instance.applier(world) == Some(caster))
        .filter(|instance| {
            instance.effect_id == effect("heat_metal.weapon")
                || instance.effect_id == effect("heat_metal.armor")
        })
        .find_map(|instance: &EffectInstance| instance.item.clone())
}

/// What the heat of `cast`, whose damage `target` has just taken, does besides: the save, and a
/// weapon dropped or Disadvantage. A creature Immune to the fire takes no damage from the
/// object, and makes no save
pub fn heat_metal(engine_state: &mut EngineState, cast: &ActionData, target: Entity) {
    let world = &engine_state.world;
    let caster = cast.actor.id();
    let immune = world
        .get::<&DamageResistances>(target)
        .ok()
        .and_then(|resistances| resistances.effective_resistance(DamageType::Fire))
        .is_some_and(|resistance| resistance.operation == MitigationOperation::Immunity);
    if immune || !systems::health::is_alive(world, target) {
        return;
    }
    let Some(item) = heated(world, caster, target) else {
        return;
    };
    let constitution = Ability::Constitution;
    let dc = systems::smites::spell_save_dc(engine_state, caster, &cast.context, constitution);
    let check = systems::d20::check_with_action(engine_state, target, &dc, Some(&cast.action_id));
    let cast = cast.clone();
    systems::d20::settle(engine_state, check, move |engine_state, result, dc| {
        let slot = slot_of(&engine_state.world, target, &item);
        match slot {
            // "drop the object if it can": a suit of armor it can't
            Some(slot) if slot != EquipmentSlot::Armor && !result.is_success(dc) => {
                let _ = systems::inventory::drop_item(engine_state, target, &slot.into());
            }
            _ => scorch(engine_state, &cast, target),
        }
    });
}

/// "Disadvantage on attack rolls and ability checks until the start of your next turn"
fn scorch(engine_state: &mut EngineState, cast: &ActionData, target: Entity) {
    systems::effects::add_effect_template(
        engine_state,
        cast.actor.id(),
        target,
        ModifierSource::Action(cast.action_id.clone()),
        &EffectInstanceTemplate {
            effect_id: effect("heat_metal.scorched"),
            lifetime: EffectLifetimeTemplate::TurnBoundary {
                entity: EffectEntiyReference::Applier,
                boundary: TurnBoundary::Start,
                duration: TimeDuration::from_turns(1),
            },
            end_condition: None,
            grapple: None,
        },
        Some(&cast.context),
        ActionConditionResolution::Unconditional,
    );
}
