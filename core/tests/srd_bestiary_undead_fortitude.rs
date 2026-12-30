//! Undead Fortitude (ENG-63 part 5), with the blocks that waited on it: the
//! Zombie (CR 1/4) and the Ogre Zombie (CR 2). `stat_blocks_match_the_srd`
//! already compares their numbers; this file compares their Slams and the save
//! of Undead Fortitude with the seed (B5), and tests each clause of the trait
//! (B6).

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome},
        damage::{DamageComponentResult, DamageRollResult, DamageType},
        health::{hit_points::HitPoints, life_state::LifeState},
        modifier::{ModifierKindResult, ModifierResult, ModifierSource},
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::Scenario,
};
use std::ops::Deref;

/// Block id -> seed row.
const BLOCKS: &[(&str, &str)] = &[("zombie", "zombie"), ("ogre_zombie", "ogre-zombie")];

const CON_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));

#[test]
fn undead_fortitude_blocks_attacks_and_saves_match_the_srd() {
    common::attacks_match_the_srd(BLOCKS);
}

/// A `block` at the origin, unhurt, on its own turn clock.
fn undead(block: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("undead", &format!("monster.{block}"))
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

fn hit_points(scenario: &Scenario) -> u32 {
    systems::helpers::get_component::<HitPoints>(
        &scenario.engine_state.world,
        scenario.entity("undead"),
    )
    .current()
}

fn life_state(scenario: &Scenario) -> LifeState {
    *systems::helpers::get_component::<LifeState>(
        &scenario.engine_state.world,
        scenario.entity("undead"),
    )
    .deref()
}

/// The DC of each Constitution save the creature has made, oldest first.
fn constitution_save_dcs(scenario: &Scenario) -> Vec<i32> {
    let mut dcs: Vec<i32> = scenario
        .event_filter()
        .actor("undead")
        .filter()
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { result, dc, .. } if result.check.kind() == &CON_SAVE => {
                Some(dc.total())
            }
            _ => None,
        })
        .collect();
    dcs.reverse();
    dcs
}

/// Deals `amount` damage of each listed type to the creature, from a Critical
/// Hit when `crit`.
fn deal(scenario: &mut Scenario, parts: &[(i32, DamageType)], crit: bool) {
    let mut damage = DamageRollResult {
        components: parts
            .iter()
            .map(|(amount, damage_type)| DamageComponentResult {
                result: ModifierResult::from_iter([(
                    ModifierSource::Custom("Test damage".to_string()),
                    ModifierKindResult::Flat(*amount),
                )]),
                damage_type: *damage_type,
            })
            .collect(),
        total: parts.iter().map(|(amount, _)| amount).sum(),
        crit,
        reductions: Vec::new(),
    };
    let target = scenario.entity("undead");
    let _ = systems::health::damage(&mut scenario.engine_state, target, &mut damage, None, None);
}

#[test]
fn a_successful_save_leaves_the_zombie_at_1_hit_point() {
    // SRD 5.2.1, Zombie, Undead Fortitude: "If damage reduces the zombie to 0
    // Hit Points, it makes a Constitution saving throw (DC 5 plus the damage
    // taken) ... On a successful save, the zombie drops to 1 Hit Point instead."
    for block in ["zombie", "ogre_zombie"] {
        let mut scenario = undead(block);
        let full = hit_points(&scenario);
        scenario
            .probe("undead")
            .d20_force_outcome(CON_SAVE, D20CheckOutcome::Success);
        deal(
            &mut scenario,
            &[(full as i32, DamageType::Bludgeoning)],
            false,
        );
        assert_eq!(hit_points(&scenario), 1, "{block}");
        assert_eq!(life_state(&scenario), LifeState::Normal, "{block}");
        assert_eq!(
            constitution_save_dcs(&scenario),
            vec![5 + full as i32],
            "{block}: DC 5 plus the damage taken"
        );
    }
}

#[test]
fn a_successful_save_holds_at_1_hit_point_even_when_the_zombie_cant_regain_hit_points() {
    // "the zombie drops to 1 Hit Point instead": the damage leaves it at 1, which
    // is no healing, so a curse that stops healing (the Mummy's Rotting Fist:
    // "the target can't regain Hit Points") doesn't stop it (Codex review
    // finding 22)
    let mut scenario = undead("zombie");
    scenario
        .probe("undead")
        .apply_effect("effect.monster.mummy_curse")
        .d20_force_outcome(CON_SAVE, D20CheckOutcome::Success);
    let full = hit_points(&scenario);
    deal(&mut scenario, &[(full as i32, DamageType::Slashing)], false);
    assert_eq!(hit_points(&scenario), 1);
    assert_eq!(life_state(&scenario), LifeState::Normal);
}

#[test]
fn a_failed_save_drops_the_zombie() {
    let mut scenario = undead("zombie");
    scenario
        .probe("undead")
        .d20_force_outcome(CON_SAVE, D20CheckOutcome::Failure);
    deal(&mut scenario, &[(20, DamageType::Slashing)], false);
    assert_eq!(hit_points(&scenario), 0);
    assert_ne!(life_state(&scenario), LifeState::Normal);
    // The damage taken is all of it, past the zombie's 15 Hit Points
    assert_eq!(constitution_save_dcs(&scenario), vec![25]);
}

#[test]
fn the_dc_counts_the_damage_taken_after_immunity() {
    // 12 Poison is no damage to a zombie; the 15 Bludgeoning beside it is what it
    // takes
    let mut scenario = undead("zombie");
    scenario
        .probe("undead")
        .d20_force_outcome(CON_SAVE, D20CheckOutcome::Success);
    deal(
        &mut scenario,
        &[(15, DamageType::Bludgeoning), (12, DamageType::Poison)],
        false,
    );
    assert_eq!(constitution_save_dcs(&scenario), vec![20]);
    assert_eq!(hit_points(&scenario), 1);
}

#[test]
fn each_drop_to_0_calls_for_a_new_save() {
    // At 1 Hit Point, the next damage that reduces it to 0 calls for the save again
    let mut scenario = undead("zombie");
    scenario
        .probe("undead")
        .d20_force_outcome(CON_SAVE, D20CheckOutcome::Success);
    deal(&mut scenario, &[(15, DamageType::Bludgeoning)], false);
    deal(&mut scenario, &[(3, DamageType::Bludgeoning)], false);
    assert_eq!(constitution_save_dcs(&scenario), vec![20, 8]);
    assert_eq!(hit_points(&scenario), 1);
}

#[test]
fn damage_that_leaves_hit_points_calls_for_no_save() {
    let mut scenario = undead("zombie");
    deal(&mut scenario, &[(14, DamageType::Bludgeoning)], false);
    assert_eq!(hit_points(&scenario), 1);
    assert!(constitution_save_dcs(&scenario).is_empty());
}

#[test]
fn radiant_damage_calls_for_no_save() {
    // "unless the damage is Radiant"
    for parts in [
        vec![(15, DamageType::Radiant)],
        vec![(10, DamageType::Bludgeoning), (5, DamageType::Radiant)],
    ] {
        let mut scenario = undead("zombie");
        scenario
            .probe("undead")
            .d20_force_outcome(CON_SAVE, D20CheckOutcome::Success);
        deal(&mut scenario, &parts, false);
        assert!(constitution_save_dcs(&scenario).is_empty(), "{parts:?}");
        assert_eq!(hit_points(&scenario), 0, "{parts:?}");
        assert_ne!(life_state(&scenario), LifeState::Normal, "{parts:?}");
    }
}

#[test]
fn damage_from_a_critical_hit_calls_for_no_save() {
    // "unless the damage is ... from a Critical Hit"
    let mut scenario = undead("zombie");
    scenario
        .probe("undead")
        .d20_force_outcome(CON_SAVE, D20CheckOutcome::Success);
    deal(&mut scenario, &[(15, DamageType::Bludgeoning)], true);
    assert!(constitution_save_dcs(&scenario).is_empty());
    assert_eq!(hit_points(&scenario), 0);
    assert_ne!(life_state(&scenario), LifeState::Normal);
}

#[test]
fn the_save_is_the_zombie_s_own_constitution_save() {
    // The roll goes through the creature's saving throw, with its Constitution
    // modifier (+3 for the Zombie)
    let mut scenario = undead("zombie");
    deal(&mut scenario, &[(15, DamageType::Bludgeoning)], false);
    let event = scenario
        .event_filter()
        .actor("undead")
        .filter()
        .into_iter()
        .find_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { result, dc, .. } if result.check.kind() == &CON_SAVE => {
                Some((result.clone(), dc.clone()))
            }
            _ => None,
        })
        .expect("a Constitution save was made");
    let (result, dc) = event;
    assert!(matches!(dc, D20CheckDC::SavingThrow { .. }));
    assert_eq!(result.total_modifier(), 3);
    let alive = hit_points(&scenario) == 1;
    assert_eq!(alive, result.is_success(&dc));
}
