//! The Grapple and Shove of an Unarmed Strike (SRD 5.2.1, Rules Glossary > Unarmed Strike), which
//! every hero may take in place of an attack:
//!
//! - "Grapple. The target must succeed on a Strength or Dexterity saving throw (it chooses which),
//!   or it has the Grappled condition. The DC for the saving throw and any escape attempts equals 8
//!   plus your Strength modifier and Proficiency Bonus. This grapple is possible only if the target
//!   is no more than one size larger than you and if you have a hand free to grab it."
//! - "Shove. The target must succeed on a Strength or Dexterity saving throw (it chooses which), or
//!   you either push it 5 feet away or cause it to have the Prone condition." The same DC and size.
//!
//! A Monk with Martial Arts may use Dexterity for the DC ([`systems::martial_arts`]). The target
//! chooses the save it is better at. A monster's block names its own grabs and shoves, so these two
//! are not offered to it. They take the place of an attack of the Attack action; the strikes of a
//! Bonus Action (Martial Arts, Flurry of Blows) have no such form here.

use hecs::{Entity, World};

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::action::{ActionConditionResolution, ActionContext},
        d20::D20CheckDC,
        effects::effect::EffectInstanceTemplate,
        id::ActionId,
        items::equipment::{loadout::Loadout, slots::EquipmentSlot},
        saving_throw::{SavingThrowKind, SavingThrowSet},
        species::CreatureSize,
    },
    systems::{self, entities::EntityKind},
};

fn grapple() -> ActionId {
    ActionId::new("nat20_core", "action.grapple")
}

fn shove() -> ActionId {
    ActionId::new("nat20_core", "action.shove")
}

/// Whether the action is one of the two
pub fn is_option(action_id: &ActionId) -> bool {
    *action_id == grapple() || *action_id == shove()
}

/// Whether `entity`, equipped with `loadout`, may take this one of the two
pub fn offered(world: &World, entity: Entity, loadout: &Loadout, action_id: &ActionId) -> bool {
    let hero = world
        .get::<&EntityKind>(entity)
        .is_ok_and(|kind| *kind == EntityKind::Character);
    hero && (*action_id != grapple() || has_hand_free(loadout))
}

/// Whether a hand holds neither a weapon nor a Shield. A Two-Handed weapon leaves one free between
/// its attacks, and a ranged weapon kept ready beside the melee ones is not in a hand
fn has_hand_free(loadout: &Loadout) -> bool {
    [EquipmentSlot::MeleeMainHand, EquipmentSlot::MeleeOffHand]
        .iter()
        .any(|slot| {
            loadout.item_in_slot(slot).is_none()
                || loadout
                    .weapon_in_hand(slot)
                    .is_some_and(|weapon| !weapon.is_held())
        })
}

/// The ability the DC is counted from: Strength, or a Monk's Dexterity when it is the higher
pub fn dc_ability(world: &World, entity: Entity, context: &ActionContext) -> Ability {
    let scores = systems::helpers::get_component::<AbilityScoreMap>(world, entity);
    let modifier = |ability| scores.ability_modifier(&ability).total();
    if modifier(Ability::Dexterity) > modifier(Ability::Strength)
        && systems::martial_arts::benefits(world, entity, context)
    {
        Ability::Dexterity
    } else {
        Ability::Strength
    }
}

/// "It chooses which": the save of Strength and Dexterity that `target` adds more to
pub fn with_targets_choice(world: &World, target: Entity, dc: D20CheckDC) -> D20CheckDC {
    let D20CheckDC::SavingThrow { dc, .. } = dc else {
        return dc;
    };
    let bonus = |ability: Ability| {
        let proficiency = systems::helpers::get_component::<SavingThrowSet>(world, target)
            .get(&SavingThrowKind::Ability(ability))
            .proficiency()
            .map_or(0, |proficiency| {
                let level = systems::helpers::level(world, target);
                i32::from(proficiency.bonus(level.map_or(0, |level| level.proficiency_bonus())))
            });
        let modifier = systems::helpers::get_component::<AbilityScoreMap>(world, target)
            .ability_modifier(&ability)
            .total();
        modifier + proficiency
    };
    let ability = if bonus(Ability::Dexterity) > bonus(Ability::Strength) {
        Ability::Dexterity
    } else {
        Ability::Strength
    };
    D20CheckDC::SavingThrow {
        saving_throw: SavingThrowKind::Ability(ability),
        dc,
    }
}

/// "The DC for the saving throw and any escape attempts": a grapple that states no escape DC takes
/// that of the save it was laid by
pub fn state_escape_dc(
    effect: &mut EffectInstanceTemplate,
    resolution: &ActionConditionResolution,
) {
    if let Some(grapple) = &mut effect.grapple
        && grapple.escape_dc == 0
        && let ActionConditionResolution::Conditional { dc, .. } = resolution
    {
        grapple.escape_dc = dc.total().clamp(0, i32::from(u8::MAX)) as u8;
    }
}

/// "no more than one size larger than you"
pub fn within_a_size(world: &World, actor: Entity, target: Entity) -> bool {
    let size = |entity| {
        world
            .get::<&CreatureSize>(entity)
            .ok()
            .map(|size| (*size).clone() as u8)
    };
    size(actor)
        .zip(size(target))
        .is_some_and(|(actor, target)| target <= actor + 1)
}
