//! Tool proficiency and equipment packs (SRD 5.2.1, Equipment): a background
//! grants its tool, the Soldier chooses one kind of Gaming Set, and a pack is
//! carried as what it holds (nat20-table's Things design, rules P1 and U1).

use std::collections::HashMap;

use nat20_core::{
    components::{
        id::{BackgroundId, ItemId},
        items::{inventory::Inventory, inventory::ItemInstance},
        level_up::{ChoiceItem, LevelUpPrompt},
    },
    entities::{common::EntityTemplate, creature::Character},
    registry::registry::ItemsRegistry,
    systems,
    test_utils::fixtures,
};

fn item(id: &str) -> ItemId {
    ItemId::new("nat20_core", &format!("item.{id}"))
}

fn counts(
    engine_state: &nat20_core::engine::engine_state::EngineState,
    entity: hecs::Entity,
) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for id in engine_state
        .world
        .get::<&Inventory>(entity)
        .unwrap()
        .items()
    {
        *counts.entry(id.to_string()).or_default() += 1;
    }
    counts
}

#[test]
fn a_criminal_is_proficient_with_thieves_tools() {
    let mut engine_state = fixtures::engine::engine_state();
    let character =
        nat20_core::entities::common::spawn_bundle(&mut engine_state, Character::default(), None);

    systems::backgrounds::set_background(
        &mut engine_state,
        character,
        &BackgroundId::new("nat20_core", "background.criminal"),
    );

    assert!(systems::tools::is_proficient(
        &engine_state.world,
        character,
        &item("thieves_tools")
    ));
    assert!(!systems::tools::is_proficient(
        &engine_state.world,
        character,
        &item("disguise_kit")
    ));
}

#[test]
fn a_soldier_chooses_one_kind_of_gaming_set() {
    let mut engine_state = fixtures::engine::engine_state();
    let character =
        nat20_core::entities::common::spawn_bundle(&mut engine_state, Character::default(), None);

    let prompts = systems::backgrounds::set_background(
        &mut engine_state,
        character,
        &BackgroundId::new("nat20_core", "background.soldier"),
    );

    let choice = prompts
        .iter()
        .find_map(|prompt| match prompt {
            LevelUpPrompt::Choice(spec) if spec.id == "choice.tool_proficiency.soldier" => {
                Some(spec)
            }
            _ => None,
        })
        .expect("the Soldier asks for a Gaming Set");
    assert_eq!(choice.picks, 1);
    assert_eq!(choice.options.len(), 4);
    for option in &choice.options {
        let ChoiceItem::ToolProficiency(tool) = option else {
            panic!("{option:?} is no tool");
        };
        assert!(
            matches!(ItemsRegistry::get(tool), Some(ItemInstance::Tool(_))),
            "{tool}"
        );
    }
    // No Gaming Set until it is chosen
    assert!(systems::tools::tool_proficiencies(&engine_state.world, character).is_empty());
}

#[test]
fn the_fighter_fixture_plays_dice() {
    let mut engine_state = fixtures::engine::engine_state();
    let fighter = fixtures::creatures::heroes::fighter(1)
        .spawn(&mut engine_state, None)
        .unwrap();

    assert_eq!(
        systems::tools::tool_proficiencies(&engine_state.world, fighter),
        vec![item("gaming_set_dice")]
    );
    let proficiency =
        systems::tools::tool_proficiency(&engine_state.world, fighter, &item("gaming_set_dice"))
            .unwrap();
    assert_eq!(
        proficiency.source().to_string(),
        "choice.tool_proficiency.soldier"
    );
}

#[test]
fn a_pack_is_carried_as_what_it_holds() {
    let mut engine_state = fixtures::engine::engine_state();
    let character =
        nat20_core::entities::common::spawn_bundle(&mut engine_state, Character::default(), None);

    systems::inventory::add_item(&mut engine_state.world, character, item("explorers_pack"));

    let counts = counts(&engine_state, character);
    let expected: HashMap<String, usize> = [
        ("backpack", 1),
        ("bedroll", 1),
        ("oil", 2),
        ("rations", 10),
        ("rope", 1),
        ("tinderbox", 1),
        ("torch", 10),
        ("waterskin", 1),
    ]
    .into_iter()
    .map(|(id, count)| (item(id).to_string(), count))
    .collect();
    assert_eq!(counts, expected);
}

#[test]
fn every_pack_holds_registered_things_and_no_pack() {
    let _ = fixtures::engine::engine_state();
    let packs: Vec<_> = ItemsRegistry::keys()
        .filter_map(|id| match ItemsRegistry::get(id) {
            Some(ItemInstance::Pack(pack)) => Some(pack),
            _ => None,
        })
        .collect();
    assert_eq!(packs.len(), 7);
    for pack in packs {
        for (count, content) in &pack.contents {
            assert!(*count > 0, "{}", pack.item.id);
            let held = ItemsRegistry::get(content)
                .unwrap_or_else(|| panic!("{} holds {content}, not in the registry", pack.item.id));
            assert!(
                !matches!(held, ItemInstance::Pack(_)),
                "{} holds a pack",
                pack.item.id
            );
        }
    }
}

#[test]
fn an_acolyte_starts_with_the_srd_gear() {
    let mut engine_state = fixtures::engine::engine_state();
    let warlock = fixtures::creatures::heroes::warlock(1)
        .spawn(&mut engine_state, None)
        .unwrap();

    let counts = counts(&engine_state, warlock);
    for (id, count) in [
        ("calligraphers_supplies", 1),
        ("book", 1),
        ("holy_symbol_amulet", 1),
        ("parchment", 10),
    ] {
        assert_eq!(
            counts.get(&item(id).to_string()),
            Some(&count),
            "{id}: {counts:?}"
        );
    }
    assert!(systems::tools::is_proficient(
        &engine_state.world,
        warlock,
        &item("calligraphers_supplies")
    ));
}
