//! The SRD bestiary's CR 1/4 blocks that need a save action (ENG-63 part 2):
//! the Dretch. `stat_blocks_match_the_srd` already compares its numbers; this
//! file compares its attack and its save action (ability, DC, damage) with the
//! seed (B5), and tests each clause of Fetid Cloud and the 10-foot Emanation
//! it fills (B6).

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{DamageResistances, DamageType, MitigationOperation},
        resource::ResourceAmount,
        resource::ResourceMap,
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    systems::{self, time::RestKind},
    test_utils::{fixtures, scenario::Scenario},
};

/// Block id -> seed row.
const CR_1_4: &[(&str, &str)] = &[("dretch", "dretch")];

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
    let (shape, _) =
        systems::geometry::get_shape(&scenario.engine_state.world, scenario.entity(handle))
            .unwrap();
    shape.radius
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
