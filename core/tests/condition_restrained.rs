//! SRD 5.2.1, Conditions > Restrained: Speed 0 that can't increase; attack rolls against the
//! creature have Advantage and its own attack rolls have Disadvantage; Disadvantage on its
//! Dexterity saving throws.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{AdvantageType, D20CheckKind, RollMode},
        id::EffectId,
        items::equipment::slots::EquipmentSlot,
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    test_utils::scenario::Scenario,
};
use uom::si::length::foot;

const RESTRAINED: &str = "effect.condition.restrained";
const RESTRAINED_TARGET: &str = "effect.condition.restrained.target";

/// A Fighter with a goblin beside it and one 10 meters (about 33 feet) away.
fn scenario() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(1)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("near", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    scenario
        .spawn_monster("far", "monster.goblin_warrior")
        .position([10.0, 0.0, 0.0], false)
        .spawn();
    scenario
}

fn attack_roll_mode(scenario: &mut Scenario, attacker: &str, target: &str) -> RollMode {
    scenario
        .probe(attacker)
        .preview_attack_roll(target, "action.melee_attack", EquipmentSlot::MeleeMainHand)
        .advantage_tracker()
        .roll_mode()
}

fn speed_ft(scenario: &mut Scenario, handle: &str) -> f32 {
    scenario.probe(handle).movement_speed().get::<foot>()
}

fn dexterity_save() -> D20CheckKind {
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity))
}

fn restrained_source() -> ModifierSource {
    ModifierSource::Effect(EffectId::from(RESTRAINED))
}

#[test]
fn a_restrained_creature_has_speed_0() {
    let mut scenario = scenario();
    assert!(speed_ft(&mut scenario, "fighter") > 0.0);

    scenario.probe("fighter").apply_effect(RESTRAINED);
    assert_eq!(speed_ft(&mut scenario, "fighter"), 0.0);
}

#[test]
fn a_restrained_creature_s_speed_can_t_increase() {
    let mut scenario = scenario();
    scenario
        .probe("fighter")
        .apply_effect(RESTRAINED)
        .apply_effect("effect.dash");
    assert_eq!(speed_ft(&mut scenario, "fighter"), 0.0);

    // A flat bonus (Longstrider's +10 feet) doesn't lift it either
    scenario
        .probe("fighter")
        .apply_effect("effect.spell.longstrider");
    assert_eq!(speed_ft(&mut scenario, "fighter"), 0.0);
}

#[test]
fn attacks_against_a_restrained_creature_have_advantage_at_any_distance() {
    let mut scenario = scenario();
    scenario.probe("fighter").apply_effect(RESTRAINED);

    let near = scenario.probe("near").preview_attack_roll(
        "fighter",
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
    );
    assert_eq!(
        near.advantage_tracker()
            .summary()
            .get(&ModifierSource::Effect(EffectId::from(RESTRAINED_TARGET))),
        Some(&AdvantageType::Advantage)
    );
    assert_eq!(near.advantage_tracker().roll_mode(), RollMode::Advantage);

    let far = scenario.probe("far").preview_attack_roll(
        "fighter",
        "action.ranged_attack",
        EquipmentSlot::RangedMainHand,
    );
    assert_eq!(
        far.advantage_tracker()
            .summary()
            .get(&ModifierSource::Effect(EffectId::from(RESTRAINED_TARGET))),
        Some(&AdvantageType::Advantage)
    );
    assert_eq!(far.advantage_tracker().roll_mode(), RollMode::Advantage);
}

#[test]
fn a_restrained_creature_has_disadvantage_on_its_attacks() {
    let mut scenario = scenario();
    assert_eq!(
        attack_roll_mode(&mut scenario, "fighter", "near"),
        RollMode::Normal
    );
    scenario.probe("fighter").apply_effect(RESTRAINED);
    assert_eq!(
        attack_roll_mode(&mut scenario, "fighter", "near"),
        RollMode::Disadvantage
    );
}

#[test]
fn a_restrained_attacker_against_a_restrained_target_rolls_straight() {
    let mut scenario = scenario();
    scenario.probe("fighter").apply_effect(RESTRAINED);
    scenario.probe("near").apply_effect(RESTRAINED);
    assert_eq!(
        attack_roll_mode(&mut scenario, "near", "fighter"),
        RollMode::Normal
    );
}

#[test]
fn a_restrained_creature_has_disadvantage_on_dexterity_saves() {
    let mut scenario = scenario();
    scenario
        .probe("fighter")
        .assert_d20_no_advantage(
            &dexterity_save(),
            &restrained_source(),
            AdvantageType::Disadvantage,
        )
        .apply_effect(RESTRAINED)
        .assert_d20_advantage(
            &dexterity_save(),
            &restrained_source(),
            AdvantageType::Disadvantage,
        )
        .assert_d20_no_advantage(
            &D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Strength)),
            &restrained_source(),
            AdvantageType::Disadvantage,
        );
}
