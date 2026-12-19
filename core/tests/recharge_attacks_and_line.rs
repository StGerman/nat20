//! A Recharge on an attack, and a save in a Line (ENG-68 part 6): the Ape's
//! "Rock (Recharge 6). Ranged Attack Roll: +5, range 25/50 ft.", the Minotaur
//! of Baphomet's "Gore (Recharge 5–6). Melee Attack Roll: +6, reach 5 ft." with
//! its 10-foot charge, and the Ankheg's "Acid Spray (Recharge 6). Dexterity
//! Saving Throw: DC 12, each creature in a 30-foot-long, 5-foot-wide Line",
//! with its Bite that grapples and has Advantage against the creature it holds.
//!
//! A weapon with a Recharge names its own attack action (`attack_action`): the
//! loadout's attack action with its own id and cooldown. The weapon is offered
//! only through it, so once used the attack waits for its recharge roll. The
//! blocks' numbers are compared in the CR 1/2, 2 and 3 files.

extern crate nat20_core;

mod common;

use std::str::FromStr;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::{ActionContext, AttackRollProvider},
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome, RollMode},
        damage::AttackSource,
        id::{ActionId, ItemId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        items::inventory::ItemInstance,
        modifier::ModifierSource,
        resource::RechargeRule,
        rng,
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    engine::event::EventKind,
    registry::registry::{ActionsRegistry, ItemsRegistry},
    systems,
    test_utils::scenario::Scenario,
};

const ROCK: &str = "action.monster.ape_rock";
const GORE: &str = "action.monster.minotaur_of_baphomet_gore";
const ACID_SPRAY: &str = "action.monster.ankheg_acid_spray";
const ANKHEG_BITE: &str = "item.ankheg_bite";
const PRONE: &str = "effect.condition.prone";
const GRAPPLED: &str = "effect.condition.grappled";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const RANGED_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Ranged));
const DEX_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity));

fn id(action: &str) -> ActionId {
    ActionId::from_str(&format!("nat20_core::{action}")).unwrap()
}

/// A level 5 fighter at `fighter` and `monster` at the origin, each on its own
/// turn clock.
fn monster_and_fighter(monster: &str, fighter: [f32; 3]) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("attacker", monster)
        .position([0.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position(fighter, false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// The contexts the attacker is offered `action` in.
fn offered(scenario: &Scenario, action: &str) -> Vec<ActionContext> {
    systems::actions::available_actions(&scenario.engine_state, scenario.entity("attacker"))
        .get(&id(action))
        .map(|uses| uses.iter().map(|(context, _)| context.clone()).collect())
        .unwrap_or_default()
}

/// The slot the attacker holds the weapon named `name` in.
fn slot_of(scenario: &Scenario, name: &str) -> EquipmentSlot {
    let loadout =
        systems::loadout::loadout(&scenario.engine_state.world, scenario.entity("attacker"));
    *EquipmentSlot::weapon_slots()
        .iter()
        .find(|slot| {
            loadout
                .weapon_in_hand(slot)
                .is_some_and(|weapon| weapon.item().name == name)
        })
        .unwrap_or_else(|| panic!("no {name} in hand"))
}

fn on_cooldown(scenario: &Scenario, action: &str) -> Option<RechargeRule> {
    systems::actions::on_cooldown(
        &scenario.engine_state.world,
        scenario.entity("attacker"),
        &id(action),
    )
}

/// The last recharge roll in the log: (action, total, recharged).
fn last_recharge_roll(scenario: &Scenario) -> (ActionId, u32, bool) {
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::RechargeRolled {
                action,
                roll,
                recharged,
                ..
            } => Some((action.clone(), roll.total(), *recharged)),
            _ => None,
        })
        .next_back()
        .expect("no recharge roll")
}

#[test]
fn each_recharge_is_the_one_the_seed_states() {
    let seed = common::seed();
    // Rock and Gore are weapons, each with its own attack action
    for (row, entry, weapon, action, min) in [
        ("ape", "Rock", "item.ape_rock", ROCK, 6),
        (
            "minotaur-of-baphomet",
            "Gore",
            "item.minotaur_of_baphomet_gore",
            GORE,
            5,
        ),
    ] {
        let stated = if min == 6 {
            "Recharge 6"
        } else {
            "Recharge 5-6"
        };
        assert_eq!(seed[row]["uses"][entry], stated, "{row}");
        let item_id = ItemId::from_str(&format!("nat20_core::{weapon}")).unwrap();
        let Some(ItemInstance::Weapon(weapon)) = ItemsRegistry::get(&item_id) else {
            panic!("{weapon} is not a weapon");
        };
        assert_eq!(weapon.attack_action(), Some(&id(action)), "{item_id}");
        assert_eq!(
            ActionsRegistry::get(&id(action)).unwrap().cooldown,
            Some(RechargeRule::Roll(min)),
            "{action}"
        );
    }
    assert_eq!(seed["ankheg"]["uses"]["Acid Spray"], "Recharge 6");
    assert_eq!(
        ActionsRegistry::get(&id(ACID_SPRAY)).unwrap().cooldown,
        Some(RechargeRule::Roll(6))
    );
}

#[test]
fn a_recharge_weapon_is_offered_only_through_its_own_attack() {
    // The Ape's Rock is its only ranged weapon: no plain ranged attack with it
    let scenario = monster_and_fighter("monster.ape", [5.0, 0.0, 0.0]);
    let rock = slot_of(&scenario, "Rock");
    assert_eq!(
        offered(&scenario, ROCK),
        vec![ActionContext::ranged_weapon(rock)]
    );
    assert!(offered(&scenario, "action.ranged_attack").is_empty());
    // The Fist is a plain melee attack
    let fist = slot_of(&scenario, "Fist");
    assert_eq!(
        offered(&scenario, "action.melee_attack"),
        vec![ActionContext::melee_weapon(fist)]
    );

    // The Minotaur's Gore beside its Abyssal Glaive: each through its own action
    let scenario = monster_and_fighter("monster.minotaur_of_baphomet", [2.0, 0.0, 0.0]);
    let gore = slot_of(&scenario, "Gore");
    let glaive = slot_of(&scenario, "Abyssal Glaive");
    assert_eq!(
        offered(&scenario, GORE),
        vec![ActionContext::melee_weapon(gore)]
    );
    assert_eq!(
        offered(&scenario, "action.melee_attack"),
        vec![ActionContext::melee_weapon(glaive)]
    );
}

fn throw_rock(scenario: &mut Scenario, outcome: D20CheckOutcome) -> u32 {
    let before = scenario.probe("fighter").hp();
    scenario
        .probe("attacker")
        .d20_force_outcome(RANGED_ATTACK_ROLL, outcome)
        .act(ROCK)
        .target_entity("fighter")
        .perform();
    before - scenario.probe("fighter").hp()
}

#[test]
fn the_rock_hits_for_2d6_plus_3_and_waits_for_a_6_to_be_thrown_again() {
    // SRD 5.2.1, Ape, Rock (Recharge 6): "Ranged Attack Roll: +5, range 25/50
    // ft. Hit: 10 (2d6 + 3) Bludgeoning damage."
    rng::seed(68);
    let mut scenario = monster_and_fighter("monster.ape", [5.0, 0.0, 0.0]);
    scenario.probe("attacker").assert_action_available(ROCK);
    let damage = throw_rock(&mut scenario, D20CheckOutcome::Success);
    assert!((5..=15).contains(&damage), "{damage}");
    assert_eq!(on_cooldown(&scenario, ROCK), Some(RechargeRule::Roll(6)));
    scenario.probe("attacker").assert_action_unavailable(ROCK);

    let (mut low, mut high) = (0, 0);
    for _ in 0..60 {
        scenario.probe("attacker").end_turn();
        let (action, total, recharged) = last_recharge_roll(&scenario);
        assert_eq!(action, id(ROCK));
        assert_eq!(recharged, total == 6, "roll {total}");
        if recharged {
            high += 1;
            assert_eq!(on_cooldown(&scenario, ROCK), None);
            scenario.probe("attacker").assert_action_available(ROCK);
            throw_rock(&mut scenario, D20CheckOutcome::Failure);
        } else {
            low += 1;
            // The action is back at the turn's start; only the roll holds the Rock
            assert_eq!(scenario.probe("attacker").resource("resource.action"), 1);
            scenario.probe("attacker").assert_action_unavailable(ROCK);
        }
    }
    assert!(low > 0 && high > 0, "low {low}, high {high}");
}

#[test]
fn the_ape_makes_two_fist_attacks() {
    // SRD 5.2.1, Ape: "The ape makes two Fist attacks."
    let mut scenario = monster_and_fighter("monster.ape", [1.0, 0.0, 0.0]);
    for _ in 0..2 {
        scenario
            .probe("attacker")
            .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure)
            .act("action.melee_attack")
            .target_entity("fighter")
            .perform();
    }
    scenario
        .event_filter()
        .actor("attacker")
        .action_performed("action.melee_attack")
        .assert_event_count(2);
    scenario
        .probe("attacker")
        .assert_action_unavailable("action.melee_attack");
}

/// The radius of a spawned creature's space, as the engine shapes it.
fn radius(scenario: &Scenario, handle: &str) -> f32 {
    let shape =
        systems::geometry::get_shape(&scenario.engine_state.world, scenario.entity(handle))
            .unwrap();
    shape.shape.as_capsule().unwrap().radius
}

/// A level 5 fighter at x = 12 meters and the Minotaur at `x`, on the ground.
fn minotaur_at(x: f32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([12.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", "monster.minotaur_of_baphomet")
        .position([x, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

#[test]
fn the_gore_after_a_10_foot_charge_deals_3d6_more_and_knocks_prone_and_then_waits() {
    // SRD 5.2.1, Minotaur of Baphomet, Gore (Recharge 5–6): "Hit: 18 (4d6 + 4)
    // Piercing damage. If the target is a Large or smaller creature and the
    // minotaur moved 10+ feet straight toward it immediately before the hit,
    // the target takes an extra 10 (3d6) Piercing damage and has the Prone
    // condition."
    let probe = minotaur_at(0.0);
    let end = 12.0 - (radius(&probe, "attacker") + radius(&probe, "fighter") + 0.5);
    for walk in [true, false] {
        // 4 m is just over 13 feet
        let mut scenario = minotaur_at(if walk { end - 4.0 } else { end });
        if walk {
            scenario.movement("attacker", [end, 0.0, 0.0]);
        }
        let before = scenario.probe("fighter").hp();
        scenario
            .probe("attacker")
            .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
            .act(GORE)
            .target_entity("fighter")
            .perform();
        let lost = before - scenario.probe("fighter").hp();
        let (low, high) = if walk { (11, 46) } else { (8, 28) };
        assert!((low..=high).contains(&lost), "charged: {walk}, lost {lost}");
        assert_eq!(scenario.probe("fighter").has_effect(PRONE), walk);
        assert_eq!(on_cooldown(&scenario, GORE), Some(RechargeRule::Roll(5)));
        scenario.probe("attacker").assert_action_unavailable(GORE);
        // The Glaive is a plain attack, and the Gore spent the action
        scenario
            .probe("attacker")
            .assert_action_unavailable("action.melee_attack");
    }
}

/// The Ankheg at the origin; a fighter in the Line at 3 m, a second further
/// down it at 7.5 m, one beside it, one behind the Ankheg and one past its end.
fn spray_scenario() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("attacker", "monster.ankheg")
        .position([0.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    for (handle, position) in [
        ("fighter", [3.0, 0.0, 0.0]),
        ("further", [7.5, 0.0, 0.0]),
        ("beside", [3.0, 0.0, 2.5]),
        ("behind", [-3.0, 0.0, 0.0]),
        ("past", [12.0, 0.0, 0.0]),
    ] {
        scenario
            .spawn_hero(handle, "hero.fighter")
            .level(5)
            .position(position, false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    scenario
}

#[test]
fn the_acid_spray_catches_the_creatures_in_its_line_and_not_those_beside_it() {
    // SRD 5.2.1, Ankheg, Acid Spray (Recharge 6): "Dexterity Saving Throw: DC
    // 12, each creature in a 30-foot-long, 5-foot-wide Line. Failure: 14 (4d6)
    // Acid damage. Success: Half damage."
    let mut scenario = spray_scenario();
    let handles = ["fighter", "further", "beside", "behind", "past"];
    let before: Vec<u32> = handles.iter().map(|h| scenario.probe(*h).hp()).collect();
    scenario
        .probe("fighter")
        .d20_force_outcome(DEX_SAVE, D20CheckOutcome::Failure);
    scenario
        .probe("further")
        .d20_force_outcome(DEX_SAVE, D20CheckOutcome::Success);
    // Aimed level, at the height of the Ankheg's middle, down the x axis
    let shape =
        systems::geometry::get_shape(&scenario.engine_state.world, scenario.entity("attacker"))
            .unwrap();
    let height = shape.transform.translation.vector.y;
    scenario
        .act("attacker", ACID_SPRAY)
        .target_point([7.5, height, 0.0])
        .perform();
    for (handle, before) in handles.iter().zip(before) {
        let in_line = matches!(*handle, "fighter" | "further");
        scenario
            .event_filter()
            .actor(*handle)
            .d20_dc(DEX_SAVE, 12)
            .assert_event_count(usize::from(in_line));
        let lost = before - scenario.probe(*handle).hp();
        match *handle {
            "fighter" => assert!((4..=24).contains(&lost), "{handle}: {lost}"),
            "further" => assert!((2..=12).contains(&lost), "{handle}: {lost}"),
            _ => assert_eq!(lost, 0, "{handle}"),
        }
    }
    scenario
        .event_filter()
        .actor("attacker")
        .d20_dc(DEX_SAVE, 12)
        .assert_event_count(0);
    assert_eq!(
        on_cooldown(&scenario, ACID_SPRAY),
        Some(RechargeRule::Roll(6))
    );
    scenario
        .probe("attacker")
        .assert_action_unavailable(ACID_SPRAY);
}

/// The Advantage the Ankheg's Bite itself gives against the fighter, if any.
fn bite_advantage(scenario: &Scenario) -> bool {
    let world = &scenario.engine_state.world;
    let (actor, target) = (scenario.entity("attacker"), scenario.entity("fighter"));
    let (_, check) = systems::loadout::loadout(world, actor).attack_roll(
        world,
        actor,
        target,
        &ActionContext::melee_weapon(slot_of(scenario, "Bite")),
    );
    let advantage = check
        .advantage_tracker()
        .summary()
        .get(&ModifierSource::Item(
            ItemId::from_str(&format!("nat20_core::{ANKHEG_BITE}")).unwrap(),
        ))
        == Some(&AdvantageType::Advantage);
    assert_eq!(
        check.advantage_tracker().roll_mode() == RollMode::Advantage,
        advantage
    );
    advantage
}

#[test]
fn the_bite_grapples_and_has_advantage_against_the_creature_it_holds() {
    // SRD 5.2.1, Ankheg, Bite: "Melee Attack Roll: +5 (with Advantage if the
    // target is Grappled by the ankheg), reach 5 ft. ... If the target is a
    // Large or smaller creature, it has the Grappled condition (escape DC 13)."
    let mut scenario = monster_and_fighter("monster.ankheg", [2.5, 0.0, 0.0]);
    assert!(!bite_advantage(&scenario));
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    scenario.probe("fighter").assert_effect(GRAPPLED);
    assert_eq!(
        systems::grapple::grapplers(&scenario.engine_state, scenario.entity("fighter")),
        vec![scenario.entity("attacker")]
    );
    assert!(bite_advantage(&scenario));
}
