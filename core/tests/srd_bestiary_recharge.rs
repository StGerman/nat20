//! The SRD bestiary's other Recharge monsters (MON-24): Hell Hound (CR 3) and
//! Winter Wolf (CR 3), each with a breath in a 15-foot Cone that recharges on a
//! 5 or 6. Of the other eight seed rows whose actions carry Recharge, the Ape,
//! Ankheg and Minotaur of Baphomet landed with ENG-68 part 6
//! (`recharge_attacks_and_line.rs`), the Giant Spider, Ettercap and Centaur
//! Trooper with ENG-68 parts 17 and 18 (`web_and_trample.rs`), and the Sea Hag
//! and Doppelganger with ENG-68 parts 19 and 20 (`aura_and_shape_shift.rs`); the
//! Blink Dog is ENG-62's and the Basilisk is in `srd_bestiary_last_four.rs`.
//! `stat_blocks_match_the_srd` already compares their numbers; this file
//! compares each attack and save action with the seed (B5), and tests each
//! action or trait that lays a condition or uses a rule of the box (B6).

extern crate nat20_core;

mod common;

use std::str::FromStr;

use nat20_core::{
    components::{
        ability::Ability,
        actions::{action::ActionContext, targeting::TargetingKind},
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageResistances, DamageType, MitigationOperation},
        id::{ActionId, EffectId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        resource::RechargeRule,
        saving_throw::SavingThrowKind,
        species::CreatureSize,
        time::TimeMode,
    },
    registry::registry::ActionsRegistry,
    systems,
    test_utils::{fixtures, scenario::Scenario},
};
use parry3d::na::{Point3, Vector3};
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

/// Block id -> seed row.
const BLOCKS: &[(&str, &str)] = &[("hell_hound", "hell-hound"), ("winter_wolf", "winter-wolf")];

const FIRE_BREATH: &str = "action.monster.hell_hound_fire_breath";
const COLD_BREATH: &str = "action.monster.winter_wolf_cold_breath";
const PACK_TACTICS: &str = "effect.monster.pack_tactics";
const PRONE: &str = "effect.condition.prone";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const DEX_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity));
const CON_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));

/// Each breath: (monster, seed row, seed entry, action, save, damage type,
/// fewest and most damage on a failure).
const BREATHS: &[(&str, &str, &str, &str, D20CheckKind, DamageType, u32, u32)] = &[
    (
        "monster.hell_hound",
        "hell-hound",
        "Fire Breath",
        FIRE_BREATH,
        DEX_SAVE,
        DamageType::Fire,
        5,
        30,
    ),
    (
        "monster.winter_wolf",
        "winter-wolf",
        "Cold Breath",
        COLD_BREATH,
        CON_SAVE,
        DamageType::Cold,
        4,
        32,
    ),
];

#[test]
fn mon_24_attacks_and_save_actions_match_the_srd() {
    common::attacks_match_the_srd(BLOCKS);
}

#[test]
fn each_breath_is_recharge_5_6_as_the_seed_states() {
    let seed = common::seed();
    for (_, row, entry, action, ..) in BREATHS {
        assert_eq!(seed[*row]["uses"][*entry], "Recharge 5-6", "{row}");
        assert_eq!(
            ActionsRegistry::get(&ActionId::from_str(action).unwrap())
                .unwrap()
                .cooldown,
            Some(RechargeRule::Roll(5)),
            "{action}"
        );
    }
}

/// `monster` at the origin, a level 5 fighter in front of it at 1.5 m and
/// another behind it at -1.5 m, each on its own turn clock. The fighters are
/// Orcs: the template's White Dragonborn resists Cold, which would halve the
/// Winter Wolf's breath and put a failed save's damage below 4d8's floor.
fn breath_scenario(monster: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("attacker", monster)
        .position([0.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    for (handle, x) in [("fighter", 1.5), ("behind", -1.5)] {
        scenario
            .spawn_hero(handle, "hero.fighter")
            .level(5)
            .species("species.orc", None)
            .position([x, 0.0, 0.0], false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    for (_, _, _, _, _, damage_type, ..) in BREATHS {
        scenario
            .probe("fighter")
            .component(|resistances: &DamageResistances| {
                assert_eq!(
                    resistances.effective_resistance(*damage_type),
                    None,
                    "{damage_type:?}"
                )
            });
    }
    scenario
}

/// The attacker breathes at the fighter, whose save has `outcome`; returns the
/// damage the fighter took.
fn breathe(
    scenario: &mut Scenario,
    action: &str,
    save: D20CheckKind,
    outcome: D20CheckOutcome,
) -> u32 {
    scenario
        .probe("fighter")
        .d20_force_outcome(save.clone(), outcome);
    scenario
        .probe("behind")
        .d20_force_outcome(save, D20CheckOutcome::Failure);
    let before = scenario.probe("fighter").hp();
    scenario
        .act("attacker", action)
        .target_point([1.5, 0.0, 0.0])
        .perform();
    before - scenario.probe("fighter").hp()
}

#[test]
fn a_breath_deals_its_damage_on_a_failed_dc_12_save() {
    // SRD 5.2.1, Hell Hound, Fire Breath: "Dexterity Saving Throw: DC 12, each
    // creature in a 15-foot Cone. Failure: 17 (5d6) Fire damage." Winter Wolf,
    // Cold Breath: "Constitution Saving Throw: DC 12, each creature in a
    // 15-foot Cone. Failure: 18 (4d8) Cold damage."
    for (monster, _, _, action, save, _, min, max) in BREATHS {
        let mut scenario = breath_scenario(monster);
        let damage = breathe(
            &mut scenario,
            action,
            save.clone(),
            D20CheckOutcome::Failure,
        );
        scenario
            .event_filter()
            .actor("fighter")
            .d20_dc(save.clone(), 12)
            .assert_event_count(1);
        assert!((*min..=*max).contains(&damage), "{monster}: {damage}");
    }
}

#[test]
fn a_breath_deals_half_damage_on_a_success() {
    // "Success: Half damage."
    for (monster, _, _, action, save, _, min, max) in BREATHS {
        let mut scenario = breath_scenario(monster);
        let damage = breathe(
            &mut scenario,
            action,
            save.clone(),
            D20CheckOutcome::Success,
        );
        assert!((min / 2..=max / 2).contains(&damage), "{monster}: {damage}");
    }
}

#[test]
fn a_breath_takes_the_cone_in_front_and_not_the_breather_or_behind_it() {
    for (monster, _, _, action, save, ..) in BREATHS {
        let mut scenario = breath_scenario(monster);
        let behind = scenario.probe("behind").hp();
        breathe(
            &mut scenario,
            action,
            save.clone(),
            D20CheckOutcome::Failure,
        );
        assert_eq!(scenario.probe("behind").hp(), behind, "{monster}");
        for handle in ["behind", "attacker"] {
            scenario
                .event_filter()
                .actor(handle)
                .d20_dc(save.clone(), 12)
                .assert_event_count(0);
        }
    }
}

#[test]
fn a_breath_is_not_offered_again_until_it_recharges() {
    for (monster, _, _, action, save, ..) in BREATHS {
        let mut scenario = breath_scenario(monster);
        scenario.probe("attacker").assert_action_available(*action);
        breathe(
            &mut scenario,
            action,
            save.clone(),
            D20CheckOutcome::Success,
        );
        assert_eq!(
            systems::actions::on_cooldown(
                &scenario.engine_state.world,
                scenario.entity("attacker"),
                &ActionId::from_str(action).unwrap(),
            ),
            Some(RechargeRule::Roll(5)),
            "{monster}"
        );
        scenario
            .probe("attacker")
            .assert_action_unavailable(*action);
    }
}

#[test]
fn the_hound_is_immune_to_fire_and_the_wolf_to_cold() {
    for (block, immune, other) in [
        ("hell_hound", DamageType::Fire, DamageType::Cold),
        ("winter_wolf", DamageType::Cold, DamageType::Fire),
    ] {
        let mut engine_state = fixtures::engine::engine_state();
        let monster = common::spawn(&mut engine_state, block);
        let resistances =
            systems::helpers::get_component::<DamageResistances>(&engine_state.world, monster);
        let operation = |damage_type| {
            resistances
                .effective_resistance(damage_type)
                .map(|effect| effect.operation)
        };
        assert_eq!(
            operation(immune),
            Some(MitigationOperation::Immunity),
            "{block}"
        );
        assert_eq!(operation(other), None, "{block}");
    }
}

/// A level 5 fighter at the origin and `monster` beside it; with `packmate`, a
/// second one there.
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

#[test]
fn the_hound_makes_two_bite_attacks() {
    // SRD 5.2.1, Hell Hound: "The hound makes two Bite attacks."
    let mut scenario = fighter_and("monster.hell_hound", None);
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
        .assert_action_unavailable("action.melee_attack");
}

fn pack_tactics(scenario: &mut Scenario) -> (Option<AdvantageType>, RollMode) {
    let preview = scenario.probe("attacker").preview_attack_roll(
        "fighter",
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
    );
    let tracker = preview.advantage_tracker();
    (
        tracker
            .summary()
            .get(&ModifierSource::Effect(EffectId::from(PACK_TACTICS)))
            .cloned(),
        tracker.roll_mode(),
    )
}

#[test]
fn the_hound_and_the_wolf_have_advantage_beside_an_ally() {
    // SRD 5.2.1, Hell Hound and Winter Wolf, Pack Tactics: Advantage on an
    // attack roll against a creature if at least one ally is within 5 feet of
    // it and the ally doesn't have the Incapacitated condition.
    for monster in ["monster.hell_hound", "monster.winter_wolf"] {
        let mut scenario = fighter_and(monster, Some([-1.0, 0.0, 0.0]));
        assert_eq!(
            pack_tactics(&mut scenario),
            (Some(AdvantageType::Advantage), RollMode::Advantage),
            "{monster}"
        );
        let mut scenario = fighter_and(monster, Some([10.0, 0.0, 0.0]));
        assert_eq!(pack_tactics(&mut scenario).0, None, "{monster}");
        let mut scenario = fighter_and(monster, None);
        assert_eq!(pack_tactics(&mut scenario).0, None, "{monster}");
    }
}

/// The winter wolf next to a fighter of `size`. A Huge fighter makes the wolf
/// Huge too: core measures reach between body centres, and a Huge body's centre
/// is out of a Large creature's 5 ft reach. The wolf's own size is not part of
/// the rule.
fn sized_fighter_and_winter_wolf(size: CreatureSize) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", "monster.winter_wolf")
        .position([2.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let fighter = scenario.entity("fighter");
    let attacker = scenario.entity("attacker");
    let attacker_size = size.clone().max(CreatureSize::Large);
    systems::helpers::set_component(&mut scenario.engine_state.world, fighter, size);
    systems::helpers::set_component(&mut scenario.engine_state.world, attacker, attacker_size);
    scenario
}

#[test]
fn the_winter_wolf_s_bite_knocks_a_large_creature_prone() {
    // SRD 5.2.1, Winter Wolf, Bite: "If the target is a Large or smaller
    // creature, it has the Prone condition." No saving throw.
    let mut scenario = sized_fighter_and_winter_wolf(CreatureSize::Large);
    melee(&mut scenario, D20CheckOutcome::Success);
    scenario.probe("fighter").assert_effect(PRONE);

    let mut scenario = sized_fighter_and_winter_wolf(CreatureSize::Huge);
    let hp = scenario.probe("fighter").hp();
    melee(&mut scenario, D20CheckOutcome::Success);
    // The attack hit; only the size kept the target standing
    assert!(scenario.probe("fighter").hp() < hp);
    scenario.probe("fighter").assert_no_effect(PRONE);

    let mut scenario = sized_fighter_and_winter_wolf(CreatureSize::Medium);
    melee(&mut scenario, D20CheckOutcome::Failure);
    scenario.probe("fighter").assert_no_effect(PRONE);
}

#[test]
fn a_15_foot_cone_is_15_feet_wide_at_its_end() {
    // Review finding 12 on core #141. SRD 5.2.1, Rules Glossary, Cone: "A Cone's
    // width at any point along its length is equal to that point's distance from
    // the point of origin." The breath's Cone, aimed east from the hound's
    // centre: 15 feet out it reaches 7.5 feet to either side and no farther
    let scenario = breath_scenario("monster.hell_hound");
    let hound = scenario.entity("attacker");
    let action = ActionsRegistry::get(&ActionId::from_str(FIRE_BREATH).unwrap()).unwrap();
    let targeting = action.targeting()(
        &scenario.engine_state.world,
        hound,
        &ActionContext::default(),
    );
    let TargetingKind::Area { shape, .. } = &targeting.kind else {
        panic!("the breath is an area");
    };
    let origin = systems::geometry::get_shape(&scenario.engine_state.world, hound)
        .unwrap()
        .transform
        .translation
        .vector;
    let area = shape.parry3d_shape(
        &scenario.engine_state.world,
        hound,
        true,
        &Point3::from(origin + Vector3::new(3.0, 0.0, 0.0)),
    );
    let feet = |x: f32, z: f32| {
        Point3::from(
            origin
                + Vector3::new(
                    Length::new::<foot>(x).get::<meter>(),
                    0.0,
                    Length::new::<foot>(z).get::<meter>(),
                ),
        )
    };
    for side in [-1.0, 1.0] {
        assert!(
            area.shape
                .contains_point(&area.transform, &feet(14.9, 7.2 * side)),
            "inside the Cone's end, {side}"
        );
        assert!(
            !area
                .shape
                .contains_point(&area.transform, &feet(14.9, 7.9 * side)),
            "outside the Cone's end, where a 60-degree cone would still reach, {side}"
        );
        assert!(
            !area
                .shape
                .contains_point(&area.transform, &feet(7.5, 4.0 * side)),
            "halfway out it is 7.5 feet wide, {side}"
        );
        assert!(
            area.shape
                .contains_point(&area.transform, &feet(7.5, 3.5 * side)),
            "halfway out, inside, {side}"
        );
    }
}
