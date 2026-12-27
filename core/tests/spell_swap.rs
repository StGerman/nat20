//! What a new level lets a spellcaster swap (SRD 5.2.1, "Changing Your Prepared
//! Spells" and "Cantrips"): one spell and one cantrip for a Bard, a Sorcerer and a
//! Warlock, one cantrip for a Cleric and a Druid; and one spell of a feat that says so
//! (Magic Initiate's Spell Change, Druidic Warrior, Blessed Warrior). And what a Long Rest lets
//! a Cleric, a Druid, a Paladin, a Ranger and a Wizard change.

extern crate nat20_core;

use nat20_core::{
    components::{
        id::{ClassId, FeatId, SpellId},
        level_up::{ChoiceItem, LevelUpPrompt},
        resource::ResourceMap,
        spells::spellbook::{GrantedSpellSource, SpellSource, Spellbook},
    },
    registry::registry::SpellsRegistry,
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

/// What the session's swap of a class's spells gives up and takes, and how many spells and
/// cantrips it allows
fn offered(session: &LevelUpSession) -> Option<(Vec<SpellId>, Vec<SpellId>, u8, u8)> {
    offered_by(session, |source| matches!(source, SpellSource::Class(_)))
}

/// The same for the swap from the source `by` names
fn offered_by(
    session: &LevelUpSession,
    by: impl Fn(&SpellSource) -> bool,
) -> Option<(Vec<SpellId>, Vec<SpellId>, u8, u8)> {
    session.pending_prompts().iter().find_map(|p| match p {
        LevelUpPrompt::ReplaceSpells {
            spells,
            options,
            source,
            replacements,
            cantrips,
            ..
        } if by(source) => Some((spells.clone(), options.clone(), *replacements, *cantrips)),
        _ => None,
    })
}

fn is_of_the_feat(feat: &str, source: &SpellSource) -> bool {
    let feat = GrantedSpellSource::Feat(FeatId::new("nat20_core", format!("feat.{feat}")));
    matches!(source, SpellSource::Granted { source, .. } if *source == feat)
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

/// The change of prepared spells after a Long Rest, opened
fn morning(scenario: &Scenario) -> Option<LevelUpSession> {
    let hero = scenario.entity("hero");
    LevelUpSession::after_a_long_rest(&scenario.engine_state.world, hero)
}

/// How many spells and cantrips a Long Rest lets each class change: all it has prepared, or one
/// for a Paladin and a Ranger, and one cantrip for a Wizard
#[rstest]
#[case("wizard", 2, Some((5, 1)))]
#[case("cleric", 2, Some((5, 0)))]
#[case("druid", 2, Some((5, 0)))]
#[case("paladin", 1, Some((1, 0)))]
#[case("ranger", 1, Some((1, 0)))]
// These change one at a new level, or have none
#[case("bard", 2, None)]
#[case("sorcerer", 2, None)]
#[case("warlock", 2, None)]
#[case("fighter", 2, None)]
fn a_long_rest_changes_what_the_class_says(
    #[case] class: &str,
    #[case] level: u8,
    #[case] swaps: Option<(u8, u8)>,
) {
    let session = morning(&hero(class, level));
    let allowed = session
        .and_then(|session| offered(&session))
        .map(|(_, _, spells, cantrips)| (spells, cantrips));
    assert_eq!(allowed, swaps);
}

#[test]
fn a_wizard_prepares_other_spells_of_her_book_and_loses_none() {
    let mut scenario = hero("wizard", 2);
    let mut session = morning(&scenario).expect("a change");
    let (spells, options, ..) = offered(&session).expect("a swap");
    // What is ready, against what is written and not ready; and the cantrips of her list
    assert!(spells.contains(&spell("shield")) && !spells.contains(&spell("false_life")));
    assert!(options.contains(&spell("false_life")) && options.contains(&spell("light")));
    assert!(!options.contains(&spell("sleep")), "not in her book");

    let change = swap(&[
        ("shield", "false_life"),
        ("ice_knife", "charm_person"),
        ("fire_bolt", "light"),
    ]);
    advance(&mut scenario, &mut session, &change).unwrap();
    assert!(session.is_complete());
    for (id, ready) in [
        ("shield", false),
        ("ice_knife", false),
        ("fire_bolt", false),
        ("false_life", true),
        ("charm_person", true),
        ("light", true),
        ("magic_missile", true),
    ] {
        assert_eq!(can_cast(&scenario, id), ready, "{id}");
    }

    // The next morning she can take them back
    let mut session = morning(&scenario).expect("a change");
    let back = swap(&[("charm_person", "shield")]);
    advance(&mut scenario, &mut session, &back).unwrap();
    assert!(can_cast(&scenario, "shield"));
}

#[test]
fn a_cleric_changes_two_spells_of_her_list_and_a_ranger_one() {
    let mut scenario = hero("cleric", 1);
    let mut session = morning(&scenario).expect("a change");
    let two = swap(&[("bless", "bane"), ("guiding_bolt", "command")]);
    advance(&mut scenario, &mut session, &two).unwrap();
    assert!(can_cast(&scenario, "bane") && !can_cast(&scenario, "bless"));

    let mut scenario = hero("ranger", 1);
    let mut session = morning(&scenario).expect("a change");
    let (spells, options, ..) = offered(&session).expect("a swap");
    // Hunter's Mark is always prepared: never hers to give up, nor to take
    assert!(!spells.contains(&spell("hunters_mark")) && !options.contains(&spell("hunters_mark")));
    let pairs: Vec<(SpellId, SpellId)> = spells.into_iter().zip(options).take(2).collect();
    assert_eq!(pairs.len(), 2);
    let both = LevelUpDecision::ReplaceSpells {
        spells: pairs.clone(),
    };
    let refused = advance(&mut scenario, &mut session, &both);
    assert!(
        matches!(refused, Err(LevelUpPromptError::InvalidDecision { .. })),
        "{refused:?}"
    );
    let one = LevelUpDecision::ReplaceSpells {
        spells: pairs[..1].to_vec(),
    };
    advance(&mut scenario, &mut session, &one).unwrap();
}

/// A level 1 Druid who has taken a level of Cleric, every choice of it the first offered
fn druid_and_cleric() -> Scenario {
    let mut scenario = hero("druid", 1);
    let mut session = next_level(&mut scenario, "cleric");
    while let Some(prompt) = session.pending_prompts().first().cloned() {
        let decision = match prompt {
            LevelUpPrompt::Choice(spec) => LevelUpDecision::from_choice(
                spec.id,
                spec.options.into_iter().take(spec.picks.into()).collect(),
            ),
            LevelUpPrompt::SkillProficiency {
                skills, choices, ..
            } => {
                LevelUpDecision::SkillProficiency(skills.into_iter().take(choices.into()).collect())
            }
            LevelUpPrompt::ReplaceSpells { .. } => swap(&[]),
            other => panic!("a level of Cleric asks {other:?}"),
        };
        advance(&mut scenario, &mut session, &decision).unwrap();
    }
    scenario
}

/// A swap is made for the first prompt that has it, so a replay needs them in one order
#[test]
fn two_classes_change_their_spells_in_the_same_order_every_time() {
    // Core keeps a hero's classes in a hash map, whose order is another for each hero
    for _ in 0..8 {
        let scenario = druid_and_cleric();
        let session = morning(&scenario).expect("a change");
        let classes: Vec<String> = session
            .pending_prompts()
            .iter()
            .map(|prompt| match prompt {
                LevelUpPrompt::ReplaceSpells {
                    source: SpellSource::Class(class),
                    ..
                } => class.class.to_string(),
                other => panic!("a Long Rest asks {other:?}"),
            })
            .collect();
        assert_eq!(
            classes,
            ["nat20_core::class.cleric", "nat20_core::class.druid"]
        );
    }
}

/// A hero of `class` at `level` who holds `feat` with these spells chosen for it: cantrips, and
/// one of level 1 where the feat gives one
fn hero_with_feat(class: &str, level: u8, feat: &str, spells: &[&str]) -> Scenario {
    let mut scenario = hero(class, level);
    let hero = scenario.entity("hero");
    let feat = FeatId::new("nat20_core", format!("feat.{feat}"));
    systems::feats::add_feat(&mut scenario.engine_state, hero, &feat).unwrap();
    let world = &mut scenario.engine_state.world;
    for id in spells {
        let level = SpellsRegistry::get(&spell(id)).unwrap().base_level();
        let source = SpellSource::Granted {
            source: GrantedSpellSource::Feat(feat.clone()),
            level,
        };
        let resources =
            ResourceMap::clone(&systems::helpers::get_component::<ResourceMap>(world, hero));
        systems::helpers::get_component_mut::<Spellbook>(world, hero)
            .add_spell(&spell(id), &source, &resources)
            .unwrap();
    }
    scenario
}

#[rstest]
#[case::druidic_warrior("ranger", "fighting_style.druidic_warrior", &["guidance", "mending"], true)]
#[case::blessed_warrior("paladin", "fighting_style.blessed_warrior", &["guidance", "mending"], true)]
// Only a Ranger's level changes a Druidic Warrior's cantrip
#[case::another_class("fighter", "fighting_style.druidic_warrior", &["guidance", "mending"], false)]
#[case::magic_initiate("fighter", "magic_initiate.wizard", &["light", "mending", "shield"], true)]
#[case::magic_initiate_druid("fighter", "magic_initiate.druid", &["druidcraft", "guidance", "healing_word"], true)]
fn a_feat_changes_a_spell_at_the_levels_it_names(
    #[case] class: &str,
    #[case] feat: &str,
    #[case] spells: &[&str],
    #[case] swaps: bool,
) {
    let mut scenario = hero_with_feat(class, 2, feat, spells);
    let session = next_level(&mut scenario, class);
    let asked = offered_by(&session, |source| is_of_the_feat(feat, source));
    assert_eq!(asked.is_some(), swaps);
}

#[test]
fn magic_initiate_changes_one_of_its_spells_for_one_of_its_level() {
    let known = ["light", "mending", "shield"];
    let open = || {
        let mut scenario = hero_with_feat("fighter", 2, "magic_initiate.wizard", &known);
        let session = next_level(&mut scenario, "fighter");
        (scenario, session)
    };
    let (mut scenario, mut session) = open();
    let of_the_feat = |source: &SpellSource| is_of_the_feat("magic_initiate.wizard", source);
    let (spells, options, ..) = offered_by(&session, of_the_feat).expect("a swap");
    assert_eq!(spells, known.map(spell));
    assert!(options.contains(&spell("sleep")) && options.contains(&spell("fire_bolt")));
    assert!(!options.contains(&spell("shield")) && !options.contains(&spell("bless")));

    // One in all, of its own kind
    for wrong in [
        &[("light", "fire_bolt"), ("shield", "sleep")][..],
        &[("light", "sleep")],
        &[("shield", "bless")],
    ] {
        let refused = advance(&mut scenario, &mut session, &swap(wrong));
        assert!(
            matches!(refused, Err(LevelUpPromptError::InvalidDecision { .. })),
            "{refused:?}"
        );
    }
    advance(&mut scenario, &mut session, &swap(&[("shield", "sleep")])).unwrap();
    assert!(can_cast(&scenario, "sleep") && !can_cast(&scenario, "shield"));

    // The spell that comes in is cast at the level of the one it replaces
    let (mut scenario, mut session) = open();
    advance(
        &mut scenario,
        &mut session,
        &swap(&[("light", "fire_bolt")]),
    )
    .unwrap();
    let hero = scenario.entity("hero");
    let feat = GrantedSpellSource::Feat("feat.magic_initiate.wizard".into());
    let book =
        systems::helpers::get_component::<Spellbook>(&scenario.engine_state.world, hero).clone();
    let held = &book.granted_spell_set(&feat).unwrap().spells;
    let level = |id| held.get(&spell(id)).copied();
    assert_eq!(level("fire_bolt"), Some(0));
    assert_eq!(level("shield"), Some(1));
    assert_eq!(level("light"), None);
}
