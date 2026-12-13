//! The SRD bestiary's CR 0 blocks (MON-14): Baboon, Badger, Crab, Deer, Hyena,
//! Jackal, Lemure, Lizard and Scorpion. `stat_blocks_match_the_srd` already compares
//! their numbers; this file compares each attack's bonus, damage dice and
//! damage type, as the engine derives them from the block, with the seed's
//! `attacks` (B5), and tests each trait or action that uses a rule (B6).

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
use uom::si::{f32::Length, length::meter};

/// Block id -> seed row.
const CR_0: &[(&str, &str)] = &[
    ("baboon", "baboon"),
    ("badger", "badger"),
    ("crab", "crab"),
    ("deer", "deer"),
    ("hyena", "hyena"),
    ("jackal", "jackal"),
    ("lemure", "lemure"),
    ("lizard", "lizard"),
    ("scorpion", "scorpion"),
];

const PACK_TACTICS: &str = "effect.monster.pack_tactics";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

#[test]
fn cr_0_attacks_match_the_srd() {
    common::attacks_match_the_srd(CR_0);
}

/// A fighter at the origin and `monster` beside it; with `packmate`, a second
/// one on the fighter's other side.
fn pack_scenario(monster: &str, packmate: Option<[f32; 3]>) -> Scenario {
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
fn the_baboon_and_the_hyena_have_advantage_beside_an_ally() {
    // SRD 5.2.1, Baboon and Hyena, Pack Tactics: "Advantage on an attack roll
    // against a creature if at least one of the [creature's] allies is within 5
    // feet of the creature and the ally doesn't have the Incapacitated condition."
    for monster in ["monster.baboon", "monster.hyena"] {
        let mut scenario = pack_scenario(monster, Some([-1.0, 0.0, 0.0]));
        assert_eq!(
            pack_tactics(&mut scenario),
            (Some(AdvantageType::Advantage), RollMode::Advantage),
            "{monster} beside an ally"
        );

        let mut scenario = pack_scenario(monster, Some([10.0, 0.0, 0.0]));
        assert_eq!(
            pack_tactics(&mut scenario).0,
            None,
            "{monster} with its ally far off"
        );

        let mut scenario = pack_scenario(monster, None);
        assert_eq!(pack_tactics(&mut scenario).0, None, "{monster} alone");
    }
}

#[test]
fn the_deer_leaves_a_reach_without_an_opportunity_attack() {
    // SRD 5.2.1, Deer, Agile: "The deer doesn't provoke an Opportunity Attack
    // when it moves out of an enemy's reach."
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("deer", "monster.deer")
        .position([1.0, 0.0, 0.0], true)
        .spawn();
    scenario.movement("deer", [3.0, 0.0, 0.0]);
    scenario
        .probe("deer")
        .assert_position([3.0, 0.0, 0.0], Length::new::<meter>(0.01));
    scenario
        .react("fighter")
        .option_index(0)
        .assert_perform_fails();
}

#[test]
fn the_jackal_sees_90_feet_in_the_dark() {
    let mut scenario = Scenario::new();
    scenario.spawn_monster("jackal", "monster.jackal").spawn();
    let jackal = scenario.entity("jackal");
    assert_eq!(
        systems::vision::darkvision_feet(&scenario.engine_state, jackal),
        90
    );
}

#[test]
fn the_badger_resists_poison() {
    let mut engine_state = fixtures::engine::engine_state();
    let badger = common::spawn(&mut engine_state, "badger");
    let resistances =
        systems::helpers::get_component::<DamageResistances>(&engine_state.world, badger);
    let operation = |damage_type| {
        resistances
            .effective_resistance(damage_type)
            .map(|effect| effect.operation)
    };
    assert_eq!(
        operation(DamageType::Poison),
        Some(MitigationOperation::Resistance)
    );
    assert_eq!(operation(DamageType::Piercing), None);
}

#[test]
fn the_lemure_resists_cold_and_is_immune_to_fire_and_poison() {
    let mut engine_state = fixtures::engine::engine_state();
    let lemure = common::spawn(&mut engine_state, "lemure");
    let resistances =
        systems::helpers::get_component::<DamageResistances>(&engine_state.world, lemure);
    let operation = |damage_type| {
        resistances
            .effective_resistance(damage_type)
            .map(|effect| effect.operation)
    };
    assert_eq!(
        operation(DamageType::Cold),
        Some(MitigationOperation::Resistance)
    );
    assert_eq!(
        operation(DamageType::Fire),
        Some(MitigationOperation::Immunity)
    );
    assert_eq!(
        operation(DamageType::Poison),
        Some(MitigationOperation::Immunity)
    );
    assert_eq!(operation(DamageType::Slashing), None);
}

#[test]
fn the_scorpion_s_sting_doubles_only_its_poison_dice_on_a_critical_hit() {
    // SRD 5.2.1, Scorpion, Sting: "Hit: 1 Piercing damage plus 3 (1d6) Poison
    // damage." A critical hit doubles the attack's damage dice; the flat 1 has
    // none to double.
    let mut engine_state = fixtures::engine::engine_state();
    let scorpion = common::spawn(&mut engine_state, "scorpion");
    let (slot, _) = common::weapon_slot(&engine_state, scorpion, "melee", "Sting");
    let roll = systems::loadout::weapon_damage_roll(&engine_state.world, scorpion, &slot);
    assert_eq!(
        roll.min_max_rolls(),
        [(1, 1, DamageType::Piercing), (1, 6, DamageType::Poison)]
    );
    for _ in 0..20 {
        let result = roll.roll(true);
        let parts: Vec<i32> = result
            .components
            .iter()
            .map(|component| component.result.total())
            .collect();
        assert_eq!(parts[0], 1, "the flat Piercing part stays 1");
        assert!((2..=12).contains(&parts[1]), "2d6 Poison, got {}", parts[1]);
    }

    // And a hit deals both parts to the target.
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("scorpion", "monster.scorpion")
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let before = scenario.probe("fighter").hp();
    scenario
        .probe("scorpion")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    let lost = before - scenario.probe("fighter").hp();
    assert!((2..=7).contains(&lost), "1 + 1d6, lost {lost}");
}
