//! Swarms (ENG-61), with the Swarm of Rats (CR 1/4) that proves them. SRD 5.2.1,
//! Swarm of Rats, Swarm: "The swarm can occupy another creature's space and vice
//! versa, and the swarm can move through any opening large enough for a Tiny rat.
//! The swarm can't regain Hit Points or gain Temporary Hit Points." Bites: "Hit: 5
//! (2d4) Piercing damage, or 2 (1d4) Piercing damage if the swarm is Bloodied."
//!
//! One test per clause built: S1 (a swarm and another creature may end a move in
//! each other's space), S3 (no Hit Points regained, no Temporary Hit Points) and
//! S4 (the lower dice while Bloodied). S2, moving through a Tiny opening, is not
//! modelled (PROGRESS.md).

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        health::{bloodied, hit_points::HitPoints},
        items::equipment::weapon::WeaponKind,
        modifier::{ModifierKindResult, ModifierSource},
        time::TimeMode,
    },
    engine::event::EventKind,
    systems::{self, time::RestKind},
    test_utils::{fixtures, scenario::Scenario},
};
use parry3d::na::Point3;
use serde_json::Value;
use uom::si::{f32::Length, length::meter};

const SWARM: &str = "effect.monster.swarm";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

/// A level 5 fighter at the origin and a swarm of rats 1 m away.
fn rats_scenario() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("rats", "monster.swarm_of_rats")
        .position([1.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

fn hp(scenario: &Scenario, handle: &str) -> u32 {
    systems::helpers::get_component::<HitPoints>(
        &scenario.engine_state.world,
        scenario.entity(handle),
    )
    .current()
}

#[test]
fn the_swarm_of_rats_bites_match_the_srd() {
    common::attacks_match_the_srd(&[("swarm_of_rats", "swarm-of-rats")]);
}

#[test]
fn the_bites_lower_dice_are_the_seed_s_alternative_damage() {
    // The rider's replacing dice are the seed's "alternative_damage"
    let seed = common::seed();
    let attack = &seed["swarm-of-rats"]["attacks"][0];
    assert_eq!(attack["entry"], "Bites");
    let mut engine_state = fixtures::engine::engine_state();
    let rats = common::spawn(&mut engine_state, "swarm_of_rats");
    let riders: Vec<(String, Value)> = systems::effects::effects(&engine_state.world, rats)
        .values()
        .filter_map(|instance| instance.effect().attack_rider.clone())
        .filter_map(|rider| rider.damage)
        .filter(|damage| damage.replaces)
        .map(|damage| {
            (
                damage.dice.to_string(),
                serde_json::to_value(damage.damage_type).unwrap(),
            )
        })
        .collect();
    let stated: Vec<(String, Value)> = attack["alternative_damage"]
        .as_array()
        .unwrap()
        .iter()
        .map(|part| {
            (
                part["dice"].as_str().unwrap().to_string(),
                part["type"].clone(),
            )
        })
        .collect();
    assert_eq!(riders, stated);
}

#[test]
fn s1_a_swarm_may_end_its_move_in_another_creature_s_space_and_vice_versa() {
    let mut scenario = rats_scenario();
    let (fighter, rats) = (scenario.entity("fighter"), scenario.entity("rats"));
    let origin = Point3::new(0.0, 0.0, 0.0);
    let rats_spot = Point3::new(1.0, 0.0, 0.0);
    let engine_state = &scenario.engine_state;
    assert!(
        systems::movement::is_free_spot(engine_state, rats, &origin),
        "the swarm in the fighter's space"
    );
    assert!(
        systems::movement::is_free_spot(engine_state, fighter, &rats_spot),
        "the fighter in the swarm's space"
    );

    // Not a swarm: the fighter's space is not free to a Rat
    scenario
        .spawn_monster("rat", "monster.rat")
        .position([-1.0, 0.0, 0.0], true)
        .spawn();
    let rat = scenario.entity("rat");
    assert!(!systems::movement::is_free_spot(
        &scenario.engine_state,
        rat,
        &origin
    ));

    // A real move ends there
    scenario.movement("fighter", [1.0, 0.0, 0.0]);
    scenario
        .probe("fighter")
        .assert_position([1.0, 0.0, 0.0], Length::new::<meter>(0.05));
}

#[test]
fn s3_a_swarm_regains_no_hit_points() {
    let mut scenario = rats_scenario();
    // It enters the world at its full 14
    assert_eq!(hp(&scenario, "rats"), 14);
    scenario.probe("rats").damage(5, DamageType::Fire);
    assert_eq!(hp(&scenario, "rats"), 9);
    let rats = scenario.entity("rats");
    assert_eq!(
        systems::health::heal(&mut scenario.engine_state.world, rats, 5),
        None
    );
    assert_eq!(hp(&scenario, "rats"), 9, "healing");
    scenario.probe("rats").rest(RestKind::Long);
    assert_eq!(hp(&scenario, "rats"), 9, "a Long Rest");

    // A creature that is not a swarm heals as before
    scenario.probe("fighter").damage(5, DamageType::Fire);
    let fighter = scenario.entity("fighter");
    let before = hp(&scenario, "fighter");
    systems::health::heal(&mut scenario.engine_state.world, fighter, 5);
    assert_eq!(hp(&scenario, "fighter"), before + 5);
}

fn temp_hp(scenario: &mut Scenario, handle: &str) -> u32 {
    let mut temp = 0;
    scenario.probe(handle).component::<HitPoints>(|hit_points| {
        temp = hit_points.temp().map_or(0, |temp| temp.amount());
    });
    temp
}

#[test]
fn s3_a_swarm_gains_no_temporary_hit_points() {
    // An orc's Adrenaline Rush grants Temporary Hit Points equal to its
    // Proficiency Bonus; the same orc made a swarm gains none
    for (swarm, expected) in [(false, 2), (true, 0)] {
        let mut scenario = Scenario::new();
        scenario
            .spawn_hero("orc", "hero.fighter")
            .species("species.orc", None)
            .spawn();
        if swarm {
            scenario.probe("orc").apply_effect(SWARM);
        }
        scenario.act("orc", "action.orc.adrenaline_rush").perform();
        assert_eq!(temp_hp(&mut scenario, "orc"), expected, "swarm: {swarm}");
    }
}

/// The swarm's Bites hit the fighter: the dice of the weapon's own damage.
fn bites_dice(scenario: &mut Scenario) -> String {
    scenario
        .probe("rats")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    let rats = scenario.entity("rats");
    let rolled = scenario
        .engine_state
        .event_log
        .events
        .iter()
        .rev()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollPerformed { actor, result } if actor.id() == rats => {
                Some(result.clone())
            }
            _ => None,
        })
        .expect("the Bites hit");
    assert_eq!(rolled.components.len(), 1, "{rolled:?}");
    match rolled.components[0].result.get(&ModifierSource::Base) {
        Some(ModifierKindResult::Dice(dice)) => dice.dice().to_string(),
        other => panic!("unexpected Bites damage {other:?} in {rolled:?}"),
    }
}

#[test]
fn s4_the_bites_deal_1d4_while_the_swarm_is_bloodied_and_2d4_otherwise() {
    let mut scenario = rats_scenario();
    let rats = scenario.entity("rats");
    assert_eq!(bites_dice(&mut scenario), "2d4", "unhurt");
    // 14 Hit Points: 8 is above half, 7 is half or fewer
    scenario.probe("rats").damage(6, DamageType::Fire);
    assert!(!bloodied::is_bloodied(&scenario.engine_state.world, rats));
    scenario.probe("rats").end_turn();
    assert_eq!(bites_dice(&mut scenario), "2d4", "8 of 14");
    scenario.probe("rats").damage(1, DamageType::Fire);
    assert!(bloodied::is_bloodied(&scenario.engine_state.world, rats));
    scenario.probe("rats").end_turn();
    assert_eq!(bites_dice(&mut scenario), "1d4", "Bloodied");
}

#[test]
fn the_swarm_of_rats_can_t_be_knocked_prone_or_grappled() {
    let mut scenario = rats_scenario();
    for condition in ["effect.condition.prone", "effect.condition.grappled"] {
        scenario.probe("rats").apply_effect(condition);
        scenario.probe("rats").assert_no_effect(condition);
    }
}
