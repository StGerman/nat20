//! A creature ends its move on a free spot: it can move through another
//! creature's space, but it can't end its move there. That holds for a walk
//! into range of its target (nat20-table TASKS.md ENG-12) and for a move that
//! provokes an opportunity attack inside another creature's space (ENG-18): it
//! walks on through that space to its goal once the attack is settled (ENG-22).
//! A Move to a point, or one its movement left cuts short, ends on the last
//! free spot along its path too (ENG-21).

use nat20_core::{
    components::{
        actions::targeting::{LineOfSight, TargetInstance},
        activity::{ActivityState, ActivityStateTag},
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        items::equipment::weapon::WeaponKind,
    },
    systems,
    test_utils::scenario::{Operator, Scenario},
};
use parry3d::na::Point3;
use uom::si::{f32::Length, length::meter};

/// Melee reach, measured from the walker to the target's centre.
const RANGE: f32 = 1.5;
const GOBLIN_X: f32 = 8.0;

fn walk_scenario(blocker_x: Option<f32>) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([GOBLIN_X, 0.0, 0.0], true)
        .spawn();
    if let Some(x) = blocker_x {
        scenario
            .spawn_hero("cleric", "hero.cleric")
            .position([x, 0.0, 0.0], true)
            .spawn();
    }
    scenario
}

/// Where the fighter's walk into range of the goblin ends, and the goblin's centre.
fn walk_to_goblin(scenario: &mut Scenario) -> (Point3<f32>, Point3<f32>) {
    let fighter = scenario.entity("fighter");
    let target = TargetInstance::entity(scenario.entity_identifier("goblin"));
    let result = systems::movement::path_in_range_of_target(
        &mut scenario.engine_state,
        fighter,
        &target,
        Length::new::<meter>(RANGE),
        true,
        LineOfSight::ignore(),
        false,
    )
    .expect("a path into range");
    let end = *result
        .path_result
        .taken_path
        .end()
        .expect("the fighter moves");
    let centre = target
        .position(&scenario.engine_state.world)
        .expect("the goblin has a position");
    (end, centre)
}

#[test]
fn the_space_a_creature_stands_in_is_not_free() {
    let scenario = walk_scenario(None);
    let fighter = scenario.entity("fighter");
    let engine_state = &scenario.engine_state;

    assert!(systems::movement::is_free_spot(
        engine_state,
        fighter,
        &Point3::new(0.0, 0.0, 0.0)
    ));
    assert!(systems::movement::is_free_spot(
        engine_state,
        fighter,
        &Point3::new(4.0, 0.0, 0.0)
    ));
    assert!(!systems::movement::is_free_spot(
        engine_state,
        fighter,
        &Point3::new(GOBLIN_X, 0.0, 0.0)
    ));
}

#[test]
fn a_walk_into_reach_with_nobody_in_the_way_stops_in_reach() {
    let mut scenario = walk_scenario(None);
    let fighter = scenario.entity("fighter");

    let (end, centre) = walk_to_goblin(&mut scenario);

    assert!(
        (end - centre).norm() <= RANGE + 0.01,
        "{end} is out of reach"
    );
    assert!(systems::movement::is_free_spot(
        &scenario.engine_state,
        fighter,
        &end
    ));
}

#[test]
fn a_walk_into_reach_goes_around_a_creature_standing_where_it_would_stop() {
    // The cleric stands where the straight walk would enter the goblin's reach,
    // so the only free spots in reach are off the straight line.
    let mut scenario = walk_scenario(Some(GOBLIN_X - RANGE));
    let fighter = scenario.entity("fighter");

    let (end, centre) = walk_to_goblin(&mut scenario);

    assert!(
        (end - centre).norm() <= RANGE + 0.01,
        "{end} is out of reach"
    );
    assert!(
        systems::movement::is_free_spot(&scenario.engine_state, fighter, &end),
        "{end} is in another creature's space"
    );
}

#[test]
fn a_creature_in_reach_but_in_another_creatures_space_still_moves_to_a_free_spot() {
    // The cleric shares the fighter's spot, already in the goblin's reach
    let mut scenario = walk_scenario(Some(GOBLIN_X - RANGE + 0.5));
    let fighter = scenario.entity("fighter");
    systems::geometry::teleport_to(
        &mut scenario.engine_state.world,
        fighter,
        &Point3::new(GOBLIN_X - RANGE + 0.5, 0.0, 0.0),
    );

    let (end, centre) = walk_to_goblin(&mut scenario);

    assert!(
        (end - centre).norm() <= RANGE + 0.01,
        "{end} is out of reach"
    );
    assert!(
        systems::movement::is_free_spot(&scenario.engine_state, fighter, &end),
        "{end} is in another creature's space"
    );
}

/// The fighter's reach in meters (radius + 5 ft), as in `opportunity_attack.rs`.
const FIGHTER_REACH: f32 = 1.974;
/// The cleric stands where the goblin leaves the fighter's reach.
const CLERIC_X: f32 = 2.2;
const GOBLIN_START_X: f32 = 1.0;

/// The goblin, in the fighter's reach, walks away through the cleric's space and
/// leaves the fighter's reach while inside it.
fn walk_away_scenario() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([GOBLIN_START_X, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .position([CLERIC_X, 0.0, 0.0], true)
        .spawn();
    scenario
}

/// Where the goblin is, and whether it is still walking.
fn goblin_at(scenario: &Scenario) -> (Point3<f32>, ActivityStateTag) {
    let goblin = scenario.entity("goblin");
    let world = &scenario.engine_state.world;
    let at = systems::geometry::get_foot_position(world, goblin).expect("the goblin stands");
    let activity = systems::helpers::get_component::<ActivityState>(world, goblin).tag();
    (at, activity)
}

#[test]
fn a_move_that_provokes_inside_another_creatures_space_walks_on_to_its_goal_after_the_attack() {
    let mut scenario = walk_away_scenario();
    let goblin = scenario.entity("goblin");
    let provoked = [FIGHTER_REACH, 0.0, 0.0].into();
    assert!(
        !systems::movement::is_free_spot(&scenario.engine_state, goblin, &provoked),
        "the goblin must leave the fighter's reach inside the cleric's space"
    );

    scenario.movement("goblin", [3.0, 0.0, 0.0]);

    // It waits where it provoked, still walking, while the fighter decides.
    let (at, activity) = goblin_at(&scenario);
    assert!((at.x - FIGHTER_REACH).abs() < 0.01, "{at}");
    assert_eq!(activity, ActivityStateTag::Moving);

    scenario.probe("fighter").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
        D20CheckOutcome::Failure,
    );
    scenario.react("fighter").option_index(0).perform();
    for _ in 0..10 {
        scenario.update(0.1);
    }

    // Then it walks on past the cleric to where it was going (ENG-22), a free
    // spot, as the end of every move is.
    let (stop, activity) = goblin_at(&scenario);
    assert_eq!(activity, ActivityStateTag::Idle);
    assert!(
        systems::movement::is_free_spot(&scenario.engine_state, goblin, &stop),
        "{stop} is in another creature's space"
    );
    assert!((stop.x - 3.0).abs() < 0.01, "{stop}");
}

#[test]
fn a_creature_the_opportunity_attack_drops_walks_no_further() {
    let mut scenario = walk_away_scenario();
    // At 1 Hit Point, any hit drops it.
    let hp = scenario.probe("goblin").hp();
    scenario
        .probe("goblin")
        .damage(hp - 1, DamageType::Bludgeoning)
        .assert_hp(Operator::Equal(1));

    scenario.movement("goblin", [3.0, 0.0, 0.0]);
    scenario.probe("fighter").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
        D20CheckOutcome::Success,
    );
    scenario.react("fighter").option_index(0).perform();
    for _ in 0..10 {
        scenario.update(0.1);
    }

    let (at, activity) = goblin_at(&scenario);
    assert_eq!(activity, ActivityStateTag::Idle);
    assert!(
        (at.x - FIGHTER_REACH).abs() < 0.01,
        "{at} moved after it dropped"
    );
}

/// Where `handle` stands now.
fn foot(scenario: &Scenario, handle: &str) -> Point3<f32> {
    systems::geometry::get_foot_position(&scenario.engine_state.world, scenario.entity(handle))
        .expect("it stands")
}

#[test]
fn a_move_to_a_point_where_a_creature_stands_ends_on_the_last_free_spot_before_it() {
    let mut scenario = walk_scenario(None);
    let fighter = scenario.entity("fighter");

    scenario.movement("fighter", [GOBLIN_X, 0.0, 0.0]);

    let stop = foot(&scenario, "fighter");
    assert!(
        systems::movement::is_free_spot(&scenario.engine_state, fighter, &stop),
        "{stop} is in the goblin's space"
    );
    assert!(
        stop.x > GOBLIN_X - 2.0 && stop.x < GOBLIN_X,
        "{stop} is not just short of the goblin"
    );
}

#[test]
fn a_move_its_movement_cuts_short_inside_a_creatures_space_ends_on_the_last_free_spot() {
    // The fighter's 30 feet (9.144 m) run out inside the cleric's space, on the
    // way to a point well past it.
    let mut scenario = walk_scenario(Some(9.1));
    scenario
        .encounter()
        .initiative_order(vec!["fighter", "goblin", "cleric"])
        .build();
    let fighter = scenario.entity("fighter");
    assert!(
        !systems::movement::is_free_spot(
            &scenario.engine_state,
            fighter,
            &[9.144, 0.0, 0.0].into()
        ),
        "the fighter's movement must run out inside the cleric's space"
    );

    scenario.movement("fighter", [12.0, 0.0, 0.0]);

    let stop = foot(&scenario, "fighter");
    assert!(
        systems::movement::is_free_spot(&scenario.engine_state, fighter, &stop),
        "{stop} is in the cleric's space"
    );
    assert!(
        (stop - Point3::new(0.0, 0.0, 0.0)).norm() <= 9.144 + 0.01,
        "{stop} is past the fighter's movement"
    );
}

#[test]
fn a_walk_into_reach_cut_short_in_a_creatures_space_does_not_reach_its_goal() {
    // The fighter's 30 feet (9.144 m) run out inside the cleric's space, still
    // short of the goblin's reach. The walk ends on a free spot before the
    // cleric, and that spot is not the goal: a strike from there is out of range.
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .position([9.1, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([12.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["fighter", "goblin", "cleric"])
        .build();
    let fighter = scenario.entity("fighter");
    let target = TargetInstance::entity(scenario.entity_identifier("goblin"));

    let walk = systems::movement::path_in_range_of_target(
        &mut scenario.engine_state,
        fighter,
        &target,
        Length::new::<meter>(RANGE),
        true,
        LineOfSight::ignore(),
        true,
    )
    .expect("a path towards the goblin")
    .path_result;

    let end = *walk.taken_path.end().expect("the fighter moves");
    assert!(
        systems::movement::is_free_spot(&scenario.engine_state, fighter, &end),
        "{end} is in the cleric's space"
    );
    assert!(
        (end - Point3::new(12.0, 0.0, 0.0)).norm() > RANGE,
        "{end} is in reach, so the walk was never cut short"
    );
    assert!(!walk.reaches_goal(), "{end} is not in the goblin's reach");
}
