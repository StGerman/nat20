extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageRollResult},
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
    },
    engine::event::EventKind,
    test_utils::scenario::Scenario,
};

/// A Wizard of `level` misses a Goblin Warrior with Fire Bolt; returns the damage rolled, if any.
fn missed_fire_bolt(level: u8) -> Option<DamageRollResult> {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(level)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    scenario.probe("wizard").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Spell),
        D20CheckOutcome::CriticalFailure,
    );
    scenario
        .act("wizard", "action.fire_bolt")
        .target_entity("goblin")
        .perform();

    let wizard = scenario.entity("wizard");
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollPerformed { actor, result } if actor.id() == wizard => {
                Some(result.clone())
            }
            _ => None,
        })
}

#[test]
fn potent_cantrip_deals_half_damage_on_a_miss() {
    let result = missed_fire_bolt(3).expect("a missed cantrip still rolls damage");
    let miss = ModifierSource::Custom("Attack Miss".to_string());
    assert!(
        result
            .components
            .iter()
            .all(|component| component.result.get(&miss).is_some()),
        "{result:?}"
    );
    assert!((0..=5).contains(&result.total), "{result:?}");
}

#[test]
fn a_level_2_wizard_deals_nothing_on_a_miss() {
    assert!(missed_fire_bolt(2).is_none());
}

/// A Wizard of `level` casts Acid Splash at a Goblin Warrior that succeeds on its saving
/// throw; returns the damage rolled, if any.
fn saved_acid_splash(level: u8) -> Option<DamageRollResult> {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(level)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([3.0, 0.0, 0.5], false)
        .spawn();
    scenario.probe("goblin").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity)),
        D20CheckOutcome::CriticalSuccess,
    );
    scenario
        .act("wizard", "action.acid_splash")
        .target_point([3.0, 0.0, 0.0])
        .perform();

    let wizard = scenario.entity("wizard");
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollPerformed { actor, result } if actor.id() == wizard => {
                Some(result.clone())
            }
            _ => None,
        })
}

#[test]
fn potent_cantrip_deals_half_damage_on_a_successful_save() {
    let result = saved_acid_splash(3).expect("a saved cantrip still rolls damage");
    let save = ModifierSource::Custom("Successful Save".to_string());
    assert!(
        result
            .components
            .iter()
            .all(|component| component.result.get(&save).is_some()),
        "{result:?}"
    );
    // Acid Splash is 1d6 at levels 1 to 4: halved, 0 to 3
    assert!((0..=3).contains(&result.total), "{result:?}");
}

#[test]
fn a_level_2_wizard_deals_nothing_on_a_successful_save() {
    assert!(saved_acid_splash(2).is_none());
}
