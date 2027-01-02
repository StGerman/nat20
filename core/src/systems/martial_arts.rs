//! The Monk's Martial Arts (SRD 5.2.1, Monk level 1), for a creature with
//! `effect.monk.martial_arts`: "You gain the following benefits while you are unarmed or
//! wielding only Monk weapons and you aren't wearing armor or wielding a Shield." Monk weapons
//! are "Simple Melee weapons" and "Martial Melee weapons that have the Light property".
//!
//! - Martial Arts Die: "You can roll 1d6 in place of the normal damage of your Unarmed Strike
//!   or Monk weapons", so in place of dice that are worth less, never of better ones (a
//!   Quarterstaff in both hands keeps its 1d8). It grows at levels 5, 11 and 17.
//! - Dexterous Attacks: "You can use your Dexterity modifier instead of your Strength modifier
//!   for the attack and damage rolls of your Unarmed Strikes and Monk weapons", when it is the
//!   higher.
//! - Bonus Unarmed Strike is `action.monk.bonus_unarmed_strike`.
//!
//! What she wields is what is in her melee hands: a ranged weapon kept ready beside them, as a
//! loadout holds one, doesn't stop her Unarmed Strikes, and gets no benefit itself.

use hecs::{Entity, World};

use crate::{
    components::{
        ability::Ability,
        actions::action::{ActionAttackKind, ActionContext},
        d20::D20Check,
        damage::DamageRoll,
        dice::{DiceSet, DieSize},
        effects::effect_manager::EffectManager,
        id::{ClassId, EffectId},
        items::equipment::{
            armor::ArmorType,
            slots::EquipmentSlot,
            weapon::{Weapon, WeaponCategory, WeaponKind, WeaponProperties},
        },
        modifier::{Modifiable, ModifierKind, ModifierSource, ModifierValue},
    },
    systems,
};

fn is_monk_weapon(weapon: &Weapon) -> bool {
    *weapon.kind() == WeaponKind::Melee
        && match weapon.category() {
            WeaponCategory::Simple => true,
            WeaponCategory::Martial => weapon.has_property(&WeaponProperties::Light),
        }
}

/// Whether the creature has Martial Arts and gains its benefits as it is equipped now
pub fn active(world: &World, entity: Entity) -> bool {
    let id = EffectId::new("nat20_core", "effect.monk.martial_arts");
    let trained = world
        .get::<&EffectManager>(entity)
        .is_ok_and(|effects| effects.iter().any(|(_, effect)| effect.effect_id == id));
    if !trained {
        return false;
    }
    let loadout = systems::loadout::loadout(world, entity);
    let unarmored = loadout
        .armor()
        .is_none_or(|armor| armor.armor_type == ArmorType::Clothing);
    unarmored
        && loadout.shield().is_none()
        && [EquipmentSlot::MeleeMainHand, EquipmentSlot::MeleeOffHand]
            .iter()
            .filter_map(|slot| loadout.weapon_in_hand(slot))
            .all(is_monk_weapon)
}

/// Whether an attack is an Unarmed Strike or made with a Monk weapon, thrown or not, and gains
/// the benefits
pub(crate) fn benefits(world: &World, entity: Entity, context: &ActionContext) -> bool {
    let Some(attack) = &context.attack else {
        return false;
    };
    let monk_attack = matches!(attack.kind, ActionAttackKind::Unarmed)
        || context.equipped_slot().is_some_and(|slot| {
            systems::loadout::loadout(world, entity)
                .weapon_in_hand(slot)
                .is_some_and(is_monk_weapon)
        });
    monk_attack && active(world, entity)
}

/// The Martial Arts column of the Monk Features table
fn die(world: &World, entity: Entity) -> DiceSet {
    let monk = ClassId::new("nat20_core", "class.monk");
    let size = match systems::class::class_level(world, entity, &monk) {
        0..=4 => DieSize::D6,
        5..=10 => DieSize::D8,
        11..=16 => DieSize::D10,
        _ => DieSize::D12,
    };
    DiceSet::new(1, size)
}

/// Dexterous Attacks, on the attack roll
pub fn attack_roll(
    world: &World,
    entity: Entity,
    context: &ActionContext,
    attack_roll: &mut D20Check,
) {
    if benefits(world, entity, context) {
        systems::loadout::use_ability_if_higher(
            world,
            entity,
            Ability::Dexterity,
            attack_roll.modifiers_mut(),
        );
    }
}

/// Dexterous Attacks and the Martial Arts die, on the damage roll
pub fn damage_roll(
    world: &World,
    entity: Entity,
    context: &ActionContext,
    damage_roll: &mut DamageRoll,
) {
    if !benefits(world, entity, context) {
        return;
    }
    let Some(component) = damage_roll.components.first_mut() else {
        return;
    };
    let modifiers = component.modifiers_mut();
    systems::loadout::use_ability_if_higher(world, entity, Ability::Dexterity, modifiers);

    let die = ModifierKind::Dice(die(world, entity));
    let worth = |kind: &ModifierKind| kind.min() + kind.max();
    let normal = modifiers.get(&ModifierSource::Base).map_or(0, worth);
    if worth(&die) > normal {
        modifiers.remove_modifier(&ModifierSource::Base);
        modifiers.add_modifier(ModifierSource::Base, die);
    }
}
