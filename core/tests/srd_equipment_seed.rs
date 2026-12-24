//! The SRD equipment seed (`tests/data/srd-5.2.1-equipment.json`) against the
//! registry: every weapon, armour, piece of gear, ammunition, focus, pack and
//! tool core holds has the SRD 5.2.1's cost and weight, and its weapon,
//! armour, pack or tool numbers (nat20-table's Things design, rule I2). A seed
//! row core does not hold yet names the row that brings it (rule I5), and
//! nothing in that list is held already, so the list only shrinks.

use std::{collections::BTreeSet, fs, path::PathBuf, str::FromStr};

use nat20_core::{
    components::{
        id::ItemId,
        items::{inventory::ItemInstance, money::MonetaryValue},
    },
    registry::registry::ItemsRegistry,
    test_utils::fixtures,
};
use serde_json::Value;

/// Seed rows core does not hold yet, with the task row that brings them.
const NOT_YET: &[(&str, &str)] = &[
    ("Barrel", "ITM-10"),
    ("Basket", "ITM-10"),
    ("Block and Tackle", "ITM-10"),
    ("Bottle, Glass", "ITM-10"),
    ("Bucket", "ITM-10"),
    ("Chain", "ITM-10"),
    ("Climber's Kit", "ITM-10"),
    ("Component Pouch", "ITM-10"),
    ("Flask", "ITM-10"),
    ("Grappling Hook", "ITM-10"),
    ("Jug", "ITM-10"),
    ("Ladder", "ITM-10"),
    ("Lock", "ITM-10"),
    ("Magnifying Glass", "ITM-10"),
    ("Map", "ITM-10"),
    ("Pole", "ITM-10"),
    ("Pot, Iron", "ITM-10"),
    ("Ram, Portable", "ITM-10"),
    ("Sack", "ITM-10"),
    ("Shovel", "ITM-10"),
    ("Signal Whistle", "ITM-10"),
    ("Spikes, Iron", "ITM-10"),
    ("Spyglass", "ITM-10"),
    ("String", "ITM-10"),
    ("Tent", "ITM-10"),
    ("Vial", "ITM-10"),
];

/// Gear rows that name a family, whose members are the rows of their own table
/// (ammunition, focuses).
const FAMILIES: &[&str] = &["Ammunition", "Arcane Focus", "Druidic Focus", "Holy Symbol"];

/// Gear rows that name the Spell Scroll family: one scroll per spell of the
/// level, in `items/scrolls/` (`gen_spell_scrolls.py`; `srd_magic_item_seed.rs`
/// checks there is one for every spell)
const SCROLLS: &[(&str, u64)] = &[("Spell Scroll (Cantrip)", 0), ("Spell Scroll (Level 1)", 1)];

/// The scrolls of spells of `level`, by id
fn scrolls(level: u64) -> Vec<(String, Value)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../assets/registries/items/scrolls");
    let mut scrolls = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let data: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        if data["spells"][0]["level"].as_u64() == Some(level) {
            let id = path.file_stem().unwrap().to_str().unwrap().to_string();
            scrolls.push((id, data));
        }
    }
    scrolls
}

/// Items of core's that are no SRD equipment row, and why.
const NOT_IN_SEED: &[(&str, &str)] = &[
    (
        "crossbow",
        "upstream's test item, the Bandit's Light Crossbow (KNOWN-UPSTREAM-BUGS.md)",
    ),
    (
        "spellbook",
        "a Wizard's class item; the SRD gives it no cost",
    ),
];

fn seed() -> Value {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/srd-5.2.1-equipment.json");
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// A seed name as core's id: "Lantern, Hooded" is `hooded_lantern`.
fn item_id(name: &str) -> String {
    let words: Vec<&str> = name.split(", ").collect();
    let name = words.into_iter().rev().collect::<Vec<_>>().join(" ");
    let mut id = String::new();
    for c in name.to_lowercase().replace('\'', "").chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c);
        } else if !id.ends_with('_') {
            id.push('_');
        }
    }
    id.trim_matches('_').to_string()
}

fn file(id: &str) -> Option<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../assets/registries/items")
        .join(format!("{id}.json"));
    fs::read_to_string(path)
        .ok()
        .map(|text| serde_json::from_str(&text).unwrap())
}

/// The item's own block: a plain item is one, anything else holds one under `item`
fn item_block(data: &Value) -> &Value {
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

/// "Thrown (6.096 / 18.288 m)" as feet, "Thrown 20/60"
fn in_feet(property: &str) -> String {
    let Some((name, rest)) = property.split_once(" (") else {
        return property.to_string();
    };
    let rest = rest.trim_end_matches(')');
    if !rest.ends_with(" m") {
        return property.to_string();
    }
    let feet: Vec<String> = rest
        .trim_end_matches(" m")
        .split('/')
        .map(|m| format!("{}", (m.trim().parse::<f64>().unwrap() / 0.3048).round()))
        .collect();
    format!("{name} {}", feet.join("/"))
}

/// The seed's properties as core writes them: "Ammunition (Range 80/320; Arrow)"
/// is Ammunition and Range 80/320; a Ranged weapon that is thrown has its range
/// as Range too; a Lance is Two-Handed whether mounted or not.
fn seed_properties(row: &Value) -> BTreeSet<String> {
    let ranged = row["kind"] == "ranged";
    let mut out = BTreeSet::new();
    for property in row["properties"].as_array().unwrap() {
        let property = property.as_str().unwrap();
        if let Some(rest) = property.strip_prefix("Ammunition (Range ") {
            out.insert("Ammunition".to_string());
            out.insert(format!("Range {}", rest.split(';').next().unwrap()));
        } else if let Some(rest) = property.strip_prefix("Thrown (Range ") {
            let range = rest.trim_end_matches(')');
            out.insert(format!("Thrown {range}"));
            if ranged {
                out.insert(format!("Range {range}"));
            }
        } else if property == "Two-Handed (unless mounted)" {
            out.insert("Two-Handed".to_string());
        } else {
            out.insert(property.to_string());
        }
    }
    out
}

fn check_cost_and_weight(errors: &mut Vec<String>, row: &Value, id: &str, data: &Value) {
    let block = item_block(data);
    if let Some(cost) = row["cost_cp"].as_u64() {
        let ours = copper(block["value"].as_str().unwrap());
        if ours != cost {
            errors.push(format!("{id}: cost {ours} cp, SRD {cost} cp"));
        }
    }
    if let Some(weight) = row["weight_oz"].as_u64() {
        let ours = ounces(block["weight"].as_str().unwrap());
        if ours != weight {
            errors.push(format!("{id}: weight {ours} oz, SRD {weight} oz"));
        }
    }
}

/// Every seed row as (name, core id, row, what kind of row).
fn rows(seed: &Value) -> Vec<(String, String, Value, &'static str)> {
    let mut rows = Vec::new();
    for (key, kind) in [
        ("weapons", "weapon"),
        ("armor", "armor"),
        ("gear", "gear"),
        ("packs", "pack"),
        ("ammunition", "gear"),
    ] {
        for row in seed[key].as_array().unwrap() {
            let name = row["name"].as_str().unwrap().to_string();
            rows.push((name.clone(), item_id(&name), row.clone(), kind));
        }
    }
    for row in seed["focuses"].as_array().unwrap() {
        let name = row["name"].as_str().unwrap();
        let family = match row["kind"].as_str().unwrap() {
            "arcane" => "arcane_focus",
            "druidic" => "druidic_focus",
            _ => "holy_symbol",
        };
        rows.push((
            format!("{name} ({family})"),
            format!("{family}_{}", item_id(name)),
            row.clone(),
            "focus",
        ));
    }
    for row in seed["tools"].as_array().unwrap() {
        let name = row["name"].as_str().unwrap();
        match row["variants"].as_array() {
            Some(variants) => {
                for variant in variants {
                    let mut tool = row.clone();
                    tool["cost_cp"] = variant["cost_cp"].clone();
                    tool["weight_oz"] = variant["weight_oz"].clone();
                    let variant_name = variant["name"].as_str().unwrap();
                    let id = if row["group"] == "gaming_set" {
                        format!("gaming_set_{}", item_id(variant_name))
                    } else {
                        item_id(variant_name)
                    };
                    rows.push((format!("{name} ({variant_name})"), id, tool, "tool"));
                }
            }
            None => rows.push((name.to_string(), item_id(name), row.clone(), "tool")),
        }
    }
    rows
}

#[test]
fn equipment_matches_the_srd() {
    let _ = fixtures::engine::engine_state();
    let seed = seed();
    let mut errors = Vec::new();
    let mut landed = 0;

    for (name, id, row, kind) in rows(&seed) {
        if FAMILIES.contains(&name.as_str()) {
            continue;
        }
        if let Some((_, level)) = SCROLLS.iter().find(|(row, _)| *row == name) {
            let members = scrolls(*level);
            if members.is_empty() {
                errors.push(format!("{name}: no scroll in `items/scrolls/`"));
            }
            for (id, data) in &members {
                check_cost_and_weight(&mut errors, &row, id, data);
            }
            landed += 1;
            continue;
        }
        // The SRD's Light Crossbow sits beside upstream's `crossbow`
        let id = if id == "crossbow" {
            "light_crossbow".to_string()
        } else {
            id
        };
        let not_yet = NOT_YET.iter().find(|(row_name, _)| *row_name == name);
        let Some(data) = file(&id) else {
            if not_yet.is_none() {
                errors.push(format!(
                    "{name}: no `items/{id}.json` and no row that brings it"
                ));
            }
            continue;
        };
        if let Some((_, task)) = not_yet {
            errors.push(format!(
                "{name}: `items/{id}.json` is in, so drop it from NOT_YET ({task})"
            ));
        }
        landed += 1;

        let item = ItemsRegistry::get(&ItemId::new("nat20_core", &format!("item.{id}")))
            .unwrap_or_else(|| panic!("`item.{id}` has a file but is not in the registry"));
        check_cost_and_weight(&mut errors, &row, &id, &data);

        match kind {
            "weapon" => {
                assert!(matches!(item, ItemInstance::Weapon(_)), "{id} is no weapon");
                for field in ["category", "kind"] {
                    if data[field] != row[field] {
                        errors.push(format!("{id}: {field} {}, SRD {}", data[field], row[field]));
                    }
                }
                let damage = &data["damage"][0];
                if damage != &row["damage"] {
                    errors.push(format!("{id}: damage {damage}, SRD {}", row["damage"]));
                }
                let ours: BTreeSet<String> = data["properties"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|p| in_feet(p.as_str().unwrap()))
                    .collect();
                if ours != seed_properties(&row) {
                    errors.push(format!(
                        "{id}: properties {ours:?}, SRD {:?}",
                        seed_properties(&row)
                    ));
                }
            }
            "armor" if row["category"] == "shield" => {
                assert!(matches!(item, ItemInstance::Shield(_)), "{id} is no shield");
                if data["armor_class_bonus"] != row["armor_class_bonus"] {
                    errors.push(format!("{id}: Armor Class bonus differs"));
                }
            }
            "armor" => {
                assert!(matches!(item, ItemInstance::Armor(_)), "{id} is no armour");
                if data["armor_class"] != row["armor_class"]
                    || data["armor_type"] != row["category"]
                {
                    errors.push(format!("{id}: Armor Class or category differs"));
                }
                let dexterity = match &data["dexterity_bonus"] {
                    Value::String(unlimited) => unlimited.clone(),
                    limited => match limited["limited"].as_u64().unwrap() {
                        0 => "none".to_string(),
                        max => max.to_string(),
                    },
                };
                if dexterity != row["dexterity"].to_string().trim_matches('"') {
                    errors.push(format!(
                        "{id}: Dexterity {dexterity}, SRD {}",
                        row["dexterity"]
                    ));
                }
                let stealth =
                    data["effects"].as_array().unwrap().iter().any(|effect| {
                        effect == "nat20_core::effect.item.armor_stealth_disadvantage"
                    });
                if Some(stealth) != row["stealth_disadvantage"].as_bool() {
                    errors.push(format!("{id}: Stealth Disadvantage differs"));
                }
                // The Strength column (Chain Mail's Str 13) has no field in core
                // yet: heavy armour never slows a weak wearer. The seed keeps it.
            }
            "pack" => {
                let ItemInstance::Pack(pack) = item else {
                    panic!("{id} is no pack");
                };
                let ours: Vec<(u8, String)> = pack
                    .contents
                    .iter()
                    .map(|(count, item)| (*count, item.to_string()))
                    .collect();
                let srd: Vec<(u8, String)> = row["contents"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|pair| {
                        (
                            pair[0].as_u64().unwrap() as u8,
                            format!("nat20_core::item.{}", item_id(pair[1].as_str().unwrap())),
                        )
                    })
                    .collect();
                if ours != srd {
                    errors.push(format!("{id}: contents {ours:?}, SRD {srd:?}"));
                }
            }
            "tool" => {
                let ItemInstance::Tool(tool) = item else {
                    panic!("{id} is no tool");
                };
                if tool.ability.to_string().to_lowercase() != row["ability"].as_str().unwrap() {
                    errors.push(format!(
                        "{id}: ability {}, SRD {}",
                        tool.ability, row["ability"]
                    ));
                }
                let dcs: Vec<u64> = tool.utilize.iter().map(|u| u.dc as u64).collect();
                let srd: Vec<u64> = row["utilize"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|u| u["dc"].as_u64().unwrap())
                    .collect();
                if dcs != srd {
                    errors.push(format!("{id}: Utilize DCs {dcs:?}, SRD {srd:?}"));
                }
                let group = serde_json::to_value(row["group"].clone()).unwrap();
                if data.get("group").cloned().unwrap_or(Value::Null) != group {
                    errors.push(format!("{id}: group differs"));
                }
            }
            _ => {}
        }
    }

    assert!(
        errors.is_empty(),
        "{} equipment errors:\n{}",
        errors.len(),
        errors.join("\n")
    );
    assert!(landed >= 150, "only {landed} seed rows landed");
}

#[test]
fn every_equipment_item_has_a_seed_row() {
    let seed = seed();
    let known: BTreeSet<String> = rows(&seed)
        .into_iter()
        .map(|(_, id, _, _)| {
            if id == "crossbow" {
                "light_crossbow".into()
            } else {
                id
            }
        })
        .collect();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../assets/registries/items");
    let mut strays = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        // `items/magic/` holds the magic-item families, which
        // `srd_magic_item_seed.rs` checks
        if path.is_dir() {
            continue;
        }
        let id = path.file_stem().unwrap().to_str().unwrap().to_string();
        let data: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let block = item_block(&data);
        // Equipment is common and found in the SRD's Equipment chapter; a monster's
        // attack or a magic item is checked by its own seed
        let rarity = block["rarity"].as_str().unwrap_or("");
        let is_gear = data.get("contents").is_some()
            || data.get("ability").is_some()
            || id.starts_with("arcane_focus_")
            || id.starts_with("druidic_focus_")
            || id.starts_with("holy_symbol_");
        if is_gear && !known.contains(&id) && !NOT_IN_SEED.iter().any(|(stray, _)| *stray == id) {
            strays.push(format!("{id} ({rarity})"));
        }
    }
    assert!(strays.is_empty(), "equipment with no seed row: {strays:?}");
}
