//! The SRD bestiary's CR 1/4 blocks: the Dretch (ENG-63 part 2) and the
//! batch of MON-16, Axe Beak, Elk, Giant Badger, Giant Centipede, Giant
//! Lizard, Giant Venomous Snake, Grimlock, Panther and Riding Horse, and the
//! Swarm of Rats (ENG-61; its Swarm trait and Bloodied Bites in `swarm.rs`),
//! the Blink Dog (ENG-62; its Teleport's Recharge 4-6 in `recharge.rs`), and
//! the Violet Fungus (ENG-68 part 1; its Rotting Touch states its bonus).
//! `stat_blocks_match_the_srd` already compares their numbers; this file
//! compares their attacks and the Dretch's save action (ability, DC, damage)
//! with the seed (B5), and tests each clause of Fetid Cloud and the 10-foot
//! Emanation it fills, and each trait or action of the batch that uses a rule
//! (B6).

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::AttackRollProvider,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageResistances, DamageType, MitigationOperation},
        items::equipment::weapon::{MELEE_RANGE_REACH, WeaponKind},
        resource::ResourceAmount,
        resource::ResourceMap,
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    systems::{self, time::RestKind},
    test_utils::{
        fixtures,
        scenario::{Operator, Scenario},
    },
};

/// Block id -> seed row.
const CR_1_4: &[(&str, &str)] = &[
    ("axe_beak", "axe-beak"),
    ("blink_dog", "blink-dog"),
    ("dretch", "dretch"),
    ("elk", "elk"),
    ("giant_badger", "giant-badger"),
    ("giant_centipede", "giant-centipede"),
    ("giant_lizard", "giant-lizard"),
    ("giant_venomous_snake", "giant-venomous-snake"),
    ("grimlock", "grimlock"),
    ("panther", "panther"),
    ("riding_horse", "riding-horse"),
    ("swarm_of_rats", "swarm-of-rats"),
    ("violet_fungus", "violet-fungus"),
];

const FETID_CLOUD: &str = "action.monster.dretch_fetid_cloud";
const FETID_POISONED: &str = "effect.monster.fetid_cloud_poisoned";
const POISONED: &str = "effect.condition.poisoned";
const SECOND_WIND: &str = "action.fighter.second_wind";
const CON_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));
/// 10 feet in meters, the engine's unit.
const TEN_FEET: f32 = 3.048;

#[test]
fn cr_1_4_attacks_and_save_actions_match_the_srd() {
    common::attacks_match_the_srd(CR_1_4);
}

/// The radius of a spawned creature's space, as the engine shapes it.
fn radius(scenario: &Scenario, handle: &str) -> f32 {
    let shape =
        systems::geometry::get_shape(&scenario.engine_state.world, scenario.entity(handle))
            .unwrap();
    shape.shape.as_capsule().unwrap().radius
}

/// The dretch at the origin and a level 5 fighter at `x` meters from it, each
/// on its own turn clock.
fn dretch_and_fighter(x: f32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("dretch", "monster.dretch")
        .position([0.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([x, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

fn fetid_cloud(scenario: &mut Scenario) {
    scenario
        .act("dretch", FETID_CLOUD)
        .target_point([0.0, 0.0, 0.0])
        .perform();
}

fn cloud_on_fighter(save: D20CheckOutcome) -> Scenario {
    let mut scenario = dretch_and_fighter(1.5);
    scenario.probe("fighter").d20_force_outcome(CON_SAVE, save);
    fetid_cloud(&mut scenario);
    scenario
}

#[test]
fn a_failed_save_poisons_the_target_against_dc_11_constitution() {
    let mut scenario = cloud_on_fighter(D20CheckOutcome::Failure);
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(CON_SAVE, 11)
        .assert_event();
    scenario
        .probe("fighter")
        .assert_effect(FETID_POISONED)
        .assert_effect(POISONED);
}

#[test]
fn a_successful_save_has_no_effect() {
    let mut scenario = cloud_on_fighter(D20CheckOutcome::Success);
    scenario
        .probe("fighter")
        .assert_no_effect(FETID_POISONED)
        .assert_no_effect(POISONED);
}

#[test]
fn the_poison_lasts_until_the_end_of_the_target_s_next_turn() {
    let mut scenario = cloud_on_fighter(D20CheckOutcome::Failure);
    scenario.probe("dretch").end_turn();
    scenario.probe("fighter").assert_effect(POISONED);
    scenario.probe("fighter").end_turn();
    scenario
        .probe("fighter")
        .assert_no_effect(FETID_POISONED)
        .assert_no_effect(POISONED);
}

/// A creature is in a 10-foot Emanation when its space is within 10 feet of
/// the dretch's space, not of its centre: a sphere of 10 feet around the
/// centre would miss this one.
#[test]
fn the_emanation_reaches_10_feet_from_the_dretch_s_space_and_no_further() {
    let probe = dretch_and_fighter(1.5);
    let (dretch, fighter) = (radius(&probe, "dretch"), radius(&probe, "fighter"));
    assert!(dretch > 0.0);

    let at_the_edge = TEN_FEET + fighter + dretch * 0.5;
    let mut scenario = dretch_and_fighter(at_the_edge);
    scenario
        .probe("fighter")
        .d20_force_outcome(CON_SAVE, D20CheckOutcome::Failure);
    fetid_cloud(&mut scenario);
    scenario.probe("fighter").assert_effect(POISONED);

    let beyond = TEN_FEET + fighter + dretch * 1.5;
    let mut scenario = dretch_and_fighter(beyond);
    scenario
        .probe("fighter")
        .d20_force_outcome(CON_SAVE, D20CheckOutcome::Failure);
    fetid_cloud(&mut scenario);
    scenario.probe("fighter").assert_no_effect(POISONED);
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(CON_SAVE, 11)
        .assert_event_count(0);
}

#[test]
fn the_cloud_takes_each_creature_inside_and_not_the_dretch() {
    let mut scenario = dretch_and_fighter(1.5);
    scenario
        .spawn_hero("other", "hero.fighter")
        .level(5)
        .position([-1.5, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    for handle in ["fighter", "other"] {
        scenario
            .probe(handle)
            .d20_force_outcome(CON_SAVE, D20CheckOutcome::Failure);
    }
    fetid_cloud(&mut scenario);
    scenario.probe("fighter").assert_effect(POISONED);
    scenario.probe("other").assert_effect(POISONED);
    scenario.probe("dretch").assert_no_effect(FETID_POISONED);
    scenario
        .event_filter()
        .actor("dretch")
        .d20_dc(CON_SAVE, 11)
        .assert_event_count(0);
}

#[test]
fn fetid_cloud_is_once_a_day_and_returns_on_a_long_rest() {
    let mut scenario = cloud_on_fighter(D20CheckOutcome::Success);
    scenario
        .probe("dretch")
        .assert_on_cooldown(FETID_CLOUD)
        .end_turn()
        .assert_action_unavailable(FETID_CLOUD)
        .rest(RestKind::Short)
        .assert_action_unavailable(FETID_CLOUD)
        .rest(RestKind::Long)
        .assert_action_available(FETID_CLOUD);
}

fn spend(scenario: &mut Scenario, handle: &str, resource: &str) {
    let entity = scenario.entity(handle);
    systems::helpers::get_component_mut::<ResourceMap>(&mut scenario.engine_state.world, entity)
        .spend(&resource.parse().unwrap(), &ResourceAmount::Flat(1))
        .unwrap();
}

#[test]
fn while_poisoned_the_target_takes_an_action_or_a_bonus_action_not_both() {
    // Not poisoned: Second Wind's Bonus Action is still there after the action
    let mut scenario = cloud_on_fighter(D20CheckOutcome::Success);
    spend(&mut scenario, "fighter", "resource.action");
    scenario
        .probe("fighter")
        .assert_action_available(SECOND_WIND);

    let mut scenario = cloud_on_fighter(D20CheckOutcome::Failure);
    scenario
        .probe("fighter")
        .assert_action_available(SECOND_WIND);
    spend(&mut scenario, "fighter", "resource.action");
    scenario
        .probe("fighter")
        .assert_action_unavailable(SECOND_WIND);

    let mut scenario = cloud_on_fighter(D20CheckOutcome::Failure);
    spend(&mut scenario, "fighter", "resource.bonus_action");
    scenario
        .probe("fighter")
        .assert_action_unavailable("action.dodge");
}

/// Whether the fighter can make an Opportunity Attack on the dretch, the
/// reaction every creature has.
fn opportunity_attack_usable(scenario: &Scenario) -> bool {
    let fighter = scenario.entity("fighter");
    let actions = systems::actions::all_actions(&scenario.engine_state, fighter);
    let id = "action.opportunity_attack".parse().unwrap();
    actions[&id].iter().any(|(_, cost)| {
        systems::resources::can_afford(&scenario.engine_state.world, fighter, cost).is_ok()
    })
}

#[test]
fn while_poisoned_the_target_can_t_take_reactions() {
    let scenario = cloud_on_fighter(D20CheckOutcome::Success);
    assert!(opportunity_attack_usable(&scenario));
    let scenario = cloud_on_fighter(D20CheckOutcome::Failure);
    assert!(!opportunity_attack_usable(&scenario));
}

#[test]
fn a_creature_immune_to_poisoned_keeps_its_whole_turn() {
    let mut scenario = dretch_and_fighter(1.5);
    scenario
        .probe("fighter")
        .apply_effect(FETID_POISONED)
        .assert_effect(POISONED);
    spend(&mut scenario, "fighter", "resource.action");
    scenario
        .probe("fighter")
        .assert_action_unavailable(SECOND_WIND);

    // The dretch, immune to Poisoned, is left without the condition and so
    // without the limit on its turn
    scenario
        .probe("dretch")
        .apply_effect(FETID_POISONED)
        .assert_no_effect(POISONED);
    spend(&mut scenario, "dretch", "resource.bonus_action");
    scenario
        .probe("dretch")
        .assert_action_available("action.dodge");
}

#[test]
fn the_dretch_resists_cold_fire_and_lightning_and_is_immune_to_poison() {
    let mut engine_state = fixtures::engine::engine_state();
    let dretch = common::spawn(&mut engine_state, "dretch");
    let resistances =
        systems::helpers::get_component::<DamageResistances>(&engine_state.world, dretch);
    let operation = |damage_type| {
        resistances
            .effective_resistance(damage_type)
            .map(|effect| effect.operation)
    };
    for damage_type in [DamageType::Cold, DamageType::Fire, DamageType::Lightning] {
        assert_eq!(
            operation(damage_type),
            Some(MitigationOperation::Resistance),
            "{damage_type:?}"
        );
    }
    assert_eq!(
        operation(DamageType::Poison),
        Some(MitigationOperation::Immunity)
    );
}

const PRONE: &str = "effect.condition.prone";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

#[test]
fn the_elk_the_giant_badger_the_giant_lizard_and_the_panther_see_60_feet_in_the_dark() {
    for block in ["elk", "giant_badger", "giant_lizard", "panther"] {
        let mut engine_state = fixtures::engine::engine_state();
        let entity = common::spawn(&mut engine_state, block);
        assert_eq!(
            systems::vision::darkvision_feet(&engine_state, entity),
            60,
            "{block}"
        );
    }
}

#[test]
fn the_elk_s_charge_knocks_its_target_prone() {
    // SRD 5.2.1, Elk, Ram: "If the target is a Large or smaller creature and the
    // elk moved 20+ feet straight toward it immediately before the hit, the
    // target takes an extra 3 (1d6) Bludgeoning damage and has the Prone
    // condition."
    let probe = elk_and_fighter(0.0);
    let reach = radius(&probe, "elk") + radius(&probe, "fighter") + 0.5;
    let end = 12.0 - reach;
    for (walk, prone) in [(true, true), (false, false)] {
        let mut scenario = elk_and_fighter(if walk { end - 8.0 } else { end });
        if walk {
            scenario.movement("elk", [end, 0.0, 0.0]);
        }
        let before = scenario.probe("fighter").hp();
        scenario
            .probe("elk")
            .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
            .act("action.melee_attack")
            .target_entity("fighter")
            .perform();
        let lost = before - scenario.probe("fighter").hp();
        let (low, high) = if walk { (5, 15) } else { (4, 9) };
        assert!((low..=high).contains(&lost), "charged: {walk}, lost {lost}");
        assert_eq!(
            scenario.probe("fighter").has_effect(PRONE),
            prone,
            "charged: {walk}"
        );
    }
}

/// A level 5 fighter at x = 12 meters and an elk at `x`, each on its own turn
/// clock.
fn elk_and_fighter(x: f32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([12.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("elk", "monster.elk")
        .position([x, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// A level 5 fighter at the origin and `monster` beside it, each on its own
/// turn clock.
fn fighter_and(handle: &str, monster: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster(handle, monster)
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

#[test]
fn the_giant_centipede_s_bite_poisons_until_the_start_of_its_next_turn() {
    // SRD 5.2.1, Giant Centipede, Bite: "Hit: 4 (1d4 + 2) Piercing damage, and
    // the target has the Poisoned condition until the start of the centipede's
    // next turn."
    // In an encounter, so the centipede's turn boundaries reach the fighter's
    // effects
    let mut scenario = fighter_and("centipede", "monster.giant_centipede");
    scenario
        .encounter()
        .initiative_order(vec!["centipede", "fighter"])
        .build();
    let current = |scenario: &Scenario| {
        scenario
            .engine_state
            .encounter_for_entity(scenario.entity("fighter"))
            .unwrap()
            .current_entity()
    };
    assert_eq!(current(&scenario), scenario.entity("centipede"));
    scenario
        .probe("centipede")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    // The centipede has spent its action, so the turn has passed to the
    // fighter, who is still poisoned on it
    assert_eq!(current(&scenario), scenario.entity("fighter"));
    scenario.probe("fighter").assert_effect(POISONED);
    // The fighter's turn ends and the centipede's next one starts
    scenario.probe("fighter").end_turn();
    assert_eq!(current(&scenario), scenario.entity("centipede"));
    scenario.probe("fighter").assert_no_effect(POISONED);

    let mut scenario = fighter_and("centipede", "monster.giant_centipede");
    scenario
        .probe("centipede")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    scenario.probe("fighter").assert_no_effect(POISONED);
}

#[test]
fn the_giant_badger_resists_poison() {
    let mut engine_state = fixtures::engine::engine_state();
    let badger = common::spawn(&mut engine_state, "giant_badger");
    let resistances =
        systems::helpers::get_component::<DamageResistances>(&engine_state.world, badger);
    assert_eq!(
        resistances
            .effective_resistance(DamageType::Poison)
            .map(|effect| effect.operation),
        Some(MitigationOperation::Resistance)
    );
}

#[test]
fn the_giant_venomous_snake_s_bite_reaches_10_feet() {
    let mut engine_state = fixtures::engine::engine_state();
    let snake = common::spawn(&mut engine_state, "giant_venomous_snake");
    let (_, context) = common::weapon_slot(&engine_state, snake, "melee", "Bite");
    assert_eq!(
        systems::loadout::attack_targeting_range(&engine_state.world, snake, &context),
        *MELEE_RANGE_REACH
    );
}

#[test]
fn the_panther_disengages_as_a_bonus_action() {
    // SRD 5.2.1, Panther, Nimble Escape: "The panther takes the Disengage or Hide
    // action." Only the Disengage half is modelled; Hide is out of scope.
    let mut scenario = fighter_and("panther", "monster.panther");
    scenario
        .probe("panther")
        .assert_action_available("action.monster.nimble_escape")
        .act("action.monster.nimble_escape")
        .perform();
    // The Bonus Action is spent, so it takes no second one this turn
    scenario.probe("panther").assert_effect("effect.disengage");
    scenario
        .probe("panther")
        .assert_action_unavailable("action.monster.nimble_escape");
}

#[test]
fn the_violet_fungus_s_rotting_touch_is_plus_2_and_reaches_10_feet() {
    // SRD 5.2.1, Violet Fungus, Rotting Touch: "Melee Attack Roll: +2, reach
    // 10 ft. Hit: 4 (1d8) Necrotic damage." Str 3 (-4) and PB +2 would give
    // +0 and 1d8 - 4: the stated bonus replaces both, with no proficiency.
    let mut engine_state = fixtures::engine::engine_state();
    let fungus = common::spawn(&mut engine_state, "violet_fungus");
    let (slot, context) = common::weapon_slot(&engine_state, fungus, "melee", "Rotting Touch");
    let world = &engine_state.world;
    let (_, check) =
        systems::loadout::loadout(world, fungus).attack_roll(world, fungus, fungus, &context);
    assert_eq!(check.roll().total_modifier(), 2);
    assert!(check.proficiency().is_none());
    assert_eq!(
        systems::loadout::weapon_damage_roll(world, fungus, &slot).min_max_rolls(),
        [(1, 8, DamageType::Necrotic)]
    );
    assert_eq!(
        systems::loadout::attack_targeting_range(world, fungus, &context),
        *MELEE_RANGE_REACH
    );
}

#[test]
fn the_violet_fungus_makes_two_rotting_touch_attacks() {
    // SRD 5.2.1, Violet Fungus, Multiattack: "The fungus makes two Rotting
    // Touch attacks."
    let mut scenario = fighter_and("fungus", "monster.violet_fungus");
    for _ in 0..2 {
        scenario
            .probe("fungus")
            .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
            .act("action.melee_attack")
            .target_entity("fighter")
            .perform();
    }
    scenario
        .probe("fungus")
        .assert_resource("resource.extra_attack", Operator::Equal(0))
        .assert_action_unavailable("action.melee_attack");
    scenario
        .event_filter()
        .actor("fungus")
        .action_performed("action.melee_attack")
        .assert_event_count(2);
}
