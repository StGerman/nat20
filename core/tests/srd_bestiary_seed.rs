//! The SRD seed (`tests/data/srd-5.2.1-monsters.json`) checked against
//! itself, and every monster block accounted for against it (nat20-table's
//! SRD bestiary design, rules B2 to B4 and B7).
//!
//! A block's account is its own file, `tests/data/monsters/<id>.test.json`:
//! `source` names its seed row, `entries` maps each entry name of that row
//! (trait, action, bonus action, reaction) to the item, effect or action that
//! carries it, and `dropped` maps an entry, other speed, sense, damage modifier
//! or condition immunity that the block leaves out to the box that will bring
//! it. A `dropped` key `<entry> / <clause>` names a part of a carried entry that
//! the block leaves out (`"Nimble Escape / Hide": "walls"`): its entry must
//! be carried and its reason a box. Registry files carry no field for this.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::PathBuf,
};

use nat20_core::{
    components::id::MonsterId,
    registry::{registry::MonstersRegistry, serialize::monster::MonsterDefinition},
    test_utils::fixtures,
};
use serde_json::Value;

/// Upstream's own block files get no account file; their account lives here,
/// so this fork adds no difference from upstream to them.
/// Block id -> (seed row, entries, dropped).
#[allow(clippy::type_complexity)]
const UPSTREAM_BLOCKS: &[(&str, &str, &[(&str, &str)], &[(&str, &str)])] = &[
    (
        "goblin_boss",
        "goblin-boss",
        &[
            ("Multiattack", "nat20_core::effect.extra_attack"),
            ("Scimitar", "nat20_core::item.scimitar"),
            ("Shortbow", "nat20_core::item.shortbow"),
            ("Nimble Escape", "nat20_core::effect.monster.nimble_escape"),
            (
                "Redirect Attack",
                "nat20_core::action.monster.redirect_attack",
            ),
            ("Darkvision", "nat20_core::effect.senses.darkvision_60"),
        ],
        &[("Nimble Escape / Hide", "walls")],
    ),
    (
        "goblin_minion",
        "goblin-minion",
        &[
            ("Dagger", "nat20_core::item.dagger"),
            ("Nimble Escape", "nat20_core::action.monster.nimble_escape"),
            ("Darkvision", "nat20_core::effect.senses.darkvision_60"),
        ],
        &[("Nimble Escape / Hide", "walls")],
    ),
    (
        "goblin_warrior",
        "goblin-warrior",
        &[
            ("Scimitar", "nat20_core::item.scimitar"),
            ("Shortbow", "nat20_core::item.shortbow"),
            ("Nimble Escape", "nat20_core::effect.monster.nimble_escape"),
            ("Darkvision", "nat20_core::effect.senses.darkvision_60"),
        ],
        &[("Nimble Escape / Hide", "walls")],
    ),
];

/// Blocks with no row in the seed: ours, the A5E Faerie, and the SRD's Otherworldly Steed, which
/// stands with its spell and has one file for each creature type (its account is `riding.rs`).
const NOT_IN_SEED: &[&str] = &[
    "faerie",
    "goblin_tank",
    "otherworldly_steed_celestial",
    "otherworldly_steed_fey",
    "otherworldly_steed_fiend",
    "training_dummy",
];

/// The boxes a dropped entry may wait for; `none` is one no box brings.
const BOXES: &[&str] = &[
    "own-hero",
    "wings",
    "water",
    "new-trades",
    "walls",
    "godmother",
    "none",
];

/// Separates an entry from the clause of it that an account leaves out.
const QUALIFIER: &str = " / ";

/// The rules' XP for each Challenge Rating in the seed; at CR 0 the SRD gives
/// 0 or 10.
const EXPERIENCE: &[(&str, &[u64])] = &[
    ("0", &[0, 10]),
    ("1/8", &[25]),
    ("1/4", &[50]),
    ("1/2", &[100]),
    ("1", &[200]),
    ("2", &[450]),
    ("3", &[700]),
    ("4", &[1100]),
    ("5", &[1800]),
    ("6", &[2300]),
    ("7", &[2900]),
    ("8", &[3900]),
];

const ABILITY_OF_SKILL: &[(&str, &str)] = &[
    ("acrobatics", "dexterity"),
    ("animal_handling", "wisdom"),
    ("arcana", "intelligence"),
    ("athletics", "strength"),
    ("deception", "charisma"),
    ("history", "intelligence"),
    ("insight", "wisdom"),
    ("intimidation", "charisma"),
    ("investigation", "intelligence"),
    ("medicine", "wisdom"),
    ("nature", "intelligence"),
    ("perception", "wisdom"),
    ("performance", "charisma"),
    ("persuasion", "charisma"),
    ("religion", "intelligence"),
    ("sleight_of_hand", "dexterity"),
    ("stealth", "dexterity"),
    ("survival", "wisdom"),
];

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

fn seed_rows() -> Vec<Value> {
    let text = fs::read_to_string(data_dir().join("srd-5.2.1-monsters.json")).unwrap();
    let seed: Value = serde_json::from_str(&text).unwrap();
    seed["monsters"].as_array().unwrap().clone()
}

/// A block's account: its seed row, carried entries and dropped entries.
struct Account {
    source: String,
    entries: BTreeMap<String, String>,
    dropped: BTreeMap<String, String>,
}

fn account_files() -> BTreeMap<String, Account> {
    let mut accounts = BTreeMap::new();
    for file in fs::read_dir(data_dir().join("monsters")).unwrap() {
        let path = file.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        let block = name
            .strip_suffix(".test.json")
            .unwrap_or_else(|| panic!("{name}: an account file is named <id>.test.json"));
        let value: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let map = |field: &str| -> BTreeMap<String, String> {
            value[field]
                .as_object()
                .unwrap_or_else(|| panic!("{name}: `{field}` is an object"))
                .iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
                .collect()
        };
        accounts.insert(
            block.to_string(),
            Account {
                source: value["source"].as_str().unwrap().to_string(),
                entries: map("entries"),
                dropped: map("dropped"),
            },
        );
    }
    accounts
}

fn accounts() -> BTreeMap<String, Account> {
    let mut accounts = account_files();
    for (block, source, entries, dropped) in UPSTREAM_BLOCKS {
        let collect = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        let previous = accounts.insert(
            block.to_string(),
            Account {
                source: source.to_string(),
                entries: collect(entries),
                dropped: collect(dropped),
            },
        );
        assert!(
            previous.is_none(),
            "{block}: upstream's block has an account file and a map entry"
        );
    }
    accounts
}

fn title(snake: &str) -> String {
    snake
        .split('_')
        .map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn modifier(score: i64) -> i64 {
    (score - 10).div_euclid(2)
}

/// `2d8 + 2` -> (2, 8, 2); `1d4 - 1` -> (1, 4, -1).
fn hit_dice(text: &str) -> Option<(i64, i64, i64)> {
    let text = text.replace(' ', "");
    let (count, rest) = text.split_once('d')?;
    let (sides, flat) = match rest.find(['+', '-']) {
        Some(at) => (&rest[..at], rest[at..].trim_start_matches('+')),
        None => (rest, "0"),
    };
    Some((count.parse().ok()?, sides.parse().ok()?, flat.parse().ok()?))
}

#[test]
fn the_seed_agrees_with_itself() {
    // Skill bonuses read on the official page that no multiple of the
    // Proficiency Bonus gives: the block carries them as stated (the Giant
    // Frog's Stealth +4 with Dex +1 and PB +2 is proficiency and a stated +1).
    const STATED_SKILLS: &[(&str, &str, i64)] = &[("Giant Frog", "stealth", 4)];
    let experience: HashMap<&str, &[u64]> = EXPERIENCE.iter().copied().collect();
    let ability_of_skill: HashMap<&str, &str> = ABILITY_OF_SKILL.iter().copied().collect();
    let mut failures = Vec::new();
    let rows = seed_rows();
    assert!(!rows.is_empty());

    for row in &rows {
        let name = row["name"].as_str().unwrap();
        if row.get("abilities").is_none() {
            // A row the export could not be read for holds no numbers.
            assert!(row.get("held").is_some(), "{name}: no numbers and not held");
            continue;
        }
        if row["held"]
            .as_str()
            .is_some_and(|reason| reason.contains("self-check fails"))
        {
            // Held until someone reads the official page (gen_seed.py).
            continue;
        }
        let score = |ability: &str| row["abilities"][ability].as_i64().unwrap();
        let proficiency_bonus = row["proficiency_bonus"].as_i64().unwrap();

        let (count, sides, flat) = hit_dice(row["hit_dice"].as_str().unwrap())
            .unwrap_or_else(|| panic!("{name}: hit dice"));
        let constitution = modifier(score("constitution"));
        if flat != count * constitution {
            failures.push(format!(
                "{name} hit_dice: flat part {flat} is not {count} x CON modifier {constitution}"
            ));
        }
        let average = (count * (sides + 1) / 2 + flat).max(1);
        if row["hit_points"].as_i64().unwrap() != average {
            failures.push(format!(
                "{name} hit_points: {} is not the average {average} of the hit dice",
                row["hit_points"]
            ));
        }

        let bonus_fits = |bonus: i64, ability_modifier: i64| {
            (0..=2).any(|times| bonus == ability_modifier + times * proficiency_bonus)
        };
        for (ability, bonus) in row["saving_throws"].as_object().unwrap() {
            let bonus = bonus.as_i64().unwrap();
            if !bonus_fits(bonus, modifier(score(ability))) {
                failures.push(format!(
                    "{name} saving_throws.{ability}: {bonus} is not the modifier plus 0, 1 or 2 x PB"
                ));
            }
        }
        for (skill, bonus) in row["skills"].as_object().unwrap() {
            let bonus = bonus.as_i64().unwrap();
            let Some(ability) = ability_of_skill.get(skill.as_str()) else {
                failures.push(format!("{name} skills.{skill}: not a skill"));
                continue;
            };
            if !bonus_fits(bonus, modifier(score(ability)))
                && !STATED_SKILLS.contains(&(name, skill.as_str(), bonus))
            {
                failures.push(format!(
                    "{name} skills.{skill}: {bonus} is not the modifier plus 0, 1 or 2 x PB"
                ));
            }
        }

        let challenge_rating = row["challenge_rating"].as_str().unwrap();
        let xp = row["experience"].as_u64().unwrap();
        match experience.get(challenge_rating) {
            Some(allowed) if allowed.contains(&xp) => {}
            _ => failures.push(format!(
                "{name} experience: {xp} does not follow CR {challenge_rating}"
            )),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The self-check's own modifier rule: each modifier follows its score.
#[test]
fn modifiers_follow_their_scores() {
    for (score, expected) in [
        (1, -5),
        (3, -4),
        (8, -1),
        (9, -1),
        (10, 0),
        (11, 0),
        (15, 2),
        (30, 10),
    ] {
        assert_eq!(modifier(score), expected, "score {score}");
    }
}

/// The ids a block reaches: its gear, effects and actions, the conditions it is
/// immune to and its `spellcasting`.
fn reachable(definition: &MonsterDefinition) -> Vec<String> {
    definition
        .gear
        .iter()
        .map(ToString::to_string)
        .chain(definition.effects.iter().map(ToString::to_string))
        .chain(definition.actions.iter().map(ToString::to_string))
        // A condition immunity is carried by the block's own list (ENG-56).
        .chain(
            definition
                .condition_immunities
                .iter()
                .map(|word| format!("condition_immunities.{word}")),
        )
        .chain(
            definition
                .spellcasting
                .iter()
                .map(|_| "spellcasting".to_string()),
        )
        .chain(definition.fly_speed.iter().map(|_| "fly_speed".to_string()))
        .collect()
}

/// Every name of a seed row that needs an account: its entries, and every other
/// speed, sense, damage modifier and condition immunity (B4).
fn names(row: &Value) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for section in [
        "traits",
        "actions",
        "bonus_actions",
        "reactions",
        "legendary_actions",
    ] {
        for entry in row[section].as_array().unwrap() {
            names.push(entry.as_str().unwrap().to_string());
        }
    }
    for speed in row["other_speeds"].as_object().unwrap().keys() {
        names.push(format!("{} Speed", title(speed)));
    }
    for sense in row["senses"].as_object().unwrap().keys() {
        names.push(title(sense));
    }
    for (field, label) in [
        ("damage_resistances", "Resistance"),
        ("damage_immunities", "Immunity"),
        ("damage_vulnerabilities", "Vulnerability"),
        ("condition_immunities", "Immunity"),
    ] {
        for word in row[field].as_array().unwrap() {
            names.push(format!("{label}: {}", title(word.as_str().unwrap())));
        }
    }
    names
}

/// B3: every entry name is carried by an id the block reaches, or dropped.
fn entries_are_carried(
    block: &str,
    account: &Account,
    names: &[String],
    reachable: &[String],
    failures: &mut Vec<String>,
) {
    for name in names {
        match (account.entries.get(name), account.dropped.get(name)) {
            (Some(_), Some(_)) => failures.push(format!("{block}: {name} is carried and dropped")),
            (None, None) => {
                failures.push(format!("{block}: {name} is neither carried nor dropped"))
            }
            (Some(carrier), None) => {
                if !reachable.contains(carrier) {
                    failures.push(format!(
                        "{block}: {name}'s carrier {carrier} is not in the block's gear, effects or actions"
                    ));
                }
            }
            (None, Some(destination)) => {
                if !BOXES.contains(&destination.as_str()) {
                    failures.push(format!(
                        "{block}: {name} is dropped to {destination}, not a box"
                    ));
                }
            }
        }
    }
}

/// A qualified omission: a clause of a carried entry, left out to a box.
fn omissions_are_qualified(
    block: &str,
    account: &Account,
    names: &[String],
    failures: &mut Vec<String>,
) {
    for (key, destination) in &account.dropped {
        let Some((entry, clause)) = key.split_once(QUALIFIER) else {
            continue;
        };
        if clause.trim().is_empty() {
            failures.push(format!("{block}: {key} names no clause"));
        }
        if !names.iter().any(|name| name == entry) {
            failures.push(format!(
                "{block}: {key}'s entry {entry} is not in seed row {}",
                account.source
            ));
        } else if !account.entries.contains_key(entry) {
            failures.push(format!(
                "{block}: {key} qualifies {entry}, which the block does not carry"
            ));
        }
        if !BOXES.contains(&destination.as_str()) {
            failures.push(format!(
                "{block}: {key} is dropped to {destination}, not a box"
            ));
        }
    }
}

/// B7: every seed row is landed or held with a reason.
fn rows_are_landed_or_held(
    rows: &HashMap<String, Value>,
    accounts: &BTreeMap<String, Account>,
    failures: &mut Vec<String>,
) {
    for (id, row) in rows {
        let landed = accounts.values().any(|account| &account.source == id);
        match row.get("held").and_then(Value::as_str) {
            Some(reason) if reason.trim().is_empty() => {
                failures.push(format!("{id}: held with no reason"))
            }
            Some(_) if landed => failures.push(format!("{id}: landed and held")),
            Some(_) => {}
            None if landed => {}
            None => failures.push(format!("{id}: neither landed nor held")),
        }
    }
}

#[test]
fn every_block_is_accounted_for() {
    // Loads the registry.
    let _engine_state = fixtures::engine::engine_state();
    let rows: HashMap<String, Value> = seed_rows()
        .into_iter()
        .map(|row| (row["id"].as_str().unwrap().to_string(), row))
        .collect();
    let accounts = accounts();
    let mut failures = Vec::new();

    let mut blocks: Vec<&MonsterId> = MonstersRegistry::keys().collect();
    blocks.sort_by_key(|id| id.to_string());
    let block_ids: Vec<String> = blocks
        .iter()
        .map(|id| id.id().trim_start_matches("monster.").to_string())
        .collect();
    for (id, block) in blocks.iter().zip(&block_ids) {
        if NOT_IN_SEED.contains(&block.as_str()) {
            assert!(
                !accounts.contains_key(block),
                "{block}: on the list with no seed row and accounted for"
            );
            continue;
        }
        // B2: an account file, a map entry or the short list.
        let Some(account) = accounts.get(block) else {
            failures.push(format!(
                "{block}: no account file tests/data/monsters/{block}.test.json"
            ));
            continue;
        };
        let Some(row) = rows.get(&account.source) else {
            failures.push(format!(
                "{block}: source {} is not a seed row",
                account.source
            ));
            continue;
        };
        if row.get("held").is_some() {
            failures.push(format!("{block}: its seed row {} is held", account.source));
        }
        let definition = MonstersRegistry::get(id).unwrap();
        let reachable = reachable(definition);
        let names = names(row);
        entries_are_carried(block, account, &names, &reachable, &mut failures);
        omissions_are_qualified(block, account, &names, &mut failures);
        for name in account.entries.keys().chain(
            account
                .dropped
                .keys()
                .filter(|key| !key.contains(QUALIFIER)),
        ) {
            if !names.contains(name) {
                failures.push(format!(
                    "{block}: {name} is not in seed row {}",
                    account.source
                ));
            }
        }
    }
    for block in accounts.keys() {
        if !block_ids.contains(block) {
            failures.push(format!("{block}: accounted for but not a block"));
        }
    }

    rows_are_landed_or_held(&rows, &accounts, &mut failures);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
