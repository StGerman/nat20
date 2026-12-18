//! The Escape action picks the grapple it breaks (ENG-71). Held by two
//! grapplers, a creature escapes one at a time: the action targets a grappler,
//! the check is made against that grapple's escape DC, with Disadvantage only if
//! that grapple imposes it, and a success ends only that grappler's Grappled,
//! with what the block tied to it.
//!
//! SRD 5.2.1, Rules Glossary > Grappling: "A Grappled creature can use its
//! action to make a Strength (Athletics) or Dexterity (Acrobatics) check against
//! the grapple's escape DC, ending the condition on itself on a success."
//! Conditions > Grappled: "You have Disadvantage on attack rolls against any
//! target other than the grappler."

extern crate nat20_core;

use nat20_core::{
    components::{
        actions::action::{ActionConditionResolution, ActionContext},
        d20::{D20CheckKind, D20CheckOutcome, RollMode},
        damage::AttackSource,
        effects::{
            effect::{EffectInstanceTemplate, EffectLifetimeTemplate},
            grapple::GrappleTemplate,
        },
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        skill::Skill,
        time::TimeMode,
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::Scenario,
};

const GRAPPLED: &str = "effect.condition.grappled";
const RESTRAINED: &str = "effect.condition.restrained";
const ESCAPE: &str = "action.escape";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
/// The Fighter is a Champion, whose Remarkable Athlete gives its Athletics
/// checks Advantage, so the roll mode tests escape with Acrobatics.
const ACROBATICS: D20CheckKind = D20CheckKind::Skill(Skill::Acrobatics);

/// A level 5 Fighter at the origin, held by a Giant Crab's Claw (escape DC 11)
/// on one side and a Crocodile's Bite (escape DC 12, Restrained while Grappled)
/// on the other, and a goblin that holds nothing.
fn held_by_crab_and_crocodile() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("crab", "monster.giant_crab")
        .position([-1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("crocodile", "monster.crocodile")
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([0.0, 1.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();

    scenario
        .probe("crab")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    scenario
        .probe("crocodile")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(|context, _| {
            context == &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
        })
        .target_entity("fighter")
        .perform();
    assert_eq!(
        sorted(grapplers_of(&scenario)),
        sorted(vec![scenario.entity("crab"), scenario.entity("crocodile")])
    );
    scenario
        .probe("fighter")
        .assert_effect(GRAPPLED)
        .assert_effect(RESTRAINED);
    scenario
}

fn sorted(mut entities: Vec<hecs::Entity>) -> Vec<hecs::Entity> {
    entities.sort();
    entities
}

fn grapplers_of(scenario: &Scenario) -> Vec<hecs::Entity> {
    systems::grapple::grapplers(&scenario.engine_state, scenario.entity("fighter"))
}

/// The Fighter's Escape (Acrobatics) on `grappler`'s hold, forced to `outcome`.
fn escape_from(scenario: &mut Scenario, grappler: &str, outcome: D20CheckOutcome) {
    scenario
        .probe("fighter")
        .d20_force_outcome(ACROBATICS, outcome)
        .act(ESCAPE)
        .variant("variant.escape.acrobatics")
        .target_entity(grappler)
        .perform();
}

/// The roll mode and DC of the Fighter's last Escape check.
fn last_escape_check(scenario: &Scenario) -> (RollMode, i32) {
    let fighter = scenario.entity("fighter");
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .rev()
        .find_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { actor, result, dc }
                if actor.id() == fighter && result.check.kind() == &ACROBATICS =>
            {
                Some((result.check.advantage_tracker().roll_mode(), dc.total()))
            }
            _ => None,
        })
        .expect("an Escape check")
}

#[test]
fn escaping_the_crab_leaves_the_crocodile_s_hold() {
    let mut scenario = held_by_crab_and_crocodile();
    escape_from(&mut scenario, "crab", D20CheckOutcome::Success);

    // Against the Claw's own DC, not the Bite's higher one
    assert_eq!(last_escape_check(&scenario).1, 11);
    assert_eq!(grapplers_of(&scenario), vec![scenario.entity("crocodile")]);
    // Still Grappled by the crocodile, still Restrained by its Bite, and still
    // able to try to escape it
    scenario
        .probe("fighter")
        .assert_effect(GRAPPLED)
        .assert_effect(RESTRAINED)
        .assert_has_action(ESCAPE);
}

#[test]
fn escaping_the_crocodile_ends_its_restrained_and_leaves_the_crab_s_hold() {
    let mut scenario = held_by_crab_and_crocodile();
    escape_from(&mut scenario, "crocodile", D20CheckOutcome::Success);

    assert_eq!(last_escape_check(&scenario).1, 12);
    assert_eq!(grapplers_of(&scenario), vec![scenario.entity("crab")]);
    // The Restrained tied to the Bite's grapple ends with it
    scenario
        .probe("fighter")
        .assert_effect(GRAPPLED)
        .assert_no_effect(RESTRAINED)
        .assert_has_action(ESCAPE);
}

#[test]
fn a_failed_escape_keeps_both_holds() {
    let mut scenario = held_by_crab_and_crocodile();
    escape_from(&mut scenario, "crocodile", D20CheckOutcome::Failure);
    assert_eq!(grapplers_of(&scenario).len(), 2);
    scenario.probe("fighter").assert_effect(RESTRAINED);
}

#[test]
fn escaping_both_takes_two_escapes() {
    let mut scenario = held_by_crab_and_crocodile();
    escape_from(&mut scenario, "crab", D20CheckOutcome::Success);
    scenario.probe("fighter").end_turn();
    escape_from(&mut scenario, "crocodile", D20CheckOutcome::Success);
    assert!(grapplers_of(&scenario).is_empty());
    scenario
        .probe("fighter")
        .assert_no_effect(GRAPPLED)
        .assert_no_effect(RESTRAINED)
        .assert_no_action(ESCAPE);
}

#[test]
fn escape_targets_only_a_creature_that_holds_the_actor() {
    let mut scenario = held_by_crab_and_crocodile();
    // The goblin holds nothing, and the Fighter is not its own grappler
    for target in ["goblin", "fighter"] {
        scenario
            .probe("fighter")
            .act(ESCAPE)
            .variant("variant.escape.acrobatics")
            .target_entity(target)
            .assert_perform_fails();
    }
    assert_eq!(grapplers_of(&scenario).len(), 2);
}

/// [`held_by_crab_and_crocodile`], and the goblin holds the Fighter too with a
/// grapple whose escape checks have Disadvantage (escape DC 13), as the Mimic's
/// do: "Ability checks made to escape this grapple have Disadvantage"
fn held_by_three() -> Scenario {
    let mut scenario = held_by_crab_and_crocodile();
    let (goblin, fighter) = (scenario.entity("goblin"), scenario.entity("fighter"));
    let template = EffectInstanceTemplate {
        effect_id: GRAPPLED.into(),
        lifetime: EffectLifetimeTemplate::Permanent,
        end_condition: None,
        grapple: Some(GrappleTemplate {
            escape_dc: 13,
            range_feet: 5,
            holds: 1,
            escape_disadvantage: true,
            tied: Vec::new(),
        }),
    };
    systems::effects::add_effect_template(
        &mut scenario.engine_state,
        goblin,
        fighter,
        ModifierSource::Custom("Adhesive".to_string()),
        &template,
        None,
        ActionConditionResolution::Unconditional,
    );
    assert_eq!(grapplers_of(&scenario).len(), 3);
    scenario
}

#[test]
fn another_grapple_s_disadvantage_does_not_apply() {
    let mut scenario = held_by_three();
    escape_from(&mut scenario, "crab", D20CheckOutcome::Failure);
    assert_eq!(last_escape_check(&scenario), (RollMode::Normal, 11));
}

#[test]
fn the_targeted_grapple_s_disadvantage_and_dc_apply() {
    let mut scenario = held_by_three();
    escape_from(&mut scenario, "goblin", D20CheckOutcome::Success);
    assert_eq!(last_escape_check(&scenario), (RollMode::Disadvantage, 13));
    let grapplers = grapplers_of(&scenario);
    assert_eq!(grapplers.len(), 2);
    assert!(!grapplers.contains(&scenario.entity("goblin")));
}

#[test]
fn held_by_one_the_escape_targets_that_grappler() {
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
        .probe("crab")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    scenario.probe("fighter").assert_effect(GRAPPLED);

    escape_from(&mut scenario, "crab", D20CheckOutcome::Success);
    assert_eq!(last_escape_check(&scenario).1, 11);
    scenario
        .probe("fighter")
        .assert_no_effect(GRAPPLED)
        .assert_no_action(ESCAPE);
}
