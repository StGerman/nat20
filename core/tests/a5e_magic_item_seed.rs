//! The A5E magic-item seed (`tests/data/a5e-magic-items.json`) against the
//! registry: each Common and Uncommon magic item core takes from the A5E System
//! Reference Document (CC-BY-4.0, see the fork's `NOTICE.md`; nat20-table
//! decision 0152), on rules core already has (nat20-table DAT-12's batch B,
//! ITM-17) or narrated (batch C, ITM-18; `a5e_narrated_magic_items.rs`), has its
//! file in `items/a5e/`, with the A5ESRD's rarity, attunement and cost and the
//! A5E notice in its `_comment`, and an account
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
    engine::{engine_state::EngineState, event::EventKind},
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
    ("ivory_knights", "ITM-19: the Message cantrip"),
    ("perfume_vile", "ITM-15: Wings' zones"),
    ("skeleton_key", "ITM-19: the Knock spell"),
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

/// The cantrips in the spell registry, by id, without the flame Produce Flame lets its
/// caster hurl, a step of that cantrip (`NOT_A_CANTRIP` in `gen_cantrip_wands.py`)
fn cantrips() -> BTreeSet<String> {
    let mut cantrips = BTreeSet::new();
    for entry in fs::read_dir(root().join("../assets/registries/spells")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let spell = read(&path);
            if spell["base_level"] == 0 && spell["id"] != "nat20_core::spell.produce_flame_hurl" {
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

/// The Fighter makes the check, succeeding on it: a failed check would wait on
/// Tactical Mind's offer, and the check would not be resolved
fn check(scenario: &mut Scenario, dc: D20CheckDC) {
    scenario
        .probe("fighter")
        .d20_force_outcome(dc.kind(), D20CheckOutcome::Success)
        .d20_check(&dc);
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

/// A level 5 Fighter carrying `item`, a Goblin Warrior 2 m (about 5 feet) in
/// front of it, out of a fight
fn beside_a_goblin(item: &str) -> Scenario {
    let mut scenario = hero_with(item, false);
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([2.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

fn save(ability: Ability) -> D20CheckKind {
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(ability))
}

#[test]
fn the_flask_of_inebriation_poisons_a_cone_until_a_constitution_save_ends_it() {
    const FLASK: &str = "item.flask_of_inebriation";
    const SPRAY: &str = "action.item.spray_flask_of_inebriation";
    const POISONED: &str = "effect.condition.poisoned";
    let mut scenario = beside_a_goblin(FLASK);
    scenario
        .probe("goblin")
        .d20_force_outcome(save(Ability::Constitution), D20CheckOutcome::Failure);
    scenario
        .act("fighter", SPRAY)
        .target_point([1.0, 0.0, 0.0])
        .perform();
    scenario.probe("goblin").assert_effect(POISONED);
    assert_eq!(charges_left(&scenario, FLASK), 1);

    // A failed repeat at the end of its turn keeps it, a success ends it
    scenario.probe("goblin").end_turn();
    scenario.probe("goblin").assert_effect(POISONED);
    scenario
        .probe("goblin")
        .d20_force_outcome(save(Ability::Constitution), D20CheckOutcome::Success);
    scenario.probe("goblin").end_turn();
    scenario.probe("goblin").assert_no_effect(POISONED);

    // One charge back at dawn, never more than two
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    assert_eq!(charges_left(&scenario, FLASK), 2);
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    assert_eq!(charges_left(&scenario, FLASK), 2);
}

#[test]
fn the_inspiring_pahu_gives_a_dying_creature_advantage_on_death_saves() {
    const PAHU: &str = "item.inspiring_pahu";
    const BEAT: &str = "action.item.beat_inspiring_pahu";
    let mut scenario = hero_with(PAHU, false);
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .position([3.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    // Only a creature with 0 Hit Points that still makes Death Saving Throws
    scenario
        .act("fighter", BEAT)
        .target_entity("wizard")
        .assert_perform_fails();
    let hp = scenario.probe("wizard").hp();
    scenario.probe("wizard").damage(hp, DamageType::Bludgeoning);
    scenario
        .act("fighter", BEAT)
        .target_entity("wizard")
        .perform();
    assert_eq!(charges_left(&scenario, PAHU), 1);
    scenario
        .probe("wizard")
        .assert_effect("effect.item.inspiring_pahu");
    scenario
        .probe("wizard")
        .d20_check(&D20CheckDC::SavingThrow {
            saving_throw: SavingThrowKind::Death,
            dc: test_dc().evaluate(),
        });
    scenario
        .event_filter()
        .actor("wizard")
        .d20_advantage(
            D20CheckKind::SavingThrow(SavingThrowKind::Death),
            ModifierSource::Effect("effect.item.inspiring_pahu".into()),
            nat20_core::components::d20::AdvantageType::Advantage,
        )
        .assert_event_count(1);
}

#[test]
fn the_spindle_of_spinning_pricks_for_1_and_puts_a_failed_strength_save_to_sleep() {
    const SPINDLE: &str = "item.spindle_of_spinning";
    const SLUMBER: &str = "effect.item.spindle_slumber";
    let melee = D20CheckKind::AttackRoll(nat20_core::components::damage::AttackSource::Weapon(
        nat20_core::components::items::equipment::weapon::WeaponKind::Melee,
    ));
    let mut scenario = beside_a_goblin(SPINDLE);
    scenario.probe("fighter").equip(SPINDLE);
    scenario
        .probe("goblin")
        .d20_force_outcome(save(Ability::Strength), D20CheckOutcome::Failure);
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
    scenario
        .probe("goblin")
        .assert_effect(SLUMBER)
        .assert_effect("effect.condition.unconscious");
    // Damage wakes the sleeper
    scenario.probe("goblin").damage(1, DamageType::Bludgeoning);
    scenario.probe("goblin").assert_no_effect(SLUMBER);
}

/// A seed whose first d20 is a 1
fn seed_of_a_1() -> u64 {
    use nat20_core::components::{d20::D20Check, rng};
    let plain = D20Check::new(D20CheckKind::Skill(Skill::Arcana), None);
    (0..10_000)
        .find(|seed| {
            rng::seed(*seed);
            plain.roll().selected_roll == 1
        })
        .expect("a seed that rolls a 1")
}

/// The dice the Fighter's last resolved check threw again (the filter gives the
/// newest event first)
fn last_rerolled(scenario: &Scenario) -> Vec<u8> {
    scenario
        .event_filter()
        .actor("fighter")
        .filter()
        .iter()
        .find_map(|event| match &event.kind {
            nat20_core::engine::event::EventKind::D20CheckResolved { result, .. } => {
                Some(result.rerolled.clone())
            }
            _ => None,
        })
        .expect("a d20 check")
}

#[test]
fn the_lucky_halfling_foot_rerolls_one_1_until_a_long_rest() {
    use nat20_core::{components::rng, systems::time::RestKind};
    const FOOT: &str = "item.lucky_halfling_foot";
    const TRUST: &str = "action.item.trust_lucky_halfling_foot";
    let seed = seed_of_a_1();
    let mut scenario = hero_with(FOOT, true);
    let roll = |scenario: &mut Scenario| {
        rng::seed(seed);
        check(scenario, skill(Skill::Arcana));
        let offered = offered(scenario, "fighter", TRUST);
        if offered {
            scenario
                .react("fighter")
                .option_filter(|option| option.action_id == ActionId::from(TRUST))
                .perform();
            assert_eq!(last_rerolled(scenario), vec![1], "the 1 is thrown again");
        }
        offered
    };
    // Not attuned: no reroll
    assert!(!roll(&mut scenario));
    attune(&mut scenario, FOOT);
    assert!(roll(&mut scenario));
    // Spent: the next 1 stands
    assert!(!roll(&mut scenario));
    scenario.probe("fighter").rest(RestKind::Long);
    assert!(roll(&mut scenario));
}

/// Whether the creature is offered `action` as a reaction now
fn offered(scenario: &Scenario, who: &str, action: &str) -> bool {
    use nat20_core::engine::action_prompt::ActionPromptKind;
    let entity = scenario.entity(who);
    let Some(prompt) = scenario.engine_state.next_prompt_entity(entity) else {
        return false;
    };
    let ActionPromptKind::Reactions { options, .. } = &prompt.kind else {
        return false;
    };
    options
        .get(&entity)
        .into_iter()
        .flatten()
        .any(|option| option.action_id == ActionId::from(action))
}

#[test]
fn the_unliving_rune_adds_1d4_necrotic_to_a_melee_hit_and_stops_its_healing_once_a_rest() {
    use nat20_core::systems::time::RestKind;
    const RUNE: &str = "item.unliving_rune";
    const CHANNEL: &str = "action.item.channel_unliving_rune";
    let melee = D20CheckKind::AttackRoll(nat20_core::components::damage::AttackSource::Weapon(
        nat20_core::components::items::equipment::weapon::WeaponKind::Melee,
    ));
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.5, 0.0, 0.0], true)
        .spawn();
    scenario.probe("fighter").give_item(RUNE);
    let fighter = scenario.entity("fighter");
    systems::attunement::sync_carried(&mut scenario.engine_state, fighter);
    scenario
        .encounter()
        .initiative_order(vec!["fighter", "goblin"])
        .build();
    scenario
        .probe("fighter")
        .d20_force_outcome(melee, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(|context, _| context.is_melee_attack())
        .target_entity("goblin")
        .perform();
    assert!(offered(&scenario, "fighter", CHANNEL));
    scenario
        .react("fighter")
        .option_filter(|option| option.action_id == ActionId::from(CHANNEL))
        .perform();
    scenario.update(5.0);
    let necrotic = scenario
        .event_filter()
        .actor("fighter")
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            nat20_core::engine::event::EventKind::DamageRollResolved { result, .. } => {
                Some(result.clone())
            }
            _ => None,
        })
        .flat_map(|roll| roll.components)
        .any(|component| component.damage_type == DamageType::Necrotic);
    assert!(necrotic, "the hit carries the rune's Necrotic damage");
    if scenario.probe("goblin").is_alive() {
        scenario
            .probe("goblin")
            .assert_effect("effect.item.unliving_rune_drained");
    }
    scenario
        .probe("fighter")
        .assert_resource("resource.item.unliving_rune", Operator::Equal(0));
    let encounter = *scenario
        .engine_state
        .encounter_for_entity(fighter)
        .unwrap()
        .id();
    systems::combat::end_encounter(&mut scenario.engine_state, &encounter);
    scenario.probe("fighter").rest(RestKind::Short);
    scenario
        .probe("fighter")
        .assert_resource("resource.item.unliving_rune", Operator::Equal(1));
}

#[test]
fn satyr_boots_add_1d4_to_performance_and_once_give_a_goats_legs() {
    use uom::si::length::foot;
    const BOOTS: &str = "item.satyr_boots";
    const LEGS: &str = "action.item.take_satyr_legs";
    let mut scenario = hero_with(BOOTS, true);
    check(&mut scenario, skill(Skill::Performance));
    let boots = ModifierSource::Effect("effect.item.satyr_boots".into());
    scenario
        .event_filter()
        .actor("fighter")
        .d20_modifier(D20CheckKind::Skill(Skill::Performance), boots, d4())
        .assert_event_count(1);
    let walking = scenario.probe("fighter").movement_speed().get::<foot>();
    scenario.probe("fighter").act(LEGS).perform();
    scenario.update(5.0);
    let legs = scenario.probe("fighter").movement_speed().get::<foot>();
    assert_eq!((legs - walking).round(), 10.0);
    check(&mut scenario, skill(Skill::Acrobatics));
    scenario
        .event_filter()
        .actor("fighter")
        .d20_modifier(
            D20CheckKind::Skill(Skill::Acrobatics),
            ModifierSource::Effect("effect.item.satyr_legs".into()),
            d4(),
        )
        .assert_event_count(1);
    // Once: the boots fall apart, and no dawn mends them
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    assert_eq!(charges_left(&scenario, BOOTS), 0);
    scenario.probe("fighter").end_turn();
    scenario.probe("fighter").assert_action_unavailable(LEGS);
}

#[test]
fn the_enchanted_music_sheet_gives_its_listeners_2_temporary_hit_points_once_a_rest() {
    use nat20_core::systems::time::RestKind;
    const SHEET: &str = "item.enchanted_music_sheet";
    const PLAY: &str = "action.item.play_enchanted_music_sheet";
    const MUSIC: &str = "effect.item.enchanted_music";
    let mut scenario = hero_with(SHEET, false);
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .position([3.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .act("fighter", PLAY)
        .target_entities(vec!["fighter", "wizard"])
        .perform();
    for who in ["fighter", "wizard"] {
        scenario.probe(who).assert_effect(MUSIC);
    }
    scenario.probe("fighter").end_turn();
    scenario.probe("fighter").assert_action_unavailable(PLAY);
    scenario.probe("fighter").rest(RestKind::Short);
    scenario.probe("fighter").assert_action_available(PLAY);
}

#[test]
fn the_box_of_bees_sends_a_bee_for_a_minute_of_turn_start_saves() {
    const BOX: &str = "item.box_of_bees";
    const BEE: &str = "action.item.loose_a_bee";
    const STING: &str = "effect.item.bee_sting";
    let mut scenario = beside_a_goblin(BOX);
    scenario.probe("fighter").assert_action_unavailable(BEE);
    attune(&mut scenario, BOX);
    scenario
        .act("fighter", BEE)
        .target_entity("goblin")
        .perform();
    scenario.probe("goblin").assert_effect("effect.item.bee");
    assert_eq!(charges_left(&scenario, BOX), 2);
    // A failed save at the start of its turn: Disadvantage on its next check
    scenario
        .probe("goblin")
        .d20_force_outcome(save(Ability::Constitution), D20CheckOutcome::Failure);
    scenario.probe("goblin").end_turn();
    scenario.probe("goblin").assert_effect(STING);
    scenario.probe("goblin").d20_check(&skill(Skill::Athletics));
    scenario
        .event_filter()
        .actor("goblin")
        .d20_advantage(
            D20CheckKind::Skill(Skill::Athletics),
            ModifierSource::Effect(STING.into()),
            nat20_core::components::d20::AdvantageType::Disadvantage,
        )
        .assert_event_count(1);
    scenario.probe("goblin").assert_no_effect(STING);
}

#[test]
fn the_box_of_bees_spends_all_three_charges_on_a_swarm_that_stings_for_1() {
    const BOX: &str = "item.box_of_bees";
    let mut scenario = beside_a_goblin(BOX);
    attune(&mut scenario, BOX);
    scenario
        .act("fighter", "action.item.loose_the_bees")
        .target_entity("goblin")
        .perform();
    // The last charge rolls a d20: on 5 or less the box is gone, and its
    // count starts afresh
    let fighter = scenario.entity("fighter");
    let gone =
        !systems::attunement::has_item(&scenario.engine_state.world, fighter, &ItemId::from(BOX));
    let destroyed = scenario
        .engine_state
        .event_log
        .events
        .iter()
        .find_map(|event| match &event.kind {
            EventKind::LastChargeRolled {
                roll, destroyed, ..
            } => {
                assert_eq!(*destroyed, roll.total() <= 5);
                Some(*destroyed)
            }
            _ => None,
        })
        .expect("the last charge rolls");
    assert_eq!(gone, destroyed);
    assert_eq!(charges_left(&scenario, BOX), if destroyed { 3 } else { 0 });
    scenario
        .probe("goblin")
        .d20_force_outcome(save(Ability::Constitution), D20CheckOutcome::Failure);
    let before = scenario.probe("goblin").hp();
    scenario.probe("goblin").end_turn();
    assert_eq!(before - scenario.probe("goblin").hp(), 1);
    scenario
        .probe("goblin")
        .assert_effect("effect.item.bee_stings");
}

#[test]
fn the_bubble_wand_snaps_for_5_ac_until_an_attack_hits() {
    const WAND: &str = "item.bubble_wand";
    const SNAP: &str = "action.item.snap_bubble_wand";
    const BUBBLE: &str = "effect.item.soap_bubble";
    let melee = D20CheckKind::AttackRoll(nat20_core::components::damage::AttackSource::Weapon(
        nat20_core::components::items::equipment::weapon::WeaponKind::Melee,
    ));
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.5, 0.0, 0.0], true)
        .spawn();
    scenario.probe("fighter").give_item(WAND);
    let fighter = scenario.entity("fighter");
    systems::attunement::sync_carried(&mut scenario.engine_state, fighter);
    scenario
        .encounter()
        .initiative_order(vec!["goblin", "fighter"])
        .build();
    let ac = scenario.probe("fighter").armor_class();
    scenario
        .probe("goblin")
        .d20_force_outcome(melee.clone(), D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(|context, _| context.is_melee_attack())
        .target_entity("fighter")
        .perform();
    assert!(offered(&scenario, "fighter", SNAP));
    scenario
        .react("fighter")
        .option_filter(|option| option.action_id == ActionId::from(SNAP))
        .perform();
    scenario.update(5.0);
    assert_eq!(count(&scenario, "fighter", WAND), 0, "the wand is snapped");
    scenario.probe("fighter").assert_effect(BUBBLE);
    assert_eq!(scenario.probe("fighter").armor_class(), ac + 5);

    // The next attack that hits bursts it, on the goblin's next turn
    let goblin = scenario.entity("goblin");
    let current = |scenario: &Scenario| {
        scenario
            .engine_state
            .encounter_for_entity(goblin)
            .unwrap()
            .current_entity()
    };
    let mut ended = 0;
    while ended == 0 || current(&scenario) != goblin {
        let entity = current(&scenario);
        assert!(systems::combat::end_turn(&mut scenario.engine_state, entity).is_ok());
        ended += 1;
        assert!(ended < 4, "the goblin's turn comes round");
    }
    scenario
        .probe("goblin")
        .act("action.melee_attack")
        .context_filter(|context, _| context.is_melee_attack())
        .target_entity("fighter")
        .perform();
    scenario.update(5.0);
    scenario.probe("fighter").assert_no_effect(BUBBLE);
    assert_eq!(scenario.probe("fighter").armor_class(), ac);
}

#[test]
fn the_bubble_wand_casts_dancing_lights_for_2_charges() {
    const WAND: &str = "item.bubble_wand";
    let mut scenario = table();
    scenario.probe("wizard").give_item(WAND);
    assert_eq!(
        casts_from(&scenario, "wizard", "spell.dancing_lights", WAND),
        1
    );
}

#[test]
fn the_figurine_of_shared_affliction_gives_advantage_on_death_saves_once() {
    use nat20_core::components::health::life_state::LifeState;
    const FIGURINE: &str = "item.figurine_of_shared_affliction";
    const MEMORY: &str = "effect.item.healers_last_memory";
    const USES: &str = "resource.item.figurine_of_shared_affliction";
    let mut scenario = hero_with(FIGURINE, false);
    attune(&mut scenario, FIGURINE);
    let hp = scenario.probe("fighter").hp();
    scenario
        .probe("fighter")
        .damage(hp, DamageType::Bludgeoning);
    scenario.probe("fighter").assert_effect(MEMORY);
    scenario
        .probe("fighter")
        .assert_resource(USES, Operator::Equal(0));
    scenario
        .probe("fighter")
        .d20_check(&D20CheckDC::SavingThrow {
            saving_throw: SavingThrowKind::Death,
            dc: test_dc().evaluate(),
        });
    scenario
        .event_filter()
        .actor("fighter")
        .d20_advantage(
            D20CheckKind::SavingThrow(SavingThrowKind::Death),
            ModifierSource::Effect(MEMORY.into()),
            nat20_core::components::d20::AdvantageType::Advantage,
        )
        .assert_event_count(1);
    // A rest ends the memory, and the figurine's magic is gone for good
    scenario.probe("fighter").revive();
    scenario
        .probe("fighter")
        .rest(nat20_core::systems::time::RestKind::Long);
    scenario
        .probe("fighter")
        .assert_no_effect(MEMORY)
        .assert_resource(USES, Operator::Equal(0));
    let fighter = scenario.entity("fighter");
    assert_eq!(
        *systems::helpers::get_component::<LifeState>(&scenario.engine_state.world, fighter),
        LifeState::Normal
    );
}

#[test]
fn luminescent_gum_lights_120_feet_one_step_brighter_and_may_stun() {
    use nat20_core::components::vision::LightLevel;
    const GUM: &str = "item.luminescent_gum";
    for (outcome, stunned) in [
        (D20CheckOutcome::Success, false),
        (D20CheckOutcome::Failure, true),
    ] {
        let mut scenario = hero_with(GUM, false);
        scenario.engine_state.ambient_light = LightLevel::Darkness;
        for (who, x) in [("near", 30.0), ("far", 40.0)] {
            scenario
                .spawn_monster(who, "monster.goblin_warrior")
                .position([x, 0.0, 0.0], false)
                .spawn();
        }
        scenario
            .probe("fighter")
            .d20_force_outcome(save(Ability::Constitution), outcome)
            .act("action.item.chew_luminescent_gum")
            .perform();
        scenario.update(5.0);
        assert_eq!(count(&scenario, "fighter", GUM), 0, "the gum is chewed");
        let light =
            |who: &str| systems::vision::light_on(&scenario.engine_state, scenario.entity(who));
        // 30 m is about 98 feet, 40 m about 131
        assert_eq!(light("fighter"), LightLevel::Dim);
        assert_eq!(light("near"), LightLevel::Dim);
        assert_eq!(light("far"), LightLevel::Darkness);
        assert_eq!(
            scenario
                .probe("fighter")
                .has_effect("effect.condition.stunned"),
            stunned,
            "{outcome:?}"
        );
    }
}
