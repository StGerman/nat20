//! The SRD bestiary's CR 1/2 blocks (MON-17): Black Bear, Giant Goat,
//! Hobgoblin Warrior, Sahuagin Warrior, Scout, Tough, Warhorse and Warhorse
//! Skeleton, and the Ape (ENG-68 part 6), whose Rock (Recharge 6) has its rule
//! tests in `recharge_attacks_and_line.rs`, and the Worg (ENG-68 part 8),
//! whose Bite's mark is tested in `follow_up_and_mark.rs`, and the Magmin
//! (ENG-68 part 12), whose Death Burst and burning Touch are tested in
//! `death_and_poison.rs`.
//! `stat_blocks_match_the_srd` already compares their numbers; this
//! file compares each attack's bonus, damage dice and damage type, as the
//! engine derives them from the block, with the seed's `attacks` (B5), and
//! tests each trait or action that uses a rule (B6).

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageResistances, DamageType, MitigationOperation},
        id::EffectId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        time::TimeMode,
    },
    systems,
    test_utils::{fixtures, scenario::Scenario},
};

/// Block id -> seed row.
const CR_1_2: &[(&str, &str)] = &[
    ("ape", "ape"),
    ("black_bear", "black-bear"),
    ("giant_goat", "giant-goat"),
    ("hobgoblin_warrior", "hobgoblin-warrior"),
    ("magmin", "magmin"),
    ("sahuagin_warrior", "sahuagin-warrior"),
    ("scout", "scout"),
    ("tough", "tough"),
    ("warhorse", "warhorse"),
    ("warhorse_skeleton", "warhorse-skeleton"),
    ("worg", "worg"),
];

const PACK_TACTICS: &str = "effect.monster.pack_tactics";
const PRONE: &str = "effect.condition.prone";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

#[test]
fn cr_1_2_attacks_match_the_srd() {
    common::attacks_match_the_srd(CR_1_2);
}

/// A level 5 fighter at the origin and `monster` beside it; with `packmate`, a
/// second one there.
fn fighter_and(monster: &str, packmate: Option<[f32; 3]>) -> Scenario {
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
    if let Some(position) = packmate {
        scenario
            .spawn_monster("packmate", monster)
            .position(position, false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    scenario
}

/// A melee hit by the attacker on the fighter, the roll forced.
fn melee(scenario: &mut Scenario, outcome: D20CheckOutcome) {
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, outcome)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
}

#[test]
fn the_black_bear_and_the_sahuagin_warrior_attack_twice() {
    // SRD 5.2.1, Black Bear: "The bear makes two Rend attacks." Sahuagin
    // Warrior: "The sahuagin makes two Claw attacks."
    for monster in ["monster.black_bear", "monster.sahuagin_warrior"] {
        let mut scenario = fighter_and(monster, None);
        melee(&mut scenario, D20CheckOutcome::Failure);
        assert_eq!(scenario.probe("attacker").resource("resource.action"), 0);
        assert_eq!(
            scenario.probe("attacker").resource("resource.extra_attack"),
            1,
            "{monster}"
        );
        melee(&mut scenario, D20CheckOutcome::Failure);
        assert_eq!(
            scenario.probe("attacker").resource("resource.extra_attack"),
            0,
            "{monster}"
        );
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
fn the_scout_attacks_twice_with_its_shortsword_or_its_longbow() {
    // SRD 5.2.1, Scout: "The scout makes two attacks, using Shortsword and
    // Longbow in any combination."
    let mut scenario = fighter_and("monster.scout", None);
    melee(&mut scenario, D20CheckOutcome::Failure);
    assert_eq!(scenario.probe("attacker").resource("resource.action"), 0);
    assert_eq!(
        scenario.probe("attacker").resource("resource.extra_attack"),
        1
    );
    scenario
        .probe("attacker")
        .assert_action_available("action.ranged_attack");
}

fn pack_tactics(scenario: &mut Scenario) -> (Option<AdvantageType>, RollMode) {
    let preview = scenario.probe("attacker").preview_attack_roll(
        "fighter",
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
    );
    let tracker = preview.advantage_tracker();
    (
        tracker
            .summary()
            .get(&ModifierSource::Effect(EffectId::from(PACK_TACTICS)))
            .cloned(),
        tracker.roll_mode(),
    )
}

#[test]
fn the_hobgoblin_warrior_and_the_tough_have_advantage_beside_an_ally() {
    // SRD 5.2.1, Hobgoblin Warrior and Tough, Pack Tactics: "Advantage on an
    // attack roll against a creature if at least one of the [creature's] allies
    // is within 5 feet of the creature and the ally doesn't have the
    // Incapacitated condition."
    for monster in ["monster.hobgoblin_warrior", "monster.tough"] {
        let mut scenario = fighter_and(monster, Some([-1.0, 0.0, 0.0]));
        assert_eq!(
            pack_tactics(&mut scenario),
            (Some(AdvantageType::Advantage), RollMode::Advantage),
            "{monster} beside an ally"
        );

        let mut scenario = fighter_and(monster, Some([10.0, 0.0, 0.0]));
        assert_eq!(
            pack_tactics(&mut scenario).0,
            None,
            "{monster} with its ally far off"
        );

        let mut scenario = fighter_and(monster, None);
        assert_eq!(pack_tactics(&mut scenario).0, None, "{monster} alone");
    }
}

/// A level 5 fighter at x = 12 meters and `monster` at `x`, each on its own
/// turn clock.
fn charger_and_fighter(monster: &str, x: f32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([12.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", monster)
        .position([x, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// The radius of a spawned creature's space, as the engine shapes it.
fn radius(scenario: &Scenario, handle: &str) -> f32 {
    let shape =
        systems::geometry::get_shape(&scenario.engine_state.world, scenario.entity(handle))
            .unwrap();
    shape.shape.as_capsule().unwrap().radius
}

/// Hits the fighter once after a 20+ foot charge and once standing still, and
/// checks the damage against each range and Prone against the charge.
fn charge(monster: &str, still: (u32, u32), charged: (u32, u32)) {
    let probe = charger_and_fighter(monster, 0.0);
    let reach = radius(&probe, "attacker") + radius(&probe, "fighter") + 0.5;
    let end = 12.0 - reach;
    for walk in [true, false] {
        let mut scenario = charger_and_fighter(monster, if walk { end - 8.0 } else { end });
        if walk {
            scenario.movement("attacker", [end, 0.0, 0.0]);
        }
        let before = scenario.probe("fighter").hp();
        melee(&mut scenario, D20CheckOutcome::Success);
        let lost = before - scenario.probe("fighter").hp();
        let (low, high) = if walk { charged } else { still };
        assert!(
            (low..=high).contains(&lost),
            "{monster} charged: {walk}, lost {lost}"
        );
        assert_eq!(
            scenario.probe("fighter").has_effect(PRONE),
            walk,
            "{monster} charged: {walk}"
        );
    }
}

#[test]
fn the_giant_goat_s_charge_deals_2d4_more_and_knocks_its_target_prone() {
    // SRD 5.2.1, Giant Goat, Ram: "If the target is a Large or smaller creature
    // and the goat moved 20+ feet straight toward it immediately before the
    // hit, the target takes an extra 5 (2d4) Bludgeoning damage and has the
    // Prone condition."
    charge("monster.giant_goat", (4, 9), (6, 17));
}

#[test]
fn the_warhorse_s_charge_deals_2d4_more_and_knocks_its_target_prone() {
    // SRD 5.2.1, Warhorse, Hooves: "If the target is a Large or smaller
    // creature and the horse moved 20+ feet straight toward it immediately
    // before the hit, the target takes an extra 5 (2d4) Bludgeoning damage and
    // has the Prone condition."
    charge("monster.warhorse", (6, 12), (8, 20));
}

#[test]
fn the_warhorse_skeleton_s_charge_knocks_its_target_prone_and_adds_no_damage() {
    // SRD 5.2.1, Warhorse Skeleton, Hooves: "If the target is a Large or smaller
    // creature and the skeleton moved 20+ feet straight toward it immediately
    // before the hit, the target has the Prone condition."
    charge("monster.warhorse_skeleton", (5, 10), (5, 10));
}

fn operation(block: &str, damage_type: DamageType) -> Option<MitigationOperation> {
    let mut engine_state = fixtures::engine::engine_state();
    let entity = common::spawn(&mut engine_state, block);
    systems::helpers::get_component::<DamageResistances>(&engine_state.world, entity)
        .effective_resistance(damage_type)
        .map(|effect| effect.operation)
}

#[test]
fn the_sahuagin_warrior_resists_acid_and_cold() {
    for damage_type in [DamageType::Acid, DamageType::Cold] {
        assert_eq!(
            operation("sahuagin_warrior", damage_type),
            Some(MitigationOperation::Resistance),
            "{damage_type:?}"
        );
    }
}

#[test]
fn the_warhorse_skeleton_is_immune_to_poison_and_vulnerable_to_bludgeoning() {
    assert_eq!(
        operation("warhorse_skeleton", DamageType::Poison),
        Some(MitigationOperation::Immunity)
    );
    assert_eq!(
        operation("warhorse_skeleton", DamageType::Bludgeoning),
        Some(MitigationOperation::Vulnerability)
    );
}

#[test]
fn the_warhorse_skeleton_refuses_the_poisoned_condition() {
    let mut scenario = fighter_and("monster.warhorse_skeleton", None);
    scenario
        .probe("attacker")
        .apply_effect("effect.condition.poisoned")
        .assert_no_effect("effect.condition.poisoned");
}

#[test]
fn the_cr_1_2_blocks_see_in_the_dark_as_far_as_the_srd_says() {
    for (block, feet) in [
        ("black_bear", 60),
        ("giant_goat", 60),
        ("hobgoblin_warrior", 60),
        ("sahuagin_warrior", 120),
        ("scout", 0),
        ("tough", 0),
        ("warhorse", 0),
        ("warhorse_skeleton", 60),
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
