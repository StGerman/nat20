//! The four lycanthropes (MON-28): Werewolf, Wererat, Wereboar and Weretiger.
//! Shape-Shift is an effect for each form, which changes the size and bars what
//! the block marks for the other forms (`bars`); the Bite lays the curse of
//! `compelled_lasts.rs` on a Humanoid that fails its save and 24 hours of
//! immunity on one that succeeds (`attack_rider.on_success`).
//! `stat_blocks_match_the_srd` already compares the blocks' numbers; this file
//! compares each attack with the seed's (B5) and tests each trait and action (B6).

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionContext,
        d20::{D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageType},
        id::EffectId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
        species::CreatureSize,
        time::TimeMode,
    },
    systems,
    test_utils::{
        players::HOST,
        scenario::{Operator, Scenario},
    },
};
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

/// One lycanthrope: its block, its beast, its size as a hybrid and as a beast,
/// and its speed in feet as a beast.
struct Lycanthrope {
    block: &'static str,
    beast: &'static str,
    hybrid_size: CreatureSize,
    beast_size: CreatureSize,
    beast_speed: f32,
}

const LYCANTHROPES: [Lycanthrope; 4] = [
    Lycanthrope {
        block: "werewolf",
        beast: "wolf",
        hybrid_size: CreatureSize::Large,
        beast_size: CreatureSize::Medium,
        beast_speed: 40.0,
    },
    Lycanthrope {
        block: "wererat",
        beast: "rat",
        hybrid_size: CreatureSize::Medium,
        beast_size: CreatureSize::Small,
        beast_speed: 30.0,
    },
    Lycanthrope {
        block: "wereboar",
        beast: "boar",
        hybrid_size: CreatureSize::Medium,
        beast_size: CreatureSize::Small,
        beast_speed: 40.0,
    },
    Lycanthrope {
        block: "weretiger",
        beast: "tiger",
        hybrid_size: CreatureSize::Large,
        beast_size: CreatureSize::Large,
        beast_speed: 40.0,
    },
];

/// The Bite's or the Gore's hand, and the Scratch's or the Tusk's.
const BITE: EquipmentSlot = EquipmentSlot::MeleeMainHand;
const SCRATCH: EquipmentSlot = EquipmentSlot::MeleeOffHand;

const MELEE_ROLL: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const RANGED_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Ranged));
const CON_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));

const CURSE: &str = "effect.monster.lycanthropy";
const RISEN: &str = "effect.monster.lycanthropy.risen";
const IMMUNITY: &str = "effect.monster.lycanthropy_immunity";
const PRONE: &str = "effect.condition.prone";
const PROWL: &str = "action.monster.weretiger_prowl";

fn form_action(block: &str, form: &str) -> String {
    format!("action.monster.{block}_{form}_form")
}

fn form_effect(block: &str, form: &str) -> String {
    format!("effect.monster.{block}_{form}_form")
}

/// A level 5 fighter (a Humanoid) at the origin and `block` as "attacker" beside
/// it, each on its own turn clock and played by the test.
fn fighter_and(block: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", &format!("monster.{block}"))
        .owner(Some(HOST))
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// The attacker takes `form`, and has a new turn.
fn shift(scenario: &mut Scenario, block: &str, form: &str) {
    scenario
        .act("attacker", form_action(block, form).as_str())
        .perform();
    scenario.probe("attacker").end_turn();
}

/// [`fighter_and`] with the lycanthrope as a hybrid, which has all its attacks.
fn fighter_and_hybrid(block: &str) -> Scenario {
    let mut scenario = fighter_and(block);
    shift(&mut scenario, block, "hybrid");
    scenario
}

/// A melee attack on `target` with the weapon in `slot`, the roll forced.
fn melee_at(scenario: &mut Scenario, slot: EquipmentSlot, target: &str, outcome: D20CheckOutcome) {
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ROLL, outcome)
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity(target)
        .perform();
}

fn melee(scenario: &mut Scenario, slot: EquipmentSlot, outcome: D20CheckOutcome) {
    melee_at(scenario, slot, "fighter", outcome);
}

/// Like [`melee`], for an attack the attacker can't make.
fn melee_fails(scenario: &mut Scenario, slot: EquipmentSlot) {
    scenario
        .probe("attacker")
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity("fighter")
        .assert_perform_fails();
}

/// A Bite on the fighter, its Constitution save forced.
fn bite(scenario: &mut Scenario, save: D20CheckOutcome) {
    scenario.probe("fighter").d20_force_outcome(CON_SAVE, save);
    melee(scenario, BITE, D20CheckOutcome::Success);
}

fn size(scenario: &mut Scenario) -> CreatureSize {
    let mut size = None;
    scenario
        .probe("attacker")
        .component::<CreatureSize>(|s| size = Some(s.clone()));
    size.unwrap()
}

fn speed(feet: f32) -> Operator<Length> {
    Operator::Equal(Length::new::<foot>(feet))
}

#[test]
fn the_lycanthropes_attacks_match_the_srd() {
    common::attacks_match_the_srd(&LYCANTHROPES.map(|l| (l.block, l.block)));
}

// -- Shape-Shift --

#[test]
fn a_lycanthrope_is_in_one_form_at_a_time_and_starts_in_its_true_one() {
    // SRD 5.2.1, Werewolf, Shape-Shift: "The werewolf shape-shifts into a Large
    // wolf-humanoid hybrid or a Medium wolf, or it returns to its true humanoid
    // form. Its game statistics, other than its size, are the same in each form."
    for lycanthrope in &LYCANTHROPES {
        let Lycanthrope { block, beast, .. } = lycanthrope;
        let mut scenario = fighter_and(block);
        let statistics = |scenario: &mut Scenario| {
            let probe = scenario.probe("attacker");
            (probe.hp(), probe.max_hp(), probe.armor_class())
        };
        let before = statistics(&mut scenario);
        let forms = ["humanoid", "hybrid", *beast];
        // From each form to each other one
        for form in [
            "humanoid", "hybrid", beast, "hybrid", "humanoid", beast, "humanoid",
        ] {
            if !scenario
                .probe("attacker")
                .has_effect(form_effect(block, form).as_str())
            {
                shift(&mut scenario, block, form);
            }
            for other in forms {
                assert_eq!(
                    scenario
                        .probe("attacker")
                        .has_effect(form_effect(block, other).as_str()),
                    other == form,
                    "{block} as {form}: {other}"
                );
            }
            let (expected, feet) = match form {
                "humanoid" => (CreatureSize::Medium, 30.0),
                "hybrid" => (lycanthrope.hybrid_size.clone(), 30.0),
                _ => (lycanthrope.beast_size.clone(), lycanthrope.beast_speed),
            };
            assert_eq!(size(&mut scenario), expected, "{block} as {form}");
            scenario
                .probe("attacker")
                .assert_movement_speed(speed(feet));
            assert_eq!(statistics(&mut scenario), before, "{block} as {form}");
        }
    }
}

#[test]
fn shape_shift_is_a_bonus_action_and_not_into_the_form_it_is_in() {
    for Lycanthrope { block, beast, .. } in &LYCANTHROPES {
        let mut scenario = fighter_and(block);
        scenario
            .act("attacker", form_action(block, "humanoid").as_str())
            .assert_perform_fails();
        scenario
            .act("attacker", form_action(block, beast).as_str())
            .perform();
        let probe = scenario.probe("attacker");
        assert_eq!(probe.resource("resource.bonus_action"), 0, "{block}");
        assert_eq!(probe.resource("resource.action"), 1, "{block}");
        scenario
            .act("attacker", form_action(block, "hybrid").as_str())
            .assert_perform_fails();
    }
}

#[test]
fn each_form_bars_the_attacks_the_block_marks_for_the_others() {
    // SRD 5.2.1, Werewolf: "Bite (Wolf or Hybrid Form Only)", "Longbow (Humanoid
    // or Hybrid Form Only)", and the Scratch in any form. Wereboar: "Gore (Boar or
    // Hybrid Form Only)", "Tusk (Boar or Hybrid Form Only)" and "Javelin (Humanoid
    // or Hybrid Form Only)".
    for Lycanthrope { block, beast, .. } in &LYCANTHROPES {
        let scratch_in_humanoid_form = *block != "wereboar";
        for (form, bites, scratches, shoots) in [
            ("humanoid", false, scratch_in_humanoid_form, true),
            ("hybrid", true, true, true),
            (*beast, true, true, false),
        ] {
            let mut scenario = fighter_and(block);
            if form != "humanoid" {
                shift(&mut scenario, block, form);
            }
            let attacker = scenario.entity("attacker");
            let open = systems::actions::available_actions(&scenario.engine_state, attacker);
            let can = |action: &str, wanted: ActionContext| {
                open.get(&action.into())
                    .is_some_and(|contexts| contexts.iter().any(|(context, _)| *context == wanted))
            };
            let melee = "action.melee_attack";
            let shot = ActionContext::ranged_weapon(EquipmentSlot::RangedMainHand);
            assert_eq!(
                can(melee, ActionContext::melee_weapon(BITE)),
                bites,
                "{block}, {form}: bite"
            );
            assert_eq!(
                can(melee, ActionContext::melee_weapon(SCRATCH)),
                scratches,
                "{block}, {form}: scratch"
            );
            assert_eq!(
                can("action.ranged_attack", shot),
                shoots,
                "{block}, {form}: shot"
            );
        }
    }
}

// -- Multiattack --

#[test]
fn a_lycanthrope_makes_two_attacks_and_one_of_them_may_be_a_bite() {
    // SRD 5.2.1, Werewolf, Multiattack: "The werewolf makes two attacks, using
    // Scratch or Longbow in any combination. It can replace one attack with a Bite
    // attack."
    for Lycanthrope { block, .. } in &LYCANTHROPES {
        let miss = D20CheckOutcome::Failure;
        let mut scenario = fighter_and_hybrid(block);
        melee(&mut scenario, BITE, miss);
        melee_fails(&mut scenario, BITE);
        melee(&mut scenario, SCRATCH, miss);
        melee_fails(&mut scenario, SCRATCH);
        melee_fails(&mut scenario, BITE);

        // A scratch and a shot
        let mut scenario = fighter_and_hybrid(block);
        melee(&mut scenario, SCRATCH, miss);
        scenario
            .probe("attacker")
            .d20_force_outcome(RANGED_ROLL, miss)
            .act("action.ranged_attack")
            .target_entity("fighter")
            .perform();
        melee_fails(&mut scenario, SCRATCH);

        // And two scratches
        let mut scenario = fighter_and_hybrid(block);
        melee(&mut scenario, SCRATCH, miss);
        melee(&mut scenario, SCRATCH, miss);
        melee_fails(&mut scenario, BITE);
    }
}

// -- The curse --

#[test]
fn a_bite_curses_a_humanoid_that_fails_its_save() {
    // SRD 5.2.1, Werewolf, Bite: "If the target is a Humanoid, it is subjected to
    // the following effect. Constitution Saving Throw: DC 12. Failure: The target
    // is cursed."
    for Lycanthrope { block, .. } in &LYCANTHROPES {
        let mut scenario = fighter_and_hybrid(block);
        bite(&mut scenario, D20CheckOutcome::Failure);
        scenario
            .probe("fighter")
            .assert_effect(CURSE)
            .assert_no_effect(IMMUNITY);

        // The Scratch and a missed Bite lay nothing
        let mut scenario = fighter_and_hybrid(block);
        scenario
            .probe("fighter")
            .d20_force_outcome(CON_SAVE, D20CheckOutcome::Failure);
        melee(&mut scenario, SCRATCH, D20CheckOutcome::Success);
        melee(&mut scenario, BITE, D20CheckOutcome::Failure);
        scenario
            .probe("fighter")
            .assert_no_effect(CURSE)
            .assert_no_effect(IMMUNITY);
    }
}

#[test]
fn a_success_makes_the_target_immune_to_this_lycanthrope_s_curse_alone() {
    // "Success: The target is immune to this werewolf's curse for 24 hours."
    for Lycanthrope { block, .. } in &LYCANTHROPES {
        let mut scenario = fighter_and_hybrid(block);
        bite(&mut scenario, D20CheckOutcome::Success);
        scenario
            .probe("fighter")
            .assert_effect(IMMUNITY)
            .assert_no_effect(CURSE);
        // 24 hours of 6-second turns
        assert_eq!(
            scenario.probe("fighter").effect_remaining_turns(IMMUNITY),
            Some(24 * 60 * 10),
            "{block}"
        );
        scenario.probe("attacker").end_turn();
        bite(&mut scenario, D20CheckOutcome::Failure);
        scenario.probe("fighter").assert_no_effect(CURSE);

        // Another of its kind may still curse it
        scenario
            .spawn_monster("packmate", &format!("monster.{block}"))
            .owner(Some(HOST))
            .position([-1.0, 0.0, 0.0], false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
        scenario
            .act("packmate", form_action(block, "hybrid").as_str())
            .perform();
        scenario
            .probe("packmate")
            .d20_force_outcome(MELEE_ROLL, D20CheckOutcome::Success)
            .act("action.melee_attack")
            .context_filter(|context, _| context == &ActionContext::melee_weapon(BITE))
            .target_entity("fighter")
            .perform();
        scenario.probe("fighter").assert_effect(CURSE);
    }
}

#[test]
fn only_a_humanoid_is_subjected_to_the_curse() {
    for Lycanthrope { block, .. } in &LYCANTHROPES {
        let mut scenario = fighter_and_hybrid(block);
        scenario
            .spawn_monster("ogre", "monster.ogre")
            .owner(Some(HOST))
            .faction("faction.players")
            .position([1.0, 0.0, 1.5], false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
        scenario
            .probe("ogre")
            .d20_force_outcome(CON_SAVE, D20CheckOutcome::Failure);
        let before = scenario.probe("ogre").hp();
        melee_at(&mut scenario, BITE, "ogre", D20CheckOutcome::Success);
        assert!(scenario.probe("ogre").hp() < before, "{block}");
        scenario
            .probe("ogre")
            .assert_no_effect(CURSE)
            .assert_no_effect(IMMUNITY);
    }
}

#[test]
fn a_bitten_hero_that_falls_in_the_fight_stands_up_at_10_hit_points() {
    // "If the cursed target drops to 0 Hit Points, it instead becomes a Werewolf
    // under the GM's control and has 10 Hit Points."
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("attacker", "monster.werewolf")
        .owner(Some(HOST))
        .position([1.5, 0.0, 0.0], true)
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["attacker", "fighter"])
        .build();
    scenario
        .act("attacker", form_action("werewolf", "wolf").as_str())
        .perform();
    bite(&mut scenario, D20CheckOutcome::Failure);
    let left = scenario.probe("fighter").hp();
    scenario
        .probe("fighter")
        .damage(left, DamageType::Slashing)
        .assert_hp(Operator::Equal(10))
        .assert_effect(RISEN);
}

// -- What each one has of its own --

#[test]
fn the_werewolf_has_advantage_beside_an_ally() {
    // SRD 5.2.1, Werewolf, Pack Tactics
    for (packmate, advantage) in [([-1.0, 0.0, 0.0], true), ([10.0, 0.0, 0.0], false)] {
        let mut scenario = fighter_and("werewolf");
        scenario
            .spawn_monster("packmate", "monster.werewolf")
            .position(packmate, false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
        let preview = scenario.probe("attacker").preview_attack_roll(
            "fighter",
            "action.melee_attack",
            SCRATCH,
        );
        let tracker = preview.advantage_tracker();
        let source = ModifierSource::Effect(EffectId::from("effect.monster.pack_tactics"));
        assert_eq!(tracker.summary().contains_key(&source), advantage);
        if advantage {
            assert_eq!(tracker.roll_mode(), RollMode::Advantage);
        }
    }
}

/// A fighter at x = 12 meters and a hybrid wereboar that hits it with `slot`,
/// after a straight 8-meter walk if `walks`: the damage, and whether it fell.
fn wereboar_hit(slot: EquipmentSlot, walks: bool, fighter: CreatureSize) -> (u32, bool) {
    let end = 10.8;
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([12.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", "monster.wereboar")
        .owner(Some(HOST))
        .position([if walks { end - 8.0 } else { end }, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let target = scenario.entity("fighter");
    systems::helpers::set_component(&mut scenario.engine_state.world, target, fighter);
    shift(&mut scenario, "wereboar", "hybrid");
    if walks {
        scenario.movement("attacker", [end, 0.0, 0.0]);
    }
    let before = scenario.probe("fighter").hp();
    melee(&mut scenario, slot, D20CheckOutcome::Success);
    let lost = before - scenario.probe("fighter").hp();
    (lost, scenario.probe("fighter").has_effect(PRONE))
}

#[test]
fn the_wereboar_s_tusk_after_a_charge_deals_2d6_more_and_knocks_prone() {
    // SRD 5.2.1, Wereboar, Tusk: "If the target is a Medium or smaller creature and
    // the wereboar moved 20+ feet straight toward it immediately before the hit,
    // the target takes an extra 7 (2d6) Piercing damage and has the Prone
    // condition."
    let (still, charged) = (5..=15, 7..=27);
    let (lost, prone) = wereboar_hit(SCRATCH, true, CreatureSize::Medium);
    assert!(charged.contains(&lost) && prone, "{lost}, {prone}");
    let (lost, prone) = wereboar_hit(SCRATCH, false, CreatureSize::Medium);
    assert!(still.contains(&lost) && !prone, "{lost}, {prone}");
    let (lost, prone) = wereboar_hit(SCRATCH, true, CreatureSize::Large);
    assert!(still.contains(&lost) && !prone, "{lost}, {prone}");
    // The Gore has no charge
    let (_, prone) = wereboar_hit(BITE, true, CreatureSize::Medium);
    assert!(!prone);
}

#[test]
fn the_wereboar_throws_its_javelin_with_its_strength() {
    // "Melee or Ranged Attack Roll: +5, reach 5 ft. or range 30/120 ft. Hit: 13
    // (3d6 + 3) Piercing damage."
    let mut scenario = fighter_and("wereboar");
    let far = Length::new::<foot>(30.0).get::<meter>();
    scenario.probe("attacker").teleport([far, 0.0, 0.0]);
    let before = scenario.probe("fighter").hp();
    scenario
        .probe("attacker")
        .d20_force_outcome(RANGED_ROLL, D20CheckOutcome::Success)
        .act("action.ranged_attack")
        .target_entity("fighter")
        .perform();
    let lost = before - scenario.probe("fighter").hp();
    assert!((6..=21).contains(&lost), "lost {lost}");
}

#[test]
fn the_weretiger_prowls_its_speed_without_opportunity_attacks() {
    // SRD 5.2.1, Weretiger, Prowl (Tiger or Hybrid Form Only): "The weretiger moves
    // up to its Speed without provoking Opportunity Attacks."
    let mut scenario = fighter_and("weretiger");
    scenario.act("attacker", PROWL).assert_perform_fails();
    shift(&mut scenario, "weretiger", "tiger");
    scenario.act("attacker", PROWL).perform();
    let probe = scenario.probe("attacker");
    assert_eq!(probe.resource("resource.bonus_action"), 0);
    assert_eq!(probe.resource("resource.action"), 1);
    // Its own 40 feet and as many more
    scenario
        .probe("attacker")
        .assert_movement_speed(speed(80.0))
        .assert_effect("effect.disengage");
    scenario.probe("attacker").end_turn();
    scenario
        .probe("attacker")
        .assert_no_effect("effect.disengage")
        .assert_no_effect("effect.dash");
}

#[test]
fn the_lycanthropes_see_in_the_dark_as_far_as_the_srd_says() {
    for (block, feet) in [
        ("werewolf", 60),
        ("wererat", 60),
        ("wereboar", 0),
        ("weretiger", 60),
    ] {
        let scenario = fighter_and(block);
        let attacker = scenario.entity("attacker");
        assert_eq!(
            systems::vision::darkvision_feet(&scenario.engine_state, attacker),
            feet,
            "{block}"
        );
    }
}
