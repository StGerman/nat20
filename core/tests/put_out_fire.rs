//! SRD 5.2.1, Rules Glossary, Burning: "The fire also goes out if it is doused, submerged,
//! or suffocated." A creature that carries a Waterskin, a Bucket or a Blanket does it as an
//! action, on itself or on a creature within 5 feet (nat20-table's design
//! what-never-worked, rule F5)

use nat20_core::{
    components::id::ItemId,
    systems,
    test_utils::scenario::{Operator, Scenario},
};

const PUT_OUT: &str = "action.item.put_out_fire";
const BURNING: &str = "effect.burning";
const PRONE: &str = "effect.condition.prone";

/// A cleric that carries `item` and nothing else to put fire out with, and a burning
/// fighter `meters` away
fn cleric_and_burning_fighter(item: &str, meters: f32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([meters, 0.0, 0.0], true)
        .spawn();
    for handle in ["cleric", "fighter"] {
        let entity = scenario.entity(handle);
        for carried in ["item.waterskin", "item.bucket", "item.blanket"] {
            while systems::inventory::use_up_item(
                &mut scenario.engine_state.world,
                entity,
                &ItemId::from(carried),
            ) {}
        }
    }
    scenario.probe("cleric").give_item(item);
    scenario.probe("fighter").apply_effect(BURNING);
    scenario
}

#[test]
fn each_of_the_three_puts_out_the_fire_on_another_and_nobody_falls() {
    for item in ["item.waterskin", "item.bucket", "item.blanket"] {
        let mut scenario = cleric_and_burning_fighter(item, 1.5);
        scenario
            .act("cleric", PUT_OUT)
            .target_entity("fighter")
            .perform();
        scenario.update(2.0);

        scenario
            .probe("fighter")
            .assert_no_effect(BURNING)
            .assert_no_effect(PRONE);
        scenario
            .probe("cleric")
            .assert_no_effect(PRONE)
            .assert_resource("resource.action", Operator::Equal(0));
        // Nothing is used up
        assert_eq!(
            systems::inventory::item_count(
                &scenario.engine_state.world,
                scenario.entity("cleric"),
                &ItemId::from(item)
            ),
            1,
            "{item}"
        );
    }
}

#[test]
fn a_burning_creature_puts_out_the_fire_on_itself_and_stays_on_its_feet() {
    let mut scenario = cleric_and_burning_fighter("item.blanket", 1.5);
    scenario.probe("cleric").apply_effect(BURNING);
    scenario
        .act("cleric", PUT_OUT)
        .target_entity("cleric")
        .perform();
    scenario.update(2.0);
    scenario
        .probe("cleric")
        .assert_no_effect(BURNING)
        .assert_no_effect(PRONE);
    scenario.probe("fighter").assert_effect(BURNING);
}

#[test]
fn it_needs_the_thing_a_burning_target_and_5_feet() {
    let mut scenario = cleric_and_burning_fighter("item.waterskin", 6.0);
    let far = scenario.target("fighter");
    let unburnt = scenario.target("cleric");
    let cleric = scenario.probe("cleric");
    assert!(cleric.usable_on(PUT_OUT, far).is_err(), "out of reach");
    assert!(cleric.usable_on(PUT_OUT, unburnt).is_err(), "not burning");
    scenario.probe("fighter").assert_no_action(PUT_OUT);
}
