//! The Javelin of Lightning (SRD 5.2.1, Magic Items): once until dawn, thrown at
//! a target within 120 feet, it becomes a 5-foot-wide Line of lightning, and each
//! creature in it makes a DC 13 Dexterity saving throw against 4d6 Lightning
//! damage, half on a success. Offered while the javelin is in a hand (a weapon's
//! `extra_weapon_actions`).

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckKind, D20CheckOutcome},
        id::ItemId,
        saving_throw::SavingThrowKind,
    },
    systems,
    test_utils::scenario::Scenario,
};

const JAVELIN: &str = "item.javelin_of_lightning";
const BOLT: &str = "action.item.javelin_of_lightning_bolt";
const DEXTERITY_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity));

/// A level 5 Fighter, a goblin 30 feet east in the bolt's line and another 30
/// feet north out of it, both failing their Dexterity saves
fn range(wield: bool) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    for (handle, at) in [("east", [9.0, 0.0, 0.0]), ("north", [0.0, 0.0, 9.0])] {
        scenario
            .spawn_monster(handle, "monster.goblin_warrior")
            .position(at, true)
            .spawn();
        scenario
            .probe(handle)
            .d20_force_outcome(DEXTERITY_SAVE, D20CheckOutcome::Failure);
    }
    scenario.probe("fighter").give_item(JAVELIN);
    if wield {
        scenario.probe("fighter").equip(JAVELIN);
    }
    scenario
}

#[test]
fn the_bolt_strikes_the_line_once_a_day_and_the_javelin_stays_in_hand() {
    let mut scenario = range(true);
    let (east, north) = (scenario.probe("east").hp(), scenario.probe("north").hp());
    scenario
        .probe("fighter")
        .act(BOLT)
        .target_point([9.0, 0.0, 0.0])
        .perform();
    scenario.update(5.0);
    let lost = east - scenario.probe("east").hp();
    assert!(lost >= 4 || scenario.probe("east").hp() == 0, "lost {lost}");
    assert_eq!(scenario.probe("north").hp(), north);

    let javelin = ItemId::from(JAVELIN);
    assert_eq!(
        systems::charges::left(&scenario.engine_state, &javelin),
        Some(0)
    );
    scenario.probe("fighter").end_turn();
    scenario.probe("fighter").assert_action_unavailable(BOLT);

    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    scenario.probe("fighter").assert_action_available(BOLT);
}

#[test]
fn the_bolt_needs_the_javelin_in_hand() {
    let mut scenario = range(false);
    scenario.probe("fighter").assert_no_action(BOLT);
}
