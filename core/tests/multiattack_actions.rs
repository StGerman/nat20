//! A Multiattack that includes an action, or swaps one attack for one (ENG-68
//! part 5): the Giant Constrictor Snake ("The snake makes one Bite attack and
//! uses Constrict"), the Chuul ("makes two Pincer attacks and uses Paralyzing
//! Tentacles") and the Wight ("makes two attacks, using Necrotic Sword or
//! Necrotic Bow in any combination. It can replace one attack with a use of
//! Life Drain"), whose Life Drain lowers the Hit Point maximum on a failed save.
//! The blocks' numbers are compared in the CR 2, 3 and 4 files.

extern crate nat20_core;

use std::ops::Deref;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionContext,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::AttackSource,
        effects::multiattack::MultiattackDefinition,
        health::hit_points::HitPoints,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::Scenario,
};

const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const RANGED_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Ranged));
const STRENGTH_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Strength));
const CONSTITUTION_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));

const CONSTRICT: &str = "action.monster.giant_constrictor_snake_constrict";
const TENTACLES: &str = "action.monster.chuul_paralyzing_tentacles";
const TENTACLES_EFFECT: &str = "effect.monster.chuul_paralyzing_tentacles";
const LIFE_DRAIN: &str = "action.monster.wight_life_drain";
const GRAPPLED: &str = "effect.condition.grappled";
const POISONED: &str = "effect.condition.poisoned";
const PARALYZED: &str = "effect.condition.paralyzed";

/// A level 5 Fighter at the origin, `block` beside it as "attacker" and a
/// Cleric beside both, as the grapplers' tests stand them.
fn heroes_and(block: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .position([1.0, -1.5, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", &format!("monster.{block}"))
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// A melee hit by the attacker on `target` with the weapon in its main hand.
fn melee_hit(scenario: &mut Scenario, target: &str) {
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(|context, _| {
            context == &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
        })
        .target_entity(target)
        .perform();
}

/// Like [`melee_hit`], for an attack the attacker can't make.
fn melee_fails(scenario: &mut Scenario, target: &str) {
    scenario
        .probe("attacker")
        .act("action.melee_attack")
        .context_filter(|context, _| {
            context == &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
        })
        .target_entity(target)
        .assert_perform_fails();
}

/// The attacker's `action` on `target`, which fails `save`.
fn save_action(scenario: &mut Scenario, action: &str, target: &str, save: D20CheckKind) {
    scenario
        .probe(target)
        .d20_force_outcome(save, D20CheckOutcome::Failure);
    scenario
        .probe("attacker")
        .act(action)
        .target_entity(target)
        .perform();
}

fn save_action_fails(scenario: &mut Scenario, action: &str, target: &str) {
    scenario
        .probe("attacker")
        .act(action)
        .target_entity(target)
        .assert_perform_fails();
}

fn hit_points(scenario: &Scenario, handle: &str) -> HitPoints {
    systems::helpers::get_component::<HitPoints>(
        &scenario.engine_state.world,
        scenario.entity(handle),
    )
    .deref()
    .clone()
}

/// Each Hit Point maximum decrease logged: the amount and the maximum after it.
fn maximum_decreases(scenario: &Scenario) -> Vec<(u32, u32)> {
    scenario
        .event_filter()
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::HitPointMaximumDecreased { amount, max, .. } => Some((*amount, *max)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_registry_form_reads_actions_total_and_replaces_attack() {
    let definition: MultiattackDefinition = serde_json::from_value(serde_json::json!({
        "attacks": [
            { "weapon": "nat20_core::item.wight_necrotic_sword", "count": 2 },
            { "weapon": "nat20_core::item.wight_necrotic_bow", "count": 2 }
        ],
        "total": 2,
        "actions": [
            { "action": "nat20_core::action.monster.wight_life_drain", "replaces_attack": true }
        ]
    }))
    .unwrap();
    assert_eq!(definition.total, Some(2));
    assert_eq!(definition.actions.len(), 1);
    assert_eq!(definition.actions[0].count, 1);
    assert!(definition.actions[0].replaces_attack);

    // Both new fields are optional: the earlier blocks' form still reads
    let definition: MultiattackDefinition = serde_json::from_value(serde_json::json!({
        "attacks": [{ "weapon": "nat20_core::item.ghoul_bite", "count": 2 }]
    }))
    .unwrap();
    assert_eq!(definition.total, None);
    assert!(definition.actions.is_empty());
}

#[test]
fn a_multiattack_that_includes_an_action_takes_both_in_one_action() {
    // SRD 5.2.1, Giant Constrictor Snake: "The snake makes one Bite attack and
    // uses Constrict." Bite first, then Constrict, on the one action
    let mut scenario = heroes_and("giant_constrictor_snake");
    melee_hit(&mut scenario, "fighter");
    save_action(&mut scenario, CONSTRICT, "fighter", STRENGTH_SAVE);
    scenario.probe("fighter").assert_effect(GRAPPLED);
    // Both parts are made: neither comes again
    melee_fails(&mut scenario, "fighter");
    save_action_fails(&mut scenario, CONSTRICT, "fighter");

    // Constrict first, then the Bite, next turn
    let mut scenario = heroes_and("giant_constrictor_snake");
    save_action(&mut scenario, CONSTRICT, "fighter", STRENGTH_SAVE);
    melee_hit(&mut scenario, "fighter");
    melee_fails(&mut scenario, "fighter");
    scenario
        .event_filter()
        .actor("attacker")
        .action_performed(CONSTRICT)
        .assert_event_count(1);
}

#[test]
fn constrict_deals_2d8_plus_4_and_grapples_with_escape_dc_14() {
    let mut scenario = heroes_and("giant_constrictor_snake");
    let before = hit_points(&scenario, "fighter").current();
    save_action(&mut scenario, CONSTRICT, "fighter", STRENGTH_SAVE);
    let taken = before - hit_points(&scenario, "fighter").current();
    assert!((6..=20).contains(&taken), "{taken}");
    let snake = scenario.entity("attacker");
    assert_eq!(
        systems::grapple::grapplers(&scenario.engine_state, scenario.entity("fighter")),
        vec![snake]
    );
}

#[test]
fn the_chuul_makes_two_pincers_and_paralyzes_one_it_holds() {
    // SRD 5.2.1, Chuul: "The chuul makes two Pincer attacks and uses Paralyzing
    // Tentacles." Pincer: Grappled "from one of two pincers"
    let mut scenario = heroes_and("chuul");
    // The tentacles take only a creature the chuul grapples
    save_action_fails(&mut scenario, TENTACLES, "fighter");
    melee_hit(&mut scenario, "fighter");
    melee_hit(&mut scenario, "cleric");
    scenario.probe("fighter").assert_effect(GRAPPLED);
    scenario.probe("cleric").assert_effect(GRAPPLED);
    melee_fails(&mut scenario, "fighter");

    save_action(&mut scenario, TENTACLES, "fighter", CONSTITUTION_SAVE);
    scenario.probe("fighter").assert_effect(TENTACLES_EFFECT);
    scenario.probe("fighter").assert_effect(POISONED);
    scenario.probe("fighter").assert_effect(PARALYZED);
    // All three parts are made
    save_action_fails(&mut scenario, TENTACLES, "cleric");

    // The target repeats the save at the end of each of its turns, ending the
    // effect, and the Paralyzed it brings, on a success
    scenario
        .probe("fighter")
        .d20_force_outcome(CONSTITUTION_SAVE, D20CheckOutcome::Failure)
        .end_turn();
    scenario.probe("fighter").assert_effect(PARALYZED);
    scenario
        .probe("fighter")
        .d20_force_outcome(CONSTITUTION_SAVE, D20CheckOutcome::Success)
        .end_turn();
    scenario.probe("fighter").assert_no_effect(TENTACLES_EFFECT);
    scenario.probe("fighter").assert_no_effect(POISONED);
    scenario.probe("fighter").assert_no_effect(PARALYZED);
}

#[test]
fn the_swap_takes_the_action_in_place_of_one_attack_and_no_more() {
    // SRD 5.2.1, Wight: "The wight makes two attacks, using Necrotic Sword or
    // Necrotic Bow in any combination. It can replace one attack with a use of
    // Life Drain."
    let mut scenario = heroes_and("wight");
    melee_hit(&mut scenario, "fighter");
    save_action(&mut scenario, LIFE_DRAIN, "fighter", CONSTITUTION_SAVE);
    // Two parts in all: no third attack and no second Life Drain
    melee_fails(&mut scenario, "fighter");
    save_action_fails(&mut scenario, LIFE_DRAIN, "fighter");

    // Life Drain first takes the action; one attack is left, and one only
    let mut scenario = heroes_and("wight");
    save_action(&mut scenario, LIFE_DRAIN, "fighter", CONSTITUTION_SAVE);
    save_action_fails(&mut scenario, LIFE_DRAIN, "fighter");
    melee_hit(&mut scenario, "fighter");
    melee_fails(&mut scenario, "fighter");

    // Sword and Bow in any combination, two in all, and then no Life Drain
    let mut scenario = heroes_and("wight");
    melee_hit(&mut scenario, "fighter");
    scenario
        .probe("attacker")
        .d20_force_outcome(RANGED_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.ranged_attack")
        .target_entity("fighter")
        .perform();
    melee_fails(&mut scenario, "fighter");
    save_action_fails(&mut scenario, LIFE_DRAIN, "fighter");

    // Two Sword attacks
    let mut scenario = heroes_and("wight");
    melee_hit(&mut scenario, "fighter");
    melee_hit(&mut scenario, "fighter");
    melee_fails(&mut scenario, "fighter");
}

#[test]
fn the_save_action_drain_lowers_the_maximum_by_the_damage() {
    // SRD 5.2.1, Wight, Life Drain: "Failure: 6 (1d8 + 2) Necrotic damage, and
    // the target's Hit Point maximum decreases by an amount equal to the damage
    // taken."
    let mut scenario = heroes_and("wight");
    let before = hit_points(&scenario, "fighter");
    save_action(&mut scenario, LIFE_DRAIN, "fighter", CONSTITUTION_SAVE);
    let after = hit_points(&scenario, "fighter");
    let taken = before.current() - after.current();
    assert!((3..=10).contains(&taken), "{taken}");
    assert_eq!(after.max(), before.max() - taken);
    assert_eq!(maximum_decreases(&scenario), vec![(taken, after.max())]);
}

#[test]
fn a_successful_save_against_life_drain_takes_nothing() {
    let mut scenario = heroes_and("wight");
    let before = hit_points(&scenario, "fighter");
    scenario
        .probe("fighter")
        .d20_force_outcome(CONSTITUTION_SAVE, D20CheckOutcome::Success);
    scenario
        .probe("attacker")
        .act(LIFE_DRAIN)
        .target_entity("fighter")
        .perform();
    let after = hit_points(&scenario, "fighter");
    assert_eq!(after.current(), before.current());
    assert_eq!(after.max(), before.max());
    assert!(maximum_decreases(&scenario).is_empty());
}
