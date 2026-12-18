//! The SRD bestiary's CR 3 blocks (MON-20): Ankylosaurus, Knight, Owlbear and
//! Warrior Veteran, and the Bugbear Stalker (ENG-68 parts 3 and 4), whose
//! thrown Javelin and Advantage against a creature it grapples have their rule
//! tests in `thrown_and_grapple_advantage.rs`, and the Wight (ENG-68 part 5),
//! whose Multiattack may swap an attack for Life Drain, tested in
//! `multiattack_actions.rs`, and the Minotaur of Baphomet (ENG-68 part 6),
//! whose Gore (Recharge 5-6) is tested in `recharge_attacks_and_line.rs`, and
//! the Mummy and the Bearded Devil (ENG-68 parts 9 to 11), whose curse, glare,
//! poison and infernal wound are tested in `curse_and_wound.rs`, and the Vampire
//! Familiar (ENG-68 part 13), whose Umbral Dagger is tested in
//! `death_and_poison.rs`, and the Doppelganger (ENG-68 part 20), whose Slam,
//! Unsettling Visage and Shape-Shift are tested in `aura_and_shape_shift.rs`.
//! The Basilisk is in `srd_bestiary_last_four.rs`. `stat_blocks_match_the_srd`
//! already compares their numbers; this file compares each attack's bonus,
//! damage dice and damage type, as the engine derives them from the block, with
//! the seed's `attacks` (B5), and tests each trait or action that lays a
//! condition or uses a rule (B6).

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        actions::targeting::{TargetInstance, TargetingError},
        activity::ActivityError,
        resource::{ResourceAmount, ResourceAmountMap},
    },
    engine::action_prompt::{ActionData, ActionDecisionKind, ActionError},
    systems::actions::ActionUsabilityError,
};

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionContext,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::AttackSource,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        saving_throw::SavingThrowKind,
        species::CreatureSize,
        time::TimeMode,
    },
    systems,
    test_utils::{fixtures, scenario::Scenario},
};

/// Block id -> seed row.
const CR_3: &[(&str, &str)] = &[
    ("ankylosaurus", "ankylosaurus"),
    ("bearded_devil", "bearded-devil"),
    ("bugbear_stalker", "bugbear-stalker"),
    ("doppelganger", "doppelganger"),
    ("knight", "knight"),
    ("minotaur_of_baphomet", "minotaur-of-baphomet"),
    ("mummy", "mummy"),
    ("owlbear", "owlbear"),
    ("vampire_familiar", "vampire-familiar"),
    ("warrior_veteran", "warrior-veteran"),
    ("wight", "wight"),
];

const PRONE: &str = "effect.condition.prone";
const GRAPPLED: &str = "effect.condition.grappled";
const QUICK_GRAPPLE: &str = "action.monster.bugbear_stalker_quick_grapple";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

#[test]
fn cr_3_attacks_match_the_srd() {
    common::attacks_match_the_srd(CR_3);
}

/// Whether `actor` is refused `action` on `target` as out of range, when
/// submitted outright (no walk into range first).
fn out_of_range(
    scenario: &mut Scenario,
    actor: &str,
    action: &str,
    context: ActionContext,
    cost: &str,
    target: &str,
) -> bool {
    let action = ActionData::new(
        scenario.entity_identifier(actor),
        action.into(),
        context,
        ResourceAmountMap::from_iter(vec![(cost.into(), ResourceAmount::Flat(1))]),
        vec![TargetInstance::entity(scenario.entity_identifier(target))],
    );
    matches!(
        scenario.submit_action_decision(ActionDecisionKind::Action { action }),
        Err(ActivityError::ActionError(ActionError::Usability(
            ActionUsabilityError::TargetingError(TargetingError::OutOfRange { .. })
        )))
    )
}

/// A level 5 fighter at the origin and `monster` beside it.
fn fighter_and(monster: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", monster)
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// A melee attack by the attacker on the fighter, the roll forced.
fn melee(scenario: &mut Scenario, outcome: D20CheckOutcome) {
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, outcome)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
}

#[test]
fn the_ankylosaurus_and_the_owlbear_make_two_attacks() {
    // SRD 5.2.1, Ankylosaurus: "The ankylosaurus makes two Tail attacks."
    // Owlbear: "The owlbear makes two Rend attacks."
    for monster in ["monster.ankylosaurus", "monster.owlbear"] {
        let mut scenario = fighter_and(monster);
        melee(&mut scenario, D20CheckOutcome::Failure);
        assert_eq!(
            scenario.probe("attacker").resource("resource.action"),
            0,
            "{monster}"
        );
        melee(&mut scenario, D20CheckOutcome::Failure);
        scenario
            .event_filter()
            .actor("attacker")
            .action_performed("action.melee_attack")
            .assert_event_count(2);
        scenario
            .probe("attacker")
            .assert_action_unavailable("action.melee_attack");
    }
}

#[test]
fn the_knight_and_the_warrior_veteran_attack_twice_with_either_weapon() {
    // SRD 5.2.1, Knight: "The knight makes two attacks, using Greatsword or
    // Heavy Crossbow in any combination." Warrior Veteran: "The warrior makes
    // two Greatsword or Heavy Crossbow attacks."
    for monster in ["monster.knight", "monster.warrior_veteran"] {
        let mut scenario = fighter_and(monster);
        melee(&mut scenario, D20CheckOutcome::Failure);
        assert_eq!(
            scenario.probe("attacker").resource("resource.action"),
            0,
            "{monster}"
        );
        assert_eq!(
            scenario.probe("attacker").resource("resource.extra_attack"),
            1,
            "{monster}"
        );
        scenario
            .probe("attacker")
            .assert_action_available("action.ranged_attack");
    }
}

/// The ankylosaurus next to a fighter of `size`, both as big as the larger of
/// `size` and Huge: core measures reach between body centres.
fn sized_fighter_and_ankylosaurus(size: CreatureSize) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", "monster.ankylosaurus")
        .position([2.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let fighter = scenario.entity("fighter");
    let attacker = scenario.entity("attacker");
    let attacker_size = size.clone().max(CreatureSize::Huge);
    systems::helpers::set_component(&mut scenario.engine_state.world, fighter, size);
    systems::helpers::set_component(&mut scenario.engine_state.world, attacker, attacker_size);
    scenario
}

#[test]
fn the_ankylosaurus_s_tail_knocks_a_huge_creature_prone() {
    // SRD 5.2.1, Ankylosaurus, Tail: "If the target is a Huge or smaller
    // creature, it has the Prone condition." No saving throw.
    let mut scenario = sized_fighter_and_ankylosaurus(CreatureSize::Huge);
    melee(&mut scenario, D20CheckOutcome::Success);
    scenario.probe("fighter").assert_effect(PRONE);

    let mut scenario = sized_fighter_and_ankylosaurus(CreatureSize::Gargantuan);
    let hp = scenario.probe("fighter").hp();
    melee(&mut scenario, D20CheckOutcome::Success);
    // The attack hit; only the size kept the target standing
    assert!(scenario.probe("fighter").hp() < hp);
    scenario.probe("fighter").assert_no_effect(PRONE);

    let mut scenario = sized_fighter_and_ankylosaurus(CreatureSize::Medium);
    melee(&mut scenario, D20CheckOutcome::Failure);
    scenario.probe("fighter").assert_no_effect(PRONE);
}

#[test]
fn the_knight_refuses_the_frightened_condition() {
    let mut scenario = fighter_and("monster.knight");
    scenario
        .probe("attacker")
        .apply_effect("effect.condition.frightened")
        .assert_no_effect("effect.condition.frightened");
}

#[test]
fn the_cr_3_blocks_see_in_the_dark_as_far_as_the_srd_says() {
    for (block, feet) in [
        ("ankylosaurus", 0),
        ("bugbear_stalker", 60),
        ("knight", 0),
        ("owlbear", 60),
        ("warrior_veteran", 0),
    ] {
        let mut engine_state = fixtures::engine::engine_state();
        let entity = common::spawn(&mut engine_state, block);
        assert_eq!(
            systems::vision::darkvision_feet(&engine_state, entity),
            feet,
            "{block}"
        );
    }
}

#[test]
fn the_bugbear_stalker_makes_two_javelin_or_morningstar_attacks() {
    // SRD 5.2.1, Bugbear Stalker, Multiattack: "The bugbear makes two Javelin
    // or Morningstar attacks." The Javelin is in the main hand and the
    // Morningstar in the off hand.
    let mut scenario = fighter_and("monster.bugbear_stalker");
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure)
        .act("action.melee_attack")
        .context_filter(|context, _| {
            context.attack.as_ref().and_then(|attack| attack.slot)
                == Some(EquipmentSlot::MeleeOffHand)
        })
        .target_entity("fighter")
        .perform();
    assert_eq!(scenario.probe("attacker").resource("resource.action"), 0);
    assert_eq!(
        scenario.probe("attacker").resource("resource.extra_attack"),
        1
    );
    // The second may be a thrown Javelin
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure)
        .act("action.thrown_attack")
        .target_entity("fighter")
        .perform();
    assert_eq!(
        scenario.probe("attacker").resource("resource.extra_attack"),
        0
    );
    for action in ["action.melee_attack", "action.thrown_attack"] {
        scenario.probe("attacker").assert_action_unavailable(action);
    }
}

#[test]
fn the_bugbear_stalker_s_quick_grapple_grapples_on_a_failed_dc_13_dexterity_save() {
    // SRD 5.2.1, Bugbear Stalker, Quick Grapple (Bonus Action): "Dexterity
    // Saving Throw: DC 13, one Medium or smaller creature the bugbear can see
    // within 10 feet. Failure: The target has the Grappled condition (escape
    // DC 13)."
    let mut scenario = fighter_and("monster.bugbear_stalker");
    let dexterity = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity));
    scenario
        .probe("fighter")
        .d20_force_outcome(dexterity.clone(), D20CheckOutcome::Failure);
    scenario
        .probe("attacker")
        .act(QUICK_GRAPPLE)
        .target_entity("fighter")
        .perform();
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(dexterity, 13)
        .assert_event();
    scenario.probe("fighter").assert_effect(GRAPPLED);
    // A Bonus Action: the action is still there
    assert_eq!(scenario.probe("attacker").resource("resource.action"), 1);
    assert_eq!(
        scenario.probe("attacker").resource("resource.bonus_action"),
        0
    );
}

#[test]
fn the_bugbear_stalker_s_quick_grapple_reaches_10_feet_and_no_farther() {
    // "one Medium or smaller creature the bugbear can see within 10 feet"
    // 3 m apart is within 10 feet; 6 m (about 20 feet) is not
    for (x, reaches) in [(3.0, true), (6.0, false)] {
        let mut scenario = Scenario::new();
        scenario
            .spawn_hero("fighter", "hero.fighter")
            .level(5)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
        scenario
            .spawn_monster("attacker", "monster.bugbear_stalker")
            .position([x, 0.0, 0.0], false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
        assert_eq!(
            out_of_range(
                &mut scenario,
                "attacker",
                QUICK_GRAPPLE,
                ActionContext::empty(),
                "resource.bonus_action",
                "fighter"
            ),
            !reaches,
            "{x} m"
        );
    }
}
