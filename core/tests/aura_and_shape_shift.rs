//! ENG-68 parts 19 and 20: a save a creature forces on another that starts its
//! turn near it, with an immunity on a success (the Sea Hag's Vile Appearance),
//! a save that drops a creature at or below a Hit Point threshold to 0 instead
//! of damaging it (the Sea Hag's Death Glare), Advantage in the first round of
//! combat (the Doppelganger's Slam), and a form that changes the creature's size
//! until it returns to its true form (the Doppelganger's Shape-Shift). The
//! blocks' numbers are compared in `srd_bestiary_cr_2.rs` and
//! `srd_bestiary_cr_3.rs`.

extern crate nat20_core;

mod common;

use std::str::FromStr;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome, RollMode},
        health::hit_points::HitPoints,
        id::ActionId,
        items::equipment::slots::EquipmentSlot,
        resource::RechargeRule,
        saving_throw::SavingThrowKind,
        species::CreatureSize,
        time::TimeMode,
    },
    engine::event::EventKind,
    registry::registry::ActionsRegistry,
    systems,
    test_utils::{players::HOST, scenario::Scenario},
};
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

const WIS_SAVE: D20CheckKind = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));

const FRIGHTENED: &str = "effect.condition.frightened";
const VILE_IMMUNITY: &str = "effect.monster.sea_hag_vile_appearance_immunity";
const DEATH_GLARE: &str = "action.monster.sea_hag_death_glare";
const VISAGE: &str = "action.monster.doppelganger_unsettling_visage";
const SHAPE_SHIFT: &str = "action.monster.doppelganger_shape_shift";
const TRUE_FORM: &str = "action.monster.doppelganger_true_form";
const SMALL_FORM: &str = "effect.monster.doppelganger_small_form";

fn feet(value: f32) -> f32 {
    Length::new::<foot>(value).get::<meter>()
}

/// `block` at the origin as "attacker" and a level 5 Fighter (a Humanoid)
/// `distance` feet away along x, with `hit_points`.
fn block_and_fighter(block: &str, distance: f32, hit_points: u32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("attacker", &format!("monster.{block}"))
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([feet(distance), 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let fighter = scenario.entity("fighter");
    scenario
        .engine_state
        .world
        .insert_one(fighter, HitPoints::new(hit_points))
        .unwrap();
    scenario
}

/// `handle` starts its turn with its Wisdom save forced to `outcome`.
fn start_turn(scenario: &mut Scenario, handle: &str, outcome: D20CheckOutcome) {
    scenario.probe(handle).d20_force_outcome(WIS_SAVE, outcome);
    let entity = scenario.entity(handle);
    systems::time::on_turn_start(&mut scenario.engine_state, entity);
}

fn has(scenario: &mut Scenario, handle: &str, effect: &str) -> bool {
    scenario.probe(handle).has_effect(effect)
}

#[test]
fn vile_appearance_frightens_a_humanoid_that_starts_its_turn_within_30_feet_and_fails() {
    let mut scenario = block_and_fighter("sea_hag", 25.0, 500);
    start_turn(&mut scenario, "fighter", D20CheckOutcome::Failure);
    assert!(has(&mut scenario, "fighter", FRIGHTENED));
    assert!(!has(&mut scenario, "fighter", VILE_IMMUNITY));
    // "until the start of its next turn"
    assert_eq!(
        scenario.probe("fighter").effect_remaining_turns(FRIGHTENED),
        Some(1)
    );
}

#[test]
fn a_success_against_vile_appearance_makes_the_creature_immune_to_this_hag() {
    let mut scenario = block_and_fighter("sea_hag", 25.0, 500);
    start_turn(&mut scenario, "fighter", D20CheckOutcome::Success);
    assert!(!has(&mut scenario, "fighter", FRIGHTENED));
    assert!(has(&mut scenario, "fighter", VILE_IMMUNITY));
    // The next turn's start makes no save, so a forced failure frightens nothing
    start_turn(&mut scenario, "fighter", D20CheckOutcome::Failure);
    assert!(!has(&mut scenario, "fighter", FRIGHTENED));
}

#[test]
fn vile_appearance_skips_a_creature_beyond_30_feet() {
    let mut scenario = block_and_fighter("sea_hag", 35.0, 500);
    start_turn(&mut scenario, "fighter", D20CheckOutcome::Failure);
    assert!(!has(&mut scenario, "fighter", FRIGHTENED));
    assert!(!has(&mut scenario, "fighter", VILE_IMMUNITY));
}

#[test]
fn vile_appearance_does_not_reach_the_ethereal_plane() {
    let mut scenario = block_and_fighter("sea_hag", 25.0, 500);
    scenario
        .probe("fighter")
        .apply_effect("effect.monster.ethereal");
    start_turn(&mut scenario, "fighter", D20CheckOutcome::Failure);
    assert!(!has(&mut scenario, "fighter", FRIGHTENED));
}

#[test]
fn vile_appearance_skips_a_creature_that_is_neither_beast_nor_humanoid() {
    let mut scenario = block_and_fighter("sea_hag", 35.0, 500);
    // An Ogre is a Giant
    scenario
        .spawn_monster("ogre", "monster.ogre")
        .position([feet(10.0), 0.0, feet(5.0)], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    start_turn(&mut scenario, "ogre", D20CheckOutcome::Failure);
    assert!(!has(&mut scenario, "ogre", FRIGHTENED));
}

#[test]
fn the_hag_s_own_turn_start_runs_no_vile_appearance_on_it() {
    let mut scenario = block_and_fighter("sea_hag", 25.0, 500);
    start_turn(&mut scenario, "attacker", D20CheckOutcome::Failure);
    assert!(!has(&mut scenario, "attacker", FRIGHTENED));
    assert!(!has(&mut scenario, "fighter", FRIGHTENED));
}

#[test]
fn death_glare_recharges_on_5_6_as_the_seed_states() {
    let seed = common::seed();
    assert_eq!(seed["sea-hag"]["uses"]["Death Glare"], "Recharge 5-6");
    assert_eq!(
        ActionsRegistry::get(&ActionId::from_str(DEATH_GLARE).unwrap())
            .unwrap()
            .cooldown,
        Some(RechargeRule::Roll(5))
    );
}

#[test]
fn death_glare_targets_only_a_frightened_creature() {
    let mut scenario = block_and_fighter("sea_hag", 25.0, 500);
    scenario
        .act("attacker", DEATH_GLARE)
        .target_entity("fighter")
        .assert_perform_fails();
}

#[test]
fn death_glare_drops_a_frightened_creature_at_20_hit_points_or_fewer_to_0() {
    let mut scenario = block_and_fighter("sea_hag", 25.0, 20);
    start_turn(&mut scenario, "fighter", D20CheckOutcome::Failure);
    scenario
        .probe("fighter")
        .d20_force_outcome(WIS_SAVE, D20CheckOutcome::Failure);
    scenario
        .act("attacker", DEATH_GLARE)
        .target_entity("fighter")
        .perform();
    assert_eq!(scenario.probe("fighter").hp(), 0);
    // A loss of Hit Points, not damage
    let lost = scenario
        .event_filter()
        .filter()
        .iter()
        .any(|event| matches!(event.kind, EventKind::HitPointsLost { amount: 20, .. }));
    assert!(lost);
    // One fall, logged once: the loss's own, not again for the action's result
    let fighter = scenario.entity("fighter");
    let falls = scenario
        .event_filter()
        .filter()
        .iter()
        .filter(|event| {
            matches!(&event.kind, EventKind::LifeStateChanged { entity, .. } if entity.id() == fighter)
        })
        .count();
    assert_eq!(falls, 1);
}

#[test]
fn death_glare_deals_3d8_psychic_to_a_frightened_creature_above_20_hit_points() {
    let mut scenario = block_and_fighter("sea_hag", 25.0, 21);
    start_turn(&mut scenario, "fighter", D20CheckOutcome::Failure);
    scenario
        .probe("fighter")
        .d20_force_outcome(WIS_SAVE, D20CheckOutcome::Failure);
    scenario
        .act("attacker", DEATH_GLARE)
        .target_entity("fighter")
        .perform();
    // 3d8 is 3 to 24: the Fighter keeps none, some or all but 3 of its 21
    let hp = scenario.probe("fighter").hp();
    assert!(hp <= 18, "took {} Psychic damage", 21 - hp);
}

#[test]
fn death_glare_does_nothing_on_a_success() {
    let mut scenario = block_and_fighter("sea_hag", 25.0, 20);
    start_turn(&mut scenario, "fighter", D20CheckOutcome::Failure);
    scenario
        .probe("fighter")
        .d20_force_outcome(WIS_SAVE, D20CheckOutcome::Success);
    scenario
        .act("attacker", DEATH_GLARE)
        .target_entity("fighter")
        .perform();
    assert_eq!(scenario.probe("fighter").hp(), 20);
}

#[test]
fn the_doppelganger_s_slam_has_advantage_only_in_the_first_round_of_combat() {
    let mut scenario = block_and_fighter("doppelganger", 5.0, 500);
    let roll_mode = |scenario: &mut Scenario| {
        scenario
            .probe("attacker")
            .preview_attack_roll(
                "fighter",
                "action.melee_attack",
                EquipmentSlot::MeleeMainHand,
            )
            .advantage_tracker()
            .roll_mode()
    };
    // Out of combat there is no first round
    assert_eq!(roll_mode(&mut scenario), RollMode::Normal);
    scenario
        .encounter()
        .initiative_order(vec!["attacker", "fighter"])
        .build();
    assert_eq!(roll_mode(&mut scenario), RollMode::Advantage);
    scenario.probe("attacker").end_turn();
    scenario.probe("fighter").end_turn();
    let round = scenario
        .engine_state
        .encounter_for_entity(scenario.entity("attacker"))
        .unwrap()
        .round();
    assert_eq!(round, 2);
    assert_eq!(roll_mode(&mut scenario), RollMode::Normal);
}

#[test]
fn unsettling_visage_frightens_each_creature_within_15_feet_that_fails() {
    let mut scenario = block_and_fighter("doppelganger", 10.0, 500);
    assert_eq!(
        ActionsRegistry::get(&ActionId::from_str(VISAGE).unwrap())
            .unwrap()
            .cooldown,
        Some(RechargeRule::Roll(6))
    );
    scenario
        .probe("fighter")
        .d20_force_outcome(WIS_SAVE, D20CheckOutcome::Failure);
    // The Emanation is fixed on the doppelganger; the point only aims it
    scenario
        .act("attacker", VISAGE)
        .target_point([feet(10.0), 0.0, 0.0])
        .perform();
    assert!(has(&mut scenario, "fighter", FRIGHTENED));
    // Repeated at the end of each of its turns, ending on a success
    scenario
        .probe("fighter")
        .d20_force_outcome(WIS_SAVE, D20CheckOutcome::Success)
        .end_turn();
    assert!(!has(&mut scenario, "fighter", FRIGHTENED));
}

#[test]
fn shape_shift_makes_the_doppelganger_small_until_it_returns_to_its_true_form() {
    let mut scenario = block_and_fighter("doppelganger", 10.0, 500);
    let size = |scenario: &mut Scenario| {
        let mut size = None;
        scenario
            .probe("attacker")
            .component::<CreatureSize>(|s| size = Some(s.clone()));
        size.unwrap()
    };
    assert_eq!(size(&mut scenario), CreatureSize::Medium);
    // Only a doppelganger in the Small form can return
    scenario.act("attacker", TRUE_FORM).assert_perform_fails();
    scenario.act("attacker", SHAPE_SHIFT).perform();
    assert!(has(&mut scenario, "attacker", SMALL_FORM));
    assert_eq!(size(&mut scenario), CreatureSize::Small);
    scenario.probe("attacker").end_turn();
    // Its other statistics are the same: the Slam is still +6
    scenario.act("attacker", TRUE_FORM).perform();
    assert!(!has(&mut scenario, "attacker", SMALL_FORM));
    assert_eq!(size(&mut scenario), CreatureSize::Medium);
}

#[test]
fn vile_appearance_s_fear_lasts_through_the_hag_s_turn_until_the_creature_s_next_turn() {
    // Codex review finding 1: "The target has the Frightened condition until
    // the start of its next turn", through real turn transitions of a fight,
    // not a bare turn-start hook: the fear laid at the start of the Fighter's
    // turn is not counted down by that same boundary
    let mut scenario = Scenario::new();
    // Played by the test, so the hag only ends its turns
    scenario
        .spawn_monster("attacker", "monster.sea_hag")
        .owner(Some(HOST))
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([feet(25.0), 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("fighter")
        .d20_force_outcome(WIS_SAVE, D20CheckOutcome::Failure);
    scenario
        .encounter()
        .initiative_order(vec!["attacker", "fighter"])
        .build();
    // The hag's turn ends and the Fighter's starts within 30 feet of it
    scenario.probe("attacker").end_turn();
    assert!(has(&mut scenario, "fighter", FRIGHTENED));
    // Still afraid on the hag's turn, when Death Glare could follow
    scenario.probe("fighter").end_turn();
    assert!(has(&mut scenario, "fighter", FRIGHTENED));
    // The start of its next turn ends it; this time it saves
    scenario
        .probe("fighter")
        .d20_force_outcome(WIS_SAVE, D20CheckOutcome::Success);
    scenario.probe("attacker").end_turn();
    assert!(!has(&mut scenario, "fighter", FRIGHTENED));
    assert!(has(&mut scenario, "fighter", VILE_IMMUNITY));
}

const BLINDED: &str = "effect.condition.blinded";

/// The number of Wisdom saves the event log holds.
fn wisdom_saves(scenario: &Scenario) -> usize {
    scenario
        .event_filter()
        .filter()
        .into_iter()
        .filter(|event| {
            matches!(
                &event.kind,
                EventKind::D20CheckPerformed {
                    dc: D20CheckDC::SavingThrow {
                        saving_throw: SavingThrowKind::Ability(Ability::Wisdom),
                        ..
                    },
                    ..
                }
            )
        })
        .count()
}

#[test]
fn vile_appearance_skips_a_creature_that_cannot_see_the_hag() {
    // Codex review finding 31: "a Beast or Humanoid that starts its turn within
    // 30 feet of the hag and can see the hag's true form"
    let mut scenario = block_and_fighter("sea_hag", 25.0, 500);
    scenario.probe("fighter").apply_effect(BLINDED);
    start_turn(&mut scenario, "fighter", D20CheckOutcome::Failure);
    assert!(!has(&mut scenario, "fighter", FRIGHTENED));
    assert!(!has(&mut scenario, "fighter", VILE_IMMUNITY));
    assert_eq!(wisdom_saves(&scenario), 0);
}

#[test]
fn unsettling_visage_skips_a_creature_that_cannot_see_the_doppelganger() {
    // "Each creature in a 15-foot Emanation originating from the doppelganger
    // that can see the doppelganger"
    let mut scenario = block_and_fighter("doppelganger", 10.0, 500);
    scenario.probe("fighter").apply_effect(BLINDED);
    scenario
        .probe("fighter")
        .d20_force_outcome(WIS_SAVE, D20CheckOutcome::Failure);
    scenario
        .act("attacker", VISAGE)
        .target_point([feet(10.0), 0.0, 0.0])
        .perform();
    assert!(!has(&mut scenario, "fighter", FRIGHTENED));
}

#[test]
fn unsettling_visage_passes_over_an_item_on_the_ground() {
    // A dagger lying in the Emanation sees nothing and is no creature: the
    // Visage frightens the fighter and leaves the dagger be
    let mut scenario = block_and_fighter("doppelganger", 10.0, 500);
    scenario
        .probe("fighter")
        .give_item("item.dagger")
        .drop_item(
            nat20_core::systems::inventory::ItemLocation::Inventory(
                nat20_core::components::items::inventory::InventoryItemIdentifier::Id {
                    id: "item.dagger".into(),
                    filter: nat20_core::components::items::inventory::ItemIdFilter::First,
                },
            ),
            "dagger",
        );
    scenario
        .probe("fighter")
        .d20_force_outcome(WIS_SAVE, D20CheckOutcome::Failure);
    scenario
        .act("attacker", VISAGE)
        .target_point([feet(10.0), 0.0, 0.0])
        .perform();
    assert!(has(&mut scenario, "fighter", FRIGHTENED));
    scenario.assert_world_item("dagger", Some("item.dagger"));
}
