//! What a new level lets a spellcaster swap (SRD 5.2.1, "Changing Your Prepared
//! Spells" and "Cantrips"): one spell and one cantrip for a Bard, a Sorcerer and a
//! Warlock, one cantrip for a Cleric and a Druid.

extern crate nat20_core;

use nat20_core::{
    components::{
        id::{ClassId, SpellId},
        level_up::{ChoiceItem, LevelUpPrompt},
        resource::ResourceMap,
        spells::spellbook::Spellbook,
    },
    systems::{
        self,
        level_up::{LevelUpDecision, LevelUpPromptError, LevelUpSession},
    },
    test_utils::scenario::Scenario,
};
use rstest::rstest;

fn spell(id: &str) -> SpellId {
    SpellId::new("nat20_core", format!("spell.{id}"))
}

/// A hero of `class` at `level`, called "hero"
fn hero(class: &str, level: u8) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", &format!("hero.{class}"))
        .level(level)
        .faction("faction.players")
        .spawn();
    scenario
}

/// The hero's next level in `class`, opened
fn next_level(scenario: &mut Scenario, class: &str) -> LevelUpSession {
    let hero = scenario.entity("hero");
    let mut session = LevelUpSession::new(&scenario.engine_state.world, hero);
    let class = ClassId::new("nat20_core", format!("class.{class}"));
    advance(
        scenario,
        &mut session,
        &LevelUpDecision::single_choice(ChoiceItem::Class(class)),
    )
    .unwrap();
    session
}

fn advance(
    scenario: &mut Scenario,
    session: &mut LevelUpSession,
    decision: &LevelUpDecision,
) -> Result<(), LevelUpPromptError> {
    session.advance(&mut scenario.engine_state, decision)
}

/// Each old spell for a new one
fn swap(pairs: &[(&str, &str)]) -> LevelUpDecision {
    LevelUpDecision::ReplaceSpells {
        spells: pairs.iter().map(|(o, n)| (spell(o), spell(n))).collect(),
    }
}

/// What the session's swap gives up and takes, and how many spells and cantrips it allows
fn offered(session: &LevelUpSession) -> Option<(Vec<SpellId>, Vec<SpellId>, u8, u8)> {
    session.pending_prompts().iter().find_map(|p| match p {
        LevelUpPrompt::ReplaceSpells {
            spells,
            options,
            replacements,
            cantrips,
            ..
        } => Some((spells.clone(), options.clone(), *replacements, *cantrips)),
        _ => None,
    })
}

fn can_cast(scenario: &Scenario, id: &str) -> bool {
    let world = &scenario.engine_state.world;
    let hero = scenario.entity("hero");
    let resources = systems::helpers::get_component::<ResourceMap>(world, hero);
    systems::helpers::get_component::<Spellbook>(world, hero)
        .all_castable_spells(&resources)
        .iter()
        .any(|(known, _)| *known == spell(id))
}

#[rstest]
#[case("bard", Some((1, 1)))]
#[case("sorcerer", Some((1, 1)))]
#[case("warlock", Some((1, 1)))]
#[case("cleric", Some((0, 1)))]
#[case("druid", Some((0, 1)))]
// These change their spells at a Long Rest, or have none
#[case("wizard", None)]
#[case("paladin", None)]
#[case("ranger", None)]
#[case("fighter", None)]
fn a_new_level_swaps_what_the_class_says(#[case] class: &str, #[case] swaps: Option<(u8, u8)>) {
    let mut scenario = hero(class, 1);
    let session = next_level(&mut scenario, class);
    let allowed = offered(&session).map(|(_, _, spells, cantrips)| (spells, cantrips));
    assert_eq!(allowed, swaps);
}

#[test]
fn a_bard_swaps_a_spell_and_a_cantrip() {
    let mut scenario = hero("bard", 1);
    let mut session = next_level(&mut scenario, "bard");
    let (spells, options, ..) = offered(&session).expect("a swap");
    for known in ["sleep", "mending"] {
        assert!(spells.contains(&spell(known)) && !options.contains(&spell(known)));
    }
    // A level 2 spell is out of a level 2 bard's reach
    assert!(options.contains(&spell("charm_person")) && !options.contains(&spell("invisibility")));

    let both = swap(&[("sleep", "charm_person"), ("mending", "light")]);
    advance(&mut scenario, &mut session, &both).unwrap();
    for (id, known) in [
        ("sleep", false),
        ("mending", false),
        ("charm_person", true),
        ("light", true),
        ("thunderwave", true),
        ("minor_illusion", true),
    ] {
        assert_eq!(can_cast(&scenario, id), known, "{id}");
    }
}

#[test]
fn a_cleric_swaps_a_cantrip_and_no_spell() {
    let mut scenario = hero("cleric", 1);
    let mut session = next_level(&mut scenario, "cleric");
    let (spells, options, ..) = offered(&session).expect("a swap");
    assert!(spells.contains(&spell("sacred_flame")), "{spells:?}");
    assert!(options.contains(&spell("mending")) && !options.contains(&spell("bane")));

    let one = swap(&[("sacred_flame", "mending")]);
    advance(&mut scenario, &mut session, &one).unwrap();
    assert!(can_cast(&scenario, "mending") && !can_cast(&scenario, "sacred_flame"));
}

/// The new level's own spell is no longer there to take, and may be given up
#[test]
fn a_spell_of_this_level_is_not_taken_twice() {
    let mut scenario = hero("bard", 1);
    let mut session = next_level(&mut scenario, "bard");
    let (_, options, ..) = offered(&session).expect("a swap");
    assert!(options.contains(&spell("faerie_fire")));

    let class = ClassId::from("class.bard");
    let pick = LevelUpDecision::spells("choice.spells", &class, &None, vec![spell("faerie_fire")]);
    advance(&mut scenario, &mut session, &pick).unwrap();
    let (spells, options, ..) = offered(&session).expect("a swap");
    assert!(spells.contains(&spell("faerie_fire")) && !options.contains(&spell("faerie_fire")));
}

/// A swap the rule doesn't allow is refused whole: every spell is still there
#[rstest]
#[case::two_spells(&[("sleep", "charm_person"), ("thunderwave", "bane")])]
#[case::two_cantrips(&[("mending", "light"), ("minor_illusion", "message")])]
#[case::a_cantrip_for_a_spell(&[("sleep", "light")])]
#[case::a_spell_for_a_cantrip(&[("mending", "charm_person")])]
#[case::one_she_lacks(&[("bane", "charm_person")])]
#[case::one_she_has(&[("sleep", "healing_word")])]
#[case::no_spell_of_hers(&[("sleep", "shield")])]
#[case::the_second_is_wrong(&[("mending", "light"), ("sleep", "healing_word")])]
fn a_wrong_swap_changes_nothing(#[case] pairs: &[(&str, &str)]) {
    let mut scenario = hero("bard", 1);
    let mut session = next_level(&mut scenario, "bard");
    let refused = advance(&mut scenario, &mut session, &swap(pairs));
    assert!(
        matches!(refused, Err(LevelUpPromptError::InvalidDecision { .. })),
        "{refused:?}"
    );
    for id in ["sleep", "thunderwave", "healing_word", "mending"] {
        assert!(can_cast(&scenario, id), "{id}");
    }
    // The swap can still be made, or passed over
    advance(&mut scenario, &mut session, &swap(&[])).unwrap();
}
