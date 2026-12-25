//! SRD 5.2.1 Elf: Darkvision, Elven Lineage (Drow, High Elf, Wood Elf: a cantrip at
//! level 1, a spell at character levels 3 and 5, each cast once per Long Rest without
//! a slot), Fey Ancestry, Keen Senses and Trance.

extern crate nat20_core;

use std::collections::HashSet;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckKind, D20CheckOutcome, RollMode},
        items::equipment::slots::EquipmentSlot,
        proficiency::ProficiencyLevel,
        saving_throw::SavingThrowKind,
        skill::{Skill, SkillSet},
    },
    systems::{self, level_up::LevelUpDecision, time::RestKind, vision},
    test_utils::scenario::{Operator, Scenario},
};
use uom::si::length::foot;

fn elf(scenario: &mut Scenario, lineage: &str, level: u8) {
    scenario
        .spawn_hero("elf", "hero.fighter")
        .species_with(
            "species.elf",
            Some(&format!("subspecies.elf.{lineage}")),
            vec![LevelUpDecision::SkillProficiency(HashSet::from([
                Skill::Insight,
            ]))],
        )
        .level(level)
        .spawn();
}

#[test]
fn an_elf_has_darkvision_60_and_keen_senses() {
    let mut scenario = Scenario::new();
    elf(&mut scenario, "high", 1);
    let entity = scenario.entity("elf");
    assert_eq!(vision::darkvision_feet(&scenario.engine_state, entity), 60);
    let skills = systems::helpers::get_component::<SkillSet>(&scenario.engine_state.world, entity);
    assert_eq!(
        skills.get(&Skill::Insight).proficiency().map(|p| p.level()),
        Some(&ProficiencyLevel::Proficient)
    );
}

#[test]
fn fey_ancestry_and_trance_are_on_the_sheet() {
    let mut scenario = Scenario::new();
    elf(&mut scenario, "wood", 1);
    scenario
        .probe("elf")
        .assert_effect("effect.elf.fey_ancestry")
        .assert_effect("effect.elf.trance");
}

#[test]
fn a_drow_sees_120_feet_in_the_dark_and_knows_dancing_lights() {
    let mut scenario = Scenario::new();
    elf(&mut scenario, "drow", 1);
    let entity = scenario.entity("elf");
    assert_eq!(vision::darkvision_feet(&scenario.engine_state, entity), 120);
    scenario
        .probe("elf")
        .assert_action_available("action.dancing_lights")
        .assert_no_action("action.faerie_fire");
}

#[test]
fn a_wood_elf_has_speed_35_and_knows_druidcraft() {
    let mut scenario = Scenario::new();
    elf(&mut scenario, "wood", 1);
    assert_eq!(scenario.probe("elf").movement_speed().get::<foot>(), 35.0);
    scenario
        .probe("elf")
        .assert_action_available("action.druidcraft");
}

#[test]
fn a_high_elf_knows_prestidigitation() {
    let mut scenario = Scenario::new();
    elf(&mut scenario, "high", 1);
    scenario
        .probe("elf")
        .assert_action_available("action.prestidigitation");
}

#[test]
fn lineage_spells_come_at_levels_3_and_5() {
    for (lineage, third, fifth) in [
        ("drow", "action.faerie_fire", "action.darkness"),
        ("high", "action.detect_magic", "action.misty_step"),
        ("wood", "action.longstrider", "action.pass_without_trace"),
    ] {
        let mut scenario = Scenario::new();
        elf(&mut scenario, lineage, 2);
        scenario
            .probe("elf")
            .assert_no_action(third)
            .assert_no_action(fifth);

        let mut scenario = Scenario::new();
        elf(&mut scenario, lineage, 3);
        scenario
            .probe("elf")
            .assert_action_available(third)
            .assert_no_action(fifth);

        let mut scenario = Scenario::new();
        elf(&mut scenario, lineage, 5);
        scenario
            .probe("elf")
            .assert_action_available(third)
            .assert_action_available(fifth);
    }
}

#[test]
fn a_lineage_spell_is_cast_once_per_long_rest_without_a_slot() {
    let mut scenario = Scenario::new();
    elf(&mut scenario, "high", 3);
    let uses = "resource.elf.high_detect_magic";
    scenario
        .probe("elf")
        .assert_resource(uses, Operator::Equal(1))
        .act("action.detect_magic")
        .context_filter(|context, _| context.spell.as_ref().is_some_and(|spell| !spell.ritual))
        .perform();
    scenario
        .probe("elf")
        .assert_resource(uses, Operator::Equal(0))
        .end_turn();
    // Only the Ritual is left: it spends no use
    assert!(only_rituals_left(&scenario, "elf", "action.detect_magic"));

    scenario.probe("elf").rest(RestKind::Long);
    scenario
        .probe("elf")
        .assert_resource(uses, Operator::Equal(1))
        .assert_action_available("action.detect_magic");
    assert!(!only_rituals_left(&scenario, "elf", "action.detect_magic"));
}

#[test]
fn faerie_fire_outlines_a_creature_that_fails_its_save() {
    let mut scenario = Scenario::new();
    elf(&mut scenario, "drow", 3);
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([5.0, 0.0, 0.0], false)
        .spawn();
    scenario.probe("goblin").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity)),
        D20CheckOutcome::Failure,
    );
    scenario
        .act("elf", "action.faerie_fire")
        .target_entity("goblin")
        .perform();
    scenario
        .probe("goblin")
        .assert_effect("effect.spell.faerie_fire");
    let mode = scenario
        .probe("elf")
        .preview_attack_roll(
            "goblin",
            "action.melee_attack",
            EquipmentSlot::MeleeMainHand,
        )
        .advantage_tracker()
        .roll_mode();
    assert_eq!(mode, RollMode::Advantage);

    // An attacker that can't see the outlined creature gets no Advantage from it
    scenario.probe("elf").apply_effect(vision::BLINDED);
    let mode = scenario
        .probe("elf")
        .preview_attack_roll(
            "goblin",
            "action.melee_attack",
            EquipmentSlot::MeleeMainHand,
        )
        .advantage_tracker()
        .roll_mode();
    assert_eq!(mode, RollMode::Disadvantage);
}

/// Every cast of `action` the creature can still make is a Ritual
fn only_rituals_left(scenario: &Scenario, handle: &str, action: &str) -> bool {
    let available =
        systems::actions::available_actions(&scenario.engine_state, scenario.entity(handle));
    available
        .get(&nat20_core::components::id::ActionId::from(action))
        .is_some_and(|contexts| {
            contexts
                .iter()
                .all(|(context, _)| context.spell.as_ref().is_some_and(|spell| spell.ritual))
        })
}
