//! Basic Poison and the Net (SRD 5.2.1, Equipment, Adventuring Gear; nat20-table's
//! Things design, rule F1). Basic Poison coats a weapon as a Bonus Action: the
//! next weapon hit that deals Piercing or Slashing damage deals an extra 1d4
//! Poison damage. The Net is thrown in place of an attack at a creature within
//! 15 feet: Restrained on a failed Dexterity save until it, or a creature within
//! 5 feet, frees it with a DC 10 Strength (Athletics) check, or the Net is
//! destroyed.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::{ActionContext, ActionResultComponent},
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        id::ItemId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        saving_throw::SavingThrowKind,
        skill::Skill,
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::{Operator, Scenario},
};

const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const DEXTERITY_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity));
const ATHLETICS: D20CheckKind = D20CheckKind::Skill(Skill::Athletics);

const COAT: &str = "action.item.coat_with_basic_poison";
const POISON: &str = "effect.item.basic_poison";
const THROW_NET: &str = "action.item.throw_net";
const FREE: &str = "action.item.free_from_net";
const NETTED: &str = "effect.item.netted";
const RESTRAINED: &str = "effect.condition.restrained";

/// A fighter carrying `item`, a cleric beside it, and `monster` 1 meter off.
fn fighter_and(monster: &str, item: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .position([0.0, 0.0, 1.0], true)
        .spawn();
    scenario
        .spawn_monster("target", monster)
        .position([1.0, 0.0, 0.0], true)
        .spawn();
    scenario.probe("fighter").give_item(item);
    scenario
}

fn carried(scenario: &Scenario, item: &str) -> usize {
    systems::inventory::item_count(
        &scenario.engine_state.world,
        scenario.entity("fighter"),
        &ItemId::new("nat20_core", item),
    )
}

/// The fighter swings the weapon in its main hand at the target.
fn swing(scenario: &mut Scenario, outcome: D20CheckOutcome) {
    scenario
        .probe("fighter")
        .d20_force_outcome(MELEE_ATTACK_ROLL, outcome)
        .act("action.melee_attack")
        .context_filter(|context, _| {
            context == &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
        })
        .target_entity("target")
        .perform();
    scenario.update(5.0);
}

/// The damage types of each damage roll the fighter dealt, newest first.
fn dealt(scenario: &Scenario) -> Vec<Vec<DamageType>> {
    scenario
        .event_filter()
        .actor("fighter")
        .filter()
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::ActionResult { result, .. } => Some(result),
            _ => None,
        })
        .flat_map(|result| result.components.iter())
        .filter_map(|component| match component {
            ActionResultComponent::Damage(damage) => damage.damage_roll.as_ref().map(|roll| {
                roll.components
                    .iter()
                    .map(|component| component.damage_type)
                    .collect()
            }),
            _ => None,
        })
        .collect()
}

fn coat(scenario: &mut Scenario) {
    scenario.probe("fighter").act(COAT).perform();
    scenario.update(5.0);
}

#[test]
fn coating_a_weapon_is_a_bonus_action_that_uses_up_the_vial() {
    let mut scenario = fighter_and("monster.ogre", "item.basic_poison");
    coat(&mut scenario);
    scenario
        .probe("fighter")
        .assert_effect(POISON)
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource("resource.action", Operator::Equal(1));
    assert_eq!(carried(&scenario, "item.basic_poison"), 0);
}

#[test]
fn the_next_hit_that_cuts_deals_an_extra_1d4_poison_and_spends_it() {
    // The fighter's Greatsword deals Slashing damage
    let mut scenario = fighter_and("monster.ogre", "item.basic_poison");
    coat(&mut scenario);
    swing(&mut scenario, D20CheckOutcome::Success);
    let hits = dealt(&scenario);
    assert_eq!(hits.len(), 1);
    assert!(hits[0].contains(&DamageType::Poison), "{hits:?}");
    scenario.probe("fighter").assert_no_effect(POISON);

    // Spent: the next hit is a plain one
    scenario.probe("fighter").end_turn();
    swing(&mut scenario, D20CheckOutcome::Success);
    let hits = dealt(&scenario);
    assert!(!hits[0].contains(&DamageType::Poison), "{hits:?}");
}

#[test]
fn a_miss_keeps_the_poison_on_the_weapon() {
    let mut scenario = fighter_and("monster.ogre", "item.basic_poison");
    coat(&mut scenario);
    swing(&mut scenario, D20CheckOutcome::Failure);
    scenario.probe("fighter").assert_effect(POISON);
}

#[test]
fn a_thrown_net_restrains_on_a_failed_save_and_is_spent() {
    let mut scenario = fighter_and("monster.goblin_warrior", "item.net");
    scenario
        .probe("target")
        .d20_force_outcome(DEXTERITY_SAVE, D20CheckOutcome::Failure);
    scenario
        .probe("fighter")
        .act(THROW_NET)
        .target_entity("target")
        .perform();
    scenario.update(5.0);
    scenario
        .probe("target")
        .assert_effect(NETTED)
        .assert_effect(RESTRAINED);
    assert_eq!(carried(&scenario, "item.net"), 0);
}

#[test]
fn a_net_dodged_restrains_nothing() {
    let mut scenario = fighter_and("monster.goblin_warrior", "item.net");
    scenario
        .probe("target")
        .d20_force_outcome(DEXTERITY_SAVE, D20CheckOutcome::Success);
    scenario
        .probe("fighter")
        .act(THROW_NET)
        .target_entity("target")
        .perform();
    scenario.update(5.0);
    scenario.probe("target").assert_no_effect(NETTED);
    assert_eq!(carried(&scenario, "item.net"), 0);
}

#[test]
fn a_huge_creature_is_no_target_for_a_net() {
    // "The target succeeds automatically if it is Huge or larger"
    let mut scenario = fighter_and("monster.awakened_tree", "item.net");
    scenario
        .probe("fighter")
        .act(THROW_NET)
        .target_entity("target")
        .assert_perform_fails();
}

#[test]
fn a_creature_within_5_feet_frees_the_netted_one_with_dc_10_athletics() {
    let mut scenario = fighter_and("monster.goblin_warrior", "item.net");
    // The goblin nets the fighter; the cleric beside it pulls it free
    scenario.probe("target").give_item("item.net");
    scenario
        .probe("fighter")
        .d20_force_outcome(DEXTERITY_SAVE, D20CheckOutcome::Failure);
    scenario
        .probe("target")
        .act(THROW_NET)
        .target_entity("fighter")
        .perform();
    scenario.update(5.0);
    scenario.probe("fighter").assert_effect(RESTRAINED);

    scenario
        .probe("cleric")
        .d20_force_outcome(ATHLETICS, D20CheckOutcome::Failure)
        .act(FREE)
        .target_entity("fighter")
        .perform();
    scenario.update(5.0);
    scenario.probe("fighter").assert_effect(RESTRAINED);
    scenario
        .event_filter()
        .actor("cleric")
        .d20_dc(ATHLETICS, 10)
        .assert_event_count(1);

    scenario.probe("cleric").end_turn();
    scenario
        .probe("cleric")
        .d20_force_outcome(ATHLETICS, D20CheckOutcome::Success)
        .act(FREE)
        .target_entity("fighter")
        .perform();
    scenario.update(5.0);
    scenario
        .probe("fighter")
        .assert_no_effect(NETTED)
        .assert_no_effect(RESTRAINED);
}

#[test]
fn only_a_netted_creature_can_be_freed() {
    let mut scenario = fighter_and("monster.goblin_warrior", "item.net");
    scenario
        .probe("cleric")
        .act(FREE)
        .target_entity("fighter")
        .assert_perform_fails();
}

#[test]
fn cutting_the_net_apart_frees_the_creature() {
    // "Destroying the Net (AC 10; 5 HP; Immunity to Bludgeoning, Poison, and
    // Psychic damage) also frees the target"
    let mut scenario = fighter_and("monster.goblin_warrior", "item.net");
    scenario
        .probe("target")
        .d20_force_outcome(DEXTERITY_SAVE, D20CheckOutcome::Failure);
    scenario
        .probe("fighter")
        .act(THROW_NET)
        .target_entity("target")
        .perform();
    scenario.update(5.0);
    // The fighter's Greatsword (2d6 + 3 Slashing) deals 5 at least
    scenario.probe("fighter").end_turn();
    scenario
        .probe("fighter")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.attack_web")
        .context_filter(|context, _| {
            context == &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
        })
        .target_entity("target")
        .perform();
    scenario.update(5.0);
    scenario
        .probe("target")
        .assert_no_effect(NETTED)
        .assert_no_effect(RESTRAINED);
}
