//! A feat of an earlier choice changed at a new level (SRD 5.2.1): the Fighter's Fighting
//! Style ("Whenever you gain a Fighter level, you can replace the feat you chose with a
//! different Fighting Style feat") and the Sorcerer's Metamagic ("Whenever you gain a
//! Sorcerer level, you can replace one of your Metamagic options with one you don't know"),
//! and the Warlock's Eldritch Invocations ("Whenever you gain a Warlock level, you can replace
//! one of your invocations with another one for which you qualify. You can't replace an
//! invocation if it's a prerequisite for another invocation that you have").

extern crate nat20_core;

use nat20_core::{
    components::{
        id::{ActionId, ClassId, EffectId, FeatId},
        level_up::{ChoiceItem, LevelUpPrompt},
        skill::{Skill, SkillSet},
        spells::spellbook::{GrantedSpellSource, SpellSource, Spellbook},
    },
    registry::registry::{ClassesRegistry, FeatsRegistry},
    systems::{
        self,
        invocations::PactWeapon,
        level_up::{LevelUpDecision, LevelUpPromptError, LevelUpSession},
    },
    test_utils::scenario::Scenario,
};
use rstest::rstest;

const STYLE: &str = "choice.fighting_style";
const METAMAGIC: &str = "choice.sorcerer.metamagic";
const INVOCATIONS: &str = "choice.warlock.eldritch_invocations";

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
#[case::warlock("warlock", 1, true)]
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

/// Whether what `feat` asks for goes with it: its own spells, skills, and a feat of the same kind
fn can_be_taken_back(feat: &FeatId) -> bool {
    let own = GrantedSpellSource::Feat(feat.clone());
    let prompts = FeatsRegistry::get(feat).unwrap().prompts();
    prompts.iter().all(|prompt| match prompt {
        LevelUpPrompt::SkillProficiency { .. } => true,
        LevelUpPrompt::Choice(spec) => spec.options.iter().all(|option| match option {
            ChoiceItem::Spell(_, SpellSource::Granted { source, .. }) => *source == own,
            ChoiceItem::Feat(given) => can_be_taken_back(given),
            _ => false,
        }),
        _ => false,
    })
}

/// What a feat's choices gave has to go when the feat goes, so a class may name only choices of
/// feats whose gifts can be told from the rest
#[test]
fn a_changeable_choice_offers_only_feats_that_can_be_taken_back() {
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
                assert!(can_be_taken_back(id), "{id}");
            }
        }
    }
    assert_eq!(named, 3);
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

fn invocation(id: &str) -> FeatId {
    feat(&format!("warlock.invocation.{id}"))
}

/// The Warlock's next level with `old` given up for `new`, whatever else the level asks left open
fn change_invocation(scenario: &mut Scenario, old: &str, new: &str) -> LevelUpSession {
    let mut session = next_level(scenario, "warlock");
    let pair = (invocation(old), invocation(new));
    session
        .advance(&mut scenario.engine_state, &change(INVOCATIONS, Some(pair)))
        .unwrap_or_else(|e| panic!("{old} for {new}: {e:?}"));
    session
}

/// Answers the open choice `id` with its options that end in `picks`
fn pick(scenario: &mut Scenario, session: &mut LevelUpSession, id: &str, picks: &[&str]) {
    let spec = session.pending_prompts().iter().find_map(|p| match p {
        LevelUpPrompt::Choice(spec) if spec.id == id => Some(spec.clone()),
        _ => None,
    });
    let spec = spec.unwrap_or_else(|| panic!("{id} is not asked: {:?}", session.pending_prompts()));
    let chosen = picks.iter().map(|pick| {
        let found = spec.options.iter().find(|option| match option {
            ChoiceItem::Spell(spell, _) => spell.id().ends_with(&format!(".{pick}")),
            other => other.to_string().ends_with(&format!(".{pick}")),
        });
        found
            .unwrap_or_else(|| panic!("{id} has no {pick}"))
            .clone()
    });
    let decision = LevelUpDecision::from_choice(id, chosen.collect());
    session
        .advance(&mut scenario.engine_state, &decision)
        .unwrap();
}

fn spells_of(scenario: &Scenario, by: &FeatId) -> usize {
    let world = &scenario.engine_state.world;
    let spellbook = world.get::<&Spellbook>(scenario.entity("hero")).unwrap();
    let source = GrantedSpellSource::Feat(by.clone());
    spellbook
        .granted_spell_set(&source)
        .map_or(0, |set| set.spells.len())
}

fn proficient(scenario: &Scenario, skill: Skill) -> bool {
    let world = &scenario.engine_state.world;
    let skills = world.get::<&SkillSet>(scenario.entity("hero")).unwrap();
    skills.get(&skill).proficiency().is_some()
}

/// Level 2 offers what level 1 could not: the change is made by the list of the new level
#[test]
fn a_warlock_changes_an_invocation_for_one_the_new_level_opens() {
    let mut scenario = hero("warlock", 1);
    let session = next_level(&mut scenario, "warlock");
    let (feats, options) = offered(&session).expect("a change");
    assert_eq!(feats, [invocation("eldritch_mind")]);
    assert!(options.contains(&invocation("misty_visions")));
    assert!(options.contains(&invocation("agonizing_blast.eldritch_blast")));
    // A cantrip this Warlock does not know
    assert!(!options.contains(&invocation("agonizing_blast.chill_touch")));
}

#[test]
fn a_cantrip_learned_at_the_level_opens_its_invocations() {
    let mut scenario = hero("warlock", 3);
    let mut session = next_level(&mut scenario, "warlock");
    let blast = invocation("agonizing_blast.chill_touch");
    assert!(!offered(&session).unwrap().1.contains(&blast));
    pick(
        &mut scenario,
        &mut session,
        "choice.cantrips",
        &["chill_touch"],
    );
    assert!(offered(&session).unwrap().1.contains(&blast));
}

#[test]
fn an_invocation_goes_with_its_effect() {
    let mut scenario = hero("warlock", 2);
    let session = change_invocation(&mut scenario, "devils_sight", "armor_of_shadows");
    assert!(!has_effect(&scenario, "warlock.invocation.devils_sight"));
    assert!(has_effect(&scenario, "warlock.invocation.armor_of_shadows"));
    let mine: Vec<FeatId> = held(&scenario)
        .into_iter()
        .filter(|feat| feat.id().starts_with("feat.warlock"))
        .collect();
    let left = ["eldritch_mind", "armor_of_shadows", "fiendish_vigor"].map(invocation);
    assert_eq!(mine, left);
    // One a level
    assert_eq!(offered(&session), None);
}

#[test]
fn the_book_of_shadows_goes_with_its_spells() {
    let mut scenario = hero("warlock", 2);
    let tome = invocation("pact_of_the_tome");
    let mut session = change_invocation(&mut scenario, "devils_sight", "pact_of_the_tome");
    let cantrips = ["light", "guidance", "sacred_flame"];
    pick(
        &mut scenario,
        &mut session,
        "choice.warlock.pact_of_the_tome.cantrips",
        &cantrips,
    );
    let rituals = ["alarm", "detect_magic"];
    pick(
        &mut scenario,
        &mut session,
        "choice.warlock.pact_of_the_tome.rituals",
        &rituals,
    );
    assert_eq!(spells_of(&scenario, &tome), 5);

    change_invocation(&mut scenario, "pact_of_the_tome", "devils_sight");
    assert_eq!(spells_of(&scenario, &tome), 0);
    // The background's Magic Initiate keeps its own
    assert_eq!(spells_of(&scenario, &feat("magic_initiate.cleric")), 3);
}

#[test]
fn a_pact_weapon_goes_with_its_pact() {
    let mut scenario = hero("warlock", 2);
    let hero = scenario.entity("hero");
    change_invocation(&mut scenario, "devils_sight", "pact_of_the_blade");
    let longsword = "nat20_core::item.longsword".parse().unwrap();
    systems::invocations::bond(&mut scenario.engine_state, hero, Some(longsword));
    let bonded = |scenario: &Scenario| {
        let world = &scenario.engine_state.world;
        world.get::<&PactWeapon>(hero).is_ok()
    };
    assert!(bonded(&scenario));
    change_invocation(&mut scenario, "pact_of_the_blade", "devils_sight");
    assert!(!bonded(&scenario));
}

const LESSONS: &str = "choice.warlock.lessons_of_the_first_ones";

/// The Origin feat goes with the lesson, and so do its spells; the background's own stays
#[test]
fn a_lesson_goes_with_the_feat_it_taught() {
    let mut scenario = hero("warlock", 2);
    let mut session = change_invocation(&mut scenario, "devils_sight", "lessons_of_the_first_ones");
    pick(
        &mut scenario,
        &mut session,
        LESSONS,
        &["magic_initiate.wizard"],
    );
    let wizard = feat("magic_initiate.wizard");
    let cantrips = ["light", "mage_hand"];
    pick(
        &mut scenario,
        &mut session,
        "choice.magic_initiate.wizard.cantrips",
        &cantrips,
    );
    pick(
        &mut scenario,
        &mut session,
        "choice.magic_initiate.wizard.spell",
        &["shield"],
    );
    assert!(held(&scenario).contains(&wizard));
    assert_eq!(spells_of(&scenario, &wizard), 3);

    change_invocation(&mut scenario, "lessons_of_the_first_ones", "devils_sight");
    assert!(!held(&scenario).contains(&wizard));
    assert_eq!(spells_of(&scenario, &wizard), 0);
    assert!(!has_effect(&scenario, "feat.magic_initiate.wizard"));
    assert!(held(&scenario).contains(&feat("magic_initiate.cleric")));
    assert_eq!(spells_of(&scenario, &feat("magic_initiate.cleric")), 3);
}

/// Skilled may be held twice: only the skills of the lesson's go, and one the Warlock had already
/// stays theirs
#[test]
fn a_lessons_skills_go_and_the_warlocks_own_stay() {
    let mut scenario = hero("warlock", 2);
    let hero = scenario.entity("hero");
    systems::feats::add_feat(&mut scenario.engine_state, hero, &feat("skilled")).unwrap();
    let mut session = change_invocation(&mut scenario, "devils_sight", "lessons_of_the_first_ones");
    pick(&mut scenario, &mut session, LESSONS, &["skilled"]);
    assert!(proficient(&scenario, Skill::Arcana) && !proficient(&scenario, Skill::Stealth));
    let skills = [Skill::Arcana, Skill::Stealth, Skill::Athletics];
    let skills = LevelUpDecision::SkillProficiency(skills.into_iter().collect());
    session
        .advance(&mut scenario.engine_state, &skills)
        .unwrap();
    assert!(proficient(&scenario, Skill::Stealth) && proficient(&scenario, Skill::Athletics));

    change_invocation(&mut scenario, "lessons_of_the_first_ones", "devils_sight");
    assert!(!proficient(&scenario, Skill::Stealth) && !proficient(&scenario, Skill::Athletics));
    assert!(proficient(&scenario, Skill::Arcana));
    let skilled = held(&scenario)
        .iter()
        .filter(|id| **id == feat("skilled"))
        .count();
    assert_eq!(skilled, 1);
}

/// "Whenever you finish a Long Rest, you can replace one of your known forms with another
/// eligible form."
#[rstest]
#[case(1, None)]
// A Challenge Rating of up to 1/4, then up to 1/2
#[case(2, Some((4, false)))]
#[case(4, Some((6, true)))]
fn a_long_rest_changes_one_form_of_a_druid(
    #[case] level: u8,
    #[case] known: Option<(usize, bool)>,
) {
    let form = |beast: &str| FeatId::new("nat20_core", format!("feat.wild_shape.{beast}"));
    let choice = "choice.druid.known_forms";
    let mut scenario = hero("druid", level);
    let hero = scenario.entity("hero");
    let mut session = LevelUpSession::after_a_long_rest(&scenario.engine_state.world, hero)
        .expect("a Druid's spells change too");
    let Some((known, half)) = known else {
        assert!(offered(&session).is_none());
        return;
    };
    let (feats, options) = offered(&session).expect("a change");
    assert_eq!(feats.len(), known);
    assert!(options.iter().all(|feat| !feats.contains(feat)));
    assert_eq!(
        feats.contains(&form("black_bear")) || options.contains(&form("black_bear")),
        half
    );

    let (old, new) = (feats[0].clone(), options[0].clone());
    session
        .advance(
            &mut scenario.engine_state,
            &change(choice, Some((old.clone(), new.clone()))),
        )
        .unwrap();
    let held = held(&scenario);
    assert!(held.contains(&new) && !held.contains(&old));
    assert!(offered(&session).is_none(), "one form a Long Rest");
}

#[test]
fn a_long_rest_changes_no_feat_of_another_class() {
    for class in ["cleric", "wizard"] {
        let scenario = hero(class, 2);
        let session = LevelUpSession::after_a_long_rest(
            &scenario.engine_state.world,
            scenario.entity("hero"),
        )
        .expect("its spells change");
        assert!(offered(&session).is_none(), "{class}");
    }
}
