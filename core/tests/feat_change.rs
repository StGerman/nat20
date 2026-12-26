//! A feat of an earlier choice changed at a new level (SRD 5.2.1): the Fighter's Fighting
//! Style ("Whenever you gain a Fighter level, you can replace the feat you chose with a
//! different Fighting Style feat") and the Sorcerer's Metamagic ("Whenever you gain a
//! Sorcerer level, you can replace one of your Metamagic options with one you don't know").

extern crate nat20_core;

use nat20_core::{
    components::{
        id::{ActionId, ClassId, EffectId, FeatId},
        level_up::{ChoiceItem, LevelUpPrompt},
    },
    registry::registry::{ClassesRegistry, FeatsRegistry},
    systems::{
        self,
        level_up::{LevelUpDecision, LevelUpPromptError, LevelUpSession},
    },
    test_utils::scenario::Scenario,
};
use rstest::rstest;

const STYLE: &str = "choice.fighting_style";
const METAMAGIC: &str = "choice.sorcerer.metamagic";

fn feat(id: &str) -> FeatId {
    FeatId::new("nat20_core", format!("feat.{id}"))
}

fn style(id: &str) -> FeatId {
    feat(&format!("fighting_style.{id}"))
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
    let mut session = LevelUpSession::new(&scenario.engine_state.world, scenario.entity("hero"));
    let class = ClassId::new("nat20_core", format!("class.{class}"));
    let class = LevelUpDecision::single_choice(ChoiceItem::Class(class));
    session.advance(&mut scenario.engine_state, &class).unwrap();
    session
}

/// What the session's change of a feat gives up and takes
fn offered(session: &LevelUpSession) -> Option<(Vec<FeatId>, Vec<FeatId>)> {
    session.pending_prompts().iter().find_map(|p| match p {
        LevelUpPrompt::ReplaceFeat { feats, options, .. } => Some((feats.clone(), options.clone())),
        _ => None,
    })
}

fn change(choice: &str, feat: Option<(FeatId, FeatId)>) -> LevelUpDecision {
    LevelUpDecision::ReplaceFeat {
        choice: choice.to_string(),
        feat,
    }
}

fn held(scenario: &Scenario) -> Vec<FeatId> {
    systems::feats::feats(&scenario.engine_state.world, scenario.entity("hero")).to_vec()
}

fn has_effect(scenario: &Scenario, id: &str) -> bool {
    let effect = EffectId::new("nat20_core", format!("effect.{id}"));
    systems::effects::has_effect(&scenario.engine_state, scenario.entity("hero"), &effect)
}

fn armor_class(scenario: &mut Scenario) -> i32 {
    scenario.probe("hero").armor_class()
}

#[rstest]
#[case::fighter("fighter", 1, true)]
#[case::sorcerer("sorcerer", 2, true)]
// The level that gives the Metamagic has just had it chosen
#[case::before_the_metamagic("sorcerer", 1, false)]
// Their Fighting Style stays: only its cantrips change
#[case::paladin("paladin", 2, false)]
#[case::ranger("ranger", 2, false)]
fn a_later_level_changes_what_the_class_says(
    #[case] class: &str,
    #[case] level: u8,
    #[case] changes: bool,
) {
    let mut scenario = hero(class, level);
    let session = next_level(&mut scenario, class);
    assert_eq!(offered(&session).is_some(), changes);
}

#[test]
fn a_fighter_changes_a_fighting_style_and_its_effect_goes_with_it() {
    let mut scenario = hero("fighter", 1);
    let before = armor_class(&mut scenario);
    let mut session = next_level(&mut scenario, "fighter");
    let (feats, options) = offered(&session).expect("a change");
    assert_eq!(feats, [style("great_weapon_fighting")]);
    assert_eq!(
        options,
        ["archery", "defense", "two_weapon_fighting"].map(style)
    );

    let pair = (style("great_weapon_fighting"), style("defense"));
    session
        .advance(&mut scenario.engine_state, &change(STYLE, Some(pair)))
        .unwrap();
    assert!(session.is_complete(), "{:?}", session.pending_prompts());
    assert!(!has_effect(
        &scenario,
        "fighting_style.great_weapon_fighting"
    ));
    assert!(!held(&scenario).contains(&style("great_weapon_fighting")));
    // Defense: 1 more in the Chain Mail the hero wears
    assert_eq!(armor_class(&mut scenario), before + 1);

    // The next level gives up the new one, and offers the old one again
    let session = next_level(&mut scenario, "fighter");
    let (feats, options) = offered(&session).expect("a change");
    assert_eq!(feats, [style("defense")]);
    assert!(options.contains(&style("great_weapon_fighting")));
}

#[test]
fn a_fighter_may_keep_the_fighting_style() {
    let mut scenario = hero("fighter", 1);
    let before = held(&scenario);
    let mut session = next_level(&mut scenario, "fighter");
    session
        .advance(&mut scenario.engine_state, &change(STYLE, None))
        .unwrap();
    assert!(session.is_complete());
    assert_eq!(held(&scenario), before);
    assert!(has_effect(
        &scenario,
        "fighting_style.great_weapon_fighting"
    ));
}

/// What a feat's own prompt gave would stay when the feat goes, so a class may name only choices
/// of feats that ask nothing (not the Warlock's invocations)
#[test]
fn a_changeable_choice_offers_only_feats_that_ask_nothing() {
    let mut named = 0;
    for class in ClassesRegistry::values() {
        for choice in &class.changeable_choices {
            named += 1;
            let asked = class.base.prompts_by_level.values().flatten();
            let options: Vec<ChoiceItem> = asked
                .filter_map(|prompt| match prompt {
                    LevelUpPrompt::Choice(spec) if spec.id == *choice => Some(spec.options.clone()),
                    _ => None,
                })
                .flatten()
                .collect();
            assert!(!options.is_empty(), "{} never asks {choice}", class.id);
            for option in options {
                let ChoiceItem::Feat(id) = &option else {
                    panic!("{choice}: not a feat: {option:?}");
                };
                assert!(FeatsRegistry::get(id).unwrap().prompts().is_empty(), "{id}");
            }
        }
    }
    assert_eq!(named, 2);
}

/// Level 4's feat may be a second Fighting Style. It is not the one the class's feature gave,
/// before a change or after it
#[test]
fn a_style_taken_as_a_feat_is_not_the_one_that_changes() {
    let mut scenario = hero("fighter", 4);
    let hero = scenario.entity("hero");
    systems::feats::add_feat(&mut scenario.engine_state, hero, &style("archery")).unwrap();

    let mut session = next_level(&mut scenario, "fighter");
    let (feats, options) = offered(&session).expect("a change");
    assert_eq!(feats, [style("great_weapon_fighting")]);
    assert_eq!(options, ["defense", "two_weapon_fighting"].map(style));
    let pair = (style("great_weapon_fighting"), style("defense"));
    session
        .advance(&mut scenario.engine_state, &change(STYLE, Some(pair)))
        .unwrap();

    let session = next_level(&mut scenario, "fighter");
    let (feats, _) = offered(&session).expect("a change");
    assert_eq!(feats, [style("defense")]);
}

/// A change the rule doesn't allow is refused, and can still be made or passed over
#[rstest]
#[case::one_the_hero_lacks("archery", "defense")]
#[case::one_the_hero_has("great_weapon_fighting", "great_weapon_fighting")]
#[case::not_a_fighters("great_weapon_fighting", "druidic_warrior")]
fn a_wrong_change_changes_nothing(#[case] old: &str, #[case] new: &str) {
    let mut scenario = hero("fighter", 1);
    let before = held(&scenario);
    let mut session = next_level(&mut scenario, "fighter");
    let pair = (style(old), style(new));
    let refused = session.advance(&mut scenario.engine_state, &change(STYLE, Some(pair)));
    assert!(
        matches!(refused, Err(LevelUpPromptError::InvalidDecision { .. })),
        "{refused:?}"
    );
    assert_eq!(held(&scenario), before);
    assert!(has_effect(
        &scenario,
        "fighting_style.great_weapon_fighting"
    ));
    session
        .advance(&mut scenario.engine_state, &change(STYLE, None))
        .unwrap();
}

#[test]
fn a_sorcerer_changes_one_metamagic_option() {
    let mut scenario = hero("sorcerer", 2);
    let can = |scenario: &Scenario, option: &str| {
        let action = ActionId::new("nat20_core", format!("action.sorcerer.metamagic.{option}"));
        systems::actions::all_actions(&scenario.engine_state, scenario.entity("hero"))
            .contains_key(&action)
    };
    let mut session = next_level(&mut scenario, "sorcerer");
    let (feats, options) = offered(&session).expect("a change");
    assert_eq!(
        feats,
        ["quickened_spell", "empowered_spell"].map(|id| feat(&format!("metamagic.{id}")))
    );
    assert_eq!(options.len(), 8);
    assert!(can(&scenario, "quickened_spell") && !can(&scenario, "distant_spell"));

    let pair = (
        feat("metamagic.quickened_spell"),
        feat("metamagic.distant_spell"),
    );
    session
        .advance(&mut scenario.engine_state, &change(METAMAGIC, Some(pair)))
        .unwrap();
    assert!(!can(&scenario, "quickened_spell") && can(&scenario, "distant_spell"));
    // One a level
    assert_eq!(offered(&session), None);
}
