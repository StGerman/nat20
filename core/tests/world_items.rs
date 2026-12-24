use std::{collections::HashSet, str::FromStr};

use nat20_core::{
    components::{
        actions::targeting::{EntityFilter, TargetFilter, TargetInstance, TargetingError},
        health::life_state::LifeState,
        id::ActionId,
        items::{
            equipment::slots::EquipmentSlot,
            inventory::{InventoryItemIdentifier, ItemIdFilter},
        },
    },
    engine::action_prompt::ActionData,
    parry3d::na::Point3,
    persistence::{
        engine::{SaveFileSource, SaveFileTarget},
        registry::LoadPolicy,
    },
    systems::{self, actions::ActionUsabilityError, inventory::ItemLocation},
    test_utils::scenario::{Operator, Scenario},
};
use rstest::{fixture, rstest};

#[fixture]
fn scenario() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", "hero.wizard")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    // The wizard's bag is emptied of the Sage's gear, and the quarterstaff is put
    // away without ending up in it
    let hero = scenario.entity("hero");
    while !systems::inventory::remove_item(
        &mut scenario.engine_state.world,
        hero,
        InventoryItemIdentifier::Index(0),
    )
    .is_empty()
    {}
    scenario
        .probe("hero")
        .unequip(&EquipmentSlot::MeleeMainHand)
        .assert_inventory(&[]);
    scenario
}

fn dagger() -> ItemLocation {
    ItemLocation::Inventory(InventoryItemIdentifier::Id {
        id: "item.dagger".into(),
        filter: ItemIdFilter::First,
    })
}

#[rstest]
fn drop_from_inventory(mut scenario: Scenario) {
    scenario
        .probe("hero")
        .give_item("item.dagger")
        .drop_item(dagger(), "dagger")
        .assert_inventory(&[]);

    scenario.assert_world_item("dagger", Some("item.dagger"));
    let distance = (scenario.position("dagger") - scenario.probe("hero").position()).norm();
    assert!(distance < 0.01, "Dropped {distance} m away from the hero");
}

#[rstest]
fn drop_from_slot(mut scenario: Scenario) {
    scenario
        .probe("hero")
        .give_item("item.quarterstaff")
        .equip_from_inventory(InventoryItemIdentifier::Index(0))
        .assert_inventory(&[])
        .drop_item(
            ItemLocation::Equipped(EquipmentSlot::MeleeMainHand),
            "weapon",
        )
        .assert_equipped(&EquipmentSlot::MeleeMainHand, None)
        .assert_inventory(&[]);

    scenario.assert_world_item("weapon", Some("item.quarterstaff"));
}

#[rstest]
fn drop_nothing(mut scenario: Scenario) {
    let mut hero = scenario.probe("hero");
    assert!(hero.try_drop_item(dagger()).is_err());
    assert!(
        hero.try_drop_item(ItemLocation::Equipped(EquipmentSlot::MeleeMainHand))
            .is_err()
    );
    scenario.assert_world_items(&[]);
}

#[rstest]
fn pick_up(mut scenario: Scenario) {
    scenario
        .probe("hero")
        .give_item("item.dagger")
        .drop_item(dagger(), "dagger")
        .act("action.pick_up")
        .target_entity("dagger")
        .perform();

    scenario
        .probe("hero")
        .assert_inventory(&["item.dagger"])
        .assert_resource("resource.object_interaction", Operator::Equal(0))
        .assert_resource("resource.action", Operator::Equal(1));
    scenario
        .assert_world_item("dagger", None)
        .assert_world_items(&[]);
    scenario
        .event_filter()
        .item_picked_up("hero", "item.dagger")
        .assert_event_count(1);
}

#[rstest]
fn one_pick_up_per_turn(mut scenario: Scenario) {
    scenario
        .probe("hero")
        .give_item("item.dagger")
        .give_item("item.dagger")
        .drop_item(dagger(), "first")
        .drop_item(dagger(), "second")
        .act("action.pick_up")
        .target_entity("first")
        .perform();

    let second = scenario.target("second");
    let result = scenario
        .probe("hero")
        .usable_on("action.pick_up", second.clone());
    assert!(
        matches!(result, Err(ActionUsabilityError::NotEnoughResources(_))),
        "Expected NotEnoughResources, got {result:?}"
    );

    scenario.probe("hero").end_turn();
    scenario
        .probe("hero")
        .usable_on("action.pick_up", second)
        .expect("A new turn brings a new object interaction");
}

#[rstest]
fn pick_up_out_of_reach(mut scenario: Scenario) {
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .position([5.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .probe("hero")
        .give_item("item.dagger")
        .drop_item(dagger(), "dagger");

    let dagger = scenario.target("dagger");
    let result = scenario.probe("wizard").usable_on("action.pick_up", dagger);
    assert!(
        matches!(
            result,
            Err(ActionUsabilityError::TargetingError(
                TargetingError::OutOfRange { .. }
            ))
        ),
        "Expected OutOfRange, got {result:?}"
    );
}

#[rstest]
fn pick_up_only_targets_items(mut scenario: Scenario) {
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], true)
        .spawn();
    let goblin = TargetInstance::entity(scenario.entity_identifier("goblin"));

    let result = scenario.probe("hero").usable_on("action.pick_up", goblin);
    assert_invalid_target(result, EntityFilter::WorldItems);
}

#[rstest]
fn creature_actions_dont_target_items(mut scenario: Scenario) {
    scenario
        .probe("hero")
        .give_item("item.dagger")
        .drop_item(dagger(), "dagger");

    let dagger = scenario.target("dagger");
    let result = scenario
        .probe("hero")
        .usable_on("action.unarmed_attack", dagger);

    assert_invalid_target(
        result,
        EntityFilter::NotLifeStates(HashSet::from([LifeState::Dead])),
    );
}

#[track_caller]
fn assert_invalid_target(result: Result<(), ActionUsabilityError>, filter: EntityFilter) {
    match result {
        Err(ActionUsabilityError::TargetingError(TargetingError::InvalidTarget {
            violated_filters,
            ..
        })) => assert!(
            violated_filters.contains(&TargetFilter::Entity(filter.clone())),
            "Expected {filter:?} to be violated, got {violated_filters:?}"
        ),
        other => panic!("Expected InvalidTarget, got {other:?}"),
    }
}

// TODO: Consider if this test is relevant? Right now RaycastFilter::All also hits items
/// Only the cursor can hit an item, so nothing (line of sight, projectiles) is
/// ever blocked by one
// #[rstest]
// fn only_the_cursor_hits_items(mut scenario: Scenario) {
//     scenario
//         .probe("hero")
//         .give_item("item.dagger")
//         .drop_item(dagger(), "dagger")
//         // Out of the way of the ray
//         .teleport([3.0, 0.0, 0.0]);

//     let position = scenario.position("dagger");
//     let ray = RaycastMode::Ray(Ray::new(
//         Point3::new(position.x, position.y + 0.5, position.z),
//         Vector3::new(0.0, -1.0, 0.0),
//     ));
//     let closest_hit = |filter| {
//         systems::geometry::raycast(
//             &scenario.engine_state.world,
//             &scenario.engine_state.geometry,
//             &ray,
//             &filter,
//         )
//         .and_then(|result| result.closest().map(|hit| hit.kind.clone()))
//     };

//     assert_eq!(
//         closest_hit(RaycastFilter::All),
//         Some(RaycastHitKind::Entity {
//             entity: scenario.entity("dagger"),
//             kind: EntityKind::WorldItem
//         })
//     );
//     assert_eq!(closest_hit(RaycastFilter::All), Some(RaycastHitKind::World));
// }

#[rstest]
fn world_item_survives_save(mut scenario: Scenario) {
    scenario
        .probe("hero")
        .give_item("item.dagger")
        .drop_item(dagger(), "dagger");

    let save = scenario.save_to_target(SaveFileTarget::Struct).unwrap();
    let SaveFileSource::Struct(save) = save else {
        panic!("Expected an in-memory save");
    };
    let save = serde_json::to_string(&save).unwrap();
    scenario
        .load_from_source(SaveFileSource::String(save), LoadPolicy::Strict, true)
        .unwrap();

    scenario
        .assert_world_item("dagger", Some("item.dagger"))
        .assert_world_items(&["item.dagger"]);
    scenario
        .probe("hero")
        .act("action.pick_up")
        .target_entity("dagger")
        .perform();
    scenario.probe("hero").assert_inventory(&["item.dagger"]);
    scenario.assert_world_items(&[]);
}

/// SRD 5.2.1 Rope (1 GP, 5 lb.), as it lies coiled where a scene puts it: dropped, then picked
/// up again by whoever reaches it first.
#[rstest]
fn rope_is_dropped_and_picked_up(mut scenario: Scenario) {
    let rope = ItemLocation::Inventory(InventoryItemIdentifier::Id {
        id: "item.rope".into(),
        filter: ItemIdFilter::First,
    });
    scenario
        .probe("hero")
        .give_item("item.rope")
        .drop_item(rope, "rope")
        .assert_inventory(&[]);
    scenario.assert_world_item("rope", Some("item.rope"));

    scenario
        .probe("hero")
        .act("action.pick_up")
        .target_entity("rope")
        .perform();
    scenario.probe("hero").assert_inventory(&["item.rope"]);
    scenario.assert_world_item("rope", None);
}

/// An item on the ground doesn't occupy a space: Misty Step can land on it, and the warlock,
/// not the item, is teleported.
#[test]
fn misty_step_lands_on_an_item() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("warlock", "hero.warlock")
        .level(4)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    let destination = [4.0, 0.0, 0.0];
    scenario
        .probe("warlock")
        .give_item("item.dagger")
        .teleport(destination)
        .drop_item(dagger(), "dagger")
        .teleport([0.0, 0.0, 0.0]);

    scenario
        .act("warlock", "action.misty_step")
        .context_spell_level(2)
        .target_point(destination)
        .perform();

    scenario.probe("warlock").assert_position(
        destination,
        uom::si::f32::Length::new::<uom::si::length::foot>(0.01),
    );
    let distance = (scenario.position("dagger") - parry3d::na::Point3::from(destination)).norm();
    assert!(distance < 0.01, "The dagger moved {distance} m");
}

/// An attack aimed at a point on a dropped item finds no creature there: it hits nothing,
/// and the item is never treated as one.
#[rstest]
fn an_attack_at_an_item_on_the_ground_finds_no_creature(mut scenario: Scenario) {
    scenario
        .probe("hero")
        .give_item("item.dagger")
        .drop_item(dagger(), "dagger")
        // Out of the dagger's way, still within reach of it
        .teleport([1.0, 0.0, 0.0]);
    let point = scenario.position("dagger");
    scenario
        .probe("hero")
        .act("action.unarmed_attack")
        .target_point([point.x, point.y + 0.05, point.z])
        .perform();
    scenario.assert_world_item("dagger", Some("item.dagger"));
}

/// A goblin stands on the dagger it dropped: a point aimed there holds both. An attack
/// aimed at it is made against the goblin and a pick-up takes the dagger, whichever of the
/// two the world lists first.
#[rstest]
fn an_item_at_a_creature_s_feet_hides_neither(mut scenario: Scenario) {
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .probe("goblin")
        .give_item("item.dagger")
        .drop_item(dagger(), "dagger");
    let point = scenario.position("dagger");
    let point = Point3::new(point.x, point.y + 0.05, point.z);
    assert_eq!(
        systems::geometry::entities_at_point(&scenario.engine_state.world, point).len(),
        2,
        "the point holds the goblin and the dagger"
    );

    let targeted = |scenario: &Scenario, action: &str| {
        let action_id = ActionId::from_str(&format!("nat20_core::{action}")).unwrap();
        let hero = scenario.entity("hero");
        let (context, cost) = systems::actions::all_actions(&scenario.engine_state, hero)
            .remove(&action_id)
            .and_then(|contexts| contexts.into_iter().next())
            .expect("the hero has the action");
        let action_data = ActionData::new(
            scenario.entity_identifier("hero"),
            action_id,
            context,
            cost,
            vec![TargetInstance::Point(point)],
        );
        systems::actions::get_targeted_entities(&scenario.engine_state, &action_data, None)
    };
    assert_eq!(
        targeted(&scenario, "action.unarmed_attack"),
        vec![scenario.entity("goblin")]
    );
    assert_eq!(
        targeted(&scenario, "action.pick_up"),
        vec![scenario.entity("dagger")]
    );

    scenario
        .probe("hero")
        .act("action.pick_up")
        .target_point(point)
        .perform();
    scenario.probe("hero").assert_inventory(&["item.dagger"]);
    scenario.assert_world_items(&[]);
}
