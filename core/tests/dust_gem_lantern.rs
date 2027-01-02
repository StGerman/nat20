//! Three magic items used by an action (SRD 5.2.1, Magic Items): Dust of
//! Sneezing and Choking, the Gem of Brightness and the Lantern of Revealing.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckKind, D20CheckOutcome},
        id::ItemId,
        saving_throw::SavingThrowKind,
    },
    systems,
    test_utils::scenario::Scenario,
};

const CONSTITUTION_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));
const INCAPACITATED: &str = "effect.condition.incapacitated";
const BLINDED: &str = "effect.condition.blinded";
const DUST: &str = "item.dust_of_sneezing_and_choking";
const GEM: &str = "item.gem_of_brightness";

/// A level 5 Fighter, a goblin 15 feet east and a zombie 15 feet west, all
/// failing their Constitution saving throws
fn yard() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([4.5, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("zombie", "monster.zombie")
        .position([-4.5, 0.0, 0.0], true)
        .spawn();
    for handle in ["fighter", "goblin", "zombie"] {
        scenario
            .probe(handle)
            .d20_force_outcome(CONSTITUTION_SAVE, D20CheckOutcome::Failure);
    }
    scenario
}

fn count(scenario: &Scenario, item: &str) -> usize {
    systems::inventory::item_count(
        &scenario.engine_state.world,
        scenario.entity("fighter"),
        &ItemId::from(item),
    )
}

fn carry(scenario: &mut Scenario, item: &str) {
    scenario.probe("fighter").give_item(item);
    let fighter = scenario.entity("fighter");
    systems::attunement::sync_carried(&mut scenario.engine_state, fighter);
}

#[test]
fn the_dust_incapacitates_the_thrower_and_the_living_around_it_once() {
    let mut scenario = yard();
    scenario.probe("fighter").give_item(DUST);
    scenario
        .probe("fighter")
        .act("action.item.throw_dust_of_sneezing_and_choking")
        .target_point([0.0, 0.0, 0.0])
        .perform();
    scenario.update(5.0);
    scenario.probe("fighter").assert_effect(INCAPACITATED);
    scenario.probe("goblin").assert_effect(INCAPACITATED);
    // "and is suffocating"
    scenario
        .probe("goblin")
        .assert_effect("effect.item.sneezing_and_choking");
    // An Undead succeeds automatically: it is no target
    assert!(!scenario.probe("zombie").has_effect(INCAPACITATED));
    assert_eq!(count(&scenario, DUST), 0);
}

#[test]
fn the_gems_beam_spends_one_charge_and_its_flare_five() {
    let mut scenario = yard();
    carry(&mut scenario, GEM);
    let gem = ItemId::from(GEM);
    assert_eq!(
        systems::charges::left(&scenario.engine_state, &gem),
        Some(50)
    );

    scenario
        .probe("fighter")
        .act("action.item.gem_of_brightness_light")
        .perform();
    scenario
        .probe("fighter")
        .assert_effect("effect.item.gem_of_brightness_light");
    assert_eq!(
        systems::charges::left(&scenario.engine_state, &gem),
        Some(50)
    );

    scenario.probe("fighter").end_turn();
    scenario
        .probe("fighter")
        .act("action.item.gem_of_brightness_beam")
        .target_entity("goblin")
        .perform();
    scenario.update(5.0);
    scenario.probe("goblin").assert_effect(BLINDED);
    assert_eq!(
        systems::charges::left(&scenario.engine_state, &gem),
        Some(49)
    );

    scenario.probe("fighter").end_turn();
    scenario
        .probe("fighter")
        .act("action.item.gem_of_brightness_flare")
        .target_entity("zombie")
        .perform();
    scenario.update(5.0);
    scenario.probe("zombie").assert_effect(BLINDED);
    assert_eq!(
        systems::charges::left(&scenario.engine_state, &gem),
        Some(44)
    );
    // The gem is not used up
    assert_eq!(count(&scenario, GEM), 1);
}

#[test]
fn the_lantern_of_revealing_lights_on_a_flask_of_oil() {
    let mut scenario = yard();
    scenario
        .probe("fighter")
        .give_item("item.lantern_of_revealing");
    scenario.probe("fighter").give_item("item.oil");
    let oil = count(&scenario, "item.oil");
    scenario
        .probe("fighter")
        .act("action.item.light_lantern_of_revealing")
        .perform();
    scenario
        .probe("fighter")
        .assert_effect("effect.light.lantern_of_revealing");
    assert_eq!(count(&scenario, "item.oil"), oil - 1);
    assert_eq!(count(&scenario, "item.lantern_of_revealing"), 1);
}
