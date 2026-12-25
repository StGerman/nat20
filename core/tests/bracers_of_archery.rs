//! Bracers of Archery (SRD 5.2.1, Magic Items): proficiency with the Longbow
//! and Shortbow (`weapon_proficiency`), and +2 to damage rolls made with them
//! (`pre_damage_roll` `weapons`). A magic bow counts as its base.

use nat20_core::{
    components::{
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageRollResult},
        id::{EffectId, ItemId},
        items::equipment::weapon::WeaponKind,
        modifier::ModifierSource,
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::Scenario,
};

const BRACERS: &str = "item.bracers_of_archery";

/// A level 1 Wizard (trained with Simple weapons only) holding `weapon`, with
/// the bracers in the pack, attuned to them or not, and a goblin to shoot at
fn wizard_with(weapon: &str, attuned: bool) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([6.0, 0.0, 0.0], true)
        .spawn();
    scenario.probe("wizard").give_item(BRACERS);
    scenario.probe("wizard").equip(weapon);
    let wizard = scenario.entity("wizard");
    systems::attunement::sync_carried(&mut scenario.engine_state, wizard);
    if attuned {
        systems::attunement::attune(&mut scenario.engine_state, wizard, &ItemId::from(BRACERS))
            .unwrap();
    }
    scenario
}

/// The wizard attacks the goblin once with a sure hit; the attack's
/// proficiency and its damage roll
fn hit(scenario: &mut Scenario, kind: WeaponKind) -> (bool, DamageRollResult) {
    let action = match kind {
        WeaponKind::Ranged => "action.ranged_attack",
        _ => "action.melee_attack",
    };
    let wizard = scenario.entity("wizard");
    let attack = D20CheckKind::AttackRoll(AttackSource::Weapon(kind));
    scenario
        .probe("wizard")
        .d20_force_outcome(attack.clone(), D20CheckOutcome::Success);
    scenario
        .probe("wizard")
        .act(action)
        .context_filter(|context, _cost| context.is_weapon_attack())
        .target_entity("goblin")
        .perform();
    let events = &scenario.engine_state.event_log.events;
    let proficient = events
        .iter()
        .find_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { actor, result, .. }
                if actor.id() == wizard && result.check.kind() == &attack =>
            {
                Some(result.check.proficiency().is_some())
            }
            _ => None,
        })
        .expect("the wizard's attack roll");
    let damage = events
        .iter()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollPerformed { actor, result } if actor.id() == wizard => {
                Some(result.clone())
            }
            _ => None,
        })
        .expect("the wizard's damage roll");
    (proficient, damage)
}

fn bracers_bonus(damage: &DamageRollResult) -> bool {
    let source = ModifierSource::Effect(EffectId::from("effect.item.bracers_of_archery"));
    damage.components[0]
        .result
        .clone()
        .iter_mut()
        .any(|(from, _)| *from == source)
}

#[test]
fn the_bracers_train_a_wizard_with_the_longbow_once_attuned() {
    let (proficient, damage) = hit(&mut wizard_with("item.longbow", false), WeaponKind::Ranged);
    assert!(!proficient);
    assert!(!bracers_bonus(&damage));

    let (proficient, damage) = hit(&mut wizard_with("item.longbow", true), WeaponKind::Ranged);
    assert!(proficient);
    assert!(bracers_bonus(&damage));
}

#[test]
fn a_magic_longbow_counts_as_a_longbow_for_the_bracers() {
    let (proficient, damage) = hit(
        &mut wizard_with("item.longbow_plus_1", true),
        WeaponKind::Ranged,
    );
    assert!(proficient);
    assert!(bracers_bonus(&damage));
}

#[test]
fn the_bracers_add_nothing_to_other_weapons() {
    let (_, damage) = hit(
        &mut wizard_with("item.light_crossbow", true),
        WeaponKind::Ranged,
    );
    assert!(!bracers_bonus(&damage));
}
