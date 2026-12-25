//! Cantrips whose rules need more than a registry file (SRD 5.2.1).
//!
//! - True Strike: "you make one attack with the weapon used in the spell's casting. The attack
//!   uses your spellcasting ability for the attack and damage rolls instead of using Strength or
//!   Dexterity. If the attack deals damage, it can be Radiant damage or the weapon's normal
//!   damage type (your choice)", and more Radiant damage from level 5 on. Its casts carry a
//!   weapon's attack beside the spell, one for each weapon in hand the caster is proficient with.
//! - Shillelagh: "A Club or Quarterstaff you are holding is imbued with nature's power. For the
//!   duration, you can use your spellcasting ability instead of Strength for the attack and
//!   damage rolls of melee attacks using that weapon, and the weapon's damage die becomes a d8.
//!   If the attack deals damage, it can be Force damage or the weapon's normal damage type (your
//!   choice). The spell ends early ... if you let go of the weapon."
//! - Sorcerous Burst: "If you roll an 8 on a d8 for this spell, you can roll another d8, and add
//!   it to the damage", as many times as the spellcasting ability modifier.
//!
//! The choices are made for the caster, as Pact of the Blade's are: the higher ability for
//! Shillelagh, the damage type the target minds most, and every die of Sorcerous Burst.

use hecs::{Entity, World};

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::{
            action::{Action, ActionContext},
            targeting::TargetInstance,
        },
        d20::D20Check,
        damage::{DamageComponent, DamageModifiable, DamageRoll, DamageRollResult, DamageType},
        dice::{DiceSet, DiceSetResult, DieSize},
        id::{ActionId, EffectId, ItemId, SpellId},
        items::equipment::{slots::EquipmentSlot, weapon::Weapon},
        modifier::{Modifiable, ModifierKind, ModifierKindResult, ModifierMap, ModifierSource},
        spells::spellbook::Spellbook,
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    systems,
};

fn spell(name: &str) -> SpellId {
    SpellId::new("nat20_core", format!("spell.{name}"))
}

fn casts(context: &ActionContext, name: &str) -> bool {
    context
        .spell
        .as_ref()
        .is_some_and(|cast| cast.id == spell(name))
}

/// "The damage increases ... when you reach levels 5, 11, and 17": 0 to 3
fn upgrades(world: &World, entity: Entity) -> u32 {
    let level = systems::helpers::level(world, entity).map_or(1, |level| level.total_level());
    match level {
        0..=4 => 0,
        5..=10 => 1,
        11..=16 => 2,
        _ => 3,
    }
}

fn modifier(world: &World, entity: Entity, ability: Ability) -> i32 {
    systems::helpers::get_component::<AbilityScoreMap>(world, entity)
        .ability_modifier(&ability)
        .total()
}

// -- A cantrip cast with a weapon --

/// Whether an attack made in `context` is a weapon attack a spell makes, which is the Magic
/// action and never an attack of the Attack action
pub fn is_spell_with_weapon(context: &ActionContext) -> bool {
    context.is_spell() && context.is_weapon_attack()
}

/// Whether `context` is one `action` can be taken in: one of its own, or the cast of a spell
/// with one of its own weapon attacks
pub fn is_context_of(action: &Action, context: &ActionContext) -> bool {
    action.contexts.is_empty()
        || action.contexts.contains(context)
        || is_spell_with_weapon(context) && action.contexts.contains(&context.without_spell())
}

/// The casts of a spell that is cast with a weapon in hand, from its plain `cast`: one for each
/// of the spell's own contexts the creature holds a weapon for that it is proficient with
pub fn casts_with_weapons(
    world: &World,
    entity: Entity,
    action: &Action,
    cast: &ActionContext,
) -> Vec<ActionContext> {
    let loadout = systems::loadout::loadout(world, entity);
    action
        .contexts
        .iter()
        .filter(|context| context.is_weapon_attack() && loadout.is_valid_context(context))
        .filter(|context| {
            systems::loadout::weapon_proficiency(world, entity, loadout.context_weapon(context))
                .is_some()
        })
        .map(|context| ActionContext {
            spell: cast.spell.clone(),
            ..context.clone()
        })
        .collect()
}

// -- True Strike --

fn true_strike_ability(world: &World, entity: Entity, context: &ActionContext) -> Option<Ability> {
    if !is_spell_with_weapon(context) || !casts(context, "true_strike") {
        return None;
    }
    let source = &context.spell.as_ref()?.source;
    systems::helpers::get_component::<Spellbook>(world, entity)
        .casting_ability(world, entity, source)
}

/// `ability` in place of the Strength or Dexterity in `modifiers`, higher or not
fn use_ability(world: &World, entity: Entity, ability: Ability, modifiers: &mut ModifierMap) {
    for replaced in [Ability::Strength, Ability::Dexterity] {
        modifiers.remove_modifier(&ModifierSource::Ability(replaced));
    }
    modifiers.add_modifier(
        ModifierSource::Ability(ability),
        modifier(world, entity, ability),
    );
}

// -- Shillelagh --

fn shillelagh() -> EffectId {
    EffectId::new("nat20_core", "effect.spell.shillelagh")
}

fn is_club_or_staff(weapon: &Weapon) -> bool {
    ["item.club", "item.quarterstaff"]
        .iter()
        .any(|item| weapon.is_a(&ItemId::new("nat20_core", *item)))
}

/// The hand that holds the Club or Quarterstaff Shillelagh imbues: the main hand's first
fn imbued_hand(world: &World, entity: Entity) -> Option<EquipmentSlot> {
    let loadout = systems::loadout::loadout(world, entity);
    [EquipmentSlot::MeleeMainHand, EquipmentSlot::MeleeOffHand]
        .into_iter()
        .find(|slot| loadout.weapon_in_hand(slot).is_some_and(is_club_or_staff))
}

/// Whether the creature holds a weapon Shillelagh can imbue
pub fn holds_club_or_staff(world: &World, entity: Entity) -> bool {
    imbued_hand(world, entity).is_some()
}

fn with_shillelagh(world: &World, entity: Entity, context: &ActionContext) -> bool {
    context.is_melee_attack()
        && context.is_weapon_attack()
        && context.equipped_slot().is_some()
        && systems::effects::effects(world, entity)
            .iter()
            .any(|(_, effect)| effect.effect_id == shillelagh())
        && context.equipped_slot() == imbued_hand(world, entity).as_ref()
}

fn shillelagh_ability(world: &World, entity: Entity) -> Option<Ability> {
    systems::spells::known_spell_ability(world, entity, &spell("shillelagh"))
        .or_else(|| systems::item_spells::casting_ability(world, entity))
}

/// The spell ends when its weapon is let go
pub fn on_event(engine_state: &mut EngineState, event: &Event) {
    let EventKind::EquipmentChanged {
        entity,
        item,
        equipped: false,
    } = &event.kind
    else {
        return;
    };
    let let_go = matches!(
        crate::registry::registry::ItemsRegistry::get(item),
        Some(crate::components::items::inventory::ItemInstance::Weapon(weapon))
            if is_club_or_staff(weapon)
    );
    if let_go && systems::effects::has_effect(engine_state, entity.id(), &shillelagh()) {
        systems::effects::remove_effects_by_id(engine_state, entity.id(), &shillelagh());
    }
}

// -- The rolls --

/// The spellcasting ability on a weapon's attack roll
pub fn attack_roll(world: &World, entity: Entity, context: &ActionContext, roll: &mut D20Check) {
    if let Some(ability) = true_strike_ability(world, entity, context) {
        use_ability(world, entity, ability, roll.modifiers_mut());
    } else if with_shillelagh(world, entity, context)
        && let Some(ability) = shillelagh_ability(world, entity)
    {
        systems::loadout::use_ability_if_higher(world, entity, ability, roll.modifiers_mut());
    }
}

/// The spellcasting ability on a weapon's damage roll, and Shillelagh's die
pub fn weapon_damage_roll(
    world: &World,
    entity: Entity,
    context: &ActionContext,
    roll: &mut DamageRoll,
) {
    let Some(component) = roll.components.first_mut() else {
        return;
    };
    let modifiers = component.modifiers_mut();
    if with_shillelagh(world, entity, context) {
        if let Some(ability) = shillelagh_ability(world, entity) {
            systems::loadout::use_ability_if_higher(world, entity, ability, modifiers);
        }
        let die = match upgrades(world, entity) {
            0 => DiceSet::new(1, DieSize::D8),
            1 => DiceSet::new(1, DieSize::D10),
            2 => DiceSet::new(1, DieSize::D12),
            _ => DiceSet::new(2, DieSize::D6),
        };
        modifiers.remove_modifier(&ModifierSource::Base);
        modifiers.add_modifier(ModifierSource::Base, ModifierKind::Dice(die));
    }
    if let Some(ability) = true_strike_ability(world, entity, context) {
        use_ability(world, entity, ability, modifiers);
    }
}

/// Before the damage is rolled: the type the target minds most, and True Strike's own damage
pub fn pre_damage_roll(engine_state: &EngineState, roll: &mut DamageRoll, action: &ActionData) {
    let world = &engine_state.world;
    let actor = action.actor.id();
    let true_strike = true_strike_ability(world, actor, &action.context).is_some();
    let mut offered = Vec::new();
    if true_strike {
        offered.push(DamageType::Radiant);
    }
    if with_shillelagh(world, actor, &action.context) {
        offered.push(DamageType::Force);
    }
    if let Some(TargetInstance::Entity { entity: target, .. }) = action.targets.first()
        && let Some(component) = roll.components.first_mut()
    {
        component.damage_type =
            systems::damage::most_minded(world, target.id(), component.damage_type, &offered);
    }
    let dice = upgrades(world, actor);
    if true_strike && dice > 0 {
        roll.add_damage_component(DamageComponent::new(
            ModifierMap::from(
                ModifierSource::Action(ActionId::from(&spell("true_strike"))),
                DiceSet::new(dice, DieSize::D6),
            ),
            DamageType::Radiant,
        ));
    }
}

/// Sorcerous Burst: another d8 for each 8, those added included, up to the caster's
/// spellcasting ability modifier
pub fn post_damage_roll(
    engine_state: &EngineState,
    result: &mut DamageRollResult,
    action: &ActionData,
) {
    if !casts(&action.context, "sorcerous_burst") {
        return;
    }
    let world = &engine_state.world;
    let actor = action.actor.id();
    let ability = action.context.spell.as_ref().and_then(|cast| {
        systems::helpers::get_component::<Spellbook>(world, actor).casting_ability(
            world,
            actor,
            &cast.source,
        )
    });
    let mut left = ability.map_or(0, |ability| modifier(world, actor, ability).max(0));
    let Some(component) = result.components.first_mut() else {
        return;
    };
    for (source, kind) in component.result.iter_mut() {
        let ModifierKindResult::Dice(dice) = kind else {
            continue;
        };
        if *source != ModifierSource::Base {
            continue;
        }
        let mut rolls = dice.rolls().to_vec();
        let mut die = 0;
        while left > 0 && die < rolls.len() {
            if rolls[die] == DieSize::D8 as u32 {
                rolls.push(DiceSet::new(1, DieSize::D8).roll().total());
                left -= 1;
            }
            die += 1;
        }
        let rolled = DiceSet::new(rolls.len() as u32, DieSize::D8);
        *dice = DiceSetResult::new(rolled, rolls);
    }
    result.recalculate_total();
}
