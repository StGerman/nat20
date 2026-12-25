//! The weapon the Attack action lets a creature draw or stow with each attack (SRD 5.2.1,
//! Attack; nat20-table API-97).

use nat20_core::{
    components::{
        actions::action::ActionContext, id::ActionId, items::equipment::slots::EquipmentSlot,
        time::TimeMode,
    },
    systems::{self, weapon_change},
    test_utils::scenario::{Operator, Scenario},
};

const MAIN: EquipmentSlot = EquipmentSlot::MeleeMainHand;

/// A Fighter of `level` with a Longsword in hand, on its turn
fn fighter(level: u8) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", "hero.fighter")
        .level(level)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("hero")
        .unequip(&MAIN)
        .equip("item.longsword");
    scenario
}

fn attack(scenario: &mut Scenario) {
    scenario
        .probe("hero")
        .act("action.melee_attack")
        .context_filter(|context, _| context == &ActionContext::melee_weapon(MAIN))
        .target_point([1.0, 0.0, 0.0])
        .perform();
}

fn available(scenario: &Scenario) -> bool {
    weapon_change::available(&scenario.engine_state.world, scenario.entity("hero"))
}

fn take(scenario: &mut Scenario) -> bool {
    let hero = scenario.entity("hero");
    weapon_change::take(&mut scenario.engine_state.world, hero)
}

fn offered(scenario: &Scenario, action: &str) -> bool {
    systems::actions::available_actions(&scenario.engine_state, scenario.entity("hero"))
        .contains_key(&ActionId::new("nat20_core", action))
}

#[test]
fn a_change_after_the_attack_is_made_once() {
    let mut scenario = fighter(1);
    attack(&mut scenario);
    let hero = scenario.entity("hero");
    assert!(weapon_change::is_earned(&scenario.engine_state.world, hero));
    assert!(take(&mut scenario));
    assert!(!available(&scenario), "one weapon per attack");
    assert!(!take(&mut scenario));
}

#[test]
fn a_change_before_the_attack_gives_that_attack_the_action() {
    let mut scenario = fighter(1);
    assert!(offered(&scenario, "action.dash"));
    assert!(take(&mut scenario));
    assert!(
        !available(&scenario),
        "a second change needs a second attack"
    );
    assert!(
        !offered(&scenario, "action.dash"),
        "the Action is the attack's"
    );
    assert!(offered(&scenario, "action.melee_attack"));
    let hero = scenario.entity("hero");
    assert!(weapon_change::is_owed(&scenario.engine_state.world, hero));

    attack(&mut scenario);
    scenario
        .probe("hero")
        .assert_resource("resource.action", Operator::Equal(0));
    assert!(
        !available(&scenario),
        "before or after the attack, not both"
    );
}

#[test]
fn extra_attack_gives_a_change_with_each_attack() {
    let mut scenario = fighter(5);
    assert!(take(&mut scenario), "before the first attack");
    attack(&mut scenario);
    assert!(take(&mut scenario), "before the second attack");
    assert!(!available(&scenario));
    attack(&mut scenario);
    assert!(!available(&scenario));

    let mut scenario = fighter(5);
    attack(&mut scenario);
    attack(&mut scenario);
    assert!(take(&mut scenario), "after the first attack");
    assert!(take(&mut scenario), "after the second attack");
    assert!(!available(&scenario));
}

#[test]
fn another_action_leaves_no_change() {
    let mut scenario = fighter(1);
    scenario.probe("hero").act("action.dodge").perform();
    assert!(!available(&scenario));
}

#[test]
fn what_is_left_or_owed_lapses_at_the_next_turn() {
    let mut scenario = fighter(1);
    assert!(take(&mut scenario));
    scenario.probe("hero").end_turn();
    assert!(
        offered(&scenario, "action.dash"),
        "nothing is owed any more"
    );

    attack(&mut scenario);
    scenario.probe("hero").end_turn();
    let hero = scenario.entity("hero");
    assert!(!weapon_change::is_earned(
        &scenario.engine_state.world,
        hero
    ));
}

#[test]
fn a_monster_does_what_its_stat_block_says() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .spawn();
    assert!(!weapon_change::available(
        &scenario.engine_state.world,
        scenario.entity("goblin")
    ));
}
