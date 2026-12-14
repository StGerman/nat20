//! Recharge X–Y (ENG-62), proved by the Blink Dog's Teleport (Recharge 4–6).
//! SRD 5.2.1, Parts of a Stat Block: "a monster can use the stat block part once.
//! At the start of each of the monster's turns, roll 1d6. If the roll is within the
//! number range given in the notation (represented by X–Y), the monster regains the
//! use of that part, which also recharges when the monster finishes a Short or Long
//! Rest." One test per clause.

extern crate nat20_core;

mod common;

use std::str::FromStr;

use nat20_core::{
    components::{
        dice::{DiceSet, DieSize},
        id::ActionId,
        resource::RechargeRule,
        rng,
        time::TimeMode,
    },
    engine::event::EventKind,
    registry::registry::ActionsRegistry,
    systems::{self, time::RestKind},
    test_utils::scenario::{Operator, Scenario},
};

const TELEPORT: &str = "action.monster.blink_dog_teleport";

fn teleport() -> ActionId {
    ActionId::from_str(TELEPORT).unwrap()
}

/// A Blink Dog at the origin, alone and in turn-based time.
fn blink_dog() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("dog", "monster.blink_dog")
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// The dog teleports 20 feet along x (6.096 m) and back, alternately.
fn use_teleport(scenario: &mut Scenario) {
    let x = if scenario.probe("dog").position().x > 3.0 {
        0.0
    } else {
        6.096
    };
    scenario
        .act("dog", TELEPORT)
        .target_point([x, 0.0, 0.0])
        .perform();
}

fn on_cooldown(scenario: &Scenario) -> Option<RechargeRule> {
    systems::actions::on_cooldown(
        &scenario.engine_state.world,
        scenario.entity("dog"),
        &teleport(),
    )
}

/// Every recharge roll in the log, oldest first: (action, roll, min, recharged).
fn recharge_rolls(scenario: &Scenario) -> Vec<(ActionId, DiceSet, u32, u8, bool)> {
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::RechargeRolled {
                action,
                roll,
                min,
                recharged,
                ..
            } => Some((action.clone(), roll.dice(), roll.total(), *min, *recharged)),
            _ => None,
        })
        .collect()
}

#[test]
fn recharge_x_parses_and_the_teleport_states_its_seed_range() {
    assert_eq!(
        RechargeRule::from_str("recharge_5"),
        Ok(RechargeRule::Roll(5))
    );
    assert_eq!(String::from(RechargeRule::Roll(6)), "recharge_6");
    for bad in ["recharge_1", "recharge_7", "recharge_", "recharge_x"] {
        assert!(RechargeRule::from_str(bad).is_err(), "{bad} parsed");
    }
    // The seed's "Recharge 4-6" is the action's cooldown recharge_4
    let seed = common::seed();
    assert_eq!(seed["blink-dog"]["uses"]["Teleport"], "Recharge 4-6");
    assert_eq!(
        ActionsRegistry::get(&teleport()).unwrap().cooldown,
        Some(RechargeRule::Roll(4))
    );
}

#[test]
fn the_teleport_moves_the_dog_up_to_40_feet() {
    let mut scenario = blink_dog();
    scenario.probe("dog").assert_action_available(TELEPORT);
    use_teleport(&mut scenario);
    let position = scenario.probe("dog").position();
    assert!((position.x - 6.096).abs() < 0.01, "dog at {position:?}");
}

#[test]
fn after_use_the_action_is_not_offered() {
    let mut scenario = blink_dog();
    use_teleport(&mut scenario);
    assert_eq!(on_cooldown(&scenario), Some(RechargeRule::Roll(4)));
    scenario.probe("dog").assert_action_unavailable(TELEPORT);
}

#[test]
fn the_owner_rolls_1d6_at_the_start_of_its_turn_and_it_is_logged() {
    let mut scenario = blink_dog();
    use_teleport(&mut scenario);
    assert!(recharge_rolls(&scenario).is_empty(), "rolled on use");
    scenario.probe("dog").end_turn();
    let rolls = recharge_rolls(&scenario);
    assert_eq!(rolls.len(), 1, "{rolls:?}");
    let (action, dice, total, min, _) = &rolls[0];
    assert_eq!(action, &teleport());
    assert_eq!(dice, &DiceSet::new(1, DieSize::D6));
    assert!((1..=6).contains(total), "1d6 gave {total}");
    assert_eq!(*min, 4);
}

#[test]
fn it_is_offered_again_on_4_or_more_and_not_below() {
    rng::seed(62);
    let mut scenario = blink_dog();
    use_teleport(&mut scenario);
    let (mut low, mut high) = (0, 0);
    for _ in 0..60 {
        scenario.probe("dog").end_turn();
        let (_, _, total, _, recharged) = recharge_rolls(&scenario).pop().unwrap();
        assert_eq!(recharged, total >= 4, "roll {total}");
        if total >= 4 {
            high += 1;
            assert_eq!(on_cooldown(&scenario), None);
            scenario.probe("dog").assert_action_available(TELEPORT);
            use_teleport(&mut scenario);
        } else {
            low += 1;
            assert_eq!(on_cooldown(&scenario), Some(RechargeRule::Roll(4)));
            // The Bonus Action is back at the turn's start; only the roll holds it
            scenario
                .probe("dog")
                .assert_resource("resource.bonus_action", Operator::Equal(1))
                .assert_action_unavailable(TELEPORT);
        }
    }
    assert!(low > 0 && high > 0, "low {low}, high {high}");
}

#[test]
fn nothing_is_rolled_while_the_action_is_available() {
    let mut scenario = blink_dog();
    for _ in 0..3 {
        scenario.probe("dog").end_turn();
    }
    assert!(recharge_rolls(&scenario).is_empty());
    scenario.probe("dog").assert_action_available(TELEPORT);
}

#[test]
fn a_short_or_long_rest_recharges_it() {
    for kind in [RestKind::Short, RestKind::Long] {
        let mut scenario = blink_dog();
        use_teleport(&mut scenario);
        assert!(on_cooldown(&scenario).is_some());
        scenario.probe("dog").rest(kind);
        assert_eq!(on_cooldown(&scenario), None, "{kind:?}");
    }
}

#[test]
fn a_turn_alone_does_not_recharge_it() {
    // RechargeRule::Turn clears once-per-turn cooldowns; Recharge waits on its roll
    assert!(!RechargeRule::Roll(4).is_recharged_by(&RechargeRule::Turn));
    assert!(RechargeRule::Roll(4).is_recharged_by(&RechargeRule::Rest(RestKind::Short)));
    assert!(!RechargeRule::Turn.is_recharged_by(&RechargeRule::Roll(4)));
}
