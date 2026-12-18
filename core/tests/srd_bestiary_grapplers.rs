//! The SRD bestiary's other grapplers (MON-22): Crocodile, Giant Scorpion and
//! Grick. Giant Crab and Constrictor Snake landed with Grappled
//! (`srd_bestiary_grappled.rs`), the Bugbears with ENG-68 parts 3 and 4, and the
//! Chuul and Giant Constrictor Snake with ENG-68 part 5 (`multiattack_actions.rs`),
//! the Ankheg with ENG-68 part 6 (`recharge_attacks_and_line.rs`), the Giant
//! Toad and Animated Rug of Smothering with ENG-68 parts 15 and 16
//! (`swallow_and_smother.rs`), and the Mimic with ENG-68 part 21
//! (`adhesive_and_object_form.rs`).
//! `stat_blocks_match_the_srd` already compares their numbers; this file
//! compares each attack's bonus, damage dice and damage type and each escape
//! DC, as the engine derives them from the block, with the seed (B5), and tests
//! each grapple and Multiattack (B6).

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        actions::action::ActionContext,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::AttackSource,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        skill::Skill,
        time::TimeMode,
    },
    systems,
    test_utils::scenario::Scenario,
};

/// Block id -> seed row.
const GRAPPLERS: &[(&str, &str)] = &[
    ("crocodile", "crocodile"),
    ("giant_scorpion", "giant-scorpion"),
    ("grick", "grick"),
];

const GRAPPLED: &str = "effect.condition.grappled";
const RESTRAINED: &str = "effect.condition.restrained";
const ESCAPE: &str = "action.escape";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const ATHLETICS: D20CheckKind = D20CheckKind::Skill(Skill::Athletics);

/// The first weapon of a block is held in the main hand, the second in the off
/// hand.
const MAIN: EquipmentSlot = EquipmentSlot::MeleeMainHand;
const OFF: EquipmentSlot = EquipmentSlot::MeleeOffHand;

#[test]
fn grapplers_attacks_saves_and_escape_dcs_match_the_srd() {
    common::attacks_match_the_srd(GRAPPLERS);
}

/// A level 5 Fighter at the origin, `monster` beside it and a Cleric beside
/// both.
fn heroes_and(monster: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", monster)
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .position([1.0, 1.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// Spawns `monster` as a target within reach of the attacker.
fn spawn_target(scenario: &mut Scenario, handle: &str, monster: &str) {
    scenario
        .spawn_monster(handle, monster)
        .position([1.0, -1.5, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
}

/// A hit by the attacker on `target` with the weapon in `slot`.
fn hit(scenario: &mut Scenario, target: &str, slot: EquipmentSlot) {
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity(target)
        .perform();
}

/// Like [`hit`], for an attack the attacker can't make.
fn hit_fails(scenario: &mut Scenario, target: &str, slot: EquipmentSlot) {
    scenario
        .probe("attacker")
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity(target)
        .assert_perform_fails();
}

fn escape(scenario: &mut Scenario, handle: &str, outcome: D20CheckOutcome) {
    scenario
        .probe(handle)
        .d20_force_outcome(ATHLETICS, outcome)
        .act(ESCAPE)
        .variant("variant.escape.athletics")
        .target_grappler()
        .perform();
}

fn grapplers_of(scenario: &Scenario, handle: &str) -> Vec<hecs::Entity> {
    systems::grapple::grapplers(&scenario.engine_state, scenario.entity(handle))
}

#[test]
fn the_crocodile_s_bite_grapples_and_restrains_until_the_escape() {
    // SRD 5.2.1, Crocodile, Bite: "If the target is a Medium or smaller
    // creature, it has the Grappled condition (escape DC 12). While Grappled,
    // the target has the Restrained condition."
    let mut scenario = heroes_and("monster.crocodile");
    hit(&mut scenario, "fighter", MAIN);
    scenario
        .probe("fighter")
        .assert_effect(GRAPPLED)
        .assert_effect(RESTRAINED);
    assert_eq!(
        grapplers_of(&scenario, "fighter"),
        vec![scenario.entity("attacker")]
    );

    escape(&mut scenario, "fighter", D20CheckOutcome::Success);
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(ATHLETICS, 12)
        .assert_event();
    scenario
        .probe("fighter")
        .assert_no_effect(GRAPPLED)
        .assert_no_effect(RESTRAINED);
}

#[test]
fn the_crocodile_holds_one_and_bites_only_what_it_holds() {
    let mut scenario = heroes_and("monster.crocodile");
    hit(&mut scenario, "fighter", MAIN);
    scenario.probe("attacker").end_turn();
    hit_fails(&mut scenario, "cleric", MAIN);
    hit(&mut scenario, "fighter", MAIN);
}

#[test]
fn the_crocodile_does_not_grapple_a_large_creature() {
    // A Constrictor Snake is Large
    let mut scenario = heroes_and("monster.crocodile");
    spawn_target(&mut scenario, "snake", "monster.constrictor_snake");
    let before = scenario.probe("snake").hp();
    hit(&mut scenario, "snake", MAIN);
    assert!(scenario.probe("snake").hp() < before, "the Bite still hits");
    scenario
        .probe("snake")
        .assert_no_effect(GRAPPLED)
        .assert_no_effect(RESTRAINED);
}

#[test]
fn the_grick_makes_one_beak_and_one_tentacles_attack() {
    // SRD 5.2.1, Grick: "The grick makes one Beak attack and one Tentacles
    // attack."
    let mut scenario = heroes_and("monster.grick");
    hit(&mut scenario, "fighter", MAIN);
    assert_eq!(scenario.probe("attacker").resource("resource.action"), 0);
    hit_fails(&mut scenario, "fighter", MAIN);
    hit(&mut scenario, "fighter", OFF);
    scenario
        .event_filter()
        .actor("attacker")
        .action_performed("action.melee_attack")
        .assert_event_count(2);
    hit_fails(&mut scenario, "fighter", MAIN);
    hit_fails(&mut scenario, "fighter", OFF);
}

#[test]
fn the_grick_s_tentacles_grapple_one_medium_creature_and_its_beak_does_not() {
    // SRD 5.2.1, Grick, Tentacles: "If the target is a Medium or smaller
    // creature, it has the Grappled condition (escape DC 12) from all four
    // tentacles."
    let mut scenario = heroes_and("monster.grick");
    hit(&mut scenario, "fighter", MAIN);
    scenario.probe("fighter").assert_no_effect(GRAPPLED);
    hit(&mut scenario, "fighter", OFF);
    scenario.probe("fighter").assert_effect(GRAPPLED);

    // All four tentacles hold the Fighter: the Cleric can't be targeted
    scenario.probe("attacker").end_turn();
    hit_fails(&mut scenario, "cleric", OFF);

    escape(&mut scenario, "fighter", D20CheckOutcome::Success);
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(ATHLETICS, 12)
        .assert_event();
    scenario.probe("fighter").assert_no_effect(GRAPPLED);
}

#[test]
fn the_grick_does_not_grapple_a_large_creature() {
    let mut scenario = heroes_and("monster.grick");
    spawn_target(&mut scenario, "snake", "monster.constrictor_snake");
    let before = scenario.probe("snake").hp();
    hit(&mut scenario, "snake", OFF);
    assert!(
        scenario.probe("snake").hp() < before,
        "the Tentacles still hit"
    );
    scenario.probe("snake").assert_no_effect(GRAPPLED);
}

#[test]
fn the_giant_scorpion_makes_two_claws_and_one_sting_and_holds_two() {
    // SRD 5.2.1, Giant Scorpion: "The scorpion makes two Claw attacks and one
    // Sting attack." Claw: "If the target is a Large or smaller creature, it has
    // the Grappled condition (escape DC 13) from one of two claws."
    let mut scenario = heroes_and("monster.giant_scorpion");
    hit(&mut scenario, "fighter", MAIN);
    hit(&mut scenario, "cleric", MAIN);
    hit_fails(&mut scenario, "fighter", MAIN);
    hit(&mut scenario, "fighter", OFF);
    scenario
        .event_filter()
        .actor("attacker")
        .action_performed("action.melee_attack")
        .assert_event_count(3);
    hit_fails(&mut scenario, "fighter", OFF);

    let scorpion = scenario.entity("attacker");
    assert_eq!(grapplers_of(&scenario, "fighter"), vec![scorpion]);
    assert_eq!(grapplers_of(&scenario, "cleric"), vec![scorpion]);

    escape(&mut scenario, "fighter", D20CheckOutcome::Success);
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(ATHLETICS, 13)
        .assert_event();
    scenario.probe("fighter").assert_no_effect(GRAPPLED);
    scenario.probe("cleric").assert_effect(GRAPPLED);
}

#[test]
fn the_giant_scorpion_grapples_a_large_creature_but_not_a_huge_one() {
    // A Constrictor Snake is Large and a Giant Elk Huge
    let mut scenario = heroes_and("monster.giant_scorpion");
    spawn_target(&mut scenario, "snake", "monster.constrictor_snake");
    scenario
        .spawn_monster("elk", "monster.giant_elk")
        .position([3.0, 0.5, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    hit(&mut scenario, "snake", MAIN);
    scenario.probe("snake").assert_effect(GRAPPLED);
    let before = scenario.probe("elk").hp();
    hit(&mut scenario, "elk", MAIN);
    assert!(scenario.probe("elk").hp() < before, "the Claw still hits");
    scenario.probe("elk").assert_no_effect(GRAPPLED);
}

#[test]
fn the_giant_scorpion_s_sting_never_grapples() {
    let mut scenario = heroes_and("monster.giant_scorpion");
    hit(&mut scenario, "fighter", OFF);
    scenario.probe("fighter").assert_no_effect(GRAPPLED);
}
