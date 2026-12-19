//! The SRD bestiary's CR 4 blocks (MON-21): Archelon, Elephant (ENG-68 part 2,
//! whose Trample targets only a creature that has the Prone condition), Ettin,
//! Hippopotamus and Tough Boss, and the Chuul (ENG-68 part 5, whose Multiattack
//! uses Paralyzing Tentacles; its rule tests are in `multiattack_actions.rs`).
//! `stat_blocks_match_the_srd` already compares their numbers; this file
//! compares each attack's bonus, damage dice and damage type, as the engine
//! derives them from the block, with the seed's `attacks` (B5), and tests each
//! trait or action that lays a condition or uses a rule (B6).

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionContext,
        d20::{D20CheckKind, D20CheckOutcome, RollMode},
        damage::AttackSource,
        id::EffectId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
        species::CreatureSize,
        time::TimeMode,
    },
    systems,
    test_utils::{fixtures, scenario::Scenario},
};
use parry3d::na::Vector3;
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

/// Block id -> seed row.
const CR_4: &[(&str, &str)] = &[
    ("archelon", "archelon"),
    ("chuul", "chuul"),
    ("elephant", "elephant"),
    ("ettin", "ettin"),
    ("hippopotamus", "hippopotamus"),
    ("tough_boss", "tough-boss"),
];

const PRONE: &str = "effect.condition.prone";
const TRAMPLE: &str = "action.monster.elephant_trample";
const SAPPED: &str = "effect.monster.ettin_morningstar_sapped";
const PACK_TACTICS: &str = "effect.monster.pack_tactics";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

/// The Ettin's Battleaxe is in its main hand and its Morningstar in its off
/// hand.
const BATTLEAXE: EquipmentSlot = EquipmentSlot::MeleeMainHand;
const MORNINGSTAR: EquipmentSlot = EquipmentSlot::MeleeOffHand;

#[test]
fn cr_4_attacks_match_the_srd() {
    common::attacks_match_the_srd(CR_4);
}

/// A level 5 fighter at the origin and `monster` beside it, with a second
/// `monster` at `packmate` if given.
fn fighter_and(monster: &str, packmate: Option<[f32; 3]>) -> Scenario {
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
    if let Some(position) = packmate {
        scenario
            .spawn_monster("packmate", monster)
            .position(position, false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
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

/// A hit by the attacker on the fighter with the weapon in `slot`.
fn hit_with(scenario: &mut Scenario, slot: EquipmentSlot) {
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity("fighter")
        .perform();
}

/// Like [`hit_with`], for an attack the attacker can't make.
fn hit_with_fails(scenario: &mut Scenario, slot: EquipmentSlot) {
    scenario
        .probe("attacker")
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity("fighter")
        .assert_perform_fails();
}

/// `monster` next to a fighter of `size`, both as big as the larger of `size`
/// and Huge: core measures reach between body centres.
fn sized_fighter_and(monster: &str, size: CreatureSize) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", monster)
        .position([2.0, 0.0, 0.0], true)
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
fn the_archelon_and_the_hippopotamus_make_two_bite_attacks() {
    // SRD 5.2.1, Archelon: "The archelon makes two Bite attacks."
    // Hippopotamus: "The hippopotamus makes two Bite attacks."
    for monster in ["monster.archelon", "monster.hippopotamus"] {
        let mut scenario = fighter_and(monster, None);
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
fn the_ettin_makes_one_battleaxe_and_one_morningstar_attack() {
    // SRD 5.2.1, Ettin: "The ettin makes one Battleaxe attack and one
    // Morningstar attack."
    let mut scenario = fighter_and("monster.ettin", None);
    hit_with(&mut scenario, BATTLEAXE);
    assert_eq!(scenario.probe("attacker").resource("resource.action"), 0);
    // A second Battleaxe is not in the Multiattack
    hit_with_fails(&mut scenario, BATTLEAXE);
    hit_with(&mut scenario, MORNINGSTAR);
    scenario
        .event_filter()
        .actor("attacker")
        .action_performed("action.melee_attack")
        .assert_event_count(2);
    hit_with_fails(&mut scenario, BATTLEAXE);
    hit_with_fails(&mut scenario, MORNINGSTAR);
}

#[test]
fn the_ettin_s_battleaxe_knocks_a_large_creature_prone() {
    // SRD 5.2.1, Ettin, Battleaxe: "If the target is a Large or smaller
    // creature, it has the Prone condition." No saving throw.
    let mut scenario = sized_fighter_and("monster.ettin", CreatureSize::Large);
    hit_with(&mut scenario, BATTLEAXE);
    scenario.probe("fighter").assert_effect(PRONE);

    let mut scenario = sized_fighter_and("monster.ettin", CreatureSize::Huge);
    let hp = scenario.probe("fighter").hp();
    hit_with(&mut scenario, BATTLEAXE);
    // The attack hit; only the size kept the target standing
    assert!(scenario.probe("fighter").hp() < hp);
    scenario.probe("fighter").assert_no_effect(PRONE);

    // The Morningstar never knocks prone
    let mut scenario = sized_fighter_and("monster.ettin", CreatureSize::Medium);
    hit_with(&mut scenario, MORNINGSTAR);
    scenario.probe("fighter").assert_no_effect(PRONE);
}

/// The fighter's roll mode, and the Morningstar's part in it, on a melee
/// attack roll against the ettin.
fn fighter_attack_roll(scenario: &mut Scenario) -> (bool, RollMode) {
    let preview = scenario.probe("fighter").preview_attack_roll(
        "attacker",
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
    );
    let tracker = preview.advantage_tracker();
    (
        tracker
            .summary()
            .contains_key(&ModifierSource::Effect(EffectId::from(SAPPED))),
        tracker.roll_mode(),
    )
}

#[test]
fn the_ettin_s_morningstar_gives_disadvantage_on_the_next_attack_roll() {
    // SRD 5.2.1, Ettin, Morningstar: "the target has Disadvantage on the next
    // attack roll it makes before the end of its next turn."
    let mut scenario = fighter_and("monster.ettin", None);
    hit_with(&mut scenario, MORNINGSTAR);
    scenario.probe("fighter").assert_effect(SAPPED);
    assert_eq!(
        fighter_attack_roll(&mut scenario),
        (true, RollMode::Disadvantage)
    );

    // The next attack roll spends it
    scenario
        .probe("fighter")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure)
        .act("action.melee_attack")
        .target_entity("attacker")
        .perform();
    scenario.probe("fighter").assert_no_effect(SAPPED);

    // The Battleaxe and a missed Morningstar lay nothing
    let mut scenario = fighter_and("monster.ettin", None);
    hit_with(&mut scenario, BATTLEAXE);
    scenario.probe("fighter").assert_no_effect(SAPPED);
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure)
        .act("action.melee_attack")
        .context_filter(|context, _| context == &ActionContext::melee_weapon(MORNINGSTAR))
        .target_entity("fighter")
        .perform();
    scenario.probe("fighter").assert_no_effect(SAPPED);
}

#[test]
fn the_ettin_s_disadvantage_ends_with_the_target_s_next_turn() {
    let mut scenario = fighter_and("monster.ettin", None);
    hit_with(&mut scenario, MORNINGSTAR);
    scenario.probe("fighter").assert_effect(SAPPED);
    scenario.probe("fighter").end_turn();
    scenario.probe("fighter").assert_no_effect(SAPPED);
}

#[test]
fn the_ettin_refuses_the_conditions_it_is_immune_to() {
    for condition in [
        "blinded",
        "charmed",
        "deafened",
        "frightened",
        "stunned",
        "unconscious",
    ] {
        let effect = format!("effect.condition.{condition}");
        let mut scenario = fighter_and("monster.ettin", None);
        scenario
            .probe("attacker")
            .apply_effect(effect.as_str())
            .assert_no_effect(effect.as_str());
    }
}

#[test]
fn the_tough_boss_attacks_twice_with_either_weapon() {
    // SRD 5.2.1, Tough Boss: "The tough makes two attacks, using Warhammer or
    // Heavy Crossbow in any combination."
    let mut scenario = fighter_and("monster.tough_boss", None);
    melee(&mut scenario, D20CheckOutcome::Failure);
    assert_eq!(scenario.probe("attacker").resource("resource.action"), 0);
    assert_eq!(
        scenario.probe("attacker").resource("resource.extra_attack"),
        1
    );
    scenario
        .probe("attacker")
        .assert_action_available("action.ranged_attack");
}

#[test]
fn the_tough_boss_s_warhammer_pushes_a_large_target_10_feet_away() {
    // SRD 5.2.1, Tough Boss, Warhammer: "If the target is a Large or smaller
    // creature, the tough pushes the target up to 10 feet straight away from
    // itself."
    let mut scenario = sized_fighter_and("monster.tough_boss", CreatureSize::Large);
    let start = scenario.probe("fighter").position();
    let end = start - Vector3::x() * Length::new::<foot>(10.0).get::<meter>();
    hit_with(&mut scenario, EquipmentSlot::MeleeMainHand);
    scenario
        .probe("fighter")
        .assert_position(end, Length::new::<foot>(0.1));

    let mut scenario = sized_fighter_and("monster.tough_boss", CreatureSize::Huge);
    let start = scenario.probe("fighter").position();
    hit_with(&mut scenario, EquipmentSlot::MeleeMainHand);
    scenario
        .probe("fighter")
        .assert_position(start, Length::new::<foot>(0.1));
}

#[test]
fn the_tough_boss_has_advantage_beside_an_ally() {
    // SRD 5.2.1, Tough Boss, Pack Tactics: "The tough has Advantage on an
    // attack roll against a creature if at least one of the tough's allies is
    // within 5 feet of the creature and the ally doesn't have the
    // Incapacitated condition."
    for (packmate, advantage) in [
        (Some([-1.0, 0.0, 0.0]), true),
        (Some([10.0, 0.0, 0.0]), false),
        (None, false),
    ] {
        let mut scenario = fighter_and("monster.tough_boss", packmate);
        let preview = scenario.probe("attacker").preview_attack_roll(
            "fighter",
            "action.melee_attack",
            EquipmentSlot::MeleeMainHand,
        );
        let tracker = preview.advantage_tracker();
        assert_eq!(
            tracker
                .summary()
                .contains_key(&ModifierSource::Effect(EffectId::from(PACK_TACTICS))),
            advantage,
            "{packmate:?}"
        );
        if advantage {
            assert_eq!(tracker.roll_mode(), RollMode::Advantage);
        }
    }
}

#[test]
fn the_cr_4_blocks_see_in_the_dark_as_far_as_the_srd_says() {
    for (block, feet) in [
        ("archelon", 0),
        ("elephant", 0),
        ("ettin", 60),
        ("hippopotamus", 0),
        ("tough_boss", 0),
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

/// The radius of `handle`'s body, in meters.
fn radius(scenario: &Scenario, handle: &str) -> f32 {
    let shape =
        systems::geometry::get_shape(&scenario.engine_state.world, scenario.entity(handle))
            .unwrap();
    shape.shape.as_capsule().unwrap().radius
}

/// A level 5 fighter at x = 12 meters and an elephant at `x`, each on its own
/// turn clock.
fn elephant_and_fighter(x: f32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([12.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", "monster.elephant")
        .position([x, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// Where the elephant stands to reach the fighter: its body and the
/// fighter's, and half a meter (under 5 feet) between them.
fn elephant_reach_x() -> f32 {
    let probe = elephant_and_fighter(0.0);
    12.0 - (radius(&probe, "attacker") + radius(&probe, "fighter") + 0.5)
}

fn trample(scenario: &mut Scenario, save: D20CheckOutcome) {
    scenario.probe("fighter").d20_force_outcome(DEX_SAVE, save);
    scenario
        .probe("attacker")
        .act(TRAMPLE)
        .target_entity("fighter")
        .perform();
}

const DEX_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity));

#[test]
fn the_elephant_makes_two_gore_attacks_and_may_still_trample() {
    // SRD 5.2.1, Elephant: "The elephant makes two Gore attacks." Trample is a
    // Bonus Action, outside the Multiattack.
    let mut scenario = elephant_and_fighter(elephant_reach_x());
    scenario.probe("fighter").apply_effect(PRONE);
    melee(&mut scenario, D20CheckOutcome::Failure);
    assert_eq!(scenario.probe("attacker").resource("resource.action"), 0);
    melee(&mut scenario, D20CheckOutcome::Failure);
    scenario
        .event_filter()
        .actor("attacker")
        .action_performed("action.melee_attack")
        .assert_event_count(2);
    scenario
        .probe("attacker")
        .assert_action_unavailable("action.melee_attack")
        .assert_action_available(TRAMPLE);
    trample(&mut scenario, D20CheckOutcome::Failure);
    assert_eq!(
        scenario.probe("attacker").resource("resource.bonus_action"),
        0
    );
}

#[test]
fn the_elephant_s_charge_knocks_its_target_prone() {
    // SRD 5.2.1, Elephant, Gore: "If the target is a Huge or smaller creature
    // and the elephant moved 20+ feet straight toward it immediately before the
    // hit, the target has the Prone condition."
    let end = elephant_reach_x();
    for (walk, prone) in [(true, true), (false, false)] {
        let mut scenario = elephant_and_fighter(if walk { end - 8.0 } else { end });
        if walk {
            scenario.movement("attacker", [end, 0.0, 0.0]);
        }
        let before = scenario.probe("fighter").hp();
        melee(&mut scenario, D20CheckOutcome::Success);
        let lost = before - scenario.probe("fighter").hp();
        // 2d8 + 6 either way: the charge adds no damage
        assert!((8..=22).contains(&lost), "charged: {walk}, lost {lost}");
        assert_eq!(
            scenario.probe("fighter").has_effect(PRONE),
            prone,
            "charged: {walk}"
        );
    }
}

#[test]
fn the_elephant_tramples_only_a_prone_creature() {
    // SRD 5.2.1, Elephant, Trample: "Dexterity Saving Throw: DC 16, one
    // creature within 5 feet that has the Prone condition. Failure: 17 (2d10 +
    // 6) Bludgeoning damage. Success: Half damage."
    let mut scenario = elephant_and_fighter(elephant_reach_x());
    scenario
        .probe("attacker")
        .act(TRAMPLE)
        .target_entity("fighter")
        .assert_perform_fails();
    assert_eq!(
        scenario.probe("attacker").resource("resource.bonus_action"),
        1
    );

    for (save, low, high) in [
        (D20CheckOutcome::Failure, 8, 26),
        (D20CheckOutcome::Success, 4, 13),
    ] {
        let mut scenario = elephant_and_fighter(elephant_reach_x());
        scenario.probe("fighter").apply_effect(PRONE);
        let before = scenario.probe("fighter").hp();
        trample(&mut scenario, save);
        let lost = before - scenario.probe("fighter").hp();
        assert!((low..=high).contains(&lost), "{save:?}: lost {lost}");
    }
}
