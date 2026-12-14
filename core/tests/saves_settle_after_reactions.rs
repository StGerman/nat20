//! A save's consequences follow the save once it is settled, after any reaction
//! that changes it: Fighter, Indomitable ("If you fail a saving throw, you can
//! reroll it with a bonus equal to your Fighter level"). One test for each path
//! that rolls a save outside an action's own timeline: a weapon rider (the
//! Bearded Devil's Infernal Glaive), a death action (the Magmin's Death Burst), a
//! charge (the Centaur Trooper's Trampling Charge) and an aura (the Sea Hag's
//! Vile Appearance). In each, a level 9 Fighter fails the save, nothing follows
//! while Indomitable waits, and the reroll's success is what counts.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::{ActionContext, ActionResultComponent},
        d20::{D20CheckKind, D20CheckOutcome},
        damage::AttackSource,
        health::hit_points::HitPoints,
        id::ActionId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::Scenario,
};
use uom::si::{f32::Length, length::foot, length::meter};

const INDOMITABLE: &str = "action.fighter.indomitable";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

fn save(ability: Ability) -> D20CheckKind {
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(ability))
}

fn feet(value: f32) -> f32 {
    Length::new::<foot>(value).get::<meter>()
}

/// `block` at the origin as "attacker" and a level 9 Fighter (Indomitable)
/// `distance` feet away along x, with 500 Hit Points so the dice never drop it.
fn block_and_fighter(block: &str, distance: f32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("attacker", &format!("monster.{block}"))
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(9)
        .position([feet(distance), 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let fighter = scenario.entity("fighter");
    scenario
        .engine_state
        .world
        .insert_one(fighter, HitPoints::new(500))
        .unwrap();
    scenario
}

/// The Fighter's save of `ability` comes out a failure.
fn fails(scenario: &mut Scenario, ability: Ability) {
    scenario
        .probe("fighter")
        .d20_force_outcome(save(ability), D20CheckOutcome::CriticalFailure);
}

/// The failed save waits for the Fighter's reaction; Indomitable rerolls it, and
/// the reroll succeeds.
fn indomitable_succeeds(scenario: &mut Scenario) {
    let fighter = scenario.entity("fighter");
    let pending = scenario
        .engine_state
        .scope_for_entity_mut(fighter)
        .pending_events_mut();
    let result = pending
        .iter_mut()
        .find_map(|pending| match &mut pending.event.kind {
            EventKind::D20CheckPerformed { actor, result, .. } if actor.id() == fighter => {
                Some(result)
            }
            _ => None,
        })
        .expect("the failed save waits for a reaction");
    // The reroll rolls the check the save was made with
    result.check.set_forced_outcome(
        ModifierSource::Custom("Test reroll".to_string()),
        D20CheckOutcome::Success,
    );
    scenario
        .probe("fighter")
        .react()
        .option_id(INDOMITABLE)
        .perform();
    // The save is settled as a success
    let settled = scenario
        .event_filter()
        .filter()
        .into_iter()
        .find_map(|event| match &event.kind {
            EventKind::D20CheckResolved { actor, result, dc } if actor.id() == fighter => {
                Some(result.is_success(dc))
            }
            _ => None,
        });
    assert_eq!(settled, Some(true));
}

fn hp(scenario: &mut Scenario) -> u32 {
    scenario.probe("fighter").hp()
}

#[test]
fn a_rider_waits_for_the_settled_save_the_glaive_wounds_no_one_who_rerolls_a_success() {
    // SRD 5.2.1, Bearded Devil, Infernal Glaive: "Constitution Saving Throw: DC
    // 12. Failure: The target receives an infernal wound"
    const WOUND: &str = "effect.monster.infernal_wound";
    let mut scenario = block_and_fighter("bearded_devil", 3.0);
    let devil = scenario.entity("attacker");
    let glaive = {
        let loadout = systems::loadout::loadout(&scenario.engine_state.world, devil);
        *EquipmentSlot::weapon_slots()
            .iter()
            .find(|slot| {
                loadout
                    .weapon_in_hand(slot)
                    .is_some_and(|item| item.item().name == "Infernal Glaive")
            })
            .unwrap()
    };
    fails(&mut scenario, Ability::Constitution);
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(glaive))
        .target_entity("fighter")
        .perform();
    // Not wounded while the failed save waits
    scenario.probe("fighter").assert_no_effect(WOUND);
    indomitable_succeeds(&mut scenario);
    scenario.probe("fighter").assert_no_effect(WOUND);
}

#[test]
fn a_death_burst_waits_for_the_settled_save_a_reroll_success_takes_half() {
    // SRD 5.2.1, Magmin, Death Burst: "Failure: 7 (2d6) Fire damage. Success:
    // Half damage."
    let mut scenario = block_and_fighter("magmin", 3.0);
    fails(&mut scenario, Ability::Dexterity);
    let magmin = scenario.entity("attacker");
    systems::health::die(&mut scenario.engine_state, magmin, None);
    // No damage while the failed save waits
    assert_eq!(hp(&mut scenario), 500);
    indomitable_succeeds(&mut scenario);
    let rolled = scenario
        .event_filter()
        .filter()
        .into_iter()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollResolved { actor, result } if actor.id() == magmin => {
                Some(result.total)
            }
            _ => None,
        })
        .expect("the burst's roll is logged");
    assert_eq!(500 - hp(&mut scenario) as i32, rolled / 2);
}

#[test]
fn a_charge_waits_for_the_settled_save_a_reroll_success_is_not_trampled() {
    // SRD 5.2.1, Centaur Trooper, Trampling Charge: "Strength Saving Throw: DC
    // 14. Failure: 7 (1d6 + 4) Bludgeoning damage, and the target has the Prone
    // condition."
    const PRONE: &str = "effect.condition.prone";
    let mut scenario = block_and_fighter("centaur_trooper", 15.0);
    fails(&mut scenario, Ability::Strength);
    scenario
        .act(
            "attacker",
            ActionId::from("action.monster.centaur_trooper_trampling_charge"),
        )
        .target_point([feet(45.0), 0.0, 0.0])
        .perform();
    assert_eq!(hp(&mut scenario), 500);
    scenario.probe("fighter").assert_no_effect(PRONE);
    indomitable_succeeds(&mut scenario);
    assert_eq!(hp(&mut scenario), 500);
    scenario.probe("fighter").assert_no_effect(PRONE);
    // No damage was rolled for it
    let damage = scenario
        .event_filter()
        .filter()
        .into_iter()
        .filter(|event| {
            matches!(&event.kind, EventKind::ActionResult { result, .. }
                if result.components.iter().any(|c| matches!(c, ActionResultComponent::Damage(_))))
        })
        .count();
    assert_eq!(damage, 0);
}

#[test]
fn an_aura_waits_for_the_settled_save_a_reroll_success_is_not_frightened() {
    // SRD 5.2.1, Sea Hag, Vile Appearance: "Wisdom Saving Throw: DC 11 [...]
    // Failure: The target has the Frightened condition until the start of its
    // next turn. Success: The target is immune to this hag's Vile Appearance for
    // 24 hours."
    const FRIGHTENED: &str = "effect.condition.frightened";
    const VILE_IMMUNITY: &str = "effect.monster.sea_hag_vile_appearance_immunity";
    let mut scenario = block_and_fighter("sea_hag", 25.0);
    fails(&mut scenario, Ability::Wisdom);
    let fighter = scenario.entity("fighter");
    systems::time::on_turn_start(&mut scenario.engine_state, fighter);
    scenario.probe("fighter").assert_no_effect(FRIGHTENED);
    indomitable_succeeds(&mut scenario);
    scenario
        .probe("fighter")
        .assert_no_effect(FRIGHTENED)
        .assert_effect(VILE_IMMUNITY);
}
