//! The Wizard's spellbook (SRD 5.2.1, Spellcasting): it holds more spells than she prepares, each
//! level writes two more into it, and she prepares from it; the Evoker's Evocation Savant
//! writes two of the Evocation school beside them.

extern crate nat20_core;

use std::collections::HashSet;

use nat20_core::{
    components::{
        class::ClassAndSubclass,
        id::{ClassId, ResourceId, SpellId, SubclassId},
        level_up::{ChoiceItem, ChoiceSpec, LevelUpPrompt},
        modifier::ModifierSource,
        resource::{
            ResourceAmount, ResourceBudgetKind, ResourceMap, ResourceMergeOperation,
            ResourceMergePolicy,
        },
        spells::{spell::MagicSchool, spellbook::Spellbook},
    },
    registry::registry::SpellsRegistry,
    systems::{
        self,
        level_up::{LevelUpDecision, LevelUpPromptError, LevelUpSession},
    },
    test_utils::scenario::Scenario,
};
use rstest::rstest;

const BOOK: &str = "choice.spellbook";
const SAVANT: &str = "choice.evocation_savant";
const READY: &str = "choice.spells";

fn spell(id: &str) -> SpellId {
    SpellId::new("nat20_core", format!("spell.{id}"))
}

fn wizard(level: u8) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(level)
        .faction("faction.players")
        .spawn();
    scenario
}

/// What the book holds, and which of it she has ready
fn written_and_ready(scenario: &Scenario) -> (HashSet<SpellId>, HashSet<SpellId>) {
    let world = &scenario.engine_state.world;
    let book = systems::helpers::get_component::<Spellbook>(world, scenario.entity("wizard"));
    let class = ClassAndSubclass {
        class: ClassId::from("class.wizard"),
        subclass: None,
    };
    let chosen = &book.class_state(&class).expect("a Wizard").selections;
    (
        chosen.learned_spells.iter().cloned().collect(),
        chosen.prepared_spells.iter().cloned().collect(),
    )
}

/// Her next level, opened
fn next_level(scenario: &mut Scenario) -> LevelUpSession {
    let world = &scenario.engine_state.world;
    let mut session = LevelUpSession::new(world, scenario.entity("wizard"));
    let class = ChoiceItem::Class(ClassId::from("class.wizard"));
    session
        .advance(
            &mut scenario.engine_state,
            &LevelUpDecision::single_choice(class),
        )
        .unwrap();
    session
}

fn choose(
    scenario: &mut Scenario,
    session: &mut LevelUpSession,
    choice: &str,
    spells: &[&str],
) -> Result<(), LevelUpPromptError> {
    let class = ClassId::from("class.wizard");
    let spells = spells.iter().map(|id| spell(id)).collect();
    let decision = LevelUpDecision::spells(choice, &class, &None, spells);
    session.advance(&mut scenario.engine_state, &decision)
}

fn asked<'a>(session: &'a LevelUpSession, choice: &str) -> Option<&'a ChoiceSpec> {
    session.pending_prompts().iter().find_map(|p| match p {
        LevelUpPrompt::Choice(spec) if spec.id == choice => Some(spec),
        _ => None,
    })
}

fn options(session: &LevelUpSession, choice: &str) -> HashSet<SpellId> {
    let spec = asked(session, choice).unwrap_or_else(|| panic!("{choice} is not asked"));
    spec.options
        .iter()
        .filter_map(|item| match item {
            ChoiceItem::Spell(id, _) => Some(id.clone()),
            _ => None,
        })
        .collect()
}

#[rstest]
#[case(1, 6, 4)]
#[case(2, 8, 5)]
// The Evoker's two for free from level 3
#[case(3, 12, 6)]
#[case(4, 14, 7)]
fn the_book_holds_more_than_she_prepares(
    #[case] level: u8,
    #[case] written: usize,
    #[case] ready: usize,
) {
    let (book, prepared) = written_and_ready(&wizard(level));
    assert_eq!((book.len(), prepared.len()), (written, ready));
    assert!(prepared.is_subset(&book));
}

#[test]
fn a_level_writes_two_spells_and_then_prepares_one_from_the_book() {
    let mut scenario = wizard(1);
    let mut session = next_level(&mut scenario);
    assert_eq!(asked(&session, BOOK).expect("two for the book").picks, 2);
    assert!(asked(&session, READY).is_none(), "asked before the book");
    let offered = options(&session, BOOK);
    // Neither what she has written, nor a level she has no slots for, nor a cantrip
    for id in ["shield", "shatter", "light"] {
        assert!(!offered.contains(&spell(id)), "{id}");
    }

    choose(&mut scenario, &mut session, BOOK, &["sleep", "alarm"]).unwrap();
    let (book, ready) = written_and_ready(&scenario);
    assert_eq!((book.len(), ready.len()), (8, 4));
    assert!(book.contains(&spell("sleep")) && !ready.contains(&spell("sleep")));

    assert_eq!(asked(&session, READY).expect("one to prepare").picks, 1);
    assert_eq!(options(&session, READY), &book - &ready);
    let refused = choose(&mut scenario, &mut session, READY, &["charm_person"]);
    assert!(
        matches!(refused, Err(LevelUpPromptError::InvalidDecision { .. })),
        "{refused:?}"
    );
    choose(&mut scenario, &mut session, READY, &["sleep"]).unwrap();
    assert!(written_and_ready(&scenario).1.contains(&spell("sleep")));
}

/// Two levels of Cleric beside them give a level 3 Wizard slots of level 3, and still nothing
/// above level 2 for free
#[test]
fn evocation_savant_gives_nothing_above_level_2_whatever_slots_she_has() {
    let mut scenario = wizard(2);
    let entity = scenario.entity("wizard");
    let third = ResourceAmount::Tiered { tier: 3, amount: 2 };
    systems::helpers::get_component_mut::<ResourceMap>(&mut scenario.engine_state.world, entity)
        .add(
            ResourceId::new("nat20_core", "resource.spell_slot"),
            ResourceBudgetKind::from_amount(&third, ModifierSource::Base),
            &ResourceMergePolicy {
                current_uses: ResourceMergeOperation::Replace,
                max_uses: ResourceMergeOperation::Replace,
            },
        )
        .unwrap();
    let mut session = next_level(&mut scenario);
    let evoker = SubclassId::from("subclass.wizard.evoker");
    session
        .advance(
            &mut scenario.engine_state,
            &LevelUpDecision::single_choice(ChoiceItem::Subclass(evoker)),
        )
        .unwrap();
    assert!(options(&session, BOOK).contains(&spell("fireball")));
    let offered = options(&session, SAVANT);
    assert!(offered.contains(&spell("shatter")) && !offered.contains(&spell("fireball")));
}

#[test]
fn evocation_savant_writes_two_evocations_she_can_prepare_at_once() {
    let mut scenario = wizard(2);
    let mut session = next_level(&mut scenario);
    let evoker = SubclassId::from("subclass.wizard.evoker");
    session
        .advance(
            &mut scenario.engine_state,
            &LevelUpDecision::single_choice(ChoiceItem::Subclass(evoker)),
        )
        .unwrap();
    assert_eq!(asked(&session, SAVANT).expect("two for free").picks, 2);
    let offered = options(&session, SAVANT);
    for id in &offered {
        let spell = SpellsRegistry::get(id).unwrap();
        assert_eq!(spell.school(), MagicSchool::Evocation, "{id}");
        assert!((1..=2).contains(&spell.base_level()), "{id}");
    }
    assert!(!offered.contains(&spell("magic_missile")), "in the book");

    // A spell written in one of the two choices is gone from the other
    choose(
        &mut scenario,
        &mut session,
        BOOK,
        &["shatter", "invisibility"],
    )
    .unwrap();
    assert!(!options(&session, SAVANT).contains(&spell("shatter")));
    // The one for free comes before what is prepared, and can be prepared at once
    let order: Vec<&str> = session
        .pending_prompts()
        .iter()
        .filter_map(|p| match p {
            LevelUpPrompt::Choice(spec) => Some(spec.id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(order, [SAVANT, READY]);
    let picks = ["scorching_ray", "thunderwave"];
    choose(&mut scenario, &mut session, SAVANT, &picks).unwrap();
    choose(&mut scenario, &mut session, READY, &["scorching_ray"]).unwrap();
    let (book, ready) = written_and_ready(&scenario);
    assert_eq!((book.len(), ready.len()), (12, 6));
    assert!(ready.contains(&spell("scorching_ray")) && !ready.contains(&spell("thunderwave")));
}
