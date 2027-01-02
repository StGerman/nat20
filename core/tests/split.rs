//! Oozes that split (SRD 5.2.1, Ochre Jelly, Split): what divides one, what the two pieces are,
//! and what nobody gets for it.

extern crate nat20_core;

mod common;

use std::str::FromStr;

use hecs::Entity;
use nat20_core::{
    components::{
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        faction::Attitude,
        health::hit_points::HitPoints,
        id::EffectId,
        items::{equipment::weapon::WeaponKind, inventory::Inventory, money::MonetaryValue},
        resource::{ResourceAmount, ResourceAmountMap},
        species::CreatureSize,
    },
    engine::{
        command::PlayerId,
        event::{EventKind, EventKindTag},
    },
    systems,
    test_utils::scenario::{Operator, Scenario},
};
use parry3d::{na::Point3, shape::TriMesh};
use rstest::rstest;
use uuid::Uuid;

const JELLY: &str = "monster.ochre_jelly";

#[test]
fn the_jellys_attack_matches_the_srd() {
    common::attacks_match_the_srd(&[("ochre_jelly", "ochre-jelly")]);
}

/// Nobody the AI plays
fn player() -> Option<PlayerId> {
    Some(PlayerId(Uuid::from_u128(1)))
}

/// A level 5 Fighter with a Greatsword beside an Ochre Jelly, and a goblin out of the way
fn field() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    for (handle, monster, x) in [
        ("jelly", JELLY, 2.5),
        ("goblin", "monster.goblin_warrior", 14.0),
    ] {
        scenario
            .spawn_monster(handle, monster)
            .position([x, 0.0, 0.0], true)
            .owner(player())
            .spawn();
    }
    scenario
}

fn in_a_fight() -> Scenario {
    let mut scenario = field();
    scenario
        .encounter()
        .initiative_order(vec!["fighter", "jelly", "goblin"])
        .build();
    scenario
}

/// Deals the damage and lets the blow be over
fn deal(scenario: &mut Scenario, amount: u32, damage_type: DamageType) {
    scenario.probe("jelly").damage(amount, damage_type);
    scenario.update(0.0);
}

/// The pieces of every split so far
fn pieces(scenario: &Scenario) -> Vec<[Entity; 2]> {
    let events = scenario.engine_state.event_log.events.iter();
    events
        .filter_map(|event| match &event.kind {
            EventKind::CreatureSplit { into, .. } => Some([into[0].id(), into[1].id()]),
            _ => None,
        })
        .collect()
}

fn hit_points(scenario: &Scenario, entity: Entity) -> (u32, u32) {
    let hit_points = scenario.engine_state.world.get::<&HitPoints>(entity);
    let hit_points = hit_points.unwrap();
    (hit_points.current(), hit_points.max())
}

fn size(scenario: &Scenario, entity: Entity) -> CreatureSize {
    let world = &scenario.engine_state.world;
    CreatureSize::clone(&world.get::<&CreatureSize>(entity).unwrap())
}

fn order_of_turns(scenario: &Scenario) -> Vec<Entity> {
    let encounter = scenario.encounter_id.unwrap();
    let encounter = scenario.engine_state.encounter(&encounter).unwrap();
    let order = encounter.initiative_order().iter();
    order.map(|(entity, _)| *entity).collect()
}

fn current(scenario: &Scenario) -> Entity {
    let encounter = scenario.encounter_id.unwrap();
    let encounter = scenario.engine_state.encounter(&encounter).unwrap();
    encounter.current_entity()
}

fn logged(scenario: &Scenario, tag: EventKindTag) -> usize {
    let events = scenario.engine_state.event_log.events.iter();
    events
        .filter(|event| EventKindTag::from(&event.kind) == tag)
        .count()
}

// -- What splits it --

#[rstest]
// Immune to both, and split by a scratch of either
#[case(1, DamageType::Slashing, Some(26))]
#[case(1, DamageType::Lightning, Some(26))]
// "It becomes Bloodied": half of 52 or less
#[case(25, DamageType::Force, None)]
#[case(26, DamageType::Force, Some(13))]
#[case(42, DamageType::Force, Some(5))]
// "10+ Hit Points"
#[case(43, DamageType::Force, None)]
// Its resistance counts: 50 Acid damage is 25
#[case(50, DamageType::Acid, None)]
fn cut_or_bloodied_it_splits(
    #[case] amount: u32,
    #[case] damage_type: DamageType,
    #[case] each: Option<u32>,
) {
    let mut scenario = field();
    deal(&mut scenario, amount, damage_type);
    let halves: Vec<_> = pieces(&scenario)
        .concat()
        .iter()
        .map(|piece| hit_points(&scenario, *piece))
        .collect();
    let expected = each.map_or(vec![], |each| vec![(each, each); 2]);
    assert_eq!(halves, expected);
}

#[test]
fn bloodied_already_it_splits_no_more_for_being_hurt() {
    let mut scenario = field();
    // Hurt past half with no Reaction to split with
    scenario
        .probe("jelly")
        .apply_effect("effect.condition.incapacitated");
    deal(&mut scenario, 30, DamageType::Force);
    let jelly = scenario.entity("jelly");
    systems::effects::remove_effects_by_id(
        &mut scenario.engine_state,
        jelly,
        &EffectId::from("effect.condition.incapacitated"),
    );
    deal(&mut scenario, 2, DamageType::Force);
    assert!(pieces(&scenario).is_empty());
    deal(&mut scenario, 1, DamageType::Slashing);
    assert_eq!(pieces(&scenario).len(), 1);
}

#[test]
fn hit_points_lost_to_no_damage_bloody_it_too() {
    let mut scenario = field();
    let jelly = scenario.entity("jelly");
    systems::health::lose_hit_points(&mut scenario.engine_state, jelly, 26);
    scenario.update(0.0);
    assert_eq!(pieces(&scenario).len(), 1);
}

#[test]
fn it_takes_a_reaction() {
    let mut scenario = field();
    let jelly = scenario.entity("jelly");
    scenario
        .probe("jelly")
        .apply_effect("effect.condition.incapacitated");
    deal(&mut scenario, 1, DamageType::Slashing);
    assert!(pieces(&scenario).is_empty());

    systems::effects::remove_effects_by_id(
        &mut scenario.engine_state,
        jelly,
        &EffectId::from("effect.condition.incapacitated"),
    );
    scenario
        .probe("jelly")
        .assert_resource("resource.reaction", Operator::Equal(1));
    let reaction =
        ResourceAmountMap::from_iter([("resource.reaction".into(), ResourceAmount::Flat(1))]);
    systems::resources::spend(&mut scenario.engine_state.world, jelly, &reaction).unwrap();
    deal(&mut scenario, 1, DamageType::Slashing);
    assert!(pieces(&scenario).is_empty());
}

// -- The pieces --

#[test]
fn each_piece_splits_in_its_turn_until_it_is_small() {
    let mut scenario = field();
    deal(&mut scenario, 1, DamageType::Slashing);
    let [first, second] = pieces(&scenario)[0];
    for piece in [first, second] {
        assert_eq!(size(&scenario, piece), CreatureSize::Medium);
    }
    // At once: a new creature has its own Reaction
    scenario.add_handle("first".to_string(), first);
    scenario.probe("first").damage(1, DamageType::Slashing);
    scenario.update(0.0);
    let [third, fourth] = pieces(&scenario)[1];
    for piece in [third, fourth] {
        assert_eq!(size(&scenario, piece), CreatureSize::Small);
        assert_eq!(hit_points(&scenario, piece), (13, 13));
    }
    scenario.add_handle("third".to_string(), third);
    scenario.probe("third").damage(1, DamageType::Slashing);
    scenario.update(0.0);
    assert_eq!(pieces(&scenario).len(), 2);
    assert_eq!(hit_points(&scenario, second), (26, 26));
}

#[test]
fn one_piece_stands_in_its_place_and_both_take_its_turn_in_the_order() {
    let mut scenario = in_a_fight();
    let [fighter, goblin] = ["fighter", "goblin"].map(|handle| scenario.entity(handle));
    let spot = scenario.position("jelly");
    deal(&mut scenario, 1, DamageType::Slashing);
    let [first, second] = pieces(&scenario)[0];
    assert_eq!(
        order_of_turns(&scenario),
        vec![fighter, first, second, goblin]
    );

    let world = &scenario.engine_state.world;
    let at = |entity| systems::geometry::get_foot_position(world, entity).unwrap();
    assert!((at(first) - spot).norm() < 0.05);
    let apart = (at(second) - spot).norm();
    assert!((1.5..3.5).contains(&apart), "{apart}");
    assert!((at(second) - at(fighter)).norm() > 1.0);
    for piece in [first, second] {
        assert_eq!(systems::control::owner(world, piece), player());
        assert_eq!(
            systems::factions::mutual_attitude(world, piece, goblin),
            Attitude::Friendly
        );
        assert_eq!(
            systems::factions::mutual_attitude(world, piece, fighter),
            Attitude::Hostile
        );
    }
}

#[test]
fn split_on_its_own_turn_its_pieces_go_on_with_it() {
    let mut scenario = in_a_fight();
    scenario.probe("fighter").end_turn();
    deal(&mut scenario, 1, DamageType::Slashing);
    let [first, second] = pieces(&scenario)[0];
    for piece in [first, second] {
        assert_eq!(current(&scenario), piece);
        systems::combat::end_turn(&mut scenario.engine_state, piece).unwrap();
    }
    assert_eq!(current(&scenario), scenario.entity("goblin"));
}

#[test]
fn what_it_carried_goes_to_the_first_piece() {
    let mut scenario = field();
    scenario.probe("jelly").give_item("item.dagger");
    let jelly = scenario.entity("jelly");
    let coins = MonetaryValue::from_str("7 GP").unwrap();
    systems::inventory::add_money(&mut scenario.engine_state.world, jelly, coins.clone());
    deal(&mut scenario, 1, DamageType::Slashing);
    let [first, second] = pieces(&scenario)[0];
    let world = &scenario.engine_state.world;
    let dagger = "item.dagger".into();
    for (piece, daggers) in [(first, 1), (second, 0)] {
        assert_eq!(
            systems::inventory::item_count(world, piece, &dagger),
            daggers
        );
    }
    assert_eq!(world.get::<&Inventory>(first).unwrap().money(), &coins);
    assert!(world.get::<&Inventory>(second).unwrap().money() != &coins);
}

#[test]
fn with_no_place_for_a_second_piece_it_stays_whole() {
    let mut scenario = field();
    for handle in ["fighter", "goblin"] {
        scenario.probe(handle).teleport([18.0, 0.0, 0.0]);
    }
    scenario.engine_state.geometry.trimesh = box_around([2.5, 0.0], 1.0);
    deal(&mut scenario, 1, DamageType::Slashing);
    assert!(pieces(&scenario).is_empty());
    scenario
        .probe("jelly")
        .assert_resource("resource.reaction", Operator::Equal(1));
    let creatures = scenario
        .engine_state
        .world
        .query::<&CreatureSize>()
        .iter()
        .count();
    assert_eq!(creatures, 3);
}

/// A floor with four walls around a point, each so far from it
fn box_around([x, z]: [f32; 2], far: f32) -> TriMesh {
    let mut points: Vec<[f32; 3]> = Vec::new();
    let mut sheet = |corners: [[f32; 3]; 4]| points.extend(corners);
    let floor = 20.0;
    sheet([
        [-floor, 0.0, -floor],
        [-floor, 0.0, floor],
        [floor, 0.0, -floor],
        [floor, 0.0, floor],
    ]);
    let (left, right, near, back) = (x - far, x + far, z - far, z + far);
    for [(ax, az), (bx, bz)] in [
        [(left, near), (left, back)],
        [(right, near), (right, back)],
        [(left, near), (right, near)],
        [(left, back), (right, back)],
    ] {
        sheet([[ax, 0.0, az], [ax, 4.0, az], [bx, 0.0, bz], [bx, 4.0, bz]]);
    }
    let triangles = (0..points.len() as u32)
        .step_by(4)
        .flat_map(|i| [[i, i + 1, i + 2], [i + 1, i + 3, i + 2]]);
    TriMesh::new(
        points.iter().copied().map(Point3::from).collect(),
        triangles.collect(),
    )
    .unwrap()
}

// -- What it is not --

#[test]
fn nobody_has_defeated_it_and_its_experience_is_paid_once() {
    let mut scenario = in_a_fight();
    let jelly = scenario.entity("jelly");
    deal(&mut scenario, 1, DamageType::Slashing);
    assert!(!scenario.engine_state.world.contains(jelly));
    assert_eq!(logged(&scenario, EventKindTag::LifeStateChanged), 0);
    assert_eq!(logged(&scenario, EventKindTag::ExperienceGained), 0);

    let [first, second] = pieces(&scenario)[0];
    let hero = scenario.entity("fighter");
    let before = systems::experience::experience(&scenario.engine_state.world, hero);
    for piece in [first, second] {
        let worth = systems::experience::worth(&scenario.engine_state.world, piece);
        assert_eq!(worth, 225);
        systems::health::lose_hit_points(&mut scenario.engine_state, piece, 26);
    }
    let after = systems::experience::experience(&scenario.engine_state.world, hero);
    assert_eq!(after - before, 450);
}

#[test]
fn the_blow_is_played_out_before_it_splits() {
    let mut scenario = in_a_fight();
    let melee = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
    scenario
        .probe("fighter")
        .d20_force_outcome(melee, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("jelly")
        .perform();
    scenario.update(0.0);
    let [first, second] = pieces(&scenario)[0];
    // The Greatsword's Slashing damage cut it, and hurt it not at all
    assert_eq!(hit_points(&scenario, first), (26, 26));
    assert_eq!(hit_points(&scenario, second), (26, 26));
    assert_eq!(logged(&scenario, EventKindTag::CreatureSplit), 1);
}

#[test]
fn a_dying_jelly_and_another_creature_do_not_split() {
    let mut scenario = field();
    // Cut, and dead before the blow is over
    scenario.probe("jelly").damage(1, DamageType::Slashing);
    scenario.probe("jelly").damage(60, DamageType::Force);
    scenario.probe("goblin").damage(1, DamageType::Slashing);
    scenario.update(0.0);
    assert!(pieces(&scenario).is_empty());
}

#[test]
fn a_cut_jelly_is_still_to_split_after_a_save() {
    let mut scenario = field();
    scenario.probe("jelly").damage(1, DamageType::Slashing);
    scenario.save().unwrap();
    scenario.load(true).unwrap();
    scenario.update(0.0);
    assert_eq!(pieces(&scenario).len(), 1);
}
