//! Level 4 (New trades rules Lv1 and Lv2): the Feat choice a class level gives, and every class
//! in core reaching level 4 by Ability Score Improvement.

use std::collections::{HashMap, HashSet};

use hecs::Entity;

use nat20_core::{
    components::{
        ability::{Ability, AbilityScoreMap},
        feat::FeatCategory,
        health::hit_points::HitPoints,
        id::{FeatId, SpellId},
        level::CharacterLevels,
        level_up::{ChoiceItem, ChoiceSpec, LevelUpPrompt},
        modifier::FlatModifiable,
    },
    engine::engine_state::EngineState,
    entities::common::EntityTemplate,
    registry::registry::FeatsRegistry,
    systems::{
        self,
        level_up::{LevelUpDecision, LevelUpSession},
    },
    test_utils::{fixtures, scenario::Scenario},
};

/// Fixtures that stand at level 3, with their class
const HEROES: [(&str, &str); 6] = [
    ("hero.barbarian", "class.barbarian"),
    ("hero.cleric", "class.cleric"),
    ("hero.fighter", "class.fighter"),
    ("hero.paladin", "class.paladin"),
    ("hero.wizard", "class.wizard"),
    ("hero.warlock", "class.warlock"),
];

const ASI: &str = "feat.ability_score_improvement";

fn level_three(template: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario.spawn_hero("hero", template).level(3).spawn();
    scenario
}

fn class_choice(spec: &ChoiceSpec, class: &str) -> LevelUpDecision {
    let class = spec
        .options
        .iter()
        .find(|o| matches!(o, ChoiceItem::Class(id) if id.id() == class))
        .unwrap_or_else(|| panic!("{class} is not offered: {spec:?}"))
        .clone();
    LevelUpDecision::from_choice(spec.id.clone(), vec![class])
}

fn feat_ids(spec: &ChoiceSpec) -> Vec<String> {
    spec.options
        .iter()
        .map(|o| match o {
            ChoiceItem::Feat(id) => id.id().to_string(),
            other => panic!("not a feat: {other:?}"),
        })
        .collect()
}

/// Levels `hero` once: the class, then each prompt in turn, Ability Score Improvement where a
/// feat is asked, `improve` for it, and otherwise the first options. Returns the Feat choice.
fn level_up(
    engine_state: &mut EngineState,
    hero: Entity,
    class: &str,
    improve: &HashMap<Ability, u8>,
) -> Option<ChoiceSpec> {
    let mut session = LevelUpSession::new(&engine_state.world, hero);
    let mut feat_choice = None;
    for _ in 0..30 {
        let Some(prompt) = session.pending_prompts().first().cloned() else {
            break;
        };
        let decision = match &prompt {
            LevelUpPrompt::Choice(spec) if spec.label == "Class" => class_choice(spec, class),
            LevelUpPrompt::Choice(spec) if spec.label == "Feat" => {
                feat_choice = Some(spec.clone());
                LevelUpDecision::from_choice(
                    spec.id.clone(),
                    vec![ChoiceItem::Feat(FeatId::new("nat20_core", ASI))],
                )
            }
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
            LevelUpPrompt::AbilityScores(..) => panic!("{class}: ability scores asked at level 4"),
        };
        session
            .advance(engine_state, &decision)
            .unwrap_or_else(|e| panic!("{class}: {prompt:?} refused {decision:?}: {e:?}"));
    }
    assert!(
        session.is_complete(),
        "{class}: still asks {:?}",
        session.pending_prompts()
    );
    feat_choice
}

fn level(engine_state: &EngineState, hero: Entity) -> u8 {
    systems::helpers::get_component::<CharacterLevels>(&engine_state.world, hero).total_level()
}

/// Levels the scenario's `hero` once; see [`level_up`].
fn level_hero(
    scenario: &mut Scenario,
    class: &str,
    improve: &HashMap<Ability, u8>,
) -> Option<ChoiceSpec> {
    let hero = scenario.entity("hero");
    level_up(&mut scenario.engine_state, hero, class, improve)
}

fn score(scenario: &Scenario, ability: Ability) -> i32 {
    systems::helpers::get_component::<AbilityScoreMap>(
        &scenario.engine_state.world,
        scenario.entity("hero"),
    )
    .get(&ability)
    .total()
}

fn max_hit_points(scenario: &Scenario) -> u32 {
    systems::helpers::get_component::<HitPoints>(
        &scenario.engine_state.world,
        scenario.entity("hero"),
    )
    .max()
}

#[test]
fn every_class_in_core_reaches_level_4_by_ability_score_improvement() {
    for (template, class) in HEROES {
        let mut scenario = level_three(template);
        let before = score(&scenario, Ability::Constitution);
        level_hero(
            &mut scenario,
            class,
            &HashMap::from([(Ability::Constitution, 2)]),
        )
        .unwrap_or_else(|| panic!("{class}: no Feat choice at level 4"));
        assert_eq!(
            level(&scenario.engine_state, scenario.entity("hero")),
            4,
            "{class}"
        );
        assert_eq!(
            score(&scenario, Ability::Constitution),
            before + 2,
            "{class}: Constitution"
        );

        // SRD 5.2.1: a Constitution modifier that rises raises the Hit Points of every level
        let mut other = level_three(template);
        level_hero(&mut other, class, &HashMap::from([(Ability::Charisma, 2)]))
            .unwrap_or_else(|| panic!("{class}: no Feat choice at level 4"));
        assert_eq!(
            max_hit_points(&scenario),
            max_hit_points(&other) + 4,
            "{class}: Hit Points after Constitution +2 at level 4"
        );
    }
}

#[test]
fn every_feat_in_the_registry_has_a_kind_or_is_a_class_option() {
    // A feat without a kind is offered only by its own class's choice; a new one (an upstream
    // sync's, say) would otherwise drop silently out of the level 4 choice
    const CLASS_OPTIONS: [&str; 36] = [
        "nat20_core::feat.divine_order.protector",
        "nat20_core::feat.divine_order.thaumaturge",
        "nat20_core::feat.fighting_style.blessed_warrior",
        "nat20_core::feat.fighting_style.druidic_warrior",
        "nat20_core::feat.metamagic.careful_spell",
        "nat20_core::feat.metamagic.distant_spell",
        "nat20_core::feat.metamagic.empowered_spell",
        "nat20_core::feat.metamagic.extended_spell",
        "nat20_core::feat.metamagic.heightened_spell",
        "nat20_core::feat.metamagic.quickened_spell",
        "nat20_core::feat.metamagic.seeking_spell",
        "nat20_core::feat.metamagic.subtle_spell",
        "nat20_core::feat.metamagic.transmuted_spell",
        "nat20_core::feat.metamagic.twinned_spell",
        "nat20_core::feat.primal_order.magician",
        "nat20_core::feat.primal_order.warden",
        "nat20_core::feat.warlock.invocation.agonizing_blast.chill_touch",
        "nat20_core::feat.warlock.invocation.agonizing_blast.eldritch_blast",
        "nat20_core::feat.warlock.invocation.agonizing_blast.poison_spray",
        "nat20_core::feat.warlock.invocation.agonizing_blast.true_strike",
        "nat20_core::feat.warlock.invocation.armor_of_shadows",
        "nat20_core::feat.warlock.invocation.devils_sight",
        "nat20_core::feat.warlock.invocation.eldritch_mind",
        "nat20_core::feat.warlock.invocation.eldritch_spear.eldritch_blast",
        "nat20_core::feat.warlock.invocation.eldritch_spear.poison_spray",
        "nat20_core::feat.warlock.invocation.fiendish_vigor",
        "nat20_core::feat.warlock.invocation.lessons_of_the_first_ones",
        "nat20_core::feat.warlock.invocation.mask_of_many_faces",
        "nat20_core::feat.warlock.invocation.misty_visions",
        "nat20_core::feat.warlock.invocation.pact_of_the_blade",
        "nat20_core::feat.warlock.invocation.pact_of_the_chain",
        "nat20_core::feat.warlock.invocation.pact_of_the_tome",
        "nat20_core::feat.warlock.invocation.repelling_blast.chill_touch",
        "nat20_core::feat.warlock.invocation.repelling_blast.eldritch_blast",
        "nat20_core::feat.warlock.invocation.repelling_blast.poison_spray",
        "nat20_core::feat.warlock.invocation.repelling_blast.true_strike",
    ];
    for id in FeatsRegistry::keys() {
        let feat = FeatsRegistry::get(id).unwrap();
        assert_eq!(
            feat.category().is_none(),
            // Every Beast's form is a feat of its own (`gen_wild_shape_forms.py`)
            CLASS_OPTIONS.contains(&id.to_string().as_str())
                || id.to_string().starts_with("nat20_core::feat.wild_shape."),
            "{id}: kind {:?}",
            feat.category()
        );
    }
}

#[test]
fn the_level_4_feat_choice_puts_the_improvement_first_and_offers_no_divine_order() {
    for (template, class) in HEROES {
        let mut scenario = level_three(template);
        let spec = level_hero(
            &mut scenario,
            class,
            &HashMap::from([(Ability::Constitution, 1), (Ability::Wisdom, 1)]),
        )
        .unwrap();
        let offered = feat_ids(&spec);
        assert_eq!(offered[0], ASI, "{class}: {offered:?}");
        assert!(
            !offered
                .iter()
                .any(|id| id.starts_with("feat.divine_order.")),
            "{class}: {offered:?}"
        );
        let held = systems::feats::feats(&scenario.engine_state.world, scenario.entity("hero"));
        for id in &offered {
            let feat = FeatsRegistry::get(&FeatId::new("nat20_core", id)).unwrap();
            assert!(feat.category().is_some(), "{class}: {id} has no kind");
            if !feat.is_repeatable() {
                // `held` is after the level-up, so the improvement just taken is in it
                assert!(
                    !held.contains(feat.id()) || id == ASI,
                    "{class}: {id} offered though held"
                );
            }
        }
    }
}

#[test]
fn every_origin_feat_the_hero_lacks_is_offered_at_level_4() {
    for (template, class) in HEROES {
        let mut scenario = level_three(template);
        let held: HashSet<FeatId> =
            systems::feats::feats(&scenario.engine_state.world, scenario.entity("hero"))
                .iter()
                .cloned()
                .collect();
        let offered = feat_ids(
            &level_hero(
                &mut scenario,
                class,
                &HashMap::from([(Ability::Constitution, 2)]),
            )
            .unwrap(),
        );
        for id in FeatsRegistry::keys() {
            let feat = FeatsRegistry::get(id).unwrap();
            if feat.category() != Some(FeatCategory::Origin) {
                continue;
            }
            let expected = feat.is_repeatable() || !held.contains(id);
            assert_eq!(
                offered.contains(&id.id().to_string()),
                expected,
                "{class}: {id} (held {})",
                held.contains(id)
            );
        }
    }
}

#[test]
fn only_a_class_with_the_fighting_style_feature_is_offered_the_styles_it_lacks() {
    let styles: Vec<(FeatId, String)> = FeatsRegistry::keys()
        .filter(|id| {
            FeatsRegistry::get(id).unwrap().category() == Some(FeatCategory::FightingStyle)
        })
        .map(|id| (id.clone(), id.id().to_string()))
        .collect();
    assert!(styles.len() >= 3);
    for (template, class) in HEROES {
        let mut scenario = level_three(template);
        let held: HashSet<FeatId> =
            systems::feats::feats(&scenario.engine_state.world, scenario.entity("hero"))
                .iter()
                .cloned()
                .collect();
        let offered = feat_ids(
            &level_hero(
                &mut scenario,
                class,
                &HashMap::from([(Ability::Constitution, 2)]),
            )
            .unwrap(),
        );
        for (id, name) in &styles {
            let has_the_feature = matches!(class, "class.fighter" | "class.paladin");
            let expected = has_the_feature && !held.contains(id);
            assert_eq!(offered.contains(name), expected, "{class}: {name}");
        }
    }
}

/// The feature lets a Ranger take a style at level 4, whatever its choice gave at level 2:
/// Druidic Warrior is no style itself.
#[test]
fn a_ranger_with_druidic_warrior_is_offered_every_style_at_level_4() {
    let mut scenario = level_three("hero.ranger");
    let ranger = scenario.entity("hero");
    systems::feats::replace_feat(
        &mut scenario.engine_state,
        ranger,
        &FeatId::new("nat20_core", "feat.fighting_style.archery"),
        &FeatId::new("nat20_core", "feat.fighting_style.druidic_warrior"),
    )
    .unwrap();
    let raise = HashMap::from([(Ability::Constitution, 2)]);
    let offered = feat_ids(&level_hero(&mut scenario, "class.ranger", &raise).unwrap());
    for style in ["archery", "defense", "two_weapon_fighting"] {
        let style = format!("feat.fighting_style.{style}");
        assert!(offered.contains(&style), "{style} not in {offered:?}");
    }
}

/// ENG-51: a Cleric who prepared Aid at level 3, the level the Life Domain grants it, still
/// levels to 4.
#[test]
fn a_cleric_who_prepared_a_domain_spell_at_level_3_reaches_level_4() {
    let mut template = fixtures::creatures::heroes::cleric(3);
    let cleric = nat20_core::components::id::ClassId::new("nat20_core", "class.cleric");
    let prepares = |spell: &str| {
        let spell = SpellId::new("nat20_core", format!("spell.{spell}"));
        LevelUpDecision::spells("choice.spells", &cleric, &None, vec![spell])
    };
    let at_level_3 = template
        .level_up_decisions
        .iter_mut()
        .find(|decision| **decision == prepares("hold_person"))
        .expect("the fixture's spell of level 3");
    *at_level_3 = prepares("aid");
    let mut engine_state = fixtures::engine::engine_state();
    let hero = template
        .spawn(&mut engine_state, None)
        .unwrap_or_else(|e| panic!("level 3 with Aid: {e:?}"));
    level_up(
        &mut engine_state,
        hero,
        "class.cleric",
        &HashMap::from([(Ability::Wisdom, 2)]),
    );
    assert_eq!(level(&engine_state, hero), 4);
}
