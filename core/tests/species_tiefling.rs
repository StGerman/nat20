//! SRD 5.2.1 Tiefling: Darkvision, Fiendish Legacy (Abyssal, Chthonic, Infernal: a
//! Resistance and a cantrip at level 1, a spell at character levels 3 and 5) and
//! Otherworldly Presence (Thaumaturgy).

extern crate nat20_core;

use nat20_core::{
    components::{
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
    },
    systems::vision,
    test_utils::scenario::Scenario,
};

fn tiefling(scenario: &mut Scenario, legacy: &str, level: u8) {
    scenario
        .spawn_hero("tiefling", "hero.fighter")
        .species(
            "species.tiefling",
            Some(&format!("subspecies.tiefling.{legacy}")),
        )
        .level(level)
        .spawn();
}

#[test]
fn a_tiefling_has_darkvision_60_and_thaumaturgy() {
    let mut scenario = Scenario::new();
    tiefling(&mut scenario, "infernal", 1);
    let entity = scenario.entity("tiefling");
    assert_eq!(vision::darkvision_feet(&scenario.engine_state, entity), 60);
    scenario
        .probe("tiefling")
        .assert_action_available("action.thaumaturgy");
}

#[test]
fn each_legacy_gives_its_resistance_and_cantrip() {
    for (legacy, damage, cantrip) in [
        ("abyssal", DamageType::Poison, "action.poison_spray"),
        ("chthonic", DamageType::Necrotic, "action.chill_touch"),
        ("infernal", DamageType::Fire, "action.fire_bolt"),
    ] {
        let mut scenario = Scenario::new();
        tiefling(&mut scenario, legacy, 1);
        scenario
            .probe("tiefling")
            .assert_damage_resistance(damage)
            .assert_action_available(cantrip);
    }
}

#[test]
fn legacy_spells_come_at_levels_3_and_5() {
    for (legacy, third, fifth) in [
        ("abyssal", "action.ray_of_sickness", "action.hold_person"),
        (
            "chthonic",
            "action.false_life",
            "action.ray_of_enfeeblement",
        ),
        ("infernal", "action.hellish_rebuke", "action.darkness"),
    ] {
        let mut scenario = Scenario::new();
        tiefling(&mut scenario, legacy, 2);
        scenario
            .probe("tiefling")
            .assert_no_action(third)
            .assert_no_action(fifth);

        let mut scenario = Scenario::new();
        tiefling(&mut scenario, legacy, 3);
        scenario
            .probe("tiefling")
            .assert_action_available(third)
            .assert_no_action(fifth);

        let mut scenario = Scenario::new();
        tiefling(&mut scenario, legacy, 5);
        scenario
            .probe("tiefling")
            .assert_action_available(third)
            .assert_action_available(fifth);
    }
}

#[test]
fn chill_touch_deals_necrotic_damage_on_a_hit() {
    let mut scenario = Scenario::new();
    tiefling(&mut scenario, "chthonic", 1);
    scenario
        .spawn_monster("captain", "monster.guard_captain")
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    let before = scenario.probe("captain").hp();
    scenario.probe("tiefling").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Spell),
        D20CheckOutcome::Success,
    );
    scenario
        .act("tiefling", "action.chill_touch")
        .target_entity("captain")
        .perform();
    let after = scenario.probe("captain").hp();
    assert!((1..=10).contains(&(before - after)), "{before} -> {after}");
}
