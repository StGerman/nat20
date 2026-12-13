//! Bloodied and the traits that ask for it (ENG-63 part 3): the Rules Glossary's
//! Bloodied, the Boar's Bloodied Fury (with its block, CR 1/4, compared with the
//! seed) and Rampage, on the Giant Hyena's Rampage effect.

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        health::{bloodied, hit_points::HitPoints},
        id::{EffectId, ResourceId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        resource::{RechargeRule, ResourceAmount, ResourceMap},
        time::TimeMode,
    },
    systems,
    test_utils::scenario::Scenario,
};
use std::{ops::Deref, str::FromStr};

/// Block id -> seed row.
const BLOCKS: &[(&str, &str)] = &[("boar", "boar")];

const BLOODIED_FURY: &str = "effect.monster.bloodied_fury";
const RAMPAGE: &str = "action.monster.rampage";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const HIT: D20CheckOutcome = D20CheckOutcome::Success;

#[test]
fn bloodied_blocks_attacks_match_the_srd() {
    common::attacks_match_the_srd(BLOCKS);
}

#[test]
fn bloodied_is_half_the_hit_points_or_fewer() {
    // SRD 5.2.1, Rules Glossary, Bloodied: "A creature is Bloodied while it has
    // half its Hit Points or fewer remaining."
    assert!(!HitPoints::with_current(11, 20).is_bloodied(), "above half");
    assert!(
        HitPoints::with_current(10, 20).is_bloodied(),
        "exactly half"
    );
    assert!(HitPoints::with_current(9, 20).is_bloodied(), "below half");
    assert!(HitPoints::with_current(0, 20).is_bloodied(), "at 0");
    // An odd maximum's half is not rounded: 7 of 15 is half or fewer, 8 is not
    assert!(!HitPoints::with_current(8, 15).is_bloodied());
    assert!(HitPoints::with_current(7, 15).is_bloodied());
}

/// A level 5 fighter at the origin and a boar beside it.
fn boar_scenario() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("boar", "monster.boar")
        .position([1.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

fn bloodied_fury(scenario: &mut Scenario) -> Option<AdvantageType> {
    let preview = scenario.probe("boar").preview_attack_roll(
        "fighter",
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
    );
    preview
        .advantage_tracker()
        .summary()
        .get(&ModifierSource::Effect(EffectId::from(BLOODIED_FURY)))
        .cloned()
}

#[test]
fn damage_and_healing_move_the_boar_in_and_out_of_bloodied() {
    // The boar has 13 Hit Points: 7 is above half, 6 is half or fewer
    let mut scenario = boar_scenario();
    let boar = scenario.entity("boar");
    assert!(!bloodied::is_bloodied(&scenario.engine_state.world, boar));
    scenario.probe("boar").damage(6, DamageType::Bludgeoning);
    assert!(
        !bloodied::is_bloodied(&scenario.engine_state.world, boar),
        "7 of 13"
    );
    scenario.probe("boar").damage(1, DamageType::Bludgeoning);
    assert!(
        bloodied::is_bloodied(&scenario.engine_state.world, boar),
        "6 of 13"
    );
    // Healing above half ends it
    systems::health::heal(&mut scenario.engine_state.world, boar, 1);
    assert!(
        !bloodied::is_bloodied(&scenario.engine_state.world, boar),
        "healed to 7"
    );
}

#[test]
fn the_boar_has_advantage_on_attack_rolls_only_while_bloodied() {
    // SRD 5.2.1, Boar, Bloodied Fury: "While Bloodied, the boar has Advantage on
    // attack rolls."
    let mut scenario = boar_scenario();
    assert_eq!(bloodied_fury(&mut scenario), None, "unhurt");
    scenario.probe("boar").damage(6, DamageType::Bludgeoning);
    assert_eq!(
        bloodied_fury(&mut scenario),
        None,
        "7 of 13 is not Bloodied"
    );
    scenario.probe("boar").damage(1, DamageType::Bludgeoning);
    assert_eq!(
        bloodied_fury(&mut scenario),
        Some(AdvantageType::Advantage),
        "Bloodied"
    );
    let boar = scenario.entity("boar");
    systems::health::heal(&mut scenario.engine_state.world, boar, 13);
    assert_eq!(bloodied_fury(&mut scenario), None, "healed");
}

#[test]
fn the_boar_s_charge_knocks_a_medium_target_prone() {
    // SRD 5.2.1, Boar, Gore: "If the target is a Medium or smaller creature and the
    // boar moved 20+ feet straight toward it immediately before the hit, the target
    // takes an extra 3 (1d6) Piercing damage and has the Prone condition."
    for (walk, prone) in [(true, true), (false, false)] {
        let mut scenario = Scenario::new();
        scenario
            .spawn_hero("fighter", "hero.fighter")
            .level(5)
            .position([12.0, 0.0, 0.0], true)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
        let start = if walk { 3.0 } else { 11.0 };
        scenario
            .spawn_monster("boar", "monster.boar")
            .position([start, 0.0, 0.0], true)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
        if walk {
            scenario.movement("boar", [11.0, 0.0, 0.0]);
        }
        scenario
            .probe("boar")
            .d20_force_outcome(MELEE_ATTACK_ROLL, HIT)
            .act("action.melee_attack")
            .target_entity("fighter")
            .perform();
        assert_eq!(
            scenario
                .probe("fighter")
                .has_effect("effect.condition.prone"),
            prone,
            "charged: {walk}"
        );
    }
}

/// A level 5 fighter at the origin, with `fighter_damage` already taken, and a
/// hyena beside it carrying the Giant Hyena's Bite and Rampage.
fn rampage_scenario(fighter_damage: u32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("hyena", "monster.hyena")
        .position([1.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("hyena")
        .unequip(&EquipmentSlot::MeleeMainHand)
        .unequip(&EquipmentSlot::MeleeOffHand)
        .equip("item.giant_hyena_bite")
        .apply_effect("effect.monster.giant_hyena_rampage");
    if fighter_damage > 0 {
        scenario
            .probe("fighter")
            .damage(fighter_damage, DamageType::Slashing);
    }
    scenario
}

fn fighter_hit_points(scenario: &Scenario) -> HitPoints {
    systems::helpers::get_component::<HitPoints>(
        &scenario.engine_state.world,
        scenario.entity("fighter"),
    )
    .deref()
    .clone()
}

/// Damage the fighter needs to be Bloodied.
fn to_bloodied(scenario: &Scenario) -> u32 {
    let hit_points = fighter_hit_points(scenario);
    hit_points.current() - hit_points.max() / 2
}

fn bite(scenario: &mut Scenario) {
    scenario
        .probe("hyena")
        .d20_force_outcome(MELEE_ATTACK_ROLL, HIT)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
}

fn bite_fails(scenario: &mut Scenario) {
    scenario
        .probe("hyena")
        .act("action.melee_attack")
        .target_entity("fighter")
        .assert_perform_fails();
}

fn has_bonus_action(scenario: &Scenario) -> bool {
    systems::helpers::get_component::<ResourceMap>(
        &scenario.engine_state.world,
        scenario.entity("hyena"),
    )
    .can_afford(
        &ResourceId::from_str("nat20_core::resource.bonus_action").unwrap(),
        &ResourceAmount::Flat(1),
    )
}

/// The fighter, already Bloodied, bitten by the hyena.
fn bloodied_and_bitten() -> Scenario {
    let probe = rampage_scenario(0);
    let damage = to_bloodied(&probe);
    let mut scenario = rampage_scenario(damage);
    assert!(fighter_hit_points(&scenario).is_bloodied());
    bite(&mut scenario);
    scenario
}

#[test]
fn rampage_follows_damage_to_a_creature_already_bloodied() {
    // SRD 5.2.1, Giant Hyena, Rampage (a Bonus Action): "Immediately after dealing
    // damage to a creature that was already Bloodied, the hyena can move up to half
    // its Speed, and it makes one Bite attack."
    let mut scenario = bloodied_and_bitten();
    // The Bite spent the action: another costs it
    bite_fails(&mut scenario);
    assert!(has_bonus_action(&scenario));
    scenario.probe("hyena").act(RAMPAGE).perform();
    assert!(!has_bonus_action(&scenario), "Rampage is a Bonus Action");
    // Half its Speed more to move: the hyena's 50 feet become 75
    let hyena = scenario.entity("hyena");
    let speed = systems::movement::speed(&scenario.engine_state, hyena).total_speed();
    assert!(
        (speed.get::<uom::si::length::foot>() - 75.0).abs() < 0.5,
        "{speed:?}"
    );
    // One Bite, and no more
    bite(&mut scenario);
    bite_fails(&mut scenario);
    // Not twice: the Bite hit a Bloodied creature again, but the Bonus Action is spent
    scenario.probe("hyena").act(RAMPAGE).assert_perform_fails();
}

#[test]
fn no_rampage_after_damage_to_a_creature_not_yet_bloodied() {
    // A Bite on an unhurt fighter: even if it leaves it Bloodied, the target was not
    // "already Bloodied"
    let mut scenario = rampage_scenario(0);
    let probe_damage = to_bloodied(&scenario);
    // One short of Bloodied, so the Bite (at least 1 + Strength) takes it there
    scenario
        .probe("fighter")
        .damage(probe_damage - 1, DamageType::Slashing);
    assert!(!fighter_hit_points(&scenario).is_bloodied());
    bite(&mut scenario);
    assert!(fighter_hit_points(&scenario).is_bloodied());
    scenario.probe("hyena").act(RAMPAGE).assert_perform_fails();
}

#[test]
fn no_rampage_without_damage() {
    // A miss on a Bloodied fighter deals no damage
    let probe = rampage_scenario(0);
    let damage = to_bloodied(&probe);
    let mut scenario = rampage_scenario(damage);
    scenario
        .probe("hyena")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    scenario.probe("hyena").act(RAMPAGE).assert_perform_fails();
}

#[test]
fn rampage_is_only_immediately_after() {
    // Another action between the damage and the Rampage
    let mut scenario = bloodied_and_bitten();
    let hyena = scenario.entity("hyena");
    systems::resources::recharge(&mut scenario.engine_state.world, hyena, &RechargeRule::Turn);
    scenario.probe("hyena").act("action.dodge").perform();
    scenario.probe("hyena").act(RAMPAGE).assert_perform_fails();

    // Or the next turn
    let mut scenario = bloodied_and_bitten();
    scenario.probe("hyena").end_turn();
    scenario.probe("hyena").act(RAMPAGE).assert_perform_fails();
}

#[test]
fn rampage_needs_the_bonus_action() {
    let mut scenario = bloodied_and_bitten();
    let hyena = scenario.entity("hyena");
    systems::helpers::get_component_mut::<ResourceMap>(&mut scenario.engine_state.world, hyena)
        .spend_all(
            &[(
                ResourceId::from_str("nat20_core::resource.bonus_action").unwrap(),
                ResourceAmount::Flat(1),
            )]
            .into_iter()
            .collect(),
        )
        .unwrap();
    scenario.probe("hyena").act(RAMPAGE).assert_perform_fails();
}
