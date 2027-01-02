//! The SRD 5.2.1 numbers of the monster stat blocks, as the engine derives
//! them from each block's ability scores, gear and proficiencies, compared
//! with the block's row in the SRD seed (`tests/data/srd-5.2.1-monsters.json`).
//!
//! A block is landed when it has an account file
//! (`tests/data/monsters/<id>.test.json`) or an entry in the fork-side map of
//! upstream's blocks (`srd_bestiary_seed.rs`). Seed rows not yet landed are
//! skipped here: they are later blocks.

extern crate nat20_core;

mod tests {
    use std::{collections::HashMap, fs, path::PathBuf};

    use hecs::{Entity, World};

    use nat20_core::{
        components::{
            ability::{Ability, AbilityScoreMap},
            health::hit_points::HitPoints,
            id::MonsterId,
            level::{ChallengeRating, Level},
            modifier::{FlatModifiable, Modifiable},
            saving_throw::{SavingThrowKind, SavingThrowSet},
            skill::{Skill, SkillSet},
            species::{CreatureSize, CreatureType},
        },
        engine::engine_state::EngineState,
        registry::{registry::MonstersRegistry, serialize::monster::MonsterDefinition},
        systems,
        test_utils::fixtures,
    };
    use serde_json::Value;
    use strum::IntoEnumIterator;
    use uom::si::length::foot;

    /// Upstream's own blocks, which get no account file (the same map as in
    /// `srd_bestiary_seed.rs`): block id -> seed row.
    const UPSTREAM_BLOCKS: &[(&str, &str)] = &[
        ("goblin_boss", "goblin-boss"),
        ("goblin_minion", "goblin-minion"),
        ("goblin_warrior", "goblin-warrior"),
    ];

    fn data_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data")
    }

    fn seed() -> HashMap<String, Value> {
        let text = fs::read_to_string(data_dir().join("srd-5.2.1-monsters.json")).unwrap();
        let seed: Value = serde_json::from_str(&text).unwrap();
        seed["monsters"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| (row["id"].as_str().unwrap().to_string(), row.clone()))
            .collect()
    }

    /// Every landed block id with the seed row it answers to.
    fn landed() -> Vec<(String, String)> {
        let mut landed: Vec<(String, String)> = UPSTREAM_BLOCKS
            .iter()
            .map(|(block, row)| (block.to_string(), row.to_string()))
            .collect();
        for file in fs::read_dir(data_dir().join("monsters")).unwrap() {
            let path = file.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap();
            let Some(block) = name.strip_suffix(".test.json") else {
                continue;
            };
            let account: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
            landed.push((
                block.to_string(),
                account["source"].as_str().unwrap().to_string(),
            ));
        }
        landed.sort();
        landed
    }

    /// One spelling for dice: `2d8 + 2`, `4d8 - 4`.
    fn dice(text: &str) -> String {
        text.replace('\u{2212}', "-").replace(' ', "")
    }

    fn as_i32(value: &Value) -> i32 {
        value.as_i64().unwrap() as i32
    }

    #[test]
    fn stat_blocks_match_the_srd() {
        let seed = seed();
        let landed = landed();
        // The 11 rows this test held in Rust before the seed, and Goblin Minion.
        assert!(landed.len() >= 12, "{landed:?}");

        let mut engine_state = fixtures::engine::engine_state();
        for (block, row) in &landed {
            let expected = seed
                .get(row)
                .unwrap_or_else(|| panic!("{block}: no seed row {row}"));
            let id = format!("monster.{block}");
            let monster_id = MonsterId::new("nat20_core", id.as_str());
            let definition = MonstersRegistry::get(&monster_id)
                .unwrap_or_else(|| panic!("{id}: not in the registry"));
            let monster = systems::monsters::spawn(&mut engine_state, &monster_id)
                .unwrap_or_else(|error| panic!("{id}: {error}"));

            defences_match(&engine_state, monster, definition, &id, expected);
            rating_and_kind_match(&engine_state.world, monster, &id, expected);
            scores_match(&engine_state.world, monster, &id, expected);
            saves_and_skills_match(&engine_state.world, monster, &id, expected);
        }
    }

    fn defences_match(
        engine_state: &EngineState,
        monster: Entity,
        definition: &MonsterDefinition,
        id: &str,
        expected: &Value,
    ) {
        assert_eq!(
            systems::loadout::armor_class(engine_state, monster).total(),
            as_i32(&expected["armor_class"]),
            "{id} AC"
        );
        // Until core has flying, a flyer moves up to the larger of its two speeds
        let feet = |speed: uom::si::f32::Length| speed.get::<foot>().round();
        let walk = expected["speed_ft"].as_f64().unwrap() as f32;
        assert_eq!(
            feet(definition.speed.evaluate_without_variables().unwrap()),
            walk,
            "{id} speed"
        );
        let fly = definition
            .fly_speed
            .as_ref()
            .map(|speed| feet(speed.evaluate_without_variables().unwrap()));
        if let Some(fly) = fly {
            let expected = expected["other_speeds"]["fly"].as_f64().unwrap() as f32;
            assert_eq!(fly, expected, "{id} fly speed");
        }
        assert_eq!(
            feet(systems::movement::speed(engine_state, monster).total_speed()),
            fly.unwrap_or_default().max(walk),
            "{id} movement"
        );

        let world = &engine_state.world;
        let hit_points = systems::helpers::get_component::<HitPoints>(world, monster);
        let expected_hit_points = expected["hit_points"].as_u64().unwrap() as u32;
        assert_eq!(
            (hit_points.current(), hit_points.max()),
            (expected_hit_points, expected_hit_points),
            "{id} HP"
        );
        assert_eq!(
            dice(&definition.hit_points.dice),
            dice(expected["hit_dice"].as_str().unwrap()),
            "{id} hit dice"
        );
    }

    /// Challenge rating, experience, Proficiency Bonus, size and type.
    fn rating_and_kind_match(world: &World, monster: Entity, id: &str, expected: &Value) {
        let challenge_rating = systems::helpers::get_component::<ChallengeRating>(world, monster);
        assert_eq!(
            challenge_rating.to_string(),
            expected["challenge_rating"].as_str().unwrap(),
            "{id} CR"
        );
        assert_eq!(
            systems::experience::worth(world, monster),
            expected["experience"].as_u64().unwrap() as u32,
            "{id} XP"
        );
        let proficiency_bonus = challenge_rating.proficiency_bonus();
        assert_eq!(
            u64::from(proficiency_bonus),
            expected["proficiency_bonus"].as_u64().unwrap(),
            "{id} PB"
        );

        let size = serde_json::to_value(&*systems::helpers::get_component::<CreatureSize>(
            world, monster,
        ))
        .unwrap();
        assert!(
            expected["size"].as_array().unwrap().contains(&size),
            "{id} size {size}"
        );
        let creature_type = serde_json::to_value(
            &*systems::helpers::get_component::<CreatureType>(world, monster),
        )
        .unwrap();
        assert_eq!(creature_type, expected["creature_type"], "{id} type");
    }

    fn scores_match(world: &World, monster: Entity, id: &str, expected: &Value) {
        let abilities = systems::helpers::get_component::<AbilityScoreMap>(world, monster);
        for ability in Ability::iter() {
            let key = serde_json::to_value(ability).unwrap();
            let key = key.as_str().unwrap();
            assert_eq!(
                abilities.get(&ability).total(),
                as_i32(&expected["abilities"][key]),
                "{id} {key} score"
            );
        }
    }

    fn saves_and_skills_match(world: &World, monster: Entity, id: &str, expected: &Value) {
        let proficiency_bonus =
            systems::helpers::get_component::<ChallengeRating>(world, monster).proficiency_bonus();
        let abilities = systems::helpers::get_component::<AbilityScoreMap>(world, monster);
        let modifier = |ability: &Ability| abilities.ability_modifier(ability).total();

        let saving_throws = systems::helpers::get_component::<SavingThrowSet>(world, monster);
        for ability in Ability::iter() {
            let key = serde_json::to_value(ability).unwrap();
            let key = key.as_str().unwrap();
            let bonus = modifier(&ability)
                + saving_throws
                    .get(&SavingThrowKind::Ability(ability))
                    .proficiency()
                    .map_or(0, |p| i32::from(p.bonus(proficiency_bonus)));
            let stated = expected["saving_throws"]
                .get(key)
                .map_or_else(|| modifier(&ability), as_i32);
            assert_eq!(bonus, stated, "{id} {key} save");
        }

        let skills = systems::helpers::get_component::<SkillSet>(world, monster);
        for skill in Skill::iter() {
            let key = serde_json::to_value(skill).unwrap();
            let key = key.as_str().unwrap();
            let check = skills.get(&skill);
            // A flat bonus an effect states (the Giant Frog's Stealth +1)
            let stated_bonus = check.modifiers().min();
            assert_eq!(
                stated_bonus,
                check.modifiers().max(),
                "{id} {skill:?}: a skill modifier that is not flat"
            );
            let bonus = modifier(&skill.ability())
                + stated_bonus
                + check
                    .proficiency()
                    .map_or(0, |p| i32::from(p.bonus(proficiency_bonus)));
            // The seed holds Initiative on the AC line, not among the skills.
            let stated = if skill == Skill::Initiative {
                as_i32(&expected["initiative"])
            } else {
                expected["skills"]
                    .get(key)
                    .map_or_else(|| modifier(&skill.ability()), as_i32)
            };
            assert_eq!(bonus, stated, "{id} {key}");
        }
    }
}
