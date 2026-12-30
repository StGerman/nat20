extern crate nat20_core;

use std::collections::HashSet;

use nat20_core::{
    components::{
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageComponentResult, DamageRollResult, DamageType},
        dice::{DiceSet, DiceSetResult, DieSize},
        id::{BackgroundId, ClassId, FeatId, ItemId, ResourceId, SpeciesId},
        items::equipment::weapon::WeaponKind,
        level_up::{ChoiceItem, LevelUpPrompt},
        modifier::{ModifierKindResult, ModifierResult, ModifierSource},
        proficiency::ProficiencyLevel,
        skill::{Skill, SkillSet},
        species::CreatureSize,
        spells::spellbook::{GrantedSpellSource, SpellSource},
    },
    entities::creature::Character,
    registry::registry::{BackgroundsRegistry, ClassesRegistry, SpellsRegistry},
    systems::{self, level_up::LevelUpDecision, time::RestKind},
    test_utils::{
        fixtures,
        scenario::{Operator, Scenario},
    },
};
use rstest::rstest;
use uom::si::{f32::Length, length::foot};

const SAVAGE_ATTACKER: &str = "nat20_core::feat.savage_attacker";
const SKILLED: &str = "nat20_core::feat.skilled";
const ALERT: &str = "nat20_core::feat.alert";
const MAGIC_INITIATE_CLERIC: &str = "nat20_core::feat.magic_initiate.cleric";
const MAGIC_INITIATE_DRUID: &str = "nat20_core::feat.magic_initiate.druid";
const MAGIC_INITIATE_WIZARD: &str = "nat20_core::feat.magic_initiate.wizard";

fn id<T: std::str::FromStr>(id: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    id.parse().unwrap()
}

/// A level 1 Human Fighter who takes Skilled as the Versatile origin feat.
fn human_fighter_decisions() -> Vec<LevelUpDecision> {
    vec![
        LevelUpDecision::single_choice(ChoiceItem::Species(id::<SpeciesId>(
            "nat20_core::species.human",
        ))),
        // Skillful
        LevelUpDecision::SkillProficiency(HashSet::from([Skill::Insight])),
        // Versatile
        LevelUpDecision::single_choice_with_id(
            "choice.human.versatile",
            ChoiceItem::Feat(id::<FeatId>(SKILLED)),
        ),
        // Skilled
        LevelUpDecision::SkillProficiency(HashSet::from([
            Skill::Medicine,
            Skill::Persuasion,
            Skill::Stealth,
        ])),
        LevelUpDecision::single_choice(ChoiceItem::Background(id::<BackgroundId>(
            "nat20_core::background.soldier",
        ))),
        LevelUpDecision::single_choice(ChoiceItem::Class(id::<ClassId>(
            "nat20_core::class.fighter",
        ))),
        LevelUpDecision::AbilityScores(
            ClassesRegistry::get(&id::<ClassId>("nat20_core::class.fighter"))
                .unwrap()
                .default_abilities
                .clone(),
        ),
        LevelUpDecision::single_choice_with_id(
            "choice.fighting_style",
            ChoiceItem::Feat(id::<FeatId>("nat20_core::feat.fighting_style.defense")),
        ),
        LevelUpDecision::SkillProficiency(HashSet::from([Skill::Athletics, Skill::Perception])),
        LevelUpDecision::single_choice_with_id(
            "choice.starting_equipment.fighter",
            ChoiceItem::Equipment {
                items: Vec::new(),
                money: "155 GP".to_string(),
            },
        ),
        LevelUpDecision::single_choice_with_id(
            "choice.tool_proficiency.soldier",
            ChoiceItem::ToolProficiency(ItemId::new("nat20_core", "item.gaming_set_dice")),
        ),
        LevelUpDecision::single_choice_with_id(
            "choice.starting_equipment.soldier",
            ChoiceItem::Equipment {
                items: Vec::new(),
                money: "50 GP".to_string(),
            },
        ),
    ]
}

#[test]
fn human_asks_for_a_skill_and_an_origin_feat() {
    let mut engine_state = fixtures::engine::engine_state();
    let character =
        nat20_core::entities::common::spawn_bundle(&mut engine_state, Character::default(), None);

    let prompts = systems::species::set_species(
        &mut engine_state,
        character,
        &id("nat20_core::species.human"),
    );

    assert_eq!(prompts.len(), 2, "{prompts:#?}");
    let LevelUpPrompt::SkillProficiency {
        skills, choices, ..
    } = &prompts[0]
    else {
        panic!("Expected Skillful first: {prompts:#?}");
    };
    assert_eq!(*choices, 1);
    assert_eq!(skills.len(), 18);
    let LevelUpPrompt::Choice(versatile) = &prompts[1] else {
        panic!("Expected Versatile second: {prompts:#?}");
    };
    assert_eq!(versatile.id, "choice.human.versatile");
    assert_eq!(
        versatile.options,
        vec![
            ChoiceItem::Feat(id(ALERT)),
            ChoiceItem::Feat(id(MAGIC_INITIATE_CLERIC)),
            ChoiceItem::Feat(id(MAGIC_INITIATE_DRUID)),
            ChoiceItem::Feat(id(MAGIC_INITIATE_WIZARD)),
            ChoiceItem::Feat(id(SAVAGE_ATTACKER)),
            ChoiceItem::Feat(id(SKILLED)),
        ]
    );
}

#[test]
fn human_fighter_with_skilled() {
    let mut engine_state = fixtures::engine::engine_state();
    let character =
        nat20_core::entities::common::spawn_bundle(&mut engine_state, Character::default(), None);

    systems::level_up::apply_level_up_decision(
        &mut engine_state,
        character,
        1,
        &human_fighter_decisions(),
    );

    let world = &engine_state.world;
    assert_eq!(
        *systems::helpers::get_component::<CreatureSize>(world, character),
        CreatureSize::Medium
    );
    assert_eq!(
        systems::movement::speed(&engine_state, character).total_speed(),
        Length::new::<foot>(30.0)
    );

    let feats = systems::feats::feats(world, character).clone();
    assert!(feats.contains(&id(SKILLED)), "{feats:?}");
    // Soldier's origin feat
    assert!(feats.contains(&id(SAVAGE_ATTACKER)), "{feats:?}");

    let skills = systems::helpers::get_component::<SkillSet>(world, character);
    for skill in [
        Skill::Insight,
        Skill::Medicine,
        Skill::Persuasion,
        Skill::Stealth,
        Skill::Athletics,
        Skill::Intimidation,
        Skill::Perception,
    ] {
        assert_eq!(
            skills.get(&skill).proficiency().map(|p| p.level()),
            Some(&ProficiencyLevel::Proficient),
            "{skill:?}"
        );
    }
    assert_eq!(skills.get(&Skill::Arcana).proficiency(), None);
}

#[test]
fn backgrounds_match_the_srd() {
    use nat20_core::components::ability::Ability::*;

    for (background, abilities, feat) in [
        (
            "nat20_core::background.soldier",
            [Strength, Dexterity, Constitution],
            Some(SAVAGE_ATTACKER),
        ),
        (
            "nat20_core::background.sage",
            [Constitution, Intelligence, Wisdom],
            Some(MAGIC_INITIATE_WIZARD),
        ),
        (
            "nat20_core::background.criminal",
            [Dexterity, Constitution, Intelligence],
            Some(ALERT),
        ),
        (
            "nat20_core::background.acolyte",
            [Intelligence, Wisdom, Charisma],
            Some(MAGIC_INITIATE_CLERIC),
        ),
    ] {
        let definition = BackgroundsRegistry::get(&id(background)).unwrap();
        let actual: HashSet<_> = definition.ability_scores.iter().collect();
        assert_eq!(actual, abilities.iter().collect(), "{background}");
        if let Some(feat) = feat {
            assert_eq!(definition.feat, id(feat), "{background}");
        }
    }
}

fn weapon_damage(rolls: Vec<u32>) -> DamageRollResult {
    let mut result = DamageRollResult {
        components: vec![DamageComponentResult {
            result: ModifierResult::from_iter([
                (
                    ModifierSource::Base,
                    ModifierKindResult::Dice(DiceSetResult::new(
                        DiceSet::new(rolls.len() as u32, DieSize::D8),
                        rolls,
                    )),
                ),
                (
                    ModifierSource::Ability(nat20_core::components::ability::Ability::Strength),
                    ModifierKindResult::Flat(3),
                ),
            ]),
            damage_type: DamageType::Slashing,
        }],
        total: 0,
        crit: false,
        reductions: Vec::new(),
    };
    result.recalculate_total();
    result
}

#[test]
fn reroll_never_lowers_the_weapon_dice() {
    // A maximum roll can't be beaten, so it's always kept
    let mut max = weapon_damage(vec![8]);
    assert!(!max.reroll_base_dice_keep_higher());
    assert_eq!(max.total, 11);

    // From a minimum roll the total only ever goes up, and the flat modifier stays
    let mut kept = 0;
    for _ in 0..50 {
        let mut min = weapon_damage(vec![1, 1]);
        if min.reroll_base_dice_keep_higher() {
            kept += 1;
        }
        assert!(min.total >= 5, "{min:?}");
        assert_eq!(
            min.components[0]
                .result
                .clone()
                .iter_mut()
                .find(|(source, _)| matches!(source, ModifierSource::Ability(_)))
                .map(|(_, result)| result.total()),
            Some(3)
        );
    }
    assert!(kept > 0);
}

fn duel() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], false)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    scenario
}

fn force_attack(scenario: &mut Scenario, outcome: D20CheckOutcome) {
    scenario.probe("fighter").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
        outcome,
    );
}

fn attack(scenario: &mut Scenario) {
    scenario
        .act("fighter", "action.melee_attack")
        .target_entity("goblin")
        .perform();
}

/// Whether Savage Attacker is still unused this turn. Asking marks it as used.
fn savage_attacker_unused(scenario: &Scenario) -> bool {
    scenario
        .engine_state
        .use_once_per_turn(scenario.entity("fighter"), SAVAGE_ATTACKER)
}

#[test]
fn a_miss_does_not_use_savage_attacker() {
    let mut scenario = duel();
    scenario
        .probe("fighter")
        .assert_effect("effect.feat.savage_attacker");
    scenario
        .encounter()
        .initiative_order(vec!["fighter", "goblin"])
        .build();

    // A miss doesn't use it
    force_attack(&mut scenario, D20CheckOutcome::CriticalFailure);
    attack(&mut scenario);
    assert!(savage_attacker_unused(&scenario));
}

#[test]
fn savage_attacker_once_per_turn() {
    let mut scenario = duel();
    scenario
        .encounter()
        .initiative_order(vec!["fighter", "goblin"])
        .build();

    force_attack(&mut scenario, D20CheckOutcome::Success);
    attack(&mut scenario);
    assert!(!savage_attacker_unused(&scenario));

    // A new turn (the goblin's) makes it available again, e.g. for an opportunity attack
    scenario.probe("fighter").end_turn();
    assert!(savage_attacker_unused(&scenario));
    assert!(!savage_attacker_unused(&scenario));
}

#[test]
fn once_per_turn_is_always_available_out_of_combat() {
    let scenario = duel();
    assert!(savage_attacker_unused(&scenario));
    assert!(savage_attacker_unused(&scenario));
}

#[test]
fn alert_adds_the_proficiency_bonus_to_initiative() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .spawn();
    let fighter = scenario.entity("fighter");

    let initiative = |scenario: &Scenario| {
        systems::helpers::get_component::<SkillSet>(&scenario.engine_state.world, fighter)
            .get(&Skill::Initiative)
            .clone()
    };
    assert_eq!(initiative(&scenario).proficiency(), None);

    let prompts =
        systems::feats::add_feat(&mut scenario.engine_state, fighter, &id(ALERT)).unwrap();
    assert!(prompts.is_empty(), "{prompts:#?}");

    let check = initiative(&scenario);
    let proficiency = check
        .proficiency()
        .expect("Alert grants Initiative proficiency");
    assert_eq!(proficiency.level(), &ProficiencyLevel::Proficient);
    // Level 5: a Proficiency Bonus of 3 on top of the Dexterity modifier
    let roll = check.roll_hooks(&scenario.engine_state, fighter);
    assert_eq!(
        roll.modifiers()
            .get(&ModifierSource::Proficiency(ProficiencyLevel::Proficient)),
        Some(&ModifierKindResult::Flat(3)),
        "{roll:#?}"
    );
}

#[rstest]
#[case::cleric("cleric", MAGIC_INITIATE_CLERIC)]
#[case::druid("druid", MAGIC_INITIATE_DRUID)]
#[case::wizard("wizard", MAGIC_INITIATE_WIZARD)]
fn magic_initiate_asks_for_two_cantrips_and_a_level_1_spell_from_its_list(
    #[case] list: &str,
    #[case] feat: &str,
) {
    let mut engine_state = fixtures::engine::engine_state();
    let character =
        nat20_core::entities::common::spawn_bundle(&mut engine_state, Character::default(), None);

    let prompts = systems::feats::add_feat(&mut engine_state, character, &id(feat)).unwrap();

    assert_eq!(prompts.len(), 2, "{prompts:#?}");
    for (prompt, choice_id, picks, level) in [
        (&prompts[0], "cantrips", 2, 0),
        (&prompts[1], "spell", 1, 1),
    ] {
        let LevelUpPrompt::Choice(choice) = prompt else {
            panic!("Expected a choice: {prompt:#?}");
        };
        assert_eq!(
            choice.id,
            format!("choice.magic_initiate.{list}.{choice_id}")
        );
        assert_eq!(choice.picks, picks);
        for option in &choice.options {
            let ChoiceItem::Spell(spell, source) = option else {
                panic!("Expected a spell: {option:#?}");
            };
            let class: ClassId = id(&format!("nat20_core::class.{list}"));
            assert!(
                ClassesRegistry::get(&class)
                    .unwrap()
                    .spellcasting_rules(&None)
                    .unwrap()
                    .spell_list
                    .contains(spell),
                "{spell} is not on the {list}'s list"
            );
            assert_eq!(
                SpellsRegistry::get(spell).unwrap().base_level(),
                level,
                "{spell}"
            );
            assert_eq!(
                source,
                &SpellSource::Granted {
                    source: GrantedSpellSource::Feat(id(feat)),
                    level,
                }
            );
        }
    }
}

/// The Acolyte Paladin of the fixtures took Healing Word, which no Paladin prepares:
/// one free cast a Long Rest, and any spell slot
#[test]
fn magic_initiate_casts_its_level_1_spell_free_once_then_with_slots() {
    const FREE_CAST: &str = "nat20_core::resource.feat.magic_initiate.cleric";
    const SLOT: &str = "nat20_core::resource.spell_slot";
    const HEALING_WORD: &str = "action.healing_word";

    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("paladin", "hero.paladin")
        .level(2)
        .spawn();

    for (paid_with, free_left, slots_left) in [(FREE_CAST, 0, 2), (SLOT, 0, 1), (SLOT, 0, 0)] {
        scenario
            .probe("paladin")
            .assert_action_available(HEALING_WORD)
            .act(HEALING_WORD)
            .context_filter(|_, cost| cost.contains_key(&id::<ResourceId>(paid_with)))
            .target_entity("paladin")
            .perform();
        scenario
            .probe("paladin")
            .end_turn()
            .assert_resource(FREE_CAST, Operator::Equal(free_left))
            .assert_resource_tiered(SLOT, 1, Operator::Equal(slots_left));
    }

    scenario
        .probe("paladin")
        .assert_action_unavailable(HEALING_WORD)
        .rest(RestKind::Long)
        .assert_resource(FREE_CAST, Operator::Equal(1))
        .assert_action_available(HEALING_WORD);
}

/// "any spell slots you have": a level 3 Cleric's level 2 slots too, for a spell the
/// Cleric hasn't prepared
#[test]
fn magic_initiate_casts_its_level_1_spell_with_higher_slots() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .level(3)
        .spawn();
    let cleric = scenario.entity("cleric");
    systems::spells::add_spell(
        &mut scenario.engine_state,
        cleric,
        &id("nat20_core::spell.unseen_servant"),
        &SpellSource::Granted {
            source: GrantedSpellSource::Feat(id(MAGIC_INITIATE_WIZARD)),
            level: 1,
        },
    )
    .unwrap();

    let actions = systems::actions::all_actions(&scenario.engine_state, cleric);
    let mut levels: Vec<u8> = actions[&id("nat20_core::action.unseen_servant")]
        .iter()
        .filter(|(context, _)| !context.spell.as_ref().unwrap().ritual)
        .map(|(context, _)| context.spell.as_ref().unwrap().level)
        .collect();
    levels.sort();
    // The free cast, then a slot of each level, beside the Ritual
    assert_eq!(levels, [1, 1, 2]);
}

/// A Human takes the Wizard feat with Versatile and the Cleric one from Acolyte
#[test]
fn a_human_acolyte_has_both_magic_initiates() {
    let mut engine_state = fixtures::engine::engine_state();
    let character =
        nat20_core::entities::common::spawn_bundle(&mut engine_state, Character::default(), None);
    let decisions = [
        vec![
            LevelUpDecision::single_choice(ChoiceItem::Species(id("nat20_core::species.human"))),
            LevelUpDecision::SkillProficiency(HashSet::from([Skill::Performance])),
            LevelUpDecision::single_choice_with_id(
                "choice.human.versatile",
                ChoiceItem::Feat(id(MAGIC_INITIATE_WIZARD)),
            ),
            fixtures::creatures::heroes::magic_initiate_cantrips(
                "wizard",
                ["spell.prestidigitation", "spell.minor_illusion"],
            ),
            fixtures::creatures::heroes::magic_initiate_level_1("wizard", "spell.unseen_servant"),
        ],
        // The rest of the fixture's level 1, after its species and subspecies
        fixtures::creatures::heroes::paladin(1).level_up_decisions[2..].to_vec(),
    ]
    .concat();

    systems::level_up::apply_level_up_decision(&mut engine_state, character, 1, &decisions);

    let feats = systems::feats::feats(&engine_state.world, character).clone();
    assert!(feats.contains(&id(MAGIC_INITIATE_CLERIC)), "{feats:?}");
    assert!(feats.contains(&id(MAGIC_INITIATE_WIZARD)), "{feats:?}");
    let actions = systems::actions::all_actions(&engine_state, character);
    for action in [
        "thaumaturgy",
        "guidance",
        "healing_word",
        "prestidigitation",
        "minor_illusion",
        "unseen_servant",
    ] {
        assert!(
            actions.contains_key(&id(&format!("nat20_core::action.{action}"))),
            "{action}"
        );
    }
}

/// Each Magic Initiate is taken once, so a Human who took the Cleric one can't be an
/// Acolyte, who is granted it
#[test]
fn a_background_whose_feat_is_already_taken_is_refused() {
    let mut engine_state = fixtures::engine::engine_state();
    let character =
        nat20_core::entities::common::spawn_bundle(&mut engine_state, Character::default(), None);
    systems::feats::add_feat(&mut engine_state, character, &id(MAGIC_INITIATE_CLERIC)).unwrap();
    let mut session = systems::level_up::LevelUpSession::new(&engine_state.world, character);
    session
        .advance(
            &mut engine_state,
            &LevelUpDecision::single_choice(ChoiceItem::Species(id("nat20_core::species.orc"))),
        )
        .unwrap();

    for (background, taken) in [("acolyte", false), ("sage", true)] {
        let result = session.advance(
            &mut engine_state,
            &LevelUpDecision::single_choice(ChoiceItem::Background(id(&format!(
                "nat20_core::background.{background}"
            )))),
        );
        assert_eq!(result.is_ok(), taken, "{background}: {result:?}");
    }
}

/// A spell the cleric prepares and also took with Magic Initiate keeps its slot
/// casts beside the free one
#[test]
fn magic_initiate_adds_a_free_cast_beside_the_class_casts_of_the_same_spell() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .level(3)
        .spawn();
    let cleric = scenario.entity("cleric");
    systems::spells::add_spell(
        &mut scenario.engine_state,
        cleric,
        &id("nat20_core::spell.bless"),
        &SpellSource::Granted {
            source: GrantedSpellSource::Feat(id(MAGIC_INITIATE_CLERIC)),
            level: 1,
        },
    )
    .unwrap();

    let actions = systems::actions::all_actions(&scenario.engine_state, cleric);
    let bless = &actions[&id("nat20_core::action.bless")];
    let granted = bless
        .iter()
        .filter(|(context, _)| {
            matches!(
                context.spell.as_ref().map(|spell| &spell.source),
                Some(SpellSource::Granted { .. })
            )
        })
        .count();
    assert_eq!(granted, 1, "{bless:#?}");
    assert!(bless.len() > granted, "no slot casts left: {bless:#?}");
}
