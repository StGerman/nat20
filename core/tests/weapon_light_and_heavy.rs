//! The Light and Heavy weapon properties (SRD 5.2.1, Equipment, Weapons):
//! Light's extra attack as a Bonus Action after the Attack action, with a
//! different Light weapon and no positive ability modifier to its damage; Heavy's
//! Disadvantage under Strength or Dexterity 13 (nat20-table's Things design,
//! rules H1 and L1).

use nat20_core::{
    components::{
        ability::{Ability, AbilityScore, AbilityScoreMap},
        actions::action::ActionContext,
        d20::{D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageRollResult},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::Scenario,
};

const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const LIGHT_MELEE_ATTACK: &str = "action.light_melee_attack";

/// The fighter next to a goblin, with its loadout's weapons taken off and
/// Strength and Dexterity set
fn fighter(strength: i32, dexterity: i32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .probe("fighter")
        .unequip(&EquipmentSlot::MeleeMainHand)
        .unequip(&EquipmentSlot::MeleeOffHand)
        .unequip(&EquipmentSlot::RangedMainHand)
        .unequip(&EquipmentSlot::RangedOffHand);
    let fighter = scenario.entity("fighter");
    let scores = systems::helpers::get_component_mut::<AbilityScoreMap>(
        &mut scenario.engine_state.world,
        fighter,
    );
    scores.set(
        Ability::Strength,
        AbilityScore::new(Ability::Strength, strength),
    );
    scores.set(
        Ability::Dexterity,
        AbilityScore::new(Ability::Dexterity, dexterity),
    );
    scenario
}

fn attack(scenario: &mut Scenario, action: &str, slot: EquipmentSlot, outcome: D20CheckOutcome) {
    scenario
        .probe("fighter")
        .d20_force_outcome(MELEE_ATTACK_ROLL, outcome)
        .act(action)
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity("goblin")
        .perform();
}

/// The fighter's newest damage roll
fn last_damage_roll(scenario: &Scenario) -> DamageRollResult {
    let fighter = scenario.entity("fighter");
    scenario
        .event_filter()
        .filter()
        .into_iter()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollPerformed { actor, result } if actor.id() == fighter => {
                Some(result.clone())
            }
            _ => None,
        })
        .expect("the fighter rolled damage")
}

fn ability_modifier(result: &DamageRollResult) -> Option<i32> {
    let mut modifiers = result.components[0].result.clone();
    modifiers
        .iter_mut()
        .find(|(source, _)| matches!(source, ModifierSource::Ability(_)))
        .map(|(_, kind)| kind.total())
}

#[test]
fn the_attack_action_with_a_light_weapon_offers_one_extra_attack_with_the_other() {
    let mut scenario = fighter(16, 10);
    scenario
        .probe("fighter")
        .equip("item.dagger")
        .equip("item.dagger")
        .assert_action_unavailable(LIGHT_MELEE_ATTACK);

    attack(
        &mut scenario,
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
        D20CheckOutcome::Failure,
    );
    scenario
        .probe("fighter")
        .assert_action_available(LIGHT_MELEE_ATTACK);
    let contexts =
        systems::actions::available_actions(&scenario.engine_state, scenario.entity("fighter"))
            [&LIGHT_MELEE_ATTACK.into()]
            .iter()
            .map(|(context, _)| context.clone())
            .collect::<Vec<_>>();
    assert_eq!(
        contexts,
        vec![ActionContext::melee_weapon(EquipmentSlot::MeleeOffHand)],
        "the extra attack is made with the other dagger"
    );

    attack(
        &mut scenario,
        LIGHT_MELEE_ATTACK,
        EquipmentSlot::MeleeOffHand,
        D20CheckOutcome::Success,
    );
    // Strength 16: +3, which the extra attack's damage leaves out
    assert_eq!(ability_modifier(&last_damage_roll(&scenario)), None);
    scenario
        .probe("fighter")
        .assert_action_unavailable(LIGHT_MELEE_ATTACK);
}

#[test]
fn the_extra_attack_keeps_a_negative_ability_modifier() {
    let mut scenario = fighter(8, 8);
    scenario
        .probe("fighter")
        .equip("item.dagger")
        .equip("item.dagger");

    attack(
        &mut scenario,
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
        D20CheckOutcome::Failure,
    );
    attack(
        &mut scenario,
        LIGHT_MELEE_ATTACK,
        EquipmentSlot::MeleeOffHand,
        D20CheckOutcome::Success,
    );

    assert_eq!(ability_modifier(&last_damage_roll(&scenario)), Some(-1));
}

#[test]
fn the_ordinary_attack_keeps_its_ability_modifier() {
    let mut scenario = fighter(16, 10);
    scenario.probe("fighter").equip("item.dagger");

    attack(
        &mut scenario,
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
        D20CheckOutcome::Success,
    );

    assert_eq!(ability_modifier(&last_damage_roll(&scenario)), Some(3));
}

#[test]
fn one_light_weapon_alone_offers_no_extra_attack() {
    let mut scenario = fighter(16, 10);
    scenario.probe("fighter").equip("item.dagger");

    attack(
        &mut scenario,
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
        D20CheckOutcome::Failure,
    );

    scenario
        .probe("fighter")
        .assert_action_unavailable(LIGHT_MELEE_ATTACK);
}

#[test]
fn an_attack_with_a_weapon_that_is_not_light_offers_no_extra_attack() {
    let mut scenario = fighter(16, 10);
    scenario
        .probe("fighter")
        .equip("item.longsword")
        .equip("item.dagger");

    attack(
        &mut scenario,
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
        D20CheckOutcome::Failure,
    );

    scenario
        .probe("fighter")
        .assert_action_unavailable(LIGHT_MELEE_ATTACK);
}

#[test]
fn the_extra_attack_lapses_when_the_turn_ends() {
    let mut scenario = fighter(16, 10);
    scenario
        .probe("fighter")
        .equip("item.dagger")
        .equip("item.dagger");

    attack(
        &mut scenario,
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
        D20CheckOutcome::Failure,
    );
    scenario
        .probe("fighter")
        .end_turn()
        .assert_action_unavailable(LIGHT_MELEE_ATTACK);
}

fn melee_roll_mode(scenario: &mut Scenario) -> RollMode {
    scenario
        .probe("fighter")
        .preview_attack_roll(
            "goblin",
            "action.melee_attack",
            EquipmentSlot::MeleeMainHand,
        )
        .advantage_tracker()
        .roll_mode()
}

#[test]
fn a_heavy_weapon_has_disadvantage_under_strength_13() {
    let mut scenario = fighter(12, 10);
    scenario.probe("fighter").equip("item.greatsword");
    assert_eq!(melee_roll_mode(&mut scenario), RollMode::Disadvantage);

    let mut scenario = fighter(13, 10);
    scenario.probe("fighter").equip("item.greatsword");
    assert_eq!(melee_roll_mode(&mut scenario), RollMode::Normal);
}

#[test]
fn a_heavy_ranged_weapon_has_disadvantage_under_dexterity_13() {
    let mut scenario = fighter(16, 12);
    scenario.probe("fighter").equip("item.longbow");
    let roll_mode = |scenario: &mut Scenario| {
        scenario
            .probe("fighter")
            .preview_attack_roll(
                "goblin",
                "action.ranged_attack",
                EquipmentSlot::RangedMainHand,
            )
            .advantage_tracker()
            .roll_mode()
    };
    // Within 5 feet of the goblin the bow has Disadvantage anyway; step back
    scenario.probe("fighter").teleport([5.0, 0.0, 0.0]);
    assert_eq!(roll_mode(&mut scenario), RollMode::Disadvantage);

    let mut scenario = fighter(16, 13);
    scenario.probe("fighter").equip("item.longbow");
    scenario.probe("fighter").teleport([5.0, 0.0, 0.0]);
    assert_eq!(roll_mode(&mut scenario), RollMode::Normal);
}
