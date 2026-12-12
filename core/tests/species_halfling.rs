extern crate nat20_core;

use nat20_core::{
    components::{
        d20::{D20Check, D20CheckDC, D20CheckKind},
        modifier::{ModifierMap, ModifierSource},
        rng,
        skill::Skill,
        species::CreatureSize,
    },
    engine::event::EventKind,
    test_utils::scenario::Scenario,
};
use uom::si::length::foot;

fn halfling(scenario: &mut Scenario) {
    scenario
        .spawn_hero("halfling", "hero.fighter")
        .species("species.halfling", None)
        .spawn();
}

fn athletics() -> D20CheckDC {
    D20CheckDC::Skill {
        skill: Skill::Athletics,
        dc: ModifierMap::from(ModifierSource::Custom("Test skill check".to_string()), 10)
            .evaluate(),
    }
}

/// The d20 the last check of `handle` kept
fn last_d20(scenario: &Scenario, handle: &str) -> u8 {
    scenario
        .event_filter()
        .actor(handle)
        .filter()
        .iter()
        .rev()
        .find_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { result, .. } => Some(result.selected_roll),
            _ => None,
        })
        .expect("a d20 check")
}

#[test]
fn a_halfling_is_small_and_walks_30_feet() {
    let mut scenario = Scenario::new();
    halfling(&mut scenario);
    let mut probe = scenario.probe("halfling");
    probe.component::<CreatureSize>(|size| assert_eq!(size, &CreatureSize::Small));
    assert_eq!(probe.movement_speed().get::<foot>().round(), 30.0);
}

#[test]
fn brave_nimbleness_and_naturally_stealthy_are_on_the_sheet_in_words() {
    let mut scenario = Scenario::new();
    halfling(&mut scenario);
    scenario
        .probe("halfling")
        .assert_effect("effect.halfling.brave")
        .assert_effect("effect.halfling.nimbleness")
        .assert_effect("effect.halfling.naturally_stealthy");
}

#[test]
fn luck_rerolls_a_1_and_keeps_the_new_roll() {
    // A seed whose first d20 is a 1, and the d20 that follows it
    let plain = D20Check::new(D20CheckKind::Skill(Skill::Athletics), None);
    let (seed, second) = (0..10_000)
        .find_map(|seed| {
            rng::seed(seed);
            (plain.roll().selected_roll == 1).then(|| (seed, plain.roll().selected_roll))
        })
        .expect("a seed that rolls a 1");

    let mut scenario = Scenario::new();
    halfling(&mut scenario);
    scenario.spawn_hero("dragonborn", "hero.fighter").spawn();

    rng::seed(seed);
    scenario.probe("dragonborn").d20_check(&athletics());
    assert_eq!(last_d20(&scenario, "dragonborn"), 1);

    rng::seed(seed);
    scenario.probe("halfling").d20_check(&athletics());
    assert_eq!(last_d20(&scenario, "halfling"), second);
    let rerolled = scenario
        .event_filter()
        .actor("halfling")
        .filter()
        .iter()
        .find_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { result, .. } => Some(result.rerolled.clone()),
            _ => None,
        });
    assert_eq!(
        rerolled,
        Some(vec![1]),
        "the record keeps the 1 that was thrown"
    );
}

#[test]
fn luck_with_disadvantage_rerolls_only_the_die_that_showed_1() {
    let mut check = D20Check::new(D20CheckKind::Skill(Skill::Athletics), None);
    check.advantage_tracker_mut().add(
        nat20_core::components::d20::AdvantageType::Disadvantage,
        ModifierSource::Custom("Test".to_string()),
    );
    let mut result = check.roll();
    result.rolls = vec![1, 17];
    result.selected_roll = 1;
    let bonus = result.total_modifier();
    rng::seed(3);
    assert!(result.reroll_die_showing(1));
    assert_eq!(result.rolls[1], 17, "the other die stays");
    assert_eq!(result.selected_roll, result.rolls[0].min(17));
    assert_eq!(
        result.total_modifier(),
        bonus,
        "modifiers are not rolled again"
    );
}
