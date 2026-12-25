//! The Pearl of Power (SRD 5.2.1, Magic Items): while it is on your person, a
//! Magic action regains one expended spell slot of level 3 or lower, once until
//! the next dawn. Attunement by a spellcaster; core gives back the highest such
//! slot.

extern crate nat20_core;

use nat20_core::{
    components::{
        id::{ItemId, ResourceId},
        resource::{ResourceAmount, ResourceMap},
    },
    systems,
    test_utils::scenario::Scenario,
};

const PEARL: &str = "item.pearl_of_power";
const USE: &str = "action.item.pearl_of_power";
const SLOT: &str = "resource.spell_slot";

/// A level 5 Wizard (slots 4, 3 and 2 of levels 1 to 3) carrying the pearl,
/// attuned to it or not
fn wizard(attuned: bool) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(5)
        .spawn();
    scenario.probe("wizard").give_item(PEARL);
    let wizard = scenario.entity("wizard");
    systems::attunement::sync_carried(&mut scenario.engine_state, wizard);
    if attuned {
        systems::attunement::attune(&mut scenario.engine_state, wizard, &ItemId::from(PEARL))
            .unwrap();
    }
    scenario
}

fn slots(scenario: &mut Scenario, level: u8) -> u8 {
    let wizard = scenario.entity("wizard");
    let resources =
        systems::helpers::get_component::<ResourceMap>(&scenario.engine_state.world, wizard);
    resources
        .get(&ResourceId::from(SLOT))
        .unwrap()
        .current_uses()
        .into_iter()
        .find_map(|amount| match amount {
            ResourceAmount::Tiered { tier, amount } if tier == level => Some(amount),
            _ => None,
        })
        .unwrap()
}

fn spend(scenario: &mut Scenario, level: u8) {
    let wizard = scenario.entity("wizard");
    systems::helpers::get_component_mut::<ResourceMap>(&mut scenario.engine_state.world, wizard)
        .spend(
            &ResourceId::from(SLOT),
            &ResourceAmount::Tiered {
                tier: level,
                amount: 1,
            },
        )
        .unwrap();
}

#[test]
fn the_pearl_gives_back_the_highest_spent_slot_once_a_day() {
    let mut scenario = wizard(true);
    // Nothing spent: nothing to regain
    scenario.probe("wizard").assert_action_unavailable(USE);

    spend(&mut scenario, 1);
    spend(&mut scenario, 3);
    assert_eq!((slots(&mut scenario, 1), slots(&mut scenario, 3)), (3, 1));
    scenario.probe("wizard").act(USE).perform();
    assert_eq!((slots(&mut scenario, 1), slots(&mut scenario, 3)), (3, 2));
    // The pearl stays, its one use is gone until dawn
    assert!(
        systems::inventory::item_count(
            &scenario.engine_state.world,
            scenario.entity("wizard"),
            &ItemId::from(PEARL),
        ) == 1
    );
    scenario.probe("wizard").assert_action_unavailable(USE);

    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    scenario.probe("wizard").end_turn();
    scenario.probe("wizard").act(USE).perform();
    assert_eq!(slots(&mut scenario, 1), 4);
}

#[test]
fn the_pearl_does_nothing_until_attuned_and_only_a_spellcaster_attunes() {
    let mut scenario = wizard(false);
    spend(&mut scenario, 2);
    scenario.probe("wizard").assert_no_action(USE);

    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .spawn();
    scenario.probe("fighter").give_item(PEARL);
    let fighter = scenario.entity("fighter");
    systems::attunement::sync_carried(&mut scenario.engine_state, fighter);
    assert!(
        systems::attunement::attune(&mut scenario.engine_state, fighter, &ItemId::from(PEARL))
            .is_err()
    );
}
