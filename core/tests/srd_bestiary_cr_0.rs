//! The SRD bestiary's CR 0 blocks (MON-14): Awakened Shrub, Baboon, Badger, Cat,
//! Crab, Deer, Frog, Goat, Giant Fire Beetle, Hyena, Jackal, Lemure, Lizard, Scorpion,
//! Spider and Weasel, and the four that fly: Bat, Hawk, Owl and Raven. `stat_blocks_match_the_srd` already compares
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
        modifier::{ModifierKindResult, ModifierSource},
        resource::RechargeRule,
        time::TimeMode,
    },
    engine::event::EventKind,
    systems,
    test_utils::{fixtures, scenario::Scenario},
};
use uom::si::{f32::Length, length::meter};

/// Block id -> seed row.
const CR_0: &[(&str, &str)] = &[
    ("awakened_shrub", "awakened-shrub"),
    ("baboon", "baboon"),
    ("badger", "badger"),
    ("cat", "cat"),
    ("crab", "crab"),
    ("deer", "deer"),
    ("frog", "frog"),
    ("goat", "goat"),
    ("giant_fire_beetle", "giant-fire-beetle"),
    ("hyena", "hyena"),
    ("jackal", "jackal"),
    ("lemure", "lemure"),
    ("lizard", "lizard"),
    ("scorpion", "scorpion"),
    ("spider", "spider"),
    ("weasel", "weasel"),
    ("bat", "bat"),
    ("hawk", "hawk"),
    ("owl", "owl"),
    ("raven", "raven"),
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

/// The mitigation `block` applies to `damage_type`, if any.
fn mitigation(block: &str, damage_type: DamageType) -> Option<MitigationOperation> {
    let mut engine_state = fixtures::engine::engine_state();
    let entity = common::spawn(&mut engine_state, block);
    systems::helpers::get_component::<DamageResistances>(&engine_state.world, entity)
        .effective_resistance(damage_type)
        .map(|effect| effect.operation)
}

#[test]
fn the_awakened_shrub_is_vulnerable_to_fire_and_resists_piercing() {
    assert_eq!(
        mitigation("awakened_shrub", DamageType::Fire),
        Some(MitigationOperation::Vulnerability)
    );
    assert_eq!(
        mitigation("awakened_shrub", DamageType::Piercing),
        Some(MitigationOperation::Resistance)
    );
    assert_eq!(mitigation("awakened_shrub", DamageType::Slashing), None);
}

#[test]
fn the_giant_fire_beetle_resists_fire() {
    assert_eq!(
        mitigation("giant_fire_beetle", DamageType::Fire),
        Some(MitigationOperation::Resistance)
    );
    assert_eq!(mitigation("giant_fire_beetle", DamageType::Cold), None);
}

#[test]
fn a_flat_bite_deals_its_number_whatever_the_ability_modifier() {
    // SRD 5.2.1: "Hit: 1 Piercing damage" from a +5 Bite (Weasel, Dex +3) is 1,
    // as it is from the Cat's +4 Scratch (Dex +2) and the Spider's +4 Bite.
    for (block, entry, damage_type) in [
        ("weasel", "Bite", DamageType::Piercing),
        ("cat", "Scratch", DamageType::Slashing),
        ("frog", "Bite", DamageType::Piercing),
    ] {
        let mut engine_state = fixtures::engine::engine_state();
        let entity = common::spawn(&mut engine_state, block);
        let (slot, _) = common::weapon_slot(&engine_state, entity, "melee", entry);
        let roll = systems::loadout::weapon_damage_roll(&engine_state.world, entity, &slot);
        assert_eq!(roll.min_max_rolls(), [(1, 1, damage_type)], "{block}");
    }
}

#[test]
fn the_spider_s_bite_doubles_only_its_poison_dice_on_a_critical_hit() {
    // SRD 5.2.1, Spider, Bite: "Hit: 1 Piercing damage plus 2 (1d4) Poison
    // damage", from Dexterity +2.
    let mut engine_state = fixtures::engine::engine_state();
    let spider = common::spawn(&mut engine_state, "spider");
    let (slot, _) = common::weapon_slot(&engine_state, spider, "melee", "Bite");
    let roll = systems::loadout::weapon_damage_roll(&engine_state.world, spider, &slot);
    assert_eq!(
        roll.min_max_rolls(),
        [(1, 1, DamageType::Piercing), (1, 4, DamageType::Poison)]
    );
    for _ in 0..20 {
        let result = roll.roll(true);
        assert_eq!(result.components[0].result.total(), 1);
        let poison = result.components[1].result.total();
        assert!((2..=8).contains(&poison), "2d4 Poison, got {poison}");
    }
}

/// What the Goat's Ram's damage was based on.
#[derive(Debug, PartialEq)]
enum RamDamage {
    /// The flat 1 of a Ram with no charge
    Flat,
    /// The 1d4 of a charge
    Charge,
    /// No damage was rolled (a miss)
    None,
}

/// A fighter stands at x = 12 m; the goat starts at `start`, walks through
/// `walk`, then `between` runs, then the goat makes its Ram with `outcome`. 20
/// feet is 6.096 m.
fn goat_ram(
    start: [f32; 3],
    walk: &[[f32; 3]],
    between: impl FnOnce(&mut Scenario),
    outcome: D20CheckOutcome,
) -> RamDamage {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([12.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("goat", "monster.goat")
        .position(start, true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    for point in walk {
        scenario.movement("goat", *point);
        scenario
            .probe("goat")
            .assert_position(*point, Length::new::<meter>(0.05));
    }
    between(&mut scenario);
    scenario
        .probe("goat")
        .d20_force_outcome(MELEE_ATTACK_ROLL, outcome)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();

    let goat = scenario.entity("goat");
    let rolled = scenario
        .engine_state
        .event_log
        .events
        .iter()
        .rev()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollPerformed { actor, result } if actor.id() == goat => {
                Some(result.clone())
            }
            _ => None,
        });
    let Some(rolled) = rolled else {
        return RamDamage::None;
    };
    assert_eq!(rolled.components.len(), 1, "{rolled:?}");
    match rolled.components[0].result.get(&ModifierSource::Base) {
        Some(ModifierKindResult::Flat(1)) => RamDamage::Flat,
        Some(ModifierKindResult::Dice(_)) => RamDamage::Charge,
        other => panic!("unexpected Ram damage {other:?} in {rolled:?}"),
    }
}

fn nothing(_: &mut Scenario) {}

const HIT: D20CheckOutcome = D20CheckOutcome::Success;

#[test]
fn the_goat_s_ram_deals_1d4_after_a_20_foot_charge() {
    // SRD 5.2.1, Goat, Ram: "Hit: 1 Bludgeoning damage, or 2 (1d4) Bludgeoning
    // damage if the goat moved 20+ feet straight toward the target immediately
    // before the hit." 8 m is 26 feet.
    assert_eq!(
        goat_ram([3.0, 0.0, 0.0], &[[11.0, 0.0, 0.0]], nothing, HIT),
        RamDamage::Charge
    );
    // Two steps on one line are one charge: 3 m and 4 m, 23 feet
    assert_eq!(
        goat_ram(
            [4.0, 0.0, 0.0],
            &[[7.0, 0.0, 0.0], [11.0, 0.0, 0.0]],
            nothing,
            HIT
        ),
        RamDamage::Charge
    );
}

#[test]
fn the_goat_s_ram_deals_1_with_no_charge() {
    // Standing still
    assert_eq!(
        goat_ram([11.0, 0.0, 0.0], &[], nothing, HIT),
        RamDamage::Flat
    );
    // 6 m is 19.7 feet: short of 20
    assert_eq!(
        goat_ram([5.0, 0.0, 0.0], &[[11.0, 0.0, 0.0]], nothing, HIT),
        RamDamage::Flat
    );
}

#[test]
fn a_bent_charge_counts_only_its_last_straight_leg() {
    // 5 m across the line to the fighter (at 45 degrees and more from it), then
    // 6 m straight at it: 11 m walked, only 19.7 feet of it straight toward it
    assert_eq!(
        goat_ram(
            [5.0, 0.0, -5.0],
            &[[5.0, 0.0, 0.0], [11.0, 0.0, 0.0]],
            nothing,
            HIT
        ),
        RamDamage::Flat
    );
}

#[test]
fn a_swerve_ends_the_count_of_a_charge() {
    // 3 m at the fighter, 2 m aside, then 5.4 m at it again: 8.4 m toward it in
    // all, but the swerve breaks the line, so only the last 5.4 m (17.7 feet)
    // are a straight charge
    assert_eq!(
        goat_ram(
            [3.0, 0.0, 0.0],
            &[[6.0, 0.0, 0.0], [6.0, 0.0, 2.0], [11.0, 0.0, 0.0]],
            nothing,
            HIT
        ),
        RamDamage::Flat
    );
}

#[test]
fn walking_away_first_does_not_count_toward_a_charge() {
    // 4 m away from the fighter, then 6 m back toward it: 10 m walked, 19.7 feet
    // of it toward
    assert_eq!(
        goat_ram(
            [9.0, 0.0, 0.0],
            &[[5.0, 0.0, 0.0], [11.0, 0.0, 0.0]],
            nothing,
            HIT
        ),
        RamDamage::Flat
    );
}

#[test]
fn an_action_between_the_charge_and_the_ram_spoils_it() {
    // The charge, then a Ram that misses, then the goat gets its action back and
    // rams again: the second is not "immediately" after the move
    let missed_first = |scenario: &mut Scenario| {
        scenario
            .probe("goat")
            .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure)
            .act("action.melee_attack")
            .target_entity("fighter")
            .perform();
        let goat = scenario.entity("goat");
        systems::resources::recharge(&mut scenario.engine_state.world, goat, &RechargeRule::Turn);
    };
    assert_eq!(
        goat_ram([3.0, 0.0, 0.0], &[[11.0, 0.0, 0.0]], missed_first, HIT),
        RamDamage::Flat
    );
}

#[test]
fn a_missed_charge_deals_no_damage() {
    assert_eq!(
        goat_ram(
            [3.0, 0.0, 0.0],
            &[[11.0, 0.0, 0.0]],
            nothing,
            D20CheckOutcome::Failure
        ),
        RamDamage::None
    );
}

#[test]
fn a_charge_ends_with_the_goat_s_turn() {
    let next_turn = |scenario: &mut Scenario| {
        scenario.probe("goat").end_turn();
    };
    assert_eq!(
        goat_ram([3.0, 0.0, 0.0], &[[11.0, 0.0, 0.0]], next_turn, HIT),
        RamDamage::Flat
    );
}
