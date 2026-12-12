extern crate nat20_core;

use nat20_core::{
    components::{
        d20::{D20CheckKind, D20CheckOutcome},
        damage::AttackSource,
        items::equipment::weapon::WeaponKind,
    },
    test_utils::scenario::{Operator, Scenario},
};
use uom::si::length::foot;

const USES: &str = "resource.goliath.giant_ancestry";
const PRONE: &str = "effect.condition.prone";
const MELEE: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

fn tumble_scenario(outcome: D20CheckOutcome) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("goliath", "hero.fighter")
        .species("species.goliath", Some("subspecies.goliath.hill"))
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("captain", "monster.guard_captain")
        .position([1.0, 0.0, 0.0], true)
        .spawn();
    scenario.probe("goliath").d20_force_outcome(MELEE, outcome);
    scenario
}

fn swing(scenario: &mut Scenario) {
    scenario
        .act("goliath", "action.melee_attack")
        .target_entity("captain")
        .perform();
}

#[test]
fn a_goliath_walks_35_feet_with_powerful_build_in_words() {
    let mut scenario = tumble_scenario(D20CheckOutcome::Failure);
    let mut probe = scenario.probe("goliath");
    assert_eq!(probe.movement_speed().get::<foot>().round(), 35.0);
    probe
        .assert_effect("effect.goliath.powerful_build")
        .assert_effect("effect.goliath.hills_tumble")
        .assert_resource(USES, Operator::Equal(2));
}

#[test]
fn hills_tumble_knocks_a_hit_target_prone_and_spends_a_use() {
    let mut scenario = tumble_scenario(D20CheckOutcome::Success);
    swing(&mut scenario);
    scenario.probe("captain").assert_effect(PRONE);
    scenario
        .probe("goliath")
        .assert_resource(USES, Operator::Equal(1));
}

#[test]
fn hills_tumble_spends_nothing_on_a_miss_or_a_target_already_prone() {
    let mut scenario = tumble_scenario(D20CheckOutcome::Failure);
    swing(&mut scenario);
    scenario.probe("captain").assert_no_effect(PRONE);
    scenario
        .probe("goliath")
        .assert_resource(USES, Operator::Equal(2));

    let mut scenario = tumble_scenario(D20CheckOutcome::Success);
    scenario.probe("captain").apply_effect(PRONE);
    swing(&mut scenario);
    scenario
        .probe("goliath")
        .assert_resource(USES, Operator::Equal(2));
}

#[test]
fn hills_tumble_spends_nothing_on_a_killing_blow() {
    let mut scenario = tumble_scenario(D20CheckOutcome::Success);
    let hp = scenario.probe("captain").hp();
    scenario
        .probe("captain")
        .damage(hp - 1, nat20_core::components::damage::DamageType::Force);
    swing(&mut scenario);
    assert!(!scenario.probe("captain").is_alive());
    scenario
        .probe("goliath")
        .assert_resource(USES, Operator::Equal(2));
}
