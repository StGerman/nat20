//! Ability checks made with a tool (SRD 5.2.1, Equipment, Tools): a creature
//! proficient with the tool adds its Proficiency Bonus, and has Advantage when it
//! is also proficient in the check's skill; the bonus is never added twice
//! (nat20-table's Things design, rule P2).

use hecs::Entity;
use nat20_core::{
    components::{
        ability::{Ability, AbilityScore, AbilityScoreMap},
        d20::{D20CheckDC, D20CheckResult, RollMode},
        id::ItemId,
        modifier::{ModifierMap, ModifierSource},
        proficiency::{Proficiency, ProficiencyLevel},
        saving_throw::SavingThrowKind,
        skill::{Skill, SkillSet},
    },
    engine::{engine_state::EngineState, event::EventKind},
    systems::{self, tools::ToolCheckError},
    test_utils::{creature_builder::CreatureBuilder, fixtures},
};

fn item(id: &str) -> ItemId {
    ItemId::new("nat20_core", format!("item.{id}"))
}

fn skill_dc(skill: Skill) -> D20CheckDC {
    D20CheckDC::Skill {
        skill,
        dc: ModifierMap::from(ModifierSource::Custom("Test tool check".to_string()), 15).evaluate(),
    }
}

/// A level 1 Wizard (Proficiency Bonus 2) with Dexterity 14 and Intelligence 10,
/// carrying Thieves' Tools, proficient with neither the tools nor Sleight of Hand
/// (the Sage Wizard is proficient in Arcana, History, Insight and Investigation)
fn hero() -> (EngineState, Entity) {
    let mut engine_state = fixtures::engine::engine_state();
    let entity = CreatureBuilder::hero("hero.wizard")
        .level(1)
        .spawn(&mut engine_state)
        .id();
    let scores =
        systems::helpers::get_component_mut::<AbilityScoreMap>(&mut engine_state.world, entity);
    scores.set(
        Ability::Dexterity,
        AbilityScore::new(Ability::Dexterity, 14),
    );
    scores.set(
        Ability::Intelligence,
        AbilityScore::new(Ability::Intelligence, 10),
    );
    systems::inventory::add_item(&mut engine_state.world, entity, item("thieves_tools"));
    (engine_state, entity)
}

fn proficient_in(
    engine_state: &mut EngineState,
    entity: Entity,
    skill: Skill,
    level: ProficiencyLevel,
) {
    systems::helpers::get_component_mut::<SkillSet>(&mut engine_state.world, entity)
        .set_proficiency(&skill, Proficiency::new(level, ModifierSource::Base));
}

fn proficient_with_the_tools(engine_state: &mut EngineState, entity: Entity) {
    systems::tools::set_proficient(
        &mut engine_state.world,
        entity,
        item("thieves_tools"),
        ModifierSource::Custom("Test".to_string()),
    );
}

fn tool_check(engine_state: &EngineState, entity: Entity, skill: Skill) -> D20CheckResult {
    systems::tools::check_no_event(
        engine_state,
        entity,
        &item("thieves_tools"),
        &skill_dc(skill),
        None,
    )
    .unwrap()
}

fn roll_mode(result: &D20CheckResult) -> RollMode {
    result.check.advantage_tracker().roll_mode()
}

#[test]
fn the_check_uses_the_tools_ability() {
    let (engine_state, hero) = hero();

    // Nature is an Intelligence skill; Thieves' Tools use Dexterity
    let result = tool_check(&engine_state, hero, Skill::Nature);

    assert_eq!(result.check.ability(), Some(Ability::Dexterity));
    assert_eq!(result.total_modifier(), 2);
    assert_eq!(roll_mode(&result), RollMode::Normal);
}

#[test]
fn proficiency_with_the_tool_adds_the_proficiency_bonus() {
    let (mut engine_state, hero) = hero();
    proficient_with_the_tools(&mut engine_state, hero);

    let result = tool_check(&engine_state, hero, Skill::SleightOfHand);

    assert_eq!(result.total_modifier(), 2 + 2);
    assert_eq!(roll_mode(&result), RollMode::Normal);
}

#[test]
fn proficiency_in_the_skill_too_gives_advantage_and_the_bonus_once() {
    let (mut engine_state, hero) = hero();
    proficient_with_the_tools(&mut engine_state, hero);
    proficient_in(
        &mut engine_state,
        hero,
        Skill::SleightOfHand,
        ProficiencyLevel::Proficient,
    );

    let result = tool_check(&engine_state, hero, Skill::SleightOfHand);

    assert_eq!(result.total_modifier(), 2 + 2);
    assert_eq!(roll_mode(&result), RollMode::Advantage);
    assert_eq!(result.rolls.len(), 2);
}

#[test]
fn expertise_in_the_skill_keeps_its_double_bonus() {
    let (mut engine_state, hero) = hero();
    proficient_with_the_tools(&mut engine_state, hero);
    proficient_in(
        &mut engine_state,
        hero,
        Skill::SleightOfHand,
        ProficiencyLevel::Expertise,
    );

    let result = tool_check(&engine_state, hero, Skill::SleightOfHand);

    assert_eq!(result.total_modifier(), 2 + 4);
    assert_eq!(roll_mode(&result), RollMode::Advantage);
}

#[test]
fn without_the_tool_proficiency_the_skill_gives_no_advantage() {
    let (mut engine_state, hero) = hero();
    proficient_in(
        &mut engine_state,
        hero,
        Skill::SleightOfHand,
        ProficiencyLevel::Proficient,
    );

    let result = tool_check(&engine_state, hero, Skill::SleightOfHand);

    assert_eq!(result.total_modifier(), 2 + 2);
    assert_eq!(roll_mode(&result), RollMode::Normal);
}

#[test]
fn the_tool_proficiency_leaves_the_skill_check_itself_alone() {
    let (mut engine_state, hero) = hero();
    proficient_with_the_tools(&mut engine_state, hero);

    let _ = tool_check(&engine_state, hero, Skill::SleightOfHand);
    let plain = systems::helpers::get_component::<SkillSet>(&engine_state.world, hero)
        .get(&Skill::SleightOfHand)
        .clone();

    assert!(plain.proficiency().is_none());
}

#[test]
fn a_tool_not_carried_is_refused() {
    let (mut engine_state, hero) = hero();
    proficient_with_the_tools(&mut engine_state, hero);
    assert!(systems::inventory::use_up_item(
        &mut engine_state.world,
        hero,
        &item("thieves_tools")
    ));

    assert_eq!(
        systems::tools::check_no_event(
            &engine_state,
            hero,
            &item("thieves_tools"),
            &skill_dc(Skill::SleightOfHand),
            None
        ),
        Err(ToolCheckError::NotCarried(item("thieves_tools")))
    );
}

#[test]
fn an_item_that_is_not_a_tool_is_refused() {
    let (mut engine_state, hero) = hero();
    systems::inventory::add_item(&mut engine_state.world, hero, item("crowbar"));

    assert_eq!(
        systems::tools::check_no_event(
            &engine_state,
            hero,
            &item("crowbar"),
            &skill_dc(Skill::Athletics),
            None
        ),
        Err(ToolCheckError::NotATool(item("crowbar")))
    );
}

#[test]
fn a_saving_throw_is_never_made_with_a_tool() {
    let (engine_state, hero) = hero();
    let save = D20CheckDC::SavingThrow {
        saving_throw: SavingThrowKind::Ability(Ability::Dexterity),
        dc: ModifierMap::from(ModifierSource::Custom("Test save".to_string()), 15).evaluate(),
    };

    assert_eq!(
        systems::tools::check_no_event(&engine_state, hero, &item("thieves_tools"), &save, None),
        Err(ToolCheckError::NotAnAbilityCheck)
    );
}

#[test]
fn the_check_is_logged_as_a_skill_check() {
    let (mut engine_state, hero) = hero();
    proficient_with_the_tools(&mut engine_state, hero);

    let event = systems::tools::check(
        &mut engine_state,
        hero,
        &item("thieves_tools"),
        &skill_dc(Skill::SleightOfHand),
        None,
        Some(ModifierSource::Custom("the lock is rusted".to_string())),
    )
    .unwrap();

    let EventKind::D20CheckPerformed { result, dc, .. } = &event.kind else {
        panic!("a tool check is a D20 check, got {:?}", event.kind);
    };
    assert_eq!(dc, &skill_dc(Skill::SleightOfHand));
    assert_eq!(result.total_modifier(), 2 + 2);
    assert_eq!(
        roll_mode(result),
        RollMode::Advantage,
        "what the caller gave"
    );
}
