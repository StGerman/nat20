//! The Philter of Love (SRD 5.2.1, Magic Items): "The next time you see a
//! creature within 10 minutes after drinking this philter, you are charmed by
//! that creature and have the Charmed condition for 1 hour." The drinker names
//! that creature as the target; the engine records the Charmed condition with
//! it as the charmer, so the drinker cannot attack it.

extern crate nat20_core;

use nat20_core::{
    components::{
        actions::{action::ActionContext, targeting::TargetInstance},
        id::{ActionId, EntityIdentifier, ItemId},
        items::equipment::slots::EquipmentSlot,
        time::TimeMode,
    },
    systems,
    test_utils::scenario::Scenario,
};

const CHARMED: &str = "effect.condition.charmed";
const MELEE: &str = "action.melee_attack";
const PHILTER: &str = "item.philter_of_love";

/// A Fighter carrying the philter, a goblin 1 m east and another 1 m west
fn camp() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    for (handle, x) in [("first", 1.0), ("other", -1.0)] {
        scenario
            .spawn_monster(handle, "monster.goblin_warrior")
            .position([x, 0.0, 0.0], false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    scenario.probe("fighter").give_item(PHILTER);
    scenario
}

fn can_attack(scenario: &Scenario, target: &str) -> bool {
    let engine_state = &scenario.engine_state;
    let fighter = scenario.entity("fighter");
    let action = ActionId::from(MELEE);
    let (context, cost) = systems::actions::all_actions(engine_state, fighter)[&action]
        .iter()
        .find(|(context, _)| context == &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand))
        .cloned()
        .unwrap();
    let target = TargetInstance::entity(EntityIdentifier::from_world(
        &engine_state.world,
        scenario.entity(target),
    ));
    systems::actions::action_usable_on_targets(
        engine_state,
        fighter,
        &action,
        None,
        &context,
        &cost,
        &[target],
        &[],
    )
    .is_ok()
}

#[test]
fn the_drinker_is_charmed_by_the_creature_it_names_for_an_hour() {
    let mut scenario = camp();
    assert!(can_attack(&scenario, "first"));
    scenario
        .probe("fighter")
        .act("action.item.drink_philter_of_love")
        .target_entity("first")
        .perform();
    scenario.update(5.0);

    scenario.probe("fighter").assert_effect(CHARMED);
    assert!(!scenario.probe("first").has_effect(CHARMED));
    // Charmed by the first goblin, not by the other
    assert!(!can_attack(&scenario, "first"));
    assert!(can_attack(&scenario, "other"));
    assert_eq!(
        systems::inventory::item_count(
            &scenario.engine_state.world,
            scenario.entity("fighter"),
            &ItemId::from(PHILTER),
        ),
        0
    );
    assert_eq!(
        scenario.probe("fighter").effect_remaining_turns(CHARMED),
        Some(600)
    );
}
