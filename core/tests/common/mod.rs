//! Helpers shared by the SRD bestiary's batch test files: the seed, a spawned
//! block, and the attack and save DC comparison of rule B5.

#![allow(dead_code)]

use std::{collections::HashMap, fs, path::PathBuf};

use hecs::Entity;
use nat20_core::{
    components::{
        actions::action::{ActionContext, AttackRollProvider},
        id::MonsterId,
        items::equipment::slots::EquipmentSlot,
        level::{ChallengeRating, Level},
    },
    engine::engine_state::EngineState,
    systems,
    test_utils::fixtures,
};
use serde_json::Value;

pub fn seed() -> HashMap<String, Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/srd-5.2.1-monsters.json");
    let seed: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    seed["monsters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["id"].as_str().unwrap().to_string(), row.clone()))
        .collect()
}

pub fn spawn(engine_state: &mut EngineState, block: &str) -> Entity {
    let id = MonsterId::new("nat20_core", format!("monster.{block}").as_str());
    systems::monsters::spawn(engine_state, &id).unwrap_or_else(|error| panic!("{block}: {error}"))
}

/// The lowest and highest a damage expression can deal: `1d6 + 3` is (4, 9).
pub fn range(dice: &str) -> (i32, i32) {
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
pub fn weapon_slot(
    engine_state: &EngineState,
    monster: Entity,
    kind: &str,
    entry: &str,
) -> (EquipmentSlot, ActionContext) {
    let slots = match kind {
        "melee" => [EquipmentSlot::MeleeMainHand, EquipmentSlot::MeleeOffHand],
        "ranged" => [EquipmentSlot::RangedMainHand, EquipmentSlot::RangedOffHand],
        other => panic!("{entry}: attack kind {other} is not compared yet"),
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

/// The attack riders of the block's effects that call for a saving throw: the
/// name of the weapon each is bound to, its saving throw and its DC, as the
/// engine holds them. A rider with no save (the Brown Bear's Claw) has no DC for
/// the seed to state, so it is left out here and has its own tests.
pub fn attack_riders(engine_state: &EngineState, monster: Entity) -> Vec<(String, Value, i32)> {
    systems::effects::effects(&engine_state.world, monster)
        .values()
        .filter_map(|instance| instance.effect().attack_rider.clone())
        .filter_map(|rider| {
            let loadout = systems::loadout::loadout(&engine_state.world, monster);
            let weapon = EquipmentSlot::weapon_slots()
                .iter()
                .filter_map(|slot| loadout.weapon_in_hand(slot))
                .find(|weapon| weapon.item().id == rider.weapon)
                .unwrap_or_else(|| panic!("{}: the rider's weapon is not in hand", rider.weapon))
                .item()
                .name
                .clone();
            let (saving_throw, dc) = rider.saving_throw.zip(rider.dc)?;
            let ability = Value::from(saving_throw.to_string().to_lowercase());
            Some((weapon, ability, dc))
        })
        .collect()
}

/// Compares each block's attacks (bonus, damage dice and type, as the engine
/// derives them from its weapon) and each seed save (the `attack_rider` on the
/// attack it names: ability and DC) with its seed row (rule B5). Block id ->
/// seed row.
pub fn attacks_match_the_srd(blocks: &[(&str, &str)]) {
    let seed = seed();
    let mut engine_state = fixtures::engine::engine_state();
    for (block, row) in blocks {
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
                "{block} {entry}: no conditional extra damage is compared yet"
            );
        }

        // Each save the seed states is a rider on the attack it names, with the
        // same ability and DC; a rider the seed doesn't state fails too.
        let mut riders = attack_riders(&engine_state, monster);
        for save in expected["saves"].as_array().unwrap() {
            let entry = save["entry"].as_str().unwrap();
            let at = riders
                .iter()
                .position(|(weapon, _, _)| weapon == entry)
                .unwrap_or_else(|| panic!("{block} {entry}: the seed's save needs a rider"));
            let (_, ability, dc) = riders.remove(at);
            assert_eq!(ability, save["ability"], "{block} {entry} save ability");
            assert_eq!(
                i64::from(dc),
                save["dc"].as_i64().unwrap(),
                "{block} {entry} save DC"
            );
        }
        assert!(
            riders.is_empty(),
            "{block}: riders not in the seed: {riders:?}"
        );

        // No escape, check or spell save DC is compared yet.
        for field in ["escape_dcs", "check_dcs", "spell_save_dcs"] {
            assert!(
                expected[field].as_array().unwrap().is_empty(),
                "{block}: {field} needs a comparison"
            );
        }
    }
}
