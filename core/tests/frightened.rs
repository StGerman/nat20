//! The Frightened condition (ENG-59), laid by the SRD 5.2.1 Lion's Roar. One test
//! per clause of the bestiary design's §5 rows Fr1 to Fr3 and T4.
//!
//! SRD 5.2.1, Conditions > Frightened: "You have Disadvantage on ability checks
//! and attack rolls while the source of fear is within line of sight. You can't
//! willingly move closer to the source of fear." Lion, Roar: "Wisdom Saving
//! Throw: DC 11, one creature within 15 feet. Failure: The target has the
//! Frightened condition until the start of the lion's next turn."

extern crate nat20_core;

use std::collections::HashSet;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionConditionResolution,
        activity::{Activity, ActivityError},
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome, RollMode},
        effects::effect::{
            EffectEndCondition, EffectEndVerb, EffectEntiyReference, EffectEventFilter,
            EffectInstanceTemplate, EffectLifetimeTemplate,
        },
        id::EffectId,
        items::equipment::slots::EquipmentSlot,
        modifier::{ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        skill::Skill,
        time::{TimeMode, TurnBoundary},
    },
    systems::{self, movement::MoveMode, movement::MovementError},
    test_utils::scenario::Scenario,
};
use uom::si::length::foot;

const FRIGHTENED: &str = "effect.condition.frightened";
const ROAR: &str = "action.monster.lion_roar";

fn wisdom_save() -> D20CheckKind {
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom))
}

/// A Fighter at the origin and a Lion 3 m (about 10 feet) east of it, within
/// its Roar's 15 feet, and a goblin to the Fighter's west.
fn lion_scenario() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("lion", "monster.lion")
        .position([3.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([-1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

fn roar(scenario: &mut Scenario, save: D20CheckOutcome) {
    scenario
        .probe("fighter")
        .d20_force_outcome(wisdom_save(), save);
    scenario
        .probe("lion")
        .act(ROAR)
        .target_entity("fighter")
        .perform();
}

/// The Fighter, frightened by the lion's Roar.
fn frightened_by_the_lion() -> Scenario {
    let mut scenario = lion_scenario();
    roar(&mut scenario, D20CheckOutcome::Failure);
    scenario.probe("fighter").assert_effect(FRIGHTENED);
    scenario
}

fn attack_roll_mode(scenario: &mut Scenario, target: &str) -> RollMode {
    scenario
        .probe("fighter")
        .preview_attack_roll(target, "action.melee_attack", EquipmentSlot::MeleeMainHand)
        .advantage_tracker()
        .roll_mode()
}

fn ability_check_mode(scenario: &Scenario, skill: Skill) -> RollMode {
    let dc = D20CheckDC::Skill {
        skill,
        dc: ModifierMap::from(ModifierSource::Custom("Test check".into()), 10).evaluate(),
    };
    systems::d20::check_no_event(
        &scenario.engine_state,
        scenario.entity("fighter"),
        &dc,
        None,
    )
    .advantage_tracker()
    .roll_mode()
}

fn save_mode(scenario: &Scenario) -> RollMode {
    let dc = D20CheckDC::SavingThrow {
        saving_throw: SavingThrowKind::Ability(Ability::Dexterity),
        dc: ModifierMap::from(ModifierSource::Custom("Test save".into()), 10).evaluate(),
    };
    systems::d20::check_no_event(
        &scenario.engine_state,
        scenario.entity("fighter"),
        &dc,
        None,
    )
    .advantage_tracker()
    .roll_mode()
}

/// Submits a willing move of the Fighter towards `goal`: the movement error
/// it is refused with, if any.
fn walk(scenario: &mut Scenario, goal: [f32; 3]) -> Option<MovementError> {
    let fighter = scenario.entity("fighter");
    match scenario.engine_state.submit_activity(Activity::Move {
        entity: fighter,
        goal: goal.into(),
    }) {
        Ok(()) => None,
        Err(ActivityError::MovementError(error)) => Some(error),
        Err(error) => panic!("not a movement error: {error:?}"),
    }
}

fn remaining_movement_ft(scenario: &Scenario) -> f32 {
    systems::movement::speed(&scenario.engine_state, scenario.entity("fighter"))
        .remaining_movement()
        .get::<foot>()
}

#[test]
fn the_roar_frightens_on_a_failed_dc_11_wisdom_save() {
    let scenario = frightened_by_the_lion();
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(wisdom_save(), 11)
        .assert_event();

    let mut scenario = lion_scenario();
    roar(&mut scenario, D20CheckOutcome::Success);
    scenario.probe("fighter").assert_no_effect(FRIGHTENED);
}

#[test]
fn fr1_disadvantage_on_attack_rolls_while_the_source_is_in_the_fight() {
    let mut scenario = lion_scenario();
    assert_eq!(attack_roll_mode(&mut scenario, "goblin"), RollMode::Normal);

    roar(&mut scenario, D20CheckOutcome::Failure);
    let check = scenario.probe("fighter").preview_attack_roll(
        "goblin",
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
    );
    assert!(
        check
            .advantage_tracker()
            .summary()
            .contains_key(&ModifierSource::Effect(EffectId::from(FRIGHTENED)))
    );
    assert_eq!(
        check.advantage_tracker().roll_mode(),
        RollMode::Disadvantage
    );
    // Against anyone, the lion too
    assert_eq!(
        attack_roll_mode(&mut scenario, "lion"),
        RollMode::Disadvantage
    );
}

#[test]
fn fr1_disadvantage_on_ability_checks_and_not_on_saving_throws() {
    let mut scenario = lion_scenario();
    assert_eq!(
        ability_check_mode(&scenario, Skill::Persuasion),
        RollMode::Normal
    );
    let fighter = scenario.entity("fighter");
    let calm = systems::d20::passive_score(&scenario.engine_state, fighter, Skill::Perception);

    roar(&mut scenario, D20CheckOutcome::Failure);
    for skill in [Skill::Perception, Skill::Persuasion, Skill::Arcana] {
        assert_eq!(
            ability_check_mode(&scenario, skill),
            RollMode::Disadvantage,
            "{skill:?}"
        );
    }
    let passive = systems::d20::passive_score(&scenario.engine_state, fighter, Skill::Perception);
    assert_eq!(passive, calm - 5, "a passive check counts the Disadvantage");

    let scenario = frightened_by_the_lion();
    assert_eq!(save_mode(&scenario), RollMode::Normal);
}

#[test]
fn fr1_the_disadvantage_stops_when_the_source_leaves_the_fight() {
    let mut scenario = frightened_by_the_lion();
    let lion = scenario.entity("lion");
    systems::combat::start_encounter(&mut scenario.engine_state, HashSet::from([lion]));
    scenario.probe("fighter").assert_effect(FRIGHTENED);
    assert_eq!(attack_roll_mode(&mut scenario, "goblin"), RollMode::Normal);
    assert_eq!(
        ability_check_mode(&scenario, Skill::Persuasion),
        RollMode::Normal
    );
    // Nor does it bar the way
    assert_eq!(walk(&mut scenario, [2.0, 0.0, 0.0]), None);
}

#[test]
fn fr1_the_condition_ends_when_the_source_dies() {
    let mut scenario = frightened_by_the_lion();
    scenario.probe("lion").kill();
    scenario.probe("fighter").assert_no_effect(FRIGHTENED);
    assert_eq!(attack_roll_mode(&mut scenario, "goblin"), RollMode::Normal);
}

#[test]
fn fr1_the_condition_ends_when_the_source_is_gone() {
    let mut scenario = frightened_by_the_lion();
    scenario.despawn("lion");
    scenario.probe("fighter").assert_no_effect(FRIGHTENED);
}

#[test]
fn fr2_a_move_closer_to_the_source_is_refused_and_spends_nothing() {
    let mut scenario = frightened_by_the_lion();
    let before = remaining_movement_ft(&scenario);
    let start = scenario.probe("fighter").position();

    // Straight at the lion
    assert_eq!(
        walk(&mut scenario, [2.0, 0.0, 0.0]),
        Some(MovementError::ConditionPrevents)
    );
    // To a spot as far from the lion as the start, by a path that cuts closer
    assert_eq!(
        walk(&mut scenario, [3.0, 0.0, 3.0]),
        Some(MovementError::ConditionPrevents)
    );
    for _ in 0..10 {
        scenario.update(0.5);
    }
    assert_eq!(remaining_movement_ft(&scenario), before);
    assert_eq!(scenario.probe("fighter").position(), start);
}

#[test]
fn fr2_a_move_away_from_the_source_is_allowed() {
    let mut scenario = frightened_by_the_lion();
    scenario.movement("fighter", [0.0, 0.0, -3.0]);
    let position = scenario.probe("fighter").position();
    assert!(position.z < -2.5, "the Fighter backed off to {position:?}");
}

#[test]
fn fr2_forced_movement_towards_the_source_is_not_refused() {
    let mut scenario = frightened_by_the_lion();
    let fighter = scenario.entity("fighter");
    systems::movement::move_entity(
        &mut scenario.engine_state,
        fighter,
        &[1.5, 0.0, 0.0].into(),
        MoveMode::Displace,
    );
    assert!(scenario.probe("fighter").position().x > 1.0);
    scenario.probe("fighter").assert_effect(FRIGHTENED);
}

#[test]
fn fr3_the_roar_s_fear_ends_at_the_start_of_the_lion_s_next_turn() {
    let mut scenario = lion_scenario();
    scenario
        .encounter()
        .initiative_order(vec!["lion", "fighter", "goblin"])
        .build();
    let lion = scenario.entity("lion");
    let current = |scenario: &Scenario| {
        let encounter = scenario.engine_state.encounter_for_entity(lion).unwrap();
        encounter.current_entity()
    };
    let end_current_turn = |scenario: &mut Scenario| {
        let entity = current(scenario);
        systems::combat::end_turn(&mut scenario.engine_state, entity);
        scenario.update(0.0);
    };
    while current(&scenario) != lion {
        end_current_turn(&mut scenario);
    }

    roar(&mut scenario, D20CheckOutcome::Failure);
    scenario.probe("fighter").assert_effect(FRIGHTENED);
    // Not at the end of the lion's turn, nor at the others'
    end_current_turn(&mut scenario);
    while current(&scenario) != lion {
        scenario.probe("fighter").assert_effect(FRIGHTENED);
        end_current_turn(&mut scenario);
    }
    // At the start of the lion's next turn
    scenario.probe("fighter").assert_no_effect(FRIGHTENED);
}

#[test]
fn fr3_a_repeated_save_the_block_states_ends_it() {
    // No SRD block in core yet repeats a save against Frightened; one that does
    // states it as Hold Person does, an end condition on the effect it lays
    let mut scenario = lion_scenario();
    let (lion, fighter) = (scenario.entity("lion"), scenario.entity("fighter"));
    let dc = D20CheckDC::SavingThrow {
        saving_throw: SavingThrowKind::Ability(Ability::Wisdom),
        dc: ModifierMap::from(ModifierSource::Custom("Test DC".into()), 11).evaluate(),
    };
    scenario
        .probe("fighter")
        .d20_force_outcome(wisdom_save(), D20CheckOutcome::Failure);
    let result = systems::d20::check_no_event(&scenario.engine_state, fighter, &dc, None);
    let template = EffectInstanceTemplate {
        effect_id: FRIGHTENED.into(),
        lifetime: EffectLifetimeTemplate::Permanent,
        end_condition: Some(EffectEndCondition {
            event_filter: EffectEventFilter::TurnBoundary {
                entity: EffectEntiyReference::Target,
                boundary: TurnBoundary::End,
            },
            on_trigger: EffectEndVerb::RepeatApplyCondition,
        }),
        grapple: None,
    };
    systems::effects::add_effect_template(
        &mut scenario.engine_state,
        lion,
        fighter,
        ModifierSource::Custom("Frightful roar".to_string()),
        &template,
        None,
        ActionConditionResolution::Conditional { dc, result },
    );
    scenario.probe("fighter").assert_effect(FRIGHTENED);

    // A failed repeat at the end of its turn keeps it
    scenario.probe("fighter").end_turn();
    scenario.probe("fighter").assert_effect(FRIGHTENED);

    // A success ends it
    scenario
        .probe("fighter")
        .d20_force_outcome(wisdom_save(), D20CheckOutcome::Success);
    scenario.probe("fighter").end_turn();
    scenario.probe("fighter").assert_no_effect(FRIGHTENED);
}

#[test]
fn t4_the_condition_records_who_laid_it() {
    let scenario = frightened_by_the_lion();
    assert_eq!(
        systems::frightened::sources(&scenario.engine_state, scenario.entity("fighter")),
        vec![scenario.entity("lion")]
    );
}

#[test]
fn a_creature_immune_to_frightened_is_not_frightened() {
    for block in ["monster.knight", "monster.lemure", "monster.animated_armor"] {
        let mut scenario = lion_scenario();
        scenario
            .spawn_monster("immune", block)
            .position([0.0, 0.0, 2.0], false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
        scenario
            .probe("immune")
            .d20_force_outcome(wisdom_save(), D20CheckOutcome::Failure);
        scenario
            .probe("lion")
            .act(ROAR)
            .target_entity("immune")
            .perform();
        scenario.probe("immune").assert_no_effect(FRIGHTENED);
    }
}

#[test]
fn fr1_no_disadvantage_while_the_world_hides_the_source_and_still_no_approach() {
    // Codex review finding 32: "while the source of fear is within line of
    // sight". The lion sinks below the ground plane, which stands between it
    // and the Fighter's eyes: no Disadvantage. "You can't willingly move closer
    // to the source of fear" asks for no sight, so the way is still barred
    let mut scenario = frightened_by_the_lion();
    let lion = scenario.entity("lion");
    systems::geometry::teleport_to(
        &mut scenario.engine_state.world,
        lion,
        &[3.0, -5.0, 0.0].into(),
    );
    scenario.probe("fighter").assert_effect(FRIGHTENED);
    assert_eq!(attack_roll_mode(&mut scenario, "goblin"), RollMode::Normal);
    assert_eq!(
        ability_check_mode(&scenario, Skill::Persuasion),
        RollMode::Normal
    );
    assert!(walk(&mut scenario, [2.0, 0.0, 0.0]).is_some());
    // Back in sight, the Disadvantage is back
    systems::geometry::teleport_to(
        &mut scenario.engine_state.world,
        lion,
        &[3.0, 0.0, 0.0].into(),
    );
    assert_eq!(
        attack_roll_mode(&mut scenario, "goblin"),
        RollMode::Disadvantage
    );
}

#[test]
fn fr1_the_condition_ends_when_the_source_leaves_the_fight_off_its_turn() {
    // Copilot on core #164: leaving an encounter hands the lifetimes timed on
    // the lion's turns to the next creature, so the Roar no longer read as the
    // lion's own; despawned on the Fighter's turn, the lion still takes it along
    let mut scenario = lion_scenario();
    scenario
        .encounter()
        .initiative_order(vec!["lion", "fighter", "goblin"])
        .build();
    let lion = scenario.entity("lion");
    let current = |scenario: &Scenario| {
        let encounter = scenario.engine_state.encounter_for_entity(lion).unwrap();
        encounter.current_entity()
    };
    while current(&scenario) != lion {
        let entity = current(&scenario);
        systems::combat::end_turn(&mut scenario.engine_state, entity);
        scenario.update(0.0);
    }
    roar(&mut scenario, D20CheckOutcome::Failure);
    let fighter = scenario.entity("fighter");
    while current(&scenario) != fighter {
        let entity = current(&scenario);
        systems::combat::end_turn(&mut scenario.engine_state, entity);
        scenario.update(0.0);
    }
    scenario.probe("fighter").assert_effect(FRIGHTENED);
    scenario.despawn("lion");
    scenario.probe("fighter").assert_no_effect(FRIGHTENED);
}
