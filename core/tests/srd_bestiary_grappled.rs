//! Grappled and the Escape action (ENG-58), proved by the SRD 5.2.1 Giant Crab (a
//! rider on a Claw hit) and Constrictor Snake (Constrict, a saving throw). One
//! test per rule of the bestiary design's §5: G1, G2, G4 to G8 and G10; G3
//! (Movable) and G9 (release at will) are left out. B5 for both blocks (attack,
//! save and escape DC numbers) and B6 (each grapple has its tests).
//!
//! SRD 5.2.1, Rules Glossary > Grappling: "A Grappled creature can use its
//! action to make a Strength (Athletics) or Dexterity (Acrobatics) check against
//! the grapple's escape DC, ending the condition on itself on a success. The
//! condition also ends if the grappler has the Incapacitated condition or if the
//! distance between the Grappled target and the grappler exceeds the grapple's
//! range."

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::{ActionConditionResolution, ActionResultComponent, EffectResultKind},
        d20::{D20CheckKind, D20CheckOutcome, RollMode},
        damage::AttackSource,
        effects::{
            condition_immunity::ConditionImmunities,
            effect::{EffectInstanceTemplate, EffectLifetimeTemplate},
            grapple::GrappleTemplate,
        },
        id::EffectId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
        skill::Skill,
        time::TimeMode,
    },
    engine::event::EventKind,
    systems::{self, movement::MoveMode},
    test_utils::scenario::Scenario,
};
use uom::si::length::foot;

/// Block id -> seed row.
const GRAPPLERS: &[(&str, &str)] = &[
    ("giant_crab", "giant-crab"),
    ("constrictor_snake", "constrictor-snake"),
];

const GRAPPLED: &str = "effect.condition.grappled";
const RESTRAINED: &str = "effect.condition.restrained";
const ESCAPE: &str = "action.escape";
const CONSTRICT: &str = "action.monster.constrictor_snake_constrict";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const ATHLETICS: D20CheckKind = D20CheckKind::Skill(Skill::Athletics);
const ACROBATICS: D20CheckKind = D20CheckKind::Skill(Skill::Acrobatics);

fn strength_save() -> D20CheckKind {
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Strength))
}

#[test]
fn grapplers_attacks_saves_and_escape_dcs_match_the_srd() {
    common::attacks_match_the_srd(GRAPPLERS);
}

/// A Fighter at the origin, a Giant Crab beside it and a goblin on the far side
/// of the Fighter, both within reach of it.
fn crab_scenario() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("crab", "monster.giant_crab")
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([-1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

fn claw(scenario: &mut Scenario, target: &str) {
    scenario
        .probe("crab")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity(target)
        .perform();
}

/// The crab grapples the Fighter with a Claw hit.
fn grappled_by_the_crab() -> Scenario {
    let mut scenario = crab_scenario();
    claw(&mut scenario, "fighter");
    scenario.probe("fighter").assert_effect(GRAPPLED);
    scenario
}

fn escape(scenario: &mut Scenario, skill: D20CheckKind, outcome: D20CheckOutcome) {
    let variant = match skill {
        ATHLETICS => "variant.escape.athletics",
        _ => "variant.escape.acrobatics",
    };
    scenario
        .probe("fighter")
        .d20_force_outcome(skill, outcome)
        .act(ESCAPE)
        .variant(variant)
        .target_grappler()
        .perform();
}

fn speed_ft(scenario: &mut Scenario, handle: &str) -> f32 {
    scenario.probe(handle).movement_speed().get::<foot>()
}

fn attack_roll_mode(scenario: &mut Scenario, attacker: &str, target: &str) -> RollMode {
    scenario
        .probe(attacker)
        .preview_attack_roll(target, "action.melee_attack", EquipmentSlot::MeleeMainHand)
        .advantage_tracker()
        .roll_mode()
}

/// The `effects` of every Removed effect result logged so far.
fn removed_effects(scenario: &Scenario) -> Vec<Vec<EffectId>> {
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::ActionResult { result, .. } => Some(result.components.iter()),
            _ => None,
        })
        .flatten()
        .filter_map(|component| match component {
            ActionResultComponent::Effect(effect) if effect.result == EffectResultKind::Removed => {
                Some(effect.effects.clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn g1_a_grappled_creature_has_speed_0_that_dash_does_not_raise() {
    let mut scenario = crab_scenario();
    assert!(speed_ft(&mut scenario, "fighter") > 0.0);

    claw(&mut scenario, "fighter");
    assert_eq!(speed_ft(&mut scenario, "fighter"), 0.0);
    scenario.probe("fighter").act("action.dash").perform();
    assert_eq!(speed_ft(&mut scenario, "fighter"), 0.0);
}

#[test]
fn g2_a_grappled_creature_has_disadvantage_against_anyone_but_the_grappler() {
    let mut scenario = crab_scenario();
    assert_eq!(
        attack_roll_mode(&mut scenario, "fighter", "goblin"),
        RollMode::Normal
    );

    claw(&mut scenario, "fighter");
    assert_eq!(
        attack_roll_mode(&mut scenario, "fighter", "goblin"),
        RollMode::Disadvantage
    );
    assert_eq!(
        attack_roll_mode(&mut scenario, "fighter", "crab"),
        RollMode::Normal
    );
}

#[test]
fn g4_the_escape_action_is_offered_only_while_grappled() {
    let mut scenario = crab_scenario();
    scenario.probe("fighter").assert_no_action(ESCAPE);

    claw(&mut scenario, "fighter");
    scenario.probe("fighter").assert_action_available(ESCAPE);
}

#[test]
fn g4_a_failed_escape_spends_the_action_and_may_be_tried_again() {
    let mut scenario = grappled_by_the_crab();
    escape(&mut scenario, ATHLETICS, D20CheckOutcome::Failure);
    // Tactical Mind offers to turn the failure; the Fighter keeps it
    scenario.react("fighter").option_none().perform();
    scenario.probe("fighter").assert_effect(GRAPPLED);
    assert_eq!(scenario.probe("fighter").resource("resource.action"), 0);
    scenario.probe("fighter").assert_action_unavailable(ESCAPE);

    // The next turn it tries again, and breaks free
    scenario.probe("fighter").end_turn();
    escape(&mut scenario, ACROBATICS, D20CheckOutcome::Success);
    scenario.probe("fighter").assert_no_effect(GRAPPLED);
    scenario.probe("fighter").assert_no_action(ESCAPE);
}

#[test]
fn g4_the_escape_check_is_made_against_the_grapple_s_escape_dc() {
    for (skill, variant) in [(ATHLETICS, "athletics"), (ACROBATICS, "acrobatics")] {
        let mut scenario = grappled_by_the_crab();
        escape(&mut scenario, skill.clone(), D20CheckOutcome::Success);
        scenario.probe("fighter").assert_no_effect(GRAPPLED);
        scenario
            .event_filter()
            .actor("fighter")
            .d20_dc(skill, 11)
            .assert_event();
        // Its end is logged like a timed condition's, so the table hears it
        assert!(
            removed_effects(&scenario)
                .iter()
                .any(|effects| effects.contains(&EffectId::from(GRAPPLED))),
            "{variant}: the grapple's end is logged"
        );
    }
}

#[test]
fn g5_the_grapple_ends_when_the_grappler_is_incapacitated() {
    let mut scenario = grappled_by_the_crab();
    scenario
        .probe("crab")
        .apply_effect("effect.condition.paralyzed");
    scenario.probe("fighter").assert_no_effect(GRAPPLED);
}

#[test]
fn g5_the_grapple_ends_when_the_grappler_drops_to_0_hit_points() {
    let mut scenario = grappled_by_the_crab();
    scenario.probe("crab").kill();
    scenario.probe("fighter").assert_no_effect(GRAPPLED);
}

#[test]
fn g5_the_grapple_ends_when_the_grappler_is_gone() {
    let mut scenario = grappled_by_the_crab();
    scenario.despawn("crab");
    scenario.probe("fighter").assert_no_effect(GRAPPLED);
}

#[test]
fn g6_the_grapple_ends_when_the_held_creature_is_pushed_out_of_range() {
    let mut scenario = grappled_by_the_crab();
    // A short shove keeps it within 5 feet
    let fighter = scenario.entity("fighter");
    systems::movement::move_entity(
        &mut scenario.engine_state,
        fighter,
        &[0.2, 0.0, 0.0].into(),
        MoveMode::Displace,
    );
    scenario.probe("fighter").assert_effect(GRAPPLED);

    // Forceful Blow's 15 feet
    systems::movement::move_entity(
        &mut scenario.engine_state,
        fighter,
        &[-4.5, 0.0, 0.0].into(),
        MoveMode::Displace,
    );
    scenario.probe("fighter").assert_no_effect(GRAPPLED);
}

#[test]
fn g6_the_grapple_ends_when_the_grappler_walks_away() {
    let mut scenario = grappled_by_the_crab();
    scenario.movement("crab", [5.0, 0.0, 0.0]);
    // It stops at the edge of the Fighter's reach, which lets it go by
    scenario.react("fighter").option_none().perform();
    for _ in 0..10 {
        scenario.update(0.5);
    }
    assert!(
        scenario.probe("crab").position().x > 4.0,
        "the crab walked off"
    );
    scenario.probe("fighter").assert_no_effect(GRAPPLED);
}

#[test]
fn g7_the_crab_holds_two_and_then_targets_only_those_it_holds() {
    let mut scenario = crab_scenario();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .position([1.0, 1.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .position([2.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();

    claw(&mut scenario, "fighter");
    scenario.probe("crab").end_turn();
    claw(&mut scenario, "cleric");
    scenario.probe("fighter").assert_effect(GRAPPLED);
    scenario.probe("cleric").assert_effect(GRAPPLED);

    // Both claws are full: the wizard can't be targeted, the held ones can
    scenario.probe("crab").end_turn();
    scenario
        .probe("crab")
        .act("action.melee_attack")
        .target_entity("wizard")
        .assert_perform_fails();
    claw(&mut scenario, "fighter");

    // One gets free, and a claw is free for the wizard
    escape(&mut scenario, ATHLETICS, D20CheckOutcome::Success);
    scenario.probe("crab").end_turn();
    claw(&mut scenario, "wizard");
    scenario.probe("wizard").assert_effect(GRAPPLED);
}

#[test]
fn g7_the_snake_holds_one_with_constrict() {
    let mut scenario = constrict_scenario();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .position([1.0, 1.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    constrict(&mut scenario, "fighter", D20CheckOutcome::Failure);
    scenario.probe("snake").end_turn();
    scenario
        .probe("snake")
        .act(CONSTRICT)
        .target_entity("cleric")
        .assert_perform_fails();
}

#[test]
fn g8_the_crab_grapples_only_a_medium_or_smaller_target() {
    let mut scenario = crab_scenario();
    scenario
        .spawn_monster("snake", "monster.constrictor_snake")
        .position([1.0, -1.5, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let before = scenario.probe("snake").hp();
    claw(&mut scenario, "snake");
    assert!(scenario.probe("snake").hp() < before, "the Claw still hits");
    scenario.probe("snake").assert_no_effect(GRAPPLED);
}

#[test]
fn g8_constrict_can_t_target_a_large_creature() {
    let mut scenario = constrict_scenario();
    scenario
        .spawn_monster("other_snake", "monster.constrictor_snake")
        .position([1.0, -1.5, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("snake")
        .act(CONSTRICT)
        .target_entity("other_snake")
        .assert_perform_fails();
}

#[test]
fn g10_what_a_block_ties_to_its_grapple_starts_and_ends_with_it() {
    let mut scenario = crab_scenario();
    let (goblin, fighter) = (scenario.entity("goblin"), scenario.entity("fighter"));
    let template = EffectInstanceTemplate {
        effect_id: GRAPPLED.into(),
        lifetime: EffectLifetimeTemplate::Permanent,
        end_condition: None,
        grapple: Some(GrappleTemplate {
            escape_dc: 12,
            range_feet: 5,
            holds: 1,
            escape_disadvantage: false,
            tied: vec![RESTRAINED.into()],
        }),
    };
    systems::effects::add_effect_template(
        &mut scenario.engine_state,
        goblin,
        fighter,
        ModifierSource::Custom("Bite".to_string()),
        &template,
        None,
        ActionConditionResolution::Unconditional,
    );
    scenario
        .probe("fighter")
        .assert_effect(GRAPPLED)
        .assert_effect(RESTRAINED);

    escape(&mut scenario, ATHLETICS, D20CheckOutcome::Success);
    scenario
        .probe("fighter")
        .assert_no_effect(GRAPPLED)
        .assert_no_effect(RESTRAINED);
    assert!(
        removed_effects(&scenario)
            .iter()
            .any(|effects| effects.contains(&EffectId::from(RESTRAINED))),
        "the tied condition's end is logged with the grapple's"
    );
}

#[test]
fn a_creature_immune_to_grappled_is_not_held_and_still_takes_the_damage() {
    let mut scenario = crab_scenario();
    let fighter = scenario.entity("fighter");
    scenario
        .engine_state
        .world
        .insert_one(fighter, ConditionImmunities(vec!["grappled".to_string()]))
        .unwrap();
    let before = scenario.probe("fighter").hp();
    claw(&mut scenario, "fighter");
    assert!(scenario.probe("fighter").hp() < before);
    scenario.probe("fighter").assert_no_effect(GRAPPLED);
}

/// A Fighter at the origin and a Constrictor Snake beside it.
fn constrict_scenario() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("snake", "monster.constrictor_snake")
        .position([1.5, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

fn constrict(scenario: &mut Scenario, target: &str, save: D20CheckOutcome) {
    scenario
        .probe(target)
        .d20_force_outcome(strength_save(), save);
    scenario
        .probe("snake")
        .act(CONSTRICT)
        .target_entity(target)
        .perform();
}

#[test]
fn constrict_grapples_on_a_failed_save_with_escape_dc_12() {
    let mut scenario = constrict_scenario();
    let before = scenario.probe("fighter").hp();
    constrict(&mut scenario, "fighter", D20CheckOutcome::Failure);
    let lost = before - scenario.probe("fighter").hp();
    assert!((3..=12).contains(&lost), "3d4 Bludgeoning, lost {lost}");
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(strength_save(), 12)
        .assert_event();
    scenario.probe("fighter").assert_effect(GRAPPLED);
    assert_eq!(
        systems::grapple::grapplers(&scenario.engine_state, scenario.entity("fighter")),
        vec![scenario.entity("snake")]
    );

    escape(&mut scenario, ACROBATICS, D20CheckOutcome::Success);
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(ACROBATICS, 12)
        .assert_event();
    scenario.probe("fighter").assert_no_effect(GRAPPLED);
}

#[test]
fn constrict_does_nothing_on_a_successful_save() {
    let mut scenario = constrict_scenario();
    let before = scenario.probe("fighter").hp();
    constrict(&mut scenario, "fighter", D20CheckOutcome::Success);
    assert_eq!(scenario.probe("fighter").hp(), before);
    scenario.probe("fighter").assert_no_effect(GRAPPLED);
}

fn feet(value: f32) -> f32 {
    uom::si::f32::Length::new::<foot>(value).get::<uom::si::length::meter>()
}

/// A Fighter at the origin and a goblin beside it, and `monster` as "holder"
/// `distance` feet away along x.
fn fighter_and_reach(monster: &str, distance: f32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("holder", monster)
        .position([feet(distance), 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

#[test]
fn the_chuuls_pincer_holds_at_its_10_foot_reach() {
    // SRD 5.2.1, Chuul, Pincer: "reach 10 ft." and "the Grappled condition
    // (escape DC 14)". Codex review 11: the grapple took the default 5 feet and
    // ended as soon as it began
    let mut scenario = fighter_and_reach("monster.chuul", 13.0);
    scenario
        .probe("holder")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    scenario.probe("fighter").assert_effect(GRAPPLED);
    let fighter = scenario.entity("fighter");
    let distance = systems::geometry::distance_between_entities(
        &scenario.engine_state.world,
        scenario.entity("holder"),
        fighter,
    )
    .unwrap()
    .get::<foot>();
    assert!(distance > 5.5, "held beyond 5 feet: {distance}");

    // Beyond its reach it lets go
    systems::movement::move_entity(
        &mut scenario.engine_state,
        fighter,
        &[feet(-10.0), 0.0, 0.0].into(),
        MoveMode::Displace,
    );
    scenario.probe("fighter").assert_no_effect(GRAPPLED);
}

#[test]
fn the_giant_constrictor_snake_holds_at_10_feet() {
    // SRD 5.2.1, Giant Constrictor Snake, Constrict: "one Large or smaller
    // creature the snake can see within 10 feet. Failure: [...] the target has
    // the Grappled condition (escape DC 14)". Codex review 12
    let mut scenario = fighter_and_reach("monster.giant_constrictor_snake", 13.0);
    scenario
        .probe("fighter")
        .d20_force_outcome(strength_save(), D20CheckOutcome::Failure);
    scenario
        .probe("holder")
        .act("action.monster.giant_constrictor_snake_constrict")
        .target_entity("fighter")
        .perform();
    scenario.probe("fighter").assert_effect(GRAPPLED);
}

#[test]
fn a_second_grappler_grapples_a_creature_another_already_holds() {
    // SRD 5.2.1, Rules Glossary > Grappling: "A creature can grapple another
    // creature", each grapple with its own grappler. Codex review 13: a second
    // crab's Claw hit added no hold, and killing the first freed the Fighter
    let mut scenario = crab_scenario();
    scenario
        .spawn_monster("crab2", "monster.giant_crab")
        .position([0.0, 0.0, 1.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    claw(&mut scenario, "fighter");
    scenario
        .probe("crab2")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    let fighter = scenario.entity("fighter");
    let mut holders = systems::grapple::grapplers(&scenario.engine_state, fighter);
    holders.sort();
    let mut expected = vec![scenario.entity("crab"), scenario.entity("crab2")];
    expected.sort();
    assert_eq!(holders, expected);

    // The first crab's death leaves the second's hold
    scenario.probe("crab").kill();
    scenario.probe("fighter").assert_effect(GRAPPLED);

    // The same crab's second hit on a creature it holds adds no second hold
    scenario.probe("crab2").end_turn();
    scenario
        .probe("crab2")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    assert_eq!(
        systems::grapple::grapplers(&scenario.engine_state, fighter),
        vec![scenario.entity("crab2")]
    );
}

#[test]
fn held_by_two_the_creature_has_disadvantage_against_either_grappler() {
    // Grappled: "You have Disadvantage on attack rolls against any target other
    // than the grappler." Codex review 15: held by the crab and the goblin, an
    // attack on the crab still has the goblin's grapple to contend with
    let mut scenario = grappled_by_the_crab();
    let (goblin, fighter) = (scenario.entity("goblin"), scenario.entity("fighter"));
    let template = EffectInstanceTemplate {
        effect_id: GRAPPLED.into(),
        lifetime: EffectLifetimeTemplate::Permanent,
        end_condition: None,
        grapple: Some(GrappleTemplate {
            escape_dc: 12,
            range_feet: 5,
            holds: 1,
            escape_disadvantage: false,
            tied: Vec::new(),
        }),
    };
    systems::effects::add_effect_template(
        &mut scenario.engine_state,
        goblin,
        fighter,
        ModifierSource::Custom("Grab".to_string()),
        &template,
        None,
        ActionConditionResolution::Unconditional,
    );
    assert_eq!(
        attack_roll_mode(&mut scenario, "fighter", "crab"),
        RollMode::Disadvantage
    );
    assert_eq!(
        attack_roll_mode(&mut scenario, "fighter", "goblin"),
        RollMode::Disadvantage
    );
}
