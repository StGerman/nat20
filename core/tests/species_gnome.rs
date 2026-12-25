//! SRD 5.2.1 Gnome: Darkvision, Gnomish Cunning and Gnomish Lineage (Forest Gnome:
//! Minor Illusion and Speak with Animals Proficiency Bonus times per Long Rest; Rock
//! Gnome: Mending and Prestidigitation).

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckKind, RollMode},
        saving_throw::SavingThrowKind,
        species::CreatureSize,
    },
    systems::{self, time::RestKind, vision},
    test_utils::scenario::{Operator, Scenario},
};

const SPEAK: &str = "resource.gnome.speak_with_animals";

fn gnome(scenario: &mut Scenario, lineage: &str, level: u8) {
    scenario
        .spawn_hero("gnome", "hero.fighter")
        .species(
            "species.gnome",
            Some(&format!("subspecies.gnome.{lineage}")),
        )
        .level(level)
        .spawn();
}

fn save_mode(scenario: &Scenario, ability: Ability) -> RollMode {
    systems::d20::get(
        &scenario.engine_state.world,
        scenario.entity("gnome"),
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(ability)),
    )
    .advantage_tracker()
    .roll_mode()
}

#[test]
fn a_gnome_is_small_with_darkvision_60() {
    let mut scenario = Scenario::new();
    gnome(&mut scenario, "rock", 1);
    let entity = scenario.entity("gnome");
    assert_eq!(vision::darkvision_feet(&scenario.engine_state, entity), 60);
    scenario
        .probe("gnome")
        .component::<CreatureSize>(|size| assert_eq!(*size, CreatureSize::Small));
}

#[test]
fn gnomish_cunning_gives_advantage_on_mental_saves_only() {
    let mut scenario = Scenario::new();
    gnome(&mut scenario, "rock", 1);
    for ability in [Ability::Intelligence, Ability::Wisdom, Ability::Charisma] {
        assert_eq!(
            save_mode(&scenario, ability),
            RollMode::Advantage,
            "{ability:?}"
        );
    }
    for ability in [Ability::Strength, Ability::Dexterity, Ability::Constitution] {
        assert_eq!(
            save_mode(&scenario, ability),
            RollMode::Normal,
            "{ability:?}"
        );
    }
}

#[test]
fn a_rock_gnome_knows_mending_and_prestidigitation() {
    let mut scenario = Scenario::new();
    gnome(&mut scenario, "rock", 1);
    scenario
        .probe("gnome")
        .assert_action_available("action.mending")
        .assert_action_available("action.prestidigitation")
        .assert_no_action("action.minor_illusion");
}

#[test]
fn a_forest_gnome_speaks_with_animals_proficiency_bonus_times_per_long_rest() {
    let mut scenario = Scenario::new();
    gnome(&mut scenario, "forest", 1);
    scenario
        .probe("gnome")
        .assert_action_available("action.minor_illusion")
        .assert_resource(SPEAK, Operator::Equal(2));
    for _ in 0..2 {
        scenario
            .act("gnome", "action.speak_with_animals")
            .context_filter(|context, _| context.spell.as_ref().is_some_and(|spell| !spell.ritual))
            .perform();
        scenario.probe("gnome").end_turn();
    }
    scenario
        .probe("gnome")
        .assert_resource(SPEAK, Operator::Equal(0));
    // Only the Ritual is left, which spends no use
    let available =
        systems::actions::available_actions(&scenario.engine_state, scenario.entity("gnome"));
    assert!(
        available[&nat20_core::components::id::ActionId::from("action.speak_with_animals")]
            .iter()
            .all(|(context, _)| context.spell.as_ref().is_some_and(|spell| spell.ritual))
    );
    scenario
        .probe("gnome")
        .rest(RestKind::Long)
        .assert_resource(SPEAK, Operator::Equal(2));
}

#[test]
fn speak_with_animals_has_3_uses_from_level_5() {
    let mut scenario = Scenario::new();
    gnome(&mut scenario, "forest", 5);
    scenario
        .probe("gnome")
        .rest(RestKind::Long)
        .assert_resource(SPEAK, Operator::Equal(3));
}
