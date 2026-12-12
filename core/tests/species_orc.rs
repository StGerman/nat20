extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::DamageType,
        health::hit_points::HitPoints,
        id::EffectId,
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    systems::{self, time::RestKind},
    test_utils::scenario::{Operator, Scenario},
};

const ADRENALINE_RUSH: &str = "action.orc.adrenaline_rush";
const RUSH_USES: &str = "resource.orc.adrenaline_rush";
const ENDURANCE_USES: &str = "resource.orc.relentless_endurance";

fn orc(scenario: &mut Scenario) {
    scenario
        .spawn_hero("orc", "hero.fighter")
        .species("species.orc", None)
        .spawn();
}

fn temp_hp(scenario: &mut Scenario) -> u32 {
    let mut temp = 0;
    scenario.probe("orc").component::<HitPoints>(|hit_points| {
        temp = hit_points.temp().map_or(0, |temp| temp.amount());
    });
    temp
}

#[test]
fn adrenaline_rush_dashes_as_a_bonus_action_for_proficiency_bonus_temporary_hit_points() {
    let mut scenario = Scenario::new();
    orc(&mut scenario);
    scenario
        .probe("orc")
        .assert_resource(RUSH_USES, Operator::Equal(2));

    scenario.act("orc", ADRENALINE_RUSH).perform();
    assert_eq!(temp_hp(&mut scenario), 2);
    scenario
        .probe("orc")
        .assert_effect("effect.dash")
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource("resource.action", Operator::Equal(1))
        .assert_resource(RUSH_USES, Operator::Equal(1));
}

#[test]
fn adrenaline_rush_returns_on_a_short_rest() {
    let mut scenario = Scenario::new();
    orc(&mut scenario);
    scenario.act("orc", ADRENALINE_RUSH).perform();
    scenario.probe("orc").end_turn();
    scenario.act("orc", ADRENALINE_RUSH).perform();
    scenario
        .probe("orc")
        .assert_resource(RUSH_USES, Operator::Equal(0))
        .end_turn()
        .assert_action_unavailable(ADRENALINE_RUSH)
        .rest(RestKind::Short)
        .assert_resource(RUSH_USES, Operator::Equal(2));
}

#[test]
fn relentless_endurance_drops_the_orc_to_1_hit_point_once_per_long_rest() {
    let mut scenario = Scenario::new();
    orc(&mut scenario);
    let hp = scenario.probe("orc").hp();
    scenario.probe("orc").damage(hp, DamageType::Slashing);
    assert_eq!(scenario.probe("orc").hp(), 1);
    assert!(scenario.probe("orc").is_alive());
    scenario
        .probe("orc")
        .assert_resource(ENDURANCE_USES, Operator::Equal(0))
        .damage(1, DamageType::Slashing);
    assert_eq!(scenario.probe("orc").hp(), 0);

    scenario
        .probe("orc")
        .revive()
        .rest(RestKind::Long)
        .assert_resource(ENDURANCE_USES, Operator::Equal(1));
}

#[test]
fn adrenaline_rush_temporary_hit_points_end_with_its_effect() {
    let mut scenario = Scenario::new();
    orc(&mut scenario);
    scenario.act("orc", ADRENALINE_RUSH).perform();
    assert_eq!(temp_hp(&mut scenario), 2);
    let entity = scenario.entity("orc");
    systems::effects::remove_effects_by_id(
        &mut scenario.engine_state,
        entity,
        &EffectId::from("effect.orc.adrenaline_rush"),
    );
    assert_eq!(temp_hp(&mut scenario), 0);
}

#[test]
fn an_orc_barbarian_spends_one_of_relentless_endurance_and_relentless_rage_per_drop() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("orc", "hero.barbarian")
        .species("species.orc", None)
        .level(11)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario.probe("orc").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution)),
        D20CheckOutcome::Success,
    );
    scenario.act("orc", "action.barbarian.rage").perform();
    // Force, since Rage resists Slashing
    let hp = scenario.probe("orc").hp();
    scenario.probe("orc").damage(hp, DamageType::Force);

    // Whichever runs first saves the orc, and the other one is not spent
    let saves = scenario
        .event_filter()
        .actor("orc")
        .d20_dc(
            D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution)),
            10,
        )
        .filter()
        .len();
    let endurance_left = scenario.probe("orc").resource(ENDURANCE_USES);
    match (scenario.probe("orc").hp(), endurance_left, saves) {
        (1, 0, 0) | (22, 1, 1) => {}
        other => panic!("both features spent on one drop: (hp, endurance uses, saves) = {other:?}"),
    }
}
