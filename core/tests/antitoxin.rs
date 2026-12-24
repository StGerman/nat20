//! Antitoxin (SRD 5.2.1, Equipment, Adventuring Gear): "As a Bonus Action, you
//! can drink a vial of Antitoxin to gain Advantage on saving throws to avoid or
//! end the Poisoned condition for 1 hour." A saving throw knows the effects its
//! failure lays, or that it would end, so Advantage "to avoid or end the Poisoned
//! condition" finds them: a save action's effect (the Dretch's Fetid Cloud), an
//! attack rider's (the Death Dog's Bite), the repeated save of an effect laid
//! (the Chuul's Paralyzing Tentacles), each with Poisoned among its children.
//! Dwarven Resilience reads the same way.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionContext,
        d20::{D20Check, D20CheckKind, D20CheckOutcome, RollMode},
        damage::AttackSource,
        id::EffectId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        saving_throw::{SaveAgainst, SavingThrowKind},
        time::TimeMode,
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::{Operator, Scenario},
};

const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const CON_SAVE: SavingThrowKind = SavingThrowKind::Ability(Ability::Constitution);
const CONSTITUTION_SAVE: D20CheckKind = D20CheckKind::SavingThrow(CON_SAVE);

const DRINK: &str = "action.item.drink_antitoxin";
const ANTITOXIN: &str = "effect.item.antitoxin";
const FETID_CLOUD: &str = "action.monster.dretch_fetid_cloud";
const TENTACLES: &str = "action.monster.chuul_paralyzing_tentacles";

/// A level 5 Fighter at the origin carrying a vial of Antitoxin, and `block` beside
/// it as "attacker", both in a fight.
fn fighter_and(block: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", &format!("monster.{block}"))
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario.probe("fighter").give_item("item.antitoxin");
    scenario
}

fn drink(scenario: &mut Scenario) {
    scenario.probe("fighter").act(DRINK).perform();
    scenario.update(5.0);
}

/// The roll mode of each Constitution saving throw the fighter made, oldest first.
fn save_modes(scenario: &Scenario) -> Vec<RollMode> {
    scenario
        .event_filter()
        .actor("fighter")
        .filter()
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { result, .. }
                if result.check.kind() == &CONSTITUTION_SAVE =>
            {
                Some(result.advantage_tracker().roll_mode())
            }
            _ => None,
        })
        .rev()
        .collect()
}

fn melee_hit(scenario: &mut Scenario, slot: EquipmentSlot) {
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_entity("fighter")
        .perform();
}

#[test]
fn drinking_it_is_a_bonus_action_that_uses_up_the_vial() {
    let mut scenario = fighter_and("goblin_warrior");
    drink(&mut scenario);
    scenario
        .probe("fighter")
        .assert_effect(ANTITOXIN)
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource("resource.action", Operator::Equal(1));
    let left = systems::inventory::item_count(
        &scenario.engine_state.world,
        scenario.entity("fighter"),
        &nat20_core::components::id::ItemId::new("nat20_core", "item.antitoxin"),
    );
    assert_eq!(left, 0);
}

#[test]
fn it_gives_advantage_on_the_save_against_a_poisoning_action() {
    // The Dretch's Fetid Cloud: a Constitution save, Poisoned on a failure. Once
    // a day, so one dretch breathes on a fighter who hasn't drunk and another on
    // one who has
    for (drunk, mode) in [(false, RollMode::Normal), (true, RollMode::Advantage)] {
        let mut scenario = fighter_and("dretch");
        if drunk {
            drink(&mut scenario);
        }
        scenario
            .probe("attacker")
            .act(FETID_CLOUD)
            .target_point([0.0, 0.0, 0.0])
            .perform();
        assert_eq!(save_modes(&scenario), vec![mode]);
    }
}

#[test]
fn it_gives_advantage_on_the_save_against_a_poisoning_bite() {
    // The Death Dog's Bite: "Constitution Saving Throw: DC 12. First Failure: The
    // target has the Poisoned condition." An attack rider's save
    let mut scenario = fighter_and("death_dog");
    let bite = |scenario: &mut Scenario| {
        scenario
            .probe("fighter")
            .d20_force_outcome(CONSTITUTION_SAVE, D20CheckOutcome::Success);
        melee_hit(scenario, EquipmentSlot::MeleeMainHand);
        scenario.probe("attacker").end_turn();
    };
    bite(&mut scenario);
    drink(&mut scenario);
    bite(&mut scenario);
    let modes = save_modes(&scenario);
    assert_eq!(modes, vec![RollMode::Normal, RollMode::Advantage]);
}

#[test]
fn it_gives_advantage_on_the_repeated_save_that_would_end_it() {
    // The Chuul's Paralyzing Tentacles: Poisoned (and Paralyzed while so), the
    // save repeated at the end of each of the target's turns
    let mut scenario = fighter_and("chuul");
    melee_hit(&mut scenario, EquipmentSlot::MeleeMainHand);
    scenario
        .probe("fighter")
        .d20_force_outcome(CONSTITUTION_SAVE, D20CheckOutcome::Failure);
    scenario
        .probe("attacker")
        .act(TENTACLES)
        .target_entity("fighter")
        .perform();
    scenario
        .probe("fighter")
        .assert_effect("effect.condition.poisoned");
    // Paralyzed, the fighter can't drink: a companion pours it for them in the
    // fiction; here the effect is laid as the drink lays it
    let fighter = scenario.entity("fighter");
    systems::effects::add_permanent_effect(
        &mut scenario.engine_state,
        fighter,
        EffectId::new("nat20_core", ANTITOXIN),
        &ModifierSource::Base,
        None,
    );
    scenario
        .probe("fighter")
        .d20_force_outcome(CONSTITUTION_SAVE, D20CheckOutcome::Success)
        .end_turn();
    scenario
        .probe("fighter")
        .assert_no_effect("effect.condition.poisoned");
    let modes = save_modes(&scenario);
    assert_eq!(modes, vec![RollMode::Normal, RollMode::Advantage]);
}

#[test]
fn a_save_against_no_poison_has_no_advantage() {
    // A plain Constitution save that guards against nothing, and one against
    // another condition
    let mut check = D20Check::new(CONSTITUTION_SAVE, None);
    assert!(!SaveAgainst::Poisoned.matches(&check));
    check.add_guards([EffectId::new("nat20_core", "effect.condition.paralyzed")]);
    assert!(!SaveAgainst::Poisoned.matches(&check));
    check.add_guards([EffectId::new(
        "nat20_core",
        "effect.monster.chuul_paralyzing_tentacles",
    )]);
    assert!(SaveAgainst::Poisoned.matches(&check));
    assert!(!SaveAgainst::Charmed.matches(&check));
    check.add_guards([EffectId::new("nat20_core", "effect.condition.charmed")]);
    assert!(SaveAgainst::Charmed.matches(&check));
}

#[test]
fn dwarven_resilience_gives_advantage_on_the_same_saves() {
    // SRD 5.2.1, Dwarf, Dwarven Resilience: "You also have Advantage on saving
    // throws you make to avoid or end the Poisoned condition."
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", "monster.dretch")
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let fighter = scenario.entity("fighter");
    systems::effects::add_permanent_effect(
        &mut scenario.engine_state,
        fighter,
        EffectId::new("nat20_core", "effect.dwarf.dwarven_resilience"),
        &ModifierSource::Base,
        None,
    );
    scenario
        .probe("attacker")
        .act(FETID_CLOUD)
        .target_point([0.0, 0.0, 0.0])
        .perform();
    assert_eq!(save_modes(&scenario), vec![RollMode::Advantage]);
}
