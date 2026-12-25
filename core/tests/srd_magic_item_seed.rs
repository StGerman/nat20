//! Core's magic items against the SRD 5.2.1 (nat20-table's Things design, rules
//! M1 and M2, checks I2 to I5). The seed `tests/data/srd-5.2.1-magic-items.json`
//! (written by `gen_magic_item_seed.py`) holds every Common and Uncommon magic
//! item: its rarity, attunement, charges and what it regains. Each row is in
//! core with an account in `tests/data/items/<id>.test.json`, waits for its
//! task row (`NOT_YET`), or is `held` for another box.
//!
//! A family (the +1 weapon, shield and ammunition, Adamantine and Mithral
//! Armor) has one member per base in `assets/registries/items/magic/`, written
//! by `gen_magic_families.py`. A member names its base, restates what it does
//! not change and changes only what the magic does.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    str::FromStr,
};

use nat20_core::{
    components::{
        actions::action::ActionContext,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::AttackSource,
        items::{
            equipment::{slots::EquipmentSlot, weapon::WeaponKind},
            money::MonetaryValue,
        },
        modifier::{FlatModifiable, Modifiable},
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::Scenario,
};
use serde_json::Value;

/// Seed rows core does not hold yet, with the task row that brings them.
const NOT_YET: &[(&str, &str)] = &[
    ("Gloves of Missile Snaring", "ITM-11"),
    ("Periapt of Health", "ITM-11"),
    ("Ring of Warmth", "ITM-11"),
    ("Bead of Nourishment", "ITM-12"),
    ("Dust of Sneezing and Choking", "ITM-12"),
    ("Gem of Brightness", "ITM-12"),
    ("Javelin of Lightning", "ITM-12"),
    ("Lantern of Revealing", "ITM-12"),
    ("Pearl of Power", "ITM-12"),
    ("Philter of Love", "ITM-12"),
    ("Potion of Giant Strength (hill)", "ITM-12"),
    ("Potion of Healing (greater)", "ITM-12"),
    ("Potion of Poison", "ITM-12"),
    ("Potion of Resistance", "ITM-12"),
    ("Amulet of Proof against Detection and Location", "ITM-13"),
    ("Bag of Holding", "ITM-13"),
    ("Decanter of Endless Water", "ITM-13"),
    ("Dust of Dryness", "ITM-13"),
    ("Efficient Quiver", "ITM-13"),
    ("Feather Token (Tree)", "ITM-13"),
    ("Goggles of Night", "ITM-13"),
    ("Immovable Rod", "ITM-13"),
    ("Oil of Slipperiness", "ITM-13"),
    ("Potion of Water Breathing", "ITM-13"),
    ("Ring of Mind Shielding", "ITM-13"),
    ("Rope of Climbing", "ITM-13"),
    ("Sending Stones", "ITM-13"),
    ("Wand of Magic Detection", "ITM-13"),
    ("Wand of Secrets", "ITM-13"),
    ("Eyes of Charming", "ITM-14"),
    ("Hat of Disguise", "ITM-14"),
    ("Helm of Comprehending Languages", "ITM-14"),
    ("Medallion of Thoughts", "ITM-14"),
    ("Potion of Animal Friendship", "ITM-14"),
];

/// Seed rows whose core id is not the one their name makes.
const IDS: &[(&str, &str)] = &[
    ("Stone of Good Luck (Luckstone)", "stone_of_good_luck"),
    ("Potion of Healing (greater)", "potion_of_greater_healing"),
    (
        "Potion of Giant Strength (hill)",
        "potion_of_hill_giant_strength",
    ),
    (
        "Wand of the War Mage, +1, +2, or +3",
        "wand_of_the_war_mage_plus_1",
    ),
];

/// The families and the account each has, by seed name.
const FAMILIES: &[(&str, &str)] = &[
    ("Weapon, +1, +2, or +3", "weapon_plus_1"),
    ("Shield, +1, +2, or +3", "shield_plus_1"),
    ("Ammunition, +1, +2, or +3", "ammunition_plus_1"),
    ("Adamantine Armor", "adamantine_armor"),
    ("Mithral Armor", "mithral_armor"),
    ("Weapon of Warning", "weapon_of_warning"),
    ("Spell Scroll (Cantrip)", "spell_scroll_cantrip"),
    ("Spell Scroll (Level 1)", "spell_scroll_level_1"),
    ("Spell Scroll (Level 2)", "spell_scroll_level_2"),
    ("Spell Scroll (Level 3)", "spell_scroll_level_3"),
];

/// Seed rows that cast once and wait for the next dawn, which core keeps as one
/// charge that comes back at dawn: the SRD gives them no charges
const ONCE_A_DAY: &[&str] = &["Circlet of Blasting"];

const UNCOMMON_CP: u64 = 400 * 100;
const STEALTH: &str = "nat20_core::effect.item.armor_stealth_disadvantage";
const ADAMANTINE: &str = "nat20_core::effect.item.adamantine_armor";
const WARNING: &str = "nat20_core::effect.item.weapon_of_warning";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap())
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn seed() -> Vec<Value> {
    read(&root().join("tests/data/srd-5.2.1-magic-items.json"))["items"]
        .as_array()
        .unwrap()
        .clone()
}

fn equipment_seed() -> Value {
    read(&root().join("tests/data/srd-5.2.1-equipment.json"))
}

/// A seed name as core's id, as the equipment seed makes it: "Lantern, Hooded"
/// is `hooded_lantern`
fn item_id(name: &str) -> String {
    if let Some((_, id)) = IDS.iter().find(|(row, _)| *row == name) {
        return id.to_string();
    }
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

/// Every item file of core's, by its file name, wherever it is under `items/`
fn item_files() -> BTreeMap<String, Value> {
    fn walk(directory: &Path, files: &mut BTreeMap<String, Value>) {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, files);
            } else if path.extension().is_some_and(|ext| ext == "json") {
                let id = path.file_stem().unwrap().to_str().unwrap().to_string();
                files.insert(id, read(&path));
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(&root().join("../assets/registries/items"), &mut files);
    files
}

fn magic_files() -> BTreeMap<String, Value> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(root().join("../assets/registries/items/magic")).unwrap() {
        let path = entry.unwrap().path();
        let id = path.file_stem().unwrap().to_str().unwrap().to_string();
        files.insert(id, read(&path));
    }
    files
}

/// The item's own block: a plain item is one, anything else holds one under `item`
fn block(data: &Value) -> &Value {
    data.get("item").unwrap_or(data)
}

fn copper(value: &Value) -> u64 {
    MonetaryValue::from_str(value.as_str().unwrap())
        .unwrap()
        .total_in_copper()
}

/// A file with its own block and comment set aside, to compare a member with its base
/// (nothing is left of a plain item, which is all block)
fn body(data: &Value) -> Value {
    if data.get("item").is_none() {
        return Value::Object(Default::default());
    }
    let mut data = data.clone();
    let object = data.as_object_mut().unwrap();
    object.remove("_comment");
    object.remove("item");
    data
}

/// A seed row's attunement as core writes it: none, `any`, `spellcaster`
fn attunement(seed: &Value) -> Value {
    match seed {
        Value::Bool(true) => Value::from("any"),
        Value::String(by) if by == "by a Spellcaster" => Value::from("spellcaster"),
        Value::String(by) => panic!("attunement {by}: no form in core yet"),
        _ => Value::Null,
    }
}

fn accounts() -> BTreeMap<String, Value> {
    let mut accounts = BTreeMap::new();
    for entry in fs::read_dir(root().join("tests/data/items")).unwrap() {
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

#[test]
fn magic_items_match_the_srd() {
    let files = item_files();
    let accounts = accounts();
    let mut errors = Vec::new();
    let mut landed = 0;
    let names: BTreeSet<String> = seed()
        .iter()
        .map(|row| row["name"].as_str().unwrap().to_string())
        .collect();
    for (name, task) in NOT_YET {
        if !names.contains(*name) {
            errors.push(format!("{name} ({task}): on NOT_YET, not in the seed"));
        }
    }
    for row in seed() {
        let name = row["name"].as_str().unwrap();
        let not_yet = NOT_YET.iter().find(|(row_name, _)| *row_name == name);
        let family = FAMILIES.iter().find(|(row_name, _)| *row_name == name);
        if let Some(held) = row.get("held") {
            if not_yet.is_some() || family.is_some() {
                errors.push(format!(
                    "{name}: held for {held} and on NOT_YET or a family"
                ));
            }
            if files.contains_key(&item_id(name)) {
                errors.push(format!(
                    "{name}: in core, so drop `held` in a PR of its own"
                ));
            }
            continue;
        }
        let account = match family {
            Some((_, account)) => account.to_string(),
            None => item_id(name),
        };
        let file = files.get(&item_id(name));
        match (family.is_some() || file.is_some(), not_yet) {
            (true, Some((_, task))) => {
                errors.push(format!("{name}: in core, so drop it from NOT_YET ({task})"));
            }
            (false, None) => errors.push(format!("{name}: no file and no task row")),
            (false, Some(_)) => continue,
            (true, None) => landed += 1,
        }
        match accounts.get(&account) {
            Some(found) if found["source"] == name => {}
            Some(found) => errors.push(format!("{account}: accounts for {}", found["source"])),
            None => errors.push(format!(
                "{name}: no account tests/data/items/{account}.test.json"
            )),
        }
        if let Some(file) = file
            && ONCE_A_DAY.contains(&name)
        {
            let charges = &block(file)["charges"];
            if row["charges"] != Value::Null
                || charges["max"] != 1
                || charges["regain_at_dawn"] != "all"
            {
                errors.push(format!(
                    "{name}: once a day is one charge back at dawn, and no SRD charges"
                ));
            }
        } else if let Some(file) = file {
            let charges = &block(file)["charges"];
            for (seed_field, field) in [
                ("charges", "max"),
                ("regains_at_dawn", "regain_at_dawn"),
                ("last_charge_destroyed_on", "last_charge_destroyed_on"),
            ] {
                if row[seed_field] != charges[field] {
                    errors.push(format!(
                        "{name}: {field} {} in core, {seed_field} {} in the SRD",
                        charges[field], row[seed_field]
                    ));
                }
            }
        }
        if let Some(file) = file
            && attunement(&row["attunement"]) != block(file)["attunement"]
        {
            errors.push(format!(
                "{name}: attunement {} in core, {} in the SRD",
                block(file)["attunement"],
                row["attunement"]
            ));
        }
        if let Some(file) = file
            && block(file)["rarity"] != row["rarity"]
        {
            errors.push(format!(
                "{name}: rarity {} in core, {} in the SRD",
                block(file)["rarity"],
                row["rarity"]
            ));
        }
    }
    for (id, account) in &accounts {
        let source = account["source"].as_str().unwrap_or("");
        if !names.contains(source) {
            errors.push(format!("{id}: accounts for {source}, which is no seed row"));
        }
        for part in ["carried", "dropped"] {
            for (clause, carrier) in account[part].as_object().unwrap() {
                if carrier.as_str().is_none_or(str::is_empty) {
                    errors.push(format!("{id}: {part} \"{clause}\" names nothing"));
                }
            }
        }
    }
    assert!(
        errors.is_empty(),
        "{} magic item errors:\n{}",
        errors.len(),
        errors.join("\n")
    );
    assert!(landed >= 6, "only {landed} seed rows landed");
}

#[test]
fn every_seed_row_is_common_or_uncommon_and_held_names_a_box() {
    let held: Vec<String> = seed()
        .iter()
        .filter_map(|row| {
            row.get("held")
                .map(|held| held.as_str().unwrap().to_string())
        })
        .collect();
    for row in seed() {
        let rarity = row["rarity"].as_str().unwrap();
        assert!(
            rarity == "common" || rarity == "uncommon",
            "{}: {rarity}",
            row["name"]
        );
    }
    assert!(held.iter().all(|held| !held.is_empty()));
    // The scope's 23 and three kinds of Rarity Varies items its recount left out
    assert_eq!(held.len(), 26, "{held:?}");
}

/// Each family's expected members: id, base id and what the magic changes
fn expected_members() -> BTreeMap<String, (String, &'static str)> {
    let seed = equipment_seed();
    let mut members = BTreeMap::new();
    for row in seed["weapons"].as_array().unwrap() {
        let base = item_id(row["name"].as_str().unwrap());
        members.insert(format!("{base}_plus_1"), (base.clone(), "weapon"));
        members.insert(format!("{base}_of_warning"), (base, "warning"));
    }
    for row in seed["armor"].as_array().unwrap() {
        let name = row["name"].as_str().unwrap();
        let base = item_id(name);
        match row["category"].as_str().unwrap() {
            "shield" => {
                members.insert(format!("{base}_plus_1"), (base, "shield"));
            }
            "medium" | "heavy" if name != "Hide Armor" => {
                members.insert(format!("adamantine_{base}"), (base.clone(), "adamantine"));
                members.insert(format!("mithral_{base}"), (base, "mithral"));
            }
            _ => {}
        }
    }
    for row in seed["ammunition"].as_array().unwrap() {
        let base = item_id(row["name"].as_str().unwrap());
        let piece = match base.as_str() {
            "arrows" => "arrow",
            "bolts" => "bolt",
            "firearm_bullets" => "firearm_bullet",
            "sling_bullets" => "sling_bullet",
            "needles" => "needle",
            other => panic!("ammunition {other} has no piece"),
        };
        members.insert(format!("{piece}_plus_1"), (base, "ammunition"));
    }
    members
}

#[test]
fn each_family_has_one_member_per_base_that_agrees_with_it() {
    let files = item_files();
    let members = magic_files();
    let expected = expected_members();
    let mut errors = Vec::new();
    let found: BTreeSet<&String> = members.keys().collect();
    let wanted: BTreeSet<&String> = expected.keys().collect();
    for missing in wanted.difference(&found) {
        errors.push(format!(
            "{missing}: a base with no member (run gen_magic_families.py)"
        ));
    }
    for stray in found.difference(&wanted) {
        errors.push(format!("{stray}: in items/magic/ and no family's member"));
    }
    let equipment = equipment_seed();
    let ammunition: BTreeMap<String, &Value> = equipment["ammunition"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (item_id(row["name"].as_str().unwrap()), row))
        .collect();
    for (id, (base_id, family)) in &expected {
        let (Some(member), Some(base)) = (members.get(id), files.get(base_id)) else {
            continue;
        };
        let (own, base_own) = (block(member), block(base));
        let mut differ = |what: &str| errors.push(format!("{id}: {what} differs from {base_id}"));
        if own["base"] != format!("nat20_core::item.{base_id}") {
            differ("`base`");
        }
        if own["id"] != format!("nat20_core::item.{id}") || own["rarity"] != "uncommon" {
            differ("id or rarity");
        }
        let (mut expected_body, mut weight, mut cost) = (
            body(base),
            base_own["weight"].clone(),
            copper(&base_own["value"]),
        );
        match *family {
            "weapon" => {
                let properties = expected_body["properties"].as_array_mut().unwrap();
                properties.push("Enchantment +1".into());
                properties.sort_by_key(|p| p.as_str().unwrap().to_string());
            }
            "shield" => {
                let bonus = expected_body["armor_class_bonus"].as_i64().unwrap();
                expected_body["armor_class_bonus"] = (bonus + 1).into();
            }
            "adamantine" => expected_body["effects"]
                .as_array_mut()
                .unwrap()
                .push(ADAMANTINE.into()),
            "warning" => {
                let effects = expected_body
                    .as_object_mut()
                    .unwrap()
                    .entry("effects")
                    .or_insert_with(|| Value::Array(Vec::new()));
                effects.as_array_mut().unwrap().push(WARNING.into());
                if own["attunement"] != "any" {
                    differ("attunement");
                }
            }
            "mithral" => expected_body["effects"]
                .as_array_mut()
                .unwrap()
                .retain(|effect| effect != STEALTH),
            "ammunition" => {
                let row = ammunition[base_id];
                let amount = row["amount"].as_u64().unwrap();
                // Rounded up to a whole ounce: core weighs in whole numbers
                let ounces = row["weight_oz"].as_u64().unwrap().div_ceil(amount);
                weight = format!("{ounces} oz").into();
                cost = row["cost_cp"].as_u64().unwrap() / amount;
            }
            other => panic!("family {other}"),
        }
        if body(member) != expected_body {
            differ("what the magic does not change");
        }
        if own["weight"] != weight {
            differ("weight");
        }
        if copper(&own["value"]) != UNCOMMON_CP + cost {
            differ("value (400 GP plus the base's cost)");
        }
    }
    assert!(
        errors.is_empty(),
        "{} family errors:\n{}",
        errors.len(),
        errors.join("\n")
    );
}

/// A Fighter beside a goblin, with its loadout's weapons and armour taken off
fn fighter_and_goblin() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .probe("fighter")
        .unequip(&EquipmentSlot::MeleeMainHand)
        .unequip(&EquipmentSlot::MeleeOffHand)
        .unequip(&EquipmentSlot::RangedMainHand)
        .unequip(&EquipmentSlot::Armor);
    scenario
}

/// The least the fighter's main-hand attack roll adds, and the least its damage deals
fn melee_numbers(scenario: &mut Scenario) -> (i32, i32) {
    let attack = scenario
        .probe("fighter")
        .preview_attack_roll(
            "goblin",
            "action.melee_attack",
            EquipmentSlot::MeleeMainHand,
        )
        .modifiers()
        .min();
    let fighter = scenario.entity("fighter");
    let damage = systems::loadout::loadout(&scenario.engine_state.world, fighter)
        .damage_roll_from_context(
            &scenario.engine_state.world,
            fighter,
            &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand),
        )
        .components[0]
        .modifiers()
        .min();
    (attack, damage)
}

#[test]
fn a_plus_1_weapon_adds_one_to_attack_and_damage() {
    let mut scenario = fighter_and_goblin();
    scenario.probe("fighter").equip("item.longsword");
    let (attack, damage) = melee_numbers(&mut scenario);

    let mut scenario = fighter_and_goblin();
    scenario.probe("fighter").equip("item.longsword_plus_1");
    assert_eq!(melee_numbers(&mut scenario), (attack + 1, damage + 1));
}

#[test]
fn a_plus_1_shield_adds_one_to_the_shields_armor_class() {
    let armor_class = |shield: &str| {
        let mut scenario = fighter_and_goblin();
        scenario.probe("fighter").equip(shield);
        systems::loadout::armor_class(&scenario.engine_state, scenario.entity("fighter"))
            .modifiers()
            .total()
    };
    assert_eq!(
        armor_class("item.shield_plus_1"),
        armor_class("item.shield") + 1
    );
}

#[test]
fn mithral_armor_has_no_disadvantage_on_stealth() {
    let stealth_mode = |armor: &str| {
        let mut scenario = fighter_and_goblin();
        scenario.probe("fighter").equip(armor);
        let fighter = scenario.entity("fighter");
        systems::effects::effects(&scenario.engine_state.world, fighter)
            .iter()
            .any(|(_, effect)| effect.effect_id.to_string() == STEALTH)
    };
    assert!(stealth_mode("item.chain_mail"));
    assert!(!stealth_mode("item.mithral_chain_mail"));
    // The rest of the suit is chain mail's
    let mut scenario = fighter_and_goblin();
    scenario.probe("fighter").equip("item.mithral_chain_mail");
    let armor_class =
        systems::loadout::armor_class(&scenario.engine_state, scenario.entity("fighter"));
    assert_eq!(armor_class.modifiers().total(), 16);
}

/// The outcome of the goblin's attack on the fighter, made a Critical Hit
fn forced_critical_on_fighter(armor: &str) -> Option<D20CheckOutcome> {
    let mut scenario = fighter_and_goblin();
    scenario.probe("fighter").equip(armor);
    let (goblin, fighter) = (scenario.entity("goblin"), scenario.entity("fighter"));
    let kind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
    let mut check = nat20_core::components::d20::D20Check::new(kind, None);
    check.set_forced_outcome(
        nat20_core::components::modifier::ModifierSource::Custom("test".into()),
        D20CheckOutcome::CriticalSuccess,
    );
    let event = systems::d20::check_attack(
        &mut scenario.engine_state,
        goblin,
        fighter,
        AttackSource::Weapon(WeaponKind::Melee),
        check,
    );
    match event.kind {
        EventKind::D20CheckPerformed { result, .. } => result.outcome,
        other => panic!("not an attack roll: {other:?}"),
    }
}

#[test]
fn adamantine_armor_turns_a_critical_hit_into_a_normal_hit() {
    assert_eq!(
        forced_critical_on_fighter("item.chain_mail"),
        Some(D20CheckOutcome::CriticalSuccess)
    );
    assert_eq!(
        forced_critical_on_fighter("item.adamantine_chain_mail"),
        Some(D20CheckOutcome::Success)
    );
}

/// Spell files that are a step of another spell, with no scroll of their own
/// (`NOT_A_SPELL` in `gen_spell_scrolls.py`)
const NOT_A_SPELL: &[&str] = &["hex_reapply"];

/// The Spell Scroll table's row for a level: save DC, attack bonus, rarity
fn scroll_row(level: u64) -> (u64, u64, &'static str) {
    match level {
        0 | 1 => (13, 5, "common"),
        2 => (13, 5, "uncommon"),
        3 => (15, 7, "uncommon"),
        _ => unreachable!("no scroll above level 3 in tier 1"),
    }
}

/// The Spell Scroll family: one scroll for each spell of levels 0 to 3 in the
/// registry, casting it at its level with the Spell Scroll table's save DC and
/// attack bonus, for a creature with the spell on its list, used up by the cast
/// (rules I4, Sc1)
#[test]
fn every_spell_up_to_level_3_has_its_scroll() {
    let mut spells = BTreeMap::new();
    for entry in fs::read_dir(root().join("../assets/registries/spells")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let spell = read(&path);
        let key = path.file_stem().unwrap().to_str().unwrap().to_string();
        let level = spell["base_level"].as_u64().unwrap();
        if level <= 3 && !NOT_A_SPELL.contains(&key.as_str()) {
            spells.insert(key, level);
        }
    }
    let mut scrolls = BTreeMap::new();
    for entry in fs::read_dir(root().join("../assets/registries/items/scrolls")).unwrap() {
        let path = entry.unwrap().path();
        let id = path.file_stem().unwrap().to_str().unwrap().to_string();
        scrolls.insert(id, read(&path));
    }
    let mut errors = Vec::new();
    for (key, level) in &spells {
        let id = format!("spell_scroll_{key}");
        let Some(scroll) = scrolls.remove(&id) else {
            errors.push(format!("{key}: no scroll (run gen_spell_scrolls.py)"));
            continue;
        };
        let entries = scroll["spells"].as_array().unwrap();
        let entry = &entries[0];
        let (save_dc, attack_bonus, rarity) = scroll_row(*level);
        let agrees = entries.len() == 1
            && scroll["id"] == format!("nat20_core::item.{id}")
            && scroll["rarity"] == rarity
            && entry["spell"] == format!("nat20_core::spell.{key}")
            && entry["level"] == *level
            && entry["save_dc"] == save_dc
            && entry["attack_bonus"] == attack_bonus
            && entry["spell_list_only"] == true
            && entry["used_up"] == true;
        if !agrees {
            errors.push(format!(
                "{id}: differs from the family (run gen_spell_scrolls.py)"
            ));
        }
    }
    for stray in scrolls.keys() {
        errors.push(format!("{stray}: in items/scrolls/ and no spell's scroll"));
    }
    assert!(
        errors.is_empty(),
        "{} scroll errors:\n{}",
        errors.len(),
        errors.join("\n")
    );
    assert!(spells.len() >= 40, "only {} spells", spells.len());
}
