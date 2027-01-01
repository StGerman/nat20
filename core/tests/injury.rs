//! An injury lasts as long as the hurt it came with: a broken leg halves the Speed and
//! ends once the creature is healed to its Hit Point maximum, whatever healed it.

use nat20_core::{
    components::{
        actions::action::{ActionConditionResolution, ActionResultComponent, EffectResultKind},
        damage::DamageType,
        dice::DieSize,
        effects::effect::{EffectInstanceTemplate, EffectLifetimeTemplate},
        modifier::ModifierSource,
    },
    engine::{
        command::{Command, DebugCommand},
        event::{Event, EventKind},
    },
    systems::{self, time::RestKind},
    test_utils::scenario::{Operator, Scenario},
};

use uom::si::length::foot;

const BROKEN_LEG: &str = "effect.injury.broken_leg";

fn break_leg(scenario: &mut Scenario, name: &str) {
    let entity = scenario.entity(name);
    systems::effects::add_effect_template(
        &mut scenario.engine_state,
        entity,
        entity,
        ModifierSource::Custom("Injury".to_string()),
        &EffectInstanceTemplate {
            effect_id: BROKEN_LEG.into(),
            lifetime: EffectLifetimeTemplate::Permanent,
            end_condition: None,
            grapple: None,
        },
        None,
        ActionConditionResolution::Unconditional,
    );
    scenario.update(0.0);
}

/// A paladin beside a commoner (4 Hit Points) at 2 of them with a broken leg
fn green() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("paladin", "hero.paladin")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("miller", "monster.commoner")
        .position([1.2, 0.0, 0.0], true)
        .spawn();
    scenario.probe("miller").damage(2, DamageType::Force);
    break_leg(&mut scenario, "miller");
    scenario
        .probe("miller")
        .assert_hp(Operator::Equal(2))
        .assert_effect(BROKEN_LEG);
    scenario
}

/// Heals the commoner by `amount`, then logs an event for the engine to settle on
fn heal(scenario: &mut Scenario, amount: u32) {
    let miller = scenario.entity("miller");
    systems::health::heal(&mut scenario.engine_state.world, miller, amount);
    scenario.probe("paladin").act("action.dodge").perform();
}

fn speed(scenario: &mut Scenario) -> f32 {
    scenario
        .probe("miller")
        .movement_speed()
        .get::<foot>()
        .round()
}

#[test]
fn a_broken_leg_halves_the_speed_until_the_creature_is_whole() {
    let mut scenario = green();
    assert_eq!(speed(&mut scenario), 15.0);
    heal(&mut scenario, 2);
    scenario.probe("miller").assert_no_effect(BROKEN_LEG);
    assert_eq!(speed(&mut scenario), 30.0);
}

#[test]
fn a_long_rest_mends_it() {
    let mut scenario = green();
    scenario
        .probe("miller")
        .rest(RestKind::Long)
        .assert_hp(Operator::Equal(4))
        .assert_no_effect(BROKEN_LEG);
}

#[test]
fn a_hit_point_die_mends_it() {
    let mut scenario = green();
    scenario.probe("paladin").damage(1, DamageType::Force);
    break_leg(&mut scenario, "paladin");
    scenario.probe("paladin").assert_effect(BROKEN_LEG);
    let paladin = scenario.entity("paladin");
    let engine = &mut scenario.engine_state;
    systems::time::start_rest(engine, vec![paladin], &RestKind::Short).unwrap();
    systems::health::spend_hit_point_die(engine, paladin, DieSize::D10).unwrap();
    scenario.probe("paladin").assert_no_effect(BROKEN_LEG);
}

#[test]
fn healed_in_part_it_is_still_broken() {
    let mut scenario = green();
    heal(&mut scenario, 1);
    scenario
        .probe("miller")
        .assert_hp(Operator::Equal(3))
        .assert_effect(BROKEN_LEG);
}

#[test]
fn lay_on_hands_mends_a_broken_leg() {
    let mut scenario = green();
    scenario
        .probe("paladin")
        .act("action.paladin.lay_on_hands")
        .variant("variant.lay_on_hands.full")
        .target_entity("miller")
        .perform();
    scenario.update(1.0);
    let removed = |event: &Event| match &event.kind {
        EventKind::ActionResult { result, .. } => result.components.iter().any(|component| {
            matches!(component, ActionResultComponent::Effect(effect)
                if effect.result == EffectResultKind::Removed
                    && effect.effects.contains(&BROKEN_LEG.into()))
        }),
        _ => false,
    };
    let log = &scenario.engine_state.event_log.events;
    assert_eq!(log.iter().filter(|event| removed(event)).count(), 1);
    scenario
        .probe("miller")
        .assert_hp(Operator::Equal(4))
        .assert_no_effect(BROKEN_LEG);
}

/// At once, without an event of its own to settle on
#[test]
fn debug_heal_to_full_hit_points_ends_the_injury() {
    let mut scenario = green();
    let miller = scenario.entity("miller");
    let heal = |amount| {
        Command::Debug(DebugCommand::Heal {
            entity: miller,
            amount,
        })
    };

    heal(1).apply(&mut scenario.engine_state).unwrap();
    scenario.probe("miller").assert_effect(BROKEN_LEG);

    heal(1).apply(&mut scenario.engine_state).unwrap();
    scenario
        .probe("miller")
        .assert_hp(Operator::Equal(4))
        .assert_no_effect(BROKEN_LEG);
}
