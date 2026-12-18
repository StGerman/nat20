//! ENG-68 parts 15 and 16: a creature swallowed by the one that grapples it (the
//! Giant Toad's Swallow) and an attack that grapples and smothers instead of
//! dealing damage (the Animated Rug of Smothering's Smother). The blocks' numbers
//! are compared in `srd_bestiary_cr_1.rs` and `srd_bestiary_cr_2.rs`.

extern crate nat20_core;

use nat20_core::{
    components::{
        actions::action::{ActionConditionResolution, ActionContext},
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageComponent, DamageRoll, DamageType},
        effects::effect::{EffectInstanceTemplate, EffectLifetimeTemplate},
        health::hit_points::HitPoints,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::{ModifierMap, ModifierSource},
        time::TimeMode,
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::Scenario,
};

/// The damage rolls logged with `handle` as their actor: a periodic damage's
/// rolls (Codex review finding 6)
fn damage_rolls(scenario: &Scenario, handle: &str) -> usize {
    let entity = scenario.entity(handle);
    scenario
        .event_filter()
        .filter()
        .iter()
        .filter(|event| {
            matches!(&event.kind, EventKind::DamageRollResolved { actor, .. } if actor.id() == entity)
        })
        .count()
}

const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const MAIN: EquipmentSlot = EquipmentSlot::MeleeMainHand;

const GRAPPLED: &str = "effect.condition.grappled";
const BLINDED: &str = "effect.condition.blinded";
const RESTRAINED: &str = "effect.condition.restrained";
const PRONE: &str = "effect.condition.prone";
const SWALLOW: &str = "action.monster.giant_toad_swallow";
const SWALLOWED: &str = "effect.monster.giant_toad_swallowed";
const SMOTHER_GRAPPLE: &str = "action.monster.animated_rug_of_smothering_smother_grapple";
const SMOTHERED: &str = "effect.monster.animated_rug_of_smothering_smother";
const ESCAPE: &str = "action.escape";

/// A level 5 Fighter at the origin, `block` beside it as "attacker" and a Cleric 2
/// beside both. Both heroes get 500 Hit Points, so the dice never drop them.
fn heroes_and(block: &str) -> Scenario {
    let mut scenario = Scenario::new();
    for (handle, id, level, position) in [
        ("fighter", "hero.fighter", 5, [0.0, 0.0, 0.0]),
        ("cleric", "hero.cleric", 2, [1.0, -1.5, 0.0]),
    ] {
        scenario
            .spawn_hero(handle, id)
            .level(level)
            .position(position, false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
        let entity = scenario.entity(handle);
        scenario
            .engine_state
            .world
            .insert_one(entity, HitPoints::new(500))
            .unwrap();
    }
    scenario
        .spawn_monster("attacker", &format!("monster.{block}"))
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// A melee hit by the attacker on `target` with the weapon in its main hand.
fn melee_hit(scenario: &mut Scenario, target: &str) {
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(|context, _| context == &ActionContext::melee_weapon(MAIN))
        .target_entity(target)
        .perform();
}

fn has(scenario: &mut Scenario, handle: &str, effect: &str) -> bool {
    scenario.probe(handle).has_effect(effect)
}

/// The toad bites the Fighter (grappling it) and swallows it.
fn swallowed_fighter() -> Scenario {
    let mut scenario = heroes_and("giant_toad");
    melee_hit(&mut scenario, "fighter");
    // A new turn: Swallow takes the toad's action
    scenario.probe("attacker").end_turn();
    scenario
        .act("attacker", SWALLOW)
        .target_entity("fighter")
        .perform();
    scenario
}

#[test]
fn the_toads_bite_grapples_a_medium_creature_at_escape_dc_12() {
    // "If the target is a Medium or smaller creature, it has the Grappled
    // condition (escape DC 12)."
    let mut scenario = heroes_and("giant_toad");
    melee_hit(&mut scenario, "fighter");
    assert!(has(&mut scenario, "fighter", GRAPPLED));
    let fighter = scenario.entity("fighter");
    assert_eq!(
        systems::grapple::escape_dc(&scenario.engine_state, fighter),
        Some(12)
    );
}

#[test]
fn the_toad_swallows_only_a_creature_it_is_grappling() {
    // "The toad swallows a Medium or smaller target it is grappling."
    let mut scenario = heroes_and("giant_toad");
    scenario
        .act("attacker", SWALLOW)
        .target_entity("cleric")
        .assert_perform_fails();
    melee_hit(&mut scenario, "fighter");
    // A new turn: Swallow takes the toad's action
    scenario.probe("attacker").end_turn();
    scenario
        .act("attacker", SWALLOW)
        .target_entity("fighter")
        .perform();
    assert!(has(&mut scenario, "fighter", SWALLOWED));
}

#[test]
fn a_swallowed_creature_isnt_grappled_but_is_blinded_and_restrained() {
    // "While swallowed, the target isn't Grappled but has the Blinded and
    // Restrained conditions"
    let mut scenario = swallowed_fighter();
    assert!(!has(&mut scenario, "fighter", GRAPPLED));
    assert!(has(&mut scenario, "fighter", BLINDED));
    assert!(has(&mut scenario, "fighter", RESTRAINED));
    // Not Grappled, so there is nothing to escape
    scenario
        .probe("fighter")
        .act(ESCAPE)
        .variant("variant.escape.athletics")
        .assert_perform_fails();
}

#[test]
fn a_swallowed_creature_takes_3d6_acid_at_the_end_of_each_of_the_toads_turns() {
    // "the target takes 10 (3d6) Acid damage at the end of each of the toad's
    // turns"
    let mut scenario = swallowed_fighter();
    let before = scenario.probe("fighter").hp();
    scenario.probe("fighter").end_turn();
    assert_eq!(
        scenario.probe("fighter").hp(),
        before,
        "not at its own turn's end"
    );
    for _ in 0..5 {
        let before = scenario.probe("fighter").hp();
        scenario.probe("attacker").end_turn();
        let lost = before - scenario.probe("fighter").hp();
        assert!((3..=18).contains(&lost), "lost {lost}");
    } // Each 3d6 is logged as a damage roll
    assert_eq!(damage_rolls(&scenario, "fighter"), 5);
}

#[test]
fn a_swallowed_creature_has_total_cover_from_outside_the_toad() {
    // "it has Total Cover against attacks and other effects outside the toad"
    let mut scenario = swallowed_fighter();
    scenario
        .probe("cleric")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(|context, _| context == &ActionContext::melee_weapon(MAIN))
        .target_entity("fighter")
        .assert_perform_fails();
    // The cleric can still attack the toad
    scenario
        .probe("cleric")
        .act("action.melee_attack")
        .context_filter(|context, _| context == &ActionContext::melee_weapon(MAIN))
        .target_entity("attacker")
        .perform();
}

#[test]
fn the_toad_cant_bite_or_swallow_again_while_it_has_a_swallowed_target() {
    // "The toad can have only one target swallowed at a time, and it can't use
    // Bite while it has a swallowed target."
    let mut scenario = swallowed_fighter();
    scenario.probe("attacker").end_turn();
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(|context, _| context == &ActionContext::melee_weapon(MAIN))
        .target_entity("cleric")
        .assert_perform_fails();
    scenario
        .act("attacker", SWALLOW)
        .target_entity("cleric")
        .assert_perform_fails();
}

#[test]
fn when_the_toad_dies_the_swallowed_creature_exits_prone() {
    // "If the toad dies, a swallowed creature is no longer Restrained and can
    // escape from the corpse using 5 feet of movement, exiting with the Prone
    // condition."
    let mut scenario = swallowed_fighter();
    scenario.probe("attacker").kill();
    assert!(!has(&mut scenario, "fighter", SWALLOWED));
    assert!(!has(&mut scenario, "fighter", RESTRAINED));
    assert!(!has(&mut scenario, "fighter", BLINDED));
    assert!(has(&mut scenario, "fighter", PRONE));
}

/// The rug smothers the Fighter: a hit with the grapple variant of Smother.
fn smothered_fighter() -> Scenario {
    let mut scenario = heroes_and("animated_rug_of_smothering");
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act(SMOTHER_GRAPPLE)
        .context_filter(|context, _| context == &ActionContext::melee_weapon(MAIN))
        .target_entity("fighter")
        .perform();
    scenario
}

#[test]
fn the_rugs_smother_either_deals_damage_or_grapples_without_damage() {
    // "Hit: 10 (2d6 + 3) Bludgeoning damage. If the target is a Medium or
    // smaller creature, the rug can give it the Grappled condition (escape DC
    // 13) instead of dealing damage."
    let mut scenario = heroes_and("animated_rug_of_smothering");
    let before = scenario.probe("fighter").hp();
    melee_hit(&mut scenario, "fighter");
    let lost = before - scenario.probe("fighter").hp();
    assert!((5..=15).contains(&lost), "lost {lost}");
    assert!(!has(&mut scenario, "fighter", GRAPPLED));

    let mut scenario = smothered_fighter();
    assert_eq!(scenario.probe("fighter").hp(), 500, "no damage");
    assert!(has(&mut scenario, "fighter", GRAPPLED));
    let fighter = scenario.entity("fighter");
    assert_eq!(
        systems::grapple::escape_dc(&scenario.engine_state, fighter),
        Some(13)
    );
}

#[test]
fn the_rug_smothers_only_a_medium_or_smaller_creature() {
    let mut scenario = heroes_and("animated_rug_of_smothering");
    scenario
        .spawn_monster("toad", "monster.giant_toad")
        .position([1.0, 1.5, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act(SMOTHER_GRAPPLE)
        .context_filter(|context, _| context == &ActionContext::melee_weapon(MAIN))
        .target_entity("toad")
        .assert_perform_fails();
}

#[test]
fn a_smothered_creature_is_blinded_restrained_and_takes_2d6_plus_3_at_its_turn_start() {
    // "Until the grapple ends, the target has the Blinded and Restrained
    // conditions, is suffocating, and takes 10 (2d6 + 3) Bludgeoning damage at
    // the start of each of its turns."
    let mut scenario = smothered_fighter();
    assert!(has(&mut scenario, "fighter", BLINDED));
    assert!(has(&mut scenario, "fighter", RESTRAINED));
    assert!(has(&mut scenario, "fighter", SMOTHERED));
    for _ in 0..5 {
        let before = scenario.probe("fighter").hp();
        scenario.probe("fighter").end_turn();
        let lost = before - scenario.probe("fighter").hp();
        assert!((5..=15).contains(&lost), "lost {lost}");
    } // Each 2d6 + 3 is logged as a damage roll
    assert_eq!(damage_rolls(&scenario, "fighter"), 5);
}

#[test]
fn the_smothering_ends_with_the_grapple() {
    let mut scenario = smothered_fighter();
    scenario
        .probe("fighter")
        .d20_force_outcome(
            D20CheckKind::Skill(nat20_core::components::skill::Skill::Athletics),
            D20CheckOutcome::Success,
        )
        .act(ESCAPE)
        .variant("variant.escape.athletics")
        .target_grappler()
        .perform();
    assert!(!has(&mut scenario, "fighter", GRAPPLED));
    assert!(!has(&mut scenario, "fighter", SMOTHERED));
    assert!(!has(&mut scenario, "fighter", BLINDED));
    assert!(!has(&mut scenario, "fighter", RESTRAINED));
}

#[test]
fn the_rug_cant_smother_while_grappling() {
    // "The rug can smother only one creature at a time. While grappling the
    // target, the rug can't take this action"
    let mut scenario = smothered_fighter();
    scenario.probe("attacker").end_turn();
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act(SMOTHER_GRAPPLE)
        .context_filter(|context, _| context == &ActionContext::melee_weapon(MAIN))
        .target_entity("cleric")
        .assert_perform_fails();
    scenario
        .probe("attacker")
        .act("action.melee_attack")
        .context_filter(|context, _| context == &ActionContext::melee_weapon(MAIN))
        .target_entity("fighter")
        .assert_perform_fails();
}

#[test]
fn while_grappling_the_rug_halves_its_damage_and_the_target_takes_the_same() {
    // "the rug halves the damage it takes (round down), and the target takes the
    // same amount of damage"
    let mut scenario = smothered_fighter();
    let rug = scenario.probe("attacker").hp();
    scenario.probe("attacker").damage(9, DamageType::Slashing);
    assert_eq!(rug - scenario.probe("attacker").hp(), 4);
    assert_eq!(scenario.probe("fighter").hp(), 500 - 4);

    // Not while it grapples no one
    let mut scenario = heroes_and("animated_rug_of_smothering");
    let rug = scenario.probe("attacker").hp();
    scenario.probe("attacker").damage(9, DamageType::Slashing);
    assert_eq!(rug - scenario.probe("attacker").hp(), 9);
    assert_eq!(scenario.probe("fighter").hp(), 500);
}

#[test]
fn the_rug_shares_each_damage_type_in_its_own_part() {
    // Codex review 29: 8 Slashing and 6 Fire on the rug left the held creature 7
    // Slashing. Each type keeps its half (4 Slashing, 3 Fire), so a held creature
    // immune to Fire takes only the Slashing
    let mut scenario = smothered_fighter();
    scenario
        .probe("fighter")
        .apply_effect("effect.monster.fire_immunity");
    let rug = scenario.entity("attacker");
    let rug_hp = scenario.probe("attacker").hp();
    let mut damage = DamageRoll::new(
        ModifierMap::from(ModifierSource::Custom("Test".to_string()), 8),
        DamageType::Slashing,
    );
    damage.components.push(DamageComponent::new(
        ModifierMap::from(ModifierSource::Custom("Test".to_string()), 6),
        DamageType::Fire,
    ));
    let mut roll = damage.roll(false);
    systems::health::damage(&mut scenario.engine_state, rug, &mut roll, None, None);
    assert_eq!(rug_hp - scenario.probe("attacker").hp(), 7);
    assert_eq!(scenario.probe("fighter").hp(), 500 - 4);
}

#[test]
fn a_swallowed_creature_can_strike_only_the_toad() {
    // Review finding 4 on core #151: the toad's body stands between the
    // swallowed creature and everything outside, both ways (Total Cover). A
    // goblin stands a metre from the Fighter's place
    let mut scenario = swallowed_fighter();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([0.0, 0.0, 1.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("fighter")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(|context, _| context == &ActionContext::melee_weapon(MAIN))
        .target_entity("goblin")
        .assert_perform_fails();
    scenario
        .probe("fighter")
        .act("action.melee_attack")
        .context_filter(|context, _| context == &ActionContext::melee_weapon(MAIN))
        .target_entity("attacker")
        .perform();
}

#[test]
fn swallowing_ends_another_creature_s_grapple_too() {
    // Review finding 5 on core #151: "the target is swallowed, and the Grappled
    // condition ends", whoever grappled it. A Giant Crab's Claw holds the
    // Fighter too; once the toad swallows it, the crab holds nothing
    let mut scenario = heroes_and("giant_toad");
    scenario
        .spawn_monster("crab", "monster.giant_crab")
        .position([-1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("crab")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
    melee_hit(&mut scenario, "fighter");
    let (fighter, crab) = (scenario.entity("fighter"), scenario.entity("crab"));
    assert_eq!(
        systems::grapple::grapplers(&scenario.engine_state, fighter).len(),
        2
    );
    scenario.probe("attacker").end_turn();
    scenario
        .act("attacker", SWALLOW)
        .target_entity("fighter")
        .perform();
    assert!(has(&mut scenario, "fighter", SWALLOWED));
    assert!(!has(&mut scenario, "fighter", GRAPPLED));
    assert!(systems::grapple::grapplers(&scenario.engine_state, fighter).is_empty());
    assert!(!systems::grapple::holds(
        &scenario.engine_state.world,
        crab,
        fighter
    ));
}

#[test]
fn a_swallowed_creature_s_area_reaches_only_the_toad() {
    // The same Total Cover for an area: a Wizard swallowed by the toad casts
    // Thunderwave; the toad makes the save, the Cleric outside doesn't
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(7)
        .position([0.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .level(2)
        .position([1.0, 0.0, 1.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", "monster.giant_toad")
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    // Laid as the Swallow lays it (a Wizard's Shield would turn the Bite away)
    let (toad, wizard) = (scenario.entity("attacker"), scenario.entity("wizard"));
    systems::effects::add_effect_template(
        &mut scenario.engine_state,
        toad,
        wizard,
        ModifierSource::Custom("Swallow".into()),
        &EffectInstanceTemplate {
            effect_id: SWALLOWED.into(),
            lifetime: EffectLifetimeTemplate::Permanent,
            end_condition: None,
            grapple: None,
        },
        None,
        ActionConditionResolution::Unconditional,
    );
    assert!(has(&mut scenario, "wizard", SWALLOWED));
    scenario
        .act("wizard", "action.thunderwave")
        .context_spell_level(1)
        .target_point([1.0, 0.0, 0.5])
        .perform();
    let saves = |scenario: &Scenario, handle: &str| {
        scenario
            .event_filter()
            .actor(handle)
            .filter()
            .iter()
            .filter(|event| {
                matches!(&event.kind, EventKind::D20CheckPerformed { result, .. }
                    if matches!(result.check.kind(), D20CheckKind::SavingThrow(_)))
            })
            .count()
    };
    assert_eq!(saves(&scenario, "attacker"), 1, "the toad is caught");
    assert_eq!(saves(&scenario, "cleric"), 0, "the cleric is outside");
}

#[test]
fn a_swallowed_creature_cannot_strike_outside_by_aiming_at_a_point() {
    // Copilot on core #169: a point aimed by a single-target attack targets
    // the creature standing there (`get_targeted_entities`), so aiming at a
    // point inside the goblin is refused for the swallow, as aiming at the
    // goblin is (before, only the toad's body hiding the point refused it)
    let mut scenario = swallowed_fighter();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([0.0, 0.0, 1.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let goblin = scenario.probe("goblin").position();
    let fighter = scenario.entity("fighter");
    let attack = "nat20_core::action.melee_attack"
        .parse::<nat20_core::components::id::ActionId>()
        .unwrap();
    let context = ActionContext::melee_weapon(MAIN);
    let cost = systems::actions::all_actions(&scenario.engine_state, fighter)[&attack]
        .iter()
        .find(|(c, _)| c == &context)
        .expect("the Fighter's main-hand attack")
        .1
        .clone();
    let refused = systems::actions::action_usable_on_targets(
        &scenario.engine_state,
        fighter,
        &attack,
        None,
        &context,
        &cost,
        &[
            nat20_core::components::actions::targeting::TargetInstance::Point(
                [goblin.x, goblin.y + 0.5, goblin.z].into(),
            ),
        ],
        &[],
    );
    assert!(
        matches!(&refused, Err(systems::actions::ActionUsabilityError::UsabilityFunctionError(reason)) if reason.contains("swallowed")),
        "{refused:?}"
    );
}
