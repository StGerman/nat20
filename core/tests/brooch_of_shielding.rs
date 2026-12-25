//! The Brooch of Shielding (SRD 5.2.1, Magic Items): Resistance to Force damage,
//! and Immunity to damage from the Magic Missile spell (a post-mitigation hook,
//! `immune_to_spell`).

use nat20_core::{
    components::{
        damage::{DamageResistances, DamageType, MitigationOperation},
        id::{ItemId, SpellId},
    },
    systems,
    test_utils::scenario::Scenario,
};

const BROOCH: &str = "item.brooch_of_shielding";

/// A wizard facing a fighter who carries the brooch
fn duel() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .position([6.0, 0.0, 0.0], true)
        .spawn();
    scenario.probe("fighter").give_item(BROOCH);
    let fighter = scenario.entity("fighter");
    systems::attunement::sync_carried(&mut scenario.engine_state, fighter);
    scenario
}

fn attune(scenario: &mut Scenario) {
    let fighter = scenario.entity("fighter");
    systems::attunement::attune(&mut scenario.engine_state, fighter, &ItemId::from(BROOCH))
        .unwrap();
}

fn magic_missile_at_the_fighter(scenario: &mut Scenario) -> u32 {
    let before = scenario.probe("fighter").hp();
    let action =
        nat20_core::registry::registry::SpellsRegistry::get(&SpellId::from("spell.magic_missile"))
            .unwrap()
            .action()
            .id()
            .clone();
    scenario
        .act("wizard", action)
        .target_entities(vec!["fighter"; 3])
        .perform();
    scenario.probe("wizard").end_turn();
    before - scenario.probe("fighter").hp()
}

#[test]
fn the_brooch_turns_magic_missile_aside_once_attuned() {
    let mut scenario = duel();
    assert!(magic_missile_at_the_fighter(&mut scenario) > 0);
    scenario.probe("fighter").revive();
    attune(&mut scenario);
    assert_eq!(magic_missile_at_the_fighter(&mut scenario), 0);
}

#[test]
fn the_brooch_gives_resistance_to_force_damage_once_attuned() {
    let mut scenario = duel();
    let force = |scenario: &Scenario| {
        systems::helpers::get_component::<DamageResistances>(
            &scenario.engine_state.world,
            scenario.entity("fighter"),
        )
        .effective_resistance(DamageType::Force)
        .map(|effect| effect.operation)
    };
    assert_eq!(force(&scenario), None);
    attune(&mut scenario);
    assert_eq!(force(&scenario), Some(MitigationOperation::Resistance));
}
