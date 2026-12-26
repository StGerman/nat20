//! The class seed and the spell seed (`tests/data/srd-5.2.1-classes.json`,
//! `tests/data/srd-5.2.1-spells.json`) checked against core (nat20-table's New
//! trades design, rules K1, K2 and S1 to S3), and the feats' choices of spells with the lists
//! they choose from (S4).
//!
//! A class's account is its own file, `tests/data/classes/<id>.test.json`:
//! `entries` maps each feature name of its seed row (levels 1 to 4, and its
//! subclass's) to the registry id, prompt id or `spellcasting` that carries it;
//! `told` lists a feature the Narrator reads from the sheet; `dropped` maps a
//! feature, or a clause of a carried one (`"Divine Order / Thaumaturge"`), to
//! the box that will bring it. `columns` says what carries each column of the
//! class table other than the spell columns, which the test reads itself: a
//! `resource` whose uses it compares, a `choice` whose picks by each level it
//! compares, an `effect` whose own test checks the number, or a box it is
//! `dropped` to.
//!
//! The spells' account is `tests/data/spells.test.json`: every seed row core
//! has no file for, `held` with its box.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs,
    path::PathBuf,
};

use nat20_core::{
    components::{
        class::{Class, ClassAndSubclass},
        id::{ClassId, ResourceId},
        level_up::{ChoiceItem, LevelUpPrompt},
        resource::{ResourceAmount, ResourceMap},
        skill::Skill,
        spells::spellbook::Spellbook,
    },
    registry::{
        registry::{ClassesRegistry, FeatsRegistry},
        serialize::parser::{EvaluableWithoutVariables, Parser},
    },
    systems,
    test_utils::scenario::Scenario,
};
use serde_json::Value;
use strum::IntoEnumIterator;

/// The boxes a dropped feature or a held spell may wait for; `none` is one no
/// box brings.
const BOXES: &[&str] = &[
    "new-trades",
    "wings",
    "summons",
    "godmother",
    "climb-and-jump",
    "hide-and-stealth",
    "long-tail",
    "none",
];

/// The SRD classes core has no file for yet, each landed by its own New trades
/// pull request.
const AWAITED: &[&str] = &[];

/// The highest level each class's test fixture is built for.
const FIXTURE_LEVELS: &[(&str, u8)] = &[
    ("barbarian", 4),
    ("bard", 4),
    ("cleric", 4),
    ("druid", 4),
    ("fighter", 4),
    ("monk", 4),
    ("paladin", 2),
    ("ranger", 4),
    ("rogue", 4),
    ("sorcerer", 4),
    ("warlock", 4),
    ("wizard", 4),
];

/// Separates a feature from the clause of it that an account leaves out.
const QUALIFIER: &str = " / ";

fn data(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(path)
}

fn read(path: PathBuf) -> Value {
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path:?}: {e}"))
}

fn class_seed() -> Vec<Value> {
    read(data("srd-5.2.1-classes.json"))["classes"]
        .as_array()
        .unwrap()
        .clone()
}

fn spell_seed() -> Vec<Value> {
    read(data("srd-5.2.1-spells.json"))["spells"]
        .as_array()
        .unwrap()
        .clone()
}

fn strings(value: &Value) -> BTreeSet<String> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("not a list: {value}"))
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

fn as_strings<T: serde::Serialize>(items: impl IntoIterator<Item = T>) -> BTreeSet<String> {
    items
        .into_iter()
        .map(|i| {
            serde_json::to_value(i)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect()
}

/// A table cell as a count: `—` is none.
fn count(cell: &Value) -> u8 {
    match cell.as_str().unwrap() {
        "—" | "" => 0,
        n => n.parse().unwrap_or_else(|_| panic!("not a count: {n}")),
    }
}

fn registry_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../assets/registries")
}

/// Every `id` and prompt `id` in the registry files.
fn registry_ids() -> HashSet<String> {
    fn walk(dir: &PathBuf, ids: &mut HashSet<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, ids);
            } else if path.extension().is_some_and(|e| e == "json") {
                collect(&read(path), ids);
            }
        }
    }
    fn collect(value: &Value, ids: &mut HashSet<String>) {
        match value {
            Value::Object(map) => {
                if let Some(Value::String(id)) = map.get("id") {
                    ids.insert(id.clone());
                }
                map.values().for_each(|v| collect(v, ids));
            }
            Value::Array(items) => items.iter().for_each(|v| collect(v, ids)),
            _ => {}
        }
    }
    let mut ids = HashSet::new();
    walk(&registry_root(), &mut ids);
    ids
}

fn uses(resources: &ResourceMap, id: &ResourceId) -> Vec<ResourceAmount> {
    resources
        .get(id)
        .map(|budget| budget.max_uses())
        .unwrap_or_default()
}

#[test]
fn the_class_seed_holds_the_twelve_classes_at_levels_1_to_4() {
    let seed = class_seed();
    assert_eq!(seed.len(), 12);
    for class in &seed {
        let levels: Vec<u64> = class["levels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["level"].as_u64().unwrap())
            .collect();
        assert_eq!(levels, vec![1, 2, 3, 4], "{}", class["id"]);
    }
}

/// The numbers of a class that don't change with its level.
fn base_matches(class: &Class, row: &Value, name: &str) {
    assert_eq!(
        class.hit_die as u64,
        row["hit_die"].as_u64().unwrap(),
        "{name}: hit die"
    );
    assert_eq!(
        as_strings(class.saving_throw_proficiencies),
        strings(&row["saving_throws"]),
        "{name}: saving throws"
    );
    assert_eq!(
        as_strings(class.base.armor_proficiencies.iter()),
        strings(&row["armor_training"]),
        "{name}: armor training"
    );
    assert_eq!(
        as_strings(class.base.weapon_proficiencies.iter()),
        strings(&row["weapon_proficiencies"]["categories"]),
        "{name}: weapons"
    );
    assert_eq!(
        class.base.skill_prompts as u64,
        row["skills"]["choose"].as_u64().unwrap(),
        "{name}: skills to choose"
    );
    assert_eq!(
        as_strings(class.base.skill_proficiencies.iter()),
        // The Bard chooses among every skill; Initiative is one only in core
        if row["skills"]["from"] == "any" {
            as_strings(Skill::iter().filter(|skill| *skill != Skill::Initiative))
        } else {
            strings(&row["skills"]["from"])
        },
        "{name}: skills offered"
    );
}

/// Every column of one level of the class table, on a hero of that level.
fn level_matches(class: &Class, id: &ClassId, level: u8, level_row: &Value, account: &Value) {
    let name = id.id().trim_start_matches("class.");
    let what = format!("{name} {level}");
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", &format!("hero.{name}"))
        .level(level)
        .spawn();
    let world = &scenario.engine_state.world;
    let hero = scenario.entity("hero");
    let resources = systems::helpers::get_component::<ResourceMap>(world, hero);
    let book = systems::helpers::get_component::<Spellbook>(world, hero);
    let state = book
        .class_states()
        .iter()
        .find(|(key, _): &(&ClassAndSubclass, _)| key.class == *id)
        .map(|(_, state)| state);
    let rules = class.base.spellcasting.as_ref();
    let slots = rules
        .map(|r| uses(&resources, &r.spellcasting_resource))
        .unwrap_or_default();
    for (column, cell) in level_row["columns"].as_object().unwrap() {
        match column.as_str() {
            "Cantrips" => assert_eq!(
                state.map_or(0, |s| s.selections.cantrips.max_size()),
                count(cell) as usize,
                "{what}: cantrips"
            ),
            "Prepared Spells" => assert_eq!(
                state.map_or(0, |s| s
                    .selections
                    .prepared_spells
                    .max_size()
                    .max(s.selections.learned_spells.max_size())),
                count(cell) as usize,
                "{what}: prepared spells"
            ),
            tiered if tiered.starts_with("Spell Slots ") => {
                let tier: u8 = tiered["Spell Slots ".len()..].parse().unwrap();
                let have = slots
                    .iter()
                    .find_map(|a| match a {
                        ResourceAmount::Tiered { tier: t, amount } if *t == tier => Some(*amount),
                        _ => None,
                    })
                    .unwrap_or(0);
                assert_eq!(have, count(cell), "{what}: level {tier} slots");
            }
            "Spell Slots" | "Slot Level" => pact_slots_match(&slots, column, cell, &what),
            other => {
                let carrier = &account["columns"][other];
                let what = format!("{what}: {other}");
                carried_column_matches(class, level, &resources, carrier, cell, &what);
            }
        }
    }
}

/// Pact Magic: all its slots are of one level.
fn pact_slots_match(slots: &[ResourceAmount], column: &str, cell: &Value, what: &str) {
    let pact: Vec<(u8, u8)> = slots
        .iter()
        .filter_map(|a| match a {
            ResourceAmount::Tiered { tier, amount } if *amount > 0 => Some((*tier, *amount)),
            _ => None,
        })
        .collect();
    assert_eq!(pact.len(), 1, "{what}: pact slots {pact:?}");
    let (tier, amount) = pact[0];
    let want = count(cell);
    if column == "Spell Slots" {
        assert_eq!(amount, want, "{what}: pact slots");
    } else {
        assert_eq!(tier, want, "{what}: pact slot level");
    }
}

/// A column of the class's own, against what its account says carries it.
fn carried_column_matches(
    class: &Class,
    level: u8,
    resources: &ResourceMap,
    carrier: &Value,
    cell: &Value,
    what: &str,
) {
    if let Some(choice) = carrier["choice"].as_str() {
        // The picks of a class choice by this level, e.g. the Warlock's
        // Eldritch Invocations
        let picks: u8 = class
            .base
            .prompts_by_level
            .iter()
            .filter(|(at, _)| **at <= level)
            .flat_map(|(_, prompts)| prompts.iter())
            .filter_map(|prompt| match prompt {
                LevelUpPrompt::Choice(spec) if spec.id == choice => Some(spec.picks),
                _ => None,
            })
            .sum();
        assert_eq!(picks, count(cell), "{what}");
    } else if let Some(resource) = carrier["resource"].as_str() {
        let resource: ResourceId = resource.parse().unwrap();
        let have: u8 = uses(resources, &resource)
            .into_iter()
            .map(|a| match a {
                ResourceAmount::Flat(n) => n,
                ResourceAmount::Tiered { amount, .. } => amount,
            })
            .sum();
        assert_eq!(have, count(cell), "{what}");
    } else {
        assert!(
            carrier["effect"].is_string()
                || carrier["dropped"]
                    .as_str()
                    .is_some_and(|b| BOXES.contains(&b)),
            "{what} has no carrier in the account"
        );
    }
}

/// K1: each class in core has the numbers of its seed row; the classes core
/// lacks are exactly the awaited ones.
#[test]
fn class_tables_match_the_srd() {
    let mut missing = Vec::new();
    for row in class_seed() {
        let name = row["id"].as_str().unwrap();
        let id = ClassId::new("nat20_core", format!("class.{name}"));
        let Some(class) = ClassesRegistry::get(&id) else {
            missing.push(name.to_string());
            continue;
        };
        base_matches(class, &row, name);

        let account = read(data(&format!("classes/{name}.test.json")));
        let top = FIXTURE_LEVELS
            .iter()
            .find(|(c, _)| *c == name)
            .unwrap_or_else(|| panic!("{name}: no fixture level"))
            .1;
        for level_row in row["levels"].as_array().unwrap() {
            let level = level_row["level"].as_u64().unwrap() as u8;
            if level > top {
                continue;
            }
            level_matches(class, &id, level, level_row, &account);
        }
    }
    assert_eq!(missing, AWAITED, "the classes core lacks");
}

/// K2: every feature of a class in core, and of its subclass, is carried,
/// told, or dropped with its box.
#[test]
fn every_class_feature_is_accounted_for() {
    let ids = registry_ids();
    for row in class_seed() {
        let name = row["id"].as_str().unwrap();
        let id = ClassId::new("nat20_core", format!("class.{name}"));
        if ClassesRegistry::get(&id).is_none() {
            assert!(!data(&format!("classes/{name}.test.json")).exists());
            continue;
        }
        let account = read(data(&format!("classes/{name}.test.json")));
        assert_eq!(account["source"], name);
        let mut features: BTreeSet<String> = BTreeSet::new();
        for level in row["levels"].as_array().unwrap() {
            features.extend(strings(&level["features"]));
        }
        for names in row["subclass"]["features"].as_object().unwrap().values() {
            features.extend(strings(names));
        }
        let entries = account["entries"].as_object().unwrap();
        let told = account["told"].as_object().unwrap();
        let dropped = account["dropped"].as_object().unwrap();
        let mut accounted: BTreeSet<String> = BTreeSet::new();
        for (feature, carrier) in entries {
            let carrier = carrier.as_str().unwrap();
            assert!(
                carrier == "spellcasting" || ids.contains(carrier),
                "{name}: {feature} is carried by {carrier}, which the registry lacks"
            );
            accounted.insert(feature.clone());
        }
        accounted.extend(told.keys().cloned());
        for (key, reason) in dropped {
            let reason = reason.as_str().unwrap();
            assert!(BOXES.contains(&reason), "{name}: {key} waits on {reason}");
            match key.split_once(QUALIFIER) {
                Some((feature, _)) => assert!(
                    entries.contains_key(feature),
                    "{name}: {key} drops a clause of a feature it doesn't carry"
                ),
                None => {
                    accounted.insert(key.clone());
                }
            }
        }
        for feature in &features {
            assert!(
                accounted.contains(feature),
                "{name}: {feature} is not in the account"
            );
        }
        for feature in &accounted {
            assert!(
                features.contains(feature),
                "{name}: the account names {feature}, which the seed row lacks"
            );
        }
        let columns = account["columns"].as_object().unwrap();
        for column in columns.keys() {
            assert!(
                row["levels"][0]["columns"].get(column).is_some(),
                "{name}: the account's column {column} is not in the table"
            );
        }
    }
}

fn spell_files() -> BTreeMap<String, Value> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(registry_root().join("spells")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "json") {
            let spell = read(path);
            let id = spell["id"].as_str().unwrap().to_string();
            let id = id.strip_prefix("nat20_core::spell.").unwrap().to_string();
            files.insert(id, spell);
        }
    }
    files
}

fn spell_account() -> Value {
    read(data("spells.test.json"))
}

/// A range in feet: `Touch` is 5, `Self (15-foot Cone)` 15, `Self` none.
fn feet(range: &str) -> Option<u64> {
    if range == "Touch" {
        return Some(5);
    }
    let digits: String = range
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// The dice a spell's file rolls as damage or healing, cast at the spell's own level by a
/// character of level 1.
fn base_dice(id: &str, spell: &Value) -> BTreeSet<String> {
    let text = spell.to_string();
    ["\"damage\":\"", "\"healing\":\""]
        .iter()
        .flat_map(|key| text.match_indices(key))
        .filter_map(|(at, key)| {
            let rest = &text[at + key.len()..];
            let roll = rest[..rest.find('"')?].split(';').next()?;
            // The dice alone, without the modifier added to them; a weapon's own damage
            // (True Strike) has none
            let die = roll.find("d")?;
            let size = roll[die + 1..].split(' ').next()?;
            let level = spell["base_level"].as_u64().unwrap().to_string();
            size.parse::<u32>().is_ok().then(|| {
                roll[..die + 1 + size.len()]
                    .replace("spell_level", &level)
                    .replace("character_level", "1")
            })
        })
        .map(|roll| {
            Parser::new(&roll)
                .parse_dice_expression()
                .ok()
                .and_then(|dice| dice.evaluate_without_variables().ok())
                .unwrap_or_else(|| panic!("{id}: what does {roll} roll?"))
                .to_string()
        })
        .collect()
}

/// S1: every spell core has of levels 0 to 2 has its seed row's numbers.
#[test]
fn core_spells_match_the_spell_seed() {
    let seed: BTreeMap<String, Value> = spell_seed()
        .into_iter()
        .map(|s| (s["id"].as_str().unwrap().to_string(), s))
        .collect();
    assert_eq!(seed.len(), 141);
    let not_srd = strings(&spell_account()["not_srd"]);
    for (id, spell) in spell_files() {
        if spell["base_level"].as_u64().unwrap() > 2 || not_srd.contains(&id) {
            continue;
        }
        let row = seed
            .get(&id)
            .unwrap_or_else(|| panic!("{id} is in core but not in the seed"));
        assert_eq!(spell["base_level"], row["level"], "{id}: level");
        assert_eq!(spell["school"], row["school"], "{id}: school");
        let flags = strings(&spell["flags"]);
        assert_eq!(
            flags.contains("concentration"),
            row["concentration"].as_bool().unwrap(),
            "{id}: Concentration"
        );
        assert_eq!(
            flags.contains("ritual"),
            row["ritual"].as_bool().unwrap(),
            "{id}: Ritual"
        );
        let cost: Vec<&String> = spell["resource_cost"].as_object().unwrap().keys().collect();
        let casting = row["casting_time"].as_str().unwrap();
        let expected = match casting {
            "Action" => "nat20_core::resource.action",
            "Bonus Action" => "nat20_core::resource.bonus_action",
            "Reaction" => "nat20_core::resource.reaction",
            // Core has no casting time in minutes or hours: such a spell costs
            // an action, so it can't be cast as a bonus action or reaction
            _ => "nat20_core::resource.action",
        };
        assert!(
            cost.iter().any(|c| c.as_str() == expected),
            "{id}: cast with {cost:?}, the SRD says {casting}"
        );
        if let (Some(core), Some(srd)) = (
            spell["targeting"]["range"].as_str().and_then(feet),
            feet(row["range"].as_str().unwrap()),
        ) {
            assert_eq!(core, srd, "{id}: range");
        }
        for dice in base_dice(&id, &spell) {
            assert!(
                strings(&row["dice"]).contains(&dice),
                "{id}: rolls {dice}, the SRD's dice are {}",
                row["dice"]
            );
        }
        let text = spell.to_string();
        let saves: BTreeSet<String> = text
            .match_indices("\"saving_throw\":\"")
            .filter_map(|(at, m)| {
                let rest = &text[at + m.len()..];
                let value = &rest[..rest.find('"')?];
                Some(value.rsplit(';').next()?.to_string())
            })
            .collect();
        for save in &saves {
            assert!(
                strings(&row["saving_throws"]).contains(save),
                "{id}: a {save} save, the SRD's are {}",
                row["saving_throws"]
            );
        }
    }
}

/// S2: every landed spell is on the list of every class in core its row names.
#[test]
fn every_landed_spell_is_on_its_classes_lists() {
    let files = spell_files();
    for row in spell_seed() {
        let id = row["id"].as_str().unwrap();
        if !files.contains_key(id) {
            continue;
        }
        for class in strings(&row["classes"]) {
            let Some(class) =
                ClassesRegistry::get(&ClassId::new("nat20_core", format!("class.{class}")))
            else {
                continue;
            };
            let list = &class
                .base
                .spellcasting
                .as_ref()
                .unwrap_or_else(|| panic!("{} casts no spells", class.id))
                .spell_list;
            assert!(
                list.iter().any(|s| s.id() == format!("spell.{id}")),
                "{id} is not on the {} list",
                class.id
            );
        }
    }
}

/// S3: every seed row is landed or held with its box, and never both.
#[test]
fn every_seed_spell_is_landed_or_held() {
    let files = spell_files();
    let account = spell_account();
    let held = account["held"].as_object().unwrap();
    let names: BTreeSet<String> = spell_seed()
        .iter()
        .map(|s| s["name"].as_str().unwrap().to_string())
        .collect();
    for name in held.keys() {
        assert!(names.contains(name), "{name} is held but not in the seed");
    }
    for row in spell_seed() {
        let id = row["id"].as_str().unwrap();
        let name = row["name"].as_str().unwrap();
        match (files.contains_key(id), held.get(name)) {
            (true, None) => {}
            (false, Some(reason)) => {
                let reason = reason.as_str().unwrap();
                assert!(BOXES.contains(&reason), "{name} waits on {reason}");
            }
            (true, Some(_)) => panic!("{name} is landed and still held"),
            (false, None) => panic!("{name} is neither landed nor held"),
        }
    }
}

/// The feats' choices from a class's spell list: the choice, the class whose list it offers
/// (`None` for any class's), the spells' level, and whether only Rituals. The same table as
/// `CHOICES` in `tests/data/gen_spell_choices.py`, which writes them.
const SPELL_CHOICES: &[(&str, Option<&str>, u64, bool)] = &[
    (
        "choice.divine_order.thaumaturge.cantrip",
        Some("cleric"),
        0,
        false,
    ),
    ("choice.blessed_warrior.cantrips", Some("cleric"), 0, false),
    ("choice.druidic_warrior.cantrips", Some("druid"), 0, false),
    (
        "choice.magic_initiate.cleric.cantrips",
        Some("cleric"),
        0,
        false,
    ),
    (
        "choice.magic_initiate.cleric.spell",
        Some("cleric"),
        1,
        false,
    ),
    (
        "choice.magic_initiate.druid.cantrips",
        Some("druid"),
        0,
        false,
    ),
    ("choice.magic_initiate.druid.spell", Some("druid"), 1, false),
    (
        "choice.magic_initiate.wizard.cantrips",
        Some("wizard"),
        0,
        false,
    ),
    (
        "choice.magic_initiate.wizard.spell",
        Some("wizard"),
        1,
        false,
    ),
    (
        "choice.primal_order.magician.cantrip",
        Some("druid"),
        0,
        false,
    ),
    ("choice.warlock.pact_of_the_tome.cantrips", None, 0, false),
    ("choice.warlock.pact_of_the_tome.rituals", None, 1, true),
];

/// S4: a feat that lets its holder choose from a class's spell list offers every spell core
/// has on it.
#[test]
fn every_choice_from_a_class_spell_list_offers_the_whole_list() {
    let files = spell_files();
    let mut found = BTreeSet::new();
    for feat in FeatsRegistry::keys() {
        let feat = FeatsRegistry::get(feat).unwrap();
        for prompt in feat.prompts() {
            let LevelUpPrompt::Choice(choice) = prompt else {
                continue;
            };
            let Some((id, of_class, level, ritual)) = SPELL_CHOICES
                .iter()
                .find(|(id, ..)| *id == choice.id.as_str())
            else {
                assert!(
                    !choice
                        .options
                        .iter()
                        .any(|item| matches!(item, ChoiceItem::Spell(..))),
                    "{} offers spells and is not in SPELL_CHOICES",
                    choice.id
                );
                continue;
            };
            found.insert(*id);
            let offered: BTreeSet<String> = choice
                .options
                .iter()
                .filter_map(|item| match item {
                    ChoiceItem::Spell(spell, _) => Some(spell.id().to_string()),
                    _ => None,
                })
                .collect();
            let listed: BTreeSet<String> = spell_seed()
                .iter()
                .filter(|row| {
                    row["level"] == *level
                        && (!ritual || row["ritual"] == true)
                        && of_class.is_none_or(|class| strings(&row["classes"]).contains(class))
                        && files.contains_key(row["id"].as_str().unwrap())
                })
                .map(|row| format!("spell.{}", row["id"].as_str().unwrap()))
                .collect();
            assert_eq!(
                offered, listed,
                "{id}: run core/tests/data/gen_spell_choices.py"
            );
        }
    }
    let known: BTreeSet<&str> = SPELL_CHOICES.iter().map(|(id, ..)| *id).collect();
    assert_eq!(found, known);
}
