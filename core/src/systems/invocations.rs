//! The Warlock's Eldritch Invocations that change a cantrip (SRD 5.2.1): Agonizing Blast,
//! Eldritch Spear and Repelling Blast. Each is chosen for one cantrip, and taken again for
//! another, so each is a feat for each eligible cantrip on the Warlock list that lays the
//! effect `effect.warlock.invocation.<invocation>.<cantrip>`; the rules here read it.
//!
//! - Agonizing Blast: "You can add your Charisma modifier to that spell's damage rolls",
//!   one more damage of the spell's first type in each of its damage rolls.
//! - Eldritch Spear: "When you cast that spell, its range increases by a number of feet equal
//!   to 30 times your Warlock level."
//! - Repelling Blast: "When you hit a Large or smaller creature with that cantrip, you can
//!   push the creature up to 10 feet straight away from you": the full 10 feet, on every
//!   hit, as the Push mastery's.
//! - Pact of the Blade, below.

use hecs::{Entity, World};

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::{
            action::{ActionContext, ActionResult},
            targeting::{TargetInstance, TargetingContext},
        },
        d20::D20Check,
        damage::{
            DamageComponent, DamageModifiable, DamageResistances, DamageRoll, DamageType,
            MitigationOperation,
        },
        id::{ClassId, EffectId, ItemId, SpellId},
        items::{
            equipment::{
                slots::EquipmentSlot,
                weapon::{WeaponCategory, WeaponKind},
            },
            inventory::{Inventory, InventoryItemIdentifier, ItemIdFilter},
            item::ItemRarity,
        },
        level::CharacterLevels,
        modifier::{Modifiable, ModifierMap, ModifierSource},
        proficiency::{Proficiency, ProficiencyLevel},
    },
    engine::{action_prompt::ActionData, engine_state::EngineState},
    systems,
};

const AGONIZING_BLAST: &str = "agonizing_blast";
const ELDRITCH_SPEAR: &str = "eldritch_spear";
const REPELLING_BLAST: &str = "repelling_blast";

/// The effect of `invocation` chosen for `cantrip`
pub fn effect(invocation: &str, cantrip: &SpellId) -> EffectId {
    let name = cantrip.id().strip_prefix("spell.").unwrap_or(cantrip.id());
    EffectId::new(
        "nat20_core",
        format!("effect.warlock.invocation.{invocation}.{name}"),
    )
}

fn has(world: &World, entity: Entity, invocation: &str, cantrip: &SpellId) -> bool {
    let id = effect(invocation, cantrip);
    world
        .get::<&crate::components::effects::effect_manager::EffectManager>(entity)
        .is_ok_and(|effects| effects.iter().any(|(_, instance)| instance.effect_id == id))
}

/// The cantrip an action casts, if it casts one
fn cantrip(context: &ActionContext) -> Option<&SpellId> {
    context
        .spell
        .as_ref()
        .filter(|spell| spell.level == 0)
        .map(|spell| &spell.id)
}

/// Before the damage is rolled: Pact of the Blade's damage type, and Agonizing Blast
pub fn pre_damage_roll(engine_state: &EngineState, roll: &mut DamageRoll, action: &ActionData) {
    pact_weapon_damage_type(engine_state, roll, action);
    agonizing_blast(engine_state, roll, action);
}

/// Agonizing Blast: Charisma on the chosen cantrip's damage
fn agonizing_blast(engine_state: &EngineState, roll: &mut DamageRoll, action: &ActionData) {
    let actor = action.actor.id();
    let Some(spell) = cantrip(&action.context) else {
        return;
    };
    if !has(&engine_state.world, actor, AGONIZING_BLAST, spell) {
        return;
    }
    let Some(damage_type) = roll.components.first().map(|c| c.damage_type) else {
        return;
    };
    let charisma = systems::helpers::get_component::<AbilityScoreMap>(&engine_state.world, actor)
        .ability_modifier(&Ability::Charisma)
        .total();
    if charisma == 0 {
        return;
    }
    roll.add_damage_component(DamageComponent::new(
        ModifierMap::from(
            ModifierSource::Effect(effect(AGONIZING_BLAST, spell)),
            charisma,
        ),
        damage_type,
    ));
}

/// Eldritch Spear, when the spell's targets are chosen
pub fn targeting(
    world: &World,
    entity: Entity,
    context: &ActionContext,
    targeting: &mut TargetingContext,
) {
    let Some(spell) = cantrip(context) else {
        return;
    };
    if !has(world, entity, ELDRITCH_SPEAR, spell) {
        return;
    }
    let level = world
        .get::<&CharacterLevels>(entity)
        .ok()
        .and_then(|levels| {
            levels
                .class_level(&ClassId::new("nat20_core", "class.warlock"))
                .map(|level| level.level())
        });
    if let Some(level) = level {
        targeting.range = targeting.range.plus_feet(30.0 * level as f32);
    }
}

/// Repelling Blast, once the spell's attack has hit
pub fn on_action_result(
    engine_state: &mut EngineState,
    action: &ActionData,
    result: &ActionResult,
) {
    let resolution = result.resolution();
    if !resolution.is_attack_roll() || !resolution.is_success() {
        return;
    }
    let Some(spell) = cantrip(&action.context) else {
        return;
    };
    if !has(
        &engine_state.world,
        action.actor.id(),
        REPELLING_BLAST,
        spell,
    ) {
        return;
    }
    systems::mastery::push(engine_state, result.target.id(), action);
}

// -- Pact of the Blade --
//
// "As a Bonus Action, you can conjure a pact weapon in your hand—a Simple or Martial Melee
// weapon of your choice with which you bond—or create a bond with a magic weapon you touch
// ... Until the bond ends, you have proficiency with the weapon ... Whenever you attack with
// the bonded weapon, you can use your Charisma modifier for the attack and damage rolls
// instead of using Strength or Dexterity; and you can cause the weapon to deal Necrotic,
// Psychic, or Radiant damage or its normal damage type. Your bond with the weapon ends if you
// use this feature's Bonus Action again ... or if you die. A conjured weapon disappears when
// the bond ends."
//
// The action `action.warlock.pact_of_the_blade` has a variant for each base weapon, conjured
// into her main hand (what she held goes to her pack), and one that bonds the magic weapon
// she holds there, a weapon rarer than Common. Charisma is used when its modifier is the
// higher, and the damage type is the one the target minds most (Vulnerability first, then
// none, then a reduction, then Resistance; the weapon's own on a tie), choices made for her
// as the Push mastery's and Repelling Blast's are. Not built: the bond ending when the
// weapon lies more than 5 feet from her for a minute.

/// The weapon a Warlock's Pact of the Blade has bonded
#[derive(Debug, Clone, PartialEq)]
pub struct PactWeapon {
    pub item: ItemId,
    /// Conjured by the bond, and gone when it ends
    pub conjured: bool,
}

/// What a bond's proficiency and ability come from
fn blade_source() -> ModifierSource {
    ModifierSource::Effect(EffectId::new(
        "nat20_core",
        "effect.warlock.invocation.pact_of_the_blade",
    ))
}

/// The magic Simple or Martial Melee weapon in the creature's main hand, if it holds one
pub fn bondable_weapon(world: &World, entity: Entity) -> Option<ItemId> {
    let loadout = systems::loadout::loadout(world, entity);
    let weapon = loadout.weapon_in_hand(&EquipmentSlot::MeleeMainHand)?;
    (*weapon.kind() == WeaponKind::Melee
        && matches!(
            weapon.category(),
            WeaponCategory::Simple | WeaponCategory::Martial
        )
        && weapon.item().rarity != ItemRarity::Common)
        .then(|| weapon.item().id.clone())
}

/// Ends the creature's bond, if it has one: a conjured weapon disappears
pub fn end_bond(engine_state: &mut EngineState, entity: Entity) {
    let Ok(bond) = engine_state.world.remove_one::<PactWeapon>(entity) else {
        return;
    };
    if !bond.conjured {
        return;
    }
    let in_hand = systems::loadout::loadout(&engine_state.world, entity)
        .item_in_slot(&EquipmentSlot::MeleeMainHand)
        == Some(&bond.item);
    if in_hand {
        systems::loadout::unequip(engine_state, entity, &EquipmentSlot::MeleeMainHand);
        return;
    }
    let found = engine_state
        .world
        .get::<&Inventory>(entity)
        .ok()
        .and_then(|inventory| {
            inventory
                .find_item(&bond.item, &ItemIdFilter::First)
                .first()
                .copied()
        });
    if let Some(index) = found {
        systems::inventory::remove_item(
            &mut engine_state.world,
            entity,
            InventoryItemIdentifier::Index(index),
        );
    }
}

/// Pact of the Blade's Bonus Action: a new bond with `item` conjured into her main hand, or with
/// the magic weapon she holds when `item` is none
pub fn bond(engine_state: &mut EngineState, entity: Entity, item: Option<ItemId>) {
    end_bond(engine_state, entity);
    let bond = match item {
        Some(item) => {
            let returned = systems::loadout::equip_in_slot(
                engine_state,
                entity,
                &EquipmentSlot::MeleeMainHand,
                &item,
            )
            .unwrap_or_default();
            for other in returned {
                systems::inventory::add_item(&mut engine_state.world, entity, other);
            }
            PactWeapon {
                item,
                conjured: true,
            }
        }
        None => {
            let Some(item) = bondable_weapon(&engine_state.world, entity) else {
                return;
            };
            PactWeapon {
                item,
                conjured: false,
            }
        }
    };
    let _ = engine_state.world.insert_one(entity, bond);
}

/// Whether the action is an attack with the creature's bonded weapon
fn with_pact_weapon(world: &World, entity: Entity, context: &ActionContext) -> bool {
    let Ok(bond) = world.get::<&PactWeapon>(entity) else {
        return false;
    };
    context.attack.is_some()
        && context.equipped_slot().is_some_and(|slot| {
            systems::loadout::loadout(world, entity).item_in_slot(slot) == Some(&bond.item)
        })
}

/// Charisma in place of the roll's Strength or Dexterity, when its modifier is the higher
fn charisma_instead(world: &World, entity: Entity, modifiers: &mut ModifierMap) {
    let scores = systems::helpers::get_component::<AbilityScoreMap>(world, entity);
    let charisma = scores.ability_modifier(&Ability::Charisma).total();
    for ability in [Ability::Strength, Ability::Dexterity] {
        let source = ModifierSource::Ability(ability);
        if modifiers.get(&source).is_some() {
            if charisma > scores.ability_modifier(&ability).total() {
                modifiers.remove_modifier(&source);
                modifiers.add_modifier(ModifierSource::Ability(Ability::Charisma), charisma);
            }
            return;
        }
    }
}

/// The bond's proficiency and Charisma, on an attack roll with the bonded weapon
pub fn pact_weapon_attack_roll(
    world: &World,
    entity: Entity,
    context: &ActionContext,
    attack_roll: &mut D20Check,
) {
    if !with_pact_weapon(world, entity, context) {
        return;
    }
    attack_roll.add_granted_proficiency(Proficiency::new(
        ProficiencyLevel::Proficient,
        blade_source(),
    ));
    charisma_instead(world, entity, attack_roll.modifiers_mut());
}

/// Charisma on the damage roll of the bonded weapon
pub fn pact_weapon_damage_roll(
    world: &World,
    entity: Entity,
    context: &ActionContext,
    damage_roll: &mut DamageRoll,
) {
    if !with_pact_weapon(world, entity, context) {
        return;
    }
    if let Some(component) = damage_roll.components.first_mut() {
        charisma_instead(world, entity, component.modifiers_mut());
    }
}

/// How much a creature minds a damage type, lower is worse for it
fn minded(world: &World, target: Entity, damage_type: DamageType) -> u8 {
    let Ok(resistances) = world.get::<&DamageResistances>(target) else {
        return 1;
    };
    match resistances
        .effective_resistance(damage_type)
        .map(|effect| effect.operation)
    {
        Some(MitigationOperation::Vulnerability) => 0,
        None => 1,
        Some(MitigationOperation::FlatReduction(_) | MitigationOperation::DiceReduction(_)) => 2,
        Some(MitigationOperation::Resistance) => 3,
        Some(MitigationOperation::Immunity) => 4,
    }
}

/// The bonded weapon's damage type, the one its target minds most
fn pact_weapon_damage_type(engine_state: &EngineState, roll: &mut DamageRoll, action: &ActionData) {
    let actor = action.actor.id();
    if !with_pact_weapon(&engine_state.world, actor, &action.context) {
        return;
    }
    let Some(TargetInstance::Entity { entity: target, .. }) = action.targets.first() else {
        return;
    };
    let target = target.id();
    let Some(component) = roll.components.first_mut() else {
        return;
    };
    let world = &engine_state.world;
    let own = component.damage_type;
    let best = [
        own,
        DamageType::Necrotic,
        DamageType::Psychic,
        DamageType::Radiant,
    ]
    .into_iter()
    .min_by_key(|damage_type| minded(world, target, *damage_type))
    .unwrap_or(own);
    component.damage_type = best;
}
