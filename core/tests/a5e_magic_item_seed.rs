//! The A5E magic-item seed (`tests/data/a5e-magic-items.json`) against the
//! registry: each Common and Uncommon magic item core takes from the A5E System
//! Reference Document (CC-BY-4.0, see the fork's `NOTICE.md`; nat20-table
//! decision 0152) on rules core already has (nat20-table DAT-12's batch B,
//! ITM-17) has its file in `items/a5e/`, with the A5ESRD's rarity, attunement and
//! cost and the A5E notice in its `_comment`, and an account
//! (`tests/data/a5e-magic/<id>.test.json`) of what core carries and leaves out.
//! A seed row core does not hold yet names the row that brings it, so the list
//! only shrinks; a file in `items/a5e/` with no seed row fails too.
//!
//! An A5E expertise die is a 1d4 here (nat20-table DAT-12).

extern crate nat20_core;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    str::FromStr,
};

use hecs::Entity;
use nat20_core::{
    components::{
        ability::{Ability, AbilityScore, AbilityScoreMap},
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome, D20CheckResult},
        damage::DamageType,
        dice::{DiceSet, DieSize},
        id::{ActionId, ItemId, SpellId},
        items::money::MonetaryValue,
        modifier::{ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        skill::Skill,
        time::TimeMode,
    },
    engine::engine_state::EngineState,
    registry::registry::SpellsRegistry,
    systems,
    test_utils::{
        creature_builder::CreatureBuilder,
        fixtures,
        scenario::{Operator, Scenario},
    },
};
use serde_json::Value;

/// Seed rows core does not hold yet, with the task row that brings them.
const NOT_YET: &[(&str, &str)] = &[
    ("box_of_bees", "ITM-17 part 2"),
    ("bubble_wand", "ITM-17 part 2"),
    ("draconic_diorama", "ITM-17 part 2"),
    ("enchanted_music_sheet", "ITM-17 part 2"),
    ("figurine_of_shared_affliction", "ITM-17 part 2"),
    ("flask_of_inebriation", "ITM-17 part 2"),
    ("inspiring_pahu", "ITM-17 part 2"),
    ("ivory_knights", "ITM-17 part 2"),
    ("lucky_halfling_foot", "ITM-17 part 2"),
    ("luminescent_gum", "ITM-17 part 2"),
    ("perfume_vile", "ITM-17 part 2"),
    ("satyr_boots", "ITM-17 part 2"),
    ("skeleton_key", "ITM-17 part 2"),
    ("spindle_of_spinning", "ITM-17 part 2"),
    ("unliving_rune", "ITM-17 part 2"),
];

/// A row whose items are a family: the prefix its members' ids share
const FAMILIES: &[&str] = &["cantrip_wand"];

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
    read(&root().join("tests/data/a5e-magic-items.json"))["items"]
        .as_array()
        .unwrap()
        .clone()
}

/// Every item file in `items/a5e/`, by id
fn item_files() -> BTreeMap<String, Value> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(root().join("../assets/registries/items/a5e")).unwrap() {
        let path = entry.unwrap().path();
        let id = path.file_stem().unwrap().to_str().unwrap().to_string();
        files.insert(id, read(&path));
    }
    files
}

fn accounts() -> BTreeMap<String, Value> {
    let mut accounts = BTreeMap::new();
    for entry in fs::read_dir(root().join("tests/data/a5e-magic")).unwrap() {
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

fn copper(value: &str) -> u64 {
    MonetaryValue::from_str(value).unwrap().total_in_copper()
}

/// Every file of the row: its own, or a family's members
fn files_of<'a>(id: &str, files: &'a BTreeMap<String, Value>) -> Vec<(&'a String, &'a Value)> {
    if FAMILIES.contains(&id) {
        let prefix = format!("{id}_");
        files
            .iter()
            .filter(|(file, _)| file.starts_with(&prefix))
            .collect()
    } else {
        files.iter().filter(|(file, _)| *file == id).collect()
    }
}

#[test]
fn a5e_magic_items_match_their_seed() {
    let _ = fixtures::engine::engine_state();
    let files = item_files();
    let accounts = accounts();
    let rows = seed();
    let ids: BTreeSet<String> = rows
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_string())
        .collect();
    let mut errors = Vec::new();
    let mut claimed = BTreeSet::new();
    for (id, task) in NOT_YET {
        if !ids.contains(*id) {
            errors.push(format!("{id} ({task}): on NOT_YET, not in the seed"));
        }
    }
    for row in &rows {
        let name = row["name"].as_str().unwrap();
        let id = row["id"].as_str().unwrap();
        let members = files_of(id, &files);
        let not_yet = NOT_YET.iter().any(|(row_id, _)| *row_id == id);
        if members.is_empty() {
            if !not_yet {
                errors.push(format!("{name}: no items/a5e/{id}.json and no task row"));
            }
            continue;
        }
        if not_yet {
            errors.push(format!("{name}: in core, so take it off NOT_YET"));
        }
        if !accounts.contains_key(id) {
            errors.push(format!("{name}: no tests/data/a5e-magic/{id}.test.json"));
        }
        let value = row
            .get("item_value")
            .unwrap_or(&row["cost"])
            .as_str()
            .unwrap();
        for (file, data) in members {
            claimed.insert(file.clone());
            let own = block(data);
            if own["id"] != format!("nat20_core::item.{file}") {
                errors.push(format!("{file}: id {}", own["id"]));
            }
            if own["rarity"] != row["rarity"] {
                errors.push(format!("{file}: rarity {} in core", own["rarity"]));
            }
            if own.get("attunement").is_some() != row["attunement"].as_bool().unwrap() {
                errors.push(format!("{file}: attunement differs from the A5ESRD"));
            }
            if copper(own["value"].as_str().unwrap()) != copper(value) {
                errors.push(format!(
                    "{file}: value {} in core, {value} here",
                    own["value"]
                ));
            }
            if !data["_comment"]
                .as_str()
                .is_some_and(|c| c.starts_with(NOTICE))
            {
                errors.push(format!(
                    "{file}: its _comment does not begin with the A5E notice"
                ));
            }
        }
    }
    for file in files.keys() {
        if !claimed.contains(file) {
            errors.push(format!("items/a5e/{file}.json: no seed row"));
        }
    }
    for id in accounts.keys() {
        if !ids.contains(id) {
            errors.push(format!("tests/data/a5e-magic/{id}.test.json: no seed row"));
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

/// The cantrips in the spell registry, by id
fn cantrips() -> BTreeSet<String> {
    let mut cantrips = BTreeSet::new();
    for entry in fs::read_dir(root().join("../assets/registries/spells")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let spell = read(&path);
            if spell["base_level"] == 0 {
                cantrips.insert(spell["id"].as_str().unwrap().to_string());
            }
        }
    }
    cantrips
}

#[test]
fn every_cantrip_has_its_cantrip_wand_at_will_for_its_spell_lists() {
    let files = item_files();
    let mut errors = Vec::new();
    let mut wands = BTreeSet::new();
    for (file, data) in files_of("cantrip_wand", &files) {
        let spells = data["spells"].as_array().unwrap();
        let [spell] = &spells[..] else {
            errors.push(format!("{file}: one spell, not {}", spells.len()));
            continue;
        };
        let id = spell["spell"].as_str().unwrap();
        if *file != format!("cantrip_wand_{}", id.split_once('.').unwrap().1)
            || spell["level"] != 0
            || spell.get("charges").is_some()
            || spell["spell_list_only"] != true
            || data["value"] != "500 GP"
            || data["rarity"] != "uncommon"
        {
            errors.push(format!(
                "{file}: run python3 -I core/tests/data/gen_cantrip_wands.py"
            ));
        }
        wands.insert(id.to_string());
    }
    for cantrip in cantrips().difference(&wands) {
        errors.push(format!(
            "{cantrip} has no Cantrip Wand: run python3 -I core/tests/data/gen_cantrip_wands.py"
        ));
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

fn spell_action(spell: &str) -> ActionId {
    SpellsRegistry::get(&SpellId::from(spell))
        .unwrap()
        .action()
        .id()
        .clone()
}

/// The casts of `spell` the creature has from `item`
fn casts_from(scenario: &Scenario, who: &str, spell: &str, item: &str) -> usize {
    systems::actions::all_actions(&scenario.engine_state, scenario.entity(who))
        .get(&spell_action(spell))
        .map(|casts| {
            casts
                .iter()
                .filter(|(context, _)| {
                    context
                        .spell
                        .as_ref()
                        .and_then(|spell| systems::item_spells::item_of(&spell.source))
                        == Some(&ItemId::from(item))
                })
                .count()
        })
        .unwrap_or_default()
}

fn count(scenario: &Scenario, who: &str, item: &str) -> usize {
    systems::inventory::item_count(
        &scenario.engine_state.world,
        scenario.entity(who),
        &ItemId::from(item),
    )
}

/// A Fighter and a Wizard side by side in a fight, a Goblin Warrior 6 m (about
/// 20 feet) in front of them
fn table() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .position([0.0, 0.0, 1.5], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([6.0, 0.0, 0.0], true)
        .spawn();
    scenario
}

#[test]
fn a_cantrip_wand_casts_its_cantrip_at_will_for_a_creature_with_it_on_a_list() {
    const WAND: &str = "item.cantrip_wand_fire_bolt";
    const FIRE_BOLT: &str = "spell.fire_bolt";
    let mut scenario = table();
    for who in ["fighter", "wizard"] {
        scenario.probe(who).give_item(WAND);
    }
    assert_eq!(casts_from(&scenario, "fighter", FIRE_BOLT, WAND), 0);
    assert_eq!(casts_from(&scenario, "wizard", FIRE_BOLT, WAND), 1);
    let wand = ItemId::from(WAND);
    for _ in 0..2 {
        let wand = wand.clone();
        scenario
            .act("wizard", spell_action(FIRE_BOLT))
            .context_filter(move |context, _| {
                context.spell.as_ref().is_some_and(|spell| {
                    systems::item_spells::item_of(&spell.source) == Some(&wand)
                })
            })
            .target_entity("goblin")
            .perform();
        scenario.probe("wizard").end_turn();
        scenario.probe("goblin").revive();
    }
    // At will: the wand stays, with no charges to spend
    assert_eq!(count(&scenario, "wizard", WAND), 1);
    assert_eq!(casts_from(&scenario, "wizard", FIRE_BOLT, WAND), 1);
}

fn item(id: &str) -> ItemId {
    ItemId::new("nat20_core", format!("item.{id}"))
}

/// A level 1 Wizard (Proficiency Bonus 2) with Dexterity 14, proficient with no
/// tools and not in Sleight of Hand, carrying `tools`
fn tool_user(tools: &str) -> (EngineState, Entity) {
    let mut engine_state = fixtures::engine::engine_state();
    let entity = CreatureBuilder::hero("hero.wizard")
        .level(1)
        .spawn(&mut engine_state)
        .id();
    systems::helpers::get_component_mut::<AbilityScoreMap>(&mut engine_state.world, entity).set(
        Ability::Dexterity,
        AbilityScore::new(Ability::Dexterity, 14),
    );
    systems::inventory::add_item(&mut engine_state.world, entity, item(tools));
    (engine_state, entity)
}

fn pick_a_lock(engine_state: &EngineState, entity: Entity, tools: &str) -> D20CheckResult {
    systems::tools::check_no_event(
        engine_state,
        entity,
        &item(tools),
        &D20CheckDC::Skill {
            skill: Skill::SleightOfHand,
            dc: ModifierMap::from(ModifierSource::Custom("Test lock".to_string()), 15).evaluate(),
        },
        None,
    )
    .unwrap()
}

#[test]
fn the_cunning_tools_make_their_user_proficient_and_add_1d4() {
    // Plain Thieves' Tools: Dexterity +2 only
    let (engine_state, wizard) = tool_user("thieves_tools");
    assert_eq!(
        pick_a_lock(&engine_state, wizard, "thieves_tools").total_modifier(),
        2
    );

    let (mut engine_state, wizard) = tool_user("cunning_tools");
    assert!(systems::tools::is_proficient(
        &engine_state.world,
        wizard,
        &item("cunning_tools")
    ));
    for _ in 0..20 {
        // Dexterity +2, the Proficiency Bonus +2, and 1d4
        let total = pick_a_lock(&engine_state, wizard, "cunning_tools").total_modifier();
        assert!((5..=8).contains(&total), "{total}");
    }

    // An Expertise with Thieves' Tools counts with them, as they are Thieves' Tools
    systems::tools::set_proficient(
        &mut engine_state.world,
        wizard,
        item("thieves_tools"),
        ModifierSource::Custom("Test".to_string()),
    );
    let proficiency =
        systems::tools::tool_proficiency(&engine_state.world, wizard, &item("cunning_tools"))
            .unwrap();
    assert_eq!(
        proficiency.source(),
        &ModifierSource::Custom("Test".to_string())
    );
}

/// A level 5 Fighter carrying (or wearing, if `worn`) one of `item`, out of a
/// fight
fn hero_with(item: &str, worn: bool) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario.probe("fighter").give_item(item);
    if worn {
        scenario.probe("fighter").equip(item);
    }
    let fighter = scenario.entity("fighter");
    systems::attunement::sync_carried(&mut scenario.engine_state, fighter);
    scenario
}

fn attune(scenario: &mut Scenario, item: &str) {
    let fighter = scenario.entity("fighter");
    systems::attunement::attune(&mut scenario.engine_state, fighter, &ItemId::from(item)).unwrap();
}

fn charges_left(scenario: &Scenario, item: &str) -> u32 {
    systems::charges::left(&scenario.engine_state, &ItemId::from(item)).unwrap()
}

fn d4() -> DiceSet {
    DiceSet::new(1, DieSize::D4)
}

fn check(scenario: &mut Scenario, dc: D20CheckDC) {
    scenario.probe("fighter").d20_check(&dc);
}

fn test_dc() -> nat20_core::components::modifier::ModifierMap {
    ModifierMap::from(ModifierSource::Custom("Test".to_string()), 10)
}

fn skill(skill: Skill) -> D20CheckDC {
    D20CheckDC::Skill {
        skill,
        dc: test_dc().evaluate(),
    }
}

#[test]
fn the_maternal_cameo_adds_1d4_to_saves_against_the_frightened_condition_only() {
    // The Wizard plays the Pipes of Haunting at the Fighter, who wears the cameo:
    // the tune's Wisdom save guards against Frightened
    let mut scenario = table();
    scenario.probe("fighter").give_item("item.maternal_cameo");
    scenario.probe("fighter").equip("item.maternal_cameo");
    scenario.probe("wizard").give_item("item.pipes_of_haunting");
    let wizard = scenario.entity("wizard");
    systems::attunement::sync_carried(&mut scenario.engine_state, wizard);
    scenario
        .act("wizard", "action.item.play_pipes_of_haunting")
        .target_entity("fighter")
        .perform();
    scenario.update(5.0);
    // and a plain Wisdom save, which doesn't
    check(
        &mut scenario,
        D20CheckDC::SavingThrow {
            saving_throw: SavingThrowKind::Ability(Ability::Wisdom),
            dc: test_dc().evaluate(),
        },
    );
    let source = ModifierSource::Effect("effect.item.maternal_cameo".into());
    let wisdom = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));
    scenario
        .event_filter()
        .actor("fighter")
        .d20_modifier(wisdom, source, d4())
        .assert_event_count(1);
}

#[test]
fn the_wood_woad_amulet_adds_1d4_to_the_next_ability_check_once_a_day() {
    const AMULET: &str = "item.wood_woad_amulet";
    const LISTEN: &str = "action.item.listen_to_wood_woad_amulet";
    const WHISPERS: &str = "effect.item.wood_woad_whispers";
    let mut scenario = hero_with(AMULET, true);
    attune(&mut scenario, AMULET);
    scenario.probe("fighter").act(LISTEN).perform();
    scenario.update(5.0);
    scenario.probe("fighter").assert_effect(WHISPERS);
    assert_eq!(charges_left(&scenario, AMULET), 0);

    check(&mut scenario, skill(Skill::Athletics));
    check(&mut scenario, skill(Skill::Athletics));
    let source = ModifierSource::Effect(WHISPERS.into());
    scenario
        .event_filter()
        .actor("fighter")
        .d20_modifier(D20CheckKind::Skill(Skill::Athletics), source, d4())
        .assert_event_count(1);
    assert!(!scenario.probe("fighter").has_effect(WHISPERS));

    // No charge, no whispers, until the dawn
    scenario.probe("fighter").end_turn();
    scenario.probe("fighter").assert_action_unavailable(LISTEN);
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    assert_eq!(charges_left(&scenario, AMULET), 1);
}

#[test]
fn the_wand_of_elocution_spends_a_charge_for_an_hour_of_1d4_on_four_skills() {
    const WAND: &str = "item.wand_of_elocution";
    let mut scenario = table();
    scenario.probe("wizard").give_item(WAND);
    let wizard = scenario.entity("wizard");
    systems::attunement::sync_carried(&mut scenario.engine_state, wizard);
    scenario
        .act("wizard", "action.item.touch_with_wand_of_elocution")
        .target_entity("fighter")
        .perform();
    assert_eq!(charges_left(&scenario, WAND), 4);
    scenario
        .probe("fighter")
        .assert_effect("effect.item.wand_of_elocution");
    let source = ModifierSource::Effect("effect.item.wand_of_elocution".into());
    for tested in [Skill::Deception, Skill::Persuasion, Skill::Athletics] {
        check(&mut scenario, skill(tested));
        scenario
            .event_filter()
            .actor("fighter")
            .d20_modifier(D20CheckKind::Skill(tested), source.clone(), d4())
            .assert_event_count(usize::from(tested != Skill::Athletics));
    }
}

#[test]
fn the_preserved_imps_head_spits_2d10_fire_half_on_a_dexterity_save() {
    const HEAD: &str = "item.preserved_imps_head";
    const POINT: &str = "action.item.point_preserved_imps_head";
    let dexterity = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity));
    for (outcome, range) in [
        (D20CheckOutcome::Failure, 2..=20),
        (D20CheckOutcome::Success, 1..=10),
    ] {
        let mut scenario = table();
        scenario.probe("fighter").give_item(HEAD);
        let fighter = scenario.entity("fighter");
        systems::attunement::sync_carried(&mut scenario.engine_state, fighter);
        scenario
            .probe("goblin")
            .d20_force_outcome(dexterity.clone(), outcome);
        let before = scenario.probe("goblin").max_hp();
        scenario
            .act("fighter", POINT)
            .target_entity("goblin")
            .perform();
        scenario.update(5.0);
        let dealt = before - scenario.probe("goblin").hp();
        // The goblin has 10 Hit Points: a failure may kill it outright
        assert!(
            range.contains(&dealt) || dealt == before,
            "{outcome:?}: {dealt}"
        );
        assert_eq!(count(&scenario, "fighter", HEAD), 1, "the head is kept");
    }
}

#[test]
fn a_dose_of_restorative_ointment_heals_and_ends_poisoned() {
    const OINTMENT: &str = "item.restorative_ointment";
    let mut scenario = hero_with(OINTMENT, false);
    // A Potion of Poison drunk, its Constitution save failed: Poisoned for 1 hour
    scenario.probe("fighter").give_item("item.potion_of_poison");
    scenario
        .probe("fighter")
        .d20_force_outcome(
            D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution)),
            D20CheckOutcome::Failure,
        )
        .act("action.item.drink_potion_of_poison")
        .perform();
    scenario.probe("fighter").end_turn();
    scenario
        .probe("fighter")
        .assert_effect("effect.condition.poisoned");
    let hp = scenario.probe("fighter").hp();
    scenario
        .probe("fighter")
        .damage(hp - 1, DamageType::Slashing);
    scenario
        .probe("fighter")
        .act("action.item.apply_restorative_ointment")
        .target_entity("fighter")
        .perform();
    scenario.update(5.0);
    let healed = scenario.probe("fighter").hp() - 1;
    assert!((4..=18).contains(&healed), "{healed}");
    assert!(
        !scenario
            .probe("fighter")
            .has_effect("effect.condition.poisoned")
    );
    scenario
        .probe("fighter")
        .assert_resource("resource.bonus_action", Operator::Equal(0));
    assert_eq!(
        count(&scenario, "fighter", OINTMENT),
        0,
        "the dose is used up"
    );
}

#[test]
fn the_stick_awl_hits_as_a_dagger_for_1_piercing() {
    const AWL: &str = "item.stick_awl";
    let melee = D20CheckKind::AttackRoll(nat20_core::components::damage::AttackSource::Weapon(
        nat20_core::components::items::equipment::weapon::WeaponKind::Melee,
    ));
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], true)
        .spawn();
    scenario.probe("fighter").give_item(AWL);
    scenario.probe("fighter").equip(AWL);
    let before = scenario.probe("goblin").hp();
    scenario
        .probe("fighter")
        .d20_force_outcome(melee, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(|context, _| {
            context.equipped_slot()
                == Some(
                    &nat20_core::components::items::equipment::slots::EquipmentSlot::MeleeMainHand,
                )
        })
        .target_entity("goblin")
        .perform();
    scenario.update(5.0);
    assert_eq!(before - scenario.probe("goblin").hp(), 1);
}

#[test]
fn the_tailored_suit_of_armor_is_padded_armor_that_needs_attunement_for_nothing_more() {
    let mut padded = hero_with("item.padded_armor", true);
    let mut suit = hero_with("item.tailored_suit_of_armor", true);
    assert_eq!(
        suit.probe("fighter").armor_class(),
        padded.probe("fighter").armor_class()
    );
}

#[test]
fn the_jarred_brain_shocks_for_1d6_then_gives_advantage_on_intelligence_checks() {
    const BRAIN: &str = "item.jarred_brain";
    let mut scenario = hero_with(BRAIN, false);
    let max = scenario.probe("fighter").max_hp();
    scenario
        .probe("fighter")
        .act("action.item.shock_with_jarred_brain")
        .perform();
    scenario.update(5.0);
    let taken = max - scenario.probe("fighter").hp();
    assert!((1..=6).contains(&taken), "{taken}");
    assert_eq!(charges_left(&scenario, BRAIN), 0);
    for tested in [Skill::Arcana, Skill::Investigation] {
        check(&mut scenario, skill(tested));
        scenario
            .event_filter()
            .actor("fighter")
            .d20_advantage(
                D20CheckKind::Skill(tested),
                ModifierSource::Effect("effect.item.jarred_brain".into()),
                nat20_core::components::d20::AdvantageType::Advantage,
            )
            .assert_event_count(1);
    }
}
