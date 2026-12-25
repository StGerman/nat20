//! The narrated magic items (SRD 5.2.1, Magic Items; nat20-table's Things
//! design, rule N1): using one is one action, with the item or its charge spent,
//! and a narrated result for whoever tells the story. Beside them, the parts of
//! these items core can play: the Decanter's Geyser, Dust of Dryness on an
//! Elemental, the Goggles' Darkvision, the Oil's anointing and the Wand of
//! Magic Detection's Detect Magic.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionResultComponent,
        d20::{D20CheckKind, D20CheckOutcome},
        id::ItemId,
        saving_throw::SavingThrowKind,
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::Scenario,
};

const STRENGTH_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Strength));

/// A fighter with the items given, and a goblin 6 meters east
fn table(items: &[&str]) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([6.0, 0.0, 0.0], true)
        .spawn();
    for item in items {
        scenario.probe("fighter").give_item(*item);
    }
    let fighter = scenario.entity("fighter");
    systems::attunement::sync_carried(&mut scenario.engine_state, fighter);
    scenario
}

fn narrated(scenario: &Scenario, action: &str) -> bool {
    scenario
        .event_filter()
        .actor("fighter")
        .action_performed(action)
        .filter()
        .iter()
        .any(|event| match &event.kind {
            EventKind::ActionResult { result, .. } => result
                .components
                .iter()
                .any(|component| matches!(component, ActionResultComponent::Narrated(_))),
            _ => false,
        })
}

fn left(scenario: &Scenario, item: &str) -> Option<u32> {
    systems::charges::left(&scenario.engine_state, &ItemId::from(item))
}

fn count(scenario: &Scenario, item: &str) -> usize {
    systems::inventory::item_count(
        &scenario.engine_state.world,
        scenario.entity("fighter"),
        &ItemId::from(item),
    )
}

#[test]
fn a_narrated_item_records_its_use_and_spends_its_charge() {
    const WAND: &str = "item.wand_of_secrets";
    const PULSE: &str = "action.item.wand_of_secrets_pulse";
    let mut scenario = table(&[WAND]);
    assert_eq!(left(&scenario, WAND), Some(3));
    scenario.probe("fighter").act(PULSE).perform();
    assert!(narrated(&scenario, PULSE));
    assert_eq!(left(&scenario, WAND), Some(2));
}

#[test]
fn the_sending_stones_send_once_until_dawn() {
    const STONES: &str = "item.sending_stones";
    const SEND: &str = "action.item.send_through_sending_stones";
    let mut scenario = table(&[STONES]);
    scenario.probe("fighter").act(SEND).perform();
    assert!(narrated(&scenario, SEND));
    scenario.probe("fighter").end_turn();
    scenario.probe("fighter").assert_action_unavailable(SEND);
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    scenario.probe("fighter").assert_action_available(SEND);
}

#[test]
fn a_feather_token_is_used_up() {
    const TOKEN: &str = "item.feather_token_tree";
    const TREE: &str = "action.item.use_feather_token_tree";
    let mut scenario = table(&[TOKEN]);
    assert_eq!(count(&scenario, TOKEN), 1);
    scenario.probe("fighter").act(TREE).perform();
    assert!(narrated(&scenario, TREE));
    assert_eq!(count(&scenario, TOKEN), 0);
}

#[test]
fn the_geyser_knocks_a_creature_prone_on_a_failed_save() {
    const GEYSER: &str = "action.item.decanter_of_endless_water_geyser";
    let mut scenario = table(&["item.decanter_of_endless_water"]);
    scenario
        .probe("goblin")
        .d20_force_outcome(STRENGTH_SAVE, D20CheckOutcome::Failure);
    let before = scenario.probe("goblin").hp();
    scenario
        .probe("fighter")
        .act(GEYSER)
        .target_entity("goblin")
        .perform();
    scenario.update(5.0);
    assert!(scenario.probe("goblin").hp() < before);
    scenario
        .probe("goblin")
        .assert_effect("effect.condition.prone");
}

#[test]
fn dust_of_dryness_withers_only_an_elemental() {
    let mut scenario = table(&["item.dust_of_dryness"]);
    scenario.probe("goblin").teleport([1.0, 0.0, 0.0]);
    let goblin = scenario.target("goblin");
    assert!(
        scenario
            .probe("fighter")
            .usable_on("action.item.dust_of_dryness_on_an_elemental", goblin)
            .is_err()
    );
}

#[test]
fn goggles_of_night_give_darkvision_while_worn() {
    const GOGGLES: &str = "item.goggles_of_night";
    let mut scenario = table(&[]);
    let fighter = scenario.entity("fighter");
    let before = systems::vision::darkvision_feet(&scenario.engine_state, fighter);
    scenario.probe("fighter").give_item(GOGGLES).equip(GOGGLES);
    assert_eq!(
        systems::vision::darkvision_feet(&scenario.engine_state, fighter),
        before.max(60)
    );
}

#[test]
fn the_oil_of_slipperiness_coats_a_creature_and_is_used_up() {
    const OIL: &str = "item.oil_of_slipperiness";
    let mut scenario = table(&[OIL]);
    scenario
        .probe("fighter")
        .act("action.item.anoint_with_oil_of_slipperiness")
        .target_entity("fighter")
        .perform();
    scenario
        .probe("fighter")
        .assert_effect("effect.item.oil_of_slipperiness");
    assert_eq!(count(&scenario, OIL), 0);
}

#[test]
fn the_wand_of_magic_detection_casts_detect_magic() {
    const WAND: &str = "item.wand_of_magic_detection";
    let scenario = table(&[WAND]);
    let detect_magic = nat20_core::registry::registry::SpellsRegistry::get(
        &nat20_core::components::id::SpellId::from("spell.detect_magic"),
    )
    .unwrap()
    .action()
    .id()
    .clone();
    let actions = systems::actions::all_actions(&scenario.engine_state, scenario.entity("fighter"));
    let from_wand = actions.get(&detect_magic).is_some_and(|casts| {
        casts.iter().any(|(context, _)| {
            context
                .spell
                .as_ref()
                .and_then(|spell| systems::item_spells::item_of(&spell.source))
                == Some(&ItemId::from(WAND))
        })
    });
    assert!(from_wand, "the fighter casts Detect Magic from the wand");
    assert_eq!(left(&scenario, WAND), Some(3));
}
