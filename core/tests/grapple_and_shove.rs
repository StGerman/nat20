//! The Grapple and Shove of a hero's Unarmed Strike (SRD 5.2.1, Rules Glossary > Unarmed Strike;
//! `systems::unarmed`).

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::{Ability, AbilityScore, AbilityScoreMap},
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome},
        id::ActionId,
        items::equipment::slots::EquipmentSlot,
        saving_throw::SavingThrowKind,
        species::CreatureSize,
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;
use uom::si::length::foot;

const GRAPPLE: &str = "action.grapple";
const SHOVE: &str = "action.shove";
const PRONE: &str = "variant.shove.prone";
const PUSH: &str = "variant.shove.push";
const GRAPPLED: &str = "effect.condition.grappled";

/// A hero of `class` at `level`, one hand free, in a fight with `monster` beside them
fn fight(class: &str, level: u8, monster: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", &format!("hero.{class}"))
        .level(level)
        .faction("faction.players")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("foe", &format!("monster.{monster}"))
        .faction("faction.goblins")
        .position([1.5, 0.0, 0.0], true)
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["hero", "foe"])
        .build();
    scenario.probe("hero").unequip(&EquipmentSlot::MeleeOffHand);
    scenario
}

fn set(scenario: &mut Scenario, who: &str, scores: [(Ability, u8); 2]) {
    let entity = scenario.entity(who);
    for (ability, score) in scores {
        systems::helpers::get_component_mut::<AbilityScoreMap>(
            &mut scenario.engine_state.world,
            entity,
        )
        .set(ability, AbilityScore::new(ability, score.into()));
    }
}

/// Both of the foe's saves come out the same
fn saves(scenario: &mut Scenario, outcome: D20CheckOutcome) {
    for ability in [Ability::Strength, Ability::Dexterity] {
        let kind = D20CheckKind::SavingThrow(SavingThrowKind::Ability(ability));
        scenario.probe("foe").d20_force_outcome(kind, outcome);
    }
}

fn grab(scenario: &mut Scenario) {
    scenario
        .probe("hero")
        .act(GRAPPLE)
        .target_entity("foe")
        .perform();
}

fn shove(scenario: &mut Scenario, variant: &str) {
    scenario
        .probe("hero")
        .act(SHOVE)
        .variant(variant)
        .target_entity("foe")
        .perform();
}

/// The save the foe made and its DC
fn save(scenario: &Scenario) -> (Ability, i32) {
    scenario
        .event_filter()
        .actor("foe")
        .filter()
        .into_iter()
        .find_map(|event| match &event.kind {
            EventKind::D20CheckResolved { dc, .. } => match dc {
                D20CheckDC::SavingThrow {
                    saving_throw: SavingThrowKind::Ability(ability),
                    dc,
                } => Some((*ability, dc.total())),
                _ => None,
            },
            _ => None,
        })
        .expect("a save")
}

fn holds(scenario: &Scenario) -> bool {
    systems::grapple::holds(
        &scenario.engine_state.world,
        scenario.entity("hero"),
        scenario.entity("foe"),
    )
}

#[test]
fn a_grapple_holds_on_a_failed_save_and_its_dc_is_the_escape_dc() {
    for (outcome, held) in [
        (D20CheckOutcome::Failure, true),
        (D20CheckOutcome::Success, false),
    ] {
        let mut scenario = fight("rogue", 2, "goblin_warrior");
        set(
            &mut scenario,
            "hero",
            [(Ability::Strength, 16), (Ability::Dexterity, 18)],
        );
        saves(&mut scenario, outcome);
        grab(&mut scenario);
        assert_eq!(holds(&scenario), held);
        scenario
            .probe("hero")
            .assert_resource("resource.action", Operator::Equal(0));
        // 8 + Strength 3 + PB 2: only a Monk takes Dexterity
        assert_eq!(save(&scenario).1, 13);
        if held {
            scenario.probe("foe").assert_effect(GRAPPLED);
            let foe = scenario.entity("foe");
            assert_eq!(
                systems::grapple::escape_dc(&scenario.engine_state, foe),
                Some(13)
            );
        }
    }
}

#[test]
fn the_target_makes_the_save_it_is_better_at() {
    for (strength, dexterity, made) in [
        (18, 8, Ability::Strength),
        (8, 18, Ability::Dexterity),
        (10, 10, Ability::Strength),
    ] {
        let mut scenario = fight("rogue", 2, "goblin_warrior");
        set(
            &mut scenario,
            "foe",
            [
                (Ability::Strength, strength),
                (Ability::Dexterity, dexterity),
            ],
        );
        saves(&mut scenario, D20CheckOutcome::Success);
        grab(&mut scenario);
        assert_eq!(save(&scenario).0, made);
    }
}

#[test]
fn a_shove_topples_or_pushes_5_feet() {
    for variant in [PRONE, PUSH] {
        let mut scenario = fight("fighter", 2, "goblin_warrior");
        let start = scenario.probe("foe").position();
        saves(&mut scenario, D20CheckOutcome::Failure);
        shove(&mut scenario, variant);
        let moved = (scenario.probe("foe").position() - start).norm();
        if variant == PRONE {
            scenario
                .probe("foe")
                .assert_effect("effect.condition.prone");
            assert!(moved < 0.01, "{moved}");
        } else {
            scenario
                .probe("foe")
                .assert_no_effect("effect.condition.prone");
            let feet = uom::si::f32::Length::new::<uom::si::length::meter>(moved).get::<foot>();
            assert!((4.5..5.5).contains(&feet), "{feet}");
        }
    }
}

#[test]
fn a_creature_two_sizes_larger_is_neither_grappled_nor_shoved() {
    for (size, fits) in [(CreatureSize::Large, true), (CreatureSize::Huge, false)] {
        let mut scenario = fight("rogue", 2, "goblin_warrior");
        let foe = scenario.entity("foe");
        *systems::helpers::get_component_mut::<CreatureSize>(
            &mut scenario.engine_state.world,
            foe,
        ) = size;
        saves(&mut scenario, D20CheckOutcome::Failure);
        if fits {
            grab(&mut scenario);
            assert!(holds(&scenario));
        } else {
            scenario
                .probe("hero")
                .act(GRAPPLE)
                .target_entity("foe")
                .assert_perform_fails();
            scenario
                .probe("hero")
                .act(SHOVE)
                .variant(PUSH)
                .target_entity("foe")
                .assert_perform_fails();
        }
    }
}

#[test]
fn a_grapple_takes_a_free_hand_and_a_shove_none() {
    let mut scenario = fight("fighter", 2, "goblin_warrior");
    // A Two-Handed weapon leaves a hand free between its attacks
    scenario.probe("hero").assert_action_available(GRAPPLE);
    scenario
        .probe("hero")
        .equip("item.longsword")
        .equip("item.shield")
        .assert_no_action(GRAPPLE)
        .assert_action_available(SHOVE);
}

#[test]
fn a_grapple_or_shove_takes_one_attack_of_the_attack_action() {
    let mut scenario = fight("fighter", 5, "goblin_warrior");
    saves(&mut scenario, D20CheckOutcome::Failure);
    grab(&mut scenario);
    shove(&mut scenario, PRONE);
    scenario
        .probe("foe")
        .assert_effect(GRAPPLED)
        .assert_effect("effect.condition.prone");
    scenario.probe("hero").assert_action_unavailable(SHOVE);
}

/// "you can use your Dexterity modifier instead of your Strength modifier to determine the save DC"
#[rstest]
// 8 + Dexterity 4 + PB 2, with a Monk weapon in hand
#[case(None, 14)]
// A weapon that isn't a Monk's: 8 + Strength 1 + PB 2
#[case(Some("item.longsword"), 11)]
fn a_monk_grapples_and_shoves_with_dexterity(#[case] weapon: Option<&str>, #[case] dc: i32) {
    for shoves in [false, true] {
        let mut scenario = fight("monk", 2, "goblin_warrior");
        set(
            &mut scenario,
            "hero",
            [(Ability::Strength, 12), (Ability::Dexterity, 18)],
        );
        if let Some(weapon) = weapon {
            scenario
                .probe("hero")
                .unequip(&EquipmentSlot::MeleeMainHand)
                .equip(weapon);
        }
        saves(&mut scenario, D20CheckOutcome::Failure);
        if shoves {
            shove(&mut scenario, PRONE);
        } else {
            grab(&mut scenario);
        }
        assert_eq!(save(&scenario).1, dc);
    }
}

#[test]
fn a_monster_grabs_only_as_its_block_says() {
    let scenario = fight("fighter", 2, "goblin_warrior");
    let actions = systems::actions::all_actions(&scenario.engine_state, scenario.entity("foe"));
    for action in [GRAPPLE, SHOVE] {
        assert!(!actions.contains_key(&ActionId::from(action)), "{action}");
    }
}
