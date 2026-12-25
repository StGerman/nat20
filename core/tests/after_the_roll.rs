//! After the roll (ENG-81): the new trades design's §5 rules A1 to A4 as a kit,
//! tested on bare creatures given the features. A held die given by another
//! (Bardic Inspiration), a die taken from another's roll (Cutting Words), damage
//! taken off a hit (Deflect Attacks), and Tactical Mind with no Reaction.

use nat20_core::{
    components::{
        ability::{Ability, AbilityScore, AbilityScoreMap},
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome, D20CheckResult},
        damage::{AttackSource, DamageRollResult},
        dice::{DiceSet, DieSize},
        id::{ActionId, EffectId, ResourceId},
        items::equipment::weapon::WeaponKind,
        modifier::{ModifierKindResult, ModifierMap, ModifierSource},
        resource::{
            RechargeRule, ResourceBudget, ResourceBudgetKind, ResourceMap, ResourceMergePolicy,
        },
        skill::Skill,
    },
    engine::{action_prompt::ActionPromptKind, event::EventKind},
    systems::{self, time::RestKind},
    test_utils::{
        players::HOST,
        scenario::{Operator, Scenario},
    },
};

const INSPIRATION: &str = "effect.bard.bardic_inspiration";
const INSPIRE: &str = "action.bard.bardic_inspiration";
const USES: &str = "resource.bard.bardic_inspiration";
const HELD_DIE: &str = "action.held_die";
const CUTTING_WORDS: &str = "action.bard.cutting_words";
const DEFLECT: &str = "action.monk.deflect_attacks";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

fn learn(scenario: &mut Scenario, handle: &str, action: &str) {
    let entity = scenario.entity(handle);
    systems::actions::add_action(
        &mut scenario.engine_state.world,
        entity,
        &ActionId::from(action),
    );
}

fn give_uses(scenario: &mut Scenario, handle: &str, uses: u8) {
    let entity = scenario.entity(handle);
    systems::helpers::get_component_mut::<ResourceMap>(&mut scenario.engine_state.world, entity)
        .add(
            ResourceId::from(USES),
            ResourceBudgetKind::Flat(
                ResourceBudget::with_max_uses(uses, ModifierSource::Custom("test".into())).unwrap(),
            ),
            &ResourceMergePolicy::add_all(),
        )
        .unwrap();
}

fn set_charisma(scenario: &mut Scenario, handle: &str, score: i32) {
    let entity = scenario.entity(handle);
    systems::helpers::get_component_mut::<AbilityScoreMap>(
        &mut scenario.engine_state.world,
        entity,
    )
    .set(
        Ability::Charisma,
        AbilityScore::new(Ability::Charisma, score),
    );
}

/// A bard (a Wizard given Bardic Inspiration and Cutting Words), a Fighter beside
/// her and a goblin beside the Fighter; in a fight with the goblin first, or out
/// of one
fn party(in_a_fight: bool) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(1)
        .faction("faction.players")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("bard", "hero.wizard")
        .level(1)
        .faction("faction.players")
        .position([-2.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .owner(Some(HOST))
        .position([1.0, 0.0, 0.0], true)
        .spawn();
    learn(&mut scenario, "bard", INSPIRE);
    learn(&mut scenario, "bard", CUTTING_WORDS);
    give_uses(&mut scenario, "bard", 3);
    if in_a_fight {
        scenario
            .encounter()
            .initiative_order(vec!["bard", "goblin", "fighter"])
            .build();
    }
    scenario
}

fn long_rest(scenario: &mut Scenario, handle: &str) {
    let entity = scenario.entity(handle);
    systems::resources::recharge(
        &mut scenario.engine_state.world,
        entity,
        &RechargeRule::Rest(RestKind::Long),
    );
}

fn inspire(scenario: &mut Scenario, target: &str) {
    scenario
        .probe("bard")
        .act(INSPIRE)
        .target_entity(target)
        .perform();
}

fn skill_dc(dc: i32) -> D20CheckDC {
    D20CheckDC::Skill {
        skill: Skill::Athletics,
        dc: ModifierMap::from(ModifierSource::Custom("test check".into()), dc).evaluate(),
    }
}

fn offered(scenario: &Scenario, reactor: &str, action: &str) -> bool {
    let entity = scenario.entity(reactor);
    let Some(prompt) = scenario.engine_state.next_prompt_entity(entity) else {
        return false;
    };
    let ActionPromptKind::Reactions { options, .. } = &prompt.kind else {
        return false;
    };
    options
        .get(&entity)
        .into_iter()
        .flatten()
        .any(|option| option.action_id == ActionId::from(action))
}

fn resolved_checks(scenario: &Scenario, handle: &str) -> Vec<D20CheckResult> {
    scenario
        .event_filter()
        .actor(handle)
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::D20CheckResolved { result, .. } => Some(result.clone()),
            _ => None,
        })
        .collect()
}

fn die_entry(result: &D20CheckResult, source: &ModifierSource) -> Option<ModifierKindResult> {
    result
        .modifiers()
        .iter()
        .find(|(from, _)| *from == source)
        .map(|(_, value)| value.clone())
}

fn inspiration_source() -> ModifierSource {
    ModifierSource::Effect(EffectId::from(INSPIRATION))
}

#[test]
fn bardic_inspiration_gives_another_creature_a_die_for_a_bonus_action() {
    let mut scenario = party(false);
    inspire(&mut scenario, "fighter");
    scenario.probe("fighter").assert_effect(INSPIRATION);
    scenario
        .probe("bard")
        .assert_resource(USES, Operator::Equal(2))
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource("resource.reaction", Operator::Equal(1));
}

#[test]
fn a_bard_cannot_inspire_herself() {
    let mut scenario = party(false);
    scenario
        .probe("bard")
        .act(INSPIRE)
        .target_entity("bard")
        .assert_perform_fails();
}

#[test]
fn a_creature_holds_one_bardic_inspiration_die_at_a_time() {
    let mut scenario = party(false);
    inspire(&mut scenario, "fighter");
    let bard = scenario.entity("bard");
    systems::resources::recharge(&mut scenario.engine_state.world, bard, &RechargeRule::Turn);
    scenario
        .probe("bard")
        .act(INSPIRE)
        .target_entity("fighter")
        .assert_perform_fails();
    scenario
        .probe("fighter")
        .assert_effect_instances(INSPIRATION, 1);
}

#[test]
fn the_bards_uses_are_her_charisma_modifier_at_least_one() {
    let mut scenario = party(false);
    set_charisma(&mut scenario, "bard", 16);
    long_rest(&mut scenario, "bard");
    scenario
        .probe("bard")
        .assert_resource(USES, Operator::Equal(3));

    set_charisma(&mut scenario, "bard", 8);
    long_rest(&mut scenario, "bard");
    scenario
        .probe("bard")
        .assert_resource(USES, Operator::Equal(1));
}

#[test]
fn out_of_a_fight_the_engine_rolls_the_held_die_on_the_first_failure() {
    let mut scenario = party(false);
    inspire(&mut scenario, "fighter");
    scenario
        .probe("fighter")
        .d20_force_outcome(
            D20CheckKind::Skill(Skill::Athletics),
            D20CheckOutcome::Failure,
        )
        .d20_check(&skill_dc(30));

    // Nobody is asked: the die is on the logged test
    assert!(!offered(&scenario, "fighter", HELD_DIE));
    let performed = scenario
        .event_filter()
        .actor("fighter")
        .filter()
        .into_iter()
        .find_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { result, .. } => Some(result.clone()),
            _ => None,
        })
        .expect("the fighter made the check");
    let Some(ModifierKindResult::Dice(die)) = die_entry(&performed, &inspiration_source()) else {
        panic!("the held die is its own entry on the test: {performed:?}");
    };
    assert_eq!(die.dice(), DiceSet::new(1, DieSize::D6));
    scenario.probe("fighter").assert_no_effect(INSPIRATION);
}

#[test]
fn out_of_a_fight_a_success_keeps_the_die() {
    let mut scenario = party(false);
    inspire(&mut scenario, "fighter");
    scenario
        .probe("fighter")
        .d20_force_outcome(
            D20CheckKind::Skill(Skill::Athletics),
            D20CheckOutcome::Success,
        )
        .d20_check(&skill_dc(5));
    let checks = resolved_checks(&scenario, "fighter");
    assert_eq!(checks.len(), 1);
    assert!(die_entry(&checks[0], &inspiration_source()).is_none());
    scenario.probe("fighter").assert_effect(INSPIRATION);
}

#[test]
fn in_a_fight_the_holder_is_offered_the_die_and_spends_no_reaction() {
    let mut scenario = party(true);
    inspire(&mut scenario, "fighter");
    scenario.probe("bard").end_turn();
    scenario
        .probe("fighter")
        .d20_force_outcome(
            D20CheckKind::Skill(Skill::Athletics),
            D20CheckOutcome::Failure,
        )
        .d20_check(&skill_dc(30));
    assert!(offered(&scenario, "fighter", HELD_DIE));
    scenario
        .react("fighter")
        .option_filter(|option| option.action_id == ActionId::from(HELD_DIE))
        .perform();

    let checks = resolved_checks(&scenario, "fighter");
    assert_eq!(checks.len(), 1);
    assert!(matches!(
        die_entry(&checks[0], &inspiration_source()),
        Some(ModifierKindResult::Dice(_))
    ));
    scenario
        .probe("fighter")
        .assert_no_effect(INSPIRATION)
        .assert_resource("resource.reaction", Operator::Equal(1));
}

#[test]
fn in_a_fight_a_declined_die_stays_held() {
    let mut scenario = party(true);
    inspire(&mut scenario, "fighter");
    scenario.probe("bard").end_turn();
    scenario
        .probe("fighter")
        .d20_force_outcome(
            D20CheckKind::Skill(Skill::Athletics),
            D20CheckOutcome::Failure,
        )
        .d20_check(&skill_dc(30));
    scenario.react("fighter").option_none().perform();
    let checks = resolved_checks(&scenario, "fighter");
    assert_eq!(checks.len(), 1);
    assert!(die_entry(&checks[0], &inspiration_source()).is_none());
    scenario.probe("fighter").assert_effect(INSPIRATION);
}

/// The goblin's scimitar, made to hit the Fighter
fn goblin_hits_fighter(scenario: &mut Scenario) {
    scenario
        .probe("goblin")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(|context, _cost| context.is_melee_attack())
        .target_entity("fighter")
        .perform();
}

fn goblin_turn() -> Scenario {
    let mut scenario = party(true);
    scenario.probe("bard").end_turn();
    scenario
}

#[test]
fn cutting_words_takes_a_die_off_a_foes_hit() {
    let mut scenario = goblin_turn();
    goblin_hits_fighter(&mut scenario);
    assert!(offered(&scenario, "bard", CUTTING_WORDS));
    scenario
        .react("bard")
        .option_filter(|option| option.action_id == ActionId::from(CUTTING_WORDS))
        .perform();

    let checks = resolved_checks(&scenario, "goblin");
    let source = ModifierSource::Action(ActionId::from(CUTTING_WORDS));
    let Some(ModifierKindResult::Flat(taken)) = die_entry(&checks[0], &source) else {
        panic!("the die taken is its own entry: {:?}", checks[0]);
    };
    assert!((-6..=-1).contains(&taken), "{taken}");
    scenario
        .probe("bard")
        .assert_resource(USES, Operator::Equal(2))
        .assert_resource("resource.reaction", Operator::Equal(0));
}

#[test]
fn cutting_words_takes_a_die_off_a_foes_damage() {
    let mut scenario = goblin_turn();
    goblin_hits_fighter(&mut scenario);
    // Let the hit stand, then answer the damage
    scenario.react("bard").option_none().perform();
    assert!(offered(&scenario, "bard", CUTTING_WORDS));
    scenario
        .react("bard")
        .option_filter(|option| option.action_id == ActionId::from(CUTTING_WORDS))
        .perform();

    let roll = goblin_damage(&scenario);
    let source = ModifierSource::Action(ActionId::from(CUTTING_WORDS));
    let taken: i32 = roll
        .components
        .iter()
        .flat_map(|component| component.result.iter())
        .filter(|(from, _)| **from == source)
        .map(|(_, value)| -value.total())
        .sum();
    assert!((1..=6).contains(&taken), "{taken}");
}

#[test]
fn cutting_words_is_not_offered_on_a_friends_roll_or_a_failure() {
    let mut scenario = party(true);
    // The Fighter is the bard's friend
    scenario
        .probe("fighter")
        .d20_force_outcome(
            D20CheckKind::Skill(Skill::Athletics),
            D20CheckOutcome::Success,
        )
        .d20_check(&skill_dc(5));
    assert!(!offered(&scenario, "bard", CUTTING_WORDS));

    // A foe's miss needs no turning
    let mut scenario = goblin_turn();
    scenario
        .probe("goblin")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure)
        .act("action.melee_attack")
        .context_filter(|context, _cost| context.is_melee_attack())
        .target_entity("fighter")
        .perform();
    assert!(!offered(&scenario, "bard", CUTTING_WORDS));
}

#[test]
fn cutting_words_reaches_60_feet() {
    let mut scenario = goblin_turn();
    scenario.probe("bard").teleport([-19.0, 0.0, 0.0]);
    goblin_hits_fighter(&mut scenario);
    assert!(!offered(&scenario, "bard", CUTTING_WORDS));
}

fn goblin_damage(scenario: &Scenario) -> DamageRollResult {
    scenario
        .event_filter()
        .actor("goblin")
        .filter()
        .into_iter()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollResolved { result, .. } => Some(result.clone()),
            _ => None,
        })
        .expect("the goblin rolled damage")
}

#[test]
fn deflect_attacks_takes_1d10_plus_dexterity_and_monk_level_off_a_slashing_hit() {
    let mut scenario = goblin_turn();
    learn(&mut scenario, "fighter", DEFLECT);
    goblin_hits_fighter(&mut scenario);
    // The bard lets the hit stand
    scenario.react("bard").option_none().perform();
    assert!(offered(&scenario, "fighter", DEFLECT));
    scenario
        .react("fighter")
        .option_filter(|option| option.action_id == ActionId::from(DEFLECT))
        .perform();
    // And the damage too
    scenario.react("bard").option_none().perform();

    let fighter = scenario.entity("fighter");
    let dexterity =
        systems::helpers::get_component::<AbilityScoreMap>(&scenario.engine_state.world, fighter)
            .ability_modifier(&Ability::Dexterity)
            .total();
    let roll = goblin_damage(&scenario);
    let source = ModifierSource::Action(ActionId::from(DEFLECT));
    let mut taken = 0;
    let mut before = 0;
    for component in &roll.components {
        for (from, value) in component.result.iter() {
            if *from == source {
                taken -= value.total();
            } else {
                before += value.total();
            }
        }
    }
    assert!(taken > 0);
    // 1d10 + Dexterity + Monk level 0, or all of it when the hit did less
    assert!(taken <= 10 + dexterity);
    assert!(taken == before || taken >= 1 + dexterity);
    assert_eq!(roll.total, before - taken);
    scenario
        .probe("fighter")
        .assert_resource("resource.reaction", Operator::Equal(0));
}

#[test]
fn deflect_attacks_answers_only_a_hit_on_oneself() {
    let mut scenario = goblin_turn();
    learn(&mut scenario, "bard", DEFLECT);
    goblin_hits_fighter(&mut scenario);
    scenario.react("bard").option_none().perform();
    assert!(!offered(&scenario, "bard", DEFLECT));
}
