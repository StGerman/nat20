//! A melee weapon that can also be thrown, and Advantage against a creature the
//! attacker grapples (ENG-68 parts 3 and 4). SRD 5.2.1, Bugbear Warrior, Light
//! Hammer: "Melee or Ranged Attack Roll: +4 (with Advantage if the target is
//! Grappled by the bugbear), reach 10 ft. or range 20/60 ft." The Bugbear
//! blocks' other clauses are tested in srd_bestiary_cr_1.rs and
//! srd_bestiary_cr_3.rs.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        actions::{
            action::{ActionContext, AttackRollProvider},
            targeting::TargetingRange,
        },
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome, RollMode},
        damage::AttackSource,
        id::ItemId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    registry::serialize::item::WeaponTargetClauseDefinition,
    systems,
    test_utils::scenario::Scenario,
};
use nat20_core::{
    components::{
        actions::targeting::{TargetInstance, TargetingError},
        activity::ActivityError,
        resource::{ResourceAmount, ResourceAmountMap},
    },
    engine::action_prompt::{ActionData, ActionDecisionKind, ActionError},
    systems::actions::ActionUsabilityError,
};
use serde_json::json;
use uom::si::length::foot;

const WARRIOR: &str = "monster.bugbear_warrior";
const LIGHT_HAMMER: &str = "item.bugbear_warrior_light_hammer";
const GRAPPLED: &str = "effect.condition.grappled";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
/// The Bugbear Warrior holds Grab in the main hand and the Light Hammer in the
/// off hand.
const GRAB_HAND: EquipmentSlot = EquipmentSlot::MeleeMainHand;
const HAMMER_HAND: EquipmentSlot = EquipmentSlot::MeleeOffHand;

/// A level 5 fighter at the origin and `monster` `x` metres away.
fn fighter_and(monster: &str, x: f32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("bugbear", monster)
        .position([x, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// The attack roll `attacker` would make at `target` with `context`.
fn attack_roll(
    scenario: &Scenario,
    attacker: &str,
    target: &str,
    context: &ActionContext,
) -> nat20_core::components::d20::D20Check {
    let world = &scenario.engine_state.world;
    let (actor, target) = (scenario.entity(attacker), scenario.entity(target));
    let (_, check) =
        systems::loadout::loadout(world, actor).attack_roll(world, actor, target, context);
    check
}

/// The Advantage the Light Hammer itself gives, if any.
fn hammer_advantage(scenario: &Scenario, target: &str, context: &ActionContext) -> bool {
    attack_roll(scenario, "bugbear", target, context)
        .advantage_tracker()
        .summary()
        .get(&ModifierSource::Item(ItemId::from(LIGHT_HAMMER)))
        == Some(&AdvantageType::Advantage)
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

fn throw_at(scenario: &mut Scenario, target: &str) {
    scenario
        .probe("bugbear")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure)
        .act("action.thrown_attack")
        .target_entity(target)
        .perform();
}

#[test]
fn a_thrown_weapon_offers_its_melee_attack_with_its_reach_and_its_thrown_attack() {
    let mut scenario = fighter_and(WARRIOR, 1.5);
    scenario
        .probe("bugbear")
        .assert_action_available("action.melee_attack")
        .assert_action_available("action.thrown_attack");

    let world = &scenario.engine_state.world;
    let bugbear = scenario.entity("bugbear");
    let range =
        |context: &ActionContext| systems::loadout::attack_targeting_range(world, bugbear, context);
    // "reach 10 ft. or range 20/60 ft."
    assert_eq!(
        range(&ActionContext::melee_weapon(HAMMER_HAND)),
        TargetingRange::new::<foot>(10.0)
    );
    assert_eq!(
        range(&ActionContext::thrown_weapon(HAMMER_HAND)),
        TargetingRange::with_max::<foot>(20.0, 60.0)
    );
    // Grab has no Thrown property, so it is never thrown
    let loadout = systems::loadout::loadout(world, bugbear);
    for (slot, thrown) in [(GRAB_HAND, false), (HAMMER_HAND, true)] {
        let context = ActionContext::thrown_weapon(slot);
        assert_eq!(
            loadout.is_valid_context(context.attack.as_ref().unwrap()),
            thrown,
            "{slot:?}"
        );
    }
    // The thrown form is a ranged weapon attack, the melee form a melee one
    let thrown = ActionContext::thrown_weapon(HAMMER_HAND);
    assert!(thrown.is_weapon_attack() && thrown.is_ranged_attack() && !thrown.is_melee_attack());
}

#[test]
fn a_thrown_attack_has_its_bonus_and_damage_and_disadvantage_only_past_normal_range() {
    // 3 m is within 20 feet, 12 m between 20 and 60 feet
    for (x, mode) in [(3.0, RollMode::Normal), (12.0, RollMode::Disadvantage)] {
        let scenario = fighter_and(WARRIOR, x);
        let melee = attack_roll(
            &scenario,
            "bugbear",
            "fighter",
            &ActionContext::melee_weapon(HAMMER_HAND),
        );
        let thrown = attack_roll(
            &scenario,
            "bugbear",
            "fighter",
            &ActionContext::thrown_weapon(HAMMER_HAND),
        );
        assert_eq!(thrown.advantage_tracker().roll_mode(), mode, "{x} m");
        // The same "+4" either way
        assert_eq!(
            thrown.roll().total_modifier(),
            melee.roll().total_modifier(),
            "{x} m"
        );
    }
}

#[test]
fn a_thrown_attack_reaches_its_long_range_and_no_farther() {
    // 12 m is out of reach (10 feet) but within 60 feet
    let mut scenario = fighter_and(WARRIOR, 12.0);
    assert!(out_of_range(
        &mut scenario,
        "bugbear",
        "action.melee_attack",
        ActionContext::melee_weapon(HAMMER_HAND),
        "resource.action",
        "fighter"
    ));
    throw_at(&mut scenario, "fighter");
    scenario
        .event_filter()
        .actor("bugbear")
        .action_performed("action.thrown_attack")
        .assert_event_count(1);

    // 21 m is past 60 feet
    let mut scenario = fighter_and(WARRIOR, 21.0);
    assert!(out_of_range(
        &mut scenario,
        "bugbear",
        "action.thrown_attack",
        ActionContext::thrown_weapon(HAMMER_HAND),
        "resource.action",
        "fighter"
    ));
}

#[test]
fn the_registry_form_reads_an_advantage_clause() {
    let clause: WeaponTargetClauseDefinition = serde_json::from_value(json!({
        "target": {
            "condition": "nat20_core::effect.condition.grappled",
            "by_actor": true
        },
        "advantage": true
    }))
    .unwrap();
    assert!(clause.advantage);
}

#[test]
fn advantage_only_against_a_creature_the_attacker_grapples() {
    // A fighter nobody holds: no Advantage
    let mut scenario = fighter_and(WARRIOR, 1.5);
    scenario
        .spawn_monster("snake", "monster.constrictor_snake")
        .position([-1.5, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    for context in [
        ActionContext::melee_weapon(HAMMER_HAND),
        ActionContext::thrown_weapon(HAMMER_HAND),
    ] {
        assert!(!hammer_advantage(&scenario, "fighter", &context));
    }

    // Grappled by someone else (the snake's Constrict): still none
    scenario.probe("fighter").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Strength)),
        D20CheckOutcome::Failure,
    );
    scenario
        .probe("snake")
        .act("action.monster.constrictor_snake_constrict")
        .target_entity("fighter")
        .perform();
    scenario.probe("fighter").assert_effect(GRAPPLED);
    assert!(!hammer_advantage(
        &scenario,
        "fighter",
        &ActionContext::melee_weapon(HAMMER_HAND)
    ));

    // Grappled by the bugbear's own Grab: Advantage, melee or thrown
    let mut scenario = fighter_and(WARRIOR, 1.5);
    scenario
        .probe("bugbear")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(|context, _| {
            context.attack.as_ref().and_then(|attack| attack.slot) == Some(GRAB_HAND)
        })
        .target_entity("fighter")
        .perform();
    scenario.probe("fighter").assert_effect(GRAPPLED);
    for context in [
        ActionContext::melee_weapon(HAMMER_HAND),
        ActionContext::thrown_weapon(HAMMER_HAND),
    ] {
        assert!(hammer_advantage(&scenario, "fighter", &context));
        assert_eq!(
            attack_roll(&scenario, "bugbear", "fighter", &context)
                .advantage_tracker()
                .roll_mode(),
            RollMode::Advantage
        );
    }
    // Grab itself states no Advantage
    assert_eq!(
        attack_roll(
            &scenario,
            "bugbear",
            "fighter",
            &ActionContext::melee_weapon(GRAB_HAND)
        )
        .advantage_tracker()
        .roll_mode(),
        RollMode::Normal
    );
}

#[test]
fn the_bugbear_stalker_s_morningstar_has_advantage_on_its_quick_grapple_s_hold() {
    // SRD 5.2.1, Bugbear Stalker, Morningstar: "+5 (with Advantage if the
    // target is Grappled by the bugbear)". The Javelin states no Advantage.
    let mut scenario = fighter_and("monster.bugbear_stalker", 1.5);
    let mode = |scenario: &Scenario, slot| {
        attack_roll(
            scenario,
            "bugbear",
            "fighter",
            &ActionContext::melee_weapon(slot),
        )
        .advantage_tracker()
        .roll_mode()
    };
    // Javelin in the main hand, Morningstar in the off hand
    assert_eq!(
        mode(&scenario, EquipmentSlot::MeleeOffHand),
        RollMode::Normal
    );
    scenario.probe("fighter").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity)),
        D20CheckOutcome::Failure,
    );
    scenario
        .probe("bugbear")
        .act("action.monster.bugbear_stalker_quick_grapple")
        .target_entity("fighter")
        .perform();
    scenario.probe("fighter").assert_effect(GRAPPLED);
    assert_eq!(
        mode(&scenario, EquipmentSlot::MeleeOffHand),
        RollMode::Advantage
    );
    assert_eq!(
        mode(&scenario, EquipmentSlot::MeleeMainHand),
        RollMode::Normal
    );
}
