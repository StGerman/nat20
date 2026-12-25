//! The Uncommon potions of the SRD 5.2.1 (Magic Items): Potion of Healing
//! (greater), Potion of Giant Strength (hill), Potion of Poison and Potion of
//! Resistance, one item per damage type. Each is drunk as a Bonus Action and
//! used up.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::{Ability, AbilityScoreMap},
        d20::{D20CheckKind, D20CheckOutcome},
        damage::DamageType,
        id::ItemId,
        modifier::FlatModifiable,
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    systems,
    test_utils::scenario::{Operator, Scenario},
};

const CONSTITUTION_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));
const POISONED: &str = "effect.condition.poisoned";

/// A level 5 Fighter (a white dragonborn, so Cold resistant) carrying `potion`,
/// in turn-based time.
fn fighter_with(potion: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("fighter")
        .give_item(format!("item.{potion}").as_str());
    scenario
}

fn drink(scenario: &mut Scenario, potion: &str) {
    scenario
        .probe("fighter")
        .act(format!("action.item.drink_{potion}").as_str())
        .perform();
    scenario.update(5.0);
}

fn has(scenario: &Scenario, potion: &str) -> bool {
    systems::inventory::item_count(
        &scenario.engine_state.world,
        scenario.entity("fighter"),
        &ItemId::from(format!("item.{potion}").as_str()),
    ) > 0
}

fn strength(scenario: &Scenario) -> i32 {
    systems::helpers::get_component::<AbilityScoreMap>(
        &scenario.engine_state.world,
        scenario.entity("fighter"),
    )
    .get(&Ability::Strength)
    .total()
}

#[test]
fn a_greater_healing_potion_heals_4d4_plus_4_and_is_used_up() {
    let mut scenario = fighter_with("potion_of_greater_healing");
    scenario.probe("fighter").damage(30, DamageType::Slashing);
    let before = scenario.probe("fighter").hp();
    scenario
        .probe("fighter")
        .act("action.item.drink_potion_of_greater_healing")
        .target_entity("fighter")
        .perform();
    let healed = scenario.probe("fighter").hp() - before;
    assert!((8..=20).contains(&healed), "healed {healed}");
    assert!(!has(&scenario, "potion_of_greater_healing"));
    scenario
        .probe("fighter")
        .assert_resource("resource.bonus_action", Operator::Equal(0));
}

#[test]
fn hill_giant_strength_sets_strength_to_21() {
    let mut scenario = fighter_with("potion_of_hill_giant_strength");
    assert!(strength(&scenario) < 21);
    drink(&mut scenario, "potion_of_hill_giant_strength");
    assert_eq!(strength(&scenario), 21);
    assert!(!has(&scenario, "potion_of_hill_giant_strength"));
}

#[test]
fn poison_always_hurts_and_poisons_on_a_failed_save() {
    let mut scenario = fighter_with("potion_of_poison");
    scenario
        .probe("fighter")
        .d20_force_outcome(CONSTITUTION_SAVE, D20CheckOutcome::Failure);
    let before = scenario.probe("fighter").hp();
    drink(&mut scenario, "potion_of_poison");
    let lost = before - scenario.probe("fighter").hp();
    assert!((4..=24).contains(&lost), "lost {lost}");
    scenario.probe("fighter").assert_effect(POISONED);

    let mut scenario = fighter_with("potion_of_poison");
    scenario
        .probe("fighter")
        .d20_force_outcome(CONSTITUTION_SAVE, D20CheckOutcome::Success);
    let before = scenario.probe("fighter").hp();
    drink(&mut scenario, "potion_of_poison");
    assert!(before > scenario.probe("fighter").hp());
    assert!(!scenario.probe("fighter").has_effect(POISONED));
}

#[test]
fn a_resistance_potion_halves_its_own_type_of_damage() {
    let mut scenario = fighter_with("potion_of_fire_resistance");
    let lost = |scenario: &mut Scenario, damage_type| {
        let before = scenario.probe("fighter").hp();
        scenario.probe("fighter").damage(10, damage_type);
        let lost = before - scenario.probe("fighter").hp();
        scenario.probe("fighter").revive();
        lost
    };
    assert_eq!(lost(&mut scenario, DamageType::Fire), 10);
    drink(&mut scenario, "potion_of_fire_resistance");
    assert_eq!(lost(&mut scenario, DamageType::Fire), 5);
    assert_eq!(lost(&mut scenario, DamageType::Lightning), 10);
    assert!(!has(&scenario, "potion_of_fire_resistance"));
}

/// Every damage type but the physical three has its potion.
#[test]
fn each_resistance_potion_is_in_the_registry() {
    for kind in [
        "acid",
        "cold",
        "fire",
        "force",
        "lightning",
        "necrotic",
        "poison",
        "psychic",
        "radiant",
        "thunder",
    ] {
        let potion = format!("potion_of_{kind}_resistance");
        let mut scenario = fighter_with(&potion);
        drink(&mut scenario, &potion);
        scenario
            .probe("fighter")
            .assert_effect(format!("effect.item.{potion}").as_str());
    }
}
