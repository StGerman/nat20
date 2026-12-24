//! ENG-68 parts 9 to 11: immunity to a creature's save action after a success
//! (the Mummy's Dreadful Glare: "Success: The target is immune to this mummy's
//! Dreadful Glare for 24 hours"), a creature that can't regain Hit Points and the
//! Mummy's curse (Rotting Fist: "While cursed, the target can't regain Hit Points,
//! its Hit Point maximum doesn't return to normal when finishing a Long Rest [...]
//! A creature dies and turns to dust if reduced to 0 Hit Points by this attack"),
//! and the Bearded Devil's Beard poison and infernal wound. The blocks' numbers
//! are compared in `srd_bestiary_cr_3.rs`.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::{ActionContext, ActionResultComponent, HealingResult},
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        effects::condition_immunity::ConditionImmunities,
        health::{hit_points::HitPoints, life_state::LifeState},
        id::EffectId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        saving_throw::SavingThrowKind,
        skill::Skill,
        spells::spellbook::Spellbook,
        time::{TimeMode, TimeStep, TurnBoundary},
    },
    engine::event::EventKind,
    systems::{self, time::RestKind},
    test_utils::{players::HOST, scenario::Scenario},
};

const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const WISDOM_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));
const CONSTITUTION_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));
const MEDICINE: D20CheckKind = D20CheckKind::Skill(Skill::Medicine);

const GLARE: &str = "action.monster.mummy_dreadful_glare";
const GLARE_IMMUNITY: &str = "effect.monster.mummy_dreadful_glare_immunity";
const CURSE: &str = "effect.monster.mummy_curse";
const BEARD_POISON: &str = "effect.monster.bearded_devil_beard_poison";
const WOUND: &str = "effect.monster.infernal_wound";
const STANCH: &str = "action.stanch_infernal_wound";
const FRIGHTENED: &str = "effect.condition.frightened";
const POISONED: &str = "effect.condition.poisoned";

/// A level 5 Fighter at the origin, `block` beside it as "attacker" and a
/// Cleric beside both, as the grapplers' tests stand them.
fn heroes_and(block: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .level(2)
        .position([1.0, -1.5, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", &format!("monster.{block}"))
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// A melee hit by `attacker` on `target` with the weapon in `slot`.
fn melee_hit(scenario: &mut Scenario, attacker: &str, slot: EquipmentSlot, target: &str) {
    scenario
        .probe(attacker)
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity(target)
        .perform();
}

/// `attacker`'s Dreadful Glare on `target`, whose Wisdom save comes out `save`.
fn glare(scenario: &mut Scenario, attacker: &str, target: &str, save: D20CheckOutcome) {
    scenario.probe(target).d20_force_outcome(WISDOM_SAVE, save);
    scenario
        .probe(attacker)
        .act(GLARE)
        .target_entity(target)
        .perform();
}

fn glare_fails(scenario: &mut Scenario, attacker: &str, target: &str) {
    scenario
        .probe(attacker)
        .act(GLARE)
        .target_entity(target)
        .assert_perform_fails();
}

/// The Cleric's Cure Wounds on `target`.
fn cure_wounds(scenario: &mut Scenario, target: &str) {
    scenario
        .act("cleric", "action.cure_wounds")
        .context_spell_level(1)
        .target_entity(target)
        .perform();
}

/// Each healing result the action pipeline logged.
fn healing_results(scenario: &Scenario) -> Vec<HealingResult> {
    scenario
        .event_filter()
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::ActionResult { result, .. } => Some(result.components.clone()),
            _ => None,
        })
        .flatten()
        .filter_map(|component| match component {
            ActionResultComponent::Healing(healing) => Some(healing),
            _ => None,
        })
        .collect()
}

fn hit_points(scenario: &Scenario, handle: &str) -> HitPoints {
    (*systems::helpers::get_component::<HitPoints>(
        &scenario.engine_state.world,
        scenario.entity(handle),
    ))
    .clone()
}

fn life_state(scenario: &Scenario, handle: &str) -> LifeState {
    *systems::helpers::get_component::<LifeState>(
        &scenario.engine_state.world,
        scenario.entity(handle),
    )
}

/// Passes `hours` on `handle`'s own clock, out of turns, and sweeps what expired.
fn pass_hours(scenario: &mut Scenario, handle: &str, hours: f32) {
    let entity = scenario.entity(handle);
    systems::time::set_time_mode(&mut scenario.engine_state.world, entity, TimeMode::RealTime);
    systems::time::advance_time(
        &mut scenario.engine_state,
        entity,
        TimeStep::RealTime {
            delta_seconds: hours * 60.0 * 60.0,
        },
    );
    scenario.engine_state.update(0.0);
}

/// The start of `whose` turn, as `handle`'s effects count it.
fn turn_start_of(scenario: &mut Scenario, handle: &str, whose: &str) {
    let (entity, whose) = (scenario.entity(handle), scenario.entity(whose));
    systems::time::advance_time(
        &mut scenario.engine_state,
        entity,
        TimeStep::TurnBoundary {
            entity: whose,
            boundary: TurnBoundary::Start,
        },
    );
    scenario.engine_state.update(0.0);
}

/// Gives `handle` plenty of Hit Points, so a minute of wound can't fell it.
fn sturdy(scenario: &mut Scenario, handle: &str) {
    let entity = scenario.entity(handle);
    scenario
        .engine_state
        .world
        .insert_one(entity, HitPoints::new(500))
        .unwrap();
}

#[test]
fn a_failed_save_against_the_glare_frightens_until_the_end_of_the_mummys_next_turn() {
    let mut scenario = heroes_and("mummy");
    glare(
        &mut scenario,
        "attacker",
        "fighter",
        D20CheckOutcome::Failure,
    );
    scenario
        .probe("fighter")
        .assert_effect(FRIGHTENED)
        .assert_no_effect(GLARE_IMMUNITY);
    let fighter = scenario.entity("fighter");
    let mummy = scenario.entity("attacker");
    assert!(systems::frightened::sources(&scenario.engine_state, fighter).contains(&mummy));
}

#[test]
fn a_successful_save_makes_the_target_immune_to_this_mummys_glare_for_24_hours() {
    // SRD 5.2.1, Mummy, Dreadful Glare: "Success: The target is immune to this
    // mummy's Dreadful Glare for 24 hours."
    let mut scenario = heroes_and("mummy");
    scenario
        .spawn_monster("other", "monster.mummy")
        .position([-1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    glare(
        &mut scenario,
        "attacker",
        "fighter",
        D20CheckOutcome::Success,
    );
    scenario
        .probe("fighter")
        .assert_effect(GLARE_IMMUNITY)
        .assert_no_effect(FRIGHTENED);
    // This mummy can't glare at it again, even on a later turn
    scenario.probe("attacker").end_turn();
    glare_fails(&mut scenario, "attacker", "fighter");
    // Another mummy can
    glare(&mut scenario, "other", "fighter", D20CheckOutcome::Failure);
    scenario.probe("fighter").assert_effect(FRIGHTENED);
    // 24 hours later the immunity is gone
    pass_hours(&mut scenario, "fighter", 23.0);
    scenario.probe("fighter").assert_effect(GLARE_IMMUNITY);
    pass_hours(&mut scenario, "fighter", 1.0);
    scenario.probe("fighter").assert_no_effect(GLARE_IMMUNITY);
}

#[test]
fn the_mummy_makes_two_rotting_fist_attacks_and_uses_dreadful_glare() {
    let mut scenario = heroes_and("mummy");
    sturdy(&mut scenario, "fighter");
    melee_hit(
        &mut scenario,
        "attacker",
        EquipmentSlot::MeleeMainHand,
        "fighter",
    );
    glare(
        &mut scenario,
        "attacker",
        "cleric",
        D20CheckOutcome::Failure,
    );
    melee_hit(
        &mut scenario,
        "attacker",
        EquipmentSlot::MeleeMainHand,
        "fighter",
    );
    // All three parts are made
    scenario
        .probe("attacker")
        .act("action.melee_attack")
        .context_filter(|context, _| {
            context == &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
        })
        .target_entity("fighter")
        .assert_perform_fails();
    glare_fails(&mut scenario, "attacker", "fighter");
}

#[test]
fn rotting_fist_curses_and_a_cursed_creature_regains_no_hit_points() {
    // SRD 5.2.1, Mummy, Rotting Fist: "If the target is a creature, it is cursed.
    // While cursed, the target can't regain Hit Points"
    let mut scenario = heroes_and("mummy");
    melee_hit(
        &mut scenario,
        "attacker",
        EquipmentSlot::MeleeMainHand,
        "fighter",
    );
    scenario.probe("fighter").assert_effect(CURSE);
    let before = scenario.probe("fighter").hp();
    assert!(before < scenario.probe("fighter").max_hp());
    cure_wounds(&mut scenario, "fighter");
    assert_eq!(scenario.probe("fighter").hp(), before);
    // The result keeps the roll as rolled, so a log can cite it, and says the
    // healing was prevented
    let results = healing_results(&scenario);
    assert_eq!(results.len(), 1);
    assert!(results[0].healing.total() >= 2, "{:?}", results[0]);
    assert!(results[0].prevented);
    // The curse has no end: still there hours later
    pass_hours(&mut scenario, "fighter", 48.0);
    scenario.probe("fighter").assert_effect(CURSE);
}

#[test]
fn a_cursed_creature_keeps_its_decreased_maximum_and_its_wounds_through_a_long_rest() {
    // "its Hit Point maximum doesn't return to normal when finishing a Long Rest"
    let mut scenario = heroes_and("mummy");
    melee_hit(
        &mut scenario,
        "attacker",
        EquipmentSlot::MeleeMainHand,
        "fighter",
    );
    let fighter = scenario.entity("fighter");
    {
        let mut hit_points = scenario
            .engine_state
            .world
            .get::<&mut HitPoints>(fighter)
            .unwrap();
        hit_points.reduce_max(5);
    }
    let before = hit_points(&scenario, "fighter");
    systems::time::on_rest_end(
        &mut scenario.engine_state,
        &[fighter],
        &RestKind::Long,
        None,
    );
    let after = hit_points(&scenario, "fighter");
    assert_eq!(after.max(), before.max());
    assert_eq!(after.current(), before.current());

    // Without the curse a Long Rest returns the maximum and heals up to it
    let mut scenario = heroes_and("mummy");
    let fighter = scenario.entity("fighter");
    scenario.probe("fighter").damage(10, DamageType::Slashing);
    {
        let mut hit_points = scenario
            .engine_state
            .world
            .get::<&mut HitPoints>(fighter)
            .unwrap();
        hit_points.reduce_max(5);
    }
    systems::time::on_rest_end(
        &mut scenario.engine_state,
        &[fighter],
        &RestKind::Long,
        None,
    );
    let after = hit_points(&scenario, "fighter");
    assert_eq!(after.max_reduction(), 0);
    assert_eq!(after.current(), after.max());
}

#[test]
fn a_creature_the_rotting_fist_reduces_to_0_hit_points_dies() {
    // "A creature dies and turns to dust if reduced to 0 Hit Points by this
    // attack." A hero would fall Unconscious
    let mut scenario = heroes_and("mummy");
    let hp = scenario.probe("fighter").hp();
    scenario
        .probe("fighter")
        .damage(hp - 1, DamageType::Slashing);
    melee_hit(
        &mut scenario,
        "attacker",
        EquipmentSlot::MeleeMainHand,
        "fighter",
    );
    assert_eq!(life_state(&scenario, "fighter"), LifeState::Dead);

    // Another attack's drop to 0 leaves it Unconscious, and a hit on a creature
    // already at 0 is not "reduced to 0 by this attack"
    let mut scenario = heroes_and("mummy");
    let hp = scenario.probe("fighter").hp();
    scenario.probe("fighter").damage(hp, DamageType::Slashing);
    assert!(matches!(
        life_state(&scenario, "fighter"),
        LifeState::Unconscious(_)
    ));
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(|context, _| {
            context == &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
        })
        .target_entity("fighter")
        .perform();
    assert_ne!(life_state(&scenario, "fighter"), LifeState::Dead);
}

/// The Bearded Devil's weapon slots: the Beard and the Infernal Glaive.
fn devil_slot(scenario: &Scenario, weapon: &str) -> EquipmentSlot {
    let devil = scenario.entity("attacker");
    let loadout = systems::loadout::loadout(&scenario.engine_state.world, devil);
    *EquipmentSlot::weapon_slots()
        .iter()
        .find(|slot| {
            loadout
                .weapon_in_hand(slot)
                .is_some_and(|item| item.item().name == weapon)
        })
        .unwrap()
}

#[test]
fn the_beard_poisons_until_the_start_of_the_devils_next_turn_and_blocks_healing() {
    // SRD 5.2.1, Bearded Devil, Beard: "the target has the Poisoned condition
    // until the start of the devil's next turn. Until this poison ends, the
    // target can't regain Hit Points."
    let mut scenario = heroes_and("bearded_devil");
    let beard = devil_slot(&scenario, "Beard");
    melee_hit(&mut scenario, "attacker", beard, "fighter");
    scenario
        .probe("fighter")
        .assert_effect(BEARD_POISON)
        .assert_effect(POISONED);
    let before = scenario.probe("fighter").hp();
    cure_wounds(&mut scenario, "fighter");
    assert_eq!(scenario.probe("fighter").hp(), before);
    // At the start of the devil's next turn the poison ends, and healing works
    turn_start_of(&mut scenario, "fighter", "attacker");
    scenario
        .probe("fighter")
        .assert_no_effect(BEARD_POISON)
        .assert_no_effect(POISONED);
    scenario.probe("cleric").end_turn();
    cure_wounds(&mut scenario, "fighter");
    assert!(scenario.probe("fighter").hp() > before);
}

#[test]
fn the_devil_makes_one_beard_and_one_glaive_attack() {
    let mut scenario = heroes_and("bearded_devil");
    sturdy(&mut scenario, "fighter");
    let (beard, glaive) = (
        devil_slot(&scenario, "Beard"),
        devil_slot(&scenario, "Infernal Glaive"),
    );
    scenario
        .probe("fighter")
        .d20_force_outcome(CONSTITUTION_SAVE, D20CheckOutcome::Success);
    melee_hit(&mut scenario, "attacker", glaive, "fighter");
    melee_hit(&mut scenario, "attacker", beard, "fighter");
    for slot in [beard, glaive] {
        scenario
            .probe("attacker")
            .act("action.melee_attack")
            .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
            .target_entity("fighter")
            .assert_perform_fails();
    }
}

/// A Glaive hit on the fighter, whose Constitution save comes out `save`.
fn glaive_hit(scenario: &mut Scenario, save: D20CheckOutcome) {
    let glaive = devil_slot(scenario, "Infernal Glaive");
    scenario
        .probe("fighter")
        .d20_force_outcome(CONSTITUTION_SAVE, save);
    melee_hit(scenario, "attacker", glaive, "fighter");
}

fn constitution_saves(scenario: &Scenario) -> usize {
    scenario
        .event_filter()
        .filter()
        .into_iter()
        .filter(|event| {
            matches!(&event.kind, EventKind::D20CheckPerformed { dc, .. } if dc.kind() == CONSTITUTION_SAVE)
        })
        .count()
}

fn hit_points_lost(scenario: &Scenario) -> Vec<u32> {
    scenario
        .event_filter()
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::HitPointsLost { amount, .. } => Some(*amount),
            _ => None,
        })
        .collect()
}

#[test]
fn a_failed_save_against_the_glaive_wounds_and_a_wounded_creature_makes_no_save() {
    // "If the target is a creature and doesn't already have an infernal wound, it
    // is subjected to the following effect. Constitution Saving Throw: DC 12."
    let mut scenario = heroes_and("bearded_devil");
    glaive_hit(&mut scenario, D20CheckOutcome::Success);
    scenario.probe("fighter").assert_no_effect(WOUND);
    scenario.probe("attacker").end_turn();
    glaive_hit(&mut scenario, D20CheckOutcome::Failure);
    scenario.probe("fighter").assert_effect(WOUND);
    assert_eq!(constitution_saves(&scenario), 2);
    // Already wounded: no save, one wound
    let mut scenario2 = heroes_and("bearded_devil");
    glaive_hit(&mut scenario2, D20CheckOutcome::Failure);
    scenario2.probe("attacker").end_turn();
    glaive_hit(&mut scenario2, D20CheckOutcome::Failure);
    assert_eq!(constitution_saves(&scenario2), 1);
    scenario2.probe("fighter").assert_effect_instances(WOUND, 1);
}

#[test]
fn the_wound_loses_1d10_hit_points_at_the_start_of_each_turn_for_a_minute() {
    // "While wounded, the target loses 5 (1d10) Hit Points at the start of each
    // of its turns. The wound closes after 1 minute"
    let mut scenario = heroes_and("bearded_devil");
    sturdy(&mut scenario, "fighter");
    glaive_hit(&mut scenario, D20CheckOutcome::Failure);
    let mut losses = Vec::new();
    for _ in 0..10 {
        scenario.probe("fighter").assert_effect(WOUND);
        let before = scenario.probe("fighter").hp();
        scenario.probe("fighter").end_turn();
        let lost = before - scenario.probe("fighter").hp();
        assert!((1..=10).contains(&lost), "{lost}");
        losses.push(lost);
    }
    // Ten turns are a minute: the wound has closed
    scenario.probe("fighter").assert_no_effect(WOUND);
    let before = scenario.probe("fighter").hp();
    scenario.probe("fighter").end_turn();
    assert_eq!(scenario.probe("fighter").hp(), before);
    // Hit Point loss, logged as such, not damage
    let mut logged = hit_points_lost(&scenario);
    logged.sort_unstable();
    losses.sort_unstable();
    assert_eq!(logged, losses);
    // Each loss carries the 1d10 it came from, so a log can cite the roll
    let rolls: Vec<_> = scenario
        .event_filter()
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::HitPointsLost { amount, roll, .. } => Some((*amount, roll.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(rolls.len(), 10);
    for (amount, roll) in rolls {
        let roll = roll.expect("the wound's loss carries its roll");
        assert_eq!(roll.dice().to_string(), "1d10");
        assert_eq!(roll.total(), amount);
    }
}

#[test]
fn a_spell_that_restores_hit_points_closes_the_wound_and_a_potion_does_not() {
    // "The wound closes [...] after a spell restores Hit Points to the target"
    let mut scenario = heroes_and("bearded_devil");
    glaive_hit(&mut scenario, D20CheckOutcome::Failure);
    scenario.probe("fighter").assert_effect(WOUND);
    let cleric = scenario.entity("cleric");
    systems::inventory::add_item(
        &mut scenario.engine_state.world,
        cleric,
        "item.potion_of_healing".into(),
    );
    scenario
        .act("cleric", "action.potion_of_healing")
        .target_entity("fighter")
        .perform();
    scenario.probe("fighter").assert_effect(WOUND);
    // The potion may have healed the fighter to full; a spell that restores
    // nothing leaves the wound open, so make room for the spell to heal
    scenario.probe("fighter").damage(10, DamageType::Slashing);
    cure_wounds(&mut scenario, "fighter");
    scenario.probe("fighter").assert_no_effect(WOUND);
}

#[test]
fn a_creature_within_5_feet_or_the_target_stanches_the_wound_with_dc_12_medicine() {
    // "after the target or a creature within 5 feet of it takes an action to
    // stanch the wound, doing so by succeeding on a DC 12 Wisdom (Medicine) check"
    let mut scenario = heroes_and("bearded_devil");
    // No wound, no target
    scenario
        .act("cleric", STANCH)
        .target_entity("fighter")
        .assert_perform_fails();
    glaive_hit(&mut scenario, D20CheckOutcome::Failure);
    scenario
        .probe("cleric")
        .d20_force_outcome(MEDICINE, D20CheckOutcome::Failure)
        .act(STANCH)
        .target_entity("fighter")
        .perform();
    scenario.probe("fighter").assert_effect(WOUND);
    // The target itself, on a success
    scenario
        .probe("fighter")
        .d20_force_outcome(MEDICINE, D20CheckOutcome::Success)
        .act(STANCH)
        .target_entity("fighter")
        .perform();
    scenario.probe("fighter").assert_no_effect(WOUND);
    let checks: Vec<i32> = scenario
        .event_filter()
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::D20CheckPerformed {
                dc: D20CheckDC::Skill { dc, .. },
                ..
            } => Some(dc.total()),
            _ => None,
        })
        .collect();
    assert_eq!(checks, vec![12, 12]);
}

#[test]
fn the_registry_forms_read() {
    let curse =
        nat20_core::registry::registry::EffectsRegistry::get(&EffectId::from(CURSE)).unwrap();
    assert!(curse.cant_regain_hit_points && curse.holds_hit_point_maximum);
    let wound =
        nat20_core::registry::registry::EffectsRegistry::get(&EffectId::from(WOUND)).unwrap();
    assert!(wound.ends_on_spell_healing && wound.on_turn_start.is_some());
}

#[test]
fn a_creature_that_loses_hit_points_down_to_0_loses_its_concentration() {
    // SRD 5.2.1, Concentration: "Your Concentration ends if you have the
    // Incapacitated condition or you die." A creature at 0 Hit Points is
    // Unconscious, so Incapacitated, whether damage or a loss (the infernal
    // wound) took it there (Codex review finding 21)
    let mut scenario = heroes_and("mummy");
    scenario
        .act("cleric", "action.bless")
        .context_spell_level(1)
        .target_entities(vec!["cleric"])
        .perform();
    scenario
        .probe("cleric")
        .assert_concentration("effect.spell.bless");
    let cleric = scenario.entity("cleric");
    systems::health::lose_hit_points(&mut scenario.engine_state, cleric, 1000);
    assert!(matches!(
        life_state(&scenario, "cleric"),
        LifeState::Unconscious(_)
    ));
    let concentrating =
        systems::helpers::get_component::<Spellbook>(&scenario.engine_state.world, cleric)
            .concentration_tracker()
            .is_concentrating();
    assert!(!concentrating);
    scenario
        .probe("cleric")
        .assert_no_effect("effect.spell.bless");
}

#[test]
fn the_glare_s_fear_lasts_until_the_end_of_the_mummy_s_next_turn() {
    // Codex review finding 2: "until the end of the mummy's next turn", where
    // the glare comes on the mummy's own turn, through real turn transitions
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    // Played by the test, so the mummy's turn ends when the test says
    scenario
        .spawn_monster("attacker", "monster.mummy")
        .owner(Some(HOST))
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    sturdy(&mut scenario, "fighter");
    scenario
        .encounter()
        .initiative_order(vec!["attacker", "fighter"])
        .build();
    glare(
        &mut scenario,
        "attacker",
        "fighter",
        D20CheckOutcome::Failure,
    );
    scenario.probe("fighter").assert_effect(FRIGHTENED);
    // The end of the turn it glared on is not its next turn's
    scenario.probe("attacker").end_turn();
    scenario.probe("fighter").assert_effect(FRIGHTENED);
    scenario.probe("fighter").end_turn();
    scenario.probe("fighter").assert_effect(FRIGHTENED);
    // The end of the mummy's next turn
    scenario.probe("attacker").end_turn();
    scenario.probe("fighter").assert_no_effect(FRIGHTENED);
}

/// Makes `handle` immune to the condition `word`, as a stat block lists it.
fn immune_to(scenario: &mut Scenario, handle: &str, word: &str) {
    let entity = scenario.entity(handle);
    scenario
        .engine_state
        .world
        .insert_one(entity, ConditionImmunities(vec![word.to_string()]))
        .unwrap();
}

#[test]
fn a_second_devil_s_beard_poisons_until_the_start_of_that_devil_s_next_turn() {
    // Codex review finding 14: each devil's poison lasts "until the start of
    // the devil's next turn", so a second devil's hit is its own poison
    let mut scenario = heroes_and("bearded_devil");
    scenario
        .spawn_monster("second", "monster.bearded_devil")
        .position([-1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario.probe("fighter").damage(10, DamageType::Slashing);
    let beard = devil_slot(&scenario, "Beard");
    melee_hit(&mut scenario, "attacker", beard, "fighter");
    melee_hit(&mut scenario, "second", beard, "fighter");
    // The first devil's turn starts: its poison ends, the second's holds
    turn_start_of(&mut scenario, "fighter", "attacker");
    scenario
        .probe("fighter")
        .assert_effect(BEARD_POISON)
        .assert_effect(POISONED);
    let before = scenario.probe("fighter").hp();
    cure_wounds(&mut scenario, "fighter");
    assert_eq!(scenario.probe("fighter").hp(), before);
    // The second devil's turn starts: no poison is left, and healing works
    turn_start_of(&mut scenario, "fighter", "second");
    scenario
        .probe("fighter")
        .assert_no_effect(BEARD_POISON)
        .assert_no_effect(POISONED);
    scenario.probe("cleric").end_turn();
    cure_wounds(&mut scenario, "fighter");
    assert!(scenario.probe("fighter").hp() > before);
}

#[test]
fn a_creature_immune_to_poisoned_gets_no_beard_poison_and_regains_hit_points() {
    // Codex review finding 17: "Until this poison ends, the target can't regain
    // Hit Points": with no poison there is nothing to end
    let mut scenario = heroes_and("bearded_devil");
    immune_to(&mut scenario, "fighter", "poisoned");
    scenario.probe("fighter").damage(10, DamageType::Slashing);
    let beard = devil_slot(&scenario, "Beard");
    melee_hit(&mut scenario, "attacker", beard, "fighter");
    scenario
        .probe("fighter")
        .assert_no_effect(BEARD_POISON)
        .assert_no_effect(POISONED);
    let before = scenario.probe("fighter").hp();
    cure_wounds(&mut scenario, "fighter");
    assert!(scenario.probe("fighter").hp() > before);
}

#[test]
fn ending_the_beard_s_poisoned_condition_ends_its_hold_on_healing() {
    // The poison is the Poisoned condition: when something ends that condition
    // (Lesser Restoration), the hold on healing goes with it
    let mut scenario = heroes_and("bearded_devil");
    scenario.probe("fighter").damage(10, DamageType::Slashing);
    let beard = devil_slot(&scenario, "Beard");
    melee_hit(&mut scenario, "attacker", beard, "fighter");
    let fighter = scenario.entity("fighter");
    systems::effects::end_condition(&mut scenario.engine_state, fighter, &POISONED.into());
    scenario
        .probe("fighter")
        .assert_no_effect(BEARD_POISON)
        .assert_no_effect(POISONED);
    let before = scenario.probe("fighter").hp();
    cure_wounds(&mut scenario, "fighter");
    assert!(scenario.probe("fighter").hp() > before);
}

#[test]
fn a_healing_spell_that_restores_no_hit_points_leaves_the_wound_open() {
    // Codex review finding 24: the wound closes "after a spell restores Hit
    // Points to the target"; on a creature at its maximum it restores none
    let mut scenario = heroes_and("bearded_devil");
    glaive_hit(&mut scenario, D20CheckOutcome::Failure);
    scenario.probe("fighter").assert_effect(WOUND);
    let fighter = scenario.entity("fighter");
    let max = scenario.probe("fighter").max_hp();
    scenario
        .engine_state
        .world
        .insert_one(fighter, HitPoints::new(max))
        .unwrap();
    cure_wounds(&mut scenario, "fighter");
    scenario.probe("fighter").assert_effect(WOUND);
    // Hurt again, the same spell restores some and closes it
    scenario.probe("fighter").damage(5, DamageType::Slashing);
    scenario.probe("cleric").end_turn();
    cure_wounds(&mut scenario, "fighter");
    scenario.probe("fighter").assert_no_effect(WOUND);
}

#[test]
fn a_blinded_mummy_cannot_use_its_glare() {
    // Review finding 3 on core #149. SRD 5.2.1, Mummy, Dreadful Glare: "one
    // creature the mummy can see within 60 feet"
    let mut scenario = heroes_and("mummy");
    scenario
        .probe("attacker")
        .apply_effect("effect.condition.blinded");
    glare_fails(&mut scenario, "attacker", "fighter");
    scenario.probe("fighter").assert_no_effect(FRIGHTENED);
}

#[test]
fn every_monster_action_on_a_creature_it_can_see_asks_that_it_sees_it() {
    // Review finding 3's audit: each monster save action whose SRD text takes
    // "one [...] creature the <monster> can see" has the seen_by_actor filter
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../assets/registries/actions/monster");
    let mut missing = Vec::new();
    let mut checked = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let action: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let description = action["description"].as_str().unwrap_or_default();
        let one_it_sees = description.split(". ").next().is_some_and(|clause| {
            clause.starts_with(char::is_alphabetic)
                && clause.contains(" one ")
                && clause.contains("creature the ")
                && clause.contains(" can see")
        });
        if !one_it_sees {
            continue;
        }
        checked += 1;
        let filters = action["targeting"]["allowed_targets"].as_array().unwrap();
        if !filters
            .iter()
            .any(|filter| filter["tag"] == "seen_by_actor")
        {
            missing.push(path.file_name().unwrap().to_string_lossy().to_string());
        }
    }
    assert!(checked >= 9, "{checked}");
    assert!(missing.is_empty(), "{missing:?}");
}
