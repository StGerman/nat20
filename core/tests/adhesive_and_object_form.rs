//! The Mimic's rules (ENG-68 part 21): escape checks at Disadvantage on a
//! grapple (Pseudopod and Adhesive), a weapon `against` clause that changes the
//! damage against a creature the attacker grapples (Bite), a shape-shift into an
//! object form that keeps the mimic's size (Shape-Shift), and Adhesive in that
//! form: a creature that hits the mimic in melee sticks to it, Grappled.

extern crate nat20_core;

use nat20_core::{
    components::{
        actions::action::ActionContext,
        d20::{D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageRollResult, DamageType},
        effects::{adhesive::AdhesiveDefinition, grapple::GrappleTemplate},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::{ModifierKindResult, ModifierSource},
        skill::Skill,
        species::CreatureSize,
        time::TimeMode,
    },
    engine::event::EventKind,
    registry::serialize::item::WeaponTargetClauseDefinition,
    systems,
    test_utils::scenario::Scenario,
};
use serde_json::json;

const GRAPPLED: &str = "effect.condition.grappled";
const OBJECT_FORM: &str = "effect.monster.mimic_object_form";
const SHAPE_SHIFT: &str = "action.monster.mimic_shape_shift";
const TRUE_FORM: &str = "action.monster.mimic_true_form";
const ESCAPE: &str = "action.escape";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
/// The Fighter is a Champion, whose Remarkable Athlete gives its Athletics
/// checks Advantage, so it escapes with Acrobatics.
const ACROBATICS: D20CheckKind = D20CheckKind::Skill(Skill::Acrobatics);

/// The Bite is the block's first weapon, the Pseudopod its second.
const BITE: EquipmentSlot = EquipmentSlot::MeleeMainHand;
const PSEUDOPOD: EquipmentSlot = EquipmentSlot::MeleeOffHand;

/// A level 5 Fighter at the origin and `monster` beside it as "attacker".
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

/// A hit by `actor` on `target` with the weapon in `slot`.
fn hit(scenario: &mut Scenario, actor: &str, target: &str, slot: EquipmentSlot) {
    scenario
        .probe(actor)
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity(target)
        .perform();
}

/// The roll mode of the last Escape check, after the fighter tries to escape.
fn escape_roll_mode(scenario: &mut Scenario) -> RollMode {
    scenario
        .probe("fighter")
        .d20_force_outcome(ACROBATICS, D20CheckOutcome::Failure)
        .act(ESCAPE)
        .variant("variant.escape.acrobatics")
        .target_grappler()
        .perform();
    let fighter = scenario.entity("fighter");
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .rev()
        .find_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { actor, result, .. }
                if actor.id() == fighter && result.check.kind() == &ACROBATICS =>
            {
                Some(result.check.advantage_tracker().roll_mode())
            }
            _ => None,
        })
        .expect("an Escape check")
}

fn grappled_by_attacker(scenario: &Scenario) -> bool {
    systems::grapple::grapplers(&scenario.engine_state, scenario.entity("fighter"))
        .contains(&scenario.entity("attacker"))
}

/// The attacker's last damage roll.
fn last_damage(scenario: &Scenario) -> DamageRollResult {
    let attacker = scenario.entity("attacker");
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .rev()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollPerformed { actor, result } if actor.id() == attacker => {
                Some(result.clone())
            }
            _ => None,
        })
        .expect("a damage roll")
}

/// How many dice of each type the roll's base parts rolled.
fn dice(result: &DamageRollResult) -> Vec<(DamageType, u32)> {
    result
        .components
        .iter()
        .filter_map(|component| {
            let dice = component.result.values().find_map(|kind| match kind {
                ModifierKindResult::Dice(dice) => Some(dice.dice().num_dice),
                _ => None,
            })?;
            Some((component.damage_type, dice))
        })
        .collect()
}

fn bite_mode(scenario: &mut Scenario) -> RollMode {
    scenario
        .probe("attacker")
        .preview_attack_roll("fighter", "action.melee_attack", BITE)
        .advantage_tracker()
        .roll_mode()
}

#[test]
fn the_pseudopod_grapples_and_escape_checks_have_disadvantage() {
    // SRD 5.2.1, Mimic, Pseudopod: "If the target is a Large or smaller
    // creature, it has the Grappled condition (escape DC 13). Ability checks
    // made to escape this grapple have Disadvantage."
    let mut scenario = fighter_and("monster.mimic");
    hit(&mut scenario, "attacker", "fighter", PSEUDOPOD);
    assert!(grappled_by_attacker(&scenario));
    assert_eq!(escape_roll_mode(&mut scenario), RollMode::Disadvantage);
    assert!(grappled_by_attacker(&scenario));

    // Another grapple's escape is a plain check (the Ankheg's Bite)
    let mut scenario = fighter_and("monster.ankheg");
    hit(&mut scenario, "attacker", "fighter", BITE);
    assert!(grappled_by_attacker(&scenario));
    assert_eq!(escape_roll_mode(&mut scenario), RollMode::Normal);
}

#[test]
fn the_bite_has_advantage_and_2d8_piercing_against_a_creature_the_mimic_grapples() {
    // SRD 5.2.1, Mimic, Bite: "+5 (with Advantage if the target is Grappled by
    // the mimic) [...] 7 (1d8 + 3) Piercing damage—or 12 (2d8 + 3) Piercing
    // damage if the target is Grappled by the mimic—plus 4 (1d8) Acid damage."
    let mut scenario = fighter_and("monster.mimic");
    assert_eq!(bite_mode(&mut scenario), RollMode::Normal);
    hit(&mut scenario, "attacker", "fighter", BITE);
    let free = last_damage(&scenario);
    assert_eq!(
        dice(&free),
        vec![(DamageType::Piercing, 1), (DamageType::Acid, 1)]
    );
    assert!(
        free.components[0]
            .result
            .contains_key(&ModifierSource::Ability(
                nat20_core::components::ability::Ability::Strength
            ))
    );

    scenario.probe("attacker").end_turn();
    hit(&mut scenario, "attacker", "fighter", PSEUDOPOD);
    assert!(grappled_by_attacker(&scenario));
    assert_eq!(bite_mode(&mut scenario), RollMode::Advantage);
    scenario.probe("attacker").end_turn();
    hit(&mut scenario, "attacker", "fighter", BITE);
    let held = last_damage(&scenario);
    assert_eq!(
        dice(&held),
        vec![(DamageType::Piercing, 2), (DamageType::Acid, 1)]
    );
    // The 2d8 stand in for the 1d8 and keep the Strength modifier (+3)
    assert!(
        held.components[0]
            .result
            .contains_key(&ModifierSource::Ability(
                nat20_core::components::ability::Ability::Strength
            ))
    );
}

#[test]
fn shape_shift_takes_an_object_form_of_the_same_size_until_it_returns() {
    // SRD 5.2.1, Mimic, Shape-Shift (Bonus Action): "The mimic shape-shifts to
    // resemble a Medium or Small object while retaining its game statistics,
    // or it returns to its true blob form."
    let mut scenario = fighter_and("monster.mimic");
    let size = |scenario: &mut Scenario| {
        let mut size = None;
        scenario
            .probe("attacker")
            .component::<CreatureSize>(|s| size = Some(s.clone()));
        size.unwrap()
    };
    scenario.act("attacker", TRUE_FORM).assert_perform_fails();
    scenario.act("attacker", SHAPE_SHIFT).perform();
    assert!(scenario.probe("attacker").has_effect(OBJECT_FORM));
    assert_eq!(size(&mut scenario), CreatureSize::Medium);
    // A Bonus Action: the Action is left
    assert_eq!(scenario.probe("attacker").resource("resource.action"), 1);
    scenario.probe("attacker").end_turn();
    scenario.act("attacker", SHAPE_SHIFT).assert_perform_fails();
    scenario.act("attacker", TRUE_FORM).perform();
    assert!(!scenario.probe("attacker").has_effect(OBJECT_FORM));
    assert_eq!(size(&mut scenario), CreatureSize::Medium);
}

#[test]
fn in_object_form_a_creature_that_hits_the_mimic_in_melee_is_grappled() {
    // SRD 5.2.1, Mimic, Adhesive (Object Form Only): "The mimic adheres to
    // anything that touches it. A Huge or smaller creature adhered to the mimic
    // has the Grappled condition (escape DC 13). Ability checks made to escape
    // this grapple have Disadvantage."
    let mut scenario = fighter_and("monster.mimic");
    // In its true blob form nothing sticks
    hit(
        &mut scenario,
        "fighter",
        "attacker",
        EquipmentSlot::MeleeMainHand,
    );
    assert!(!grappled_by_attacker(&scenario));
    scenario.probe("fighter").end_turn();

    scenario.act("attacker", SHAPE_SHIFT).perform();
    hit(
        &mut scenario,
        "fighter",
        "attacker",
        EquipmentSlot::MeleeMainHand,
    );
    assert!(grappled_by_attacker(&scenario));
    let fighter = scenario.entity("fighter");
    assert_eq!(
        systems::grapple::escape_dc(&scenario.engine_state, fighter),
        Some(13)
    );
    scenario.probe("fighter").end_turn();
    assert_eq!(escape_roll_mode(&mut scenario), RollMode::Disadvantage);
    assert!(scenario.probe("fighter").has_effect(GRAPPLED));
}

#[test]
fn adhesive_lets_go_when_the_mimic_returns_to_its_true_form() {
    // SRD 5.2.1, Mimic: "Adhesive (Object Form Only)". Codex review 30: the
    // Adhesive grapple outlived the object form.
    let mut scenario = fighter_and("monster.mimic");
    scenario.act("attacker", SHAPE_SHIFT).perform();
    hit(
        &mut scenario,
        "fighter",
        "attacker",
        EquipmentSlot::MeleeMainHand,
    );
    assert!(grappled_by_attacker(&scenario));
    scenario.probe("attacker").end_turn();
    scenario.act("attacker", TRUE_FORM).perform();
    assert!(!grappled_by_attacker(&scenario));
    scenario.probe("fighter").assert_no_effect(GRAPPLED);

    // A Pseudopod grapple is its own, and holds on through a change of form
    scenario.probe("attacker").end_turn();
    hit(&mut scenario, "attacker", "fighter", PSEUDOPOD);
    assert!(grappled_by_attacker(&scenario));
    scenario.act("attacker", SHAPE_SHIFT).perform();
    scenario.probe("attacker").end_turn();
    scenario.act("attacker", TRUE_FORM).perform();
    assert!(grappled_by_attacker(&scenario));
}

#[test]
fn the_registry_forms_read() {
    let clause: WeaponTargetClauseDefinition = serde_json::from_value(json!({
        "target": {
            "condition": "nat20_core::effect.condition.grappled",
            "by_actor": true
        },
        "advantage": true,
        "damage": {"dice": "2d8", "damage_type": "piercing", "replaces": true}
    }))
    .unwrap();
    let damage = clause.damage.unwrap();
    assert!(damage.replaces && damage.dice.num_dice == 2);

    let grapple: GrappleTemplate =
        serde_json::from_value(json!({"escape_dc": 13, "escape_disadvantage": true})).unwrap();
    assert!(grapple.escape_disadvantage);
    let plain: GrappleTemplate = serde_json::from_value(json!({"escape_dc": 11})).unwrap();
    assert!(!plain.escape_disadvantage);

    let adhesive: AdhesiveDefinition = serde_json::from_value(json!({
        "max_size": "huge",
        "grapple": {"escape_dc": 13, "escape_disadvantage": true}
    }))
    .unwrap();
    assert_eq!(adhesive.max_size, CreatureSize::Huge);
}
