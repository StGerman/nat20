//! Creatures called to somebody's side (nat20-table decision 0183): the call (C1 to C4, C6, C7)
//! and the orders (O1 to O7), with a fighter who calls a Wolf and a few goblins nobody plays.

extern crate nat20_core;

use hecs::Entity;
use nat20_core::{
    components::{
        called::{
            CallDuration, CallTerms, CalledEnd, CalledInitiative, Destination, Dismissal,
            IdleConduct, Order,
        },
        d20::{D20CheckKind, D20CheckOutcome},
        damage::AttackSource,
        faction::Attitude,
        health::{hit_points::HitPoints, life_state::LifeState},
        id::{ActionId, EntityIdentifier, MonsterId, ResourceId},
        items::equipment::weapon::WeaponKind,
        level::CharacterLevels,
        modifier::ModifierSource,
        resource::{ResourceAmount, ResourceAmountMap},
        species::CreatureSize,
        time::TimeDuration,
    },
    engine::{
        action_prompt::ActionPromptKind,
        command::PlayerId,
        event::{EventKind, EventKindTag},
    },
    persistence::registry::LoadPolicy,
    systems::{
        self,
        called::{
            self, Call, CallError, Entrant,
            orders::{self, OrderError},
            turn::{self, Step},
        },
        time::RestKind,
    },
    test_utils::scenario::Scenario,
};
use parry3d::na::Point3;
use uom::si::{
    f32::Length,
    length::{foot, meter},
};
use uuid::Uuid;

const WOLF: &str = "monster.wolf";
const GOBLIN: &str = "monster.goblin_warrior";

/// Nobody the AI plays
fn player() -> Option<PlayerId> {
    Some(PlayerId(Uuid::from_u128(1)))
}

/// A fighter in the middle and two goblins, the near one 20 feet off and the far one 40
fn field() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(1)
        .position([0.0, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    for (handle, x) in [("near", 6.0), ("far", 12.0)] {
        scenario
            .spawn_monster(handle, GOBLIN)
            .position([x, 0.0, 0.0], true)
            .owner(player())
            .spawn();
    }
    scenario
}

fn source() -> ModifierSource {
    ModifierSource::Custom("a whistle".to_string())
}

fn call_of(scenario: &Scenario, terms: CallTerms) -> Call {
    Call {
        caller: scenario.entity("fighter"),
        monster: MonsterId::from(WOLF),
        source: source(),
        terms,
        at: None,
        within: Length::new::<foot>(10.0),
    }
}

/// The fighter calls a Wolf, known as `handle` from here on
fn call_wolf(scenario: &mut Scenario, handle: &str, terms: CallTerms) -> Entity {
    let call = call_of(scenario, terms);
    let wolf = called::call(&mut scenario.engine_state, &call).unwrap();
    scenario.add_handle(handle.to_string(), wolf);
    wolf
}

/// The field with a Wolf called before the fight, and the fight begun on the fighter's turn
fn fight(terms: CallTerms) -> Scenario {
    let mut scenario = field();
    call_wolf(&mut scenario, "wolf", terms);
    begin(&mut scenario);
    scenario
}

fn begin(scenario: &mut Scenario) {
    scenario
        .encounter()
        .initiative_order(vec!["fighter", "near", "far"])
        .build();
}

fn nature() -> CallTerms {
    CallTerms {
        idle: IdleConduct::Nature,
        ..CallTerms::default()
    }
}

fn bonus_action() -> ResourceAmountMap {
    ResourceAmountMap::from_iter([(
        ResourceId::from("resource.bonus_action"),
        ResourceAmount::Flat(1),
    )])
}

fn current(scenario: &Scenario) -> Entity {
    scenario
        .engine_state
        .encounter(&scenario.encounter_id.unwrap())
        .unwrap()
        .current_entity()
}

fn order_of_turns(scenario: &Scenario) -> Vec<Entity> {
    scenario
        .engine_state
        .encounter(&scenario.encounter_id.unwrap())
        .unwrap()
        .initiative_order()
        .iter()
        .map(|(entity, _)| *entity)
        .collect()
}

fn end_turn(scenario: &mut Scenario, handle: &str) {
    let entity = scenario.entity(handle);
    assert_eq!(current(scenario), entity, "not {handle}'s turn");
    systems::combat::end_turn(&mut scenario.engine_state, entity).unwrap();
}

/// Lets the AI play `handle` until its turn is over
fn play(scenario: &mut Scenario, handle: &str) {
    let entity = scenario.entity(handle);
    assert_eq!(current(scenario), entity, "not {handle}'s turn");
    for _ in 0..400 {
        if current(scenario) != entity {
            return;
        }
        let_it_pass(scenario);
        scenario.update(0.1);
    }
    panic!("{handle}'s turn doesn't end");
}

/// Nobody takes the Reaction they are offered, such as an Opportunity Attack on a friend
fn let_it_pass(scenario: &mut Scenario) {
    for handle in ["fighter", "near", "far"] {
        let entity = scenario.entity(handle);
        let asked = scenario
            .engine_state
            .next_prompt_entity(entity)
            .is_some_and(|prompt| matches!(prompt.kind, ActionPromptKind::Reactions { .. }));
        if asked {
            scenario.react(handle).option_none().perform();
        }
    }
}

/// Ends the fighter's turn and lets the Wolf have its own
fn play_wolf(scenario: &mut Scenario) {
    end_turn(scenario, "fighter");
    play(scenario, "wolf");
}

/// Ends every turn up to the fighter's next
fn to_the_fighter(scenario: &mut Scenario) {
    for handle in ["near", "far"] {
        if current(scenario) == scenario.entity(handle) {
            end_turn(scenario, handle);
        }
    }
    assert_eq!(current(scenario), scenario.entity("fighter"));
}

fn tell(scenario: &mut Scenario, order: Order) -> Result<(), OrderError> {
    let (fighter, wolf) = (scenario.entity("fighter"), scenario.entity("wolf"));
    orders::give(&mut scenario.engine_state, fighter, wolf, order)
}

fn attack(scenario: &Scenario, handle: &str) -> Order {
    Order::Attack {
        target: Some(scenario.entity_identifier(handle)),
    }
}

fn standing_order(scenario: &Scenario) -> Option<Order> {
    called::called(&scenario.engine_state.world, scenario.entity("wolf"))
        .and_then(|called| called.order().cloned())
}

fn feet_between(scenario: &Scenario, a: &str, b: &str) -> f32 {
    systems::geometry::distance_between_entities(
        &scenario.engine_state.world,
        scenario.entity(a),
        scenario.entity(b),
    )
    .unwrap()
    .get::<foot>()
}

/// Whom the Wolf has attacked so far, in order
fn bitten(scenario: &Scenario) -> Vec<EntityIdentifier> {
    targets_of(scenario, "action.melee_attack")
}

fn targets_of(scenario: &Scenario, action: &str) -> Vec<EntityIdentifier> {
    let wolf = scenario.entity("wolf");
    let action = ActionId::from(action);
    events(scenario, EventKindTag::ActionResult)
        .into_iter()
        .filter_map(|event| match event {
            EventKind::ActionResult {
                result,
                actor: Some(actor),
                action: Some(taken),
            } if actor.id() == wolf && taken == action => Some(result.target),
            _ => None,
        })
        .collect()
}

fn events(scenario: &Scenario, tag: EventKindTag) -> Vec<EventKind> {
    let global = scenario.engine_state.event_log.events.iter();
    global
        .map(|event| event.kind.clone())
        .filter(|kind| EventKindTag::from(kind) == tag)
        .collect()
}

fn ends(scenario: &Scenario) -> Vec<CalledEnd> {
    events(scenario, EventKindTag::CalledGone)
        .into_iter()
        .map(|event| match event {
            EventKind::CalledGone { reason, .. } => reason,
            other => panic!("{other:?}"),
        })
        .collect()
}

fn is_there(scenario: &Scenario, handle: &str) -> bool {
    scenario
        .engine_state
        .world
        .contains(scenario.entity(handle))
}

// -- The first one --

#[test]
fn a_wolf_told_to_attack_the_farther_of_two_foes_goes_for_that_one() {
    let mut scenario = fight(nature());
    let order = attack(&scenario, "far");
    tell(&mut scenario, order).unwrap();

    play_wolf(&mut scenario);
    to_the_fighter(&mut scenario);
    play_wolf(&mut scenario);

    // Goblins fall to a hard bite: with the far one down the order is over, and nature picks the near
    let bitten = bitten(&scenario);
    let far = scenario.entity_identifier("far");
    let others = bitten.iter().skip_while(|target| **target == far).count();
    assert_ne!(others, bitten.len(), "it went for another: {bitten:?}");
    assert!(others == 0 || scenario.probe("far").hp() == 0);
}

// -- The call --

#[test]
fn it_leaves_a_foe_on_the_ethereal_plane_for_one_it_can_reach() {
    let mut scenario = fight(nature());
    scenario
        .probe("near")
        .apply_effect("effect.monster.ethereal");
    tell(&mut scenario, Order::Attack { target: None }).unwrap();

    play_wolf(&mut scenario);

    let (near, far) = (
        feet_between(&scenario, "wolf", "near"),
        feet_between(&scenario, "wolf", "far"),
    );
    assert!(
        far < near,
        "{far} feet from the far one, {near} from the near"
    );
}

#[test]
fn a_called_creature_has_its_callers_friends_and_enemies() {
    let mut scenario = field();
    scenario
        .spawn_hero("friend", "hero.wizard")
        .level(1)
        .position([-6.0, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    let wolf = call_wolf(&mut scenario, "wolf", nature());
    let attitude = |other: &str| {
        systems::factions::mutual_attitude(
            &scenario.engine_state.world,
            wolf,
            scenario.entity(other),
        )
    };
    assert_eq!(attitude("fighter"), Attitude::Friendly);
    assert_eq!(attitude("friend"), Attitude::Friendly);
    // Its stat block's own kind
    assert_eq!(attitude("near"), Attitude::Hostile);
}

#[test]
fn nobody_earns_experience_from_a_called_creature_and_it_earns_none() {
    let mut scenario = field();
    let wolf = call_wolf(&mut scenario, "wolf", nature());
    assert!(
        scenario
            .engine_state
            .world
            .get::<&CharacterLevels>(wolf)
            .is_err()
    );
    let near = scenario.entity("near");
    systems::health::die(&mut scenario.engine_state, wolf, Some(near));
    scenario.update(0.0);
    assert!(events(&scenario, EventKindTag::ExperienceGained).is_empty());
}

#[test]
fn it_appears_on_a_free_spot_by_its_caller() {
    let mut scenario = field();
    call_wolf(&mut scenario, "wolf", nature());
    call_wolf(&mut scenario, "second", nature());
    for (a, b) in [
        ("wolf", "fighter"),
        ("second", "fighter"),
        ("wolf", "second"),
    ] {
        let feet = feet_between(&scenario, a, b);
        assert!(feet > 0.0 && feet <= 15.0, "{a} and {b}: {feet}");
    }
}

#[test]
fn it_appears_at_the_free_spot_nearest_to_where_it_was_called() {
    let mut scenario = field();
    let near = scenario.position("near");
    let mut call = call_of(&scenario, nature());
    call.at = Some(near);
    call.within = Length::new::<foot>(30.0);
    let wolf = called::call(&mut scenario.engine_state, &call).unwrap();
    let at = systems::geometry::get_foot_position(&scenario.engine_state.world, wolf).unwrap();
    let off = (at - near).norm();
    assert!(off > 0.0 && off < 3.0, "{off}");
}

#[test]
fn with_no_room_the_call_is_refused_and_leaves_nothing() {
    let mut scenario = field();
    let mut call = call_of(&scenario, nature());
    call.at = Some(scenario.position("fighter"));
    call.within = Length::new::<meter>(0.0);
    let before = scenario.engine_state.world.len();
    assert_eq!(
        called::call(&mut scenario.engine_state, &call),
        Err(CallError::NoSpace)
    );
    assert_eq!(scenario.engine_state.world.len(), before);
    assert!(events(&scenario, EventKindTag::CreatureCalled).is_empty());
}

#[test]
fn called_ones_act_right_after_their_caller_with_no_roll() {
    let mut scenario = field();
    let wolf = call_wolf(&mut scenario, "wolf", nature());
    let second = call_wolf(&mut scenario, "second", nature());
    scenario
        .encounter()
        .initiative_order(vec!["near", "fighter", "far"])
        .build();
    let [fighter, near, far] = ["fighter", "near", "far"].map(|handle| scenario.entity(handle));
    assert_eq!(
        order_of_turns(&scenario),
        vec![near, fighter, wolf, second, far]
    );
}

#[test]
fn one_called_in_a_fight_acts_from_its_next_place_in_the_order() {
    let mut scenario = field();
    begin(&mut scenario);
    let wolf = call_wolf(&mut scenario, "wolf", nature());
    end_turn(&mut scenario, "fighter");
    assert_eq!(current(&scenario), wolf);

    // Called past its caller's turn, it waits for the next. The wolf bites nobody: a goblin it
    // dropped would lose its turn
    end_turn(&mut scenario, "wolf");
    let second = call_wolf(&mut scenario, "second", nature());
    let [fighter, near, far] = ["fighter", "near", "far"].map(|handle| scenario.entity(handle));
    assert_eq!(current(&scenario), near);
    assert_eq!(
        order_of_turns(&scenario),
        vec![fighter, wolf, second, near, far]
    );
}

#[test]
fn one_with_its_own_initiative_rolls_it() {
    let terms = CallTerms {
        initiative: CalledInitiative::Own,
        ..nature()
    };
    let scenario = fight(terms);
    let encounter = scenario.encounter_id.unwrap();
    let encounter = scenario.engine_state.encounter(&encounter).unwrap();
    let roll = |handle: &str| {
        let entity = scenario.entity(handle);
        let mut order = encounter.initiative_order().iter();
        order.find(|(other, _)| *other == entity).unwrap().1.clone()
    };
    // The fighter's has the bonus that puts them first
    assert_ne!(roll("wolf").total(), roll("fighter").total());
}

#[test]
fn it_is_gone_at_0_hit_points_and_says_so_once() {
    let mut scenario = fight(nature());
    let wolf = scenario.entity("wolf");
    let near = scenario.entity("near");
    systems::health::die(&mut scenario.engine_state, wolf, Some(near));
    for _ in 0..3 {
        scenario.update(0.0);
    }
    assert!(!is_there(&scenario, "wolf"));
    assert!(!order_of_turns(&scenario).contains(&wolf));
    assert_eq!(ends(&scenario), vec![CalledEnd::Killed]);
}

#[test]
fn it_is_gone_when_its_time_runs_out() {
    let terms = CallTerms {
        lasts: CallDuration::For(TimeDuration::from_turns(2)),
        ..CallTerms::default()
    };
    // In a fight, after two turns of its own
    let mut scenario = fight(terms.clone());
    play_wolf(&mut scenario);
    scenario.update(0.0);
    assert!(is_there(&scenario, "wolf"));
    to_the_fighter(&mut scenario);
    play_wolf(&mut scenario);
    scenario.update(0.0);
    assert!(!is_there(&scenario, "wolf"));
    assert_eq!(ends(&scenario), vec![CalledEnd::RanOut]);

    // Out of one, as the time passes
    let mut scenario = field();
    call_wolf(&mut scenario, "wolf", terms);
    scenario.update(11.0);
    assert!(is_there(&scenario, "wolf"));
    scenario.update(1.5);
    assert!(!is_there(&scenario, "wolf"));
}

#[test]
fn dawn_and_a_long_rest_end_the_calls_that_last_until_them() {
    let lasting = |lasts| CallTerms {
        lasts,
        ..CallTerms::default()
    };
    let mut scenario = field();
    call_wolf(&mut scenario, "wolf", lasting(CallDuration::UntilDawn));
    call_wolf(
        &mut scenario,
        "second",
        lasting(CallDuration::UntilLongRest),
    );
    call_wolf(&mut scenario, "third", CallTerms::default());

    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    assert!(!is_there(&scenario, "wolf") && is_there(&scenario, "second"));
    scenario.probe("fighter").rest(RestKind::Short);
    assert!(is_there(&scenario, "second"));
    let resting = ["fighter", "second"].map(|handle| scenario.entity(handle));
    systems::time::on_rest_end(&mut scenario.engine_state, &resting, &RestKind::Long, None);
    scenario.update(0.0);
    assert!(!is_there(&scenario, "second") && is_there(&scenario, "third"));
    assert_eq!(ends(&scenario), vec![CalledEnd::RanOut, CalledEnd::Rest]);
}

#[test]
fn its_caller_sends_it_away_at_the_cost_the_call_names() {
    let mut terms = CallTerms {
        dismissal: Some(Dismissal {
            cost: bonus_action(),
            within_feet: None,
        }),
        ..nature()
    };
    let mut scenario = fight(terms.clone());
    let (fighter, wolf) = (scenario.entity("fighter"), scenario.entity("wolf"));
    orders::dismiss(&mut scenario.engine_state, fighter, wolf).unwrap();
    assert!(!is_there(&scenario, "wolf"));
    assert_eq!(ends(&scenario), vec![CalledEnd::Dismissed]);
    let spent =
        systems::resources::can_afford(&scenario.engine_state.world, fighter, &bonus_action());
    assert!(spent.is_err());

    // One that has to be touched
    terms.dismissal.as_mut().unwrap().within_feet = Some(5.0);
    let mut scenario = fight(terms.clone());
    scenario.probe("wolf").teleport([-8.0, 0.0, 0.0]);
    let (fighter, wolf) = (scenario.entity("fighter"), scenario.entity("wolf"));
    assert_eq!(
        orders::dismiss(&mut scenario.engine_state, fighter, wolf),
        Err(OrderError::TooFar)
    );
    // and one that can't be sent away
    terms.dismissal = None;
    let mut scenario = fight(terms);
    let (fighter, wolf) = (scenario.entity("fighter"), scenario.entity("wolf"));
    assert_eq!(
        orders::dismiss(&mut scenario.engine_state, fighter, wolf),
        Err(OrderError::NotDismissed)
    );
}

#[test]
fn a_new_call_sends_the_last_one_away_only_where_the_call_says_so() {
    let mut scenario = field();
    call_wolf(&mut scenario, "wolf", CallTerms::default());
    let only = CallTerms {
        one_at_a_time: true,
        ..CallTerms::default()
    };
    call_wolf(&mut scenario, "second", only);
    assert!(!is_there(&scenario, "wolf") && is_there(&scenario, "second"));
    call_wolf(&mut scenario, "third", CallTerms::default());
    assert!(is_there(&scenario, "second"));
    assert_eq!(ends(&scenario), vec![CalledEnd::Replaced]);
}

#[test]
fn its_callers_death_ends_it_only_where_the_call_says_so_and_their_fall_never() {
    for ends_with_caller in [true, false] {
        let mut scenario = fight(CallTerms {
            ends_with_caller,
            ..CallTerms::default()
        });
        let fighter = scenario.entity("fighter");
        systems::health::lose_hit_points(&mut scenario.engine_state, fighter, 1000);
        scenario.update(0.0);
        assert!(is_there(&scenario, "wolf"));

        systems::health::die(&mut scenario.engine_state, fighter, None);
        scenario.update(0.0);
        assert_eq!(is_there(&scenario, "wolf"), !ends_with_caller);
    }
}

#[test]
fn it_leaves_what_it_was_given_on_the_ground_and_keeps_its_own() {
    let mut scenario = field();
    call_wolf(&mut scenario, "wolf", CallTerms::default());
    scenario.probe("wolf").give_item("item.torch");
    let (fighter, wolf) = (scenario.entity("fighter"), scenario.entity("wolf"));
    orders::dismiss(&mut scenario.engine_state, fighter, wolf).unwrap();
    scenario.assert_world_items(&["item.torch"]);
}

#[test]
fn one_that_was_there_before_is_let_go_as_it_is() {
    let mut scenario = field();
    scenario
        .spawn_monster("wolf", WOLF)
        .position([-3.0, 0.0, 0.0], true)
        .spawn();
    let (fighter, wolf, near) = (
        scenario.entity("fighter"),
        scenario.entity("wolf"),
        scenario.entity("near"),
    );
    called::sway(
        &mut scenario.engine_state,
        fighter,
        wolf,
        &source(),
        &CallTerms {
            initiative: CalledInitiative::Own,
            ..CallTerms::default()
        },
    )
    .unwrap();
    begin(&mut scenario);
    let attitude = |scenario: &Scenario| {
        systems::factions::mutual_attitude(&scenario.engine_state.world, wolf, near)
    };
    assert_eq!(attitude(&scenario), Attitude::Hostile);
    systems::health::lose_hit_points(&mut scenario.engine_state, wolf, 3);

    called::let_go(&mut scenario.engine_state, wolf);
    assert!(is_there(&scenario, "wolf"));
    assert!(order_of_turns(&scenario).contains(&wolf));
    assert_eq!(attitude(&scenario), Attitude::Friendly);
    let hit_points = scenario.engine_state.world.get::<&HitPoints>(wolf).unwrap();
    assert_eq!(hit_points.current(), hit_points.max() - 3);
    drop(hit_points);
    assert_eq!(ends(&scenario), vec![CalledEnd::LetGo]);
    assert!(called::called(&scenario.engine_state.world, wolf).is_none());
}

#[test]
fn a_blow_on_order_is_its_callers_and_one_unasked_is_its_own() {
    let mut scenario = fight(nature());
    let (fighter, wolf) = (scenario.entity("fighter"), scenario.entity("wolf"));
    turn::next_step(&mut scenario.engine_state, wolf, &[]);
    assert_eq!(called::acts_for(&scenario.engine_state.world, wolf), wolf);

    let order = attack(&scenario, "near");
    tell(&mut scenario, order).unwrap();
    end_turn(&mut scenario, "fighter");
    turn::next_step(&mut scenario.engine_state, wolf, &[]);
    assert_eq!(
        called::acts_for(&scenario.engine_state.world, wolf),
        fighter
    );
    // A reaction on somebody else's turn is its own again
    play(&mut scenario, "wolf");
    assert_eq!(called::acts_for(&scenario.engine_state.world, wolf), wolf);
}

#[test]
fn a_creature_with_no_caller_enters_a_fight_at_anothers_place_and_side() {
    let mut scenario = field();
    begin(&mut scenario);
    let near = scenario.entity("near");
    let entrant = called::enter(
        &mut scenario.engine_state,
        &Entrant {
            monster: MonsterId::from(WOLF),
            beside: near,
            within: Length::new::<foot>(10.0),
            hit_points: Some(4),
            size: Some(CreatureSize::Small),
        },
    )
    .unwrap();
    let [fighter, far] = ["fighter", "far"].map(|handle| scenario.entity(handle));
    assert_eq!(order_of_turns(&scenario), vec![fighter, near, entrant, far]);
    let world = &scenario.engine_state.world;
    let attitude = |other| systems::factions::mutual_attitude(world, entrant, other);
    assert_eq!(attitude(near), Attitude::Friendly);
    assert_eq!(attitude(fighter), Attitude::Hostile);
    assert_eq!(world.get::<&HitPoints>(entrant).unwrap().current(), 4);
    assert_eq!(world.get::<&HitPoints>(entrant).unwrap().max(), 4);
    assert_eq!(
        *world.get::<&CreatureSize>(entrant).unwrap(),
        CreatureSize::Small
    );
    assert!(called::called(world, entrant).is_none());
}

#[test]
fn a_creature_leaves_a_fight_without_dying() {
    let mut scenario = field();
    begin(&mut scenario);
    let near = scenario.entity("near");
    scenario.engine_state.despawn(near).unwrap();
    scenario.update(0.0);
    assert!(!order_of_turns(&scenario).contains(&near));
    assert!(events(&scenario, EventKindTag::ExperienceGained).is_empty());
    assert!(
        !events(&scenario, EventKindTag::LifeStateChanged)
            .iter()
            .any(|event| matches!(
                event,
                EventKind::LifeStateChanged {
                    new_state: LifeState::Dead,
                    ..
                }
            ))
    );
}

// -- Orders --

#[test]
fn orders_are_given_on_the_callers_turn_and_out_of_a_fight() {
    let mut scenario = field();
    call_wolf(&mut scenario, "wolf", nature());
    tell(&mut scenario, Order::Heel).unwrap();

    begin(&mut scenario);
    tell(&mut scenario, Order::Heel).unwrap();
    end_turn(&mut scenario, "fighter");
    let current_entity = current(&scenario);
    assert_eq!(
        tell(&mut scenario, Order::Heel),
        Err(OrderError::NotCallersTurn { current_entity })
    );
    // Nobody else's word counts
    let (near, wolf) = (scenario.entity("near"), scenario.entity("wolf"));
    assert_eq!(
        orders::may_give(&scenario.engine_state, near, wolf, &Order::Heel),
        Err(OrderError::NotItsCaller)
    );
}

#[test]
fn an_incapacitated_caller_tells_it_nothing() {
    let mut scenario = fight(nature());
    scenario
        .probe("fighter")
        .apply_effect("effect.condition.incapacitated");
    assert_eq!(
        tell(&mut scenario, Order::Heel),
        Err(OrderError::CallerCant)
    );
}

#[test]
fn an_order_has_a_range_and_a_cost_and_dismissing_has_its_own() {
    let mut scenario = fight(CallTerms {
        order_within_feet: Some(20.0),
        order_cost: bonus_action(),
        ..nature()
    });
    scenario.probe("wolf").teleport([-10.0, 0.0, 0.0]);
    assert_eq!(tell(&mut scenario, Order::Heel), Err(OrderError::TooFar));
    let (fighter, wolf) = (scenario.entity("fighter"), scenario.entity("wolf"));
    assert!(orders::may_dismiss(&scenario.engine_state, fighter, wolf).is_ok());

    scenario.probe("wolf").teleport([-3.0, 0.0, 0.0]);
    tell(&mut scenario, Order::Heel).unwrap();
    assert!(matches!(
        tell(&mut scenario, Order::Attack { target: None }),
        Err(OrderError::NotEnoughResources(_))
    ));
    assert_eq!(standing_order(&scenario), Some(Order::Heel));
}

#[test]
fn one_that_cannot_attack_is_not_told_to() {
    let mut scenario = fight(CallTerms {
        attacks: false,
        ..CallTerms::default()
    });
    assert_eq!(
        tell(&mut scenario, Order::Attack { target: None }),
        Err(OrderError::DoesNotAttack)
    );
}

#[test]
fn one_that_cannot_attack_makes_no_attack_by_its_nature_nor_when_an_enemy_walks_away() {
    let attacks_ready = |attacks: bool| {
        let mut scenario = fight(CallTerms {
            attacks,
            ..nature()
        });
        scenario.probe("near").teleport([1.5, 0.0, 1.0]);
        // A miss, so the goblin is there to walk away whatever the dice say
        scenario
            .probe("wolf")
            .teleport([0.0, 0.0, 1.0])
            .d20_force_outcome(
                D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
                D20CheckOutcome::Failure,
            );
        play_wolf(&mut scenario);
        let bites = bitten(&scenario).len();
        let (wolf, near) = (scenario.entity("wolf"), scenario.entity("near"));
        let steps_away = systems::movement::calculate_opportunity_attack(
            &scenario.engine_state,
            near,
            &[1.5, 0.0, 1.0].into(),
            &[6.0, 0.0, 1.0].into(),
            wolf,
        );
        (bites, steps_away.is_some())
    };
    assert_eq!(attacks_ready(true), (1, true));
    assert_eq!(attacks_ready(false), (0, false));
}

#[test]
fn one_called_by_a_called_creature_has_its_place_after_it_whoever_is_older() {
    let mut scenario = field();
    // In the world before whoever it will answer to
    scenario
        .spawn_monster("old", WOLF)
        .position([-3.0, 0.0, 0.0], true)
        .spawn();
    call_wolf(&mut scenario, "wolf", CallTerms::default());
    call_wolf(&mut scenario, "second", CallTerms::default());
    let (wolf, old) = (scenario.entity("wolf"), scenario.entity("old"));
    called::sway(
        &mut scenario.engine_state,
        wolf,
        old,
        &source(),
        &CallTerms::default(),
    )
    .unwrap();
    begin(&mut scenario);
    let expected: Vec<Entity> = ["fighter", "wolf", "old", "second", "near", "far"]
        .iter()
        .map(|handle| scenario.entity(handle))
        .collect();
    assert_eq!(order_of_turns(&scenario), expected);
}

#[test]
fn two_that_answer_to_each_other_roll_for_their_places() {
    let mut scenario = field();
    let (near, far) = (scenario.entity("near"), scenario.entity("far"));
    for (caller, called) in [(near, far), (far, near)] {
        let terms = CallTerms::default();
        called::sway(
            &mut scenario.engine_state,
            caller,
            called,
            &source(),
            &terms,
        )
        .unwrap();
    }
    begin(&mut scenario);
    let in_order = vec![scenario.entity("fighter"), near, far];
    assert_eq!(order_of_turns(&scenario), in_order);
    for entity in in_order {
        assert_eq!(current(&scenario), entity);
        systems::combat::end_turn(&mut scenario.engine_state, entity).unwrap();
        scenario.update(0.0);
    }
    assert_eq!(current(&scenario), scenario.entity("fighter"));
}

#[test]
fn an_order_against_a_friend_is_refused() {
    let mut scenario = fight(nature());
    let order = attack(&scenario, "fighter");
    assert_eq!(tell(&mut scenario, order), Err(OrderError::WrongTarget));
}

#[test]
fn an_order_stands_until_its_object_is_down() {
    let mut scenario = fight(nature());
    let order = attack(&scenario, "far");
    tell(&mut scenario, order.clone()).unwrap();
    play_wolf(&mut scenario);
    to_the_fighter(&mut scenario);
    assert_eq!(standing_order(&scenario), Some(order));

    let far = scenario.entity("far");
    systems::health::die(&mut scenario.engine_state, far, None);
    scenario.update(0.0);
    assert_eq!(standing_order(&scenario), None);
}

#[test]
fn an_order_ends_when_its_caller_is_incapacitated() {
    let mut scenario = fight(nature());
    tell(&mut scenario, Order::Heel).unwrap();
    scenario
        .probe("fighter")
        .apply_effect("effect.condition.incapacitated");
    scenario.update(0.0);
    assert_eq!(standing_order(&scenario), None);
}

#[test]
fn an_order_for_one_turn_is_over_after_it() {
    let mut scenario = fight(CallTerms {
        order_for_one_turn: true,
        ..nature()
    });
    tell(&mut scenario, Order::Heel).unwrap();
    play_wolf(&mut scenario);
    assert_eq!(standing_order(&scenario), None);
}

#[test]
fn told_to_help_it_helps_and_comes_back_if_nobody_makes_it_pay() {
    let helped = |free: bool| {
        let mut scenario = fight(CallTerms {
            attacks: false,
            ..CallTerms::default()
        });
        if free {
            // The goblin has no Reaction for it
            let near = scenario.entity("near");
            let reaction = ResourceAmountMap::from_iter([(
                ResourceId::from("resource.reaction"),
                ResourceAmount::Flat(1),
            )]);
            systems::resources::spend(&mut scenario.engine_state.world, near, &reaction).unwrap();
        }
        let against = scenario.entity_identifier("near");
        tell(&mut scenario, Order::Help { against }).unwrap();
        play_wolf(&mut scenario);
        assert_eq!(
            targets_of(&scenario, "action.help.assist_attack_roll"),
            vec![against]
        );
        scenario
            .probe("near")
            .assert_effect("effect.help.attack_roll");
        assert!(bitten(&scenario).is_empty());
        feet_between(&scenario, "wolf", "near")
    };
    assert!(helped(false) <= 5.0);
    assert!(helped(true) > 5.0);
}

#[test]
fn told_to_go_it_goes_as_far_as_it_has_to_and_waits() {
    let mut scenario = fight(nature());
    let spot = Point3::new(-16.0, 0.0, 0.0);
    let to = Destination::Spot(spot);
    tell(&mut scenario, Order::Go { to }).unwrap();
    play_wolf(&mut scenario);
    let off = |scenario: &Scenario| {
        let at = scenario.position("wolf");
        ((at.x - spot.x).powi(2) + (at.z - spot.z).powi(2)).sqrt()
    };
    // Farther than its Speed of 40 feet: it dashed
    assert!(off(&scenario) < 1.0, "{}", off(&scenario));
    to_the_fighter(&mut scenario);
    play_wolf(&mut scenario);
    assert!(off(&scenario) < 1.0);
    assert!(bitten(&scenario).is_empty());

    let to = Destination::Creature(scenario.entity_identifier("far"));
    to_the_fighter(&mut scenario);
    tell(&mut scenario, Order::Go { to }).unwrap();
    for _ in 0..2 {
        play_wolf(&mut scenario);
        to_the_fighter(&mut scenario);
    }
    assert!(feet_between(&scenario, "wolf", "far") <= 5.0);
}

#[test]
fn out_of_a_fight_it_goes_at_once() {
    let mut scenario = field();
    call_wolf(&mut scenario, "wolf", nature());
    let to = Destination::Spot(Point3::new(-14.0, 0.0, 0.0));
    tell(&mut scenario, Order::Go { to }).unwrap();
    for _ in 0..100 {
        let_it_pass(&mut scenario);
        scenario.update(0.2);
    }
    assert!((scenario.position("wolf").x + 14.0).abs() < 1.0);
}

#[test]
fn by_its_nature_it_attacks_its_callers_enemies() {
    let mut scenario = fight(nature());
    play_wolf(&mut scenario);
    assert_eq!(bitten(&scenario), vec![scenario.entity_identifier("near")]);
}

#[test]
fn on_guard_it_comes_to_its_callers_side_and_dodges() {
    let mut scenario = fight(CallTerms::default());
    scenario.probe("wolf").teleport([-8.0, 0.0, 0.0]);
    // An enemy by its caller's side is left alone while it does nothing
    scenario.probe("near").teleport([2.0, 0.0, 0.0]);
    play_wolf(&mut scenario);
    assert!(feet_between(&scenario, "wolf", "fighter") <= 5.0);
    assert!(bitten(&scenario).is_empty());
    scenario.probe("wolf").assert_effect("effect.dodge");
}

/// The Wolf beside its caller, on guard, just attacked by the near goblin
fn struck_on_guard(terms: CallTerms) -> Scenario {
    let mut scenario = fight(terms);
    play_wolf(&mut scenario);
    let wolf = scenario.position("wolf");
    scenario
        .probe("near")
        .teleport([wolf.x + 1.2, wolf.y, wolf.z + 0.6]);
    scenario
        .act("near", "action.melee_attack")
        .target_entity("wolf")
        .perform();
    let wolf = scenario.entity("wolf");
    systems::health::heal_full(&mut scenario.engine_state.world, wolf);
    to_the_fighter(&mut scenario);
    scenario
}

#[test]
fn on_guard_it_strikes_back_at_whoever_attacked_it() {
    let mut scenario = struck_on_guard(CallTerms::default());
    play_wolf(&mut scenario);
    assert_eq!(bitten(&scenario), vec![scenario.entity_identifier("near")]);

    // and not if it can't attack
    let mut scenario = struck_on_guard(CallTerms {
        attacks: false,
        ..CallTerms::default()
    });
    play_wolf(&mut scenario);
    assert!(bitten(&scenario).is_empty());
}

#[test]
fn on_guard_it_spares_one_that_has_yielded() {
    let mut scenario = struck_on_guard(CallTerms::default());
    end_turn(&mut scenario, "fighter");
    let (wolf, near) = (scenario.entity("wolf"), scenario.entity("near"));
    let step = turn::next_step(&mut scenario.engine_state, wolf, &[near]);
    assert!(matches!(step, Step::Take(_)), "{step:?}");
    let step = turn::next_step(&mut scenario.engine_state, wolf, &[]);
    assert!(
        matches!(step, Step::Fight { quarry: Some(quarry), stays: true } if quarry == near),
        "{step:?}"
    );
}

#[test]
fn a_saved_call_goes_on_as_it_was() {
    let mut scenario = fight(nature());
    let order = attack(&scenario, "far");
    tell(&mut scenario, order.clone()).unwrap();
    let saved = scenario
        .save_to_target(nat20_core::persistence::engine::SaveFileTarget::String)
        .unwrap();
    scenario
        .load_from_source(saved, LoadPolicy::Strict, false)
        .unwrap();
    assert_eq!(standing_order(&scenario), Some(order));
}
