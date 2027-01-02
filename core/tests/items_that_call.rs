//! Magic items that call a creature or sway one (SRD 5.2.1, Magic Items; nat20-table's Summons
//! design §6): the three Bags of Tricks, the Robe of Useful Items' animals, the Silver Raven, the
//! Staff of the Python and the Pipes of the Sewers; and the Troll Limb, which nothing calls.

extern crate nat20_core;

use hecs::Entity;
use nat20_core::{
    components::{
        ability::Ability,
        actions::action::{ActionPayloadComponent, ActionResultComponent},
        called::{CallDuration, Called, CalledEnd, CalledInitiative, IdleConduct, Order, Summon},
        d20::{D20CheckKind, D20CheckOutcome},
        damage::DamageType,
        faction::Attitude,
        id::{ActionId, EffectId, ItemId, Name},
        modifier::ModifierSource,
        resource::RechargeRule,
        rng,
        saving_throw::SavingThrowKind,
        time::{TimeMode, TimeStep},
    },
    engine::{command::PlayerId, event::EventKind},
    registry::registry::{EffectsRegistry, MonstersRegistry},
    systems::{
        self,
        called::orders::{self, OrderError},
    },
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;
use uuid::Uuid;

const RAVEN: &str = "item.figurine_of_wondrous_power_silver_raven";
const THROW_RAVEN: &str = "action.item.throw_silver_raven";
const SEND_RAVEN: &str = "action.item.send_silver_raven";
const RAVEN_RESTS: &str = "effect.item.silver_raven_rests";
const STAFF: &str = "item.staff_of_the_python";
const THROW_STAFF: &str = "action.item.throw_staff_of_the_python";
const STAFF_RESTS: &str = "effect.item.staff_of_the_python_rests";
const PIPES: &str = "item.pipes_of_the_sewers";
const PLAY: &str = "action.item.play_pipes_of_the_sewers";
const CALL_TWO: &str = "action.item.call_two_swarms_of_rats";
const PLAYING: &str = "effect.item.pipes_of_the_sewers_playing";
const DEAF: &str = "effect.item.pipes_of_the_sewers_deaf";
const SWARM: &str = "monster.swarm_of_rats";
const WISDOM: D20CheckKind = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));

/// Nobody the AI plays
fn player() -> Option<PlayerId> {
    Some(PlayerId(Uuid::from_u128(1)))
}

/// A fighter in the open with the item
fn fighter_with(item: &str) -> Scenario {
    let mut scenario = Scenario::new();
    for (handle, x) in [("hero", 0.0), ("friend", -6.0)] {
        scenario
            .spawn_hero(handle, "hero.fighter")
            .position([x, 0.0, 0.0], true)
            .owner(player())
            .spawn();
    }
    scenario.probe("hero").give_item(item);
    scenario
}

fn attune(scenario: &mut Scenario, handle: &str, item: &str) {
    let hero = scenario.entity(handle);
    systems::attunement::attune(&mut scenario.engine_state, hero, &ItemId::from(item)).unwrap();
}

/// The one attuned to it holds the staff
fn with_staff() -> Scenario {
    let mut scenario = fighter_with(RAVEN);
    scenario.probe("hero").equip(STAFF);
    attune(&mut scenario, "hero", STAFF);
    scenario
}

fn new_turn(scenario: &mut Scenario, handle: &str) {
    let hero = scenario.entity(handle);
    systems::resources::recharge(&mut scenario.engine_state.world, hero, &RechargeRule::Turn);
}

/// Throws the item at a spot so many metres to the east
fn throw(scenario: &mut Scenario, action: &str, x: f32) {
    new_turn(scenario, "hero");
    scenario
        .probe("hero")
        .act(action)
        .target_point([x, 0.0, 0.0])
        .perform();
}

fn refuse(scenario: &mut Scenario, handle: &str, action: &str) {
    new_turn(scenario, handle);
    scenario
        .probe(handle)
        .act(action)
        .target_point([3.0, 0.0, 0.0])
        .assert_perform_fails();
}

fn called(scenario: &Scenario) -> Vec<(Entity, Called)> {
    let world = &scenario.engine_state.world;
    systems::called::called_by(world, scenario.entity("hero"))
        .into_iter()
        .map(|entity| (entity, systems::called::called(world, entity).unwrap()))
        .collect()
}

/// The one creature the hero has called, known as `handle` from here on
fn the_creature(scenario: &mut Scenario, handle: &str) -> Entity {
    let called = called(scenario);
    assert_eq!(called.len(), 1);
    scenario.add_handle(handle.to_string(), called[0].0);
    called[0].0
}

fn dismiss(scenario: &mut Scenario, handle: &str) -> Result<(), OrderError> {
    new_turn(scenario, "hero");
    let (hero, creature) = (scenario.entity("hero"), scenario.entity(handle));
    orders::dismiss(&mut scenario.engine_state, hero, creature)
}

fn ends(scenario: &Scenario) -> Vec<CalledEnd> {
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter_map(|event| match event.kind {
            EventKind::CalledGone { reason, .. } => Some(reason),
            _ => None,
        })
        .collect()
}

fn has_item(scenario: &Scenario, item: &str) -> bool {
    systems::attunement::has_item(
        &scenario.engine_state.world,
        scenario.entity("hero"),
        &ItemId::from(item),
    )
}

fn pass_hours(scenario: &mut Scenario, handle: &str, hours: f32) {
    let entity = scenario.entity(handle);
    systems::time::set_time_mode(&mut scenario.engine_state.world, entity, TimeMode::RealTime);
    systems::time::advance_time(
        &mut scenario.engine_state,
        entity,
        TimeStep::RealTime {
            delta_seconds: hours * 60.0 * 60.0,
        },
    );
    scenario.update(0.0);
}

fn rows(action: &str) -> Vec<(String, Vec<Summon>)> {
    let id = ActionId::from(action);
    systems::actions::get_action(&id)
        .unwrap()
        .kind()
        .phases(None)
        .into_iter()
        .flat_map(|phase| phase.payload.components())
        .find_map(|component| match component {
            ActionPayloadComponent::Table(table) => Some(
                table
                    .rows()
                    .iter()
                    .map(|row| (row.name.clone(), row.calls.clone()))
                    .collect(),
            ),
            _ => None,
        })
        .unwrap()
}

/// The row the last roll on a table drew
fn drawn(scenario: &Scenario) -> String {
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .rev()
        .find_map(|event| match &event.kind {
            EventKind::ActionResult { result, .. } => {
                result
                    .components()
                    .iter()
                    .find_map(|component| match component {
                        ActionResultComponent::Table(Some(table)) => Some(table.row.name.clone()),
                        _ => None,
                    })
            }
            _ => None,
        })
        .unwrap()
}

// -- Bags of Tricks --

#[rstest]
#[case("gray", "Weasel", "Giant Elk")]
#[case("rust", "Rat", "Brown Bear")]
#[case("tan", "Jackal", "Tiger")]
fn each_row_of_a_bag_is_a_beast(#[case] bag: &str, #[case] first: &str, #[case] last: &str) {
    let rows = rows(&format!("action.item.draw_from_{bag}_bag_of_tricks"));
    assert_eq!(rows.len(), 8);
    assert_eq!((rows[0].0.as_str(), rows[7].0.as_str()), (first, last));
    for (name, calls) in rows {
        assert_eq!(calls.len(), 1, "{name}");
        let monster = calls[0].monster.as_ref().unwrap();
        assert_eq!(MonstersRegistry::get(monster).unwrap().name, name);
        let terms = &calls[0].terms;
        assert_eq!(terms.initiative, CalledInitiative::AfterCaller);
        assert_eq!(terms.lasts, CallDuration::UntilDawn);
        assert_eq!(terms.idle, IdleConduct::Nature);
        assert!(terms.order_for_one_turn && terms.dismissal.is_none());
    }
}

#[test]
fn a_bag_gives_three_beasts_a_day_and_they_go_at_dawn() {
    let draw = "action.item.draw_from_gray_bag_of_tricks";
    let mut scenario = fighter_with("item.gray_bag_of_tricks");
    for (earlier, side) in [-4.0, 0.0, 4.0].into_iter().enumerate() {
        assert_eq!(called(&scenario).len(), earlier);
        new_turn(&mut scenario, "hero");
        scenario
            .probe("hero")
            .act(draw)
            .target_point([3.0, 0.0, side])
            .perform();
        let name = drawn(&scenario);
        let (world, friend) = (&scenario.engine_state.world, scenario.entity("friend"));
        let beast = called(&scenario).into_iter().find(|(entity, _)| {
            systems::helpers::get_component::<Name>(world, *entity).as_str() == name
        });
        let (beast, _) = beast.unwrap_or_else(|| panic!("no {name} came"));
        assert_eq!(
            systems::factions::mutual_attitude(world, beast, friend),
            Attitude::Friendly
        );
    }
    refuse(&mut scenario, "hero", draw);
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    assert!(called(&scenario).is_empty());
    assert_eq!(ends(&scenario), vec![CalledEnd::RanOut; 3]);
    throw(&mut scenario, draw, 4.0);
    assert_eq!(called(&scenario).len(), 1);
}

#[test]
fn an_order_to_a_bag_s_beast_is_a_bonus_action_for_one_turn() {
    let mut scenario = fighter_with("item.tan_bag_of_tricks");
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([25.0, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    throw(
        &mut scenario,
        "action.item.draw_from_tan_bag_of_tricks",
        4.0,
    );
    let beast = the_creature(&mut scenario, "beast");
    scenario
        .encounter()
        .initiative_order(vec!["hero", "friend", "goblin"])
        .build();
    let hero = scenario.entity("hero");
    orders::give(&mut scenario.engine_state, hero, beast, Order::Heel).unwrap();
    assert!(matches!(
        orders::give(&mut scenario.engine_state, hero, beast, Order::Heel),
        Err(OrderError::NotEnoughResources(_))
    ));
    scenario.probe("hero").end_turn();
    scenario.probe("beast").end_turn();
    assert_eq!(called(&scenario)[0].1.order(), None);
}

// -- The Robe of Useful Items --

#[test]
fn the_robe_s_horse_and_mastiffs_come_alive() {
    let patch = "action.item.detach_patch";
    let animals: Vec<(String, usize)> = rows(patch)
        .into_iter()
        .filter(|(_, calls)| !calls.is_empty())
        .map(|(name, calls)| (name, calls.len()))
        .collect();
    assert_eq!(
        animals,
        vec![
            ("a Riding Horse with a Riding Saddle".to_string(), 1),
            ("2 Mastiffs".to_string(), 2)
        ]
    );
    // Seeded until the dogs come: the first patch also rolls how many there are
    let came = (0..400).any(|seed| {
        let mut scenario = fighter_with(RAVEN);
        scenario.probe("hero").equip("item.robe_of_useful_items");
        rng::seed(seed);
        scenario.probe("hero").act(patch).perform();
        if drawn(&scenario) != "2 Mastiffs" {
            return false;
        }
        assert_eq!(called(&scenario).len(), 2);
        true
    });
    assert!(came);
}

// -- The Silver Raven --

#[test]
fn the_figurine_is_the_raven_until_it_is_a_figurine_again() {
    let mut scenario = fighter_with(RAVEN);
    scenario.probe("hero").assert_no_action(SEND_RAVEN);
    throw(&mut scenario, THROW_RAVEN, 12.0);
    let raven = the_creature(&mut scenario, "raven");
    assert!(!has_item(&scenario, RAVEN));
    scenario.probe("hero").assert_has_action(SEND_RAVEN);
    // Its owner has to touch it
    assert_eq!(dismiss(&mut scenario, "raven"), Err(OrderError::TooFar));
    scenario.probe("raven").teleport([1.5, 0.0, 0.0]);
    dismiss(&mut scenario, "raven").unwrap();
    scenario.update(0.1);
    assert!(!scenario.engine_state.world.contains(raven));
    assert!(has_item(&scenario, RAVEN));
    scenario
        .probe("hero")
        .assert_no_action(SEND_RAVEN)
        .assert_effect(RAVEN_RESTS);

    // Two days, by whoever it is handed to too
    scenario.probe("friend").give_item(RAVEN);
    refuse(&mut scenario, "hero", THROW_RAVEN);
    refuse(&mut scenario, "friend", THROW_RAVEN);
    pass_hours(&mut scenario, "hero", 47.0);
    refuse(&mut scenario, "hero", THROW_RAVEN);
    pass_hours(&mut scenario, "hero", 1.1);
    throw(&mut scenario, THROW_RAVEN, 3.0);
    assert_eq!(called(&scenario).len(), 1);
}

#[test]
fn a_raven_far_off_leaves_its_figurine_where_it_was() {
    let mut scenario = fighter_with(RAVEN);
    throw(&mut scenario, THROW_RAVEN, 12.0);
    the_creature(&mut scenario, "raven");
    pass_hours(&mut scenario, "raven", 11.9);
    assert_eq!(called(&scenario).len(), 1);
    pass_hours(&mut scenario, "raven", 0.2);
    assert!(called(&scenario).is_empty());
    assert_eq!(ends(&scenario), vec![CalledEnd::RanOut]);
    assert!(!has_item(&scenario, RAVEN));
    scenario.assert_world_items(&[RAVEN]);
    scenario.probe("hero").assert_effect(RAVEN_RESTS);
}

#[test]
fn a_raven_killed_is_a_figurine_again() {
    let mut scenario = fighter_with(RAVEN);
    throw(&mut scenario, THROW_RAVEN, 12.0);
    the_creature(&mut scenario, "raven");
    scenario.probe("raven").kill();
    scenario.update(0.1);
    assert_eq!(ends(&scenario), vec![CalledEnd::Killed]);
    scenario.assert_world_items(&[RAVEN]);
}

// -- The Staff of the Python --

#[test]
fn the_staff_is_thrown_from_the_hand_by_one_attuned_to_it() {
    let mut scenario = fighter_with(RAVEN);
    scenario
        .probe("hero")
        .equip(STAFF)
        .assert_no_action(THROW_STAFF);
    attune(&mut scenario, "hero", STAFF);
    scenario.probe("hero").assert_has_action(THROW_STAFF);
    throw(&mut scenario, THROW_STAFF, 3.0);
    the_creature(&mut scenario, "snake");
    assert!(!has_item(&scenario, STAFF));
    scenario.probe("hero").assert_no_action(THROW_STAFF);
}

#[test]
fn a_snake_called_back_is_whole_the_next_time_an_hour_on() {
    let mut scenario = with_staff();
    throw(&mut scenario, THROW_STAFF, 3.0);
    the_creature(&mut scenario, "snake");
    let whole = scenario.probe("snake").max_hp();
    scenario
        .probe("snake")
        .damage(5, DamageType::Slashing)
        .assert_hp(Operator::Equal(whole - 5));
    scenario.probe("snake").teleport([9.0, 0.0, 0.0]);
    dismiss(&mut scenario, "snake").unwrap();
    scenario.update(0.1);
    // In the snake's space, out of the hero's reach
    scenario.assert_world_items(&[STAFF]);
    scenario.probe("hero").equip(STAFF);
    refuse(&mut scenario, "hero", THROW_STAFF);
    pass_hours(&mut scenario, "hero", 1.1);
    scenario.probe("hero").assert_no_effect(STAFF_RESTS);
    throw(&mut scenario, THROW_STAFF, 3.0);
    the_creature(&mut scenario, "another");
    scenario.probe("another").assert_hp(Operator::Equal(whole));
}

#[test]
fn a_snake_killed_takes_the_staff_with_it() {
    let mut scenario = with_staff();
    throw(&mut scenario, THROW_STAFF, 3.0);
    the_creature(&mut scenario, "snake");
    scenario.probe("snake").kill();
    scenario.update(0.1);
    assert_eq!(ends(&scenario), vec![CalledEnd::Killed]);
    assert!(!has_item(&scenario, STAFF));
    scenario.assert_world_items(&[]);
    scenario.probe("hero").assert_no_effect(STAFF_RESTS);
}

#[test]
fn the_snake_hears_its_caller_within_60_feet() {
    let mut scenario = with_staff();
    throw(&mut scenario, THROW_STAFF, 3.0);
    let snake = the_creature(&mut scenario, "snake");
    let hero = scenario.entity("hero");
    assert_eq!(
        orders::may_give(&scenario.engine_state, hero, snake, &Order::Heel),
        Ok(())
    );
    scenario.probe("snake").teleport([22.0, 0.0, 0.0]);
    assert_eq!(
        orders::may_give(&scenario.engine_state, hero, snake, &Order::Heel),
        Err(OrderError::TooFar)
    );
}

// -- The Pipes of the Sewers --

/// A piper, a friend and a swarm of rats so many metres off, whose Wisdom save comes out so
fn piper(swarm: f32, outcome: D20CheckOutcome) -> Scenario {
    let mut scenario = fighter_with(PIPES);
    attune(&mut scenario, "hero", PIPES);
    scenario
        .spawn_monster("swarm", SWARM)
        .position([swarm, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    scenario.probe("swarm").d20_force_outcome(WISDOM, outcome);
    scenario
}

fn play(scenario: &mut Scenario) {
    new_turn(scenario, "hero");
    scenario.probe("hero").act(PLAY).perform();
    scenario.update(0.1);
}

fn obeys(scenario: &Scenario) -> bool {
    let called = called(scenario);
    called
        .iter()
        .any(|(entity, called)| *entity == scenario.entity("swarm") && called.swayed)
}

fn attitude(scenario: &Scenario) -> Attitude {
    systems::factions::mutual_attitude(
        &scenario.engine_state.world,
        scenario.entity("swarm"),
        scenario.entity("friend"),
    )
}

#[test]
fn a_swarm_the_music_sways_obeys_while_it_lasts() {
    let mut scenario = piper(6.0, D20CheckOutcome::Failure);
    scenario
        .encounter()
        .initiative_order(vec!["hero", "swarm", "friend"])
        .build();
    assert_eq!(attitude(&scenario), Attitude::Hostile);
    play(&mut scenario);
    assert!(obeys(&scenario));
    assert_eq!(attitude(&scenario), Attitude::Friendly);
    let round = |scenario: &mut Scenario| {
        for handle in ["hero", "swarm", "friend"] {
            scenario.probe(handle).end_turn();
        }
        scenario.update(0.1);
    };
    round(&mut scenario);
    play(&mut scenario);
    round(&mut scenario);
    assert!(obeys(&scenario));
    // A turn without playing
    scenario.probe("hero").end_turn();
    scenario.update(0.1);
    assert!(!obeys(&scenario));
    assert_eq!(attitude(&scenario), Attitude::Hostile);
    assert_eq!(ends(&scenario), vec![CalledEnd::LetGo]);
    // The music can sway it again
    scenario.probe("swarm").assert_no_effect(DEAF);
}

#[test]
fn a_swarm_that_saves_is_deaf_to_the_pipes_for_a_day() {
    let mut scenario = piper(6.0, D20CheckOutcome::Success);
    play(&mut scenario);
    assert!(!obeys(&scenario));
    scenario
        .probe("swarm")
        .assert_effect(DEAF)
        .d20_clear_forced_outcome(WISDOM)
        .d20_force_outcome(WISDOM, D20CheckOutcome::Failure);
    play(&mut scenario);
    assert!(!obeys(&scenario));
    pass_hours(&mut scenario, "swarm", 24.1);
    play(&mut scenario);
    assert!(obeys(&scenario));
}

#[test]
fn a_swarm_saves_when_it_comes_within_30_feet_of_the_music() {
    let mut scenario = piper(15.0, D20CheckOutcome::Failure);
    play(&mut scenario);
    assert!(!obeys(&scenario));
    scenario.probe("swarm").teleport([8.0, 0.0, 0.0]);
    scenario.update(0.1);
    assert!(obeys(&scenario));
}

#[test]
fn a_swarm_that_starts_its_turn_too_far_off_is_let_go_for_a_day() {
    let mut scenario = piper(6.0, D20CheckOutcome::Failure);
    scenario
        .encounter()
        .initiative_order(vec!["hero", "swarm", "friend"])
        .build();
    play(&mut scenario);
    scenario.probe("swarm").teleport([15.0, 0.0, 0.0]);
    scenario.update(0.1);
    assert!(obeys(&scenario));
    scenario.probe("hero").end_turn();
    scenario.update(0.1);
    assert!(!obeys(&scenario));
    scenario.probe("swarm").assert_effect(DEAF);
}

#[test]
fn a_swarm_another_commands_hears_nothing() {
    let mut scenario = piper(6.0, D20CheckOutcome::Failure);
    let (friend, swarm) = (scenario.entity("friend"), scenario.entity("swarm"));
    systems::called::sway(
        &mut scenario.engine_state,
        friend,
        swarm,
        &ModifierSource::Custom("a whistle".to_string()),
        &Default::default(),
    )
    .unwrap();
    play(&mut scenario);
    assert!(!obeys(&scenario));
    assert_eq!(
        systems::called::caller(&scenario.engine_state.world, swarm),
        Some(friend)
    );
}

#[test]
fn rats_are_called_for_charges_while_the_pipes_play() {
    let mut scenario = piper(30.0, D20CheckOutcome::Failure);
    let pipes = ItemId::from(PIPES);
    scenario.probe("hero").assert_action_unavailable(CALL_TWO);
    play(&mut scenario);
    scenario.probe("hero").assert_effect(PLAYING);
    scenario.probe("hero").act(CALL_TWO).perform();
    assert_eq!(
        systems::charges::left(&scenario.engine_state, &pipes),
        Some(1)
    );
    play(&mut scenario);
    scenario.probe("hero").assert_action_unavailable(CALL_TWO);
}

#[test]
fn only_a_swarm_of_rats_hears_the_pipes() {
    let sways = EffectsRegistry::get(&EffectId::from(PLAYING))
        .and_then(|effect| effect.sways.clone())
        .unwrap();
    let hearers: Vec<&str> = MonstersRegistry::values()
        .filter(|monster| monster.effects.contains(&sways.creatures_with))
        .map(|monster| monster.name.as_str())
        .collect();
    assert_eq!(hearers, vec!["Swarm of Rats"]);
}

// -- The Troll Limb --

#[test]
fn a_troll_limb_regenerates_unless_acid_or_fire_has_touched_it() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("limb", "monster.troll_limb")
        .position([0.0, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    scenario
        .spawn_hero("hero", "hero.fighter")
        .position([20.0, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["hero", "limb"])
        .build();
    let mut round = |damage_type: DamageType, left: u32| {
        scenario.probe("limb").damage(6, damage_type);
        scenario.probe("hero").end_turn();
        scenario
            .probe("limb")
            .assert_hp(Operator::Equal(left))
            .end_turn();
    };
    round(DamageType::Slashing, 13);
    round(DamageType::Fire, 7);
    round(DamageType::Slashing, 6);
}
