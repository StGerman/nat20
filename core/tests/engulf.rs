//! Being inside another creature, and not breathing (SRD 5.2.1): the Gelatinous Cube's Engulf,
//! what it has room for, how its captives get out, and the Exhaustion of Suffocation.

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        health::hit_points::HitPoints,
        items::equipment::weapon::WeaponKind,
        saving_throw::SavingThrowKind,
        skill::Skill,
        species::CreatureSize,
    },
    engine::{command::PlayerId, event::EventKind},
    systems,
    test_utils::scenario::{Operator, Scenario},
};
use uom::si::{f32::Length, length::foot};
use uuid::Uuid;

const ENGULF: &str = "action.monster.gelatinous_cube_engulf";
const ENGULFED: &str = "effect.monster.gelatinous_cube_engulfed";
const RESTRAINED: &str = "effect.condition.restrained";
const BREAK_OUT: &str = "action.break_out_of_cube";
const PULL_OUT: &str = "action.pull_out_of_cube";
const MELEE: AttackSource = AttackSource::Weapon(WeaponKind::Melee);

#[test]
fn the_cubes_pseudopod_matches_the_srd() {
    common::attacks_match_the_srd(&[("gelatinous_cube", "gelatinous-cube")]);
}

fn feet(feet: f32) -> f32 {
    Length::new::<foot>(feet).get::<uom::si::length::meter>()
}

/// Nobody the AI plays
fn player() -> Option<PlayerId> {
    Some(PlayerId(Uuid::from_u128(1)))
}

fn sturdy(scenario: &mut Scenario, handle: &str) {
    let entity = scenario.entity(handle);
    scenario
        .engine_state
        .world
        .insert_one(entity, HitPoints::new(500))
        .unwrap();
}

/// The cube's turn in a fight: it stands at the origin, and each hero of level 5, 500 Hit
/// Points strong, so many feet east and south of it
fn fight(heroes: &[(&str, &str, [f32; 2])]) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("cube", "monster.gelatinous_cube")
        .position([0.0, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    for (handle, class, [east, south]) in heroes {
        scenario
            .spawn_hero(*handle, *class)
            .level(5)
            .position([feet(*east), 0.0, feet(*south)], true)
            .owner(player())
            .spawn();
        sturdy(&mut scenario, handle);
    }
    let mut order = vec!["cube"];
    order.extend(heroes.iter().map(|(handle, ..)| *handle));
    scenario.encounter().initiative_order(order).build();
    scenario
}

fn save(scenario: &mut Scenario, handle: &str, outcome: D20CheckOutcome) {
    let kind = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity));
    scenario.probe(handle).d20_force_outcome(kind, outcome);
}

fn athletics(scenario: &mut Scenario, handle: &str, outcome: D20CheckOutcome) {
    let kind = D20CheckKind::Skill(Skill::Athletics);
    scenario.probe(handle).d20_force_outcome(kind, outcome);
}

/// The cube flows to a point so many feet east
fn engulf(scenario: &mut Scenario, east: f32) {
    scenario
        .act("cube", ENGULF)
        .target_point([feet(east), 0.0, 0.0])
        .perform();
}

/// A fight with the captive inside the cube, which stands 10 feet east of the origin, on the
/// captive's turn
fn engulfed(heroes: &[(&str, &str, [f32; 2])]) -> Scenario {
    let mut scenario = fight(heroes);
    save(&mut scenario, "captive", D20CheckOutcome::Failure);
    engulf(&mut scenario, 10.0);
    scenario.probe("captive").assert_effect(ENGULFED);
    scenario.probe("cube").end_turn();
    scenario
}

fn lost(scenario: &mut Scenario, handle: &str) -> u32 {
    500 - scenario.probe(handle).hp()
}

fn feet_apart(scenario: &Scenario, a: &str, b: &str) -> f32 {
    (scenario.position(a) - scenario.position(b))
        .norm()
        .mul_add(1.0 / feet(1.0), 0.0)
}

const CAPTIVE: (&str, &str, [f32; 2]) = ("captive", "hero.fighter", [10.0, 0.0]);
/// Who has no way to turn a failed check around
const CLUMSY: (&str, &str, [f32; 2]) = ("captive", "hero.wizard", [10.0, 0.0]);

#[test]
fn whoever_fails_is_inside_the_cube_and_burnt() {
    let mut scenario = engulfed(&[CAPTIVE]);
    // "10 (3d6) Acid damage, and the target is engulfed", Restrained
    let damage = lost(&mut scenario, "captive");
    assert!((3..=18).contains(&damage), "{damage}");
    scenario.probe("captive").assert_effect(RESTRAINED);
    assert!(feet_apart(&scenario, "captive", "cube") < 0.1);
}

#[test]
fn whoever_saves_takes_half_and_moves_beside_the_cube() {
    let mut scenario = fight(&[CAPTIVE]);
    save(&mut scenario, "captive", D20CheckOutcome::Success);
    engulf(&mut scenario, 10.0);
    scenario.probe("captive").assert_no_effect(ENGULFED);
    let cube = scenario.entity("cube");
    let rolled = scenario
        .event_filter()
        .filter()
        .into_iter()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollResolved { actor, result } if actor.id() == cube => {
                Some(result.total)
            }
            _ => None,
        })
        .expect("the acid's roll is logged");
    assert_eq!(lost(&mut scenario, "captive") as i32, rolled / 2);
    let captive = scenario.entity("captive");
    let world = &scenario.engine_state.world;
    let gap = systems::geometry::distance_between_entities(world, captive, cube).unwrap();
    assert!(
        gap.get::<foot>() > 0.0 && gap.get::<foot>() <= 5.0,
        "{gap:?}"
    );
}

#[test]
fn it_has_room_for_four_people_or_one_ogre() {
    let heroes: Vec<(&str, &str, [f32; 2])> = ["a", "b", "c", "d", "e"]
        .into_iter()
        .zip([5.0, 7.5, 10.0, 12.5, 15.0])
        .map(|(handle, east)| (handle, "hero.fighter", [east, 0.0]))
        .collect();
    let mut scenario = fight(&heroes);
    for (handle, ..) in &heroes {
        save(&mut scenario, handle, D20CheckOutcome::Failure);
    }
    engulf(&mut scenario, 15.0);
    let cube = scenario.entity("cube");
    assert_eq!(
        systems::engulf::held(&scenario.engine_state.world, cube).len(),
        4
    );
    // It stopped short of the fifth, who rolled nothing
    scenario.probe("e").assert_no_effect(ENGULFED);
    assert_eq!(lost(&mut scenario, "e"), 0);

    // One inside already leaves no room for a Large creature
    let mut scenario = engulfed(&[CAPTIVE, ("ogre", "hero.fighter", [20.0, 0.0])]);
    let ogre = scenario.entity("ogre");
    let world = &mut scenario.engine_state.world;
    world.insert_one(ogre, CreatureSize::Large).unwrap();
    scenario.probe("captive").end_turn();
    scenario.probe("ogre").end_turn();
    save(&mut scenario, "ogre", D20CheckOutcome::Failure);
    let before = scenario.position("cube");
    engulf(&mut scenario, 20.0);
    scenario.probe("ogre").assert_no_effect(ENGULFED);
    assert!(scenario.position("cube").x < feet(20.0) && scenario.position("cube").x >= before.x);
}

#[test]
fn it_carries_its_captives_and_burns_them_each_turn() {
    let mut scenario = engulfed(&[CAPTIVE]);
    let before = lost(&mut scenario, "captive");
    scenario.probe("captive").end_turn();
    // "takes 10 (3d6) Acid damage at the start of each of the cube's turns"
    let damage = lost(&mut scenario, "captive") - before;
    assert!((3..=18).contains(&damage), "{damage}");
    // "When the cube moves, the engulfed target moves with it"
    scenario.movement("cube", [feet(20.0), 0.0, 0.0]);
    scenario.update(5.0);
    assert!(feet_apart(&scenario, "captive", "cube") < 0.1);
    assert!(scenario.position("captive").x > feet(19.0));
}

#[test]
fn whoever_cant_breathe_gains_exhaustion_until_they_can() {
    let mut scenario = engulfed(&[CAPTIVE]);
    let captive = scenario.entity("captive");
    let level =
        |scenario: &Scenario| systems::exhaustion::level(&scenario.engine_state.world, captive);
    for turn in 1..=2 {
        scenario.probe("captive").end_turn();
        assert_eq!(level(&scenario), turn);
        scenario.probe("cube").end_turn();
    }
    // "When a creature can breathe again, it removes all levels of Exhaustion it gained from
    // suffocating", and only those
    systems::exhaustion::gain(&mut scenario.engine_state, captive, 1);
    athletics(&mut scenario, "captive", D20CheckOutcome::Success);
    scenario.act("captive", BREAK_OUT).perform();
    assert_eq!(level(&scenario), 1);
    // Breathing, it gains no more
    scenario.probe("captive").end_turn();
    assert_eq!(level(&scenario), 1);
}

#[test]
fn a_captive_breaks_out_beside_the_cube_or_stays() {
    let mut scenario = engulfed(&[CLUMSY]);
    athletics(&mut scenario, "captive", D20CheckOutcome::Failure);
    scenario.act("captive", BREAK_OUT).perform();
    scenario.probe("captive").assert_effect(ENGULFED);
    scenario.probe("captive").end_turn();
    scenario.probe("cube").end_turn();

    athletics(&mut scenario, "captive", D20CheckOutcome::Success);
    scenario.act("captive", BREAK_OUT).perform();
    scenario
        .probe("captive")
        .assert_no_effect(ENGULFED)
        .assert_no_effect(RESTRAINED);
    let (captive, cube) = (scenario.entity("captive"), scenario.entity("cube"));
    let world = &scenario.engine_state.world;
    let gap = systems::geometry::distance_between_entities(world, captive, cube).unwrap();
    assert!(
        gap.get::<foot>() > 0.0 && gap.get::<foot>() <= 5.0,
        "{gap:?}"
    );
}

#[test]
fn a_friend_pulls_a_captive_out_and_is_burnt() {
    for outcome in [D20CheckOutcome::Success, D20CheckOutcome::Failure] {
        let mut scenario = engulfed(&[CAPTIVE, ("friend", "hero.wizard", [10.0, 8.0])]);
        scenario.probe("captive").end_turn();
        athletics(&mut scenario, "friend", outcome);
        scenario
            .act("friend", PULL_OUT)
            .target_entity("captive")
            .perform();
        let out = !scenario.probe("captive").has_effect(ENGULFED);
        assert_eq!(out, outcome == D20CheckOutcome::Success);
        // "and the puller takes 10 (3d6) Acid damage"
        let damage = lost(&mut scenario, "friend");
        assert!((3..=18).contains(&damage), "{damage}");
    }
}

#[test]
fn nobody_outside_can_be_pulled_out() {
    let mut scenario = fight(&[CAPTIVE, ("friend", "hero.fighter", [10.0, 6.0])]);
    scenario.probe("cube").end_turn();
    scenario
        .act("captive", PULL_OUT)
        .target_entity("friend")
        .assert_perform_fails();
}

#[test]
fn a_captive_strikes_the_cube_and_nobody_else() {
    let mut scenario = engulfed(&[CAPTIVE, ("friend", "hero.fighter", [10.0, 8.0])]);
    scenario
        .probe("captive")
        .d20_force_outcome(D20CheckKind::AttackRoll(MELEE), D20CheckOutcome::Success);
    scenario
        .act("captive", "action.melee_attack")
        .target_entity("friend")
        .assert_perform_fails();
    let before = scenario.probe("cube").hp();
    scenario
        .act("captive", "action.melee_attack")
        .target_entity("cube")
        .perform();
    scenario.probe("cube").assert_hp(Operator::Less(before));
}

#[test]
fn a_captive_casts_nothing_it_has_to_say() {
    // Fire Bolt has a Verbal component
    let mut scenario = engulfed(&[CLUMSY]);
    scenario
        .act("captive", "action.fire_bolt")
        .target_entity("cube")
        .assert_perform_fails();
    athletics(&mut scenario, "captive", D20CheckOutcome::Success);
    scenario.act("captive", BREAK_OUT).perform();
    scenario.probe("captive").end_turn();
    scenario.probe("cube").end_turn();
    scenario
        .act("captive", "action.fire_bolt")
        .target_entity("cube")
        .perform();
}

#[test]
fn the_cubes_death_lets_everybody_out() {
    let mut scenario = engulfed(&[CAPTIVE]);
    scenario.probe("cube").damage(200, DamageType::Slashing);
    scenario.update(1.0);
    scenario
        .probe("captive")
        .assert_no_effect(ENGULFED)
        .assert_no_effect(RESTRAINED);
}

#[test]
fn a_captive_gets_no_opportunity_attack() {
    let mut scenario = engulfed(&[CAPTIVE, ("friend", "hero.fighter", [10.0, 8.0])]);
    scenario.probe("captive").end_turn();
    let friend = scenario.entity("friend");
    let captive = scenario.entity("captive");
    let from = scenario.position("friend");
    let to = [from.x, from.y, from.z + feet(20.0)].into();
    let provokes = |scenario: &Scenario| {
        let state = &scenario.engine_state;
        systems::movement::calculate_opportunity_attack(state, friend, &from, &to, captive)
            .is_some()
    };
    assert!(!provokes(&scenario));
    // Out of the cube and beside the friend, it does
    scenario.probe("cube").kill();
    scenario.update(1.0);
    let beside = [from.x + feet(5.0), from.y, from.z];
    scenario.probe("captive").teleport(beside);
    assert!(provokes(&scenario));
}

#[test]
fn the_rug_smothers_the_breath_out_too() {
    // SRD 5.2.1, Animated Rug of Smothering: "has the Blinded and Restrained conditions, is
    // suffocating"
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    sturdy(&mut scenario, "fighter");
    scenario
        .probe("fighter")
        .apply_effect("effect.monster.animated_rug_of_smothering_smother");
    let fighter = scenario.entity("fighter");
    systems::time::on_turn_end(&mut scenario.engine_state, fighter);
    assert_eq!(
        systems::exhaustion::level(&scenario.engine_state.world, fighter),
        1
    );
}
