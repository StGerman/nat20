//! ENG-68 parts 12 to 14: a save action a creature's death sets off and Burning
//! (the Magmin's Death Burst and Touch), a rider on a hit that reduces its target
//! to 0 Hit Points (the Vampire Familiar's Umbral Dagger), and a poison whose
//! later failed saves decrease the Hit Point maximum (the Death Dog's Bite). The
//! blocks' numbers are compared in `srd_bestiary_cr_1_2.rs`, `srd_bestiary_cr_3.rs`
//! and `srd_bestiary_cr_1.rs`.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::{ActionContext, ActionResultComponent},
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        effects::condition_immunity::ConditionImmunities,
        health::{hit_points::HitPoints, life_state::LifeState},
        id::{ActionId, EffectId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    engine::event::EventKind,
    registry::registry::EffectsRegistry,
    systems::{self, time::RestKind},
    test_utils::scenario::Scenario,
};

const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const DEXTERITY_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity));
const CONSTITUTION_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));

const DEATH_BURST: &str = "nat20_core::action.monster.magmin_death_burst";
const BURNING: &str = "effect.burning";
const EXTINGUISH: &str = "action.extinguish_burning";
const PRONE: &str = "effect.condition.prone";
const POISONED: &str = "effect.condition.poisoned";
const PARALYZED: &str = "effect.condition.paralyzed";
const UMBRAL_POISON: &str = "effect.monster.umbral_dagger_poison";
const DOG_POISON: &str = "effect.monster.death_dog_poison";

/// A level 5 Fighter at the origin, `block` beside it as "attacker", a Cleric
/// beside both, and a Wizard 12 meters off (past any 10-foot Emanation).
fn heroes_and(block: &str) -> Scenario {
    let mut scenario = Scenario::new();
    for (handle, id, level, position) in [
        ("fighter", "hero.fighter", 5, [0.0, 0.0, 0.0]),
        ("cleric", "hero.cleric", 2, [1.0, -1.5, 0.0]),
        ("wizard", "hero.wizard", 2, [13.0, 0.0, 0.0]),
    ] {
        scenario
            .spawn_hero(handle, id)
            .level(level)
            .position(position, false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    scenario
        .spawn_monster("attacker", &format!("monster.{block}"))
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

fn sturdy(scenario: &mut Scenario, handle: &str) {
    let entity = scenario.entity(handle);
    scenario
        .engine_state
        .world
        .insert_one(entity, HitPoints::new(500))
        .unwrap();
}

fn hit_points(scenario: &Scenario, handle: &str) -> HitPoints {
    (*systems::helpers::get_component::<HitPoints>(
        &scenario.engine_state.world,
        scenario.entity(handle),
    ))
    .clone()
}

fn life_state(scenario: &Scenario, handle: &str) -> LifeState {
    *systems::helpers::get_component::<LifeState>(
        &scenario.engine_state.world,
        scenario.entity(handle),
    )
}

/// The slot that holds the attacker's weapon named `weapon`.
fn slot_of(scenario: &Scenario, weapon: &str) -> EquipmentSlot {
    let attacker = scenario.entity("attacker");
    let loadout = systems::loadout::loadout(&scenario.engine_state.world, attacker);
    *EquipmentSlot::weapon_slots()
        .iter()
        .find(|slot| {
            loadout
                .weapon_in_hand(slot)
                .is_some_and(|item| item.item().name == weapon)
        })
        .unwrap()
}

/// A melee hit by the attacker on `target` with its weapon named `weapon`.
fn melee_hit(scenario: &mut Scenario, weapon: &str, target: &str) {
    let slot = slot_of(scenario, weapon);
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity(target)
        .perform();
}

/// The saving throw DCs logged for `kind`, in order.
fn save_dcs(scenario: &Scenario, kind: SavingThrowKind) -> Vec<i32> {
    scenario
        .event_filter()
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::D20CheckPerformed {
                dc: D20CheckDC::SavingThrow { saving_throw, dc },
                ..
            } if *saving_throw == kind => Some(dc.total()),
            _ => None,
        })
        .collect()
}

/// The damage each Death Burst result logged.
fn burst_damage(scenario: &Scenario) -> Vec<i32> {
    let action = ActionId::from(DEATH_BURST);
    scenario
        .event_filter()
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::ActionResult {
                result,
                action: Some(id),
                ..
            } if *id == action => Some(result.clone()),
            _ => None,
        })
        .flat_map(|result| result.components)
        .filter_map(|component| match component {
            ActionResultComponent::Damage(damage) => {
                Some(damage.damage_taken.map(|taken| taken.total).unwrap_or(0))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn the_magmin_explodes_when_it_dies_dc_11_dexterity_in_a_10_foot_emanation() {
    // SRD 5.2.1, Magmin, Death Burst: "The magmin explodes when it dies.
    // Dexterity Saving Throw: DC 11, each creature in a 10-foot Emanation
    // originating from the magmin. Failure: 7 (2d6) Fire damage. Success: Half
    // damage."
    let mut scenario = heroes_and("magmin");
    sturdy(&mut scenario, "fighter");
    sturdy(&mut scenario, "cleric");
    sturdy(&mut scenario, "wizard");
    scenario
        .probe("fighter")
        .d20_force_outcome(DEXTERITY_SAVE, D20CheckOutcome::Failure);
    scenario
        .probe("cleric")
        .d20_force_outcome(DEXTERITY_SAVE, D20CheckOutcome::Success);
    let magmin = scenario.entity("attacker");
    let fighter = scenario.entity("fighter");
    systems::health::die(&mut scenario.engine_state, magmin, Some(fighter));

    // Two saves, both DC 11; the Wizard 12 meters off makes none
    assert_eq!(
        save_dcs(&scenario, SavingThrowKind::Ability(Ability::Dexterity)),
        vec![11, 11]
    );
    let fighter_loss = 500 - hit_points(&scenario, "fighter").current() as i32;
    let cleric_loss = 500 - hit_points(&scenario, "cleric").current() as i32;
    assert!((2..=12).contains(&fighter_loss), "{fighter_loss}");
    // One roll for the area: the success takes half of it, rounded down
    assert_eq!(cleric_loss, fighter_loss / 2);
    assert_eq!(hit_points(&scenario, "wizard").current(), 500);
    let mut logged: Vec<i32> = burst_damage(&scenario);
    logged.sort_unstable();
    assert_eq!(logged, vec![cleric_loss, fighter_loss]);
}

#[test]
fn a_magmin_killed_by_damage_bursts_and_fire_immunity_holds_against_the_burst() {
    // Two magmins side by side: the one killed by a blow bursts, and its fire
    // leaves the other, immune to Fire, unharmed
    let mut scenario = heroes_and("magmin");
    scenario
        .spawn_monster("other", "monster.magmin")
        .position([0.0, 0.0, 1.5], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    sturdy(&mut scenario, "fighter");
    sturdy(&mut scenario, "cleric");
    scenario
        .probe("fighter")
        .d20_force_outcome(DEXTERITY_SAVE, D20CheckOutcome::Failure);
    scenario
        .probe("cleric")
        .d20_force_outcome(DEXTERITY_SAVE, D20CheckOutcome::Failure);
    let other_before = hit_points(&scenario, "other").current();
    let hp = scenario.probe("attacker").hp();
    scenario.probe("attacker").damage(hp, DamageType::Slashing);
    assert_eq!(life_state(&scenario, "attacker"), LifeState::Dead);
    assert!(hit_points(&scenario, "fighter").current() < 500);
    assert!(hit_points(&scenario, "cleric").current() < 500);
    assert_eq!(hit_points(&scenario, "other").current(), other_before);
    assert_ne!(life_state(&scenario, "other"), LifeState::Dead);
}

#[test]
fn the_magmins_touch_sets_a_creature_burning_for_1d4_fire_at_each_turn_start() {
    // Touch: "If the target is a creature [...] it starts burning." Burning: "A
    // burning creature or object takes 1d4 Fire damage at the start of each of
    // its turns."
    let mut scenario = heroes_and("magmin");
    sturdy(&mut scenario, "fighter");
    melee_hit(&mut scenario, "Touch", "fighter");
    scenario.probe("fighter").assert_effect(BURNING);
    for _ in 0..3 {
        let before = scenario.probe("fighter").hp();
        scenario.probe("fighter").end_turn();
        let lost = before - scenario.probe("fighter").hp();
        assert!((1..=4).contains(&lost), "{lost}");
        scenario.probe("fighter").assert_effect(BURNING);
    }
    // Each 1d4 is logged as a damage roll before the damage it deals, the same
    // roll the damage names, as an action's damage roll is
    let fighter = scenario.entity("fighter");
    let mut rolled = None;
    let mut ticks = 0;
    // The filter lists the newest event first
    for event in scenario.event_filter().filter().into_iter().rev() {
        match &event.kind {
            EventKind::DamageRollResolved { actor, result } if actor.id() == fighter => {
                rolled = Some(result.clone());
            }
            EventKind::ActionResult {
                result,
                action: None,
                ..
            } if result.target.id() == fighter => {
                let Some(ActionResultComponent::Damage(damage)) = result.components.first() else {
                    continue;
                };
                assert_eq!(
                    damage.damage_roll,
                    rolled.take(),
                    "the tick's roll came first"
                );
                ticks += 1;
            }
            _ => {}
        }
    }
    assert_eq!(ticks, 3);
    // A second Touch leaves one fire
    scenario.probe("attacker").end_turn();
    melee_hit(&mut scenario, "Touch", "fighter");
    scenario
        .probe("fighter")
        .assert_effect_instances(BURNING, 1);
}

#[test]
fn a_burning_creature_puts_the_fire_out_as_an_action_and_falls_prone() {
    // Burning: "As an action, you can extinguish fire on yourself by giving
    // yourself the Prone condition and rolling on the ground."
    let mut scenario = heroes_and("magmin");
    sturdy(&mut scenario, "fighter");
    // Not burning: nothing to put out
    scenario.act("fighter", EXTINGUISH).assert_perform_fails();
    melee_hit(&mut scenario, "Touch", "fighter");
    scenario.act("fighter", EXTINGUISH).perform();
    scenario
        .probe("fighter")
        .assert_no_effect(BURNING)
        .assert_effect(PRONE);
    let before = scenario.probe("fighter").hp();
    scenario.probe("fighter").end_turn();
    assert_eq!(scenario.probe("fighter").hp(), before);
}

#[test]
fn an_umbral_dagger_that_drops_a_creature_to_0_leaves_it_stable_poisoned_and_paralyzed() {
    // SRD 5.2.1, Vampire Familiar, Umbral Dagger: "If the target is reduced to 0
    // Hit Points by this attack, the target becomes Stable but has the Poisoned
    // condition for 1 hour. While it has the Poisoned condition, the target has
    // the Paralyzed condition."
    let mut scenario = heroes_and("vampire_familiar");
    // A hit that leaves it standing lays nothing
    melee_hit(&mut scenario, "Umbral Dagger", "fighter");
    scenario
        .probe("fighter")
        .assert_no_effect(UMBRAL_POISON)
        .assert_no_effect(POISONED);
    let hp = scenario.probe("fighter").hp();
    scenario
        .probe("fighter")
        .damage(hp - 1, DamageType::Slashing);
    melee_hit(&mut scenario, "Umbral Dagger", "fighter");
    assert_eq!(life_state(&scenario, "fighter"), LifeState::Stable);
    scenario
        .probe("fighter")
        .assert_effect(UMBRAL_POISON)
        .assert_effect(POISONED)
        .assert_effect(PARALYZED);
    // The hour passes on the target's clock: 600 turns
    for _ in 0..600 {
        scenario.probe("fighter").end_turn();
    }
    scenario
        .probe("fighter")
        .assert_no_effect(UMBRAL_POISON)
        .assert_no_effect(POISONED)
        .assert_no_effect(PARALYZED);
}

#[test]
fn the_umbral_dagger_can_be_thrown() {
    // "Melee or Ranged Attack Roll: +5, reach 5 ft. or range 20/60 ft." The
    // thrown attack's range and roll are core's Thrown property's, tested in
    // `thrown_and_grapple_advantage.rs`
    let mut scenario = heroes_and("vampire_familiar");
    scenario
        .probe("attacker")
        .assert_action_available("action.melee_attack")
        .assert_action_available("action.thrown_attack");
}

#[test]
fn the_familiar_makes_two_umbral_dagger_attacks_and_dashes_or_disengages_as_a_bonus_action() {
    let mut scenario = heroes_and("vampire_familiar");
    sturdy(&mut scenario, "fighter");
    melee_hit(&mut scenario, "Umbral Dagger", "fighter");
    melee_hit(&mut scenario, "Umbral Dagger", "fighter");
    let slot = slot_of(&scenario, "Umbral Dagger");
    scenario
        .probe("attacker")
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity("fighter")
        .assert_perform_fails();
    // Deathless Agility: "The familiar takes the Dash or Disengage action."
    scenario
        .probe("attacker")
        .assert_action_available("action.monster.cunning_action_dash")
        .assert_action_available("action.monster.nimble_escape");
}

/// A Bite hit on the fighter, whose Constitution save comes out `save`; the dog's
/// turn ends after it, so each Bite has its turn.
fn bite(scenario: &mut Scenario, save: D20CheckOutcome) {
    scenario
        .probe("fighter")
        .d20_force_outcome(CONSTITUTION_SAVE, save);
    melee_hit(scenario, "Bite", "fighter");
    scenario.probe("attacker").end_turn();
}

/// The Hit Point maximum decreases logged, in order.
fn maximum_decreases(scenario: &Scenario) -> Vec<u32> {
    scenario
        .event_filter()
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::HitPointMaximumDecreased { amount, .. } => Some(*amount),
            _ => None,
        })
        .collect()
}

#[test]
fn the_death_dogs_bite_poisons_on_a_first_failed_dc_12_constitution_save() {
    // SRD 5.2.1, Death Dog, Bite: "Constitution Saving Throw: DC 12. First
    // Failure: The target has the Poisoned condition."
    let mut scenario = heroes_and("death_dog");
    sturdy(&mut scenario, "fighter");
    bite(&mut scenario, D20CheckOutcome::Success);
    scenario.probe("fighter").assert_no_effect(DOG_POISON);
    bite(&mut scenario, D20CheckOutcome::Failure);
    scenario
        .probe("fighter")
        .assert_effect(DOG_POISON)
        .assert_effect(POISONED);
    assert_eq!(
        save_dcs(&scenario, SavingThrowKind::Ability(Ability::Constitution)),
        vec![12, 12]
    );
    // The first failure decreases nothing
    assert!(maximum_decreases(&scenario).is_empty());
    assert_eq!(hit_points(&scenario, "fighter").max(), 500);
}

#[test]
fn each_later_failed_save_while_poisoned_decreases_the_maximum_by_1d10() {
    // "Subsequent Failures: The Poisoned target's Hit Point maximum decreases by
    // 5 (1d10)." Each Bite subjects the target to the effect again
    let mut scenario = heroes_and("death_dog");
    sturdy(&mut scenario, "fighter");
    bite(&mut scenario, D20CheckOutcome::Failure);
    // A success while Poisoned decreases nothing and leaves the poison
    bite(&mut scenario, D20CheckOutcome::Success);
    assert!(maximum_decreases(&scenario).is_empty());
    scenario.probe("fighter").assert_effect(DOG_POISON);
    bite(&mut scenario, D20CheckOutcome::Failure);
    bite(&mut scenario, D20CheckOutcome::Failure);
    let decreases = maximum_decreases(&scenario);
    assert_eq!(decreases.len(), 2);
    assert!(decreases.iter().all(|amount| (1..=10).contains(amount)));
    let total: u32 = decreases.iter().sum();
    assert_eq!(hit_points(&scenario, "fighter").max(), 500 - total);
    scenario
        .probe("fighter")
        .assert_effect_instances(DOG_POISON, 1);
}

#[test]
fn while_poisoned_a_long_rest_does_not_return_the_maximum() {
    // "While Poisoned, the target's Hit Point maximum doesn't return to normal
    // when finishing a Long Rest"
    let mut scenario = heroes_and("death_dog");
    sturdy(&mut scenario, "fighter");
    bite(&mut scenario, D20CheckOutcome::Failure);
    bite(&mut scenario, D20CheckOutcome::Failure);
    let before = hit_points(&scenario, "fighter").max();
    assert!(before < 500);
    let fighter = scenario.entity("fighter");
    systems::time::on_rest_end(
        &mut scenario.engine_state,
        &[fighter],
        &RestKind::Long,
        None,
    );
    assert_eq!(hit_points(&scenario, "fighter").max(), before);
}

#[test]
fn the_death_dog_makes_two_bite_attacks() {
    let mut scenario = heroes_and("death_dog");
    sturdy(&mut scenario, "fighter");
    scenario
        .probe("fighter")
        .d20_force_outcome(CONSTITUTION_SAVE, D20CheckOutcome::Success);
    melee_hit(&mut scenario, "Bite", "fighter");
    melee_hit(&mut scenario, "Bite", "fighter");
    let slot = slot_of(&scenario, "Bite");
    scenario
        .probe("attacker")
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity("fighter")
        .assert_perform_fails();
}

#[test]
fn the_registry_forms_read() {
    let burst = EffectsRegistry::get(&EffectId::from("effect.monster.magmin_death_burst")).unwrap();
    assert_eq!(burst.death_action, Some(ActionId::from(DEATH_BURST)));
    assert!(burst.on_death.is_some());
    let burning = EffectsRegistry::get(&EffectId::from(BURNING)).unwrap();
    assert!(burning.on_turn_start.is_some());
    let poison = EffectsRegistry::get(&EffectId::from(DOG_POISON)).unwrap();
    assert!(poison.holds_hit_point_maximum);
}

#[test]
fn the_death_bursts_roll_is_logged_once_before_the_saves_and_each_result_carries_it() {
    // Codex review finding 4: the shared 2d6 is a logged damage roll
    let mut scenario = heroes_and("magmin");
    sturdy(&mut scenario, "fighter");
    sturdy(&mut scenario, "cleric");
    scenario
        .probe("fighter")
        .d20_force_outcome(DEXTERITY_SAVE, D20CheckOutcome::Failure);
    scenario
        .probe("cleric")
        .d20_force_outcome(DEXTERITY_SAVE, D20CheckOutcome::Success);
    let magmin = scenario.entity("attacker");
    systems::health::die(&mut scenario.engine_state, magmin, None);
    // The filter lists the newest event first
    let filter = scenario.event_filter();
    let events: Vec<_> = filter.filter().into_iter().rev().collect();
    let rolls: Vec<_> = events
        .iter()
        .enumerate()
        .filter_map(|(i, event)| match &event.kind {
            EventKind::DamageRollResolved { actor, result } if actor.id() == magmin => {
                Some((i, result.clone()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(rolls.len(), 1);
    let (at, roll) = &rolls[0];
    let first_save = events
        .iter()
        .position(|event| matches!(event.kind, EventKind::D20CheckPerformed { .. }))
        .unwrap();
    assert!(*at < first_save, "the roll comes before the saves");
    let results: Vec<_> = events
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::ActionResult { result, .. } => Some(result.components.clone()),
            _ => None,
        })
        .flatten()
        .filter_map(|component| match component {
            ActionResultComponent::Damage(damage) => damage.damage_roll,
            _ => None,
        })
        .collect();
    assert_eq!(results.len(), 2);
    // The failure's is the roll itself; the success's is the same roll, halved
    assert!(results.contains(roll));
    let halved = results.iter().find(|result| *result != roll).unwrap();
    assert_eq!(halved.total, roll.total / 2);
}

#[test]
fn a_later_failed_saves_1d10_rides_on_the_maximum_decrease() {
    // Codex review finding 7: the die that decreases the maximum is logged
    let mut scenario = heroes_and("death_dog");
    sturdy(&mut scenario, "fighter");
    bite(&mut scenario, D20CheckOutcome::Failure);
    bite(&mut scenario, D20CheckOutcome::Failure);
    let decreases: Vec<_> = scenario
        .event_filter()
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::HitPointMaximumDecreased { amount, roll, .. } => {
                Some((*amount, roll.clone()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(decreases.len(), 1);
    let (amount, roll) = &decreases[0];
    let roll = roll.as_ref().expect("the 1d10 rides on the event");
    assert_eq!(roll.total(), *amount);
}

#[test]
fn a_creature_whose_hit_point_maximum_reaches_0_dies() {
    // SRD 5.2.1, Damage and Healing: "Hit Point Maximum of 0. A creature dies if
    // its Hit Point maximum reaches 0."
    let mut scenario = heroes_and("death_dog");
    let fighter = scenario.entity("fighter");
    scenario
        .engine_state
        .world
        .insert_one(fighter, HitPoints::new(4))
        .unwrap();
    systems::health::reduce_hit_point_maximum(&mut scenario.engine_state, fighter, 6, None, None);
    assert_eq!(hit_points(&scenario, "fighter").max(), 0);
    assert_eq!(life_state(&scenario, "fighter"), LifeState::Dead);
    let deaths = scenario
        .event_filter()
        .filter()
        .iter()
        .filter(|event| {
            matches!(&event.kind, EventKind::LifeStateChanged { entity, new_state: LifeState::Dead, .. } if entity.id() == fighter)
        })
        .count();
    assert_eq!(deaths, 1);
    // A decrease short of 0 leaves it alive
    let mut scenario = heroes_and("death_dog");
    let fighter = scenario.entity("fighter");
    systems::health::reduce_hit_point_maximum(&mut scenario.engine_state, fighter, 1, None, None);
    assert_eq!(life_state(&scenario, "fighter"), LifeState::Normal);
}

#[test]
fn a_creature_immune_to_poisoned_keeps_its_maximum_against_every_bite() {
    // Codex review finding 18: "Subsequent Failures: The Poisoned target's Hit
    // Point maximum decreases": a creature that can't be Poisoned is never the
    // Poisoned target, and no poison holds its maximum through a Long Rest
    let mut scenario = heroes_and("death_dog");
    sturdy(&mut scenario, "fighter");
    let fighter = scenario.entity("fighter");
    scenario
        .engine_state
        .world
        .insert_one(fighter, ConditionImmunities(vec!["poisoned".to_string()]))
        .unwrap();
    bite(&mut scenario, D20CheckOutcome::Failure);
    bite(&mut scenario, D20CheckOutcome::Failure);
    bite(&mut scenario, D20CheckOutcome::Failure);
    scenario
        .probe("fighter")
        .assert_no_effect(DOG_POISON)
        .assert_no_effect(POISONED);
    assert!(maximum_decreases(&scenario).is_empty());
    assert_eq!(hit_points(&scenario, "fighter").max(), 500);
}

#[test]
fn ending_the_dog_s_poisoned_condition_ends_the_poison() {
    // "it repeats the save every 24 hours that elapse, ending the effect on
    // itself on a success": the effect is the Poisoned condition, so ending
    // that condition (Lesser Restoration) ends the poison and its hold on the
    // maximum
    let mut scenario = heroes_and("death_dog");
    sturdy(&mut scenario, "fighter");
    bite(&mut scenario, D20CheckOutcome::Failure);
    let fighter = scenario.entity("fighter");
    systems::effects::end_condition(&mut scenario.engine_state, fighter, &POISONED.into());
    scenario
        .probe("fighter")
        .assert_no_effect(DOG_POISON)
        .assert_no_effect(POISONED);
    // The next failure is a first failure again: Poisoned, no decrease
    bite(&mut scenario, D20CheckOutcome::Failure);
    scenario.probe("fighter").assert_effect(DOG_POISON);
    assert!(maximum_decreases(&scenario).is_empty());
}

#[test]
fn the_umbral_dagger_s_paralysis_lasts_only_while_its_poison_does() {
    // Review finding 2 on core #150: "While it has the Poisoned condition, the
    // target has the Paralyzed condition." A creature immune to Poisoned is not
    // paralyzed; the end of the poison ends the paralysis at once
    for immune in [true, false] {
        let mut scenario = heroes_and("vampire_familiar");
        if immune {
            let fighter = scenario.entity("fighter");
            scenario
                .engine_state
                .world
                .insert_one(fighter, ConditionImmunities(vec!["poisoned".to_string()]))
                .unwrap();
        }
        let hp = scenario.probe("fighter").hp();
        scenario
            .probe("fighter")
            .damage(hp - 1, DamageType::Slashing);
        melee_hit(&mut scenario, "Umbral Dagger", "fighter");
        assert_eq!(life_state(&scenario, "fighter"), LifeState::Stable);
        if immune {
            scenario
                .probe("fighter")
                .assert_no_effect(UMBRAL_POISON)
                .assert_no_effect(POISONED)
                .assert_no_effect(PARALYZED);
            continue;
        }
        scenario.probe("fighter").assert_effect(PARALYZED);
        let fighter = scenario.entity("fighter");
        let poisoned: Vec<_> = systems::effects::effects(&scenario.engine_state.world, fighter)
            .iter()
            .filter(|(_, instance)| instance.effect_id == POISONED.into())
            .map(|(id, _)| *id)
            .collect();
        systems::effects::remove_effects(&mut scenario.engine_state, fighter, &poisoned);
        scenario
            .probe("fighter")
            .assert_no_effect(UMBRAL_POISON)
            .assert_no_effect(PARALYZED);
    }
}
