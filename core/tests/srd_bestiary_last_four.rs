//! The SRD bestiary's last four held blocks: Basilisk (CR 3), Giant Frog
//! (CR 1/4), Mule (CR 1/8) and Shrieker Fungus (CR 0), with the Petrified
//! condition the Basilisk's Petrifying Gaze lays on its second failure, and
//! monster Darkvision on core vision. `stat_blocks_match_the_srd` already
//! compares their numbers; this file compares each attack and save action with
//! the seed (B5), and tests each action or trait that lays a condition or uses a
//! rule of the box (B6).

extern crate nat20_core;

mod common;

use std::{fs, path::PathBuf, str::FromStr};

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageResistances, DamageType, MitigationOperation},
        health::hit_points::HitPoints,
        id::ActionId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        resource::RechargeRule,
        saving_throw::{SavingThrowKind, SavingThrowSet},
        time::TimeMode,
        vision::LightLevel,
    },
    registry::registry::ActionsRegistry,
    systems,
    test_utils::{fixtures, scenario::Scenario},
};
use uom::si::length::foot;

/// Block id -> seed row.
const BLOCKS: &[(&str, &str)] = &[
    ("basilisk", "basilisk"),
    ("giant_frog", "giant-frog"),
    ("mule", "mule"),
    ("shrieker_fungus", "shrieker-fungus"),
];

const GAZE: &str = "action.monster.basilisk_petrifying_gaze";
const GAZED: &str = "effect.monster.basilisk_petrifying_gaze";
const PETRIFIED: &str = "effect.condition.petrified";
const RESTRAINED: &str = "effect.condition.restrained";
const INCAPACITATED: &str = "effect.condition.incapacitated";
const POISONED: &str = "effect.condition.poisoned";
const FRIGHTENED: &str = "effect.condition.frightened";
const GRAPPLED: &str = "effect.condition.grappled";
const BLINDED: &str = "effect.condition.blinded";
const PRONE: &str = "effect.condition.prone";
const FROG_SWALLOW: &str = "action.monster.giant_frog_swallow";
const FROG_SWALLOWED: &str = "effect.monster.giant_frog_swallowed";

const CON_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const MAIN: EquipmentSlot = EquipmentSlot::MeleeMainHand;

#[test]
fn last_four_attacks_and_save_actions_match_the_srd() {
    common::attacks_match_the_srd(BLOCKS);
}

/// `monster` at the origin and the heroes in `heroes` (handle, species, x in
/// metres), each with 500 Hit Points so the dice never drop them, all on turn
/// clocks.
fn scenario_with(monster: &str, heroes: &[(&str, &str, f32)]) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("attacker", monster)
        .position([0.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    for (handle, species, x) in heroes {
        scenario
            .spawn_hero(*handle, "hero.fighter")
            .level(5)
            .species(species, None)
            .position([*x, 0.0, 0.0], false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
        let entity = scenario.entity(handle);
        scenario
            .engine_state
            .world
            .insert_one(entity, HitPoints::new(500))
            .unwrap();
    }
    scenario
}

fn has(scenario: &mut Scenario, handle: &str, effect: &str) -> bool {
    scenario.probe(handle).has_effect(effect)
}

// -- Basilisk ----------------------------------------------------------------

#[test]
fn the_gaze_is_a_bonus_action_that_recharges_on_4_to_6() {
    // SRD 5.2.1, Basilisk, Bonus Actions: "Petrifying Gaze (Recharge 4-6)."
    let seed = common::seed();
    assert_eq!(seed["basilisk"]["uses"]["Petrifying Gaze"], "Recharge 4-6");
    let action = ActionsRegistry::get(&ActionId::from_str(GAZE).unwrap()).unwrap();
    assert_eq!(action.cooldown, Some(RechargeRule::Roll(4)));
    assert!(
        action
            .resource_cost()
            .keys()
            .any(|resource| resource.to_string().ends_with("resource.bonus_action")),
        "the gaze costs the Bonus Action"
    );
}

/// The basilisk gazes along +x, the fighter's Constitution save forced.
fn gaze(scenario: &mut Scenario, basilisk: &str, outcome: D20CheckOutcome) {
    scenario
        .probe("fighter")
        .d20_force_outcome(CON_SAVE, outcome);
    scenario
        .act(basilisk, GAZE)
        .target_point([3.0, 0.0, 0.0])
        .perform();
}

fn gazed_fighter() -> Scenario {
    let mut scenario = scenario_with("monster.basilisk", &[("fighter", "species.orc", 3.0)]);
    gaze(&mut scenario, "attacker", D20CheckOutcome::Failure);
    scenario
}

#[test]
fn a_first_failure_against_the_gaze_restrains() {
    // "Constitution Saving Throw: DC 12, each creature in a 30-foot Cone. First
    // Failure: The target has the Restrained condition"
    let mut scenario = gazed_fighter();
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(CON_SAVE, 12)
        .assert_event_count(1);
    assert!(has(&mut scenario, "fighter", GAZED));
    assert!(has(&mut scenario, "fighter", RESTRAINED));
    assert!(!has(&mut scenario, "fighter", PETRIFIED));
}

#[test]
fn a_success_against_the_gaze_does_nothing() {
    let mut scenario = scenario_with("monster.basilisk", &[("fighter", "species.orc", 3.0)]);
    gaze(&mut scenario, "attacker", D20CheckOutcome::Success);
    assert!(!has(&mut scenario, "fighter", GAZED));
    assert!(!has(&mut scenario, "fighter", RESTRAINED));
}

#[test]
fn a_successful_repeat_save_at_the_end_of_the_next_turn_ends_the_gaze() {
    // "and repeats the save at the end of its next turn if it is still
    // Restrained, ending the effect on itself on a success."
    let mut scenario = gazed_fighter();
    scenario
        .probe("fighter")
        .d20_force_outcome(CON_SAVE, D20CheckOutcome::Success)
        .end_turn();
    assert!(!has(&mut scenario, "fighter", GAZED));
    assert!(!has(&mut scenario, "fighter", RESTRAINED));
    assert!(!has(&mut scenario, "fighter", PETRIFIED));
}

#[test]
fn a_failed_repeat_save_petrifies_instead_of_restraining() {
    // "Second Failure: The target has the Petrified condition instead of the
    // Restrained condition."
    let mut scenario = gazed_fighter();
    scenario
        .probe("fighter")
        .d20_force_outcome(CON_SAVE, D20CheckOutcome::Failure)
        .end_turn();
    assert!(has(&mut scenario, "fighter", PETRIFIED));
    assert!(!has(&mut scenario, "fighter", GAZED));
    assert!(!has(&mut scenario, "fighter", RESTRAINED));
    // Petrified stays: nothing in core ends it
    scenario.probe("fighter").end_turn();
    scenario.probe("fighter").end_turn();
    assert!(has(&mut scenario, "fighter", PETRIFIED));
}

#[test]
fn a_second_gaze_failed_while_restrained_petrifies() {
    // A second failed save against the gaze, from another basilisk before the
    // repeat save, is the second failure too.
    let mut scenario = gazed_fighter();
    scenario
        .spawn_monster("second", "monster.basilisk")
        .position([0.0, 1.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    gaze(&mut scenario, "second", D20CheckOutcome::Failure);
    assert!(has(&mut scenario, "fighter", PETRIFIED));
    assert!(!has(&mut scenario, "fighter", RESTRAINED));
}

#[test]
fn the_gaze_is_not_offered_again_until_it_recharges() {
    let mut scenario = gazed_fighter();
    scenario
        .act("attacker", GAZE)
        .target_point([3.0, 0.0, 0.0])
        .assert_perform_fails();
}

#[test]
fn the_gaze_takes_the_30_foot_cone_and_not_what_lies_beyond() {
    // 30 feet is about 9.1 m: one fighter inside the cone, one past its end and
    // one behind the basilisk.
    let mut scenario = scenario_with(
        "monster.basilisk",
        &[
            ("fighter", "species.orc", 3.0),
            ("far", "species.orc", 12.0),
            ("behind", "species.orc", -3.0),
        ],
    );
    for handle in ["far", "behind"] {
        scenario
            .probe(handle)
            .d20_force_outcome(CON_SAVE, D20CheckOutcome::Failure);
    }
    gaze(&mut scenario, "attacker", D20CheckOutcome::Failure);
    assert!(has(&mut scenario, "fighter", GAZED));
    assert!(!has(&mut scenario, "far", GAZED));
    assert!(!has(&mut scenario, "behind", GAZED));
    assert!(!has(&mut scenario, "attacker", GAZED));
}

// -- Petrified ---------------------------------------------------------------

fn petrified_fighter() -> Scenario {
    let mut scenario = scenario_with("monster.mule", &[("fighter", "species.orc", 1.0)]);
    scenario.probe("fighter").apply_effect(PETRIFIED);
    scenario
}

#[test]
fn petrified_is_incapacitated_with_speed_0() {
    // SRD 5.2.1, Conditions > Petrified: "Incapacitated. You have the
    // Incapacitated condition. Speed 0. Your Speed is 0 and can't increase."
    let mut scenario = petrified_fighter();
    assert!(has(&mut scenario, "fighter", INCAPACITATED));
    assert_eq!(
        scenario.probe("fighter").movement_speed().get::<foot>(),
        0.0
    );
}

#[test]
fn attacks_against_a_petrified_creature_have_advantage() {
    // "Attacks Affected. Attack rolls against you have Advantage."
    let mut scenario = petrified_fighter();
    let preview =
        scenario
            .probe("attacker")
            .preview_attack_roll("fighter", "action.melee_attack", MAIN);
    assert_eq!(preview.advantage_tracker().roll_mode(), RollMode::Advantage);
}

#[test]
fn a_petrified_creature_fails_strength_and_dexterity_saves() {
    // "Saving Throws Affected. You automatically fail Strength and Dexterity
    // saving throws."
    let mut scenario = petrified_fighter();
    scenario
        .probe("fighter")
        .component(|saves: &SavingThrowSet| {
            for ability in [Ability::Strength, Ability::Dexterity] {
                let check = saves.get(&SavingThrowKind::Ability(ability));
                assert_eq!(
                    check.forced_outcome().map(|(_, outcome)| *outcome),
                    Some(D20CheckOutcome::Failure),
                    "{ability:?}"
                );
            }
            let check = saves.get(&SavingThrowKind::Ability(Ability::Constitution));
            assert_eq!(check.forced_outcome(), None);
        });
}

#[test]
fn a_petrified_creature_resists_all_damage() {
    // "Resist Damage. You have Resistance to all damage."
    let mut scenario = petrified_fighter();
    scenario
        .probe("fighter")
        .component(|resistances: &DamageResistances| {
            for damage_type in [
                DamageType::Acid,
                DamageType::Bludgeoning,
                DamageType::Cold,
                DamageType::Fire,
                DamageType::Force,
                DamageType::Lightning,
                DamageType::Necrotic,
                DamageType::Piercing,
                DamageType::Poison,
                DamageType::Psychic,
                DamageType::Radiant,
                DamageType::Slashing,
                DamageType::Thunder,
            ] {
                assert_eq!(
                    resistances
                        .effective_resistance(damage_type)
                        .map(|effect| effect.operation),
                    Some(MitigationOperation::Resistance),
                    "{damage_type:?}"
                );
            }
        });
    let mut scenario = petrified_fighter();
    let before = scenario.probe("fighter").hp();
    scenario
        .probe("fighter")
        .damage(10, DamageType::Bludgeoning);
    assert_eq!(before - scenario.probe("fighter").hp(), 5);
}

#[test]
fn a_petrified_creature_is_immune_to_the_poisoned_condition() {
    // "Poison Immunity. You have Immunity to the Poisoned condition."
    let mut scenario = petrified_fighter();
    scenario.probe("fighter").apply_effect(POISONED);
    assert!(!has(&mut scenario, "fighter", POISONED));
    // Without Petrified the same creature takes it
    let mut scenario = scenario_with("monster.mule", &[("fighter", "species.orc", 1.0)]);
    scenario.probe("fighter").apply_effect(POISONED);
    assert!(has(&mut scenario, "fighter", POISONED));
}

// -- Giant Frog --------------------------------------------------------------

/// The frog with a Fighter (Medium) and a Halfling Fighter (Small) beside it.
fn frog_scenario() -> Scenario {
    scenario_with(
        "monster.giant_frog",
        &[
            ("fighter", "species.orc", 1.0),
            ("halfling", "species.halfling", -1.0),
        ],
    )
}

fn bite(scenario: &mut Scenario, target: &str) {
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity(target)
        .perform();
}

/// The frog bites the halfling (grappling it) and, next turn, swallows it.
fn swallowed_halfling() -> Scenario {
    let mut scenario = frog_scenario();
    bite(&mut scenario, "halfling");
    scenario.probe("attacker").end_turn();
    scenario
        .act("attacker", FROG_SWALLOW)
        .target_entity("halfling")
        .perform();
    scenario
}

#[test]
fn the_frogs_bite_grapples_a_medium_creature_at_escape_dc_11() {
    // SRD 5.2.1, Giant Frog, Bite: "If the target is a Medium or smaller
    // creature, it has the Grappled condition (escape DC 11)."
    let mut scenario = frog_scenario();
    bite(&mut scenario, "fighter");
    assert!(has(&mut scenario, "fighter", GRAPPLED));
    let fighter = scenario.entity("fighter");
    assert_eq!(
        systems::grapple::escape_dc(&scenario.engine_state, fighter),
        Some(11)
    );
}

#[test]
fn the_frog_swallows_only_a_small_or_smaller_creature_it_is_grappling() {
    // "The frog swallows a Small or smaller target it is grappling."
    let mut scenario = frog_scenario();
    scenario
        .act("attacker", FROG_SWALLOW)
        .target_entity("halfling")
        .assert_perform_fails();
    bite(&mut scenario, "fighter");
    scenario.probe("attacker").end_turn();
    scenario
        .act("attacker", FROG_SWALLOW)
        .target_entity("fighter")
        .assert_perform_fails();

    let mut scenario = swallowed_halfling();
    assert!(has(&mut scenario, "halfling", FROG_SWALLOWED));
    assert!(has(&mut scenario, "halfling", BLINDED));
    assert!(has(&mut scenario, "halfling", RESTRAINED));
    assert!(!has(&mut scenario, "halfling", GRAPPLED));
}

#[test]
fn the_frog_cant_bite_while_it_swallows() {
    // "While swallowing the target, the frog can't use Bite"
    let mut scenario = swallowed_halfling();
    scenario.probe("attacker").end_turn();
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(|context, _| {
            context == &nat20_core::components::actions::action::ActionContext::melee_weapon(MAIN)
        })
        .target_entity("fighter")
        .assert_perform_fails();
}

#[test]
fn the_swallowed_creature_takes_2d4_acid_at_the_end_of_the_frogs_next_turn_and_is_disgorged() {
    // "At the end of the frog's next turn, the swallowed target takes 5 (2d4)
    // Acid damage. If that damage doesn't kill it, the frog disgorges it,
    // causing it to exit Prone."
    let mut scenario = swallowed_halfling();
    let before = scenario.probe("halfling").hp();
    // The turn it swallowed in ends: nothing yet
    scenario.probe("attacker").end_turn();
    assert_eq!(scenario.probe("halfling").hp(), before);
    assert!(has(&mut scenario, "halfling", FROG_SWALLOWED));
    // Its next turn ends: the acid, then out, Prone
    scenario.probe("attacker").end_turn();
    let taken = before - scenario.probe("halfling").hp();
    assert!((2..=8).contains(&taken), "2d4 Acid, took {taken}");
    assert!(!has(&mut scenario, "halfling", FROG_SWALLOWED));
    assert!(!has(&mut scenario, "halfling", BLINDED));
    assert!(!has(&mut scenario, "halfling", RESTRAINED));
    assert!(has(&mut scenario, "halfling", PRONE));
    // Once only: a later turn end hurts no more
    let after = scenario.probe("halfling").hp();
    scenario.probe("attacker").end_turn();
    assert_eq!(scenario.probe("halfling").hp(), after);
}

#[test]
fn when_the_frog_dies_the_swallowed_creature_exits_prone() {
    let mut scenario = swallowed_halfling();
    scenario.probe("attacker").kill();
    assert!(!has(&mut scenario, "halfling", FROG_SWALLOWED));
    assert!(!has(&mut scenario, "halfling", RESTRAINED));
    assert!(has(&mut scenario, "halfling", PRONE));
}

// -- Shrieker Fungus ---------------------------------------------------------

#[test]
fn the_shrieker_refuses_the_conditions_it_is_immune_to() {
    // SRD 5.2.1, Shrieker Fungus: "Immunities Blinded, Charmed, Deafened,
    // Frightened"
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("shrieker", "monster.shrieker_fungus")
        .spawn();
    for condition in [BLINDED, FRIGHTENED] {
        scenario.probe("shrieker").apply_effect(condition);
        assert!(!has(&mut scenario, "shrieker", condition), "{condition}");
    }
    scenario.probe("shrieker").apply_effect(PRONE);
    assert!(has(&mut scenario, "shrieker", PRONE));
}

// -- Darkvision on core vision -----------------------------------------------

/// Every landed block, by its account file: block id -> seed row.
fn landed_blocks() -> Vec<(String, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/monsters");
    let mut blocks: Vec<(String, String)> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?.strip_suffix(".test.json")?;
            let account: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(&path).ok()?).ok()?;
            Some((name.to_string(), account["source"].as_str()?.to_string()))
        })
        .collect();
    blocks.sort();
    blocks
}

#[test]
fn every_landed_block_sees_in_the_dark_as_far_as_its_seed_row_says() {
    // A block's "Senses Darkvision N ft." is effect.senses.darkvision_<N>,
    // which feeds the same vision a hero's species Darkvision does.
    let seed = common::seed();
    let blocks = landed_blocks();
    assert!(blocks.len() > 100, "{} blocks", blocks.len());
    let mut engine_state = fixtures::engine::engine_state();
    for (block, row) in blocks {
        let expected = seed[&row]["senses"]["darkvision"].as_u64().unwrap_or(0);
        let monster = common::spawn(&mut engine_state, &block);
        assert_eq!(
            u64::from(systems::vision::darkvision_feet(&engine_state, monster)),
            expected,
            "{block}"
        );
    }
}

#[test]
fn in_darkness_a_monster_with_darkvision_sees_and_one_without_does_not() {
    // SRD 5.2.1, Basilisk: "Senses Darkvision 60 ft."; the Mule has none. In
    // Darkness the basilisk sees a creature 30 feet off as in Dim Light; the
    // mule can't see it and attacks it as if Blinded.
    let mut scenario = Scenario::new();
    scenario.engine_state.ambient_light = LightLevel::Darkness;
    for (handle, monster) in [("basilisk", "monster.basilisk"), ("mule", "monster.mule")] {
        scenario
            .spawn_monster(handle, monster)
            .position([0.0, if handle == "mule" { 1.0 } else { 0.0 }, 0.0], false)
            .spawn();
    }
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .species("species.halfling", None)
        .level(1)
        .position([9.0, 0.0, 0.0], false)
        .spawn();
    let (basilisk, mule, fighter) = (
        scenario.entity("basilisk"),
        scenario.entity("mule"),
        scenario.entity("fighter"),
    );
    let state = &scenario.engine_state;
    assert!(systems::vision::can_see(state, basilisk, fighter));
    assert!(!systems::vision::can_see(state, mule, fighter));
    assert_eq!(
        systems::vision::light_seen(state, basilisk, fighter),
        LightLevel::Dim
    );

    // In Bright Light both see
    scenario.engine_state.ambient_light = LightLevel::Bright;
    let state = &scenario.engine_state;
    assert!(systems::vision::can_see(state, basilisk, fighter));
    assert!(systems::vision::can_see(state, mule, fighter));
}
