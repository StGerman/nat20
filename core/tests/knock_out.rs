//! A melee attack knocks a creature out instead of killing it when the attacker means to
//! spare it (SRD 5.2.1, Damage and Healing, Knocking Out a Creature; nat20-table's design
//! what-never-worked, rules K1 and K2).

use nat20_core::{
    components::{
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        items::equipment::weapon::WeaponKind,
        skill::Skill,
        time::TimeStep,
    },
    systems,
    test_utils::scenario::{Operator, Scenario},
};

const KNOCKED_OUT: &str = "effect.condition.knocked_out";
const UNCONSCIOUS: &str = "effect.condition.unconscious";
const PRONE: &str = "effect.condition.prone";
const FIRST_AID: &str = "action.help.first_aid";

/// A fighter and a cleric beside a goblin at 1 Hit Point
fn yard() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .position([0.0, 0.0, 1.2], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.2, 0.0, 0.0], true)
        .spawn();
    let left = scenario.probe("goblin").hp() - 1;
    scenario
        .probe("goblin")
        .damage(left, DamageType::Force)
        .assert_hp(Operator::Equal(1));
    scenario
}

fn mean_to_spare(scenario: &mut Scenario, alive: bool) {
    let (fighter, goblin) = (scenario.entity("fighter"), scenario.entity("goblin"));
    systems::knock_out::spare(&mut scenario.engine_state.world, fighter, goblin, alive);
}

fn hit(scenario: &mut Scenario, action: &str, weapon: WeaponKind) {
    scenario
        .probe("fighter")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(weapon)),
            D20CheckOutcome::Success,
        )
        .act(action)
        .target_entity("goblin")
        .perform();
    scenario.update(5.0);
}

fn knocked_out_goblin() -> Scenario {
    let mut scenario = yard();
    mean_to_spare(&mut scenario, true);
    hit(&mut scenario, "action.melee_attack", WeaponKind::Melee);
    scenario
        .probe("goblin")
        .assert_hp(Operator::Equal(1))
        .assert_effect(KNOCKED_OUT)
        .assert_effect(UNCONSCIOUS)
        .assert_effect(PRONE);
    scenario
}

#[test]
fn a_sparing_melee_blow_knocks_out() {
    let mut scenario = knocked_out_goblin();
    assert!(scenario.probe("goblin").is_alive());
}

#[test]
fn a_blow_kills_without_the_wish_or_once_it_is_taken_back() {
    let mut scenario = yard();
    hit(&mut scenario, "action.melee_attack", WeaponKind::Melee);
    assert!(!scenario.probe("goblin").is_alive());

    let mut scenario = yard();
    mean_to_spare(&mut scenario, true);
    mean_to_spare(&mut scenario, false);
    hit(&mut scenario, "action.melee_attack", WeaponKind::Melee);
    assert!(!scenario.probe("goblin").is_alive());
}

#[test]
fn a_shot_kills_whatever_the_wish() {
    let mut scenario = yard();
    scenario.probe("fighter").equip("item.longbow");
    mean_to_spare(&mut scenario, true);
    hit(&mut scenario, "action.ranged_attack", WeaponKind::Ranged);
    assert!(!scenario.probe("goblin").is_alive());
}

#[test]
fn the_next_blow_kills_one_knocked_out() {
    let mut scenario = knocked_out_goblin();
    mean_to_spare(&mut scenario, false);
    scenario.probe("fighter").end_turn();
    hit(&mut scenario, "action.melee_attack", WeaponKind::Melee);
    assert!(!scenario.probe("goblin").is_alive());
    scenario.probe("goblin").assert_no_effect(KNOCKED_OUT);
}

#[test]
fn first_aid_brings_it_round() {
    let mut scenario = knocked_out_goblin();
    let medicine = D20CheckKind::Skill(Skill::Medicine);

    for (outcome, out) in [
        (D20CheckOutcome::Failure, true),
        (D20CheckOutcome::Success, false),
    ] {
        scenario
            .probe("cleric")
            .d20_force_outcome(medicine.clone(), outcome)
            .act(FIRST_AID)
            .target_entity("goblin")
            .perform();
        scenario.update(2.0);
        assert_eq!(scenario.probe("goblin").has_effect(UNCONSCIOUS), out);
        scenario.probe("cleric").end_turn();
    }
    // "When this condition ends, you remain Prone"
    scenario
        .probe("goblin")
        .assert_no_effect(KNOCKED_OUT)
        .assert_effect(PRONE)
        .assert_hp(Operator::Equal(1));
}

#[test]
fn first_aid_is_for_one_knocked_out() {
    let mut scenario = yard();
    let goblin = scenario.target("goblin");
    assert!(
        scenario
            .probe("cleric")
            .usable_on(FIRST_AID, goblin)
            .is_err()
    );
}

#[test]
fn any_healing_brings_it_round() {
    let mut scenario = knocked_out_goblin();
    let goblin = scenario.entity("goblin");
    systems::health::heal(&mut scenario.engine_state.world, goblin, 1);
    scenario.probe("cleric").act("action.dodge").perform();
    scenario
        .probe("goblin")
        .assert_hp(Operator::Equal(2))
        .assert_no_effect(UNCONSCIOUS);
}

#[test]
fn an_hour_brings_it_round() {
    let mut scenario = knocked_out_goblin();
    let goblin = scenario.entity("goblin");
    for (minutes, out) in [(59.0, true), (2.0, false)] {
        systems::time::advance_time(
            &mut scenario.engine_state,
            goblin,
            TimeStep::RealTime {
                delta_seconds: minutes * 60.0,
            },
        );
        scenario.update(0.0);
        assert_eq!(scenario.probe("goblin").has_effect(UNCONSCIOUS), out);
    }
}

#[test]
fn a_touch_spell_can_spare_and_a_ray_cannot() {
    let mut scenario = Scenario::new();
    scenario.spawn_hero("wizard", "hero.wizard").spawn();
    let wizard = scenario.entity("wizard");
    let can_spare = |spell: &str| {
        let id = nat20_core::components::id::ActionId::new("nat20_core", spell);
        systems::knock_out::can_spare(
            &scenario.engine_state.world,
            wizard,
            &id,
            None,
            &Default::default(),
        )
    };
    assert!(can_spare("spell.shocking_grasp"));
    assert!(!can_spare("spell.ray_of_frost"));
    assert!(!can_spare("spell.fireball"));
}
