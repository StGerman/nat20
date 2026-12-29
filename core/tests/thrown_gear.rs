//! Flasks thrown in place of an attack, and the Candle (SRD 5.2.1, Equipment,
//! Adventuring Gear; nat20-table's Things design, rules F1 and K1): Acid, Alchemist's
//! Fire, Holy Water and Oil each ask the target for a Dexterity saving throw against
//! DC 8 + the thrower's Dexterity modifier and Proficiency Bonus.

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        items::equipment::weapon::WeaponKind,
        modifier::{ModifierKind, ModifierSource},
        saving_throw::SavingThrowKind,
    },
    systems,
    test_utils::scenario::{Operator, Scenario},
};

const DEXTERITY_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity));

const MELEE: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

/// A fighter carrying `flask`, and `monster` 3 meters away
fn thrower_and(monster: &str, flask: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("target", monster)
        .position([3.0, 0.0, 0.0], true)
        .spawn();
    scenario.probe("fighter").give_item(flask);
    scenario
}

fn throw(scenario: &mut Scenario, action: &str, save: D20CheckOutcome) {
    scenario
        .probe("target")
        .d20_force_outcome(DEXTERITY_SAVE, save);
    scenario
        .probe("fighter")
        .act(action)
        .target_entity("target")
        .perform();
    scenario.update(5.0);
}

fn carried(scenario: &Scenario, item: &str) -> usize {
    systems::inventory::item_count(
        &scenario.engine_state.world,
        scenario.entity("fighter"),
        &nat20_core::components::id::ItemId::new("nat20_core", item),
    )
}

#[test]
fn acid_hurts_on_a_failed_save_and_is_used_up() {
    let mut scenario = thrower_and("monster.goblin_warrior", "item.acid");
    let before = scenario.probe("target").hp();

    throw(
        &mut scenario,
        "action.item.throw_acid",
        D20CheckOutcome::Failure,
    );

    let lost = before - scenario.probe("target").hp();
    assert!(
        (2..=12).contains(&lost) || !scenario.probe("target").is_alive(),
        "{lost}"
    );
    assert_eq!(carried(&scenario, "item.acid"), 0);
}

#[test]
fn a_successful_save_takes_nothing() {
    let mut scenario = thrower_and("monster.goblin_warrior", "item.acid");
    let before = scenario.probe("target").hp();

    throw(
        &mut scenario,
        "action.item.throw_acid",
        D20CheckOutcome::Success,
    );

    assert_eq!(scenario.probe("target").hp(), before);
}

#[test]
fn alchemists_fire_burns_on_a_failed_save() {
    let mut scenario = thrower_and("monster.zombie", "item.alchemists_fire");
    let before = scenario.probe("target").hp();

    throw(
        &mut scenario,
        "action.item.throw_alchemists_fire",
        D20CheckOutcome::Failure,
    );

    let lost = before - scenario.probe("target").hp();
    assert!((1..=4).contains(&lost), "{lost}");
    scenario.probe("target").assert_effect("effect.burning");
}

#[test]
fn alchemists_fire_dodged_does_not_burn() {
    let mut scenario = thrower_and("monster.zombie", "item.alchemists_fire");

    throw(
        &mut scenario,
        "action.item.throw_alchemists_fire",
        D20CheckOutcome::Success,
    );

    scenario.probe("target").assert_no_effect("effect.burning");
}

#[test]
fn holy_water_hurts_an_undead() {
    let mut scenario = thrower_and("monster.zombie", "item.holy_water");
    let before = scenario.probe("target").hp();

    throw(
        &mut scenario,
        "action.item.throw_holy_water",
        D20CheckOutcome::Failure,
    );

    let lost = before - scenario.probe("target").hp();
    assert!(
        (2..=16).contains(&lost) || !scenario.probe("target").is_alive(),
        "{lost}"
    );
}

#[test]
fn holy_water_is_not_thrown_at_a_creature_it_cannot_hurt() {
    let mut scenario = thrower_and("monster.goblin_warrior", "item.holy_water");
    let target = scenario.target("target");

    assert!(
        scenario
            .probe("fighter")
            .usable_on("action.item.throw_holy_water", target)
            .is_err()
    );
}

#[test]
fn oil_makes_the_next_fire_damage_5_more_and_burns_off() {
    let mut scenario = thrower_and("monster.zombie", "item.oil");
    scenario.probe("fighter").give_item("item.alchemists_fire");

    throw(
        &mut scenario,
        "action.item.throw_oil",
        D20CheckOutcome::Failure,
    );
    scenario.probe("target").assert_effect("effect.item.oiled");

    // A new turn gives the fighter its action back
    scenario.probe("fighter").end_turn();
    let before = scenario.probe("target").hp();
    throw(
        &mut scenario,
        "action.item.throw_alchemists_fire",
        D20CheckOutcome::Failure,
    );

    let lost = before - scenario.probe("target").hp();
    assert!((6..=9).contains(&lost), "1d4 + 5 from the oil, lost {lost}");
    // The flask sets it burning and the oil catches: one fire, not two
    scenario
        .probe("target")
        .assert_no_effect("effect.item.oiled")
        .assert_effect_instances("effect.burning", 1);
}

#[test]
fn oil_on_a_creature_that_burns_catches_from_its_own_fire_and_adds_no_second_one() {
    let mut scenario = thrower_and("monster.zombie", "item.oil");
    scenario
        .probe("target")
        .apply_effect("effect.burning")
        .apply_effect("effect.item.oiled");
    let before = scenario.probe("target").hp();
    scenario.probe("target").end_turn();
    let lost = before - scenario.probe("target").hp();
    assert!((6..=9).contains(&lost), "1d4 + 5 from the oil, lost {lost}");
    scenario
        .probe("target")
        .assert_no_effect("effect.item.oiled")
        .assert_effect_instances("effect.burning", 1);
}

/// Our rule over the SRD, "oil catches": a torch's 1 Fire damage is enough
#[test]
fn an_oiled_creature_struck_with_a_torch_takes_6_and_starts_burning() {
    let mut scenario = thrower_and("monster.zombie", "item.oil");
    throw(
        &mut scenario,
        "action.item.throw_oil",
        D20CheckOutcome::Failure,
    );
    scenario
        .probe("target")
        .teleport([1.5, 0.0, 0.0])
        .assert_no_effect("effect.burning");

    scenario.probe("fighter").end_turn();
    scenario.act("fighter", "action.item.light_torch").perform();
    let before = scenario.probe("target").hp();
    scenario
        .probe("fighter")
        .d20_force_outcome(MELEE, D20CheckOutcome::Success);
    scenario
        .act("fighter", "action.item.strike_with_torch")
        .target_entity("target")
        .perform();
    scenario.update(2.0);

    assert_eq!(before - scenario.probe("target").hp(), 6);
    scenario
        .probe("target")
        .assert_no_effect("effect.item.oiled")
        .assert_effect("effect.burning");

    // The fire goes on at the start of its own turn
    let before = scenario.probe("target").hp();
    scenario.probe("target").end_turn();
    let lost = before - scenario.probe("target").hp();
    assert!((1..=4).contains(&lost), "{lost}");
}

/// 1 damage of the type, reported as any effect's own damage is
fn hurt(scenario: &mut Scenario, damage_type: DamageType) {
    let target = scenario.entity("target");
    systems::health::take_damage_of(
        &mut scenario.engine_state,
        target,
        ModifierKind::Flat(1),
        damage_type,
        &ModifierSource::Custom("Test damage".to_string()),
    );
}

#[test]
fn oil_does_not_catch_from_other_damage_nor_on_a_creature_fire_cannot_hurt() {
    for (monster, damage_type) in [
        ("monster.zombie", DamageType::Slashing),
        ("monster.magmin", DamageType::Fire),
    ] {
        let mut scenario = thrower_and(monster, "item.oil");
        scenario.probe("target").apply_effect("effect.item.oiled");
        hurt(&mut scenario, damage_type);
        scenario
            .probe("target")
            .assert_effect("effect.item.oiled")
            .assert_no_effect("effect.burning");
    }

    // An effect's own fire catches as an action's does
    let mut scenario = thrower_and("monster.zombie", "item.oil");
    scenario.probe("target").apply_effect("effect.item.oiled");
    hurt(&mut scenario, DamageType::Fire);
    scenario
        .probe("target")
        .assert_no_effect("effect.item.oiled")
        .assert_effect("effect.burning");
}

#[test]
fn oil_dodged_leaves_no_oil() {
    let mut scenario = thrower_and("monster.zombie", "item.oil");

    throw(
        &mut scenario,
        "action.item.throw_oil",
        D20CheckOutcome::Success,
    );

    scenario
        .probe("target")
        .assert_no_effect("effect.item.oiled");
    scenario.probe("target").assert_hp(Operator::AtLeast(1));
}

#[test]
fn a_lit_candle_sheds_its_light_and_is_used_up() {
    let mut scenario = thrower_and("monster.goblin_warrior", "item.candle");

    scenario
        .probe("fighter")
        .act("action.item.light_candle")
        .perform();
    scenario.update(5.0);

    scenario
        .probe("fighter")
        .assert_effect("effect.light.candle");
    assert_eq!(carried(&scenario, "item.candle"), 0);
}
