extern crate nat20_core;

use nat20_core::{
    components::{
        actions::action::ActionResultComponent, damage::DamageType, health::hit_points::HitPoints,
    },
    engine::event::EventKind,
    systems::time::RestKind,
    test_utils::scenario::{Operator, Scenario},
};

const STONECUNNING: &str = "action.dwarf.stonecunning";
const USES: &str = "resource.dwarf.stonecunning";

fn dwarf(scenario: &mut Scenario, level: u8) {
    scenario
        .spawn_hero("dwarf", "hero.fighter")
        .species("species.dwarf", None)
        .level(level)
        .spawn();
}

#[test]
fn dwarven_toughness_adds_1_hit_point_at_every_level() {
    for level in [1, 3] {
        let mut scenario = Scenario::new();
        dwarf(&mut scenario, level);
        scenario
            .spawn_hero("dragonborn", "hero.fighter")
            .level(level)
            .spawn();
        let dragonborn = scenario.probe("dragonborn").max_hp();
        let probe = scenario.probe("dwarf");
        assert_eq!(probe.max_hp(), dragonborn + level as u32, "level {level}");
        assert_eq!(probe.hp(), probe.max_hp(), "level {level}");
    }
}

#[test]
fn dwarven_toughness_stays_after_a_save_and_load() {
    let mut scenario = Scenario::new();
    dwarf(&mut scenario, 2);
    let before = scenario.probe("dwarf").max_hp();
    scenario.save().expect("saves");
    scenario.load(true).expect("loads");
    assert_eq!(scenario.probe("dwarf").max_hp(), before);
    scenario
        .probe("dwarf")
        .component::<HitPoints>(|hit_points| {
            assert_eq!(hit_points.per_level_bonus(), 1);
        });
}

#[test]
fn dwarven_resilience_halves_poison_damage() {
    let mut scenario = Scenario::new();
    dwarf(&mut scenario, 1);
    let before = scenario.probe("dwarf").hp();
    scenario.probe("dwarf").damage(6, DamageType::Poison);
    assert_eq!(scenario.probe("dwarf").hp(), before - 3);
}

#[test]
fn stonecunning_is_a_narrated_bonus_action_twice_per_long_rest() {
    let mut scenario = Scenario::new();
    dwarf(&mut scenario, 1);
    scenario
        .probe("dwarf")
        .assert_resource(USES, Operator::Equal(2));

    scenario.act("dwarf", STONECUNNING).perform();
    let narrated = scenario
        .event_filter()
        .actor("dwarf")
        .action_performed(STONECUNNING)
        .filter()
        .iter()
        .any(|event| match &event.kind {
            EventKind::ActionResult { result, .. } => result
                .components
                .iter()
                .any(|component| matches!(component, ActionResultComponent::Narrated(_))),
            _ => false,
        });
    assert!(narrated, "Stonecunning records a narrated result");
    scenario
        .probe("dwarf")
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource(USES, Operator::Equal(1))
        .end_turn();

    scenario.act("dwarf", STONECUNNING).perform();
    scenario
        .probe("dwarf")
        .assert_resource(USES, Operator::Equal(0))
        .end_turn()
        .assert_action_unavailable(STONECUNNING)
        .rest(RestKind::Long)
        .assert_resource(USES, Operator::Equal(2));
}
