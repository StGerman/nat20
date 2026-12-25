//! The A5E magic items the Narrator tells (nat20-table DAT-12's batch C,
//! ITM-18; the Things design's rule N1): each use is one action, with the item
//! or its charge spent, and a narrated result for whoever tells the story. The
//! seed (`tests/data/a5e-magic-items.json`, rows with `batch` "C") and the
//! accounts are checked in `a5e_magic_item_seed.rs`. Beside them, the two parts
//! of this batch core plays: the Scrap of Forbidden Text's study and the
//! Shoulder Dragon Brooch's attack.

extern crate nat20_core;

use std::{fs, path::PathBuf};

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
use serde_json::Value;

fn registries() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../assets/registries")
}

fn read(path: &PathBuf) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap())
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The batch C rows of the seed, by id
fn batch_c() -> Vec<String> {
    let seed =
        read(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/a5e-magic-items.json"));
    seed["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["batch"] == "C")
        .map(|row| row["id"].as_str().unwrap().to_string())
        .collect()
}

/// `nat20_core::action.item.x` to its file
fn action_file(id: &str) -> Value {
    let name = id.strip_prefix("nat20_core::action.item.").unwrap();
    read(&registries().join(format!("actions/items/{name}.json")))
}

fn short(id: &str) -> String {
    id.strip_prefix("nat20_core::").unwrap().to_string()
}

fn is_narrated(action: &Value) -> bool {
    action["kind"]["standard"]["phases"][0]["payload"]["narrated"] == true
}

/// A creature able to attune to the item, with it, and a goblin 1 meter east
fn table(item: &Value, id: &ItemId) -> Scenario {
    let block = item.get("item").unwrap_or(item);
    let hero = match block.get("attunement") {
        Some(Value::Object(_)) => "hero.wizard",
        _ => "hero.fighter",
    };
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", hero)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], true)
        .spawn();
    let worn = item
        .get("kind")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind != "carried");
    if worn {
        scenario.probe("hero").equip(id.clone());
    } else {
        scenario.probe("hero").give_item(id.clone());
    }
    let entity = scenario.entity("hero");
    systems::attunement::sync_carried(&mut scenario.engine_state, entity);
    if systems::attunement::requires_attunement(id)
        && !systems::attunement::is_attuned(&scenario.engine_state.world, entity, id)
    {
        systems::attunement::attune(&mut scenario.engine_state, entity, id)
            .unwrap_or_else(|error| panic!("{id}: {error:?}"));
    }
    scenario
}

fn narrated(scenario: &Scenario, action: &str) -> bool {
    scenario
        .event_filter()
        .actor("hero")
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

fn has(scenario: &Scenario, id: &ItemId) -> bool {
    systems::attunement::has_item(&scenario.engine_state.world, scenario.entity("hero"), id)
}

#[test]
fn every_narrated_a5e_item_records_its_use_and_spends_its_charge_or_itself() {
    let mut errors = Vec::new();
    let mut uses = 0;
    for name in batch_c() {
        let item = read(&registries().join(format!("items/a5e/{name}.json")));
        let id = ItemId::from(format!("item.{name}").as_str());
        let used_up = item.get("action").is_some();
        let actions: Vec<String> = match (item.get("action"), item.get("actions")) {
            (Some(action), _) => vec![action.as_str().unwrap().to_string()],
            (None, Some(actions)) => actions
                .as_array()
                .unwrap()
                .iter()
                .map(|action| action.as_str().unwrap().to_string())
                .collect(),
            (None, None) => Vec::new(),
        };
        for action_id in actions {
            let action = action_file(&action_id);
            if !is_narrated(&action) {
                continue;
            }
            uses += 1;
            let action_id = short(&action_id);
            let mut scenario = table(&item, &id);
            let before = systems::charges::left(&scenario.engine_state, &id);
            let spent = action["item_charges"].as_u64().unwrap_or(0) as u32;
            let targets = &action["targeting"]["allowed_targets"];
            if targets.as_array().is_some_and(|tags| {
                tags.iter().any(|tag| {
                    tag["life_states"] == serde_json::json!(["dead"]) && tag.get("invert").is_none()
                })
            }) {
                scenario.probe("goblin").kill();
            }
            if action["targeting"] == "self" {
                scenario.probe("hero").act(action_id.as_str()).perform();
            } else {
                scenario
                    .probe("hero")
                    .act(action_id.as_str())
                    .target_entity("goblin")
                    .perform();
            }
            if !narrated(&scenario, &action_id) {
                errors.push(format!("{action_id}: no narrated result"));
                continue;
            }
            let after = systems::charges::left(&scenario.engine_state, &id);
            let emptied = before.is_some_and(|left| left == spent);
            if used_up || action["destroys_item"] == true {
                if has(&scenario, &id) {
                    errors.push(format!("{action_id}: {name} is still there"));
                }
            } else if !emptied {
                if !has(&scenario, &id) {
                    errors.push(format!("{action_id}: {name} is gone"));
                }
                if after != before.map(|left| left - spent) {
                    errors.push(format!(
                        "{action_id}: charges {before:?} to {after:?}, {spent} spent"
                    ));
                }
            }
        }
    }
    assert!(uses > 75, "{uses} narrated uses");
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

#[test]
fn the_scrap_of_forbidden_text_adds_1d4_to_the_next_arcana_or_history_check_once_a_day() {
    const SCRAP: &str = "item.scrap_of_forbidden_text";
    const STUDY: &str = "action.item.study_scrap_of_forbidden_text";
    let item = read(&registries().join("items/a5e/scrap_of_forbidden_text.json"));
    let mut scenario = table(&item, &ItemId::from(SCRAP));
    scenario.probe("hero").act(STUDY).perform();
    scenario
        .probe("hero")
        .assert_effect("effect.item.forbidden_text");
    assert_eq!(
        systems::charges::left(&scenario.engine_state, &ItemId::from(SCRAP)),
        Some(0)
    );
    scenario.probe("hero").end_turn();
    scenario.probe("hero").assert_action_unavailable(STUDY);
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    scenario.probe("hero").assert_action_available(STUDY);
}

#[test]
fn the_shoulder_dragon_breathes_1d4_on_a_creature_beside_you_once_a_day() {
    const BROOCH: &str = "item.shoulder_dragon_brooch";
    const FIRE: &str = "action.item.shoulder_dragon_fire";
    let item = read(&registries().join("items/a5e/shoulder_dragon_brooch.json"));
    let mut scenario = table(&item, &ItemId::from(BROOCH));
    scenario.probe("goblin").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity)),
        D20CheckOutcome::Failure,
    );
    let hp = scenario.probe("goblin").hp();
    scenario
        .probe("hero")
        .act(FIRE)
        .target_entity("goblin")
        .perform();
    scenario.update(5.0);
    assert!(scenario.probe("goblin").hp() < hp);
    scenario.probe("hero").end_turn();
    scenario
        .probe("hero")
        .assert_action_unavailable("action.item.shoulder_dragon_cold");
}
