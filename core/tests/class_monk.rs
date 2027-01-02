//! The Monk, levels 1 to 4, with the Warrior of the Open Hand (SRD 5.2.1): Martial Arts,
//! Unarmored Defense, Monk's Focus (Flurry of Blows, Patient Defense, Step of the Wind),
//! Unarmored Movement, Uncanny Metabolism, Deflect Attacks with its redirect, and Open Hand
//! Technique. How much Deflect Attacks takes off a hit is tested in `after_the_roll.rs`.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::{Ability, AbilityScore, AbilityScoreMap},
        actions::action::ActionContext,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageRoll, DamageRollResult, DamageType},
        dice::{DiceSet, DieSize},
        id::ActionId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::{Modifiable, ModifierKind, ModifierSource},
        saving_throw::SavingThrowKind,
    },
    engine::{action_prompt::ActionPromptKind, event::EventKind},
    systems::{self, time::RestKind},
    test_utils::scenario::{Operator, Scenario},
};
use uom::si::{f32::Length, length::foot};

const FOCUS: &str = "resource.monk.focus_point";
const STRIKE: &str = "resource.monk.flurry_strike";
const BONUS_ACTION: &str = "resource.bonus_action";
const REACTION: &str = "resource.reaction";
const BONUS_STRIKE: &str = "action.monk.bonus_unarmed_strike";
const FLURRY: &str = "action.monk.flurry_of_blows";
const OPEN_HAND: &str = "action.monk.open_hand_technique";
const METABOLISM: &str = "action.monk.uncanny_metabolism";
const DEFLECT: &str = "action.monk.deflect_attacks";
const REDIRECT: &str = "action.monk.deflect_attacks_redirect";
const PRONE: &str = "effect.condition.prone";
const UNARMED: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Unarmed));
const MELEE: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const RANGED: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Ranged));

/// A Monk of `level` with a goblin beside her, out of a fight
fn yard(level: u8) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("monk", "hero.monk")
        .level(level)
        .faction("faction.players")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .faction("faction.goblins")
        .position([1.5, 0.0, 0.0], true)
        .spawn();
    scenario
}

/// The same, in a fight with `first` to act first
fn fight(level: u8, first: &str) -> Scenario {
    let mut scenario = yard(level);
    let second = if first == "monk" { "goblin" } else { "monk" };
    scenario
        .encounter()
        .initiative_order(vec![first, second])
        .build();
    scenario
}

fn damage_roll(scenario: &Scenario, context: &ActionContext) -> DamageRoll {
    systems::loadout::attack_damage_roll(
        &scenario.engine_state.world,
        scenario.entity("monk"),
        context,
    )
}

fn base(roll: &DamageRoll) -> ModifierKind {
    roll.components[0]
        .modifiers()
        .get(&ModifierSource::Base)
        .cloned()
        .expect("the damage has its base")
}

fn uses(roll: &DamageRoll, ability: Ability) -> bool {
    roll.components[0]
        .modifiers()
        .get(&ModifierSource::Ability(ability))
        .is_some()
}

fn die(size: DieSize) -> ModifierKind {
    ModifierKind::Dice(DiceSet::new(1, size))
}

fn save(ability: Ability) -> D20CheckKind {
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(ability))
}

#[test]
fn a_level_1_monk_has_the_srd_numbers() {
    let mut scenario = yard(1);
    // 8 + 1 (Constitution 13)
    assert_eq!(scenario.probe("monk").max_hp(), 9);
    // 10 + Dexterity 3 (17) + Wisdom 2 (15)
    assert_eq!(scenario.probe("monk").armor_class(), 15);
    scenario
        .probe("monk")
        .assert_has_action(BONUS_STRIKE)
        .assert_no_action(FLURRY);
}

#[test]
fn a_shield_or_armor_takes_unarmored_defense_and_movement() {
    let speed = |scenario: &mut Scenario| scenario.probe("monk").movement_speed().get::<foot>();
    let mut scenario = yard(2);
    assert_eq!(speed(&mut scenario).round(), 40.0);
    scenario.probe("monk").equip("item.leather_armor");
    // 11 + Dexterity 3
    assert_eq!(scenario.probe("monk").armor_class(), 14);
    assert_eq!(speed(&mut scenario).round(), 30.0);

    let mut scenario = yard(2);
    scenario.probe("monk").equip("item.shield");
    // 10 + Dexterity 3, no Wisdom, and nothing from a Shield she isn't trained with
    assert_eq!(scenario.probe("monk").armor_class(), 13);
    assert_eq!(speed(&mut scenario).round(), 30.0);
}

#[test]
fn unarmed_strikes_and_monk_weapons_use_the_die_and_dexterity() {
    let scenario = yard(1);
    let roll = damage_roll(&scenario, &ActionContext::unarmed_attack());
    assert_eq!(base(&roll), die(DieSize::D6));
    assert!(uses(&roll, Ability::Dexterity) && !uses(&roll, Ability::Strength));

    let held = ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand);
    // A Club's 1d4 becomes 1d6; a Quarterstaff in both hands keeps its 1d8
    for (weapon, size) in [
        ("item.club", DieSize::D6),
        ("item.dagger", DieSize::D6),
        ("item.quarterstaff", DieSize::D8),
        ("item.shortsword", DieSize::D6),
    ] {
        let mut scenario = yard(1);
        for hand in [EquipmentSlot::MeleeMainHand, EquipmentSlot::MeleeOffHand] {
            if scenario.probe("monk").equipped_item(&hand).is_some() {
                scenario.probe("monk").unequip(&hand);
            }
        }
        scenario
            .probe("monk")
            .equip(weapon)
            .assert_equipped(&EquipmentSlot::MeleeMainHand, Some(weapon));
        let roll = damage_roll(&scenario, &held);
        assert_eq!(base(&roll), die(size), "{weapon}");
        assert!(uses(&roll, Ability::Dexterity), "{weapon}");
        let check = scenario.probe("monk").preview_attack_roll(
            "goblin",
            "action.melee_attack",
            EquipmentSlot::MeleeMainHand,
        );
        // Dexterity 3 + Proficiency Bonus 2, with a Shortsword too
        assert_eq!(check.modifiers().max(), 5, "{weapon}");
    }
}

#[test]
fn a_weapon_that_is_not_a_monks_armor_or_a_shield_ends_martial_arts() {
    for item in [
        "item.longsword",
        "item.rapier",
        "item.leather_armor",
        "item.shield",
    ] {
        let mut scenario = yard(1);
        scenario.probe("monk").equip(item);
        let roll = damage_roll(&scenario, &ActionContext::unarmed_attack());
        assert_eq!(base(&roll), ModifierKind::Flat(1), "{item}");
        assert!(uses(&roll, Ability::Strength), "{item}");
        scenario
            .probe("monk")
            .assert_action_unavailable(BONUS_STRIKE);
    }
}

#[test]
fn a_bonus_unarmed_strike_costs_the_bonus_action() {
    let mut scenario = fight(1, "monk");
    scenario
        .probe("monk")
        .act(BONUS_STRIKE)
        .target_entity("goblin")
        .perform();
    scenario
        .probe("monk")
        .assert_resource(BONUS_ACTION, Operator::Equal(0))
        .assert_resource("resource.action", Operator::Equal(1))
        .assert_action_unavailable(BONUS_STRIKE);
}

#[test]
fn flurry_of_blows_is_two_strikes_for_one_focus_point() {
    let mut scenario = fight(2, "monk");
    scenario
        .probe("monk")
        .d20_force_outcome(UNARMED, D20CheckOutcome::Failure);
    for charge in [1, 0] {
        scenario
            .probe("monk")
            .act(FLURRY)
            .target_entity("goblin")
            .perform();
        scenario
            .probe("monk")
            .assert_resource(BONUS_ACTION, Operator::Equal(0))
            .assert_resource(FOCUS, Operator::Equal(1))
            .assert_resource(STRIKE, Operator::Equal(charge));
    }
    scenario.probe("monk").assert_action_unavailable(FLURRY);
}

#[test]
fn a_flurry_strike_not_made_lapses() {
    let mut scenario = fight(2, "monk");
    scenario
        .probe("monk")
        .d20_force_outcome(UNARMED, D20CheckOutcome::Failure)
        .act(FLURRY)
        .target_entity("goblin")
        .perform();
    scenario.probe("monk").end_turn();
    scenario.probe("goblin").end_turn();
    scenario
        .probe("monk")
        .assert_no_resource(STRIKE)
        .act(FLURRY)
        .target_entity("goblin")
        .perform();
    scenario
        .probe("monk")
        .assert_resource(FOCUS, Operator::Equal(0));
}

#[test]
fn patient_defense_and_step_of_the_wind_have_a_free_form_and_a_focus_form() {
    for (action, focus, effects) in [
        ("action.monk.patient_defense", 2, vec!["effect.disengage"]),
        (
            "action.monk.patient_defense_dodge",
            1,
            vec!["effect.disengage", "effect.dodge"],
        ),
        ("action.monk.step_of_the_wind", 2, vec!["effect.dash"]),
        (
            "action.monk.step_of_the_wind_disengage",
            1,
            vec!["effect.disengage", "effect.dash"],
        ),
    ] {
        let mut scenario = fight(2, "monk");
        scenario.probe("monk").act(action).perform();
        for effect in effects {
            scenario.probe("monk").assert_effect(effect);
        }
        scenario
            .probe("monk")
            .assert_resource(BONUS_ACTION, Operator::Equal(0))
            .assert_resource(FOCUS, Operator::Equal(focus));
    }
}

#[test]
fn focus_points_come_back_on_a_short_rest() {
    let mut scenario = yard(2);
    scenario
        .probe("monk")
        .act("action.monk.patient_defense_dodge")
        .perform();
    scenario
        .probe("monk")
        .assert_resource(FOCUS, Operator::Equal(1))
        .rest(RestKind::Short)
        .assert_resource(FOCUS, Operator::Equal(2));
}

#[test]
fn uncanny_metabolism_is_for_the_start_of_a_fight() {
    let mut scenario = yard(2);
    scenario
        .probe("monk")
        .act("action.monk.patient_defense_dodge")
        .perform();
    scenario
        .probe("monk")
        .damage(10, DamageType::Force)
        .assert_action_unavailable(METABOLISM);
    let hurt = scenario.probe("monk").hp();
    scenario
        .encounter()
        .initiative_order(vec!["monk", "goblin"])
        .build();
    scenario.probe("monk").act(METABOLISM).perform();
    let healed = scenario.probe("monk").hp() - hurt;
    // 1d6 + Monk level 2
    assert!((3..=8).contains(&healed), "{healed}");
    scenario
        .probe("monk")
        .assert_resource(FOCUS, Operator::Equal(2))
        .assert_resource("resource.monk.uncanny_metabolism", Operator::Equal(0))
        .assert_resource("resource.action", Operator::Equal(1));
}

#[test]
fn uncanny_metabolism_is_not_offered_on_a_later_turn() {
    let mut scenario = fight(2, "monk");
    scenario
        .probe("monk")
        .act("action.monk.patient_defense_dodge")
        .perform();
    scenario.probe("monk").assert_action_available(METABOLISM);
    scenario.probe("monk").end_turn();
    scenario.probe("goblin").end_turn();
    scenario.probe("monk").assert_action_unavailable(METABOLISM);
}

fn offered(scenario: &Scenario, action: &str) -> bool {
    let monk = scenario.entity("monk");
    let Some(prompt) = scenario.engine_state.next_prompt_entity(monk) else {
        return false;
    };
    let ActionPromptKind::Reactions { options, .. } = &prompt.kind else {
        return false;
    };
    options
        .get(&monk)
        .into_iter()
        .flatten()
        .any(|option| option.action_id == ActionId::from(action))
}

/// The goblin, `metres` away, hits a level 3 Monk, and she deflects all of it: its 1d6 gets no
/// modifier here, and she takes off 1d10 + Dexterity 3 + Monk level 3
fn deflected_hit(kind: D20CheckKind, action: &str, metres: f32) -> Scenario {
    deflected_hit_among(kind, action, metres, |_| {})
}

/// The same with `others` about
fn deflected_hit_among(
    kind: D20CheckKind,
    action: &str,
    metres: f32,
    others: impl Fn(&mut Scenario),
) -> Scenario {
    let mut scenario = fight(3, "goblin");
    others(&mut scenario);
    let goblin = scenario.entity("goblin");
    for ability in [Ability::Strength, Ability::Dexterity] {
        systems::helpers::get_component_mut::<AbilityScoreMap>(
            &mut scenario.engine_state.world,
            goblin,
        )
        .set(ability, AbilityScore::new(ability, 10));
    }
    scenario.probe("goblin").teleport([metres, 0.0, 0.0]);
    scenario
        .probe("goblin")
        .d20_force_outcome(kind, D20CheckOutcome::Success)
        .act(action)
        .target_entity("monk")
        .perform();
    let before = scenario.probe("monk").hp();
    scenario
        .react("monk")
        .option_filter(|option| option.action_id == ActionId::from(DEFLECT))
        .perform();
    assert_eq!(scenario.probe("monk").hp(), before);
    scenario
        .probe("monk")
        .assert_resource(REACTION, Operator::Equal(0));
    scenario
}

#[test]
fn a_fully_deflected_attack_can_be_sent_back_for_a_focus_point() {
    for (kind, action, metres, damage_type) in [
        (MELEE, "action.melee_attack", 1.5, DamageType::Slashing),
        (RANGED, "action.ranged_attack", 9.0, DamageType::Piercing),
    ] {
        let mut scenario = deflected_hit(kind, action, metres);
        assert!(offered(&scenario, REDIRECT), "{action}");
        scenario
            .probe("goblin")
            .d20_force_outcome(save(Ability::Dexterity), D20CheckOutcome::Failure);
        scenario
            .react("monk")
            .option_filter(|option| option.action_id == ActionId::from(REDIRECT))
            .perform();
        scenario
            .probe("monk")
            .assert_resource(FOCUS, Operator::Equal(2));
        let roll = scenario
            .event_filter()
            .actor("monk")
            .filter()
            .into_iter()
            .find_map(|event| match &event.kind {
                EventKind::DamageRollResolved { result, .. } => Some(result.clone()),
                _ => None,
            })
            .expect("the redirect rolled damage");
        assert_eq!(roll.components[0].damage_type, damage_type, "{action}");
        // 2d6 + Dexterity 3
        assert!((5..=15).contains(&roll.total), "{}", roll.total);
    }
}

/// Who the redirect may be sent at, in the order offered
fn redirected_at(scenario: &Scenario) -> Vec<&'static str> {
    let monk = scenario.entity("monk");
    let prompt = scenario.engine_state.next_prompt_entity(monk).unwrap();
    let ActionPromptKind::Reactions { options, .. } = &prompt.kind else {
        panic!("{prompt:?}");
    };
    options[&monk]
        .iter()
        .filter(|option| option.action_id == ActionId::from(REDIRECT))
        .map(|option| {
            ["goblin", "near", "far"]
                .into_iter()
                .find(|handle| option.targets == vec![scenario.target(handle)])
                .expect("a creature of the yard")
        })
        .collect()
}

/// "a creature you can see within 5 feet of yourself if the attack was a melee attack or ...
/// within 60 feet of yourself ... if the attack was a ranged attack"
#[test]
fn a_redirect_goes_at_any_creature_near_enough_for_the_kind_of_attack() {
    for (kind, action, metres, at) in [
        (MELEE, "action.melee_attack", 1.5, vec!["goblin", "near"]),
        (
            RANGED,
            "action.ranged_attack",
            9.0,
            vec!["goblin", "far", "near"],
        ),
    ] {
        let mut scenario = deflected_hit_among(kind, action, metres, |scenario| {
            for (handle, position) in [("near", [0.0, 0.0, 1.5]), ("far", [0.0, 0.0, -9.0])] {
                scenario
                    .spawn_monster(handle, "monster.ogre")
                    .faction("faction.goblins")
                    .position(position, true)
                    .spawn();
            }
        });
        let mut offered = redirected_at(&scenario);
        assert_eq!(offered[0], "goblin", "{action}");
        offered[1..].sort();
        assert_eq!(offered, at, "{action}");

        let goblin = scenario.probe("goblin").hp();
        let near = scenario.probe("near").hp();
        scenario
            .probe("near")
            .d20_force_outcome(save(Ability::Dexterity), D20CheckOutcome::Failure);
        let target = scenario.target("near");
        scenario
            .react("monk")
            .option_filter(move |option| {
                option.action_id == ActionId::from(REDIRECT) && option.targets[0] == target
            })
            .perform();
        // 2d6 + Dexterity 3
        assert!((5..=15).contains(&(near - scenario.probe("near").hp())));
        assert_eq!(scenario.probe("goblin").hp(), goblin);
    }
}

#[test]
fn a_redirect_needs_a_focus_point_and_a_deflected_hit() {
    // A hit she lets through
    let mut scenario = fight(3, "goblin");
    scenario
        .probe("goblin")
        .d20_force_outcome(MELEE, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("monk")
        .perform();
    scenario.react("monk").option_none().perform();
    assert!(!offered(&scenario, REDIRECT));

    let mut scenario = yard(3);
    for _ in 0..3 {
        scenario
            .probe("monk")
            .act("action.monk.patient_defense_dodge")
            .perform();
        scenario.probe("monk").end_turn();
    }
    scenario
        .probe("monk")
        .assert_resource(FOCUS, Operator::Equal(0))
        .assert_action_unavailable(OPEN_HAND);
}

/// A strike of the Open Hand with `effect` at the goblin, which hits or misses, the goblin's
/// `ability` save failing or not
fn open_hand(effect: &str, hits: bool, saved: Option<(Ability, bool)>) -> Scenario {
    let outcome = |success| {
        if success {
            D20CheckOutcome::Success
        } else {
            D20CheckOutcome::Failure
        }
    };
    let mut scenario = fight(3, "monk");
    // Enough Hit Points to stand after the strike
    scenario.probe("goblin").apply_effect("effect.spell.aid");
    if let Some((ability, success)) = saved {
        scenario
            .probe("goblin")
            .d20_force_outcome(save(ability), outcome(success));
    }
    scenario
        .probe("monk")
        .d20_force_outcome(UNARMED, outcome(hits))
        .act(OPEN_HAND)
        .variant(format!("variant.open_hand_technique.{effect}").as_str())
        .target_entity("goblin")
        .perform();
    scenario
}

#[test]
fn topple_and_push_are_saved_against() {
    let mut scenario = open_hand("topple", true, Some((Ability::Dexterity, false)));
    scenario.probe("goblin").assert_effect(PRONE);
    let mut scenario = open_hand("topple", true, Some((Ability::Dexterity, true)));
    scenario.probe("goblin").assert_no_effect(PRONE);
    let mut scenario = open_hand("topple", false, None);
    scenario.probe("goblin").assert_no_effect(PRONE);

    let mut scenario = open_hand("push", true, Some((Ability::Strength, false)));
    let pushed = scenario.probe("goblin").position().x - 1.5;
    let fifteen = Length::new::<foot>(15.0).get::<uom::si::length::meter>();
    assert!((pushed - fifteen).abs() < 0.1, "{pushed}");
    let mut scenario = open_hand("push", true, Some((Ability::Strength, true)));
    assert!((scenario.probe("goblin").position().x - 1.5).abs() < 0.01);
}

#[test]
fn addle_stops_opportunity_attacks_until_its_next_turn() {
    let mut scenario = open_hand("addle", true, None);
    scenario.probe("goblin").assert_effect("effect.monk.addled");
    // She walks away, and the goblin has no answer
    scenario.movement("monk", [-6.0, 0.0, 0.0]);
    let goblin = scenario.entity("goblin");
    assert!(
        scenario
            .engine_state
            .next_prompt_entity(goblin)
            .is_none_or(|prompt| !matches!(prompt.kind, ActionPromptKind::Reactions { .. }))
    );
    scenario.probe("monk").end_turn();
    scenario
        .probe("goblin")
        .assert_no_effect("effect.monk.addled");
}

#[test]
fn the_open_hand_and_the_plain_flurry_share_the_two_strikes() {
    let mut scenario = open_hand("addle", false, None);
    scenario
        .probe("monk")
        .assert_resource(STRIKE, Operator::Equal(1))
        .assert_resource(FOCUS, Operator::Equal(2))
        .act(FLURRY)
        .target_entity("goblin")
        .perform();
    scenario
        .probe("monk")
        .assert_resource(STRIKE, Operator::Equal(0))
        .assert_resource(FOCUS, Operator::Equal(2))
        .assert_action_unavailable(OPEN_HAND);
}
