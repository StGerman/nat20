//! An ability check that costs an action (SRD 5.2.1: Influence, Search, Study):
//! `systems::d20::check_as_action`.

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome, RollMode},
        modifier::{ModifierMap, ModifierSource},
        skill::Skill,
    },
    engine::event::{Event, EventKind},
    systems::{
        self,
        d20::{CheckActionError, CheckTerms},
    },
    test_utils::scenario::Scenario,
};

const ACTION: &str = "resource.action";

/// A Fighter and a goblin 3 meters apart; `fight` puts them in one, the Fighter first
fn hero_and_goblin(fight: bool) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", "hero.fighter")
        .level(2)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([3.0, 0.0, 0.0], true)
        .spawn();
    if fight {
        scenario
            .encounter()
            .initiative_order(vec!["hero", "goblin"])
            .build();
    }
    scenario
}

fn threat() -> D20CheckDC {
    D20CheckDC::Skill {
        skill: Skill::Intimidation,
        dc: ModifierMap::from(ModifierSource::Base, 15).evaluate(),
    }
}

fn threaten(scenario: &mut Scenario, who: &str) -> Result<Event, CheckActionError> {
    let entity = scenario.entity(who);
    systems::d20::check_as_action(
        &mut scenario.engine_state,
        entity,
        &threat(),
        CheckTerms::default(),
    )
}

fn actions(scenario: &mut Scenario, who: &str) -> u8 {
    scenario.probe(who).resource(ACTION)
}

#[test]
fn a_check_in_a_fight_spends_the_action_whatever_it_comes_to() {
    for outcome in [D20CheckOutcome::Success, D20CheckOutcome::Failure] {
        let mut scenario = hero_and_goblin(true);
        scenario
            .probe("hero")
            .d20_force_outcome(D20CheckKind::Skill(Skill::Intimidation), outcome);
        assert_eq!(actions(&mut scenario, "hero"), 1);
        let event = threaten(&mut scenario, "hero").expect("its turn, its action");
        assert!(matches!(event.kind, EventKind::D20CheckPerformed { .. }));
        assert_eq!(actions(&mut scenario, "hero"), 0);
        assert_eq!(
            threaten(&mut scenario, "hero").err(),
            Some(CheckActionError::NoAction),
            "one action, one check"
        );
    }
}

#[test]
fn a_check_waits_for_its_makers_turn() {
    let mut scenario = hero_and_goblin(true);
    let hero = scenario.entity("hero");
    assert_eq!(
        threaten(&mut scenario, "goblin").err(),
        Some(CheckActionError::NotItsTurn {
            current_entity: hero
        })
    );
    assert_eq!(actions(&mut scenario, "goblin"), 1);
}

#[test]
fn a_creature_that_cannot_act_makes_no_such_check() {
    for condition in ["incapacitated", "paralyzed"] {
        for fight in [true, false] {
            let mut scenario = hero_and_goblin(fight);
            scenario
                .probe("hero")
                .apply_effect(format!("effect.condition.{condition}").as_str());
            assert_eq!(
                threaten(&mut scenario, "hero").err(),
                Some(CheckActionError::NoAction),
                "{condition}, in a fight: {fight}"
            );
        }
    }
}

#[test]
fn the_dead_make_no_such_check() {
    for fight in [true, false] {
        let mut scenario = hero_and_goblin(fight);
        let hero = scenario.entity("hero");
        systems::health::die(&mut scenario.engine_state, hero, None);
        assert_eq!(
            threaten(&mut scenario, "hero").err(),
            Some(CheckActionError::NoAction),
            "in a fight: {fight}"
        );
    }
}

#[test]
fn the_action_an_attack_is_promised_goes_to_no_check() {
    let mut scenario = hero_and_goblin(true);
    let hero = scenario.entity("hero");
    systems::weapon_change::owe_attack(&mut scenario.engine_state.world, hero);
    assert!(matches!(
        threaten(&mut scenario, "hero"),
        Err(CheckActionError::Refused(_))
    ));
    assert_eq!(actions(&mut scenario, "hero"), 1);
}

#[test]
fn a_compelled_creature_makes_no_check_of_its_own() {
    let mut scenario = hero_and_goblin(true);
    scenario
        .probe("hero")
        .apply_effect("effect.spell.command.halt");
    assert!(matches!(
        threaten(&mut scenario, "hero"),
        Err(CheckActionError::Refused(_))
    ));
    assert_eq!(actions(&mut scenario, "hero"), 1);
}

#[test]
fn out_of_a_fight_a_check_spends_nothing() {
    let mut scenario = hero_and_goblin(false);
    for _ in 0..2 {
        assert!(threaten(&mut scenario, "hero").is_ok());
    }
    assert_eq!(actions(&mut scenario, "hero"), 1);
}

#[test]
fn the_terms_of_the_check_reach_the_roll() {
    let mut scenario = hero_and_goblin(true);
    let hero = scenario.entity("hero");
    let reason = ModifierSource::Custom("its chief is down".to_string());
    let event = systems::d20::check_as_action(
        &mut scenario.engine_state,
        hero,
        &D20CheckDC::Ability {
            ability: Ability::Charisma,
            dc: ModifierMap::from(ModifierSource::Base, 15).evaluate(),
        },
        CheckTerms {
            advantage: Some(reason),
            ..CheckTerms::default()
        },
    )
    .expect("its turn, its action");
    let EventKind::D20CheckPerformed { result, .. } = event.kind else {
        panic!("a check makes a D20CheckPerformed event");
    };
    assert_eq!(result.advantage_tracker().roll_mode(), RollMode::Advantage);
}
