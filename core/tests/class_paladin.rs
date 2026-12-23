extern crate nat20_core;

use nat20_core::{
    components::{
        actions::action::ActionConditionResolution,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageRollResult, DamageType},
        dice::{DiceSet, DieSize},
        effects::effect::{EffectEntiyReference, EffectInstanceTemplate, EffectLifetimeTemplate},
        items::equipment::weapon::WeaponKind,
        modifier::{ModifierKindResult, ModifierSource},
        time::{TimeDuration, TurnBoundary},
    },
    engine::{action_prompt::ActionPromptKind, event::EventKind},
    systems::{self, time::RestKind},
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;

const LAY_ON_HANDS: &str = "resource.paladin.lay_on_hands";
const PALADINS_SMITE: &str = "resource.paladin.paladins_smite";
const SLOT: &str = "resource.spell_slot";

fn spawn_paladin(scenario: &mut Scenario, level: u8) {
    scenario
        .spawn_hero("paladin", "hero.paladin")
        .level(level)
        .faction("faction.players")
        .spawn();
    scenario
        .probe("paladin")
        .equip("item.chain_mail")
        .equip("item.shield")
        .equip("item.longsword");
}

/// A Paladin, a level 3 Fighter ally and `monster`, in reach of each other, on the
/// Paladin's turn.
fn fight(level: u8, monster: &str) -> Scenario {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, level);
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(3)
        .position([0.0, 0.0, 1.0], false)
        .spawn();
    scenario
        .spawn_monster("monster", monster)
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["paladin", "fighter", "monster"])
        .build();
    scenario
}

fn attack(scenario: &mut Scenario, outcome: D20CheckOutcome) {
    scenario
        .probe("paladin")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
            outcome,
        )
        .act("action.melee_attack")
        .target_entity("monster")
        .perform();
}

/// The slot levels Divine Smite is offered at, 0 for the free cast
fn smites_offered(scenario: &Scenario) -> Vec<u8> {
    let paladin = scenario.entity("paladin");
    let Some(prompt) = scenario.engine_state.next_prompt_entity(paladin) else {
        return Vec::new();
    };
    let ActionPromptKind::Reactions { options, .. } = &prompt.kind else {
        return Vec::new();
    };
    let mut levels: Vec<u8> = options
        .get(&paladin)
        .into_iter()
        .flatten()
        .filter(|option| option.action_id == "action.divine_smite".into())
        .map(|option| {
            if option.resource_cost.contains_key(&PALADINS_SMITE.into()) {
                0
            } else {
                option.context.spell.as_ref().unwrap().level
            }
        })
        .collect();
    levels.sort();
    levels
}

fn smite(scenario: &mut Scenario, free: bool) {
    scenario
        .react("paladin")
        .option_filter(move |option| {
            option.action_id == "action.divine_smite".into()
                && option.resource_cost.contains_key(&PALADINS_SMITE.into()) == free
        })
        .perform();
}

/// The Paladin's last damage roll, with every reaction to it applied
fn last_damage_roll(scenario: &Scenario) -> DamageRollResult {
    scenario
        .event_filter()
        .actor("paladin")
        .filter()
        .into_iter()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollResolved { result, .. } => Some(result.clone()),
            _ => None,
        })
        .expect("the paladin rolled damage")
}

/// The dice Divine Smite added to a roll; it must be Radiant and in the total
fn smite_dice(roll: &DamageRollResult) -> Option<DiceSet> {
    assert_eq!(
        roll.total,
        roll.components
            .iter()
            .map(|component| component.result.total())
            .sum::<i32>()
    );
    let source = ModifierSource::Action("action.divine_smite".into());
    roll.components.iter().find_map(|component| {
        component.result.iter().find_map(|(from, value)| {
            if *from != source {
                return None;
            }
            assert_eq!(component.damage_type, DamageType::Radiant);
            let ModifierKindResult::Dice(dice) = value else {
                panic!("Divine Smite rolls dice, not {value:?}");
            };
            Some(dice.dice())
        })
    })
}

fn damaged_fighter(scenario: &mut Scenario, missing: u32) -> u32 {
    scenario
        .probe("fighter")
        .damage(missing, DamageType::Slashing);
    scenario.probe("fighter").hp()
}

fn lay_on_hands(scenario: &mut Scenario, variant: &str, target: &str) {
    scenario
        .act("paladin", "action.paladin.lay_on_hands")
        .variant(format!("variant.lay_on_hands.{variant}").as_str())
        .target_entity(target)
        .perform();
}

fn poison_for_a_minute(scenario: &mut Scenario, handle: &str) {
    let entity = scenario.entity(handle);
    systems::effects::add_effect_template(
        &mut scenario.engine_state,
        entity,
        entity,
        ModifierSource::Custom("Test poison".to_string()),
        &EffectInstanceTemplate {
            effect_id: "effect.condition.poisoned".into(),
            lifetime: EffectLifetimeTemplate::TurnBoundary {
                entity: EffectEntiyReference::Applier,
                boundary: TurnBoundary::Start,
                duration: TimeDuration::from_turns(10),
            },
            end_condition: None,
            grapple: None,
        },
        None,
        ActionConditionResolution::Unconditional,
    );
    scenario
        .probe(handle)
        .assert_effect("effect.condition.poisoned");
}

#[test]
fn a_level_1_paladin_has_the_srd_numbers() {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 1);
    // 10 + 1 (Constitution 13)
    assert_eq!(scenario.probe("paladin").max_hp(), 11);
    // Chain mail 16 + shield 2
    assert_eq!(scenario.probe("paladin").armor_class(), 18);
    scenario
        .probe("paladin")
        .assert_resource(LAY_ON_HANDS, Operator::Equal(5))
        // Half a caster's level, rounded up
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2))
        .assert_no_resource(PALADINS_SMITE)
        .assert_no_action("action.divine_smite");
    for action in [
        "action.bless",
        "action.command",
        "action.paladin.lay_on_hands",
    ] {
        scenario.probe("paladin").assert_action_available(action);
    }
}

#[test]
fn a_level_2_paladin_has_the_srd_numbers() {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 2);
    // d10 + 1, then 6 + 1
    assert_eq!(scenario.probe("paladin").max_hp(), 18);
    // Chain mail 16 + shield 2 + the Defense style 1
    assert_eq!(scenario.probe("paladin").armor_class(), 19);
    scenario
        .probe("paladin")
        .assert_resource(LAY_ON_HANDS, Operator::Equal(10))
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2))
        .assert_resource(PALADINS_SMITE, Operator::Equal(1))
        // Always prepared, beside the three spells he chose
        .assert_has_action("action.divine_smite");
    for action in ["action.bless", "action.command", "action.cure_wounds"] {
        scenario.probe("paladin").assert_action_available(action);
    }
}

#[rstest]
// Never more than the target is missing, the pool holds or was asked for
#[case("full", 4, 4)]
#[case("full", 14, 10)]
#[case("five", 14, 5)]
#[case("five", 3, 3)]
#[case("one", 14, 1)]
#[case("full", 0, 0)]
fn lay_on_hands_draws_from_the_pool_what_it_restores(
    #[case] variant: &str,
    #[case] missing: u32,
    #[case] restored: u32,
) {
    let mut scenario = fight(2, "monster.goblin_warrior");
    let hurt = damaged_fighter(&mut scenario, missing);
    lay_on_hands(&mut scenario, variant, "fighter");
    scenario
        .probe("fighter")
        .assert_hp(Operator::Equal(hurt + restored));
    scenario
        .probe("paladin")
        .assert_resource(LAY_ON_HANDS, Operator::Equal(10 - restored as u8))
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource("resource.action", Operator::Equal(1));
}

#[test]
fn an_empty_pool_heals_nobody_until_a_long_rest() {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 2);
    scenario
        .probe("paladin")
        .damage(12, DamageType::Slashing)
        .assert_hp(Operator::Equal(6));
    // "a creature (which could be yourself)"
    lay_on_hands(&mut scenario, "full", "paladin");
    scenario
        .probe("paladin")
        .assert_hp(Operator::Equal(16))
        .assert_resource(LAY_ON_HANDS, Operator::Equal(0))
        .assert_action_unavailable("action.paladin.lay_on_hands");
    scenario
        .probe("paladin")
        .rest(RestKind::Short)
        .assert_resource(LAY_ON_HANDS, Operator::Equal(0));
    scenario
        .probe("paladin")
        .rest(RestKind::Long)
        .assert_resource(LAY_ON_HANDS, Operator::Equal(10));
}

#[test]
fn lay_on_hands_ends_poisoned_for_5_points() {
    let mut scenario = fight(2, "monster.goblin_warrior");
    let hurt = damaged_fighter(&mut scenario, 8);
    poison_for_a_minute(&mut scenario, "fighter");
    lay_on_hands(&mut scenario, "poisoned", "fighter");
    scenario
        .probe("fighter")
        .assert_no_effect("effect.condition.poisoned")
        // "those points don't also restore Hit Points"
        .assert_hp(Operator::Equal(hurt));
    scenario
        .probe("paladin")
        .assert_resource(LAY_ON_HANDS, Operator::Equal(5));
}

#[test]
fn ending_poisoned_takes_5_points_in_the_pool() {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 1);
    scenario.probe("paladin").damage(1, DamageType::Slashing);
    poison_for_a_minute(&mut scenario, "paladin");
    lay_on_hands(&mut scenario, "one", "paladin");
    scenario.probe("paladin").end_turn();
    scenario
        .act("paladin", "action.paladin.lay_on_hands")
        .variant("variant.lay_on_hands.poisoned")
        .target_entity("paladin")
        .assert_perform_fails();
    scenario
        .probe("paladin")
        .assert_resource(LAY_ON_HANDS, Operator::Equal(4))
        .assert_effect("effect.condition.poisoned");
}

#[test]
fn divine_smite_is_free_once_then_takes_a_slot() {
    let mut scenario = fight(2, "monster.knight");

    attack(&mut scenario, D20CheckOutcome::Success);
    assert_eq!(smites_offered(&scenario), [0, 1]);
    smite(&mut scenario, true);
    assert_eq!(
        smite_dice(&last_damage_roll(&scenario)),
        Some(DiceSet::new(2, DieSize::D8))
    );
    scenario
        .probe("paladin")
        .assert_resource(PALADINS_SMITE, Operator::Equal(0))
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2))
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource("resource.reaction", Operator::Equal(1));

    for creature in ["paladin", "fighter", "monster"] {
        scenario.probe(creature).end_turn();
    }
    attack(&mut scenario, D20CheckOutcome::Success);
    assert_eq!(smites_offered(&scenario), [1]);
    smite(&mut scenario, false);
    assert_eq!(
        smite_dice(&last_damage_roll(&scenario)),
        Some(DiceSet::new(2, DieSize::D8))
    );
    scenario
        .probe("paladin")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(1));
}

#[test]
fn the_free_smite_returns_on_a_long_rest() {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 2);
    scenario
        .spawn_monster("monster", "monster.knight")
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    attack(&mut scenario, D20CheckOutcome::Success);
    smite(&mut scenario, true);
    scenario
        .probe("paladin")
        .assert_resource(PALADINS_SMITE, Operator::Equal(0))
        .rest(RestKind::Short)
        .assert_resource(PALADINS_SMITE, Operator::Equal(0))
        .rest(RestKind::Long)
        .assert_resource(PALADINS_SMITE, Operator::Equal(1));
}

#[test]
fn a_smite_joins_the_damage_the_target_takes() {
    let mut scenario = fight(2, "monster.knight");
    let before = scenario.probe("monster").hp();
    attack(&mut scenario, D20CheckOutcome::Success);
    smite(&mut scenario, true);
    let roll = last_damage_roll(&scenario);
    scenario
        .probe("monster")
        .assert_hp(Operator::Equal(before - roll.total as u32));
}

#[test]
fn a_declined_smite_spends_nothing() {
    let mut scenario = fight(2, "monster.knight");
    attack(&mut scenario, D20CheckOutcome::Success);
    scenario.react("paladin").option_none().perform();
    assert_eq!(smite_dice(&last_damage_roll(&scenario)), None);
    scenario
        .probe("paladin")
        .assert_resource(PALADINS_SMITE, Operator::Equal(1))
        .assert_resource("resource.bonus_action", Operator::Equal(1));
}

#[rstest]
#[case("monster.knight", D20CheckOutcome::CriticalSuccess, 4)]
#[case("monster.ogre_zombie", D20CheckOutcome::Success, 3)]
#[case("monster.bearded_devil", D20CheckOutcome::Success, 3)]
#[case("monster.ogre_zombie", D20CheckOutcome::CriticalSuccess, 6)]
fn a_smite_grows_on_fiends_undead_and_critical_hits(
    #[case] monster: &str,
    #[case] outcome: D20CheckOutcome,
    #[case] dice: u32,
) {
    let mut scenario = fight(2, monster);
    attack(&mut scenario, outcome);
    smite(&mut scenario, true);
    assert_eq!(
        smite_dice(&last_damage_roll(&scenario)),
        Some(DiceSet::new(dice, DieSize::D8))
    );
}

#[test]
fn a_miss_offers_no_smite() {
    let mut scenario = fight(2, "monster.knight");
    attack(&mut scenario, D20CheckOutcome::Failure);
    assert!(smites_offered(&scenario).is_empty());
}

#[test]
fn a_spent_bonus_action_offers_no_smite() {
    let mut scenario = fight(2, "monster.knight");
    damaged_fighter(&mut scenario, 1);
    lay_on_hands(&mut scenario, "one", "fighter");
    attack(&mut scenario, D20CheckOutcome::Success);
    assert!(smites_offered(&scenario).is_empty());
}

#[test]
fn an_allys_hit_offers_the_paladin_no_smite() {
    let mut scenario = fight(2, "monster.knight");
    scenario.probe("paladin").end_turn();
    scenario
        .probe("fighter")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
            D20CheckOutcome::Success,
        )
        .act("action.melee_attack")
        .target_entity("monster")
        .perform();
    assert!(smites_offered(&scenario).is_empty());
}

#[test]
fn an_unarmed_strike_can_smite() {
    let mut scenario = fight(2, "monster.knight");
    scenario
        .probe("paladin")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Unarmed)),
            D20CheckOutcome::Success,
        )
        .act("action.unarmed_attack")
        .target_entity("monster")
        .perform();
    assert_eq!(smites_offered(&scenario), [0, 1]);
}

/// "after hitting a target with a Melee weapon", which a thrown Javelin still is
#[test]
fn a_thrown_melee_weapon_can_smite() {
    let mut scenario = fight(2, "monster.knight");
    scenario
        .probe("paladin")
        .equip("item.javelin")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
            D20CheckOutcome::Success,
        )
        .act("action.thrown_attack")
        .target_entity("monster")
        .perform();
    assert_eq!(smites_offered(&scenario), [0, 1]);
}
