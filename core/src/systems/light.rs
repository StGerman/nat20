//! The Light property's extra attack (SRD 5.2.1, Weapons, Light): "When you take the Attack
//! action on your turn and attack with a Light weapon, you can make one extra attack as a Bonus
//! Action later on the same turn. That extra attack must be made with a different Light weapon,
//! and you don't add your ability modifier to the extra attack's damage unless that modifier is
//! negative."
//!
//! An attack of the Attack action with a Light weapon in one hand leaves a charge for the other
//! hand, if a Light weapon is there; the `light_extra_attack` action spends it with the Bonus
//! Action, from that hand only. Charges lapse at the start of the creature's next turn. The
//! Two-Weapon Fighting feat keeps the ability modifier on the extra attack's damage.

use hecs::{Entity, World};

use crate::{
    components::{
        actions::action::ActionContext,
        damage::DamageRoll,
        id::{ActionId, EffectId, ResourceId},
        items::equipment::{loadout::Loadout, slots::EquipmentSlot, weapon::WeaponProperties},
        level::CharacterLevels,
        modifier::{Modifiable, ModifierKind, ModifierSource},
        resource::{
            ResourceBudget, ResourceBudgetKind, ResourceMap, ResourceMergeOperation,
            ResourceMergePolicy,
        },
    },
    engine::{action_prompt::ActionData, engine_state::EngineState},
    systems,
};

/// The Bonus Action attack the Light property gives
pub fn light_extra_attack() -> ActionId {
    ActionId::new("nat20_core", "action.light_extra_attack")
}

/// The Two-Weapon Fighting feat's effect: the extra attack keeps the ability modifier
pub fn two_weapon_fighting() -> EffectId {
    EffectId::new("nat20_core", "effect.fighting_style.two_weapon_fighting")
}

/// The charge that lets the extra attack be made with the weapon in `slot`
pub fn charge(slot: &EquipmentSlot) -> Option<ResourceId> {
    let hand = match slot {
        EquipmentSlot::MeleeMainHand => "melee_main_hand",
        EquipmentSlot::MeleeOffHand => "melee_off_hand",
        EquipmentSlot::RangedMainHand => "ranged_main_hand",
        EquipmentSlot::RangedOffHand => "ranged_off_hand",
        _ => return None,
    };
    Some(ResourceId::new(
        "nat20_core",
        format!("resource.light_attack.{hand}"),
    ))
}

fn action_resource() -> ResourceId {
    ResourceId::new("nat20_core", "resource.action")
}

fn extra_attack_resource() -> ResourceId {
    ResourceId::new("nat20_core", "resource.extra_attack")
}

fn light_in(world: &World, entity: Entity, slot: &EquipmentSlot) -> bool {
    systems::loadout::loadout(world, entity)
        .weapon_in_hand(slot)
        .is_some_and(|weapon| weapon.has_property(&WeaponProperties::Light))
}

/// The charge `light_extra_attack` spends from `context`, when the weapon there is Light
pub fn offered_charge(loadout: &Loadout, context: &ActionContext) -> Option<ResourceId> {
    let slot = context.equipped_slot()?;
    let light = loadout
        .weapon_in_hand(slot)
        .is_some_and(|weapon| weapon.has_property(&WeaponProperties::Light));
    if !context.is_weapon_attack() || !light {
        return None;
    }
    charge(slot)
}

/// After a hero's attack of the Attack action (paid with the action or one of Extra Attack's
/// attacks) with a Light weapon, a charge for a Light weapon in the other hand. A monster does
/// only what its stat block says: a Goblin Minion with a Dagger in each hand gets no extra attack.
pub fn after_attack(engine_state: &mut EngineState, action: &ActionData) {
    let actor = action.actor.id();
    if engine_state.world.get::<&CharacterLevels>(actor).is_err() {
        return;
    }
    let attack_action = action.resource_cost.contains_key(&action_resource())
        || action.resource_cost.contains_key(&extra_attack_resource());
    if !attack_action
        || !action.context.is_weapon_attack()
        || systems::cantrips::is_spell_with_weapon(&action.context)
    {
        return;
    }
    let Some(slot) = action.context.equipped_slot().copied() else {
        return;
    };
    let Some(other) = slot.other_hand() else {
        return;
    };
    let world = &engine_state.world;
    if !light_in(world, actor, &slot) || !light_in(world, actor, &other) {
        return;
    }
    let Some(charge) = charge(&other) else {
        return;
    };
    let resources =
        systems::helpers::get_component_mut::<ResourceMap>(&mut engine_state.world, actor);
    if resources.get(&charge).is_some() {
        return;
    }
    let source = ModifierSource::Action(light_extra_attack());
    resources
        .add(
            charge,
            ResourceBudgetKind::Flat(ResourceBudget::with_max_uses(1, source).unwrap()),
            &ResourceMergePolicy {
                current_uses: ResourceMergeOperation::Add,
                max_uses: ResourceMergeOperation::Add,
            },
        )
        .expect("a Light charge is a flat resource");
}

/// The charges not spent last turn lapse
pub fn on_turn_start(world: &mut World, entity: Entity) {
    let resources = systems::helpers::get_component_mut::<ResourceMap>(world, entity);
    for slot in EquipmentSlot::weapon_slots() {
        if let Some(charge) = charge(slot) {
            resources.remove(&charge);
        }
    }
}

/// The extra attack's damage: the weapon's, without a positive ability modifier unless the
/// attacker has the Two-Weapon Fighting feat
pub fn damage_roll(world: &World, entity: Entity, context: &ActionContext) -> DamageRoll {
    let mut roll = systems::loadout::attack_damage_roll(world, entity, context);
    let keeps_modifier = systems::effects::effects(world, entity)
        .iter()
        .any(|(_, effect)| effect.effect_id == two_weapon_fighting());
    if !keeps_modifier {
        drop_positive_ability_modifier(&mut roll);
    }
    roll
}

/// Takes a positive ability modifier off a weapon's damage roll ("you don't add your ability
/// modifier to the extra attack's damage unless that modifier is negative")
pub fn drop_positive_ability_modifier(roll: &mut DamageRoll) {
    if let Some(component) = roll.components.first_mut() {
        let modifiers = component.modifiers_mut();
        let positive: Vec<ModifierSource> = modifiers
            .iter_mut()
            .filter_map(|(source, kind)| match (source, kind) {
                (ModifierSource::Ability(_), ModifierKind::Flat(value)) if *value > 0 => {
                    Some(source.clone())
                }
                _ => None,
            })
            .collect();
        for source in positive {
            modifiers.remove_modifier(&source);
        }
    }
}
