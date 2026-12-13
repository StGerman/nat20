//! The SRD bestiary's pilot blocks (MON-13): Skeleton, Bandit Captain and Giant
//! Wolf Spider, and the Brown Bear the pilot held until a Multiattack could name
//! its attacks (ENG-57). `stat_blocks_match_the_srd` already compares their numbers; this
//! file compares each attack's bonus, damage dice and damage type, as the
//! engine derives them from the block, with the seed's `attacks` (B5), and
//! tests each trait or action that lays a condition or uses a rule (B6).

extern crate nat20_core;

use std::{collections::HashMap, fs, path::PathBuf};

use hecs::Entity;
use nat20_core::{
    components::{
        actions::action::{ActionContext, AttackRollProvider},
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageResistances, DamageType, MitigationOperation},
        effects::condition_immunity::ConditionImmunities,
        id::{EffectId, MonsterId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        level::{ChallengeRating, Level},
        modifier::ModifierSource,
        time::TimeMode,
    },
    engine::engine_state::EngineState,
    systems,
    test_utils::{fixtures, scenario::Scenario},
};
use serde_json::Value;

/// Block id -> seed row.
const PILOT: &[(&str, &str)] = &[
    ("skeleton", "skeleton"),
    ("bandit_captain", "bandit-captain"),
    ("giant_wolf_spider", "giant-wolf-spider"),
    ("brown_bear", "brown-bear"),
];

const POISONED: &str = "effect.condition.poisoned";

fn seed() -> HashMap<String, Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/srd-5.2.1-monsters.json");
    let seed: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    seed["monsters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["id"].as_str().unwrap().to_string(), row.clone()))
        .collect()
}

fn spawn(engine_state: &mut EngineState, block: &str) -> Entity {
    let id = MonsterId::new("nat20_core", format!("monster.{block}").as_str());
    systems::monsters::spawn(engine_state, &id).unwrap_or_else(|error| panic!("{block}: {error}"))
}

/// The lowest and highest a damage expression can deal: `1d6 + 3` is (4, 9).
fn range(dice: &str) -> (i32, i32) {
    let text = dice.replace('\u{2212}', "-").replace(' ', "");
    let (dice, flat) = match text.find(['+', '-']) {
        Some(at) => (&text[..at], text[at..].parse::<i32>().unwrap()),
        None => (text.as_str(), 0),
    };
    match dice.split_once('d') {
        Some((count, size)) => {
            let (count, size) = (count.parse::<i32>().unwrap(), size.parse::<i32>().unwrap());
            (count + flat, count * size + flat)
        }
        None => {
            let flat = dice.parse::<i32>().unwrap() + flat;
            (flat, flat)
        }
    }
}

/// The equipped weapon named `entry` of the given kind, in either hand: its slot
/// and context.
fn weapon_slot(
    engine_state: &EngineState,
    monster: Entity,
    kind: &str,
    entry: &str,
) -> (EquipmentSlot, ActionContext) {
    let slots = match kind {
        "melee" => [EquipmentSlot::MeleeMainHand, EquipmentSlot::MeleeOffHand],
        "ranged" => [EquipmentSlot::RangedMainHand, EquipmentSlot::RangedOffHand],
        other => panic!("{entry}: attack kind {other} is not in the pilot"),
    };
    let loadout = systems::loadout::loadout(&engine_state.world, monster);
    let slot = slots
        .into_iter()
        .find(|slot| {
            loadout
                .weapon_in_hand(slot)
                .is_some_and(|weapon| weapon.item().name == entry)
        })
        .unwrap_or_else(|| panic!("{entry}: no {kind} weapon of that name in hand"));
    let context = match kind {
        "melee" => ActionContext::melee_weapon(slot),
        _ => ActionContext::ranged_weapon(slot),
    };
    (slot, context)
}

#[test]
fn pilot_attacks_match_the_srd() {
    let seed = seed();
    let mut engine_state = fixtures::engine::engine_state();
    for (block, row) in PILOT {
        let expected = &seed[*row];
        let monster = spawn(&mut engine_state, block);
        let proficiency_bonus =
            systems::helpers::get_component::<ChallengeRating>(&engine_state.world, monster)
                .proficiency_bonus();

        for attack in expected["attacks"].as_array().unwrap() {
            let entry = attack["entry"].as_str().unwrap();
            let kind = attack["kind"].as_str().unwrap();
            let (slot, context) = weapon_slot(&engine_state, monster, kind, entry);

            let world = &engine_state.world;
            let (_, check) = systems::loadout::loadout(world, monster)
                .attack_roll(world, monster, monster, &context);
            let bonus = check.roll().total_modifier()
                + check
                    .proficiency()
                    .map_or(0, |p| i32::from(p.bonus(proficiency_bonus)));
            assert_eq!(
                i64::from(bonus),
                attack["bonus"].as_i64().unwrap(),
                "{block} {entry} attack bonus"
            );

            let derived: Vec<(i32, i32, Value)> =
                systems::loadout::weapon_damage_roll(world, monster, &slot)
                    .min_max_rolls()
                    .into_iter()
                    .map(|(min, max, damage_type)| {
                        (min, max, serde_json::to_value(damage_type).unwrap())
                    })
                    .collect();
            let stated: Vec<(i32, i32, Value)> = attack["damage"]
                .as_array()
                .unwrap()
                .iter()
                .map(|part| {
                    let (min, max) = range(part["dice"].as_str().unwrap());
                    (min, max, part["type"].clone())
                })
                .collect();
            assert_eq!(derived, stated, "{block} {entry} damage");
            assert!(
                attack.get("extra_damage").is_none(),
                "{block} {entry}: the pilot carries no conditional extra damage"
            );
        }

        // No pilot block has a save, escape or check DC to compare.
        for field in ["saves", "escape_dcs", "check_dcs", "spell_save_dcs"] {
            assert!(
                expected[field].as_array().unwrap().is_empty(),
                "{block}: {field} needs a comparison"
            );
        }
    }
}

#[test]
fn the_skeleton_refuses_the_poisoned_condition() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("skeleton", "monster.skeleton")
        .spawn();
    let skeleton = scenario.entity("skeleton");
    let immunities = systems::helpers::get_component::<ConditionImmunities>(
        &scenario.engine_state.world,
        skeleton,
    )
    .0
    .clone();
    assert_eq!(immunities, ["exhaustion", "poisoned"]);

    systems::effects::add_permanent_effect(
        &mut scenario.engine_state,
        skeleton,
        EffectId::from(POISONED),
        &ModifierSource::Custom("test".to_string()),
        None,
    );

    scenario.probe("skeleton").assert_no_effect(POISONED);
}

#[test]
fn the_skeleton_is_immune_to_poison_and_vulnerable_to_bludgeoning() {
    let mut engine_state = fixtures::engine::engine_state();
    let skeleton = spawn(&mut engine_state, "skeleton");
    let resistances =
        systems::helpers::get_component::<DamageResistances>(&engine_state.world, skeleton);
    let operation = |damage_type| {
        resistances
            .effective_resistance(damage_type)
            .map(|effect| effect.operation)
    };
    assert_eq!(
        operation(DamageType::Poison),
        Some(MitigationOperation::Immunity)
    );
    assert_eq!(
        operation(DamageType::Bludgeoning),
        Some(MitigationOperation::Vulnerability)
    );
    assert_eq!(operation(DamageType::Piercing), None);
}

#[test]
fn the_bandit_captain_attacks_three_times() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("captain", "monster.bandit_captain")
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();

    scenario
        .probe("captain")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
            D20CheckOutcome::Failure,
        )
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();

    // The first attack spends the action and leaves two more (Multiattack).
    assert_eq!(
        scenario.probe("captain").resource("resource.extra_attack"),
        2
    );
}

/// A melee attack by `attacker` on `target` with the weapon in `slot`, hit forced.
fn attack_with(scenario: &mut Scenario, attacker: &str, target: &str, slot: EquipmentSlot) {
    scenario
        .probe(attacker)
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
            D20CheckOutcome::Success,
        )
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity(target)
        .perform();
}

/// Like [`attack_with`], for an attack the creature can't make.
fn attack_with_fails(scenario: &mut Scenario, attacker: &str, target: &str, slot: EquipmentSlot) {
    scenario
        .probe(attacker)
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity(target)
        .assert_perform_fails();
}

fn bear_scenario() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("bear", "monster.brown_bear")
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// Bite is in the bear's main hand and Claw in its off hand.
const BITE: EquipmentSlot = EquipmentSlot::MeleeMainHand;
const CLAW: EquipmentSlot = EquipmentSlot::MeleeOffHand;

#[test]
fn the_brown_bear_makes_one_bite_and_one_claw() {
    // SRD 5.2.1, Brown Bear: "The bear makes one Bite attack and one Claw attack."
    let mut scenario = bear_scenario();
    attack_with(&mut scenario, "bear", "fighter", BITE);
    assert_eq!(scenario.probe("bear").resource("resource.action"), 0);
    assert_eq!(scenario.probe("bear").resource("resource.extra_attack"), 1);

    // A second Bite is not in the Multiattack
    attack_with_fails(&mut scenario, "bear", "fighter", BITE);

    attack_with(&mut scenario, "bear", "fighter", CLAW);
    assert_eq!(scenario.probe("bear").resource("resource.extra_attack"), 0);
    scenario
        .event_filter()
        .actor("bear")
        .action_performed("action.melee_attack")
        .assert_event_count(2);
    attack_with_fails(&mut scenario, "bear", "fighter", BITE);
    attack_with_fails(&mut scenario, "bear", "fighter", CLAW);
}

#[test]
fn the_brown_bear_cannot_make_two_claws() {
    let mut scenario = bear_scenario();
    attack_with(&mut scenario, "bear", "fighter", CLAW);
    attack_with_fails(&mut scenario, "bear", "fighter", CLAW);

    // The Bite is still owed, and the next turn starts the Multiattack afresh
    attack_with(&mut scenario, "bear", "fighter", BITE);
    scenario.probe("bear").end_turn();
    attack_with(&mut scenario, "bear", "fighter", CLAW);
    assert_eq!(scenario.probe("bear").resource("resource.extra_attack"), 1);
    attack_with(&mut scenario, "bear", "fighter", BITE);
    scenario
        .event_filter()
        .actor("bear")
        .action_performed("action.melee_attack")
        .assert_event_count(4);
}
