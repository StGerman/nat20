//! The Ring of Warmth (SRD 5.2.1, Magic Items): Cold damage taken is reduced by
//! 2d8, rolled for each damage (`MitigationOperation::DiceReduction`).

use nat20_core::{
    components::{
        damage::{DamageResistances, DamageType, MitigationOperation},
        dice::{DiceSet, DieSize},
        id::ItemId,
    },
    systems,
    test_utils::scenario::Scenario,
};

const RING: &str = "item.ring_of_warmth";

/// A level 5 Wizard wearing the ring, attuned to it or not
fn wizard(attuned: bool) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario.probe("wizard").give_item(RING);
    scenario.probe("wizard").equip(RING);
    if attuned {
        let wizard = scenario.entity("wizard");
        systems::attunement::attune(&mut scenario.engine_state, wizard, &ItemId::from(RING))
            .unwrap();
    }
    scenario
}

fn cold_lost(scenario: &mut Scenario, amount: u32) -> u32 {
    let before = scenario.probe("wizard").hp();
    scenario.probe("wizard").damage(amount, DamageType::Cold);
    let lost = before - scenario.probe("wizard").hp();
    scenario.probe("wizard").revive();
    lost
}

#[test]
fn an_attuned_ring_takes_2d8_off_each_cold_damage() {
    let mut scenario = wizard(false);
    assert_eq!(cold_lost(&mut scenario, 12), 12);

    let mut scenario = wizard(true);
    let mut lost = Vec::new();
    for _ in 0..40 {
        let taken = cold_lost(&mut scenario, 12);
        // 12 less 2 to 16
        assert!(taken <= 10, "took {taken}");
        lost.push(taken);
    }
    // Rolled each time, not once: 40 equal rolls come up about once in 10^40
    assert!(lost.iter().any(|taken| *taken != lost[0]));
}

#[test]
fn the_ring_reduces_cold_damage_and_nothing_else() {
    let mut scenario = wizard(true);
    let before = scenario.probe("wizard").hp();
    scenario.probe("wizard").damage(5, DamageType::Fire);
    // A red dragonborn wizard resists fire: 5 halved
    assert_eq!(before - scenario.probe("wizard").hp(), 2);
    let resistances = systems::helpers::get_component::<DamageResistances>(
        &scenario.engine_state.world,
        scenario.entity("wizard"),
    );
    assert_eq!(
        resistances
            .effective_resistance(DamageType::Cold)
            .map(|effect| effect.operation),
        Some(MitigationOperation::DiceReduction(DiceSet::new(
            2,
            DieSize::D8
        )))
    );
}
