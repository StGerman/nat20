//! The Unconscious and Deafened conditions, with Sleep and Blindness/Deafness
//! (ENG-79). One test per clause of the new trades design's §5 rows U1, U2 and
//! D1.
//!
//! SRD 5.2.1, Conditions > Unconscious: "Inert. You have the Incapacitated and
//! Prone conditions, and you drop whatever you're holding. When this condition
//! ends, you remain Prone. Speed 0. Your Speed is 0 and can't increase. Attacks
//! Affected. Attack rolls against you have Advantage. Fail Str. and Dex. Saves.
//! You automatically fail Strength and Dexterity saving throws. Automatic
//! Critical Hits. Any attack roll that hits you is a Critical Hit if the attacker
//! is within 5 feet of you."

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        activity::Activity,
        d20::{D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageType},
        health::life_state::LifeState,
        id::SpeciesId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        saving_throw::{SavingThrowKind, SavingThrowSet},
        spells::spellbook::{GrantedSpellSource, SpellSource},
        time::TimeMode,
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::Scenario,
};
use uom::si::length::foot;

const UNCONSCIOUS: &str = "effect.condition.unconscious";
const INCAPACITATED: &str = "effect.condition.incapacitated";
const PRONE: &str = "effect.condition.prone";
const DEAFENED: &str = "effect.condition.deafened";
const BLINDED: &str = "effect.condition.blinded";
const ASLEEP: &str = "effect.spell.asleep";
const SLEEP: &str = "effect.spell.sleep";
const SLEEP_UNCONSCIOUS: &str = "effect.spell.sleep_unconscious";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

fn save(ability: Ability) -> D20CheckKind {
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(ability))
}

/// A Fighter at the origin with a goblin beside it.
fn yard() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(1)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// The yard, with the Fighter dropped to 0 Hit Points.
fn fighter_down() -> Scenario {
    let mut scenario = yard();
    let hp = scenario.probe("fighter").hp();
    scenario
        .probe("fighter")
        .damage(hp, DamageType::Bludgeoning);
    scenario
}

fn life_state(scenario: &Scenario, handle: &str) -> LifeState {
    *scenario
        .engine_state
        .world
        .get::<&LifeState>(scenario.entity(handle))
        .unwrap()
}

fn death_save_failures(scenario: &Scenario, handle: &str) -> u8 {
    match life_state(scenario, handle) {
        LifeState::Unconscious(saves) => saves.failures(),
        other => panic!("expected {handle} making Death Saving Throws, got {other:?}"),
    }
}

fn grant(scenario: &mut Scenario, handle: &str, spell: &str, level: u8) {
    let entity = scenario.entity(handle);
    systems::spells::add_spell(
        &mut scenario.engine_state,
        entity,
        &spell.parse().unwrap(),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species(
                "nat20_core::species.human".parse::<SpeciesId>().unwrap(),
            ),
            level,
        },
    )
    .unwrap();
}

// --- U1: Unconscious ---

#[test]
fn a_creature_at_0_hit_points_is_unconscious_incapacitated_and_prone() {
    // "If you drop to 0 Hit Points and don't die outright, you have the
    // Unconscious condition"; "You have the Incapacitated and Prone conditions"
    let mut scenario = fighter_down();
    scenario
        .probe("fighter")
        .assert_effect(UNCONSCIOUS)
        .assert_effect(INCAPACITATED)
        .assert_effect(PRONE);
    assert_eq!(
        scenario.probe("fighter").movement_speed().get::<foot>(),
        0.0
    );
}

#[test]
fn attack_rolls_against_an_unconscious_creature_have_advantage() {
    let mut scenario = fighter_down();
    let preview = scenario.probe("goblin").preview_attack_roll(
        "fighter",
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
    );
    assert_eq!(preview.advantage_tracker().roll_mode(), RollMode::Advantage);
}

#[test]
fn an_unconscious_creature_fails_strength_and_dexterity_saves() {
    let mut scenario = fighter_down();
    scenario
        .probe("fighter")
        .component(|saves: &SavingThrowSet| {
            for ability in [Ability::Strength, Ability::Dexterity] {
                let check = saves.get(&SavingThrowKind::Ability(ability));
                assert_eq!(
                    check.forced_outcome().map(|(_, outcome)| *outcome),
                    Some(D20CheckOutcome::Failure),
                    "{ability:?}"
                );
            }
            let check = saves.get(&SavingThrowKind::Ability(Ability::Wisdom));
            assert_eq!(check.forced_outcome(), None);
        });
}

#[test]
fn a_hit_from_within_5_feet_is_a_critical_hit() {
    // Damage at 0 Hit Points is a failed Death Saving Throw, two on a Critical Hit
    let mut scenario = fighter_down();
    scenario
        .probe("goblin")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success);
    scenario
        .probe("goblin")
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    assert_eq!(death_save_failures(&scenario, "fighter"), 2);
}

#[test]
fn a_miss_against_an_unconscious_creature_still_misses() {
    // "Any attack roll that HITS you is a Critical Hit": it doesn't make one hit
    let mut scenario = fighter_down();
    scenario
        .probe("goblin")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure);
    scenario
        .probe("goblin")
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    assert_eq!(death_save_failures(&scenario, "fighter"), 0);
}

#[test]
fn a_stable_creature_is_still_unconscious() {
    // "A Stable creature ... still has the Unconscious condition"
    let mut scenario = fighter_down();
    let fighter = scenario.entity("fighter");
    systems::health::stabilize(&mut scenario.engine_state.world, fighter);
    systems::unconscious::settle(&mut scenario.engine_state);
    scenario.probe("fighter").assert_effect(UNCONSCIOUS);
}

#[test]
fn healed_it_wakes_and_stays_prone() {
    // "When this condition ends, you remain Prone"
    let mut scenario = fighter_down();
    let fighter = scenario.entity("fighter");
    systems::health::heal(&mut scenario.engine_state.world, fighter, 5);
    // Whatever path healed it, the next event settles the condition
    scenario.probe("goblin").end_turn();
    scenario
        .probe("fighter")
        .assert_no_effect(UNCONSCIOUS)
        .assert_no_effect(INCAPACITATED)
        .assert_effect(PRONE);
}

#[test]
fn a_dead_creature_is_not_unconscious() {
    // Three failed Death Saving Throws, as damage at 0 Hit Points gives them
    let mut scenario = fighter_down();
    for _ in 0..3 {
        scenario.probe("fighter").damage(1, DamageType::Bludgeoning);
    }
    assert_eq!(life_state(&scenario, "fighter"), LifeState::Dead);
    scenario.probe("fighter").assert_no_effect(UNCONSCIOUS);
}

#[test]
fn paralyzed_makes_a_hit_from_within_5_feet_critical_but_not_a_miss_a_hit() {
    // Paralyzed has the same clause; it used to make every such attack hit
    let mut scenario = yard();
    scenario
        .probe("fighter")
        .apply_effect("effect.condition.paralyzed");
    scenario
        .probe("goblin")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure);
    let hp = scenario.probe("fighter").hp();
    scenario
        .probe("goblin")
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    assert_eq!(scenario.probe("fighter").hp(), hp);
}

// --- U2: Sleep ---

/// A Wizard at the origin, a goblin 30 feet east of it and a second goblin
/// beside the first, both in Sleep's sphere around the first.
fn sleep_field() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(3)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([9.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    grant(&mut scenario, "wizard", "nat20_core::spell.sleep", 1);
    scenario
}

fn cast_sleep(scenario: &mut Scenario, at: [f32; 3]) {
    scenario
        .probe("wizard")
        .act("action.sleep")
        .context_spell_level(1)
        .target_point(at)
        .perform();
}

/// The goblin, put to sleep: it failed its first save.
fn drowsy_goblin() -> Scenario {
    let mut scenario = sleep_field();
    scenario
        .probe("goblin")
        .d20_force_outcome(save(Ability::Wisdom), D20CheckOutcome::Failure);
    cast_sleep(&mut scenario, [8.5, 0.0, 0.0]);
    scenario
}

#[test]
fn a_failed_save_against_sleep_is_incapacitated() {
    let mut scenario = drowsy_goblin();
    scenario
        .probe("goblin")
        .assert_effect(SLEEP)
        .assert_effect(INCAPACITATED)
        .assert_effect(ASLEEP)
        .assert_no_effect(UNCONSCIOUS);
    scenario.probe("wizard").assert_concentration(SLEEP);
}

#[test]
fn a_second_failure_is_unconscious_for_the_spell() {
    let mut scenario = drowsy_goblin();
    // The repeat save at the end of its next turn fails too
    scenario.probe("goblin").end_turn();
    scenario
        .probe("goblin")
        .assert_no_effect(SLEEP)
        .assert_effect(SLEEP_UNCONSCIOUS)
        .assert_effect(UNCONSCIOUS)
        .assert_effect(PRONE)
        .assert_effect(ASLEEP);
    // ...for what is left of the spell's minute, under the same concentration
    scenario
        .probe("wizard")
        .assert_concentration(SLEEP_UNCONSCIOUS);
    assert_eq!(
        scenario
            .probe("goblin")
            .effect_remaining_turns(SLEEP_UNCONSCIOUS),
        Some(9)
    );
}

#[test]
fn a_success_on_the_repeat_ends_the_spell_on_it() {
    let mut scenario = drowsy_goblin();
    scenario
        .probe("goblin")
        .d20_force_outcome(save(Ability::Wisdom), D20CheckOutcome::Success);
    scenario.probe("goblin").end_turn();
    scenario
        .probe("goblin")
        .assert_no_effect(SLEEP)
        .assert_no_effect(SLEEP_UNCONSCIOUS)
        .assert_no_effect(INCAPACITATED);
}

#[test]
fn damage_wakes_a_sleeper_who_stays_prone() {
    let mut scenario = drowsy_goblin();
    scenario.probe("goblin").end_turn();
    scenario.probe("goblin").damage(1, DamageType::Piercing);
    scenario
        .probe("goblin")
        .assert_no_effect(SLEEP_UNCONSCIOUS)
        .assert_no_effect(UNCONSCIOUS)
        .assert_no_effect(ASLEEP)
        .assert_effect(PRONE);
    scenario.probe("wizard").assert_no_concentration();
}

#[test]
fn a_creature_within_5_feet_can_shake_a_sleeper_awake() {
    let mut scenario = drowsy_goblin();
    scenario.probe("goblin").end_turn();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(1)
        .position([10.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("fighter")
        .act("action.shake_awake")
        .target_entity("goblin")
        .perform();
    scenario
        .probe("goblin")
        .assert_no_effect(SLEEP_UNCONSCIOUS)
        .assert_no_effect(UNCONSCIOUS)
        .assert_effect(PRONE);
}

#[test]
fn only_a_sleeper_can_be_shaken_awake() {
    let mut scenario = yard();
    scenario
        .probe("fighter")
        .act("action.shake_awake")
        .target_entity("goblin")
        .assert_perform_fails();
}

#[test]
fn sleep_leaves_the_casters_friends_alone() {
    let mut scenario = sleep_field();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(1)
        .position([9.5, 0.0, 0.5], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("goblin")
        .d20_force_outcome(save(Ability::Wisdom), D20CheckOutcome::Failure);
    scenario
        .probe("fighter")
        .d20_force_outcome(save(Ability::Wisdom), D20CheckOutcome::Failure);
    cast_sleep(&mut scenario, [8.5, 0.0, 0.0]);
    scenario.probe("goblin").assert_effect(SLEEP);
    scenario.probe("fighter").assert_no_effect(SLEEP);
}

/// The outcome of every Wisdom save `handle` made and what forced it, if anything
fn wisdom_saves(scenario: &Scenario, handle: &str) -> Vec<Option<D20CheckOutcome>> {
    let entity = scenario.entity(handle);
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::D20CheckResolved { actor, result, .. }
                if actor.id() == entity && result.check.kind() == &save(Ability::Wisdom) =>
            {
                Some(result.check.forced_outcome().map(|(_, outcome)| *outcome))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn an_elf_succeeds_on_a_save_against_sleep_without_a_roll() {
    // "Creatures that don't sleep, such as elves ... automatically succeed"
    let mut scenario = sleep_field();
    scenario
        .spawn_monster("elf", "monster.goblin_warrior")
        .position([9.0, 0.0, 1.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    // An Elf's Trance, on a goblin, so that nothing else tells it apart
    scenario.probe("elf").apply_effect("effect.elf.trance");
    cast_sleep(&mut scenario, [8.5, 0.0, 0.5]);
    scenario.probe("elf").assert_no_effect(SLEEP);
    assert_eq!(
        wisdom_saves(&scenario, "elf"),
        vec![Some(D20CheckOutcome::Success)]
    );
}

#[test]
fn a_creature_immune_to_exhaustion_succeeds_on_a_save_against_sleep() {
    // "... or that have Immunity to the Exhaustion condition automatically succeed"
    let mut scenario = sleep_field();
    scenario
        .spawn_monster("zombie", "monster.zombie")
        .position([9.0, 0.0, 1.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    cast_sleep(&mut scenario, [8.5, 0.0, 0.5]);
    scenario.probe("zombie").assert_no_effect(SLEEP);
    assert_eq!(
        wisdom_saves(&scenario, "zombie"),
        vec![Some(D20CheckOutcome::Success)]
    );
}

// --- D1: Deafened, with Blindness/Deafness and Lesser Restoration ---

/// A level 3 Cleric at the origin with a goblin 30 feet east of it.
fn chapel() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .level(3)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([9.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    grant(
        &mut scenario,
        "cleric",
        "nat20_core::spell.blindness_deafness",
        2,
    );
    scenario
}

fn blind_or_deafen(scenario: &mut Scenario, variant: &str, outcome: D20CheckOutcome) {
    scenario
        .probe("goblin")
        .d20_force_outcome(save(Ability::Constitution), outcome);
    scenario
        .probe("cleric")
        .act("action.blindness_deafness")
        .variant(format!("variant.blindness_deafness.{variant}").as_str())
        .context_spell_level(2)
        .target_entity("goblin")
        .perform();
}

#[test]
fn blindness_deafness_blinds_or_deafens_on_a_failed_save() {
    let mut scenario = chapel();
    blind_or_deafen(&mut scenario, "deafened", D20CheckOutcome::Failure);
    scenario
        .probe("goblin")
        .assert_effect(DEAFENED)
        .assert_no_effect(BLINDED);

    let mut scenario = chapel();
    blind_or_deafen(&mut scenario, "blinded", D20CheckOutcome::Failure);
    scenario.probe("goblin").assert_effect(BLINDED);
}

#[test]
fn blindness_deafness_does_nothing_on_a_successful_save() {
    let mut scenario = chapel();
    blind_or_deafen(&mut scenario, "deafened", D20CheckOutcome::Success);
    scenario.probe("goblin").assert_no_effect(DEAFENED);
}

#[test]
fn the_target_repeats_the_save_at_the_end_of_each_of_its_turns() {
    let mut scenario = chapel();
    blind_or_deafen(&mut scenario, "deafened", D20CheckOutcome::Failure);
    scenario.probe("goblin").end_turn();
    scenario.probe("goblin").assert_effect(DEAFENED);
    scenario
        .probe("goblin")
        .d20_force_outcome(save(Ability::Constitution), D20CheckOutcome::Success);
    scenario.probe("goblin").end_turn();
    scenario.probe("goblin").assert_no_effect(DEAFENED);
}

#[test]
fn lesser_restoration_ends_deafened_and_blinded() {
    for variant in ["deafened", "blinded"] {
        let mut scenario = chapel();
        blind_or_deafen(&mut scenario, variant, D20CheckOutcome::Failure);
        let condition = format!("effect.condition.{variant}");
        scenario.probe("goblin").assert_effect(condition.as_str());
        scenario
            .probe("cleric")
            .act("action.lesser_restoration")
            .variant(format!("variant.lesser_restoration.{variant}").as_str())
            .context_spell_level(2)
            .target_entity("goblin")
            .perform();
        scenario
            .probe("goblin")
            .assert_no_effect(condition.as_str());
    }
}

#[test]
fn deafened_is_a_condition_immunity_can_name() {
    let mut scenario = yard();
    let goblin = scenario.entity("goblin");
    scenario
        .engine_state
        .world
        .insert_one(
            goblin,
            nat20_core::components::effects::condition_immunity::ConditionImmunities(vec![
                "deafened".to_string(),
            ]),
        )
        .unwrap();
    scenario.probe("goblin").apply_effect(DEAFENED);
    scenario.probe("goblin").assert_no_effect(DEAFENED);
}

// --- A turn without an action (ENG-95) ---

/// The Fighter's turn comes round with `condition` on them. Whether they have one, and the fight.
fn turn_with(condition: &str) -> (bool, Scenario) {
    let mut scenario = yard();
    scenario
        .encounter()
        .initiative_order(vec!["goblin", "fighter"])
        .build();
    scenario.probe("fighter").apply_effect(condition);
    scenario.probe("goblin").end_turn();
    let fighter = scenario.entity("fighter");
    let encounter = scenario.engine_state.encounter_for_entity(fighter);
    let has_turn = encounter.expect("the fight goes on").current_entity() == fighter;
    (has_turn, scenario)
}

/// SRD 5.2.1, Incapacitated: "You can't take any action, Bonus Action, or Reaction." It says
/// nothing of the Speed, and neither does Stunned.
#[test]
fn a_creature_that_cannot_act_may_still_walk() {
    for condition in ["effect.condition.stunned", INCAPACITATED] {
        let (has_turn, mut scenario) = turn_with(condition);
        assert!(has_turn, "{condition}");
        let from = scenario.probe("fighter").position();
        let goal = [from.x - 3.0, 0.0, from.z];
        let fighter = scenario.entity("fighter");
        // The goblin beside them strikes as they leave, and that is no trouble here
        scenario
            .engine_state
            .submit_activity(Activity::Move {
                entity: fighter,
                goal: goal.into(),
            })
            .expect("a walk");
        assert!(
            systems::resources::can_act(&scenario.engine_state.world, fighter).is_err(),
            "{condition}"
        );
    }
}

#[test]
fn a_creature_that_can_neither_act_nor_walk_has_its_turn_skipped() {
    for condition in [
        "effect.condition.paralyzed",
        "effect.condition.petrified",
        UNCONSCIOUS,
    ] {
        let (has_turn, _) = turn_with(condition);
        assert!(!has_turn, "{condition}");
    }
}

/// What spends neither the action nor the Bonus Action is an action all the same: Action Surge is
/// not there for a Stunned Fighter to waste.
#[test]
fn an_incapacitated_creature_has_no_free_action_either() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(2)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let offered = |scenario: &Scenario| {
        let fighter = scenario.entity("fighter");
        systems::actions::available_actions(&scenario.engine_state, fighter)
            .keys()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    let surge = "nat20_core::action.fighter.action_surge".to_string();
    assert!(offered(&scenario).contains(&surge));
    scenario
        .probe("fighter")
        .apply_effect("effect.condition.stunned");
    assert_eq!(offered(&scenario), Vec::<String>::new());
}
