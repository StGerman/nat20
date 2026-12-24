//! The Heavy weapon property (SRD 5.2.1, Equipment, Weapons): Disadvantage on
//! attack rolls under Strength 13 (a Melee weapon) or Dexterity 13 (a Ranged
//! weapon) (nat20-table's Things design, rule H1). The Light property is
//! `light_extra_attack.rs`.

use nat20_core::{
    components::{
        ability::{Ability, AbilityScore, AbilityScoreMap},
        d20::RollMode,
        items::equipment::slots::EquipmentSlot,
    },
    systems,
    test_utils::scenario::Scenario,
};

/// The fighter next to a goblin, with its loadout's weapons taken off and
/// Strength and Dexterity set
fn fighter(strength: i32, dexterity: i32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .probe("fighter")
        .unequip(&EquipmentSlot::MeleeMainHand)
        .unequip(&EquipmentSlot::MeleeOffHand)
        .unequip(&EquipmentSlot::RangedMainHand)
        .unequip(&EquipmentSlot::RangedOffHand);
    let fighter = scenario.entity("fighter");
    let scores = systems::helpers::get_component_mut::<AbilityScoreMap>(
        &mut scenario.engine_state.world,
        fighter,
    );
    scores.set(
        Ability::Strength,
        AbilityScore::new(Ability::Strength, strength),
    );
    scores.set(
        Ability::Dexterity,
        AbilityScore::new(Ability::Dexterity, dexterity),
    );
    scenario
}

fn melee_roll_mode(scenario: &mut Scenario) -> RollMode {
    scenario
        .probe("fighter")
        .preview_attack_roll(
            "goblin",
            "action.melee_attack",
            EquipmentSlot::MeleeMainHand,
        )
        .advantage_tracker()
        .roll_mode()
}

#[test]
fn a_heavy_weapon_has_disadvantage_under_strength_13() {
    let mut scenario = fighter(12, 10);
    scenario.probe("fighter").equip("item.greatsword");
    assert_eq!(melee_roll_mode(&mut scenario), RollMode::Disadvantage);

    let mut scenario = fighter(13, 10);
    scenario.probe("fighter").equip("item.greatsword");
    assert_eq!(melee_roll_mode(&mut scenario), RollMode::Normal);
}

#[test]
fn a_heavy_ranged_weapon_has_disadvantage_under_dexterity_13() {
    let mut scenario = fighter(16, 12);
    scenario.probe("fighter").equip("item.longbow");
    let roll_mode = |scenario: &mut Scenario| {
        scenario
            .probe("fighter")
            .preview_attack_roll(
                "goblin",
                "action.ranged_attack",
                EquipmentSlot::RangedMainHand,
            )
            .advantage_tracker()
            .roll_mode()
    };
    // Within 5 feet of the goblin the bow has Disadvantage anyway; step back
    scenario.probe("fighter").teleport([5.0, 0.0, 0.0]);
    assert_eq!(roll_mode(&mut scenario), RollMode::Disadvantage);

    let mut scenario = fighter(16, 13);
    scenario.probe("fighter").equip("item.longbow");
    scenario.probe("fighter").teleport([5.0, 0.0, 0.0]);
    assert_eq!(roll_mode(&mut scenario), RollMode::Normal);
}
