//! A push or a pull ends at the last free space on its way (SRD 5.2.1, CC-BY-4.0: "up to 10 feet
//! straight away from yourself"), beside whoever stands there and not in their space.

use hecs::Entity;
use nat20_core::{
    components::{
        ability::Ability,
        activity::ActivityState,
        d20::{D20CheckKind, D20CheckOutcome},
        health::life_state::LifeState,
        saving_throw::SavingThrowKind,
    },
    systems,
    test_utils::scenario::Scenario,
};
use parry3d::na::Vector3;
use rstest::rstest;
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

const SLACK_FEET: f32 = 0.2;

fn feet(feet: f32) -> f32 {
    Length::new::<foot>(feet).get::<meter>()
}

/// A wizard at the origin and training dummies where `dummies` says, in that order of spawning.
fn scene(dummies: &[(&str, [f32; 3], D20CheckOutcome)]) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        // Level 7 is when the test wizard learns Thunderwave
        .level(7)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    for (name, position, save) in dummies {
        scenario
            .spawn_monster(*name, "monster.training_dummy")
            .position(*position, true)
            .spawn();
        scenario.probe(*name).d20_force_outcome(
            D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution)),
            save.clone(),
        );
    }
    scenario
}

/// The blast, played in small ticks as a table plays it. Whether anyone in flight was pulled.
fn thunderwave(scenario: &mut Scenario) -> Vec<bool> {
    scenario
        .act("wizard", "action.thunderwave")
        .context_spell_level(1)
        .target_point([1.0, 0.0, 0.0])
        .auto_update(false)
        .perform();
    let mut flights = Vec::new();
    for _ in 0..60 {
        scenario.engine_state.update(0.1);
        let world = &scenario.engine_state.world;
        for activity in world.query::<&ActivityState>().iter() {
            if let ActivityState::Displaced { pulled, .. } = activity {
                flights.push(*pulled);
            }
        }
    }
    flights
}

/// How far apart two creatures' bodies are, in feet.
fn gap(scenario: &Scenario, a: &str, b: &str) -> f32 {
    let (a, b): (Entity, Entity) = (scenario.entity(a), scenario.entity(b));
    systems::geometry::distance_between_entities(&scenario.engine_state.world, a, b)
        .expect("two bodies")
        .get::<foot>()
}

#[test]
fn a_push_ends_beside_whoever_stands_in_the_way() {
    let mut scenario = scene(&[
        ("pushed", [1.0, 0.0, 0.0], D20CheckOutcome::CriticalFailure),
        ("behind", [3.0, 0.0, 0.0], D20CheckOutcome::CriticalSuccess),
    ]);
    let start = scenario.probe("pushed").position();
    let behind = scenario.probe("behind").position();
    thunderwave(&mut scenario);

    let end = scenario.probe("pushed").position();
    assert!(end.x > start.x + feet(1.0), "it was pushed: {end}");
    assert!(end.x < behind.x, "not through the one behind: {end}");
    let gap = gap(&scenario, "pushed", "behind");
    assert!(gap > 0.0 && gap < SLACK_FEET * 2.0, "side by side: {gap}");
    assert!((end.y - start.y).abs() < 0.01, "on its feet: {end}");
    scenario
        .probe("behind")
        .assert_position(behind, Length::new::<foot>(0.01));
}

#[test]
fn one_who_stands_beside_the_way_or_lies_dead_on_it_stops_nobody() {
    let mut scenario = scene(&[
        ("pushed", [1.0, 0.0, 0.0], D20CheckOutcome::CriticalFailure),
        ("beside", [3.0, 0.0, 2.0], D20CheckOutcome::CriticalSuccess),
        ("dead", [4.0, 0.0, 0.0], D20CheckOutcome::CriticalSuccess),
    ]);
    let dead = scenario.entity("dead");
    scenario
        .engine_state
        .world
        .insert_one(dead, LifeState::Dead)
        .expect("the dead one");
    let end = scenario.probe("pushed").position() + Vector3::x() * feet(10.0);
    thunderwave(&mut scenario);
    scenario
        .probe("pushed")
        .assert_position(end, Length::new::<foot>(SLACK_FEET));
}

/// One blast sends both off: neither is in the other's way, whoever the engine moves first.
#[rstest]
#[case(["near", "far"])]
#[case(["far", "near"])]
fn two_pushed_together_keep_their_distance(#[case] order: [&str; 2]) {
    let at = |name: &str| if name == "near" { 1.0 } else { 2.5 };
    let dummies = order.map(|name| (name, [at(name), 0.0, 0.0], D20CheckOutcome::CriticalFailure));
    let mut scenario = scene(&dummies);
    let ends = order.map(|name| scenario.probe(name).position() + Vector3::x() * feet(10.0));
    thunderwave(&mut scenario);
    for (name, end) in order.iter().zip(ends) {
        scenario
            .probe(*name)
            .assert_position(end, Length::new::<foot>(SLACK_FEET));
    }
}

/// The far one runs into a third, so the near one stops short behind it.
#[rstest]
#[case(["near", "far"])]
#[case(["far", "near"])]
fn a_stop_ahead_stops_the_one_behind(#[case] order: [&str; 2]) {
    let at = |name: &str| if name == "near" { 1.0 } else { 2.5 };
    let mut dummies: Vec<_> = order
        .iter()
        .map(|name| {
            (
                *name,
                [at(name), 0.0, 0.0],
                D20CheckOutcome::CriticalFailure,
            )
        })
        .collect();
    dummies.push(("post", [4.5, 0.0, 0.0], D20CheckOutcome::CriticalSuccess));
    let mut scenario = scene(&dummies);
    thunderwave(&mut scenario);
    for (a, b) in [("near", "far"), ("far", "post")] {
        let gap = gap(&scenario, a, b);
        assert!(gap > 0.0 && gap < SLACK_FEET * 2.0, "{a} by {b}: {gap}");
    }
    let near = scenario.probe("near").position();
    let far = scenario.probe("far").position();
    assert!(near.x < far.x, "{near} {far}");
}

#[test]
fn one_who_shares_its_place_does_not_hold_it() {
    let mut scenario = scene(&[
        ("pushed", [1.0, 0.0, 0.0], D20CheckOutcome::CriticalFailure),
        ("same", [1.0, 0.0, 0.0], D20CheckOutcome::CriticalSuccess),
    ]);
    let end = scenario.probe("pushed").position() + Vector3::x() * feet(10.0);
    thunderwave(&mut scenario);
    scenario
        .probe("pushed")
        .assert_position(end, Length::new::<foot>(SLACK_FEET));
}

#[test]
fn a_push_is_no_pull() {
    let mut scenario = scene(&[("pushed", [1.0, 0.0, 0.0], D20CheckOutcome::CriticalFailure)]);
    let flights = thunderwave(&mut scenario);
    assert!(!flights.is_empty() && flights.iter().all(|pulled| !pulled));
}

/// The same blast in one long tick, which lands them both at once
#[rstest]
#[case(["near", "far"])]
#[case(["far", "near"])]
fn a_long_tick_changes_nothing(#[case] order: [&str; 2]) {
    let at = |name: &str| if name == "near" { 1.0 } else { 2.5 };
    let dummies = order.map(|name| (name, [at(name), 0.0, 0.0], D20CheckOutcome::CriticalFailure));
    let mut scenario = scene(&dummies);
    let ends = order.map(|name| scenario.probe(name).position() + Vector3::x() * feet(10.0));
    scenario
        .act("wizard", "action.thunderwave")
        .context_spell_level(1)
        .target_point([1.0, 0.0, 0.0])
        .perform();
    for (name, end) in order.iter().zip(ends) {
        scenario
            .probe(*name)
            .assert_position(end, Length::new::<foot>(SLACK_FEET));
    }
}
