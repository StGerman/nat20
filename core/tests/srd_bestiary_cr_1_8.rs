//! The SRD bestiary's CR 1/8 blocks (MON-15): Camel, Cultist, Giant Weasel,
//! Kobold Warrior, Pony, Venomous Snake and Warrior Infantry.
//! `stat_blocks_match_the_srd` already compares their numbers; this file
//! compares each attack's bonus, damage dice and damage type, as the engine
//! derives them from the block, with the seed's `attacks` (B5), and tests each
//! trait or action that uses a rule (B6).

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageType},
        id::EffectId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        time::TimeMode,
    },
    systems,
    test_utils::{fixtures, scenario::Scenario},
};

/// Block id -> seed row.
const CR_1_8: &[(&str, &str)] = &[
    ("camel", "camel"),
    ("cultist", "cultist"),
    ("giant_weasel", "giant-weasel"),
    ("kobold_warrior", "kobold-warrior"),
    ("pony", "pony"),
    ("venomous_snake", "venomous-snake"),
    ("warrior_infantry", "warrior-infantry"),
];

const PACK_TACTICS: &str = "effect.monster.pack_tactics";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

#[test]
fn cr_1_8_attacks_match_the_srd() {
    common::attacks_match_the_srd(CR_1_8);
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
fn the_kobold_warrior_and_the_warrior_infantry_have_advantage_beside_an_ally() {
    // SRD 5.2.1, Kobold Warrior and Warrior Infantry, Pack Tactics: "Advantage
    // on an attack roll against a creature if at least one of the [creature's]
    // allies is within 5 feet of the creature and the ally doesn't have the
    // Incapacitated condition."
    for monster in ["monster.kobold_warrior", "monster.warrior_infantry"] {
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

#[test]
fn the_camel_the_giant_weasel_and_the_kobold_warrior_see_60_feet_in_the_dark() {
    for block in ["camel", "giant_weasel", "kobold_warrior"] {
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
fn the_cultist_s_ritual_sickle_adds_a_flat_1_necrotic_that_a_critical_hit_leaves_at_1() {
    // SRD 5.2.1, Cultist, Ritual Sickle: "Hit: 3 (1d4 + 1) Slashing damage plus
    // 1 Necrotic damage." A critical hit doubles the attack's damage dice; the
    // flat 1 has none to double.
    let mut engine_state = fixtures::engine::engine_state();
    let cultist = common::spawn(&mut engine_state, "cultist");
    let (slot, _) = common::weapon_slot(&engine_state, cultist, "melee", "Ritual Sickle");
    let roll = systems::loadout::weapon_damage_roll(&engine_state.world, cultist, &slot);
    assert_eq!(
        roll.min_max_rolls(),
        [(2, 5, DamageType::Slashing), (1, 1, DamageType::Necrotic)]
    );
    for _ in 0..20 {
        let result = roll.roll(true);
        let slashing = result.components[0].result.total();
        assert!(
            (3..=9).contains(&slashing),
            "2d4 + 1 Slashing, got {slashing}"
        );
        assert_eq!(result.components[1].result.total(), 1, "the flat Necrotic");
    }
}

#[test]
fn a_hit_of_the_venomous_snake_deals_piercing_and_poison() {
    // SRD 5.2.1, Venomous Snake, Bite: "Hit: 4 (1d4 + 2) Piercing damage plus 3
    // (1d6) Poison damage."
    let mut scenario = fighter_and("monster.venomous_snake", None);
    let before = scenario.probe("fighter").hp();
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    let lost = before - scenario.probe("fighter").hp();
    assert!((4..=12).contains(&lost), "1d4 + 2 + 1d6, lost {lost}");
}
