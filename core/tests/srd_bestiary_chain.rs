//! The Chain's flying forms (MON-32): Imp (CR 1), Pseudodragon (CR 1/4), Sphinx of Wonder (CR 1)
//! and Sprite (CR 1/4). `stat_blocks_match_the_srd` already compares their numbers; this file
//! compares each attack with the seed (B5), and tests each action or trait that lays a condition
//! or uses a rule (B6).

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionContext,
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::{KeyedModifiable, ModifierMap, ModifierSource},
        resource::RechargeRule,
        saving_throw::{SavingThrowKind, SavingThrowSet},
        time::TimeMode,
    },
    systems,
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;
use uom::si::length::foot;

/// Block id -> seed row.
const BLOCKS: &[(&str, &str)] = &[
    ("imp", "imp"),
    ("pseudodragon", "pseudodragon"),
    ("sphinx_of_wonder", "sphinx-of-wonder"),
    ("sprite", "sprite"),
];

const ASLEEP: &str = "effect.spell.asleep";
const CHARMED: &str = "effect.condition.charmed";
const INVISIBLE: &str = "effect.condition.invisible";
const POISONED: &str = "effect.condition.poisoned";
const UNCONSCIOUS: &str = "effect.condition.unconscious";
const CON_SAVE: SavingThrowKind = SavingThrowKind::Ability(Ability::Constitution);

#[test]
fn the_chains_forms_attacks_match_the_srd() {
    common::attacks_match_the_srd(BLOCKS);
}

/// A level 5 Fighter at the origin, `monster` beside it, and a friend of the monster's
fn fighter_and(monster: &str) -> Scenario {
    let mut scenario = Scenario::new();
    for (handle, block, x) in [
        ("monster", monster, 1.0),
        ("friend", "monster.goblin_warrior", 4.0),
    ] {
        scenario
            .spawn_monster(handle, block)
            .position([x, 0.0, 0.0], true)
            .faction("faction.goblins")
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// The monster has its Action again
fn rest_a_moment(scenario: &mut Scenario) {
    let monster = scenario.entity("monster");
    systems::resources::recharge(
        &mut scenario.engine_state.world,
        monster,
        &RechargeRule::Turn,
    );
}

// -- The Pseudodragon's Sting --

/// The Sting at a fighter whose Constitution save is changed by `modifier` and fails
fn sting(modifier: i32) -> Scenario {
    let mut scenario = fighter_and("monster.pseudodragon");
    let fighter = scenario.entity("fighter");
    systems::helpers::get_component_mut::<SavingThrowSet>(
        &mut scenario.engine_state.world,
        fighter,
    )
    .add_modifier(
        &CON_SAVE,
        ModifierSource::Custom("test".to_string()),
        modifier,
    );
    scenario.probe("fighter").d20_force_outcome(
        D20CheckKind::SavingThrow(CON_SAVE),
        D20CheckOutcome::Failure,
    );
    scenario
        .probe("monster")
        .act("action.monster.pseudodragon_sting")
        .target_entity("fighter")
        .perform();
    scenario
}

#[test]
fn a_sting_poisons_and_a_bad_failure_puts_to_sleep() {
    let mut scenario = sting(30);
    scenario
        .probe("fighter")
        .assert_effect(POISONED)
        .assert_no_effect(UNCONSCIOUS);
    let mut scenario = sting(-30);
    scenario
        .probe("fighter")
        .assert_effect(POISONED)
        .assert_effect(UNCONSCIOUS);
}

/// "which ends early if the target takes damage or a creature within 5 feet of it takes an action
/// to wake it": the poison stays
#[rstest]
#[case::damage(false)]
#[case::shaken(true)]
fn what_wakes_the_stung_leaves_the_poison(#[case] shaken: bool) {
    let mut scenario = sting(-30);
    if shaken {
        rest_a_moment(&mut scenario);
        scenario
            .probe("monster")
            .act("action.shake_awake")
            .target_entity("fighter")
            .perform();
    } else {
        scenario.probe("fighter").damage(1, DamageType::Slashing);
    }
    scenario
        .probe("fighter")
        .assert_no_effect(UNCONSCIOUS)
        .assert_effect(POISONED);
}

/// "While Poisoned": what ends the poison ends the sleep
#[test]
fn the_sleep_goes_with_the_poison() {
    let mut scenario = sting(-30);
    let fighter = scenario.entity("fighter");
    systems::effects::end_condition(&mut scenario.engine_state, fighter, &POISONED.into());
    scenario
        .probe("fighter")
        .assert_no_effect(POISONED)
        .assert_no_effect(UNCONSCIOUS)
        .assert_no_effect(ASLEEP);
}

// -- The Imp's Shape-Shift and Invisibility --

fn feet(scenario: &Scenario, handle: &str) -> f32 {
    let entity = scenario.entity(handle);
    systems::movement::speed(&scenario.engine_state, entity)
        .total_speed()
        .get::<foot>()
        .round()
}

#[rstest]
#[case::rat("rat", 20.0)]
#[case::raven("raven", 60.0)]
#[case::spider("spider", 20.0)]
fn the_imp_moves_as_the_form_it_takes(#[case] form: &str, #[case] speed: f32) {
    let mut scenario = fighter_and("monster.imp");
    assert_eq!(feet(&scenario, "monster"), 40.0);
    let action = format!("action.monster.imp_{form}_form");
    scenario.probe("monster").act(action.as_str()).perform();
    assert_eq!(feet(&scenario, "monster"), speed);
    rest_a_moment(&mut scenario);
    scenario
        .probe("monster")
        .act("action.monster.imp_true_form")
        .perform();
    assert_eq!(feet(&scenario, "monster"), 40.0);
}

#[rstest]
#[case::imp("monster.imp")]
#[case::sprite("monster.sprite")]
#[case::quasit("monster.quasit")]
fn it_turns_invisible_itself(#[case] monster: &str) {
    let mut scenario = fighter_and(monster);
    scenario
        .probe("monster")
        .act("action.invisibility")
        .perform();
    scenario.probe("monster").assert_effect(INVISIBLE);
}

// -- The Sprite's bow --

#[test]
fn the_enchanting_bow_charms_whom_it_hits() {
    let mut scenario = fighter_and("monster.sprite");
    let kind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Ranged));
    scenario
        .probe("monster")
        .d20_force_outcome(kind, D20CheckOutcome::Success)
        .act("action.ranged_attack")
        .context_filter(|context, _| {
            context == &ActionContext::ranged_weapon(EquipmentSlot::RangedMainHand)
        })
        .target_entity("fighter")
        .perform();
    scenario.probe("fighter").assert_effect(CHARMED);
}

#[test]
fn the_sprite_reads_a_heart() {
    let mut scenario = fighter_and("monster.sprite");
    let save = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Charisma));
    scenario
        .probe("fighter")
        .d20_force_outcome(save, D20CheckOutcome::Failure);
    scenario
        .probe("monster")
        .act("action.monster.sprite_heart_sight")
        .target_entity("fighter")
        .perform();
    scenario
        .probe("fighter")
        .assert_effect("effect.monster.sprite_heart_sight");
}

// -- The Sphinx's Burst of Ingenuity --

#[test]
fn the_sphinx_adds_2_to_a_friends_failed_roll() {
    let mut scenario = fighter_and("monster.sphinx_of_wonder");
    let dc = D20CheckDC::SavingThrow {
        saving_throw: CON_SAVE,
        dc: ModifierMap::from(ModifierSource::Custom("test".to_string()), 30).evaluate(),
    };
    const USES: &str = "resource.monster.burst_of_ingenuity";
    scenario
        .probe("monster")
        .assert_resource(USES, Operator::Equal(2));
    scenario.probe("friend").d20_check(&dc);
    scenario
        .probe("monster")
        .react()
        .option_id("action.monster.burst_of_ingenuity")
        .perform();
    scenario
        .probe("monster")
        .assert_resource(USES, Operator::Equal(1))
        .assert_resource("resource.reaction", Operator::Equal(0));
}
