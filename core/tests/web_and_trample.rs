//! ENG-68 parts 17 and 18: a web that restrains until it is destroyed (the Giant
//! Spider's Web, the Ettercap's Web Strand) and the Ettercap's Reel that pulls a
//! creature its web holds, and a charge that moves through smaller creatures and
//! tramples them (the Centaur Trooper's Trampling Charge). The blocks' numbers
//! are compared in `srd_bestiary_cr_1.rs` and `srd_bestiary_cr_2.rs`.

extern crate nat20_core;

mod common;

use std::str::FromStr;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::{ActionContext, ActionResultComponent},
        activity::ActivityState,
        d20::{D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageRoll, DamageType},
        effects::condition_immunity::ConditionImmunities,
        health::hit_points::HitPoints,
        id::{ActionId, ItemId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::{ModifierMap, ModifierSource},
        resource::RechargeRule,
        saving_throw::SavingThrowKind,
        time::{TimeMode, TimeStep, TurnBoundary},
    },
    engine::event::EventKind,
    registry::registry::ActionsRegistry,
    systems,
    test_utils::scenario::Scenario,
};
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const RANGED_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Ranged));
const DEX_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity));
const STR_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Strength));

const RESTRAINED: &str = "effect.condition.restrained";
const POISONED: &str = "effect.condition.poisoned";
const PRONE: &str = "effect.condition.prone";
const GRAPPLED: &str = "effect.condition.grappled";
const SPIDER_WEB: &str = "action.monster.giant_spider_web";
const SPIDER_WEBBED: &str = "effect.monster.giant_spider_web";
const WEB_STRAND: &str = "action.monster.ettercap_web_strand";
const STRANDED: &str = "effect.monster.ettercap_web_strand";
const REEL: &str = "action.monster.ettercap_reel";
const CHARGE: &str = "action.monster.centaur_trooper_trampling_charge";
const ATTACK_WEB: &str = "action.attack_web";

fn feet(value: f32) -> f32 {
    Length::new::<foot>(value).get::<meter>()
}

/// Spawns `handle` (a hero template) at `x` feet along x and `z` feet along z,
/// with 500 Hit Points so the dice never drop it.
fn hero(scenario: &mut Scenario, handle: &str, id: &str, x: f32, z: f32) {
    scenario
        .spawn_hero(handle, id)
        // The levels the test templates fill without a pending choice
        .level(match id {
            "hero.cleric" => 2,
            "hero.wizard" => 7,
            _ => 5,
        })
        .position([feet(x), 0.0, feet(z)], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let entity = scenario.entity(handle);
    scenario
        .engine_state
        .world
        .insert_one(entity, HitPoints::new(500))
        .unwrap();
}

/// `block` at the origin as "attacker", a Fighter `distance` feet away along x
/// and a Cleric beside the Fighter.
fn block_and_heroes(block: &str, distance: f32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("attacker", &format!("monster.{block}"))
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    hero(&mut scenario, "fighter", "hero.fighter", distance, 0.0);
    hero(&mut scenario, "cleric", "hero.cleric", distance, 5.0);
    scenario
}

/// The attacker's `action` on the Fighter, whose Dexterity save comes out
/// `outcome`.
fn web(scenario: &mut Scenario, action: &str, outcome: D20CheckOutcome) {
    scenario
        .probe("fighter")
        .d20_force_outcome(DEX_SAVE, outcome);
    scenario
        .act("attacker", action)
        .target_entity("fighter")
        .perform();
}

fn has(scenario: &mut Scenario, handle: &str, effect: &str) -> bool {
    scenario.probe(handle).has_effect(effect)
}

/// The Cleric hits the web holding the Fighter with the weapon in its main hand.
fn hit_web(scenario: &mut Scenario) {
    scenario
        .probe("cleric")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act(ATTACK_WEB)
        .context_filter(|context, _| {
            context == &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
        })
        .target_entity("fighter")
        .perform();
}

#[test]
fn each_web_and_the_charge_recharge_on_5_6_as_the_seed_states() {
    let seed = common::seed();
    for (row, entry, action) in [
        ("giant-spider", "Web", SPIDER_WEB),
        ("ettercap", "Web Strand", WEB_STRAND),
        ("centaur-trooper", "Trampling Charge", CHARGE),
    ] {
        assert_eq!(seed[row]["uses"][entry], "Recharge 5-6", "{row}");
        assert_eq!(
            ActionsRegistry::get(&ActionId::from_str(action).unwrap())
                .unwrap()
                .cooldown,
            Some(RechargeRule::Roll(5)),
            "{action}"
        );
    }
}

#[test]
fn the_spiders_web_restrains_on_a_failed_dc_13_dexterity_save() {
    // "Dexterity Saving Throw: DC 13, one creature the spider can see within 60
    // feet. Failure: The target has the Restrained condition until the web is
    // destroyed"
    let mut scenario = block_and_heroes("giant_spider", 50.0);
    web(&mut scenario, SPIDER_WEB, D20CheckOutcome::Failure);
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(DEX_SAVE, 13)
        .assert_event_count(1);
    assert!(has(&mut scenario, "fighter", SPIDER_WEBBED));
    assert!(has(&mut scenario, "fighter", RESTRAINED));
    // It lasts: turns pass and the web holds
    for _ in 0..3 {
        scenario.probe("fighter").end_turn();
        scenario.probe("attacker").end_turn();
    }
    assert!(has(&mut scenario, "fighter", RESTRAINED));
}

#[test]
fn a_successful_save_against_a_web_has_no_effect() {
    let mut scenario = block_and_heroes("giant_spider", 10.0);
    web(&mut scenario, SPIDER_WEB, D20CheckOutcome::Success);
    assert!(!has(&mut scenario, "fighter", SPIDER_WEBBED));
    assert!(!has(&mut scenario, "fighter", RESTRAINED));
}

#[test]
fn the_web_strand_takes_a_large_or_smaller_creature_within_30_feet_at_dc_12() {
    // "Dexterity Saving Throw: DC 12, one Large or smaller creature the ettercap
    // can see within 30 feet."
    let mut scenario = block_and_heroes("ettercap", 25.0);
    web(&mut scenario, WEB_STRAND, D20CheckOutcome::Failure);
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(DEX_SAVE, 12)
        .assert_event_count(1);
    assert!(has(&mut scenario, "fighter", STRANDED));
    assert!(has(&mut scenario, "fighter", RESTRAINED));
}

#[test]
fn a_web_is_attacked_at_ac_10_and_destroyed_at_5_damage_freeing_the_creature() {
    // "(AC 10; HP 5; ...)": the attack is on the web, not the creature it holds
    let mut scenario = block_and_heroes("giant_spider", 10.0);
    web(&mut scenario, SPIDER_WEB, D20CheckOutcome::Failure);
    let fighter_hp = scenario.probe("fighter").hp();
    let mut hits = 0;
    while has(&mut scenario, "fighter", SPIDER_WEBBED) {
        assert!(hits < 10, "the web outlasted 10 hits");
        hit_web(&mut scenario);
        scenario.probe("cleric").end_turn();
        hits += 1;
    }
    scenario
        .event_filter()
        .actor("cleric")
        .d20_dc(MELEE_ATTACK_ROLL, 10)
        .assert_event_count(hits);
    assert!(!has(&mut scenario, "fighter", RESTRAINED));
    assert_eq!(scenario.probe("fighter").hp(), fighter_hp);
}

#[test]
fn only_a_creature_a_web_holds_can_have_its_web_attacked() {
    let mut scenario = block_and_heroes("giant_spider", 10.0);
    scenario
        .probe("cleric")
        .act(ATTACK_WEB)
        .target_entity("fighter")
        .assert_perform_fails();
}

#[test]
fn the_web_is_vulnerable_to_fire_and_immune_to_poison_and_psychic() {
    // "Vulnerability to Fire damage; Immunity to Poison and Psychic damage";
    // the Ettercap's is also immune to Bludgeoning
    let flat = |amount: i32, damage_type: DamageType| {
        DamageRoll::new(ModifierMap::from(ModifierSource::Base, amount), damage_type).roll(false)
    };
    for (block, action, effect, immune) in [
        (
            "giant_spider",
            SPIDER_WEB,
            SPIDER_WEBBED,
            vec![DamageType::Poison, DamageType::Psychic],
        ),
        (
            "ettercap",
            WEB_STRAND,
            STRANDED,
            vec![
                DamageType::Bludgeoning,
                DamageType::Poison,
                DamageType::Psychic,
            ],
        ),
    ] {
        let mut scenario = block_and_heroes(block, 10.0);
        web(&mut scenario, action, D20CheckOutcome::Failure);
        let fighter = scenario.entity("fighter");
        for damage_type in immune {
            let taken = nat20_core::components::effects::web::damage(
                &mut scenario.engine_state,
                fighter,
                &flat(20, damage_type),
            )
            .unwrap();
            assert_eq!(taken.total, 0, "{block}: {damage_type:?}");
            assert!(has(&mut scenario, "fighter", effect), "{block}");
        }
        // 2 Slashing leaves the web at 3 Hit Points; 2 Fire, doubled, destroys it
        nat20_core::components::effects::web::damage(
            &mut scenario.engine_state,
            fighter,
            &flat(2, DamageType::Slashing),
        );
        assert!(has(&mut scenario, "fighter", effect), "{block}");
        let taken = nat20_core::components::effects::web::damage(
            &mut scenario.engine_state,
            fighter,
            &flat(2, DamageType::Fire),
        )
        .unwrap();
        assert_eq!(taken.total, 4, "{block}");
        assert!(!has(&mut scenario, "fighter", effect), "{block}");
        assert!(!has(&mut scenario, "fighter", RESTRAINED), "{block}");
    }
}

#[test]
fn reel_pulls_a_creature_its_strand_holds_up_to_25_feet_straight_toward_it() {
    // "The ettercap pulls one creature within 30 feet of itself that is
    // Restrained by its Web Strand up to 25 feet straight toward itself."
    for (start, end) in [(30.0, 5.0), (15.0, 5.0)] {
        let mut scenario = block_and_heroes("ettercap", start);
        web(&mut scenario, WEB_STRAND, D20CheckOutcome::Failure);
        scenario
            .act("attacker", REEL)
            .target_entity("fighter")
            .perform();
        let position = scenario.probe("fighter").position();
        assert!(
            (position.x - feet(end)).abs() < feet(0.5) && position.z.abs() < feet(0.5),
            "from {start} feet: {position:?}"
        );
        // A Bonus Action
        assert_eq!(
            scenario
                .probe("attacker")
                .resource("nat20_core::resource.bonus_action"),
            0
        );
    }
}

#[test]
fn reel_stops_the_creature_beside_whoever_stands_between() {
    let mut scenario = block_and_heroes("ettercap", 30.0);
    // Two feet off the line: the ettercap sees past, the fighter doesn't get past
    hero(&mut scenario, "wizard", "hero.wizard", 15.0, 2.0);
    web(&mut scenario, WEB_STRAND, D20CheckOutcome::Failure);
    scenario
        .act("attacker", REEL)
        .target_entity("fighter")
        .auto_update(false)
        .perform();
    let fighter = scenario.entity("fighter");
    let mut pulled = false;
    for _ in 0..60 {
        scenario.engine_state.update(0.1);
        let activity = scenario
            .engine_state
            .world
            .get::<&ActivityState>(fighter)
            .unwrap();
        pulled |= matches!(&*activity, ActivityState::Displaced { pulled: true, .. });
    }
    assert!(pulled, "a pull says it is one");
    let gap = systems::geometry::distance_between_entities(
        &scenario.engine_state.world,
        fighter,
        scenario.entity("wizard"),
    )
    .unwrap()
    .get::<foot>();
    let position = scenario.probe("fighter").position();
    assert!(gap > 0.0 && gap < 0.5, "beside the wizard: {gap}");
    assert!(position.x > feet(15.0), "on its own side: {position:?}");
}

#[test]
fn reel_takes_only_a_creature_restrained_by_its_own_web_strand() {
    let mut scenario = block_and_heroes("ettercap", 20.0);
    scenario
        .act("attacker", REEL)
        .target_entity("fighter")
        .assert_perform_fails();
    // Restrained by another web is not enough
    let mut scenario = block_and_heroes("ettercap", 20.0);
    scenario
        .spawn_monster("spider", "monster.giant_spider")
        .position([feet(20.0), 0.0, feet(-15.0)], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("fighter")
        .d20_force_outcome(DEX_SAVE, D20CheckOutcome::Failure);
    scenario
        .act("spider", SPIDER_WEB)
        .target_entity("fighter")
        .perform();
    assert!(has(&mut scenario, "fighter", RESTRAINED));
    scenario
        .act("attacker", REEL)
        .target_entity("fighter")
        .assert_perform_fails();
}

#[test]
fn the_ettercaps_bite_poisons_until_the_start_of_its_next_turn() {
    // "Hit: 5 (1d6 + 2) Piercing damage plus 2 (1d4) Poison damage, and the
    // target has the Poisoned condition until the start of the ettercap's next
    // turn."
    let mut scenario = block_and_heroes("ettercap", 5.0);
    let attacker = scenario.entity("attacker");
    let bite = ItemId::from_str("item.ettercap_bite").unwrap();
    let slot = [EquipmentSlot::MeleeMainHand, EquipmentSlot::MeleeOffHand]
        .into_iter()
        .find(|slot| {
            systems::loadout::loadout(&scenario.engine_state.world, attacker).item_in_slot(slot)
                == Some(&bite)
        })
        .expect("the bite is in a hand");
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity("fighter")
        .perform();
    assert!(has(&mut scenario, "fighter", POISONED));
    let (fighter, attacker) = (scenario.entity("fighter"), scenario.entity("attacker"));
    systems::time::advance_time(
        &mut scenario.engine_state,
        fighter,
        TimeStep::TurnBoundary {
            entity: attacker,
            boundary: TurnBoundary::Start,
        },
    );
    scenario.engine_state.update(0.0);
    assert!(!has(&mut scenario, "fighter", POISONED));
}

/// The centaur charges to `x` feet along x; each hero's Strength save comes out
/// `outcome`.
fn charge(scenario: &mut Scenario, x: f32, outcome: D20CheckOutcome) {
    for handle in ["fighter", "cleric"] {
        scenario.probe(handle).d20_force_outcome(STR_SAVE, outcome);
    }
    scenario
        .act("attacker", CHARGE)
        .target_point([feet(x), 0.0, 0.0])
        .perform();
}

/// The centaur at the origin, the Fighter 15 feet ahead on its line and the
/// Cleric 30 feet ahead.
fn charge_scenario() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("attacker", "monster.centaur_trooper")
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    hero(&mut scenario, "fighter", "hero.fighter", 15.0, 0.0);
    hero(&mut scenario, "cleric", "hero.cleric", 30.0, 0.0);
    scenario
}

#[test]
fn the_charge_tramples_each_medium_creature_whose_space_it_enters() {
    // "The centaur moves up to its Speed [...] and can move through the spaces
    // of Medium or smaller creatures. Each creature whose space the centaur
    // enters is targeted once by the following effect. Strength Saving Throw: DC
    // 14. Failure: 7 (1d6 + 4) Bludgeoning damage, and the target has the Prone
    // condition."
    let mut scenario = charge_scenario();
    let before = [
        scenario.probe("fighter").hp(),
        scenario.probe("cleric").hp(),
    ];
    charge(&mut scenario, 45.0, D20CheckOutcome::Failure);
    for (handle, before) in ["fighter", "cleric"].into_iter().zip(before) {
        scenario
            .event_filter()
            .actor(handle)
            .d20_dc(STR_SAVE, 14)
            .assert_event_count(1);
        let damage = before - scenario.probe(handle).hp();
        assert!((5..=10).contains(&damage), "{handle}: {damage}");
        assert!(has(&mut scenario, handle, PRONE), "{handle}");
    }
    let position = scenario.probe("attacker").position();
    assert!((position.x - feet(45.0)).abs() < feet(0.5), "{position:?}");
    // A Bonus Action
    assert_eq!(
        scenario
            .probe("attacker")
            .resource("nat20_core::resource.bonus_action"),
        0
    );
}

#[test]
fn each_failed_saves_1d6_plus_4_is_logged_as_a_damage_roll_before_the_damage() {
    // Codex review finding 5: the charge's damage is a logged damage roll, the
    // same roll its result carries
    let mut scenario = charge_scenario();
    charge(&mut scenario, 45.0, D20CheckOutcome::Failure);
    let centaur = scenario.entity("attacker");
    let mut rolled = None;
    let mut results = 0;
    // The filter lists the newest event first
    for event in scenario.event_filter().filter().into_iter().rev() {
        match &event.kind {
            EventKind::DamageRollResolved { actor, result } if actor.id() == centaur => {
                rolled = Some(result.clone());
            }
            EventKind::ActionResult {
                result,
                action: Some(action),
                ..
            } if action
                .to_string()
                .ends_with("centaur_trooper_trampling_charge") =>
            {
                for component in &result.components {
                    if let ActionResultComponent::Damage(damage) = component {
                        assert_eq!(damage.damage_roll, rolled.take(), "logged first");
                        results += 1;
                    }
                }
            }
            _ => {}
        }
    }
    assert_eq!(results, 2);
}

#[test]
fn a_successful_save_against_the_charge_has_no_effect() {
    let mut scenario = charge_scenario();
    let before = scenario.probe("fighter").hp();
    charge(&mut scenario, 45.0, D20CheckOutcome::Success);
    assert_eq!(scenario.probe("fighter").hp(), before);
    assert!(!has(&mut scenario, "fighter", PRONE));
}

#[test]
fn a_creature_beside_the_line_or_beyond_its_end_is_not_trampled() {
    let mut scenario = charge_scenario();
    // The Cleric stays 30 feet ahead; the charge ends at 20 feet, its space
    // reaching 25 feet. A third hero stands 10 feet to the side of the line.
    hero(&mut scenario, "wizard", "hero.wizard", 10.0, 10.0);
    scenario
        .probe("wizard")
        .d20_force_outcome(STR_SAVE, D20CheckOutcome::Failure);
    charge(&mut scenario, 20.0, D20CheckOutcome::Failure);
    for handle in ["cleric", "wizard"] {
        scenario
            .event_filter()
            .actor(handle)
            .d20_dc(STR_SAVE, 14)
            .assert_event_count(0);
    }
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(STR_SAVE, 14)
        .assert_event_count(1);
}

#[test]
fn the_charge_stops_short_of_a_large_creature_and_provokes_no_opportunity_attack() {
    // Only "Medium or smaller creatures" are moved through; "without provoking
    // Opportunity Attacks"
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("attacker", "monster.centaur_trooper")
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    // The Fighter beside the centaur, the Cleric beyond a Large centaur that
    // stands 8 feet off the line, its space in the way but not its body
    hero(&mut scenario, "fighter", "hero.fighter", 0.0, -7.5);
    scenario
        .spawn_monster("large", "monster.centaur_trooper")
        .position([feet(25.0), 0.0, feet(8.0)], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    hero(&mut scenario, "cleric", "hero.cleric", 35.0, 0.0);
    charge(&mut scenario, 45.0, D20CheckOutcome::Failure);
    let position = scenario.probe("attacker").position();
    assert!(
        // Where the two 10-foot spaces touch: 6 feet short of the Large one
        position.x <= feet(19.0) + feet(0.5) && position.x > feet(14.0),
        "{position:?}"
    );
    for handle in ["cleric", "large", "fighter"] {
        scenario
            .event_filter()
            .actor(handle)
            .d20_dc(STR_SAVE, 14)
            .assert_event_count(0);
    }
    assert_eq!(
        scenario
            .probe("fighter")
            .resource("nat20_core::resource.reaction"),
        1
    );
}

/// The centaur's Pike (main hand) hits the Fighter, or `assert_perform_fails`.
fn pike(scenario: &mut Scenario, hits: bool) {
    let mut act = scenario.probe("attacker");
    let act = act
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(|context, _| {
            context == &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
        })
        .target_entity("fighter");
    if hits {
        act.perform();
    } else {
        act.assert_perform_fails();
    }
}

/// The centaur's Longbow hits the Fighter.
fn longbow(scenario: &mut Scenario) {
    scenario
        .probe("attacker")
        .d20_force_outcome(RANGED_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.ranged_attack")
        .target_entity("fighter")
        .perform();
}

#[test]
fn the_centaur_makes_two_attacks_with_pike_or_longbow_in_any_combination() {
    // "The centaur makes two attacks, using Pike or Longbow in any combination."
    for order in [["pike", "pike"], ["pike", "longbow"], ["longbow", "pike"]] {
        let mut scenario = block_and_heroes("centaur_trooper", 10.0);
        for weapon in order {
            match weapon {
                "pike" => pike(&mut scenario, true),
                _ => longbow(&mut scenario),
            }
        }
        // Two in all
        pike(&mut scenario, false);
    }
}

#[test]
fn a_creature_immune_to_restrained_gets_no_strand_and_reel_can_t_pull_it() {
    // Codex review finding 19: Reel pulls "one creature [...] that is
    // Restrained by its Web Strand"; a creature that can't be Restrained is not
    let mut scenario = block_and_heroes("ettercap", 20.0);
    let fighter = scenario.entity("fighter");
    scenario
        .engine_state
        .world
        .insert_one(fighter, ConditionImmunities(vec!["restrained".to_string()]))
        .unwrap();
    web(&mut scenario, WEB_STRAND, D20CheckOutcome::Failure);
    assert!(!has(&mut scenario, "fighter", RESTRAINED));
    assert!(!has(&mut scenario, "fighter", STRANDED));
    scenario
        .act("attacker", REEL)
        .target_entity("fighter")
        .assert_perform_fails();
}

/// The roll mode of `handle`'s last melee attack roll.
fn last_attack_roll_mode(scenario: &Scenario, handle: &str) -> RollMode {
    let entity = scenario.entity(handle);
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .rev()
        .find_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { actor, result, .. }
                if actor.id() == entity && result.check.kind() == &MELEE_ATTACK_ROLL =>
            {
                Some(result.check.advantage_tracker().roll_mode())
            }
            _ => None,
        })
        .expect("a melee attack roll")
}

#[test]
fn an_attack_on_a_web_takes_no_advantage_from_the_restrained_creature_it_holds() {
    // Codex review 26: "Attack rolls against the [Restrained] creature have
    // Advantage", but the attack is on the web (AC 10), not on the creature
    let mut scenario = block_and_heroes("giant_spider", 10.0);
    web(&mut scenario, SPIDER_WEB, D20CheckOutcome::Failure);
    assert!(has(&mut scenario, "fighter", RESTRAINED));
    hit_web(&mut scenario);
    assert_eq!(last_attack_roll_mode(&scenario, "cleric"), RollMode::Normal);
}

#[test]
fn an_attack_on_a_web_lays_no_rider_on_the_creature_it_holds() {
    // Codex review 25: a hit on the web is no hit on the creature, so a Claw
    // that grapples what it hits grapples no one
    let mut scenario = block_and_heroes("giant_spider", 10.0);
    scenario
        .spawn_monster("crab", "monster.giant_crab")
        .position([feet(10.0), 0.0, feet(-5.0)], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    web(&mut scenario, SPIDER_WEB, D20CheckOutcome::Failure);
    let fighter_hp = scenario.probe("fighter").hp();
    scenario
        .probe("crab")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act(ATTACK_WEB)
        .target_entity("fighter")
        .perform();
    scenario
        .event_filter()
        .actor("crab")
        .d20_dc(MELEE_ATTACK_ROLL, 10)
        .assert_event_count(1);
    assert!(!has(&mut scenario, "fighter", GRAPPLED));
    assert_eq!(scenario.probe("fighter").hp(), fighter_hp);
}

#[test]
fn a_centaur_at_speed_0_charges_nowhere() {
    // Codex review 27: "The centaur moves up to its Speed": Grappled, its Speed
    // is 0, and it neither moves nor tramples
    let mut scenario = charge_scenario();
    scenario
        .probe("attacker")
        .apply_effect("effect.condition.grappled");
    charge(&mut scenario, 45.0, D20CheckOutcome::Failure);
    let position = scenario.probe("attacker").position();
    assert!(position.x.abs() < feet(0.5), "{position:?}");
    for handle in ["fighter", "cleric"] {
        scenario
            .event_filter()
            .actor(handle)
            .d20_dc(STR_SAVE, 14)
            .assert_event_count(0);
        assert!(!has(&mut scenario, handle, PRONE), "{handle}");
    }
}

#[test]
fn a_creature_entered_before_the_charge_stops_is_trampled() {
    // Review finding 7 on core #153: the Fighter 20 feet ahead, a Large
    // centaur 25 feet ahead and 8 feet off the line. The charge stops short of
    // the Large one, after its space has entered the Fighter's: the Fighter
    // saves once
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("attacker", "monster.centaur_trooper")
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    hero(&mut scenario, "fighter", "hero.fighter", 20.0, 0.0);
    hero(&mut scenario, "cleric", "hero.cleric", 0.0, -30.0);
    scenario
        .spawn_monster("large", "monster.centaur_trooper")
        .position([feet(25.0), 0.0, feet(8.0)], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    charge(&mut scenario, 45.0, D20CheckOutcome::Failure);
    let position = scenario.probe("attacker").position();
    assert!(position.x < feet(20.0), "stopped short: {position:?}");
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(STR_SAVE, 14)
        .assert_event_count(1);
}

#[test]
fn a_frightened_centaur_cannot_charge_closer_to_the_source_of_its_fear() {
    // Review finding 6 on core #153. The charge spares the centaur Opportunity
    // Attacks, not its fear: "You can't willingly move closer to the source of
    // fear." A Lion 12 feet ahead and 7 to the side roars; a charge along x
    // would come closer to it and is refused, spending nothing; one away is not
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("attacker", "monster.centaur_trooper")
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("lion", "monster.lion")
        .position([feet(12.0), 0.0, feet(7.0)], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario.probe("attacker").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom)),
        D20CheckOutcome::Failure,
    );
    scenario
        .probe("lion")
        .act("action.monster.lion_roar")
        .target_entity("attacker")
        .perform();
    assert!(has(
        &mut scenario,
        "attacker",
        "effect.condition.frightened"
    ));
    let start = scenario.probe("attacker").position();
    scenario
        .act("attacker", CHARGE)
        .target_point([feet(10.0), 0.0, 0.0])
        .assert_perform_fails();
    assert_eq!(scenario.probe("attacker").position(), start);
    assert_eq!(
        scenario
            .probe("attacker")
            .resource("nat20_core::resource.bonus_action"),
        1
    );
    scenario
        .act("attacker", CHARGE)
        .target_point([feet(-20.0), 0.0, 0.0])
        .perform();
    assert!(scenario.probe("attacker").position().x < feet(-15.0));
}

/// The centaur at the origin, and a Large centaur at each of `blockers` (x, z
/// in feet); the Fighter at `fighter`, the Cleric well off the line.
fn blocked_charge(fighter: (f32, f32), blockers: &[(f32, f32)]) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("attacker", "monster.centaur_trooper")
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    hero(
        &mut scenario,
        "fighter",
        "hero.fighter",
        fighter.0,
        fighter.1,
    );
    hero(&mut scenario, "cleric", "hero.cleric", 0.0, -30.0);
    for (index, (x, z)) in blockers.iter().enumerate() {
        scenario
            .spawn_monster(&format!("large_{index}"), "monster.centaur_trooper")
            .position([feet(*x), 0.0, feet(*z)], true)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    scenario
}

#[test]
fn a_creature_past_the_line_end_is_not_trampled_before_the_charge_reaches_it() {
    // Copilot on core #170: a 20-foot charge, the Fighter at (23, 4) feet and a
    // Large centaur at (22, -8). The charge stops at 16 feet, short of the Large
    // one, 8 feet from the Fighter's centre: its space never entered the
    // Fighter's, so no save
    let mut scenario = blocked_charge((23.0, 4.0), &[(22.0, -8.0)]);
    charge(&mut scenario, 20.0, D20CheckOutcome::Failure);
    let position = scenario.probe("attacker").position();
    assert!(
        (position.x - feet(16.0)).abs() < feet(0.5),
        "stopped at 16 feet: {position:?}"
    );
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(STR_SAVE, 14)
        .assert_event_count(0);
}

#[test]
fn the_charge_stops_at_the_first_blocker_its_space_would_touch() {
    // Copilot on core #170: a 45-foot charge with Large centaurs at (19, 6) and
    // (15, -9) feet, both off the line so it can see its end. The nearer to the
    // line comes first by the trample's measure, but the farther one's space is
    // touched first, at 10.6 feet: the charge stops there, not inside its space
    let mut scenario = blocked_charge((0.0, 30.0), &[(19.0, 6.0), (15.0, -9.0)]);
    charge(&mut scenario, 45.0, D20CheckOutcome::Failure);
    let position = scenario.probe("attacker").position();
    let off_line = scenario.probe("large_1").position();
    let apart = ((position.x - off_line.x).powi(2) + (position.z - off_line.z).powi(2)).sqrt();
    assert!(apart >= feet(9.95), "{apart} m apart: {position:?}");
    assert!(position.x < feet(10.8), "{position:?}");
}
