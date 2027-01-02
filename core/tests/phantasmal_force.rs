//! Phantasmal Force (SRD 5.2.1): a phantasm in one creature's mind that stays where it was made
//! and hurts that creature near it.

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckKind, D20CheckOutcome},
        id::{SpeciesId, SpellId},
        saving_throw::SavingThrowKind,
        skill::Skill,
        spells::spellbook::{GrantedSpellSource, SpellSource},
        time::TimeMode,
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::{Operator, Scenario},
};
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

const CAST: &str = "action.phantasmal_force";
const PHANTASM: &str = "effect.spell.phantasmal_force";
const STUDY: &str = "action.study_phantasm";
const FIGHTER: &str = "hero.fighter";
const OGRE: &str = "monster.ogre";
const INVESTIGATION: D20CheckKind = D20CheckKind::Skill(Skill::Investigation);

fn metres(feet: f32) -> f32 {
    Length::new::<foot>(feet).get::<meter>()
}

/// The creature casts the spell as one its species gave it
fn know(scenario: &mut Scenario, handle: &str, spell: &str, level: u8) {
    let entity = scenario.entity(handle);
    let species = "nat20_core::species.human".parse::<SpeciesId>().unwrap();
    let source = SpellSource::Granted {
        source: GrantedSpellSource::Species(species),
        level,
    };
    let spell = SpellId::from(spell);
    systems::spells::add_spell(&mut scenario.engine_state, entity, &spell, &source).unwrap();
}

/// A wizard who knows the spell, and a foe 30 feet away, in a fight: a fighter that acts when
/// told to, or an ogre that plays itself
fn fight(foe: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("caster", "hero.wizard")
        .level(4)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let there = [metres(30.0), 0.0, 0.0];
    if foe == OGRE {
        scenario
            .spawn_monster("foe", foe)
            .position(there, false)
            .spawn();
    } else {
        scenario
            .spawn_hero("foe", foe)
            .level(4)
            .faction("faction.goblins")
            .position(there, false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    know(&mut scenario, "caster", "spell.phantasmal_force", 2);
    scenario
        .encounter()
        .initiative_order(vec!["caster", "foe"])
        .build();
    scenario
}

fn cast(scenario: &mut Scenario, save: D20CheckOutcome) {
    let intelligence = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Intelligence));
    scenario.probe("foe").d20_force_outcome(intelligence, save);
    scenario.act("caster", CAST).target_entity("foe").perform();
}

/// The foe's loss of Hit Points from now to the start of the caster's next turn
fn lost_in_a_round(scenario: &mut Scenario) -> u32 {
    let before = scenario.probe("foe").hp();
    scenario.probe("caster").end_turn();
    scenario.probe("foe").end_turn();
    before - scenario.probe("foe").hp()
}

/// The Studies the foe has made
fn studies(scenario: &Scenario) -> usize {
    scenario
        .event_filter()
        .actor("foe")
        .filter()
        .into_iter()
        .filter(|event| {
            matches!(&event.kind, EventKind::D20CheckResolved { result, .. }
                if *result.check.kind() == INVESTIGATION)
        })
        .count()
}

#[test]
fn a_failed_save_hurts_at_once_and_again_on_each_of_the_casters_turns() {
    let mut scenario = fight(FIGHTER);
    let full = scenario.probe("foe").hp();
    cast(&mut scenario, D20CheckOutcome::Failure);
    assert!((2..=16).contains(&(full - scenario.probe("foe").hp())));
    scenario.probe("foe").assert_effect(PHANTASM);
    scenario.probe("caster").assert_concentration(PHANTASM);
    for _ in 0..2 {
        assert!((2..=16).contains(&lost_in_a_round(&mut scenario)));
    }
}

#[test]
fn a_successful_save_leaves_nothing() {
    let mut scenario = fight(FIGHTER);
    let full = scenario.probe("foe").hp();
    cast(&mut scenario, D20CheckOutcome::Success);
    assert_eq!(scenario.probe("foe").hp(), full);
    scenario
        .probe("foe")
        .assert_no_effect(PHANTASM)
        .assert_no_action(STUDY);
    scenario.probe("caster").assert_no_concentration();
}

#[test]
fn it_stays_where_it_was_made_and_reaches_5_feet_from_its_cube() {
    let mut scenario = fight(FIGHTER);
    cast(&mut scenario, D20CheckOutcome::Failure);
    // The cube's side is 5 feet from its middle, and the ogre's own body is wider than a foot
    scenario.probe("foe").teleport([metres(40.5), 0.0, 0.0]);
    assert!(lost_in_a_round(&mut scenario) >= 2);
    scenario.probe("foe").teleport([metres(45.0), 0.0, 0.0]);
    assert_eq!(lost_in_a_round(&mut scenario), 0);
    scenario.probe("foe").assert_effect(PHANTASM);
    // It comes back into it
    scenario.probe("foe").teleport([metres(30.0), 0.0, 0.0]);
    assert!(lost_in_a_round(&mut scenario) >= 2);
}

#[test]
fn its_later_damage_is_the_casters_to_answer() {
    let mut scenario = fight(FIGHTER);
    know(&mut scenario, "foe", "spell.hellish_rebuke", 1);
    cast(&mut scenario, D20CheckOutcome::Failure);
    scenario.react("foe").option_none().perform();
    scenario.probe("caster").end_turn();
    scenario.probe("foe").end_turn();
    let unhurt = scenario.probe("caster").hp();
    scenario
        .react("foe")
        .option_id("action.hellish_rebuke")
        .perform();
    assert!(scenario.probe("caster").hp() < unhurt);
    scenario
        .probe("foe")
        .assert_resource("resource.reaction", Operator::Equal(0));
}

#[test]
fn a_study_against_the_spells_dc_sees_through_it() {
    let mut scenario = fight(FIGHTER);
    cast(&mut scenario, D20CheckOutcome::Failure);
    scenario.probe("caster").end_turn();
    scenario
        .probe("foe")
        .d20_force_outcome(INVESTIGATION, D20CheckOutcome::Failure)
        .act(STUDY)
        .perform();
    scenario
        .probe("foe")
        .assert_effect(PHANTASM)
        .assert_resource("resource.action", Operator::Equal(0))
        .end_turn();
    // Ending its turn, the Fighter declines what it could do about the failed check (Tactical
    // Mind), so the check stands
    assert_eq!(studies(&scenario), 1);
    scenario.probe("caster").end_turn();
    scenario
        .probe("foe")
        .d20_force_outcome(INVESTIGATION, D20CheckOutcome::Success)
        .act(STUDY)
        .perform();
    scenario
        .probe("foe")
        .assert_no_effect(PHANTASM)
        .assert_no_action(STUDY);
    scenario.probe("caster").assert_no_concentration();
}

#[test]
fn the_study_is_made_against_the_casters_spell_save_dc() {
    let mut scenario = fight(FIGHTER);
    cast(&mut scenario, D20CheckOutcome::Failure);
    let foe = scenario.entity("foe");
    let dc = systems::phantasm::study_dc(&scenario.engine_state, foe, Skill::Investigation);
    // 8, a level 4 wizard's +2 and Intelligence
    assert!((12..=14).contains(&dc.total()), "{dc:?}");
}

#[test]
fn it_hurts_ten_times_in_its_minute() {
    let mut scenario = fight(FIGHTER);
    cast(&mut scenario, D20CheckOutcome::Failure);
    let foe = scenario.entity("foe");
    let mut hurts = 1;
    for _ in 0..10 {
        let full = scenario.probe("foe").max_hp();
        systems::health::heal(&mut scenario.engine_state.world, foe, full);
        hurts += u32::from(lost_in_a_round(&mut scenario) > 0);
    }
    assert_eq!(hurts, 10);
    scenario.probe("foe").assert_no_effect(PHANTASM);
}

#[test]
fn a_scripted_creature_spends_its_action_to_study_what_hurts_it() {
    let mut scenario = fight(OGRE);
    scenario.probe("caster").teleport([metres(60.0), 0.0, 0.0]);
    cast(&mut scenario, D20CheckOutcome::Failure);
    scenario
        .probe("foe")
        .d20_force_outcome(INVESTIGATION, D20CheckOutcome::Failure);
    scenario.probe("caster").end_turn();
    for _ in 0..5 {
        scenario.update(1.0);
    }
    assert_eq!(studies(&scenario), 1);
    scenario.probe("foe").assert_effect(PHANTASM);
}

#[test]
fn a_phantasm_out_of_reach_gives_no_cause_to_study() {
    let mut scenario = fight(FIGHTER);
    cast(&mut scenario, D20CheckOutcome::Failure);
    scenario.probe("caster").end_turn();
    let foe = scenario.entity("foe");
    let wants =
        |scenario: &Scenario| systems::phantasm::studies(&scenario.engine_state, foe).is_some();
    assert!(wants(&scenario));
    scenario.probe("foe").teleport([metres(45.0), 0.0, 0.0]);
    assert!(!wants(&scenario));
    scenario.probe("foe").teleport([metres(30.0), 0.0, 0.0]);
    scenario
        .probe("foe")
        .d20_force_outcome(INVESTIGATION, D20CheckOutcome::Failure)
        .act(STUDY)
        .perform();
    // Its action is spent
    assert!(!wants(&scenario));
}

#[test]
fn its_place_outlives_a_save() {
    let mut scenario = fight(FIGHTER);
    cast(&mut scenario, D20CheckOutcome::Failure);
    let place = |scenario: &Scenario| {
        let world = &scenario.engine_state.world;
        systems::effects::effects(world, scenario.entity("foe"))
            .values()
            .find_map(|instance| instance.place)
    };
    let made = place(&scenario);
    assert!(made.is_some());
    scenario.save().unwrap();
    scenario.load(true).unwrap();
    assert_eq!(place(&scenario), made);
}
