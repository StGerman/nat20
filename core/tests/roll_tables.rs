//! Things an action makes, the table the engine rolls on, and an item's actions that can be
//! taken a number of times (SRD 5.2.1, Magic Items: Robe of Useful Items, Deck of Illusions).

extern crate nat20_core;

use nat20_core::{
    components::{
        actions::{
            action::{ActionPayloadComponent, ActionResultComponent},
            make::{ItemUses, RollTable, TableResult},
        },
        id::{ActionId, EffectId, ItemId},
        items::{equipment::slots::EquipmentSlot, inventory::Inventory, money::MonetaryValue},
        resource::RechargeRule,
    },
    engine::event::EventKind,
    systems::{self, actions::ActionUsabilityError},
    test_utils::scenario::Scenario,
};
use rstest::rstest;

const ROBE: &str = "item.robe_of_useful_items";
const DECK: &str = "item.deck_of_illusions";
const DRAW: &str = "action.item.draw_from_deck_of_illusions";
const PATCH: &str = "action.item.detach_patch";
const NAMED: [&str; 6] = [
    "bullseye_lantern",
    "dagger",
    "mirror",
    "pole",
    "rope",
    "sack",
];

fn hero() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
}

fn robed() -> Scenario {
    let mut scenario = hero();
    scenario.probe("hero").equip(ROBE);
    scenario
}

fn named(item: &str) -> ActionId {
    ActionId::new("nat20_core", &format!("action.item.detach_{item}_patch"))
}

/// The hero takes the action on a turn of its own
fn take(scenario: &mut Scenario, action: impl Into<ActionId>) {
    new_turn(scenario);
    scenario.probe("hero").act(action).perform();
}

fn refuse(scenario: &mut Scenario, action: impl Into<ActionId>) {
    new_turn(scenario);
    scenario.probe("hero").act(action).assert_perform_fails();
}

fn new_turn(scenario: &mut Scenario) {
    let hero = scenario.entity("hero");
    systems::resources::recharge(&mut scenario.engine_state.world, hero, &RechargeRule::Turn);
}

fn count(scenario: &Scenario, item: &str) -> usize {
    systems::inventory::item_count(
        &scenario.engine_state.world,
        scenario.entity("hero"),
        &ItemId::from(item),
    )
}

fn money(scenario: &Scenario) -> MonetaryValue {
    let hero = scenario.entity("hero");
    systems::helpers::get_component::<Inventory>(&scenario.engine_state.world, hero)
        .money()
        .clone()
}

fn left(scenario: &Scenario, item: &str, action: impl Into<ActionId>) -> Option<u32> {
    systems::charges::uses_left(&scenario.engine_state, &ItemId::from(item), &action.into())
}

/// What the action drew, each time it was taken
fn drawn(scenario: &Scenario, action: &str) -> Vec<TableResult> {
    scenario
        .event_filter()
        .actor("hero")
        .action_performed(action)
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::ActionResult { result, .. } => Some(&result.components),
            _ => None,
        })
        .flatten()
        .filter_map(|component| match component {
            ActionResultComponent::Table(result) => result.clone(),
            _ => None,
        })
        .collect()
}

/// How many uses the first one rolled, and on what
fn rolled(scenario: &Scenario) -> Vec<(u32, u32)> {
    let events = &scenario.engine_state.event_log.events;
    events
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::ItemUsesRolled { rolls, uses, .. } => Some((rolls[0].total(), *uses)),
            _ => None,
        })
        .collect()
}

fn table(action: &str) -> RollTable {
    let id = ActionId::from(action);
    let action = systems::actions::get_action(&id).unwrap();
    action
        .kind()
        .phases(None)
        .iter()
        .flat_map(|phase| phase.payload.components())
        .find_map(|component| match component {
            ActionPayloadComponent::Table(table) => Some((**table).clone()),
            _ => None,
        })
        .unwrap()
}

// -- The table --

#[rstest]
#[case(1, "a bag of 100 Gold Pieces")]
#[case(8, "a bag of 100 Gold Pieces")]
#[case(9, "a silver coffer")]
#[case(16, "an iron door")]
#[case(30, "10 gems")]
#[case(31, "a wooden ladder")]
#[case(45, "a Riding Horse")]
#[case(59, "an open pit")]
#[case(60, "4 Potions of Healing")]
#[case(75, "a rowboat")]
#[case(76, "a Spell Scroll")]
#[case(90, "2 Mastiffs")]
#[case(96, "a window")]
#[case(97, "a Portable Ram")]
#[case(100, "a Portable Ram")]
fn a_roll_draws_its_row_of_the_robe(#[case] roll: u32, #[case] name: &str) {
    let table = table(PATCH);
    assert!(table.row(roll).name.starts_with(name));
}

#[test]
fn the_deck_s_table_has_32_creatures_and_the_one_who_draws() {
    let table = table(DRAW);
    assert_eq!(table.rows().len(), 33);
    assert_eq!(table.row(3).name, "Adult Red Dragon");
    assert_eq!(table.row(43).name, "Goblin Warrior");
    assert_eq!(table.row(96).name, "Wyvern");
    assert_eq!(table.row(97).name, "The card drawer");
}

#[rstest]
#[case(r#"{"dice": "1d8", "rows": [{"to": 4, "name": "a"}, {"to": 7, "name": "b"}]}"#)]
#[case(r#"{"dice": "1d8", "rows": [{"to": 5, "name": "a"}, {"to": 5, "name": "b"}, {"to": 8, "name": "c"}]}"#)]
#[case(r#"{"dice": "1d8", "rows": []}"#)]
fn a_table_with_a_gap_is_refused(#[case] json: &str) {
    assert!(serde_json::from_str::<RollTable>(json).is_err());
}

// -- The Robe of Useful Items --

#[test]
fn a_named_patch_comes_off_twice_and_becomes_its_thing() {
    let mut scenario = robed();
    for item in NAMED {
        let id = format!("item.{item}");
        let before = count(&scenario, &id);
        assert_eq!(left(&scenario, ROBE, named(item)), Some(2));
        take(&mut scenario, named(item));
        assert_eq!(count(&scenario, &id), before + 1, "{item}");
        take(&mut scenario, named(item));
        assert_eq!(count(&scenario, &id), before + 2, "{item}");
        assert_eq!(left(&scenario, ROBE, named(item)), Some(0));
        refuse(&mut scenario, named(item));
    }
    assert!(rolled(&scenario).is_empty(), "no dice decide these");
}

#[test]
fn a_robe_in_the_pack_gives_no_patch() {
    let mut scenario = hero();
    scenario.probe("hero").give_item(ROBE);
    refuse(&mut scenario, PATCH);
}

#[test]
fn the_other_patches_are_4d4_and_each_gives_what_its_row_says() {
    let mut scenario = robed();
    let gold = money(&scenario);
    assert_eq!(
        left(&scenario, ROBE, PATCH),
        None,
        "nobody has counted them"
    );
    take(&mut scenario, PATCH);
    let [(roll, uses)] = rolled(&scenario)[..] else {
        panic!("counted once")
    };
    assert_eq!(roll, uses);
    assert!((4..=16).contains(&uses));
    assert_eq!(left(&scenario, ROBE, PATCH), Some(uses - 1));
    for _ in 1..uses {
        take(&mut scenario, PATCH);
    }
    assert_eq!(rolled(&scenario).len(), 1, "counted once");
    refuse(&mut scenario, PATCH);

    let drawn = drawn(&scenario, PATCH);
    assert_eq!(drawn.len() as u32, uses);
    let table = table(PATCH);
    let mut expected = gold;
    let mut items = std::collections::BTreeMap::<ItemId, usize>::new();
    for result in &drawn {
        assert_eq!(&result.row, table.row(result.roll.total()));
        if let Some(money) = &result.row.make.money {
            expected.checked_add_value(money).unwrap();
        }
        for (item, count) in &result.row.make.items {
            *items.entry(item.clone()).or_default() += *count as usize;
        }
    }
    assert_eq!(money(&scenario), expected);
    let hero = scenario.entity("hero");
    for (item, made) in items {
        let has = systems::inventory::item_count(&scenario.engine_state.world, hero, &item);
        assert!(has >= made, "{item}: {has} of {made}");
    }
}

#[test]
fn with_its_last_patch_gone_the_robe_is_an_ordinary_one() {
    let mut scenario = robed();
    // One more in the pack, which is not the one being used up
    scenario.probe("hero").give_item(ROBE);
    for item in NAMED {
        take(&mut scenario, named(item));
        take(&mut scenario, named(item));
    }
    take(&mut scenario, PATCH);
    let uses = rolled(&scenario)[0].1;
    for _ in 2..uses {
        take(&mut scenario, PATCH);
    }
    assert_eq!(count(&scenario, "item.robe"), 0);
    take(&mut scenario, PATCH);
    assert_eq!(count(&scenario, "item.robe"), 1);
    let hero = scenario.entity("hero");
    let loadout = systems::loadout::loadout(&scenario.engine_state.world, hero);
    assert_eq!(loadout.item_in_slot(&EquipmentSlot::Cloak), None);
    assert_eq!(count(&scenario, ROBE), 1);
    // The other one has all its patches
    assert_eq!(left(&scenario, ROBE, named("rope")), Some(2));
    assert_eq!(left(&scenario, ROBE, PATCH), None);
}

// -- The Deck of Illusions --

#[test]
fn each_card_thrown_stands_as_its_own_creature() {
    let mut scenario = hero();
    scenario.probe("hero").give_item(DECK);
    let effect = EffectId::from("effect.item.deck_of_illusions");
    let move_it = "action.item.move_deck_of_illusions_image";
    refuse(&mut scenario, move_it);

    take(&mut scenario, DRAW);
    let [(roll, uses)] = rolled(&scenario)[..] else {
        panic!("counted once")
    };
    assert_eq!(uses, 35 - roll, "34 cards less 1d20 - 1");
    assert_eq!(left(&scenario, DECK, DRAW), Some(uses - 1));
    let card = &drawn(&scenario, DRAW)[0];
    assert_eq!(&card.row, table(DRAW).row(card.roll.total()));
    scenario.probe("hero").assert_effect(effect.clone());
    take(&mut scenario, move_it);

    take(&mut scenario, DRAW);
    let hero = scenario.entity("hero");
    let standing: Vec<_> = systems::effects::effects(&scenario.engine_state.world, hero)
        .values()
        .filter(|instance| instance.effect_id == effect)
        .map(|instance| instance.instance_id)
        .collect();
    assert_eq!(standing.len(), 2);
    // The first card is picked up; the second one's image is still there to move
    systems::effects::remove_effect(&mut scenario.engine_state, hero, &standing[0]);
    scenario.probe("hero").assert_effect(effect.clone());
    new_turn(&mut scenario);
    take(&mut scenario, move_it);

    for _ in 2..uses {
        take(&mut scenario, DRAW);
    }
    assert_eq!(left(&scenario, DECK, DRAW), Some(0));
    new_turn(&mut scenario);
    let kind = ActionUsabilityError::NotEnoughCharges {
        item: ItemId::from(DECK),
        left: 0,
    };
    assert_eq!(usable(&scenario, DRAW), Err(kind));
}

fn usable(scenario: &Scenario, action: &str) -> Result<(), ActionUsabilityError> {
    let hero = scenario.entity("hero");
    let action = ActionId::from(action);
    let (context, cost) =
        systems::actions::all_actions(&scenario.engine_state, hero)[&action][0].clone();
    systems::actions::action_usable(
        &scenario.engine_state,
        hero,
        &action,
        None,
        &context,
        &cost,
        &[],
    )
}

// -- The count --

#[test]
fn what_is_left_survives_a_save_and_goes_with_the_thing() {
    let mut scenario = robed();
    take(&mut scenario, named("rope"));
    take(&mut scenario, PATCH);
    let (rope, other) = (
        left(&scenario, ROBE, named("rope")),
        left(&scenario, ROBE, PATCH),
    );
    assert_eq!(rope, Some(1));
    scenario.probe("hero").unequip(&EquipmentSlot::Cloak);
    scenario.save().unwrap();
    scenario.load(true).unwrap();
    assert_eq!(left(&scenario, ROBE, named("rope")), rope);
    assert_eq!(left(&scenario, ROBE, PATCH), other);
}

#[test]
fn dice_add_to_a_count_or_take_from_it() {
    let uses: ItemUses = serde_json::from_str(r#"{"count": 35, "minus": "1d20"}"#).unwrap();
    assert_eq!(uses.fixed(), None);
    for _ in 0..50 {
        let (uses, rolls) = uses.roll();
        assert_eq!(uses, 35 - rolls[0].total());
    }
    let uses: ItemUses = serde_json::from_str(r#"{"count": 2}"#).unwrap();
    assert_eq!(uses.fixed(), Some(2));
}
