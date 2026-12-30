//! A gained level's Hit Points are the character's at once: the current Hit Points rise by what
//! the maximum gained, so a character at full Hit Points is still at full after the level.
//! SRD 5.2.1 names the maximum alone ("add the total to your Hit Point maximum").

use std::collections::HashMap;

use nat20_core::{
    components::{
        ability::Ability,
        damage::DamageType,
        id::FeatId,
        level_up::{ChoiceItem, LevelUpPrompt},
    },
    systems::level_up::{LevelUpDecision, LevelUpSession},
    test_utils::scenario::Scenario,
};

const ASI: &str = "feat.ability_score_improvement";

fn fighter(level: u8) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", "hero.fighter")
        .level(level)
        .spawn();
    scenario
}

/// Levels the fighter once: the class, Ability Score Improvement where a feat is asked with
/// `improve` for it, and otherwise the first options
fn level_up(scenario: &mut Scenario, improve: &HashMap<Ability, u8>) {
    let hero = scenario.entity("hero");
    let engine_state = &mut scenario.engine_state;
    let mut session = LevelUpSession::new(&engine_state.world, hero);
    for _ in 0..30 {
        let Some(prompt) = session.pending_prompts().first().cloned() else {
            break;
        };
        let decision = match &prompt {
            LevelUpPrompt::Choice(spec) if spec.label == "Class" => {
                let class = spec
                    .options
                    .iter()
                    .find(|o| matches!(o, ChoiceItem::Class(id) if id.id() == "class.fighter"));
                let class = class.expect("the fighter's class is offered").clone();
                LevelUpDecision::from_choice(spec.id.clone(), vec![class])
            }
            LevelUpPrompt::Choice(spec) if spec.label == "Feat" => LevelUpDecision::from_choice(
                spec.id.clone(),
                vec![ChoiceItem::Feat(FeatId::new("nat20_core", ASI))],
            ),
            LevelUpPrompt::Choice(spec) => LevelUpDecision::from_choice(
                spec.id.clone(),
                spec.options
                    .iter()
                    .take(spec.picks as usize)
                    .cloned()
                    .collect(),
            ),
            LevelUpPrompt::AbilityScoreImprovement { .. } => {
                LevelUpDecision::AbilityScoreImprovement(improve.clone())
            }
            LevelUpPrompt::SkillProficiency {
                skills, choices, ..
            } => LevelUpDecision::SkillProficiency(
                skills.iter().take(*choices as usize).cloned().collect(),
            ),
            LevelUpPrompt::ReplaceSpells { .. } => {
                LevelUpDecision::ReplaceSpells { spells: vec![] }
            }
            LevelUpPrompt::ReplaceFeat { choice, .. } => LevelUpDecision::ReplaceFeat {
                choice: choice.clone(),
                feat: None,
            },
            LevelUpPrompt::AbilityScores(..) => panic!("ability scores asked after level 1"),
        };
        session
            .advance(engine_state, &decision)
            .unwrap_or_else(|e| panic!("{prompt:?} refused {decision:?}: {e:?}"));
    }
    assert!(session.is_complete(), "{:?}", session.pending_prompts());
}

fn hit_points(scenario: &mut Scenario) -> (u32, u32) {
    let hero = scenario.probe("hero");
    (hero.hp(), hero.max_hp())
}

#[test]
fn a_character_at_full_hit_points_is_at_full_after_a_level() {
    let mut scenario = fighter(1);
    let (before, max_before) = hit_points(&mut scenario);
    assert_eq!(before, max_before, "a new character stands whole");

    level_up(&mut scenario, &HashMap::new());

    let (after, max_after) = hit_points(&mut scenario);
    assert!(max_after > max_before, "{max_before} to {max_after}");
    assert_eq!(after, max_after);
}

#[test]
fn a_hurt_character_gains_what_the_level_gave_and_no_more() {
    let mut scenario = fighter(1);
    scenario.probe("hero").damage(5, DamageType::default());
    let (before, max_before) = hit_points(&mut scenario);
    assert_eq!(before, max_before - 5);

    level_up(&mut scenario, &HashMap::new());

    let (after, max_after) = hit_points(&mut scenario);
    assert_eq!(after - before, max_after - max_before);
    assert_eq!(after, max_after - 5);
}

#[test]
fn a_character_at_0_hit_points_stays_down_through_a_level() {
    let mut scenario = fighter(1);
    let (whole, max_before) = hit_points(&mut scenario);
    scenario.probe("hero").damage(whole, DamageType::default());
    assert_eq!(scenario.probe("hero").hp(), 0);

    level_up(&mut scenario, &HashMap::new());

    let (after, max_after) = hit_points(&mut scenario);
    assert!(max_after > max_before);
    assert_eq!(after, 0);
}

/// A level's Ability Score Improvement that raises Constitution raises the Hit Points of
/// every level gained: those come with the level too
#[test]
fn the_hit_points_a_higher_constitution_gives_at_a_level_come_at_once() {
    let mut scenario = fighter(3);
    let (before, max_before) = hit_points(&mut scenario);
    assert_eq!(before, max_before);

    level_up(&mut scenario, &HashMap::from([(Ability::Constitution, 2)]));

    let mut plain = fighter(3);
    level_up(&mut plain, &HashMap::from([(Ability::Charisma, 2)]));
    let (after, max_after) = hit_points(&mut scenario);
    assert_eq!(max_after, plain.probe("hero").max_hp() + 4);
    assert_eq!(after, max_after);
}
