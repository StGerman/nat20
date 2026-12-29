//! SRD 5.2.1, Adventuring Gear, Torch: "When you take the Attack action, you can attack
//! with the Torch, using it as a Simple Melee weapon. On a hit, the target takes 1 Fire
//! damage." (nat20-table's design what-never-worked, rule F1)

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::AttackSource,
        id::ItemId,
        items::equipment::weapon::WeaponKind,
        modifier::{Modifiable, ModifierSource},
        proficiency::ProficiencyLevel,
    },
    systems::{self, actions::ActionUsabilityError},
    test_utils::scenario::{Operator, Scenario},
};

const STRIKE: &str = "action.item.strike_with_torch";
const LIGHT: &str = "action.item.light_torch";
const MELEE: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

/// A fighter, whose pack holds ten Torches, beside a zombie
fn fighter_and_zombie() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("zombie", "monster.zombie")
        .position([1.5, 0.0, 0.0], true)
        .spawn();
    scenario
}

fn strike(scenario: &mut Scenario, outcome: D20CheckOutcome) -> u32 {
    let before = scenario.probe("zombie").hp();
    scenario.probe("fighter").d20_force_outcome(MELEE, outcome);
    scenario
        .act("fighter", STRIKE)
        .target_entity("zombie")
        .perform();
    scenario.update(2.0);
    before - scenario.probe("zombie").hp()
}

#[test]
fn a_lit_torch_strikes_for_1_fire_damage_and_costs_the_action() {
    let mut scenario = fighter_and_zombie();
    scenario.act("fighter", LIGHT).perform();

    assert_eq!(strike(&mut scenario, D20CheckOutcome::Success), 1);
    scenario
        .probe("fighter")
        .assert_resource("resource.action", Operator::Equal(0))
        .assert_effect("effect.light.torch");
    // Fire alone sets nobody burning (rule F3)
    scenario.probe("zombie").assert_no_effect("effect.burning");
}

#[test]
fn a_miss_deals_nothing() {
    let mut scenario = fighter_and_zombie();
    scenario.act("fighter", LIGHT).perform();
    assert_eq!(strike(&mut scenario, D20CheckOutcome::Failure), 0);
}

#[test]
fn an_unlit_torch_lists_the_strike_and_says_why_it_can_t() {
    let mut scenario = fighter_and_zombie();
    let zombie = scenario.target("zombie");
    scenario
        .probe("fighter")
        .assert_has_action(STRIKE)
        .assert_action_unavailable(STRIKE);
    assert_eq!(
        scenario.probe("fighter").usable_on(STRIKE, zombie),
        Err(ActionUsabilityError::UsabilityFunctionError(
            "the Torch is not lit".to_string()
        ))
    );
}

#[test]
fn a_creature_with_no_torch_has_no_strike() {
    let mut scenario = fighter_and_zombie();
    scenario.probe("zombie").assert_no_action(STRIKE);
}

#[test]
fn the_last_torch_strikes_while_it_burns() {
    let mut scenario = fighter_and_zombie();
    let fighter = scenario.entity("fighter");
    let torch = ItemId::new("nat20_core", "item.torch");
    while systems::inventory::item_count(&scenario.engine_state.world, fighter, &torch) > 1 {
        systems::inventory::use_up_item(&mut scenario.engine_state.world, fighter, &torch);
    }
    scenario.act("fighter", LIGHT).perform();
    scenario.probe("fighter").assert_action_available(STRIKE);

    systems::effects::remove_effects_by_id(
        &mut scenario.engine_state,
        fighter,
        &"effect.light.torch".into(),
    );
    scenario.probe("fighter").assert_no_action(STRIKE);
}

#[test]
fn a_lit_torch_with_more_in_the_pack_is_one_way_to_strike() {
    let mut scenario = fighter_and_zombie();
    scenario.act("fighter", LIGHT).perform();
    let fighter = scenario.entity("fighter");
    let actions = systems::actions::available_actions(&scenario.engine_state, fighter);
    assert_eq!(actions[&STRIKE.into()].len(), 1);
}

#[test]
fn the_attack_roll_is_strength_and_simple_weapon_proficiency() {
    let scenario = fighter_and_zombie();
    let fighter = scenario.entity("fighter");
    let state = &scenario.engine_state;
    let (_, roll) = systems::loadout::loadout(&state.world, fighter)
        .simple_melee_attack_roll(&state.world, fighter);
    let strength = systems::helpers::get_component::<
        nat20_core::components::ability::AbilityScoreMap,
    >(&state.world, fighter)
    .ability_modifier(&Ability::Strength)
    .total();
    assert_eq!(
        roll.modifiers()
            .get(&ModifierSource::Ability(Ability::Strength)),
        Some(&strength.into())
    );
    assert_eq!(
        roll.proficiency().map(|proficiency| *proficiency.level()),
        Some(ProficiencyLevel::Proficient)
    );
}
