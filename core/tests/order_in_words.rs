//! An order in the caller's own words (nat20-table decision 0193, rules O8 to O13): a fighter who
//! tells a Wolf what to do with its next turn, and two goblins nobody plays.

extern crate nat20_core;

use hecs::Entity;
use nat20_core::{
    components::{
        called::{CallTerms, Destination, IdleConduct, Order, OrderEnd},
        d20::D20CheckDC,
        id::{ActionId, MonsterId, ResourceId},
        modifier::{ModifierMap, ModifierSource},
        resource::{ResourceAmount, ResourceAmountMap},
        skill::Skill,
    },
    engine::{command::PlayerId, event::EventKind},
    persistence::{engine::SaveFileTarget, registry::LoadPolicy},
    systems::{
        self,
        called::{
            self, Call,
            orders::{self, OrderError},
            turn::{self, Step},
            words,
        },
        d20::{CheckActionError, CheckTerms},
    },
    test_utils::scenario::Scenario,
};
use uom::si::{f32::Length, length::foot};
use uuid::Uuid;

const WOLF: &str = "monster.wolf";
const PSEUDODRAGON: &str = "monster.pseudodragon";
const STING: &str = "action.monster.pseudodragon_sting";
const MELEE: &str = "action.melee_attack";
const LAMP: &str = "fly over, knock the lamp over and come back";

/// One that serves and keeps to its caller's side when nobody tells it anything
fn servant() -> CallTerms {
    CallTerms {
        idle: IdleConduct::Guard,
        ..CallTerms::default()
    }
}

/// A fighter with `monster` called on `terms` before a fight with two goblins, 20 and 40 feet off
fn field(monster: &str, terms: CallTerms) -> Scenario {
    let player = Some(PlayerId(Uuid::from_u128(1)));
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(1)
        .position([0.0, 0.0, 0.0], true)
        .owner(player)
        .spawn();
    for (handle, x) in [("near", 6.0), ("far", 12.0)] {
        scenario
            .spawn_monster(handle, "monster.goblin_warrior")
            .position([x, 0.0, 0.0], true)
            .owner(player)
            .spawn();
    }
    call(&mut scenario, "pet", monster, terms);
    scenario
}

fn call(scenario: &mut Scenario, handle: &str, monster: &str, terms: CallTerms) {
    let call = Call {
        caller: scenario.entity("fighter"),
        monster: MonsterId::from(monster),
        source: ModifierSource::Custom("a whistle".to_string()),
        terms,
        at: None,
        within: Length::new::<foot>(10.0),
    };
    let called = called::call(&mut scenario.engine_state, &call).unwrap();
    scenario.add_handle(handle.to_string(), called);
}

fn fight(monster: &str, terms: CallTerms) -> Scenario {
    let mut scenario = field(monster, terms);
    begin(&mut scenario);
    scenario
}

fn begin(scenario: &mut Scenario) {
    scenario
        .encounter()
        .initiative_order(vec!["fighter", "near", "far"])
        .build();
}

fn in_words(words: &str) -> Order {
    Order::Words {
        words: words.to_string(),
    }
}

fn tell(scenario: &mut Scenario, order: Order) -> Result<(), OrderError> {
    tell_to(scenario, "pet", order)
}

fn tell_to(scenario: &mut Scenario, handle: &str, order: Order) -> Result<(), OrderError> {
    let (fighter, entity) = (scenario.entity("fighter"), scenario.entity(handle));
    orders::give(&mut scenario.engine_state, fighter, entity, order)
}

fn standing_order(scenario: &Scenario) -> Option<Order> {
    called::called(&scenario.engine_state.world, scenario.entity("pet"))
        .and_then(|called| called.order().cloned())
}

fn standing_words(scenario: &Scenario) -> Option<String> {
    words::standing(&scenario.engine_state, scenario.entity("pet"))
}

fn next_step(scenario: &mut Scenario) -> Step {
    let pet = scenario.entity("pet");
    turn::next_step(&mut scenario.engine_state, pet, &[])
}

fn end_turn(scenario: &mut Scenario, handle: &str) {
    let entity = scenario.entity(handle);
    systems::combat::end_turn(&mut scenario.engine_state, entity).unwrap();
}

/// The caller says it and ends their turn, so it is the creature's
fn told(monster: &str, terms: CallTerms, words: &str) -> Scenario {
    let mut scenario = fight(monster, terms);
    tell(&mut scenario, in_words(words)).unwrap();
    end_turn(&mut scenario, "fighter");
    scenario
}

/// Every turn up to the fighter's next goes by with nothing done
fn to_the_fighter(scenario: &mut Scenario) {
    for handle in ["pet", "near", "far"] {
        end_turn(scenario, handle);
    }
}

fn why_over(scenario: &Scenario) -> Vec<(Order, OrderEnd)> {
    let events = scenario.engine_state.event_log.events.iter();
    events
        .filter_map(|event| match &event.kind {
            EventKind::OrderOver { order, reason, .. } => Some((order.clone(), *reason)),
            _ => None,
        })
        .collect()
}

fn can_take(scenario: &Scenario, action: &str) -> bool {
    let pet = scenario.entity("pet");
    systems::actions::available_actions(&scenario.engine_state, pet)
        .contains_key(&ActionId::from(action))
}

fn bonus_action() -> ResourceAmountMap {
    ResourceAmountMap::from_iter([(
        ResourceId::from("resource.bonus_action"),
        ResourceAmount::Flat(1),
    )])
}

fn has_bonus_action(scenario: &mut Scenario) -> bool {
    scenario.probe("fighter").resource("resource.bonus_action") == 1
}

#[test]
fn words_are_kept_as_they_were_given_and_cost_what_any_order_does() {
    let mut scenario = fight(
        WOLF,
        CallTerms {
            order_cost: bonus_action(),
            order_within_feet: Some(20.0),
            ..servant()
        },
    );
    let as_given = "  Fetch the lamp,  quietly! ";
    scenario.probe("pet").teleport([-10.0, 0.0, 0.0]);
    assert_eq!(
        tell(&mut scenario, in_words(as_given)),
        Err(OrderError::TooFar)
    );
    assert!(has_bonus_action(&mut scenario));

    scenario.probe("pet").teleport([-3.0, 0.0, 0.0]);
    tell(&mut scenario, in_words(as_given)).unwrap();
    assert!(!has_bonus_action(&mut scenario));
    assert_eq!(standing_order(&scenario), Some(in_words(as_given)));
}

#[test]
fn no_words_or_more_than_25_are_refused_and_spend_nothing() {
    let mut scenario = fight(
        WOLF,
        CallTerms {
            order_cost: bonus_action(),
            ..servant()
        },
    );
    tell(&mut scenario, Order::Heel).unwrap();
    to_the_fighter_again(&mut scenario);
    for count in [0, 26] {
        assert_eq!(
            tell(&mut scenario, in_words(&"go ".repeat(count))),
            Err(OrderError::WrongLength(count))
        );
    }
    assert_eq!(
        tell(&mut scenario, in_words(" \n")),
        Err(OrderError::WrongLength(0))
    );
    assert!(has_bonus_action(&mut scenario));
    assert_eq!(standing_order(&scenario), Some(Order::Heel));
    // A refusal doesn't use up the one a turn has
    tell(&mut scenario, in_words(&"go ".repeat(25))).unwrap();
}

fn to_the_fighter_again(scenario: &mut Scenario) {
    end_turn(scenario, "fighter");
    to_the_fighter(scenario);
}

#[test]
fn a_caller_tells_one_creature_something_in_words_on_a_turn() {
    let mut scenario = field(WOLF, servant());
    call(&mut scenario, "other", WOLF, servant());
    begin(&mut scenario);
    tell(&mut scenario, in_words(LAMP)).unwrap();
    assert_eq!(
        tell(&mut scenario, in_words("come back")),
        Err(OrderError::ToldAlready)
    );
    assert_eq!(
        tell_to(&mut scenario, "other", in_words(LAMP)),
        Err(OrderError::ToldAlready)
    );
    // The five others are as free as before
    tell_to(&mut scenario, "other", Order::Heel).unwrap();

    for handle in ["fighter", "pet", "other", "near", "far"] {
        end_turn(&mut scenario, handle);
    }
    tell_to(&mut scenario, "other", in_words(LAMP)).unwrap();
}

#[test]
fn out_of_a_fight_there_are_no_turns_to_spend_on_words() {
    let mut scenario = field(WOLF, servant());
    assert_eq!(
        tell(&mut scenario, in_words(LAMP)),
        Err(OrderError::NoFight)
    );
}

#[test]
fn they_are_for_the_next_turn_alone_and_replace_the_order_that_stood() {
    let mut scenario = fight(WOLF, servant());
    tell(&mut scenario, Order::Heel).unwrap();
    tell(&mut scenario, in_words(LAMP)).unwrap();
    assert_eq!(standing_order(&scenario), Some(in_words(LAMP)));
    // Not yet: it is the caller's turn
    assert_eq!(standing_words(&scenario), None);

    end_turn(&mut scenario, "fighter");
    assert_eq!(standing_words(&scenario).as_deref(), Some(LAMP));
    end_turn(&mut scenario, "pet");
    assert_eq!(standing_order(&scenario), None);
    assert_eq!(why_over(&scenario), vec![], "it was played, not given up");
}

#[test]
fn they_are_gone_when_the_caller_is_down_before_the_turn_comes() {
    let mut scenario = fight(WOLF, servant());
    tell(&mut scenario, in_words(LAMP)).unwrap();
    scenario
        .probe("fighter")
        .apply_effect("effect.condition.incapacitated");
    end_turn(&mut scenario, "fighter");
    assert_eq!(standing_words(&scenario), None);
    assert!(!matches!(next_step(&mut scenario), Step::Told(_)));
    assert_eq!(
        why_over(&scenario),
        vec![(in_words(LAMP), OrderEnd::CallerDown)]
    );
}

#[test]
fn they_are_gone_when_the_fight_is_over_before_the_turn_comes() {
    let mut scenario = fight(WOLF, servant());
    tell(&mut scenario, in_words(LAMP)).unwrap();
    let encounter = scenario.encounter_id.unwrap();
    systems::combat::end_encounter(&mut scenario.engine_state, &encounter);
    // Not even the next fight brings it
    begin(&mut scenario);
    assert_eq!(standing_order(&scenario), None);
    assert_eq!(
        why_over(&scenario),
        vec![(in_words(LAMP), OrderEnd::Undone)]
    );
}

#[test]
fn that_turn_is_played_with_what_the_creature_has_and_nothing_plays_it_here() {
    let mut scenario = told(WOLF, CallTerms::default(), LAMP);
    assert!(matches!(next_step(&mut scenario), Step::Told(words) if words == LAMP));
    for action in [
        MELEE,
        "action.dash",
        "action.disengage",
        "action.dodge",
        "action.help.assist_attack_roll",
        "action.pick_up",
    ] {
        assert!(can_take(&scenario, action), "{action}");
    }

    let pet = scenario.entity("pet");
    let feet = |scenario: &Scenario| {
        systems::movement::speed(&scenario.engine_state, pet)
            .remaining_movement()
            .get::<foot>()
    };
    let whole = feet(&scenario);
    scenario.movement("pet", [-4.0, 0.0, 0.0]);
    assert!(feet(&scenario) < whole);
    assert_eq!(standing_words(&scenario).as_deref(), Some(LAMP));
}

#[test]
fn one_ability_check_takes_that_turns_action() {
    let mut scenario = told(WOLF, servant(), LAMP);
    let pet = scenario.entity("pet");
    let lamp = D20CheckDC::Skill {
        skill: Skill::Acrobatics,
        dc: ModifierMap::from(ModifierSource::Base, 10).evaluate(),
    };
    let mut push = || {
        systems::d20::check_as_action(
            &mut scenario.engine_state,
            pet,
            &lamp,
            CheckTerms::default(),
        )
    };
    assert!(push().is_ok());
    assert_eq!(push().err(), Some(CheckActionError::NoAction));
    assert!(!can_take(&scenario, MELEE));
}

#[test]
fn one_that_cannot_attack_has_nothing_that_harms_on_that_turn() {
    let sting_is_offered = |attacks: bool, order: Order| {
        let mut scenario = fight(
            PSEUDODRAGON,
            CallTerms {
                attacks,
                ..servant()
            },
        );
        scenario.probe("near").teleport([1.0, 0.0, 1.0]);
        scenario.probe("pet").teleport([0.0, 0.0, 1.0]);
        tell(&mut scenario, order).unwrap();
        end_turn(&mut scenario, "fighter");
        assert!(can_take(&scenario, "action.dodge"));
        (can_take(&scenario, STING), can_take(&scenario, MELEE))
    };
    for attacks in [true, false] {
        let web_them = told_to_web(attacks);
        let offered = can_take(&web_them, "action.monster.giant_spider_web");
        assert_eq!(offered, attacks);
    }
    let sting_them = in_words("sting the goblin");
    assert_eq!(sting_is_offered(true, sting_them.clone()), (true, true));
    assert_eq!(sting_is_offered(false, sting_them), (false, false));
}

/// A spider told to web the goblin. A web deals no damage
fn told_to_web(attacks: bool) -> Scenario {
    let terms = CallTerms {
        attacks,
        ..servant()
    };
    told("monster.giant_spider", terms, "web the goblin")
}

#[test]
fn words_that_cannot_be_done_are_let_go_and_the_rest_of_the_turn_is_its_own() {
    let mut scenario = told(
        WOLF,
        CallTerms {
            order_cost: bonus_action(),
            ..servant()
        },
        "bring me the moon",
    );
    let pet = scenario.entity("pet");
    assert!(words::let_go(&mut scenario.engine_state, pet));
    assert!(!words::let_go(&mut scenario.engine_state, pet), "once");
    assert_eq!(called::acts_for(&scenario.engine_state.world, pet), pet);
    assert!(!matches!(next_step(&mut scenario), Step::Told(_)));
    assert_eq!(
        why_over(&scenario),
        vec![(in_words("bring me the moon"), OrderEnd::Undone)]
    );
    assert!(!has_bonus_action(&mut scenario));
}

#[test]
fn another_kind_of_order_is_not_let_go_so() {
    let mut scenario = fight(WOLF, servant());
    tell(&mut scenario, Order::Heel).unwrap();
    end_turn(&mut scenario, "fighter");
    let pet = scenario.entity("pet");
    assert!(!words::let_go(&mut scenario.engine_state, pet));
    assert_eq!(standing_order(&scenario), Some(Order::Heel));
}

#[test]
fn a_creature_the_ai_plays_lets_them_go() {
    let mut scenario = told(WOLF, servant(), LAMP);
    for _ in 0..50 {
        scenario.update(0.1);
    }
    assert_eq!(
        why_over(&scenario),
        vec![(in_words(LAMP), OrderEnd::Undone)]
    );
}

#[test]
fn what_it_does_on_that_turn_is_its_callers() {
    let mut scenario = told(WOLF, CallTerms::default(), "bite the goblin");
    let (fighter, pet) = (scenario.entity("fighter"), scenario.entity("pet"));
    let acts_for =
        |scenario: &Scenario| -> Entity { called::acts_for(&scenario.engine_state.world, pet) };
    assert_eq!(acts_for(&scenario), fighter);
    end_turn(&mut scenario, "pet");
    assert_eq!(acts_for(&scenario), pet);
}

#[test]
fn an_order_whose_object_is_gone_says_so_and_one_replaced_does_not() {
    let mut scenario = fight(WOLF, servant());
    let after = Order::Go {
        to: Destination::Creature(scenario.entity_identifier("near")),
    };
    tell(&mut scenario, after.clone()).unwrap();
    tell(&mut scenario, Order::Heel).unwrap();
    assert_eq!(why_over(&scenario), vec![]);
    tell(&mut scenario, after.clone()).unwrap();
    scenario.despawn("near");
    scenario.update(0.1);
    assert_eq!(why_over(&scenario), vec![(after, OrderEnd::ObjectGone)]);
}

#[test]
fn saved_words_wait_for_their_turn_as_before() {
    let mut scenario = fight(WOLF, servant());
    tell(&mut scenario, in_words(LAMP)).unwrap();
    let saved = scenario.save_to_target(SaveFileTarget::String).unwrap();
    scenario
        .load_from_source(saved, LoadPolicy::Strict, false)
        .unwrap();
    assert_eq!(
        tell(&mut scenario, in_words("come back")),
        Err(OrderError::ToldAlready)
    );
    end_turn(&mut scenario, "fighter");
    assert_eq!(standing_words(&scenario).as_deref(), Some(LAMP));
}
