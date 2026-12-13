//! The SRD bestiary's CR 3 blocks (MON-20): Ankylosaurus, Knight, Owlbear and
//! Warrior Veteran. The Bearded Devil, the Vampire Familiar and the Wight are
//! held, and the Basilisk is held elsewhere. `stat_blocks_match_the_srd`
//! already compares their numbers; this file compares each attack's bonus,
//! damage dice and damage type, as the engine derives them from the block, with
//! the seed's `attacks` (B5), and tests each trait or action that lays a
//! condition or uses a rule (B6).

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        d20::{D20CheckKind, D20CheckOutcome},
        damage::AttackSource,
        items::equipment::weapon::WeaponKind,
        species::CreatureSize,
        time::TimeMode,
    },
    systems,
    test_utils::{fixtures, scenario::Scenario},
};

/// Block id -> seed row.
const CR_3: &[(&str, &str)] = &[
    ("ankylosaurus", "ankylosaurus"),
    ("knight", "knight"),
    ("owlbear", "owlbear"),
    ("warrior_veteran", "warrior-veteran"),
];

const PRONE: &str = "effect.condition.prone";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

#[test]
fn cr_3_attacks_match_the_srd() {
    common::attacks_match_the_srd(CR_3);
}

/// A level 5 fighter at the origin and `monster` beside it.
fn fighter_and(monster: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", monster)
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// A melee attack by the attacker on the fighter, the roll forced.
fn melee(scenario: &mut Scenario, outcome: D20CheckOutcome) {
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, outcome)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
}

#[test]
fn the_ankylosaurus_and_the_owlbear_make_two_attacks() {
    // SRD 5.2.1, Ankylosaurus: "The ankylosaurus makes two Tail attacks."
    // Owlbear: "The owlbear makes two Rend attacks."
    for monster in ["monster.ankylosaurus", "monster.owlbear"] {
        let mut scenario = fighter_and(monster);
        melee(&mut scenario, D20CheckOutcome::Failure);
        assert_eq!(
            scenario.probe("attacker").resource("resource.action"),
            0,
            "{monster}"
        );
        melee(&mut scenario, D20CheckOutcome::Failure);
        scenario
            .event_filter()
            .actor("attacker")
            .action_performed("action.melee_attack")
            .assert_event_count(2);
        scenario
            .probe("attacker")
            .assert_action_unavailable("action.melee_attack");
    }
}

#[test]
fn the_knight_and_the_warrior_veteran_attack_twice_with_either_weapon() {
    // SRD 5.2.1, Knight: "The knight makes two attacks, using Greatsword or
    // Heavy Crossbow in any combination." Warrior Veteran: "The warrior makes
    // two Greatsword or Heavy Crossbow attacks."
    for monster in ["monster.knight", "monster.warrior_veteran"] {
        let mut scenario = fighter_and(monster);
        melee(&mut scenario, D20CheckOutcome::Failure);
        assert_eq!(
            scenario.probe("attacker").resource("resource.action"),
            0,
            "{monster}"
        );
        assert_eq!(
            scenario.probe("attacker").resource("resource.extra_attack"),
            1,
            "{monster}"
        );
        scenario
            .probe("attacker")
            .assert_action_available("action.ranged_attack");
    }
}

/// The ankylosaurus next to a fighter of `size`, both as big as the larger of
/// `size` and Huge: core measures reach between body centres.
fn sized_fighter_and_ankylosaurus(size: CreatureSize) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", "monster.ankylosaurus")
        .position([2.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let fighter = scenario.entity("fighter");
    let attacker = scenario.entity("attacker");
    let attacker_size = size.clone().max(CreatureSize::Huge);
    systems::helpers::set_component(&mut scenario.engine_state.world, fighter, size);
    systems::helpers::set_component(&mut scenario.engine_state.world, attacker, attacker_size);
    scenario
}

#[test]
fn the_ankylosaurus_s_tail_knocks_a_huge_creature_prone() {
    // SRD 5.2.1, Ankylosaurus, Tail: "If the target is a Huge or smaller
    // creature, it has the Prone condition." No saving throw.
    let mut scenario = sized_fighter_and_ankylosaurus(CreatureSize::Huge);
    melee(&mut scenario, D20CheckOutcome::Success);
    scenario.probe("fighter").assert_effect(PRONE);

    let mut scenario = sized_fighter_and_ankylosaurus(CreatureSize::Gargantuan);
    let hp = scenario.probe("fighter").hp();
    melee(&mut scenario, D20CheckOutcome::Success);
    // The attack hit; only the size kept the target standing
    assert!(scenario.probe("fighter").hp() < hp);
    scenario.probe("fighter").assert_no_effect(PRONE);

    let mut scenario = sized_fighter_and_ankylosaurus(CreatureSize::Medium);
    melee(&mut scenario, D20CheckOutcome::Failure);
    scenario.probe("fighter").assert_no_effect(PRONE);
}

#[test]
fn the_knight_refuses_the_frightened_condition() {
    let mut scenario = fighter_and("monster.knight");
    scenario
        .probe("attacker")
        .apply_effect("effect.condition.frightened")
        .assert_no_effect("effect.condition.frightened");
}

#[test]
fn the_cr_3_blocks_see_in_the_dark_as_far_as_the_srd_says() {
    for (block, feet) in [
        ("ankylosaurus", 0),
        ("knight", 0),
        ("owlbear", 60),
        ("warrior_veteran", 0),
    ] {
        let mut engine_state = fixtures::engine::engine_state();
        let entity = common::spawn(&mut engine_state, block);
        assert_eq!(
            systems::vision::darkvision_feet(&engine_state, entity),
            feet,
            "{block}"
        );
    }
}
