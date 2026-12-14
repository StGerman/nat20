//! A save action's condition target filter (ENG-68 part 2): "has condition X",
//! optionally "applied by this creature". SRD 5.2.1, Elephant, Trample: "one
//! creature within 5 feet that has the Prone condition"; Chuul, Paralyzing
//! Tentacles: "one creature Grappled by the chuul". The Elephant's own Trample
//! is tested in srd_bestiary_cr_4.rs.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability, actions::targeting::EntityFilter, d20::D20CheckKind,
        d20::D20CheckOutcome, id::EffectId, saving_throw::SavingThrowKind, time::TimeMode,
    },
    registry::serialize::targeting::EntityFilterDefinition,
    test_utils::scenario::Scenario,
};
use serde_json::json;

const PRONE: &str = "effect.condition.prone";
const GRAPPLED: &str = "effect.condition.grappled";
const CONSTRICT: &str = "action.monster.constrictor_snake_constrict";

fn condition(effect: &str, by_actor: bool) -> EntityFilter {
    EntityFilter::Condition {
        effect: EffectId::from(effect),
        by_actor,
    }
}

/// A level 5 fighter at the origin and two Constrictor Snakes beside it.
fn fighter_and_two_snakes() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    for (handle, x) in [("snake", 1.5), ("other", -1.5)] {
        scenario
            .spawn_monster(handle, "monster.constrictor_snake")
            .position([x, 0.0, 0.0], false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    scenario
}

fn matches(scenario: &Scenario, filter: &EntityFilter, target: &str, actor: &str) -> bool {
    filter.matches(
        &scenario.engine_state.world,
        scenario.entity(target),
        Some(scenario.entity(actor)),
    )
}

#[test]
fn the_registry_form_reads_a_condition_and_its_applier_option() {
    let read = |value| {
        serde_json::from_value::<EntityFilterDefinition>(value)
            .unwrap()
            .evaluate()
    };
    assert_eq!(
        read(json!({ "condition": "nat20_core::effect.condition.prone" })),
        condition(PRONE, false)
    );
    assert_eq!(
        read(json!({
            "condition": "nat20_core::effect.condition.grappled",
            "by_actor": true
        })),
        condition(GRAPPLED, true)
    );
}

#[test]
fn a_creature_with_the_condition_matches_and_one_without_does_not() {
    let mut scenario = fighter_and_two_snakes();
    let prone = condition(PRONE, false);
    assert!(!matches(&scenario, &prone, "fighter", "snake"));
    scenario.probe("fighter").apply_effect(PRONE);
    assert!(matches(&scenario, &prone, "fighter", "snake"));
    // Whoever laid it: a test effect has no applier
    assert!(matches(&scenario, &prone, "fighter", "other"));
    // Another condition does not count
    assert!(!matches(
        &scenario,
        &condition(GRAPPLED, false),
        "fighter",
        "snake"
    ));
}

#[test]
fn by_actor_matches_only_the_grappler_s_own_hold() {
    let mut scenario = fighter_and_two_snakes();
    scenario.probe("fighter").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Strength)),
        D20CheckOutcome::Failure,
    );
    scenario
        .probe("snake")
        .act(CONSTRICT)
        .target_entity("fighter")
        .perform();
    scenario.probe("fighter").assert_effect(GRAPPLED);

    let own = condition(GRAPPLED, true);
    assert!(matches(&scenario, &own, "fighter", "snake"));
    // Another grappler did not lay it
    assert!(!matches(&scenario, &own, "fighter", "other"));
    // Without the option, any grappler's hold counts
    assert!(matches(
        &scenario,
        &condition(GRAPPLED, false),
        "fighter",
        "other"
    ));
    // A creature nobody holds matches neither
    assert!(!matches(&scenario, &own, "other", "snake"));
    // With no actor, a condition laid "by this creature" cannot match
    assert!(!own.matches(
        &scenario.engine_state.world,
        scenario.entity("fighter"),
        None
    ));
}
