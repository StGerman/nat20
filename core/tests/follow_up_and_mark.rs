//! A hit that grants one more attack, and a mark (ENG-68 parts 7 and 8): the
//! Allosaurus's Claws, "If the target is a Large or smaller creature and the
//! allosaurus moved 30+ feet straight toward it immediately before the hit, the
//! target has the Prone condition, and the allosaurus can make one Bite attack
//! against it", and the Worg's Bite, "and the next attack roll made against the
//! target before the start of the worg's next turn has Advantage".
//!
//! The Claws' rider names its follow-up weapon (`follow_up`): after a charging
//! hit, one Bite against that target costs no Action. The Worg's rider lays
//! `effect.marked` until the start of its next turn: the next attack roll
//! against the target, by anyone, has Advantage and spends it. The blocks'
//! numbers are compared in the CR 1/2 and 2 files.

extern crate nat20_core;

use std::str::FromStr;

use nat20_core::{
    components::{
        actions::action::ActionContext,
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome},
        damage::AttackSource,
        id::EffectId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        time::TimeMode,
    },
    engine::event::EventKind,
    systems,
    test_utils::{players::HOST, scenario::Scenario},
};

const PRONE: &str = "effect.condition.prone";
const MARKED: &str = "effect.marked";
const MELEE_ATTACK: &str = "action.melee_attack";
const ACTION: &str = "resource.action";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

/// The radius of a spawned creature's space, as the engine shapes it.
fn radius(scenario: &Scenario, handle: &str) -> f32 {
    let shape =
        systems::geometry::get_shape(&scenario.engine_state.world, scenario.entity(handle))
            .unwrap();
    shape.shape.as_capsule().unwrap().radius
}

/// The slot `handle` holds the weapon named `name` in.
fn slot_of(scenario: &Scenario, handle: &str, name: &str) -> EquipmentSlot {
    let loadout = systems::loadout::loadout(&scenario.engine_state.world, scenario.entity(handle));
    *EquipmentSlot::weapon_slots()
        .iter()
        .find(|slot| {
            loadout
                .weapon_in_hand(slot)
                .is_some_and(|weapon| weapon.item().name == name)
        })
        .unwrap_or_else(|| panic!("no {name} in hand"))
}

/// A level 5 fighter at x = 14 meters, the Allosaurus `run` meters short of
/// where it stops beside the fighter, and a second fighter beside that stop.
/// Returns the stop.
fn allosaurus(run: f32) -> (Scenario, [f32; 3]) {
    let build = |stop: Option<f32>| {
        let mut scenario = Scenario::new();
        scenario
            .spawn_hero("fighter", "hero.fighter")
            .level(5)
            .position([14.0, 0.0, 0.0], true)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
        scenario
            .spawn_monster("attacker", "monster.allosaurus")
            .position([stop.map_or(0.0, |stop| stop - run), 0.0, 0.0], true)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
        let gap = radius(&scenario, "attacker") + radius(&scenario, "fighter") + 0.5;
        if let Some(stop) = stop {
            scenario
                .spawn_hero("bystander", "hero.fighter")
                .level(5)
                .position([stop, 0.0, gap], true)
                .time_mode(TimeMode::TurnBased { encounter_id: None })
                .spawn();
        }
        (scenario, 14.0 - gap)
    };
    let (_, stop) = build(None);
    let (scenario, _) = build(Some(stop));
    (scenario, [stop, 0.0, 0.0])
}

/// The Allosaurus walks to `stop` and strikes the fighter with its Claws, the
/// roll forced.
fn charge_and_claw(scenario: &mut Scenario, stop: [f32; 3], outcome: D20CheckOutcome) {
    scenario.movement("attacker", stop);
    let claws = ActionContext::melee_weapon(slot_of(scenario, "attacker", "Claws"));
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, outcome)
        .act(MELEE_ATTACK)
        .context_filter(move |context, _| context == &claws)
        .target_entity("fighter")
        .perform();
}

/// Whether the Allosaurus is offered a Bite that costs no Action.
fn free_bite_offered(scenario: &Scenario) -> bool {
    let bite = ActionContext::melee_weapon(slot_of(scenario, "attacker", "Bite"));
    systems::actions::available_actions(&scenario.engine_state, scenario.entity("attacker"))
        .get(&MELEE_ATTACK.into())
        .is_some_and(|uses| {
            uses.iter()
                .any(|(context, cost)| context == &bite && !cost.contains_key(&ACTION.into()))
        })
}

/// The Allosaurus bites `target`, the roll forced to miss.
fn bite(scenario: &mut Scenario, target: &str) {
    let bite = ActionContext::melee_weapon(slot_of(scenario, "attacker", "Bite"));
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure)
        .act(MELEE_ATTACK)
        .context_filter(move |context, _| context == &bite)
        .target_entity(target)
        .perform();
}

#[test]
fn the_claws_after_a_30_foot_charge_knock_prone_and_grant_one_bite_at_that_target() {
    // 10 m is just under 33 feet
    let (mut scenario, stop) = allosaurus(10.0);
    charge_and_claw(&mut scenario, stop, D20CheckOutcome::Success);
    assert!(scenario.probe("fighter").has_effect(PRONE));
    assert_eq!(scenario.probe("attacker").resource(ACTION), 0);
    assert!(free_bite_offered(&scenario));

    // Not at the creature beside it
    let context = ActionContext::melee_weapon(slot_of(&scenario, "attacker", "Bite"));
    scenario
        .probe("attacker")
        .act(MELEE_ATTACK)
        .context_filter(move |candidate, _| candidate == &context)
        .target_entity("bystander")
        .assert_perform_fails();

    // At the creature it hit, once
    bite(&mut scenario, "fighter");
    scenario
        .event_filter()
        .actor("attacker")
        .action_performed(MELEE_ATTACK)
        .assert_event_count(2);
    assert!(!free_bite_offered(&scenario));
    scenario
        .probe("attacker")
        .assert_action_unavailable(MELEE_ATTACK);
}

#[test]
fn no_bite_without_the_charge_nor_after_a_miss() {
    // 7 m is just under 23 feet: short of the charge
    for (run, outcome) in [
        (7.0, D20CheckOutcome::Success),
        (0.0, D20CheckOutcome::Success),
        (10.0, D20CheckOutcome::Failure),
    ] {
        let (mut scenario, stop) = allosaurus(run);
        charge_and_claw(&mut scenario, stop, outcome);
        assert!(!scenario.probe("fighter").has_effect(PRONE), "run {run}");
        assert!(!free_bite_offered(&scenario), "run {run}");
        scenario
            .probe("attacker")
            .assert_action_unavailable(MELEE_ATTACK);
    }
}

#[test]
fn the_granted_bite_lapses_at_the_start_of_the_allosaurus_next_turn() {
    let (mut scenario, stop) = allosaurus(10.0);
    charge_and_claw(&mut scenario, stop, D20CheckOutcome::Success);
    assert!(free_bite_offered(&scenario));
    scenario.probe("attacker").end_turn();
    assert!(!free_bite_offered(&scenario));
    // The new turn's Bite costs its Action
    bite(&mut scenario, "bystander");
    assert_eq!(scenario.probe("attacker").resource(ACTION), 0);
}

/// A level 5 fighter at the origin, a Worg beside it and a second Worg on its
/// other side.
fn worgs() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    for (handle, x) in [("attacker", 2.0), ("packmate", -2.0)] {
        scenario
            .spawn_monster(handle, "monster.worg")
            .owner(Some(HOST))
            .position([x, 0.0, 0.0], false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    scenario
}

fn worg_bite(scenario: &mut Scenario, worg: &str, outcome: D20CheckOutcome) {
    scenario
        .probe(worg)
        .d20_force_outcome(MELEE_ATTACK_ROLL, outcome)
        .act(MELEE_ATTACK)
        .target_entity("fighter")
        .perform();
}

/// Whether the last attack roll had Advantage from the mark.
fn last_roll_marked(scenario: &Scenario) -> bool {
    let marked =
        ModifierSource::Effect(EffectId::from_str(&format!("nat20_core::{MARKED}")).unwrap());
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { result, dc, .. }
                if matches!(dc.kind(), D20CheckKind::AttackRoll(_)) =>
            {
                Some(
                    result.advantage_tracker().summary().get(&marked)
                        == Some(&AdvantageType::Advantage),
                )
            }
            _ => None,
        })
        .next_back()
        .expect("no attack roll")
}

/// The Worgs and the fighter in a fight, the Worg first, then its packmate.
fn worg_fight() -> Scenario {
    let mut scenario = worgs();
    scenario
        .encounter()
        .initiative_order(vec!["attacker", "packmate", "fighter"])
        .build();
    to_turn(&mut scenario, "attacker");
    scenario
}

/// Ends turns in the fight until it is `handle`'s.
fn to_turn(scenario: &mut Scenario, handle: &str) {
    let entity = scenario.entity(handle);
    let current = |scenario: &Scenario| {
        scenario
            .engine_state
            .encounter_for_entity(entity)
            .unwrap()
            .current_entity()
    };
    let mut ended = 0;
    while current(scenario) != entity {
        let current = current(scenario);
        systems::combat::end_turn(&mut scenario.engine_state, current);
        scenario.update(0.0);
        ended += 1;
        assert!(ended < 10, "{handle} never got a turn");
    }
}

#[test]
fn the_worg_bite_gives_the_next_attack_roll_against_the_target_advantage_once() {
    // SRD 5.2.1, Worg, Bite: "Hit: 7 (1d8 + 3) Piercing damage, and the next
    // attack roll made against the target before the start of the worg's next
    // turn has Advantage."
    let mut scenario = worg_fight();
    worg_bite(&mut scenario, "attacker", D20CheckOutcome::Success);
    assert!(!last_roll_marked(&scenario));
    scenario.probe("fighter").assert_effect(MARKED);
    to_turn(&mut scenario, "packmate");

    // The next attack roll, by another creature, has Advantage and spends it
    worg_bite(&mut scenario, "packmate", D20CheckOutcome::Failure);
    assert!(last_roll_marked(&scenario));
    assert!(!scenario.probe("fighter").has_effect(MARKED));
    to_turn(&mut scenario, "attacker");

    // The one after it has none, and a miss marks no one
    worg_bite(&mut scenario, "attacker", D20CheckOutcome::Failure);
    assert!(!last_roll_marked(&scenario));
    assert!(!scenario.probe("fighter").has_effect(MARKED));
}

#[test]
fn the_mark_ends_at_the_start_of_the_worg_next_turn() {
    let mut scenario = worg_fight();
    worg_bite(&mut scenario, "attacker", D20CheckOutcome::Success);
    to_turn(&mut scenario, "packmate");
    // Other creatures' turns leave it
    to_turn(&mut scenario, "fighter");
    scenario.probe("fighter").assert_effect(MARKED);
    to_turn(&mut scenario, "attacker");
    // The Worg's next turn has started
    assert!(!scenario.probe("fighter").has_effect(MARKED));
    worg_bite(&mut scenario, "attacker", D20CheckOutcome::Failure);
    assert!(!last_roll_marked(&scenario));
}

#[test]
fn an_attack_on_the_web_holding_the_target_leaves_its_mark() {
    // Codex review finding 8: an attack on the web is made against the web, not
    // the creature it holds, so it neither gets the mark's Advantage nor spends it
    const DEX_SAVE: D20CheckKind = D20CheckKind::SavingThrow(
        nat20_core::components::saving_throw::SavingThrowKind::Ability(
            nat20_core::components::ability::Ability::Dexterity,
        ),
    );
    let mut scenario = worgs();
    scenario
        .spawn_monster("spider", "monster.giant_spider")
        .owner(Some(HOST))
        .position([0.0, 0.0, 2.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("fighter")
        .d20_force_outcome(DEX_SAVE, D20CheckOutcome::Failure);
    scenario
        .act("spider", "action.monster.giant_spider_web")
        .target_entity("fighter")
        .perform();
    scenario
        .probe("fighter")
        .assert_effect("effect.monster.giant_spider_web");
    worg_bite(&mut scenario, "attacker", D20CheckOutcome::Success);
    scenario.probe("fighter").assert_effect(MARKED);

    scenario
        .probe("packmate")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure)
        .act("action.attack_web")
        .target_entity("fighter")
        .perform();
    assert!(!last_roll_marked(&scenario));
    scenario.probe("fighter").assert_effect(MARKED);

    // The next attack on the fighter has it and spends it
    scenario.probe("packmate").end_turn();
    worg_bite(&mut scenario, "packmate", D20CheckOutcome::Failure);
    assert!(last_roll_marked(&scenario));
    assert!(!scenario.probe("fighter").has_effect(MARKED));
}
