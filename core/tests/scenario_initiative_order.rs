//! The test scenario's forced initiative order holds whatever the rolls: a level 10 Barbarian
//! (Feral Instinct's Advantage, a high Dexterity) placed after a Cleric still acts after it.

extern crate nat20_core;

use nat20_core::test_utils::scenario::Scenario;

#[test]
fn a_forced_initiative_order_is_never_overtaken_by_a_roll() {
    for _ in 0..50 {
        let mut scenario = Scenario::new();
        scenario.spawn_hero("cleric", "hero.cleric").level(1).spawn();
        scenario
            .spawn_hero("barbarian", "hero.barbarian")
            .level(10)
            .position([1.0, 0.0, 0.0], false)
            .spawn();
        scenario
            .encounter()
            .initiative_order(vec!["cleric", "barbarian"])
            .build();

        let current = scenario
            .engine_state
            .encounter_for_entity(scenario.entity("cleric"))
            .unwrap()
            .current_entity();
        assert_eq!(current, scenario.entity("cleric"));
    }
}
