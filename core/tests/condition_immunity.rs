//! Condition immunity by word (ENG-56): a creature whose stat block lists a
//! condition's word never gets the effect `effect.condition.<word>`, from any
//! source, while the rest of what laid it still applies (I1); a block may list
//! a word core has no condition effect for yet, and `"exhaustion"` holds against
//! every Exhaustion level's effect (I2; Codex review finding 20; the levels
//! themselves are refused in `exhaustion.rs`).

extern crate nat20_core;

use std::{fs, path::Path};

use nat20_core::{
    components::{
        d20::{D20CheckKind, D20CheckOutcome},
        damage::AttackSource,
        effects::condition_immunity::ConditionImmunities,
        health::hit_points::HitPoints,
        id::{EffectId, MonsterId},
        items::equipment::weapon::WeaponKind,
        modifier::ModifierSource,
        time::TimeMode,
    },
    registry::registry::{RegistrySet, registry_root},
    systems,
    test_utils::{fixtures, scenario::Scenario},
};

const PRONE: &str = "effect.condition.prone";
const POISONED: &str = "effect.condition.poisoned";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

/// A level 5 Fighter beside a Wolf, whose Bite knocks a Medium target Prone
fn scenario() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("wolf", "monster.wolf")
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

fn make_immune(scenario: &mut Scenario, handle: &str, words: &[&str]) {
    let entity = scenario.entity(handle);
    scenario
        .engine_state
        .world
        .insert_one(
            entity,
            ConditionImmunities(words.iter().map(|word| word.to_string()).collect()),
        )
        .unwrap();
}

fn hit_points(scenario: &Scenario, handle: &str) -> u32 {
    let entity = scenario.entity(handle);
    scenario
        .engine_state
        .world
        .get::<&HitPoints>(entity)
        .unwrap()
        .current()
}

fn bite(scenario: &mut Scenario) {
    scenario
        .probe("wolf")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
}

fn add_directly(scenario: &mut Scenario, handle: &str, effect: &str) {
    let entity = scenario.entity(handle);
    systems::effects::add_permanent_effect(
        &mut scenario.engine_state,
        entity,
        EffectId::from(effect),
        &ModifierSource::Custom("test".to_string()),
        None,
    );
}

#[test]
fn an_immune_creature_takes_the_bite_but_isnt_knocked_prone() {
    let mut scenario = scenario();
    make_immune(&mut scenario, "fighter", &["prone"]);
    let before = hit_points(&scenario, "fighter");

    bite(&mut scenario);

    scenario.probe("fighter").assert_no_effect(PRONE);
    assert!(
        hit_points(&scenario, "fighter") < before,
        "the bite's damage still applies"
    );
}

#[test]
fn a_direct_add_of_the_condition_is_refused_too() {
    let mut scenario = scenario();
    make_immune(&mut scenario, "fighter", &["poisoned"]);

    add_directly(&mut scenario, "fighter", POISONED);

    scenario.probe("fighter").assert_no_effect(POISONED);
}

#[test]
fn a_creature_that_isnt_immune_still_gets_the_condition() {
    let mut scenario = scenario();
    // Immune to something else only
    make_immune(&mut scenario, "fighter", &["poisoned"]);

    bite(&mut scenario);
    add_directly(&mut scenario, "wolf", POISONED);

    scenario.probe("fighter").assert_effect(PRONE);
    scenario.probe("wolf").assert_effect(POISONED);
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// The registry with the Goblin Warrior's block listing `words`, loaded from a
/// copy of the registry root
fn load_goblin_immune_to(tag: &str, words: &[&str]) -> RegistrySet {
    let root = std::env::temp_dir()
        .join(format!(
            "nat20_condition_immunity_{tag}_{}",
            std::process::id()
        ))
        .join("registries");
    let _ = fs::remove_dir_all(&root);
    copy_dir(&registry_root(None), &root);

    let path = root.join("monsters/goblin_warrior.json");
    let mut goblin: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    goblin["condition_immunities"] = serde_json::json!(words);
    fs::write(&path, serde_json::to_string_pretty(&goblin).unwrap()).unwrap();

    let result = RegistrySet::load_from_root_directory(&root);
    fs::remove_dir_all(root.parent().unwrap()).unwrap();
    result.unwrap_or_else(|error| panic!("the block should load: {error:?}"))
}

fn spawn_goblin_from(
    set: &RegistrySet,
) -> (nat20_core::engine::engine_state::EngineState, hecs::Entity) {
    let definition =
        &set.monsters.entries[&MonsterId::new("nat20_core", "monster.goblin_warrior")].definition;
    let mut engine_state = fixtures::engine::engine_state();
    let goblin = systems::monsters::spawn_definition_at(&mut engine_state, definition, None)
        .expect("the block should spawn");
    (engine_state, goblin)
}

#[test]
fn a_block_listing_a_word_core_has_no_condition_for_loads_and_spawns() {
    let set = load_goblin_immune_to("petrified", &["petrified", "poisoned"]);
    let (mut engine_state, goblin) = spawn_goblin_from(&set);

    assert_eq!(
        *engine_state
            .world
            .get::<&ConditionImmunities>(goblin)
            .unwrap(),
        ConditionImmunities(vec!["petrified".to_string(), "poisoned".to_string()])
    );
    // The words it knows still hold
    systems::effects::add_permanent_effect(
        &mut engine_state,
        goblin,
        EffectId::from(POISONED),
        &ModifierSource::Custom("test".to_string()),
        None,
    );
    assert!(!systems::effects::has_effect(
        &engine_state,
        goblin,
        &EffectId::from(POISONED)
    ));
}

#[test]
fn exhaustion_blocks_every_exhaustion_level_s_effect() {
    let set = load_goblin_immune_to("exhaustion", &["exhaustion"]);
    let (mut engine_state, goblin) = spawn_goblin_from(&set);
    let level_1 = EffectId::from("effect.condition.exhaustion_1");

    systems::effects::add_permanent_effect(
        &mut engine_state,
        goblin,
        level_1.clone(),
        &ModifierSource::Custom("test".to_string()),
        None,
    );

    assert!(!systems::effects::has_effect(
        &engine_state,
        goblin,
        &level_1
    ));
}
