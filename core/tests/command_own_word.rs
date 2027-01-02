//! Command with a word of the caster's own (nat20-table decision 0188, rules W1 to W5), which the
//! SRD's five don't offer: one word, one save, one turn, and whoever reads it plays that turn.

extern crate nat20_core;

use std::collections::HashSet;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action_builder::{ActionBuilder, ActionBuilderError},
        activity::{Activity, ActivityError},
        ai::AIController,
        d20::{D20CheckKind, D20CheckOutcome},
        effects::compelled::CompulsionEnd,
        id::{ActionId, SpeciesId, SpellId},
        items::equipment::slots::EquipmentSlot,
        rng,
        saving_throw::SavingThrowKind,
        spells::spellbook::{GrantedSpellSource, SpellSource},
    },
    engine::{
        action_prompt::{ActionDecisionKind, ActionError, ActionPrompt, ActionPromptKind},
        command::{Command, CommandError, InventoryCommand, InventoryCommandError},
        event::EventKind,
    },
    registry::ai::RandomController,
    systems::{
        self,
        actions::ActionUsabilityError,
        compelled::{self, WordsError},
    },
    test_utils::{players::GUEST, scenario::Scenario},
};
use rstest::rstest;

const COMMAND: &str = "action.command";
const SUGGESTION: &str = "action.suggestion";
const OWN_WORD: &str = "variant.command.word";
const HELD: &str = "effect.spell.command.word";
const SECOND_WIND: &str = "action.fighter.second_wind";
const MELEE: &str = "action.melee_attack";
const WISDOM_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));

/// The caster, who is a player's, and a target of nobody's 20 feet off who fails the save, in a
/// fight on the caster's turn
fn fight() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("caster", "hero.fighter")
        .level(1)
        .owner(Some(GUEST))
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("target", "hero.fighter")
        .level(1)
        .position([6.0, 0.0, 0.0], true)
        .spawn();
    let caster = scenario.entity("caster");
    for (spell, level) in [("spell.command", 1), ("spell.suggestion", 2)] {
        systems::spells::add_spell(
            &mut scenario.engine_state,
            caster,
            &SpellId::from(spell),
            &SpellSource::Granted {
                source: GrantedSpellSource::Species(SpeciesId::from("species.dragonborn")),
                level,
            },
        )
        .unwrap();
    }
    scenario
        .probe("target")
        .d20_force_outcome(WISDOM_SAVE, D20CheckOutcome::Failure);
    scenario
        .encounter()
        .initiative_order(vec!["caster", "target"])
        .build();
    scenario
}

fn cast(
    scenario: &mut Scenario,
    spell: &str,
    variant: Option<&str>,
    words: Option<&str>,
) -> Result<(), ActionBuilderError> {
    let (caster, target) = (scenario.entity("caster"), scenario.entity("target"));
    let engine_state = &mut scenario.engine_state;
    let mut builder = ActionBuilder::available(engine_state, caster);
    builder.action(engine_state, &spell.into());
    if let Some(variant) = variant {
        builder.variant(&engine_state.world, &variant.into());
    }
    builder.target_entity(engine_state, target);
    if let Some(words) = words {
        builder.words(words);
    }
    builder.perform(engine_state)?;
    for _ in 0..10 {
        scenario.update(0.5);
    }
    Ok(())
}

fn refusal(result: Result<(), ActionBuilderError>) -> WordsError {
    match result {
        Err(ActionBuilderError::Activity(ActivityError::ActionError(ActionError::Usability(
            ActionUsabilityError::Words(error),
        )))) => error,
        other => panic!("{other:?}"),
    }
}

fn speak(scenario: &mut Scenario, word: &str) {
    cast(scenario, COMMAND, Some(OWN_WORD), Some(word)).unwrap();
}

/// The target's turn, told `word`
fn told(word: &str) -> Scenario {
    let mut scenario = fight();
    speak(&mut scenario, word);
    scenario.probe("caster").end_turn();
    scenario
}

fn word_kept(scenario: &Scenario) -> Option<String> {
    compelled::compelled(&scenario.engine_state.world, scenario.entity("target"))
        .and_then(|compelled| compelled.words)
}

fn can_take(scenario: &Scenario, who: &str, action: &str) -> bool {
    systems::actions::available_actions(&scenario.engine_state, scenario.entity(who))
        .contains_key(&ActionId::from(action))
}

fn saves(scenario: &Scenario) -> usize {
    let target = scenario.entity("target");
    let events = scenario.engine_state.event_log.events.iter();
    events
        .filter(|event| {
            matches!(&event.kind, EventKind::D20CheckResolved { actor, .. } if actor.id() == target)
        })
        .count()
}

fn why_over(scenario: &Scenario) -> Vec<CompulsionEnd> {
    let events = scenario.engine_state.event_log.events.iter();
    events
        .filter_map(|event| match &event.kind {
            EventKind::CompulsionEnded { effect, reason, .. } if *effect == HELD.into() => {
                Some(*reason)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn it_is_one_word_said_with_the_cast_or_the_cast_is_refused_and_spends_nothing() {
    let mut scenario = fight();
    for (words, count) in [
        (None, 0),
        (Some(""), 0),
        (Some("  "), 0),
        (Some("sit down"), 2),
    ] {
        let refused = cast(&mut scenario, COMMAND, Some(OWN_WORD), words);
        assert_eq!(refusal(refused), WordsError::NotOneWord(count), "{words:?}");
    }
    // Nor do the five take words, nor an action that lays no hold
    let refused = cast(
        &mut scenario,
        COMMAND,
        Some("variant.command.halt"),
        Some("sit"),
    );
    assert_eq!(refusal(refused), WordsError::NotTold);
    assert!(compelled::may_say(&MELEE.into(), None, Some("sit")).is_err());
    assert!(can_take(&scenario, "caster", COMMAND));

    speak(&mut scenario, " Sing! ");
    assert_eq!(word_kept(&scenario).as_deref(), Some("Sing!"));
    assert!(!can_take(&scenario, "caster", COMMAND));
}

#[test]
fn with_the_wrong_words_nobody_takes_a_step_toward_one_out_of_reach() {
    for (course, steps) in [(TOO_LONG, false), ("Go home.", true)] {
        let mut scenario = fight();
        // Farther than the spell reaches
        scenario.probe("target").teleport([15.0, 0.0, 0.0]);
        let result = cast(&mut scenario, SUGGESTION, None, Some(course));
        if steps {
            result.unwrap();
        } else {
            assert_eq!(refusal(result), WordsError::TooManyWords(26));
            scenario.update(1.0);
        }
        assert_eq!(scenario.position("caster").x > 0.1, steps);
    }
}

#[test]
fn an_ai_that_casts_it_picks_one_of_the_five() {
    rng::seed(1);
    let mut scenario = fight();
    scenario
        .spawn_monster("foe", "monster.goblin_warrior")
        .position([0.0, 0.0, 6.0], true)
        .spawn();
    let encounter = scenario.encounter_id.unwrap();
    systems::combat::end_encounter(&mut scenario.engine_state, &encounter);
    scenario
        .encounter()
        .initiative_order(vec!["caster", "foe"])
        .build();
    let caster = scenario.entity("caster");
    let prompt = ActionPrompt::new(ActionPromptKind::Action { actor: caster });
    let spoken: HashSet<String> = (0..400)
        .map(|_| {
            // It would have picked a cast that is refused otherwise, and lost its turn to it
            RandomController
                .decide(&mut scenario.engine_state, &prompt, caster)
                .expect("something to do")
        })
        .filter_map(|activity| match activity {
            Activity::Act { action } | Activity::MoveAndAct { action, .. } => match action.kind {
                ActionDecisionKind::Action { action } if action.action_id == COMMAND.into() => {
                    action.variant
                }
                _ => None,
            },
            _ => None,
        })
        .map(|variant| variant.to_string())
        .collect();
    assert!(spoken.len() > 1, "{spoken:?}");
    assert!(!spoken.iter().any(|variant| variant.ends_with(OWN_WORD)));
}

#[test]
fn a_made_save_leaves_nothing_of_it() {
    let mut scenario = fight();
    scenario
        .probe("target")
        .d20_force_outcome(WISDOM_SAVE, D20CheckOutcome::Success);
    speak(&mut scenario, "Sing");
    scenario.probe("target").assert_no_effect(HELD);
}

#[test]
fn it_holds_for_the_next_turn_alone_and_is_not_saved_against_again() {
    let mut scenario = told("Sing");
    let target = scenario.entity("target");
    assert_eq!(saves(&scenario), 1);
    assert!(compelled::driven(&scenario.engine_state, target).is_some());
    assert!(compelled::owes_resist(&scenario.engine_state, target).is_none());
    assert_eq!(
        compelled::decided_by(&scenario.engine_state, target),
        scenario.entity("caster")
    );
    scenario.probe("target").end_turn();
    scenario.probe("target").assert_no_effect(HELD);
    assert_eq!(saves(&scenario), 1);
    assert_eq!(why_over(&scenario), [CompulsionEnd::RanOut]);
}

#[test]
fn on_that_turn_it_walks_freely_and_harms_nobody_and_spends_nothing() {
    let mut scenario = told("Sing");
    assert!(can_take(&scenario, "target", "action.dash"));
    assert!(can_take(&scenario, "target", "action.dodge"));
    scenario.probe("target").assert_has_action(SECOND_WIND);
    for refused in [MELEE, SECOND_WIND] {
        assert!(!can_take(&scenario, "target", refused), "{refused}");
    }
    // Nearer to the caster or farther, it is all one
    for x in [4.0, 7.0] {
        scenario.movement("target", [x, 0.0, 0.0]);
        let at = scenario.position("target").x;
        assert!((at - x).abs() < 0.3, "{at} is not {x}");
    }
}

#[test]
fn it_parts_with_nothing() {
    let mut scenario = told("Strip");
    let entity = scenario.entity("target");
    let slot = EquipmentSlot::MeleeMainHand;
    let expected = scenario.probe("target").equipped_item(&slot).unwrap();
    let refused = Command::Inventory(InventoryCommand::Drop {
        entity,
        item: slot.into(),
        expected,
    })
    .apply(&mut scenario.engine_state);
    assert!(matches!(
        refused,
        Err(CommandError::Inventory(InventoryCommandError::Compelled))
    ));
}

#[test]
fn let_go_it_leaves_the_rest_of_the_turn_and_the_cast_is_spent() {
    let mut scenario = told("Die");
    scenario.movement("target", [5.0, 0.0, 0.0]);
    let target = scenario.entity("target");
    compelled::release(&mut scenario.engine_state, target, CompulsionEnd::Released);
    scenario.probe("target").assert_no_effect(HELD);
    assert_eq!(why_over(&scenario), [CompulsionEnd::Released]);
    assert!(!compelled::holds(&scenario.engine_state, target));
    scenario.probe("target").teleport([1.5, 0.0, 0.0]);
    for action in [MELEE, SECOND_WIND] {
        assert!(can_take(&scenario, "target", action), "{action}");
    }
    assert_eq!(scenario.probe("caster").resource("resource.action"), 0);
}

#[test]
fn letting_go_does_not_end_one_of_the_five() {
    let mut scenario = fight();
    cast(&mut scenario, COMMAND, Some("variant.command.halt"), None).unwrap();
    let target = scenario.entity("target");
    compelled::release(&mut scenario.engine_state, target, CompulsionEnd::Released);
    scenario
        .probe("target")
        .assert_effect("effect.spell.command.halt");
}

#[test]
fn an_ai_has_it_stand_still() {
    let scenario = told("Sing");
    let target = scenario.entity("target");
    assert!(compelled::leaves_no_choice(&scenario.engine_state, target));
    assert!(compelled::decide(&scenario.engine_state, target).is_none());
}

#[rstest]
#[case(Some("Go home and sleep."), Ok(()))]
#[case(None, Ok(()))]
#[case(Some(TOO_LONG), Err(WordsError::TooManyWords(26)))]
fn a_suggestion_takes_its_course_with_the_cast_too(
    #[case] course: Option<&str>,
    #[case] expected: Result<(), WordsError>,
) {
    let mut scenario = fight();
    let result = cast(&mut scenario, SUGGESTION, None, course);
    match expected {
        Ok(()) => {
            result.unwrap();
            assert_eq!(word_kept(&scenario).as_deref(), course);
        }
        Err(error) => assert_eq!(refusal(result), error),
    }
}

const TOO_LONG: &str = "go go go go go go go go go go go go go go go go go go go go go go go go go \
                        go";
