//! The Sorcerer, levels 1 to 4, with Draconic Sorcery (SRD 5.2.1): Spellcasting,
//! Innate Sorcery, Font of Magic, Draconic Resilience and Draconic Spells.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{AdvantageType, D20CheckDC, D20CheckKind},
        damage::AttackSource,
        id::ClassId,
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
        spells::spellbook::Spellbook,
    },
    systems::{self, time::RestKind},
    test_utils::scenario::{Operator, Scenario},
};

const INNATE_SORCERY: &str = "resource.sorcerer.innate_sorcery";
const POINTS: &str = "resource.sorcerer.sorcery_points";
const SLOT: &str = "resource.spell_slot";

fn sorcerer(level: u8) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("sorcerer", "hero.sorcerer")
        .level(level)
        .spawn();
    scenario
}

#[test]
fn a_level_1_sorcerer_has_the_srd_numbers() {
    let mut scenario = sorcerer(1);
    // 6 + 2 (Constitution 15)
    assert_eq!(scenario.probe("sorcerer").max_hp(), 8);
    // No armour: 10 + Dexterity 1
    assert_eq!(scenario.probe("sorcerer").armor_class(), 11);
    scenario
        .probe("sorcerer")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2))
        .assert_resource(INNATE_SORCERY, Operator::Equal(2))
        .assert_no_resource(POINTS)
        .assert_has_action("action.sorcerer.innate_sorcery")
        .assert_no_action("action.sorcerer.create_spell_slot_1")
        .assert_action_available("action.fire_bolt")
        .assert_action_available("action.magic_missile");
}

#[test]
fn innate_sorcery_gives_advantage_on_spell_attack_rolls_for_a_minute() {
    let mut scenario = sorcerer(1);
    scenario
        .probe("sorcerer")
        .act("action.sorcerer.innate_sorcery")
        .perform();
    scenario
        .probe("sorcerer")
        .assert_resource(INNATE_SORCERY, Operator::Equal(1))
        .assert_effect("effect.sorcerer.innate_sorcery")
        .assert_d20_advantage(
            &D20CheckKind::AttackRoll(AttackSource::Spell),
            &ModifierSource::Effect("effect.sorcerer.innate_sorcery".into()),
            AdvantageType::Advantage,
        );
    scenario.engine_state.update(61.0);
    scenario
        .probe("sorcerer")
        .assert_no_effect("effect.sorcerer.innate_sorcery");
}

/// The Sorcerer's spell save DC, as a Dexterity save
fn spell_save_dc(scenario: &Scenario) -> i32 {
    let sorcerer = scenario.entity("sorcerer");
    let world = &scenario.engine_state.world;
    let spellbook = systems::helpers::get_component::<Spellbook>(world, sorcerer);
    match spellbook.class_saving_throw(
        world,
        sorcerer,
        &ClassId::from("class.sorcerer"),
        SavingThrowKind::Ability(Ability::Dexterity),
    ) {
        D20CheckDC::SavingThrow { dc, .. } => dc.total(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn innate_sorcery_raises_the_spell_save_dc_by_1_for_a_minute() {
    let mut scenario = sorcerer(1);
    // 8 + Charisma 3 + Proficiency 2
    assert_eq!(spell_save_dc(&scenario), 13);
    scenario
        .probe("sorcerer")
        .act("action.sorcerer.innate_sorcery")
        .perform();
    assert_eq!(spell_save_dc(&scenario), 14);
    scenario.engine_state.update(61.0);
    assert_eq!(spell_save_dc(&scenario), 13);
}

#[test]
fn font_of_magic_turns_points_into_a_slot_and_slots_into_points() {
    let mut scenario = sorcerer(2);
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(2))
        .assert_resource_tiered(SLOT, 1, Operator::Equal(3))
        // Full points: nothing to convert a slot into
        .assert_action_unavailable("action.sorcerer.convert_spell_slot_1")
        // A created slot needs no spent one
        .assert_action_available("action.sorcerer.create_spell_slot_1")
        .assert_no_action("action.sorcerer.create_spell_slot_2");

    scenario
        .probe("sorcerer")
        .act("action.sorcerer.create_spell_slot_1")
        .perform();
    // One slot above the maximum of 3
    scenario
        .probe("sorcerer")
        .assert_effect("effect.sorcerer.created_spell_slot_1")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(4))
        .assert_resource(POINTS, Operator::Equal(0));

    for points in 1..=2 {
        scenario
            .probe("sorcerer")
            .act("action.sorcerer.convert_spell_slot_1")
            .perform();
        scenario
            .probe("sorcerer")
            .assert_resource(POINTS, Operator::Equal(points))
            .assert_resource_tiered(SLOT, 1, Operator::Equal(4 - points));
    }
    scenario
        .probe("sorcerer")
        .assert_action_unavailable("action.sorcerer.convert_spell_slot_1");
}

#[test]
fn a_created_spell_slot_vanishes_on_a_long_rest() {
    let mut scenario = sorcerer(2);
    scenario
        .probe("sorcerer")
        .act("action.sorcerer.create_spell_slot_1")
        .perform();
    scenario
        .probe("sorcerer")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(4))
        .rest(RestKind::Short)
        .assert_effect("effect.sorcerer.created_spell_slot_1")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(4))
        .rest(RestKind::Long)
        .assert_no_effect("effect.sorcerer.created_spell_slot_1")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(3))
        .assert_resource(POINTS, Operator::Equal(2));
}

#[test]
fn a_level_3_draconic_sorcerer_has_scales_and_her_spells() {
    let mut scenario = sorcerer(3);
    // 8 + 2 × (4 + 2), and 3 from Draconic Resilience
    assert_eq!(scenario.probe("sorcerer").max_hp(), 23);
    // Unarmoured: 10 + Dexterity 1 + Charisma 3
    assert_eq!(scenario.probe("sorcerer").armor_class(), 14);
    scenario
        .probe("sorcerer")
        .assert_effect("effect.sorcerer.draconic.draconic_resilience")
        .assert_resource(POINTS, Operator::Equal(3))
        .assert_resource_tiered(SLOT, 1, Operator::Equal(4))
        .assert_resource_tiered(SLOT, 2, Operator::Equal(2))
        .assert_has_action("action.sorcerer.create_spell_slot_2")
        // Always prepared, though not on the Sorcerer list
        .assert_action_available("action.command")
        .assert_action_available("action.scorching_ray");
}

#[test]
fn a_level_4_sorcerer_raises_charisma() {
    let mut scenario = sorcerer(4);
    // 23 + 4 + 2 + 1
    assert_eq!(scenario.probe("sorcerer").max_hp(), 30);
    // Charisma 19: + 4
    assert_eq!(scenario.probe("sorcerer").armor_class(), 15);
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(4))
        .assert_resource_tiered(SLOT, 2, Operator::Equal(3))
        .assert_action_available("action.ray_of_frost")
        .assert_action_available("action.invisibility");
}
