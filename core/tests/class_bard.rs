//! The Bard, levels 1 to 4, with the College of Lore (SRD 5.2.1): Bardic
//! Inspiration, Spellcasting, Expertise, Jack of All Trades, Bonus
//! Proficiencies and Cutting Words. What the held die and Cutting Words do to a
//! roll is tested on the kit, in `after_the_roll.rs`.

extern crate nat20_core;

use std::collections::HashSet;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckDC, D20CheckResult, RollMode},
        id::{ClassId, ItemId, SubclassId},
        level_up::{ChoiceItem, LevelUpPrompt},
        modifier::{ModifierMap, ModifierSource},
        proficiency::ProficiencyLevel,
        resource::RechargeRule,
        saving_throw::SavingThrowKind,
        skill::{Skill, SkillSet},
    },
    systems::{
        self,
        level_up::{LevelUpDecision, LevelUpSession},
        time::RestKind,
    },
    test_utils::scenario::{Operator, Scenario},
};

const INSPIRE: &str = "action.bard.bardic_inspiration";
const USES: &str = "resource.bard.bardic_inspiration";
const SLOT: &str = "resource.spell_slot";

fn bard(level: u8) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("bard", "hero.bard")
        .level(level)
        .faction("faction.players")
        .spawn();
    scenario
}

fn proficiency(scenario: &Scenario, skill: Skill) -> Option<ProficiencyLevel> {
    systems::helpers::get_component::<SkillSet>(
        &scenario.engine_state.world,
        scenario.entity("bard"),
    )
    .get(&skill)
    .proficiency()
    .map(|proficiency| *proficiency.level())
}

/// The bard's check with `skill`
fn check(scenario: &Scenario, skill: Skill) -> D20CheckResult {
    systems::d20::check_no_event(
        &scenario.engine_state,
        scenario.entity("bard"),
        &skill_dc(skill),
        None,
    )
}

fn skill_dc(skill: Skill) -> D20CheckDC {
    D20CheckDC::Skill {
        skill,
        dc: ModifierMap::from(ModifierSource::Custom("Test check".to_string()), 10).evaluate(),
    }
}

/// A session for the bard's next level, with the class already chosen
fn next_level(scenario: &mut Scenario) -> LevelUpSession {
    let bard = scenario.entity("bard");
    let mut session = LevelUpSession::new(&scenario.engine_state.world, bard);
    session
        .advance(
            &mut scenario.engine_state,
            &LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::from("class.bard"))),
        )
        .unwrap();
    session
}

/// The skills the session's skill prompt offers
fn offered(session: &LevelUpSession) -> HashSet<Skill> {
    session
        .pending_prompts()
        .iter()
        .find_map(|prompt| match prompt {
            LevelUpPrompt::SkillProficiency { skills, .. } => Some(skills.clone()),
            _ => None,
        })
        .expect("a skill prompt")
}

#[test]
fn a_level_1_bard_has_the_srd_numbers() {
    let mut scenario = bard(1);
    // 8 + 1 (Constitution 12)
    assert_eq!(scenario.probe("bard").max_hp(), 9);
    // Leather Armor 11 + Dexterity 2
    assert_eq!(scenario.probe("bard").armor_class(), 13);
    scenario
        .probe("bard")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2))
        // Charisma 17
        .assert_resource(USES, Operator::Equal(3))
        .assert_has_action(INSPIRE)
        .assert_no_action("action.bard.cutting_words")
        .assert_action_available("action.healing_word")
        .assert_action_available("action.minor_illusion");
}

#[test]
fn a_bard_knows_the_three_instruments_she_chose() {
    let scenario = bard(1);
    let world = &scenario.engine_state.world;
    let bard = scenario.entity("bard");
    for (instrument, known) in [
        ("item.lute", true),
        ("item.flute", true),
        ("item.drum", true),
        ("item.viol", false),
    ] {
        assert_eq!(
            systems::tools::is_proficient(world, bard, &ItemId::from(instrument)),
            known,
            "{instrument}"
        );
    }
}

#[test]
fn a_level_2_bard_has_expertise_in_two_skills() {
    let scenario = bard(2);
    for (skill, level) in [
        (Skill::Performance, ProficiencyLevel::Expertise),
        (Skill::Persuasion, ProficiencyLevel::Expertise),
        (Skill::Stealth, ProficiencyLevel::Proficient),
    ] {
        assert_eq!(proficiency(&scenario, skill), Some(level), "{skill:?}");
    }
    // Charisma 17 and twice the Proficiency Bonus
    assert_eq!(check(&scenario, Skill::Performance).total_modifier(), 3 + 4);
}

#[test]
fn the_expertise_prompt_offers_only_the_bards_skills() {
    let mut scenario = bard(1);
    let session = next_level(&mut scenario);
    // The Bard's three and the Soldier's two; Jack of All Trades makes none of the
    // others hers
    assert_eq!(
        offered(&session),
        HashSet::from([
            Skill::Athletics,
            Skill::Intimidation,
            Skill::Performance,
            Skill::Persuasion,
            Skill::Stealth,
        ])
    );
}

#[test]
fn jack_of_all_trades_adds_half_the_bonus_to_a_skill_she_lacks() {
    // Medicine is a Wisdom skill, and hers is 10
    let before = bard(1);
    assert_eq!(check(&before, Skill::Medicine).total_modifier(), 0);

    let after = bard(2);
    assert_eq!(check(&after, Skill::Medicine).total_modifier(), 1);
    // Dexterity 15 and the whole bonus, not one and a half
    assert_eq!(check(&after, Skill::Stealth).total_modifier(), 2 + 2);
}

#[test]
fn jack_of_all_trades_leaves_initiative_and_saving_throws_alone() {
    let scenario = bard(2);
    assert_eq!(proficiency(&scenario, Skill::Initiative), None);
    let save = D20CheckDC::SavingThrow {
        saving_throw: SavingThrowKind::Ability(Ability::Wisdom),
        dc: ModifierMap::from(ModifierSource::Custom("Test save".to_string()), 10).evaluate(),
    };
    let result =
        systems::d20::check_no_event(&scenario.engine_state, scenario.entity("bard"), &save, None);
    assert_eq!(result.total_modifier(), 0);
}

#[test]
fn half_a_proficiency_gives_no_advantage_with_a_tool() {
    let mut scenario = bard(2);
    let bard = scenario.entity("bard");
    let tools = ItemId::from("item.thieves_tools");
    let world = &mut scenario.engine_state.world;
    systems::inventory::add_item(world, bard, tools.clone());
    systems::tools::set_proficient(
        world,
        bard,
        tools.clone(),
        ModifierSource::Custom("Test".to_string()),
    );
    let result = systems::tools::check_no_event(
        &scenario.engine_state,
        bard,
        &tools,
        &skill_dc(Skill::SleightOfHand),
        None,
    )
    .unwrap();
    // The tool's whole Proficiency Bonus replaces the half
    assert_eq!(result.total_modifier(), 2 + 2);
    assert_eq!(
        result.check.advantage_tracker().roll_mode(),
        RollMode::Normal
    );
}

#[test]
fn college_of_lore_gives_three_skills_and_cutting_words() {
    let mut scenario = bard(3);
    for skill in [Skill::History, Skill::Insight, Skill::Perception] {
        assert_eq!(
            proficiency(&scenario, skill),
            Some(ProficiencyLevel::Proficient),
            "{skill:?}"
        );
    }
    assert_eq!(
        proficiency(&scenario, Skill::Performance),
        Some(ProficiencyLevel::Expertise)
    );
    scenario
        .probe("bard")
        .assert_has_action("action.bard.cutting_words");
}

#[test]
fn bonus_proficiencies_offers_only_skills_she_lacks() {
    let mut scenario = bard(2);
    let mut session = next_level(&mut scenario);
    session
        .advance(
            &mut scenario.engine_state,
            &LevelUpDecision::single_choice(ChoiceItem::Subclass(SubclassId::from(
                "subclass.bard.college_of_lore",
            ))),
        )
        .unwrap();
    let skills = offered(&session);
    // All eighteen but the five she has; half a Proficiency Bonus is not one
    assert_eq!(skills.len(), 18 - 5);
    assert!(!skills.contains(&Skill::Performance));
    assert!(skills.contains(&Skill::Medicine));

    // A skill she has is refused, so her Expertise is never written over
    assert!(
        session
            .advance(
                &mut scenario.engine_state,
                &LevelUpDecision::SkillProficiency(HashSet::from([
                    Skill::Performance,
                    Skill::Medicine,
                    Skill::Nature,
                ])),
            )
            .is_err()
    );
}

#[test]
fn a_level_4_bard_raises_charisma_and_inspires_once_more() {
    let mut scenario = bard(4);
    // Charisma 19
    scenario
        .probe("bard")
        .assert_resource(USES, Operator::Equal(4))
        .assert_resource_tiered(SLOT, 1, Operator::Equal(4))
        .assert_resource_tiered(SLOT, 2, Operator::Equal(3))
        .assert_action_available("action.invisibility")
        .assert_action_available("action.dancing_lights");
}

#[test]
fn spent_inspiration_comes_back_on_a_long_rest_only() {
    let mut scenario = bard(1);
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .faction("faction.players")
        .position([2.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .probe("bard")
        .act(INSPIRE)
        .target_entity("fighter")
        .perform();
    scenario
        .probe("bard")
        .assert_resource(USES, Operator::Equal(2));

    let bard = scenario.entity("bard");
    for (rest, uses) in [(RestKind::Short, 2), (RestKind::Long, 3)] {
        systems::resources::recharge(
            &mut scenario.engine_state.world,
            bard,
            &RechargeRule::Rest(rest),
        );
        scenario
            .probe("bard")
            .assert_resource(USES, Operator::Equal(uses));
    }
}

#[test]
fn a_bard_replaces_one_spell_a_level() {
    let mut scenario = bard(1);
    let session = next_level(&mut scenario);
    let replacements = session
        .pending_prompts()
        .iter()
        .find_map(|prompt| match prompt {
            LevelUpPrompt::ReplaceSpells { replacements, .. } => Some(*replacements),
            _ => None,
        });
    assert_eq!(replacements, Some(1));
}
