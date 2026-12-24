//! Attunement (SRD 5.2.1, Magic Items, Attunement): `systems::attunement`.

use nat20_core::{
    components::{
        ability::Ability,
        d20::D20CheckKind,
        id::ItemId,
        items::{
            attunement::{AttunementRequirement, Attunements, MAX_ATTUNED_ITEMS},
            equipment::slots::EquipmentSlot,
            inventory::InventoryItemIdentifier,
        },
        saving_throw::SavingThrowKind,
        skill::Skill,
    },
    engine::event::EventKind,
    persistence::{
        engine::{SaveFileSource, SaveFileTarget},
        registry::LoadPolicy,
    },
    systems::{self, attunement::AttunementError, inventory::ItemLocation, time::RestKind},
    test_utils::scenario::Scenario,
};

const CLOAK: &str = "item.cloak_of_protection";
const STONE: &str = "item.stone_of_good_luck";

fn hero(class: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", &format!("hero.{class}"))
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
}

fn item(id: &str) -> ItemId {
    ItemId::from(id)
}

fn from_inventory(id: &str) -> InventoryItemIdentifier {
    InventoryItemIdentifier::Id {
        id: item(id),
        filter: Default::default(),
    }
}

fn dexterity_save(scenario: &Scenario) -> i32 {
    let entity = scenario.entity("hero");
    systems::d20::get(
        &scenario.engine_state.world,
        entity,
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity)),
    )
    .clone()
    .roll_hooks(&scenario.engine_state, entity)
    .total_modifier()
}

fn perception(scenario: &Scenario) -> i32 {
    let entity = scenario.entity("hero");
    systems::d20::get(
        &scenario.engine_state.world,
        entity,
        D20CheckKind::Skill(Skill::Perception),
    )
    .clone()
    .roll_hooks(&scenario.engine_state, entity)
    .total_modifier()
}

fn attune(scenario: &mut Scenario, id: &str) -> Result<(), AttunementError> {
    let entity = scenario.entity("hero");
    systems::attunement::attune(&mut scenario.engine_state, entity, &item(id))
}

fn attuned(scenario: &Scenario) -> Vec<ItemId> {
    systems::attunement::attuned(&scenario.engine_state.world, scenario.entity("hero"))
}

#[test]
fn a_cloak_of_protection_works_only_once_its_wearer_is_attuned() {
    let mut scenario = hero("fighter");
    let (armor_class, save) = (
        scenario.probe("hero").armor_class(),
        dexterity_save(&scenario),
    );

    scenario.probe("hero").give_item(CLOAK);
    scenario
        .probe("hero")
        .equip_from_inventory(from_inventory(CLOAK));
    assert_eq!(scenario.probe("hero").armor_class(), armor_class);
    assert_eq!(dexterity_save(&scenario), save);

    attune(&mut scenario, CLOAK).unwrap();
    assert_eq!(scenario.probe("hero").armor_class(), armor_class + 1);
    assert_eq!(dexterity_save(&scenario), save + 1);

    // Taken off, it gives nothing; worn again, it works, since the bond holds
    scenario
        .probe("hero")
        .unequip_to_inventory(&EquipmentSlot::Cloak);
    assert_eq!(scenario.probe("hero").armor_class(), armor_class);
    assert_eq!(attuned(&scenario), vec![item(CLOAK)]);
    scenario
        .probe("hero")
        .equip_from_inventory(from_inventory(CLOAK));
    assert_eq!(scenario.probe("hero").armor_class(), armor_class + 1);
}

#[test]
fn a_stone_of_good_luck_works_while_carried_by_a_creature_attuned_to_it() {
    let mut scenario = hero("fighter");
    let (skill, save) = (perception(&scenario), dexterity_save(&scenario));

    scenario.probe("hero").give_item(STONE);
    let hero = scenario.entity("hero");
    systems::attunement::sync_carried(&mut scenario.engine_state, hero);
    assert_eq!(
        (perception(&scenario), dexterity_save(&scenario)),
        (skill, save)
    );

    attune(&mut scenario, STONE).unwrap();
    assert_eq!(
        (perception(&scenario), dexterity_save(&scenario)),
        (skill + 1, save + 1)
    );

    // Dropped, it stops; the bond lasts until a rest ends without it
    scenario
        .probe("hero")
        .drop_item(ItemLocation::Inventory(from_inventory(STONE)), "stone");
    assert_eq!(
        (perception(&scenario), dexterity_save(&scenario)),
        (skill, save)
    );
    assert_eq!(attuned(&scenario), vec![item(STONE)]);

    let stone = scenario.entity("stone");
    systems::inventory::pick_up(&mut scenario.engine_state, hero, stone).unwrap();
    assert_eq!(perception(&scenario), skill + 1);
}

#[test]
fn a_rest_without_the_item_ends_the_attunement() {
    let mut scenario = hero("fighter");
    scenario.probe("hero").give_item(STONE);
    attune(&mut scenario, STONE).unwrap();

    scenario.probe("hero").rest(RestKind::Short);
    assert_eq!(attuned(&scenario), vec![item(STONE)]);

    scenario
        .probe("hero")
        .drop_item(ItemLocation::Inventory(from_inventory(STONE)), "stone");
    scenario.probe("hero").rest(RestKind::Short);
    assert!(attuned(&scenario).is_empty());
    let ended = scenario.engine_state.event_log.events.iter().any(|event| {
        matches!(
            &event.kind,
            EventKind::AttunementChanged { attuned: false, .. }
        )
    });
    assert!(ended);

    // Picked up again, it does nothing until the creature attunes anew
    let (hero, stone) = (scenario.entity("hero"), scenario.entity("stone"));
    let skill = perception(&scenario);
    systems::inventory::pick_up(&mut scenario.engine_state, hero, stone).unwrap();
    assert_eq!(perception(&scenario), skill);
}

#[test]
fn death_ends_every_attunement() {
    let mut scenario = hero("fighter");
    scenario.probe("hero").give_item(CLOAK);
    scenario
        .probe("hero")
        .equip_from_inventory(from_inventory(CLOAK));
    attune(&mut scenario, CLOAK).unwrap();
    let armor_class = scenario.probe("hero").armor_class();

    let hero = scenario.entity("hero");
    systems::health::die(&mut scenario.engine_state, hero, None);
    assert!(attuned(&scenario).is_empty());
    assert_eq!(scenario.probe("hero").armor_class(), armor_class - 1);
}

#[test]
fn attunement_is_refused_when_it_cant_be_made() {
    let mut scenario = hero("fighter");
    // Not carried
    assert_eq!(
        attune(&mut scenario, STONE),
        Err(AttunementError::NotCarried)
    );
    // Not required
    scenario.probe("hero").give_item("item.longsword_plus_1");
    assert_eq!(
        attune(&mut scenario, "item.longsword_plus_1"),
        Err(AttunementError::NotRequired)
    );
    // One copy of an item
    scenario.probe("hero").give_item(STONE);
    attune(&mut scenario, STONE).unwrap();
    scenario.probe("hero").give_item(STONE);
    assert_eq!(
        attune(&mut scenario, STONE),
        Err(AttunementError::AlreadyAttuned)
    );
    // Ending it by choice frees the place
    let hero = scenario.entity("hero");
    systems::attunement::end_by_choice(&mut scenario.engine_state, hero, &item(STONE)).unwrap();
    assert_eq!(
        systems::attunement::end_by_choice(&mut scenario.engine_state, hero, &item(STONE)),
        Err(AttunementError::NotAttuned)
    );
    attune(&mut scenario, STONE).unwrap();
}

#[test]
fn a_creature_is_attuned_to_at_most_three_items() {
    assert_eq!(MAX_ATTUNED_ITEMS, 3);
    let mut scenario = hero("fighter");
    // Core has two items that need attunement yet, so the first three places
    // are filled as a saved game would hold them
    let full: Attunements = serde_json::from_value(serde_json::json!({
        "items": [
            "nat20_core::item.cloak_of_protection",
            "nat20_core::item.ring_of_attacking",
            "nat20_core::item.longsword_plus_1",
        ]
    }))
    .unwrap();
    let hero = scenario.entity("hero");
    scenario.engine_state.world.insert_one(hero, full).unwrap();
    scenario.probe("hero").give_item(STONE);
    assert_eq!(attune(&mut scenario, STONE), Err(AttunementError::Full));

    let ring = item("item.ring_of_attacking");
    systems::attunement::end_by_choice(&mut scenario.engine_state, hero, &ring).unwrap();
    attune(&mut scenario, STONE).unwrap();
}

#[test]
fn a_spellcaster_item_refuses_a_creature_with_no_spellcasting() {
    let fighter = hero("fighter");
    let wizard = hero("wizard");
    let meets = |scenario: &Scenario, requirement: &AttunementRequirement| {
        systems::attunement::meets(
            &scenario.engine_state.world,
            scenario.entity("hero"),
            requirement,
        )
    };
    assert!(!meets(&fighter, &AttunementRequirement::Spellcaster));
    assert!(meets(&wizard, &AttunementRequirement::Spellcaster));
    assert!(meets(&fighter, &AttunementRequirement::Any));
    let wizards = AttunementRequirement::Classes(vec!["class.wizard".into()]);
    assert!(meets(&wizard, &wizards));
    assert!(!meets(&fighter, &wizards));
}

#[test]
fn attunement_survives_save_and_reload() {
    let mut scenario = hero("fighter");
    scenario.probe("hero").give_item(STONE);
    attune(&mut scenario, STONE).unwrap();
    let skill = perception(&scenario);

    let SaveFileSource::Struct(save_file) =
        scenario.save_to_target(SaveFileTarget::Struct).unwrap()
    else {
        panic!("Expected save file to be in memory");
    };
    scenario
        .load_from_source(
            SaveFileSource::String(serde_json::to_string(&save_file).unwrap()),
            LoadPolicy::Strict,
            false,
        )
        .unwrap();
    assert_eq!(attuned(&scenario), vec![item(STONE)]);
    assert_eq!(perception(&scenario), skill);
}
