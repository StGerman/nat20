//! The SRD bestiary's pilot blocks (MON-13): Skeleton, Bandit Captain and Giant
//! Wolf Spider, and the Brown Bear and Ghoul the pilot held until a Multiattack
//! could name its attacks and a rider could ride one of them, and the Rat it held
//! until a weapon could deal flat damage and Agile had a part (ENG-57). `stat_blocks_match_the_srd` already compares their numbers; this
//! file compares each attack's bonus, damage dice and damage type, as the
//! engine derives them from the block, with the seed's `attacks` (B5), and
//! tests each trait or action that lays a condition or uses a rule (B6).

extern crate nat20_core;

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
};

use hecs::Entity;
use nat20_core::{
    components::{
        ability::Ability,
        actions::action::{ActionContext, AttackRollProvider},
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageResistances, DamageType, MitigationOperation},
        effects::condition_immunity::ConditionImmunities,
        id::{EffectId, MonsterId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        level::{ChallengeRating, Level},
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
        skill::Skill,
        species::CreatureSize,
        time::TimeMode,
    },
    engine::engine_state::EngineState,
    systems::{self, level_up::LevelUpDecision},
    test_utils::{fixtures, scenario::Scenario},
};
use serde_json::Value;
use uom::si::{f32::Length, length::meter};

/// Block id -> seed row.
const PILOT: &[(&str, &str)] = &[
    ("skeleton", "skeleton"),
    ("bandit_captain", "bandit-captain"),
    ("giant_wolf_spider", "giant-wolf-spider"),
    ("brown_bear", "brown-bear"),
    ("ghoul", "ghoul"),
    ("rat", "rat"),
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

/// The attack riders of the block's effects that call for a saving throw: the
/// name of the weapon each is bound to, its saving throw and its DC, as the
/// engine holds them. A rider with no save (the Brown Bear's Claw) has no DC for
/// the seed to state, so it is left out here and has its own tests.
fn attack_riders(engine_state: &EngineState, monster: Entity) -> Vec<(String, Value, i32)> {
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

        // No pilot block has an escape or check DC to compare.
        for field in ["escape_dcs", "check_dcs", "spell_save_dcs"] {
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
fn the_bandit_captain_attacks_twice() {
    // SRD 5.2.1, Bandit Captain: "The bandit makes two attacks, using Scimitar and
    // Pistol in any combination."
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

    // The first attack spends the action and leaves one more (Multiattack).
    assert_eq!(
        scenario.probe("captain").resource("resource.extra_attack"),
        1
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

const PARALYZED: &str = "effect.condition.paralyzed";
const CONSTITUTION_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));

/// A ghoul next to `target`, which is spawned by `spawn_target`.
fn ghoul_scenario(spawn_target: impl FnOnce(&mut Scenario)) -> Scenario {
    let mut scenario = Scenario::new();
    spawn_target(&mut scenario);
    scenario
        .spawn_monster("ghoul", "monster.ghoul")
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

fn fighter(scenario: &mut Scenario) {
    scenario
        .spawn_hero("target", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
}

/// A ghoul's hit with the weapon in `slot` on "target", whose Constitution save
/// is forced to `save`.
fn ghoul_hits(scenario: &mut Scenario, slot: EquipmentSlot, save: D20CheckOutcome) {
    scenario
        .probe("target")
        .d20_force_outcome(CONSTITUTION_SAVE, save);
    attack_with(scenario, "ghoul", "target", slot);
}

#[test]
fn the_ghouls_claw_paralyzes_on_a_failed_save() {
    // SRD 5.2.1, Ghoul, Claw: "Constitution Saving Throw: DC 10. Failure: The target
    // has the Paralyzed condition until the end of its next turn."
    let mut scenario = ghoul_scenario(fighter);
    ghoul_hits(&mut scenario, CLAW, D20CheckOutcome::Failure);
    scenario.probe("target").assert_effect(PARALYZED);
    scenario
        .event_filter()
        .actor("target")
        .d20_dc(CONSTITUTION_SAVE, 10)
        .assert_event_count(1);

    // The ghoul's own turn ending doesn't end it; the end of the target's next turn does
    scenario.probe("ghoul").end_turn();
    scenario.probe("target").assert_effect(PARALYZED);
    scenario.probe("target").end_turn();
    scenario.probe("target").assert_no_effect(PARALYZED);
}

#[test]
fn the_ghouls_claw_does_not_paralyze_on_a_successful_save() {
    let mut scenario = ghoul_scenario(fighter);
    ghoul_hits(&mut scenario, CLAW, D20CheckOutcome::Success);
    scenario.probe("target").assert_no_effect(PARALYZED);
}

#[test]
fn the_ghouls_bite_never_paralyzes() {
    let mut scenario = ghoul_scenario(fighter);
    ghoul_hits(&mut scenario, BITE, D20CheckOutcome::Failure);
    scenario.probe("target").assert_no_effect(PARALYZED);
    scenario
        .event_filter()
        .actor("target")
        .d20_dc(CONSTITUTION_SAVE, 10)
        .assert_event_count(0);
}

#[test]
fn the_ghouls_claw_spares_undead_and_elves() {
    // "If the target is a creature that isn't an Undead or Elf, it is subjected to
    // the following effect."
    let skeleton = |scenario: &mut Scenario| {
        scenario
            .spawn_monster("target", "monster.skeleton")
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    };
    let elf = |scenario: &mut Scenario| {
        scenario
            .spawn_hero("target", "hero.fighter")
            .species_with(
                "species.elf",
                Some("subspecies.elf.wood"),
                vec![LevelUpDecision::SkillProficiency(HashSet::from([
                    Skill::Insight,
                ]))],
            )
            .level(5)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    };
    for spawn_target in [&skeleton as &dyn Fn(&mut Scenario), &elf] {
        let mut scenario = ghoul_scenario(spawn_target);
        ghoul_hits(&mut scenario, CLAW, D20CheckOutcome::Failure);
        scenario.probe("target").assert_no_effect(PARALYZED);
    }
}

#[test]
fn the_ghouls_claw_cannot_paralyze_a_creature_immune_to_it() {
    let mut scenario = ghoul_scenario(fighter);
    let target = scenario.entity("target");
    systems::helpers::set_component(
        &mut scenario.engine_state.world,
        target,
        ConditionImmunities(vec!["paralyzed".to_string()]),
    );
    ghoul_hits(&mut scenario, CLAW, D20CheckOutcome::Failure);
    scenario.probe("target").assert_no_effect(PARALYZED);
}

const PRONE: &str = "effect.condition.prone";

/// The bear next to a fighter, and "target" of `size` on the bear's other side,
/// clear of the fighter even when Huge. A Huge target makes the bear Huge too:
/// core measures reach between body centres, and a Huge body's centre is out of
/// a Large bear's 5 ft reach. The bear's own size is not part of the Claw's rule.
fn bear_and_target(size: CreatureSize) -> Scenario {
    let mut scenario = bear_scenario();
    scenario
        .spawn_hero("target", "hero.fighter")
        .level(5)
        .position([2.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let target = scenario.entity("target");
    let bear = scenario.entity("bear");
    let bear_size = size.clone().max(CreatureSize::Large);
    systems::helpers::set_component(&mut scenario.engine_state.world, target, size);
    systems::helpers::set_component(&mut scenario.engine_state.world, bear, bear_size);
    scenario
}

#[test]
fn the_brown_bears_claw_knocks_a_large_creature_prone() {
    // SRD 5.2.1, Brown Bear, Claw: "If the target is a Large or smaller creature,
    // it has the Prone condition." No saving throw.
    let mut scenario = bear_and_target(CreatureSize::Large);
    // Every save would succeed, so a Prone target shows that none was asked for
    for ability in Ability::set() {
        scenario.probe("target").d20_force_outcome(
            D20CheckKind::SavingThrow(SavingThrowKind::Ability(ability)),
            D20CheckOutcome::Success,
        );
    }
    attack_with(&mut scenario, "bear", "target", CLAW);
    scenario.probe("target").assert_effect(PRONE);

    // Already Prone, a second Claw hit adds no second Prone
    scenario.probe("bear").end_turn();
    attack_with(&mut scenario, "bear", "target", CLAW);
    let target = scenario.entity("target");
    let prone = EffectId::from(PRONE);
    let prones = systems::effects::effects(&scenario.engine_state.world, target)
        .values()
        .filter(|instance| instance.effect_id == prone)
        .count();
    assert_eq!(prones, 1);
}

#[test]
fn the_brown_bears_claw_does_not_knock_a_huge_creature_prone() {
    let mut scenario = bear_and_target(CreatureSize::Huge);
    let hp = scenario.probe("target").hp();
    attack_with(&mut scenario, "bear", "target", CLAW);
    // The Claw hit; only the size kept the target standing
    assert!(scenario.probe("target").hp() < hp);
    scenario.probe("target").assert_no_effect(PRONE);
}

#[test]
fn the_brown_bears_bite_never_knocks_prone() {
    let mut scenario = bear_and_target(CreatureSize::Medium);
    attack_with(&mut scenario, "bear", "target", BITE);
    scenario.probe("target").assert_no_effect(PRONE);
}

#[test]
fn the_brown_bears_missed_claw_does_not_knock_prone() {
    let mut scenario = bear_and_target(CreatureSize::Medium);
    scenario
        .probe("bear")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
            D20CheckOutcome::Failure,
        )
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(CLAW))
        .target_entity("target")
        .perform();
    scenario.probe("target").assert_no_effect(PRONE);
}

#[test]
fn the_ghoul_makes_two_bites() {
    // SRD 5.2.1, Ghoul: "Multiattack. The ghoul makes two Bite attacks."
    let mut scenario = ghoul_scenario(fighter);
    attack_with(&mut scenario, "ghoul", "target", BITE);
    assert_eq!(scenario.probe("ghoul").resource("resource.action"), 0);
    assert_eq!(scenario.probe("ghoul").resource("resource.extra_attack"), 1);

    // The Claw is not in the Multiattack
    attack_with_fails(&mut scenario, "ghoul", "target", CLAW);

    attack_with(&mut scenario, "ghoul", "target", BITE);
    assert_eq!(scenario.probe("ghoul").resource("resource.extra_attack"), 0);
    scenario
        .event_filter()
        .actor("ghoul")
        .action_performed("action.melee_attack")
        .assert_event_count(2);
    attack_with_fails(&mut scenario, "ghoul", "target", BITE);
}

#[test]
fn the_ghouls_claw_is_an_action_of_its_own() {
    let mut scenario = ghoul_scenario(fighter);
    attack_with(&mut scenario, "ghoul", "target", CLAW);
    // The Claw spends the Action and starts no Multiattack: no Bite follows it
    assert_eq!(scenario.probe("ghoul").resource("resource.action"), 0);
    attack_with_fails(&mut scenario, "ghoul", "target", BITE);
    attack_with_fails(&mut scenario, "ghoul", "target", CLAW);
}

fn rat_scenario(rat: &str, monster: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster(rat, monster)
        .position([1.0, 0.0, 0.0], true)
        .spawn();
    scenario
}

#[test]
fn the_rat_s_bite_deals_1_even_on_a_critical_hit() {
    // SRD 5.2.1, Rat: "Hit: 1 Piercing damage." A critical hit doubles the
    // attack's damage dice, and a flat number has none to double.
    for outcome in [D20CheckOutcome::Success, D20CheckOutcome::CriticalSuccess] {
        let mut scenario = rat_scenario("rat", "monster.rat");
        let before = scenario.probe("fighter").hp();
        scenario
            .probe("rat")
            .d20_force_outcome(
                D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
                outcome,
            )
            .act("action.melee_attack")
            .target_entity("fighter")
            .perform();
        assert_eq!(
            scenario.probe("fighter").hp(),
            before - 1,
            "{outcome:?} deals 1"
        );
    }

    let mut engine_state = fixtures::engine::engine_state();
    let rat = spawn(&mut engine_state, "rat");
    let (slot, _) = weapon_slot(&engine_state, rat, "melee", "Bite");
    let roll = systems::loadout::weapon_damage_roll(&engine_state.world, rat, &slot);
    assert_eq!(roll.min_max_rolls(), [(1, 1, DamageType::Piercing)]);
    for crit in [false, true] {
        assert_eq!(roll.roll(crit).total, 1, "crit {crit}");
    }
}

#[test]
fn the_rat_leaves_a_reach_without_an_opportunity_attack() {
    // SRD 5.2.1, Rat, Agile: "The rat doesn't provoke an Opportunity Attack when
    // it moves out of an enemy's reach."
    let mut scenario = rat_scenario("rat", "monster.rat");
    scenario.movement("rat", [3.0, 0.0, 0.0]);
    scenario
        .probe("rat")
        .assert_position([3.0, 0.0, 0.0], Length::new::<meter>(0.01));
    scenario
        .react("fighter")
        .option_index(0)
        .assert_perform_fails();

    // A Giant Rat, which isn't agile, stops at the edge of the reach and the
    // fighter gets its Opportunity Attack.
    let mut scenario = rat_scenario("giant_rat", "monster.giant_rat");
    scenario.movement("giant_rat", [3.0, 0.0, 0.0]);
    let position = systems::geometry::get_foot_position(
        &scenario.engine_state.world,
        scenario.entity("giant_rat"),
    )
    .unwrap();
    assert!(position.x < 2.5, "stopped at the reach, at {position:?}");
    scenario.probe("fighter").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
        D20CheckOutcome::Failure,
    );
    scenario.react("fighter").option_index(0).perform();
}

#[test]
fn the_rat_sees_30_feet_in_the_dark() {
    let mut scenario = Scenario::new();
    scenario.spawn_monster("rat", "monster.rat").spawn();
    let rat = scenario.entity("rat");
    assert_eq!(
        systems::vision::darkvision_feet(&scenario.engine_state, rat),
        30
    );
}
