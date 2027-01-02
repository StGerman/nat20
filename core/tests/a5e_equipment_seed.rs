//! The A5E gear seed (`tests/data/a5e-equipment.json`) against the registry:
//! each everyday item core takes from the A5E System Reference Document
//! (CC-BY-4.0, see the fork's `NOTICE.md`; nat20-table decision 0152) has its
//! file, with the A5ESRD's cost and weight and the A5E notice in its
//! `_comment`, and an account (`tests/data/a5e/<id>.test.json`) of what core
//! carries and leaves out. A seed row core does not hold yet names in `held`
//! the box or the missing rule it waits on (nat20-table DAT-13); a file marked
//! A5E with no seed row fails too.
//!
//! The six herbs give 1d4 on one ability's saving throws for an hour (an A5E
//! expertise die is a 1d4 here, nat20-table DAT-12), and the plain Lantern
//! burns Oil as the SRD's lanterns do.

extern crate nat20_core;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    str::FromStr,
};

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::{ActionContext, ActionResultComponent},
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        dice::{DiceSet, DieSize},
        id::ItemId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        items::{inventory::ItemInstance, money::MonetaryValue, tool::ToolGroup},
        modifier::{ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        time::TimeMode,
        vision::LightLevel,
    },
    engine::event::EventKind,
    registry::registry::ItemsRegistry,
    systems::{self, vision},
    test_utils::{
        fixtures,
        scenario::{Operator, Scenario},
    },
};
use serde_json::Value;

/// How an A5E item's `_comment` begins.
const NOTICE: &str = "A5E System Reference Document (CC-BY-4.0, see NOTICE.md)";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap())
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn seed() -> Vec<Value> {
    read(&root().join("tests/data/a5e-equipment.json"))["gear"]
        .as_array()
        .unwrap()
        .clone()
}

/// Every item file directly in `items/`, by id (the magic items' folders hold no
/// everyday gear).
fn item_files() -> BTreeMap<String, Value> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(root().join("../assets/registries/items")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let id = path.file_stem().unwrap().to_str().unwrap().to_string();
            files.insert(id, read(&path));
        }
    }
    files
}

fn accounts() -> BTreeMap<String, Value> {
    let mut accounts = BTreeMap::new();
    for entry in fs::read_dir(root().join("tests/data/a5e")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        let id = name
            .strip_suffix(".test.json")
            .unwrap_or_else(|| panic!("{name}: an account file is named <id>.test.json"))
            .to_string();
        accounts.insert(id, read(&path));
    }
    accounts
}

/// The item's own block: a plain item is one, anything else holds one under `item`
fn block(data: &Value) -> &Value {
    data.get("item").unwrap_or(data)
}

fn ounces(weight: &str) -> u64 {
    let (amount, unit) = weight.split_once(' ').unwrap();
    let amount: u64 = amount.parse().unwrap();
    match unit {
        "lb" => amount * 16,
        "oz" => amount,
        other => panic!("weight unit {other}"),
    }
}

fn copper(value: &str) -> u64 {
    MonetaryValue::from_str(value).unwrap().total_in_copper()
}

fn is_a5e(data: &Value) -> bool {
    data["_comment"]
        .as_str()
        .is_some_and(|c| c.starts_with(NOTICE))
}

#[test]
fn a5e_gear_matches_its_seed() {
    let _ = fixtures::engine::engine_state();
    let files = item_files();
    let accounts = accounts();
    let rows = seed();
    let ids: BTreeSet<String> = rows
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_string())
        .collect();
    let mut errors = Vec::new();
    let mut landed = 0;
    for row in &rows {
        let name = row["name"].as_str().unwrap();
        let id = row["id"].as_str().unwrap();
        let held = row.get("held").map(|held| held.as_str().unwrap());
        if row.get("family").is_some() {
            // Items of their own, each with its own test, and one account
            if accounts
                .get(id)
                .is_none_or(|account| account["source"] != name)
            {
                errors.push(format!("{name}: no account tests/data/a5e/{id}.test.json"));
            }
            continue;
        }
        let Some(file) = files.get(id) else {
            if held.is_none_or(str::is_empty) {
                errors.push(format!("{name}: no items/{id}.json and not `held`"));
            }
            continue;
        };
        if held.is_some() {
            errors.push(format!("{name}: in core, so drop its `held`"));
        }
        landed += 1;
        if !is_a5e(file) {
            errors.push(format!(
                "{id}: its _comment does not begin with the A5E notice"
            ));
        }
        let item = block(file);
        for (field, ours, theirs) in [
            (
                "cost",
                copper(item["value"].as_str().unwrap()),
                copper(row["cost"].as_str().unwrap()),
            ),
            (
                "weight",
                ounces(item["weight"].as_str().unwrap()),
                ounces(row["weight"].as_str().unwrap()),
            ),
        ] {
            if ours != theirs {
                errors.push(format!(
                    "{id}: {field} {ours} in core, {theirs} in the A5ESRD"
                ));
            }
        }
        if ItemsRegistry::get(&ItemId::new("nat20_core", &format!("item.{id}"))).is_none() {
            errors.push(format!("{id}: not in the items registry"));
        }
        match accounts.get(id) {
            Some(account) if account["source"] == name => {}
            Some(account) => errors.push(format!("{id}: accounts for {}", account["source"])),
            None => errors.push(format!("{name}: no account tests/data/a5e/{id}.test.json")),
        }
    }
    for (id, account) in &accounts {
        if !ids.contains(id) {
            errors.push(format!("{id}: an account with no seed row"));
        }
        for part in ["carried", "dropped"] {
            for (clause, carrier) in account[part].as_object().unwrap() {
                if carrier.as_str().is_none_or(str::is_empty) {
                    errors.push(format!("{id}: {part} \"{clause}\" names nothing"));
                }
            }
        }
    }
    for (id, file) in &files {
        if is_a5e(file) && !ids.contains(id) {
            errors.push(format!("{id}: marked A5E, with no seed row"));
        }
    }
    assert!(
        errors.is_empty(),
        "{} A5E gear errors:\n{}",
        errors.len(),
        errors.join("\n")
    );
    assert!(landed >= 60, "only {landed} A5E seed rows landed");
}

/// "multiply the cost of the armor by 4 and the weight by 2": one for each suit of armor
#[test]
fn barding_is_each_suit_of_armor_cut_for_an_animal() {
    let suits = read(&root().join("tests/data/srd-5.2.1-equipment.json"))["armor"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["category"] != "shield")
        .count();
    let files = item_files();
    let mut count = 0;
    for entry in fs::read_dir(root().join("../assets/registries/items/barding")).unwrap() {
        let mut barding = read(&entry.unwrap().path());
        assert!(is_a5e(&barding));
        let id = barding["item"]["id"].as_str().unwrap().to_string();
        let mut suit = files[id.split_once("barding_").unwrap().1].clone();
        let price = |data: &Value| copper(data["item"]["value"].as_str().unwrap());
        let weight = |data: &Value| ounces(data["item"]["weight"].as_str().unwrap());
        assert_eq!(price(&barding), price(&suit) * 4, "{id}");
        assert_eq!(weight(&barding), weight(&suit) * 2, "{id}");
        assert_eq!(barding["barding"], Value::from(true), "{id}");
        for data in [&mut barding, &mut suit] {
            for key in ["_comment", "item", "barding"] {
                data.as_object_mut().unwrap().remove(key);
            }
        }
        assert_eq!(barding, suit, "{id}: run gen_barding.py again");
        count += 1;
    }
    assert_eq!(count, suits);
}

#[test]
fn the_instruments_are_musical_instruments_played_with_charisma() {
    let _ = fixtures::engine::engine_state();
    for id in [
        "casaba", "castanet", "harp", "maraca", "ocarina", "trombone", "violin",
    ] {
        let item = ItemsRegistry::get(&ItemId::new("nat20_core", &format!("item.{id}")))
            .unwrap_or_else(|| panic!("{id} not in the registry"));
        let ItemInstance::Tool(tool) = item else {
            panic!("{id} is not a tool");
        };
        assert_eq!(tool.group, Some(ToolGroup::MusicalInstrument), "{id}");
        assert_eq!(tool.ability, Ability::Charisma, "{id}");
        assert_eq!(tool.utilize.len(), 2, "{id}");
    }
}

/// A level 1 `hero` (whose pack holds no Oil, for the Cleric) as "fighter", with one
/// of `item`, in a fight.
fn hero_with(hero: &str, item: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", hero)
        .level(1)
        .position([0.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario.probe("fighter").give_item(item);
    scenario
}

fn count(scenario: &Scenario, item: &str) -> usize {
    systems::inventory::item_count(
        &scenario.engine_state.world,
        scenario.entity("fighter"),
        &ItemId::from(item),
    )
}

fn save(scenario: &mut Scenario, ability: Ability) {
    scenario
        .probe("fighter")
        .d20_check(&D20CheckDC::SavingThrow {
            saving_throw: SavingThrowKind::Ability(ability),
            dc: ModifierMap::from(ModifierSource::Custom("Test save".to_string()), 10).evaluate(),
        });
}

#[test]
fn an_herb_eaten_as_a_bonus_action_adds_1d4_to_its_abilitys_saves() {
    let herbs = [
        ("adderwort_roots", Ability::Constitution),
        ("dried_yewclaw_bark", Ability::Intelligence),
        ("fairy_cap", Ability::Charisma),
        ("ironwood_acorn", Ability::Strength),
        ("pressed_spiderbulb", Ability::Dexterity),
        ("sycamore_petal_poultice", Ability::Wisdom),
    ];
    let d4 = DiceSet::new(1, DieSize::D4);
    for (id, ability) in herbs {
        let item = format!("item.{id}");
        let mut scenario = hero_with("hero.fighter", &item);
        scenario
            .probe("fighter")
            .act(format!("action.item.eat_{id}").as_str())
            .perform();
        scenario.update(5.0);
        scenario
            .probe("fighter")
            .assert_effect(format!("effect.item.{id}").as_str())
            .assert_resource("resource.bonus_action", Operator::Equal(0))
            .assert_resource("resource.action", Operator::Equal(1));
        assert_eq!(count(&scenario, &item), 0, "{id} is used up");

        let other = if ability == Ability::Wisdom {
            Ability::Intelligence
        } else {
            Ability::Wisdom
        };
        save(&mut scenario, ability);
        save(&mut scenario, other);
        let source = ModifierSource::Effect(format!("effect.item.{id}").as_str().into());
        for (save_of, expected) in [(ability, 1), (other, 0)] {
            scenario
                .event_filter()
                .actor("fighter")
                .d20_modifier(
                    D20CheckKind::SavingThrow(SavingThrowKind::Ability(save_of)),
                    source.clone(),
                    d4,
                )
                .assert_event_count(expected);
        }
    }
}

#[test]
fn the_lantern_burns_a_flask_of_oil_and_lights_15_feet_bright() {
    // The Cleric's pack holds no Oil
    let mut scenario = hero_with("hero.cleric", "item.lantern");
    scenario.engine_state.ambient_light = LightLevel::Darkness;
    scenario
        .spawn_monster("near", "monster.goblin_warrior")
        .position([4.0, 0.0, 0.0], false)
        .spawn();
    scenario
        .spawn_monster("far", "monster.goblin_warrior")
        .position([7.0, 0.0, 0.0], false)
        .spawn();
    scenario
        .probe("fighter")
        .assert_action_unavailable("action.item.light_lantern");

    scenario.probe("fighter").give_item("item.oil");
    scenario
        .act("fighter", "action.item.light_lantern")
        .perform();
    assert_eq!(count(&scenario, "item.lantern"), 1);
    assert_eq!(count(&scenario, "item.oil"), 0);
    scenario
        .probe("fighter")
        .assert_effect("effect.light.lantern");

    // 4 m is about 13 feet, inside the Bright Light; 7 m is about 23 feet, in the Dim
    let near = scenario.entity("near");
    let far = scenario.entity("far");
    assert_eq!(
        vision::light_on(&scenario.engine_state, near),
        LightLevel::Bright
    );
    assert_eq!(
        vision::light_on(&scenario.engine_state, far),
        LightLevel::Dim
    );
}

const CONSTITUTION_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));
const STRENGTH_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Strength));

/// A Fighter and a Goblin Warrior 3 m (about 10 feet) apart in a fight, the Fighter
/// carrying one of `item`.
fn thrower_with(item: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("target", "monster.goblin_warrior")
        .position([3.0, 0.0, 0.0], true)
        .spawn();
    scenario.probe("fighter").give_item(item);
    scenario
}

fn throw(scenario: &mut Scenario, action: &str, save: D20CheckKind, outcome: D20CheckOutcome) {
    scenario.probe("target").d20_force_outcome(save, outcome);
    scenario
        .probe("fighter")
        .act(action)
        .target_entity("target")
        .perform();
    scenario.update(5.0);
}

#[test]
fn the_flash_bomb_blinds_on_a_failed_constitution_save_and_is_used_up() {
    let mut scenario = thrower_with("item.flash_bomb");
    throw(
        &mut scenario,
        "action.item.throw_flash_bomb",
        CONSTITUTION_SAVE,
        D20CheckOutcome::Failure,
    );
    scenario
        .probe("target")
        .assert_effect("effect.condition.blinded");
    scenario
        .probe("fighter")
        .assert_resource("resource.action", Operator::Equal(0));
    assert_eq!(count(&scenario, "item.flash_bomb"), 0);

    let mut scenario = thrower_with("item.flash_bomb");
    throw(
        &mut scenario,
        "action.item.throw_flash_bomb",
        CONSTITUTION_SAVE,
        D20CheckOutcome::Success,
    );
    assert!(
        !scenario
            .probe("target")
            .has_effect("effect.condition.blinded")
    );
}

#[test]
fn the_tanglefoot_bag_restrains_until_a_strength_save_at_the_start_of_the_targets_turn() {
    let mut scenario = thrower_with("item.tanglefoot_bag");
    throw(
        &mut scenario,
        "action.item.throw_tanglefoot_bag",
        STRENGTH_SAVE,
        D20CheckOutcome::Failure,
    );
    scenario
        .probe("target")
        .assert_effect("effect.item.tangled")
        .assert_effect("effect.condition.restrained");
    assert_eq!(count(&scenario, "item.tanglefoot_bag"), 0);

    // The goblin's turn starts: it pulls free
    scenario
        .probe("target")
        .d20_force_outcome(STRENGTH_SAVE, D20CheckOutcome::Success);
    scenario.probe("target").end_turn();
    scenario.update(5.0);
    assert!(!scenario.probe("target").has_effect("effect.item.tangled"));
    assert!(
        !scenario
            .probe("target")
            .has_effect("effect.condition.restrained")
    );
}

const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

/// In a fight (turn by turn, so a Stunned lasting to the end of the target's next
/// turn holds), the Fighter, its weapon coated with `poison`, swings its Greatsword (Slashing)
/// at the target, which hits; the target's Constitution save comes out as `save`.
fn coat_and_hit(poison: &str, save: D20CheckOutcome) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("target", "monster.ogre")
        .position([1.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("fighter")
        .give_item(format!("item.{poison}").as_str());
    scenario
        .probe("fighter")
        .act(format!("action.item.coat_with_{poison}").as_str())
        .perform();
    scenario.update(5.0);
    scenario
        .probe("fighter")
        .assert_effect(format!("effect.item.{poison}").as_str())
        .assert_resource("resource.bonus_action", Operator::Equal(0));
    assert_eq!(count(&scenario, &format!("item.{poison}")), 0);

    scenario
        .probe("target")
        .d20_force_outcome(CONSTITUTION_SAVE, save);
    scenario
        .probe("fighter")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(|context, _| {
            context == &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
        })
        .target_entity("target")
        .perform();
    scenario.update(5.0);
    scenario
}

/// The Poison damage the target took from rolls with no attack, the poison's own.
fn poison_rolls(scenario: &Scenario) -> usize {
    scenario
        .event_filter()
        .actor("target")
        .filter()
        .iter()
        .filter(|event| match &event.kind {
            EventKind::ActionResult { result, .. } => result.components.iter().any(|c| {
                matches!(c, ActionResultComponent::Damage(damage)
                    if damage.damage_roll.as_ref().is_some_and(|roll| roll
                        .components
                        .iter()
                        .any(|part| part.damage_type == DamageType::Poison)))
            }),
            _ => false,
        })
        .count()
}

#[test]
fn curare_stuns_the_creature_its_next_cut_hits_on_a_failed_save_and_is_spent() {
    let mut scenario = coat_and_hit("curare", D20CheckOutcome::Failure);
    scenario
        .probe("target")
        .assert_effect("effect.condition.stunned")
        .assert_effect("effect.condition.incapacitated");
    scenario
        .probe("fighter")
        .assert_no_effect("effect.item.curare");

    let mut scenario = coat_and_hit("curare", D20CheckOutcome::Success);
    assert!(
        !scenario
            .probe("target")
            .has_effect("effect.condition.stunned")
    );
    scenario
        .probe("fighter")
        .assert_no_effect("effect.item.curare");
}

#[test]
fn the_advanced_and_potent_poisons_deal_their_dice_and_poison_only_on_a_failed_save() {
    for poison in ["advanced_poison", "potent_poison"] {
        let mut scenario = coat_and_hit(poison, D20CheckOutcome::Failure);
        scenario
            .probe("target")
            .assert_effect("effect.condition.poisoned");
        assert_eq!(poison_rolls(&scenario), 1, "{poison}");
        scenario
            .probe("fighter")
            .assert_no_effect(format!("effect.item.{poison}").as_str());

        let mut scenario = coat_and_hit(poison, D20CheckOutcome::Success);
        assert!(
            !scenario
                .probe("target")
                .has_effect("effect.condition.poisoned")
        );
        assert_eq!(poison_rolls(&scenario), 0, "{poison}");
        scenario
            .probe("fighter")
            .assert_no_effect(format!("effect.item.{poison}").as_str());
    }
}
