//! The A5E magic items the Narrator tells (nat20-table DAT-12's batch C,
//! ITM-18; the Things design's rule N1): each use is one action and a narrated
//! result for whoever tells the story, with the item or its charges spent, or
//! nothing where the item's account lists the use under `at_will`. A use whose
//! only result is a rule core does not have is not offered. The seed
//! (`tests/data/a5e-magic-items.json`, rows with `batch` "C") and the accounts
//! are checked in `a5e_magic_item_seed.rs`. Beside them, the four parts of this
//! batch core plays: the Fizzy Rocks' Thunderwave, the Scrap of Forbidden Text's
//! study, the Shoulder Dragon Brooch's attack and the Tools of the Hidden Hand.

extern crate nat20_core;

use std::{fs, path::PathBuf};

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::{ActionContext, ActionResultComponent},
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome},
        damage::{DamageComponent, DamageType},
        dice::{DiceSet, DieSize},
        id::{ActionId, ItemId, SpellId},
        modifier::{ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        skill::Skill,
    },
    engine::event::EventKind,
    registry::registry::SpellsRegistry,
    systems,
    test_utils::scenario::Scenario,
};
use serde_json::Value;

fn registries() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../assets/registries")
}

fn tests_data() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

fn read(path: &PathBuf) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap())
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The batch C rows of the seed, by id
fn batch_c() -> Vec<String> {
    let seed = read(&tests_data().join("a5e-magic-items.json"));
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

/// The item's own block: a plain item is one, anything else holds one under `item`
fn block(item: &Value) -> &Value {
    item.get("item").unwrap_or(item)
}

fn item_file(name: &str) -> Value {
    read(&registries().join(format!("items/a5e/{name}.json")))
}

/// A creature able to attune to the item, and a goblin 1 meter east
fn people(item: &Value) -> Scenario {
    let hero = match block(item).get("attunement") {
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
    scenario
}

/// The item worn, or in the pack if it works while carried
fn hand_over(scenario: &mut Scenario, item: &Value, id: &ItemId) {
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
}

/// `people`, with the item worn or carried and attuned to, if it asks
fn table(item: &Value, id: &ItemId) -> Scenario {
    let mut scenario = people(item);
    hand_over(&mut scenario, item, id);
    let entity = scenario.entity("hero");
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

/// The actions of an item file: a consumable's one, or the list of a worn or
/// carried item
fn actions_of(item: &Value) -> Vec<String> {
    item.get("action")
        .into_iter()
        .chain(
            item.get("actions")
                .and_then(Value::as_array)
                .into_iter()
                .flatten(),
        )
        .map(|action| action.as_str().unwrap().to_string())
        .collect()
}

fn has(scenario: &Scenario, id: &ItemId) -> bool {
    systems::attunement::has_item(&scenario.engine_state.world, scenario.entity("hero"), id)
}

/// Whether the item goes, for sure or on a d20, with its last charge
fn last_charge_can_destroy(item: &Value) -> bool {
    let charges = &block(item)["charges"];
    charges["destroyed_with_last_charge"] == true
        || charges.get("last_charge_destroyed_on").is_some()
}

#[test]
fn every_narrated_a5e_use_is_recorded_and_costs_what_its_file_says() {
    let mut errors = Vec::new();
    let mut uses = 0;
    for name in batch_c() {
        let item = item_file(&name);
        let id = ItemId::from(format!("item.{name}").as_str());
        let used_up = item.get("action").is_some();
        let account = read(&tests_data().join(format!("a5e-magic/{name}.test.json")));
        let at_will: Vec<&str> = account["at_will"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|action| action.as_str().unwrap())
            .collect();
        for full_id in actions_of(&item) {
            let action = action_file(&full_id);
            if !is_narrated(&action) {
                continue;
            }
            uses += 1;
            let action_id = short(&full_id);
            let spent = action["item_charges"].as_u64().unwrap_or(0) as u32;
            let destroys = used_up || action["destroys_item"] == true;
            // A use that costs nothing says so, so a cost left out is not one
            if at_will.contains(&full_id.as_str()) == (destroys || spent > 0) {
                errors.push(format!(
                    "{action_id}: spends {spent} charges, destroys the item: {destroys}, at_will \
                     in its account: {}",
                    at_will.contains(&full_id.as_str())
                ));
            }
            let mut scenario = table(&item, &id);
            let before = systems::charges::left(&scenario.engine_state, &id);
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
            let emptied = spent > 0 && before == Some(spent);
            let gone = !has(&scenario, &id);
            let must_go = destroys
                || (emptied && block(&item)["charges"]["destroyed_with_last_charge"] == true);
            let may_go = must_go || (emptied && last_charge_can_destroy(&item));
            if must_go && !gone {
                errors.push(format!("{action_id}: {name} is still there"));
            }
            if gone && !may_go {
                errors.push(format!("{action_id}: {name} is gone"));
            }
            if !gone && after != before.map(|left| left - spent) {
                errors.push(format!(
                    "{action_id}: charges {before:?} to {after:?}, {spent} spent"
                ));
            }
        }
    }
    assert!(uses > 70, "{uses} narrated uses");
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

#[test]
fn a_narrated_use_and_its_item_promise_no_rule_the_engine_does_not_apply() {
    // Whoever tells the story can give no Advantage, die, proficiency, damage or
    // condition, so a text that names one promises what never comes
    let rules = [
        "DC ",
        "Advantage",
        "advantage",
        "saving throw",
        "Proficien",
        "proficien",
        "spell attack",
        "Blinded",
        "Charmed",
        "charmed",
        "Resistance",
        "to hit",
        "Haste",
        "Shocking Grasp",
    ];
    let has_dice = |text: &str| {
        text.as_bytes()
            .windows(3)
            .any(|at| at[0].is_ascii_digit() && at[1] == b'd' && at[2].is_ascii_digit())
    };
    let mut errors = Vec::new();
    let mut check = |id: &str, text: &str| {
        for rule in rules {
            if text.contains(rule) {
                errors.push(format!("{id}: {rule:?} in {text:?}"));
            }
        }
        if has_dice(text) {
            errors.push(format!("{id}: dice in {text:?}"));
        }
    };
    for name in batch_c() {
        let item = item_file(&name);
        check(&name, block(&item)["description"].as_str().unwrap());
        for id in actions_of(&item) {
            let action = action_file(&id);
            if is_narrated(&action) {
                check(&id, action["description"].as_str().unwrap());
                check(&id, action["summary"].as_str().unwrap());
            }
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

#[test]
fn a_narrated_item_offers_its_uses_only_worn_and_attuned_as_it_asks() {
    let mut errors = Vec::new();
    let (mut worn_items, mut attuned_items) = (0, 0);
    for name in batch_c() {
        let item = item_file(&name);
        let id = ItemId::from(format!("item.{name}").as_str());
        let actions = actions_of(&item);
        let worn = item["kind"].as_str().is_some_and(|kind| kind != "carried");
        let attunes = block(&item).get("attunement").is_some();
        if actions.is_empty() || !(worn || attunes) {
            continue;
        }
        let offered = |scenario: &Scenario| {
            let all =
                systems::actions::all_actions(&scenario.engine_state, scenario.entity("hero"));
            actions
                .iter()
                .filter(|action| all.contains_key(&ActionId::from(short(action).as_str())))
                .count()
        };
        // With all it asks, every use; else none
        if offered(&table(&item, &id)) != actions.len() {
            errors.push(format!("{name}: a use is not offered"));
        }
        if worn {
            worn_items += 1;
            let mut scenario = people(&item);
            scenario.probe("hero").give_item(id.clone());
            if offered(&scenario) > 0 {
                errors.push(format!("{name}: offered from the pack"));
            }
        }
        if attunes {
            attuned_items += 1;
            let mut scenario = people(&item);
            hand_over(&mut scenario, &item, &id);
            if offered(&scenario) > 0 {
                errors.push(format!("{name}: offered with no attunement"));
            }
        }
    }
    assert!(worn_items > 5 && attuned_items > 5);
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

#[test]
fn a_whole_packet_of_fizzy_rocks_casts_thunderwave_at_level_2() {
    const ROCKS: &str = "item.fizzy_rocks";
    let rocks = ItemId::from(ROCKS);
    let thunderwave = SpellsRegistry::get(&SpellId::from("spell.thunderwave"))
        .unwrap()
        .action()
        .id()
        .clone();
    let from_the_packet = {
        let rocks = rocks.clone();
        move |context: &ActionContext| {
            context.spell.as_ref().is_some_and(|spell| {
                systems::item_spells::item_of(&spell.source) == Some(&rocks) && spell.level == 2
            })
        }
    };
    let usable = |scenario: &Scenario| {
        let hero = scenario.entity("hero");
        systems::actions::all_actions(&scenario.engine_state, hero)
            .get(&thunderwave)
            .into_iter()
            .flatten()
            .filter(|(context, cost)| {
                from_the_packet(context)
                    && systems::actions::action_usable(
                        &scenario.engine_state,
                        hero,
                        &thunderwave,
                        None,
                        context,
                        cost,
                        &[],
                    )
                    .is_ok()
            })
            .count()
    };

    // One rock short of a packet, no thunder
    let item = item_file("fizzy_rocks");
    let mut scenario = table(&item, &rocks);
    scenario
        .probe("hero")
        .act("action.item.eat_fizzy_rock")
        .perform();
    scenario.probe("hero").end_turn();
    assert_eq!(
        systems::charges::left(&scenario.engine_state, &rocks),
        Some(11)
    );
    assert_eq!(usable(&scenario), 0);

    let mut scenario = table(&item, &rocks);
    assert_eq!(usable(&scenario), 1);
    let constitution = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));
    scenario
        .probe("goblin")
        .d20_force_outcome(constitution.clone(), D20CheckOutcome::Failure);
    let hp = scenario.probe("goblin").hp();
    let context = from_the_packet.clone();
    scenario
        .act("hero", thunderwave.clone())
        .context_filter(move |spell, _| context(spell))
        .target_point([1.0, 0.0, 0.0])
        .perform();
    assert!(scenario.probe("goblin").hp() < hp);
    // The item's own DC, and SRD 5.2.1's damage at level 2
    scenario
        .event_filter()
        .actor("goblin")
        .d20_dc(constitution, 14)
        .assert_event_count(1);
    scenario
        .event_filter()
        .actor("hero")
        .damage_roll(DamageComponent::new(
            ModifierMap::from(ModifierSource::Base, DiceSet::new(3, DieSize::D8)),
            DamageType::Thunder,
        ))
        .assert_event_count(1);
    assert!(!has(&scenario, &rocks));
    // The packet goes with its last rock, with no d20
    assert!(
        !scenario
            .engine_state
            .event_log
            .events
            .iter()
            .any(|event| { matches!(event.kind, EventKind::LastChargeRolled { .. }) })
    );
}

#[test]
fn the_ever_shifting_map_shows_the_way_once_and_stays_blank_in_the_pack() {
    const MAP: &str = "item.ever_shifting_map";
    const SPEAK: &str = "action.item.speak_ever_shifting_map";
    let map = ItemId::from(MAP);
    let mut scenario = table(&item_file("ever_shifting_map"), &map);
    scenario.probe("hero").act(SPEAK).perform();
    scenario.probe("hero").end_turn();
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    assert!(has(&scenario, &map));
    scenario.probe("hero").assert_action_unavailable(SPEAK);
}

#[test]
fn the_tools_of_the_hidden_hand_are_thieves_tools() {
    let tools = ItemId::from("item.tools_of_the_hidden_hand");
    let mut scenario = table(&item_file("tools_of_the_hidden_hand"), &tools);
    let hero = scenario.entity("hero");
    systems::tools::set_proficient(
        &mut scenario.engine_state.world,
        hero,
        ItemId::from("item.thieves_tools"),
        ModifierSource::Custom("Test".to_string()),
    );
    assert!(systems::tools::is_proficient(
        &scenario.engine_state.world,
        hero,
        &tools
    ));
    systems::tools::check_no_event(
        &scenario.engine_state,
        hero,
        &tools,
        &skill_check(Skill::SleightOfHand),
        None,
    )
    .expect("a check to pick a lock with them");
}

fn skill_check(skill: Skill) -> D20CheckDC {
    D20CheckDC::Skill {
        skill,
        dc: ModifierMap::from(ModifierSource::Custom("Test".to_string()), 15).evaluate(),
    }
}

#[test]
fn the_scrap_of_forbidden_text_adds_1d4_to_the_next_check_if_arcana_or_history() {
    const SCRAP: &str = "item.scrap_of_forbidden_text";
    const STUDY: &str = "action.item.study_scrap_of_forbidden_text";
    const STUDIED: &str = "effect.item.forbidden_text";
    let scrap = ItemId::from(SCRAP);
    // What the study adds to a check of the skill: nothing before, 1d4 with it
    let bonus = |scenario: &Scenario, skill: Skill| {
        systems::d20::check_no_event(
            &scenario.engine_state,
            scenario.entity("hero"),
            &skill_check(skill),
            None,
        )
        .modifier_result
        .iter_mut()
        .filter(|(source, _)| **source == ModifierSource::Effect(STUDIED.into()))
        .map(|(_, value)| value.total())
        .sum::<i32>()
    };
    let mut scenario = table(&item_file("scrap_of_forbidden_text"), &scrap);
    assert_eq!(bonus(&scenario, Skill::Arcana), 0);
    scenario.probe("hero").act(STUDY).perform();
    scenario.probe("hero").assert_effect(STUDIED);
    for skill in [Skill::Arcana, Skill::History] {
        assert!((1..=4).contains(&bonus(&scenario, skill)), "{skill:?}");
    }
    assert_eq!(bonus(&scenario, Skill::Religion), 0);
    // The check made ends it, whatever the skill
    scenario
        .probe("hero")
        .d20_check(&skill_check(Skill::Athletics));
    scenario.probe("hero").assert_no_effect(STUDIED);

    assert_eq!(
        systems::charges::left(&scenario.engine_state, &scrap),
        Some(0)
    );
    scenario.probe("hero").end_turn();
    scenario.probe("hero").assert_action_unavailable(STUDY);
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    scenario.probe("hero").assert_action_available(STUDY);
}

#[test]
fn the_shoulder_dragon_breathes_1d4_or_half_on_a_creature_beside_you_once_a_day() {
    const BROOCH: &str = "item.shoulder_dragon_brooch";
    let dexterity = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity));
    let breaths = [
        ("acid", DamageType::Acid),
        ("cold", DamageType::Cold),
        ("fire", DamageType::Fire),
        ("lightning", DamageType::Lightning),
    ];
    for (name, damage_type) in breaths {
        for (outcome, most) in [(D20CheckOutcome::Failure, 4), (D20CheckOutcome::Success, 2)] {
            let mut scenario = table(&item_file("shoulder_dragon_brooch"), &ItemId::from(BROOCH));
            scenario
                .probe("goblin")
                .d20_force_outcome(dexterity.clone(), outcome);
            let hp = scenario.probe("goblin").hp();
            scenario
                .probe("hero")
                .act(format!("action.item.shoulder_dragon_{name}").as_str())
                .target_entity("goblin")
                .perform();
            scenario.update(5.0);
            let taken = hp - scenario.probe("goblin").hp();
            assert!(taken <= most, "{name}: {taken} on a {outcome:?}");
            assert!(taken > 0 || most == 2, "{name}: none on a failure");
            scenario
                .event_filter()
                .actor("goblin")
                .d20_dc(dexterity.clone(), 12)
                .assert_event_count(1);
            scenario
                .event_filter()
                .actor("hero")
                .damage_roll(DamageComponent::new(
                    ModifierMap::from(ModifierSource::Base, DiceSet::new(1, DieSize::D4)),
                    damage_type,
                ))
                .assert_event_count(1);
            // One breath a day, whichever it was
            scenario.probe("hero").end_turn();
            for (other, _) in breaths {
                scenario.probe("hero").assert_action_unavailable(
                    format!("action.item.shoulder_dragon_{other}").as_str(),
                );
            }
            systems::charges::regain_at_dawn(&mut scenario.engine_state);
            scenario
                .probe("hero")
                .assert_action_available(format!("action.item.shoulder_dragon_{name}").as_str());
        }
    }
}
