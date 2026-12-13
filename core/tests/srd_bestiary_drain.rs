//! The drain riders (ENG-63 part 6), with the block that waited on them: the
//! Shadow (CR 1/2). `stat_blocks_match_the_srd` already compares its numbers;
//! this file compares its Draining Swipe with the seed (B5), and tests each
//! clause of the two drains (B6): the Shadow's Strength drain and the Specter's
//! Hit Point maximum drain (the Specter is not in the bestiary box yet, so its
//! Life Drain is tested on a fighter that carries it).

extern crate nat20_core;

mod common;

use std::ops::Deref;

use nat20_core::{
    components::{
        ability::{Ability, AbilityScoreMap},
        d20::{D20CheckKind, D20CheckOutcome},
        damage::AttackSource,
        health::{hit_points::HitPoints, life_state::LifeState},
        items::equipment::weapon::WeaponKind,
        modifier::{FlatModifiable, KeyedFlatModifiable},
        resource::RechargeRule,
        time::TimeMode,
    },
    engine::event::EventKind,
    systems::{self, time::RestKind},
    test_utils::scenario::Scenario,
};

const BLOCKS: &[(&str, &str)] = &[("shadow", "shadow")];

const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const LIFE_DRAIN: &str = "item.specter_life_drain";
const LIFE_DRAIN_RIDER: &str = "effect.monster.specter_life_drain";

#[test]
fn drain_blocks_attacks_match_the_srd() {
    common::attacks_match_the_srd(BLOCKS);
}

/// A level 5 fighter at the origin and a creature of `block` 1.5 m from it, as
/// `handle`.
fn fighter_and(handle: &str, block: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster(handle, &format!("monster.{block}"))
        .position([1.5, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// A melee attack by `attacker` on `target` that hits or misses.
fn attack(scenario: &mut Scenario, attacker: &str, target: &str, outcome: D20CheckOutcome) {
    let entity = scenario.entity(attacker);
    systems::resources::recharge(
        &mut scenario.engine_state.world,
        entity,
        &RechargeRule::Turn,
    );
    scenario
        .probe(attacker)
        .d20_force_outcome(MELEE_ATTACK_ROLL, outcome)
        .act("action.melee_attack")
        .target_entity(target)
        .perform();
}

fn strength(scenario: &Scenario, handle: &str) -> i32 {
    systems::helpers::get_component::<AbilityScoreMap>(
        &scenario.engine_state.world,
        scenario.entity(handle),
    )
    .total(&Ability::Strength)
}

fn hit_points(scenario: &Scenario, handle: &str) -> HitPoints {
    systems::helpers::get_component::<HitPoints>(
        &scenario.engine_state.world,
        scenario.entity(handle),
    )
    .deref()
    .clone()
}

fn life_state(scenario: &Scenario, handle: &str) -> LifeState {
    *systems::helpers::get_component::<LifeState>(
        &scenario.engine_state.world,
        scenario.entity(handle),
    )
    .deref()
}

/// Each Strength decrease logged, oldest first: the roll's total and the score
/// after it.
fn strength_decreases(scenario: &Scenario) -> Vec<(u32, i32)> {
    let mut decreases: Vec<(u32, i32)> = scenario
        .event_filter()
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::AbilityScoreDecreased {
                ability: Ability::Strength,
                roll,
                score,
                ..
            } => Some((roll.total(), *score)),
            _ => None,
        })
        .collect();
    decreases.reverse();
    decreases
}

/// Each Hit Point maximum decrease logged: the amount and the maximum after it.
fn maximum_decreases(scenario: &Scenario) -> Vec<(u32, u32)> {
    scenario
        .event_filter()
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::HitPointMaximumDecreased { amount, max, .. } => Some((*amount, *max)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_draining_swipe_decreases_strength_by_1d4() {
    // SRD 5.2.1, Shadow, Draining Swipe: "Hit: 5 (1d6 + 2) Necrotic damage, and
    // the target's Strength score decreases by 1d4."
    for seed in 0..8 {
        nat20_core::components::rng::seed(seed);
        let mut scenario = fighter_and("shadow", "shadow");
        let before = strength(&scenario, "fighter");
        attack(&mut scenario, "shadow", "fighter", D20CheckOutcome::Success);

        let decreases = strength_decreases(&scenario);
        assert_eq!(decreases.len(), 1, "seed {seed}: {decreases:?}");
        let (roll, score) = decreases[0];
        assert!((1..=4).contains(&roll), "seed {seed}: rolled {roll}");
        assert_eq!(score, before - roll as i32, "seed {seed}");
        assert_eq!(strength(&scenario, "fighter"), score, "seed {seed}");
        assert_eq!(life_state(&scenario, "fighter"), LifeState::Normal);

        // Every Strength number (attacks, checks, saves) follows the new score
        let modifier = systems::helpers::get_component::<AbilityScoreMap>(
            &scenario.engine_state.world,
            scenario.entity("fighter"),
        )
        .ability_modifier(&Ability::Strength)
        .total();
        assert_eq!(modifier, (score - 10).div_euclid(2), "seed {seed}");
    }
}

#[test]
fn the_draining_swipe_kills_at_strength_0() {
    // "The target dies if this reduces that score to 0." A shadow takes no
    // Necrotic damage, so only the drain can kill it.
    let mut scenario = fighter_and("target", "shadow");
    scenario
        .spawn_monster("shadow", "monster.shadow")
        .position([0.0, 1.5, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let full = hit_points(&scenario, "target").current();
    // Strength 6 falls at least 1 a hit
    for _ in 0..6 {
        if life_state(&scenario, "target") == LifeState::Dead {
            break;
        }
        assert_eq!(hit_points(&scenario, "target").current(), full);
        attack(&mut scenario, "shadow", "target", D20CheckOutcome::Success);
    }
    assert_eq!(strength(&scenario, "target"), 0, "never below 0");
    assert_eq!(life_state(&scenario, "target"), LifeState::Dead);
    let decreases = strength_decreases(&scenario);
    assert_eq!(decreases.last().unwrap().1, 0);
    assert!(
        decreases[..decreases.len() - 1]
            .iter()
            .all(|(_, score)| *score > 0),
        "{decreases:?}"
    );
}

#[test]
fn a_miss_drains_nothing() {
    let mut scenario = fighter_and("shadow", "shadow");
    let before = strength(&scenario, "fighter");
    attack(&mut scenario, "shadow", "fighter", D20CheckOutcome::Failure);
    assert_eq!(strength(&scenario, "fighter"), before);
    assert!(strength_decreases(&scenario).is_empty());
}

/// A fighter that carries the Specter's Life Drain, at the origin, and a
/// creature of `block` beside it as "target".
fn life_drain_on(block: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("specter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("specter")
        .equip(LIFE_DRAIN)
        .apply_effect(LIFE_DRAIN_RIDER);
    if block == "fighter" {
        scenario
            .spawn_hero("target", "hero.fighter")
            .level(5)
            .position([1.5, 0.0, 0.0], true)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    } else {
        scenario
            .spawn_monster("target", &format!("monster.{block}"))
            .position([1.5, 0.0, 0.0], true)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    scenario
}

#[test]
fn life_drain_decreases_the_maximum_by_the_damage_taken() {
    // SRD 5.2.1, Specter, Life Drain: "Hit: 7 (2d6) Necrotic damage. If the
    // target is a creature, its Hit Point maximum decreases by an amount equal to
    // the damage taken."
    let mut scenario = life_drain_on("fighter");
    let before = hit_points(&scenario, "target");
    assert_eq!(before.current(), before.max());
    attack(&mut scenario, "specter", "target", D20CheckOutcome::Success);
    let after = hit_points(&scenario, "target");
    let taken = before.current() - after.current();
    assert!(taken > 0);
    assert_eq!(after.max(), before.max() - taken);
    assert_eq!(after.max_reduction(), taken);
    assert_eq!(maximum_decreases(&scenario), vec![(taken, after.max())]);
    assert!(after.current() <= after.max());

    // A Long Rest returns it to normal ("If your Hit Point maximum was reduced,
    // it returns to normal") and heals up to it
    scenario.probe("target").rest(RestKind::Long);
    let rested = hit_points(&scenario, "target");
    assert_eq!(rested.max(), before.max());
    assert_eq!(rested.current(), before.max());
}

#[test]
fn life_drain_takes_nothing_from_a_creature_immune_to_necrotic() {
    // The damage taken by a Necrotic-immune shadow is 0, so its maximum stays
    let mut scenario = life_drain_on("shadow");
    let before = hit_points(&scenario, "target");
    attack(&mut scenario, "specter", "target", D20CheckOutcome::Success);
    let after = hit_points(&scenario, "target");
    assert_eq!(after.current(), before.current());
    assert_eq!(after.max(), before.max());
    assert!(maximum_decreases(&scenario).is_empty());
}

#[test]
fn life_drain_on_a_miss_takes_nothing() {
    let mut scenario = life_drain_on("fighter");
    let before = hit_points(&scenario, "target");
    attack(&mut scenario, "specter", "target", D20CheckOutcome::Failure);
    assert_eq!(hit_points(&scenario, "target").max(), before.max());
    assert!(maximum_decreases(&scenario).is_empty());
}

#[test]
fn a_decreased_maximum_caps_current_hit_points() {
    // "You can't have more Hit Points than your Hit Point maximum" (Rules
    // Glossary, Hit Points)
    let mut hit_points = HitPoints::new(20);
    hit_points.reduce_max(7);
    assert_eq!(hit_points.max(), 13);
    assert_eq!(hit_points.current(), 13);
    hit_points.reduce_max(30);
    assert_eq!(hit_points.max(), 0);
    assert_eq!(hit_points.current(), 0);
    hit_points.restore_max();
    assert_eq!(hit_points.max(), 20);
    assert_eq!(hit_points.current(), 0);
}
