//! The four elementals of the Elemental Gems (ITM-23), and what the Wight and the Shadow leave on
//! a corpse.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        called::{CalledEnd, CalledInitiative, IdleConduct},
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        id::{ItemId, MonsterId},
        items::equipment::weapon::WeaponKind,
        resource::RechargeRule,
        saving_throw::SavingThrowKind,
        skill::Skill,
        time::{TimeMode, TimeStep},
    },
    engine::{command::PlayerId, event::EventKind},
    systems::{self, called::orders},
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;
use uom::si::{f32::Length, length::foot};
use uuid::Uuid;

const FIRE: &str = "monster.fire_elemental";
const WATER: &str = "monster.water_elemental";
const AIR: &str = "monster.air_elemental";
const EARTH: &str = "monster.earth_elemental";
const COMMONER: &str = "monster.commoner";
const RAT: &str = "monster.giant_rat";
const BURNING: &str = "effect.burning";
const PRONE: &str = "effect.condition.prone";
const GRAPPLED: &str = "effect.condition.grappled";
const WHELMED: &str = "effect.monster.water_elemental_whelmed";
const WHELM: &str = "action.monster.water_elemental_whelm";
const WHIRLWIND: &str = "action.monster.air_elemental_whirlwind";
const PULL_OUT: &str = "action.pull_out_of_water_elemental";
const MELEE: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const RANGED: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Ranged));

fn save(ability: Ability) -> D20CheckKind {
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(ability))
}

/// The monsters in a line, each so many metres to the east, in a fight in this order
fn fight(monsters: &[(&str, &str, f32)]) -> Scenario {
    let mut scenario = Scenario::new();
    for (handle, monster, x) in monsters {
        scenario
            .spawn_monster(*handle, *monster)
            .position([*x, 0.0, 0.0], true)
            .owner(Some(PlayerId(Uuid::from_u128(1))))
            .spawn();
    }
    scenario
        .encounter()
        .initiative_order(monsters.iter().map(|(handle, _, _)| *handle).collect())
        .build();
    scenario
}

// -- The gems --

#[rstest]
#[case("blue_sapphire", AIR)]
#[case("emerald", WATER)]
#[case("red_corundum", FIRE)]
#[case("yellow_diamond", EARTH)]
fn a_broken_gem_lets_its_elemental_out_for_an_hour(#[case] gem: &str, #[case] monster: &str) {
    let item = format!("item.elemental_gem_{gem}");
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", "hero.fighter")
        .level(1)
        .position([0.0, 0.0, 0.0], true)
        .owner(Some(PlayerId(Uuid::from_u128(1))))
        .spawn();
    scenario
        .spawn_monster("ogre", "monster.ogre")
        .position([20.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["hero", "ogre"])
        .build();
    scenario.probe("hero").give_item(item.as_str());
    scenario
        .probe("hero")
        .act(format!("action.item.break_elemental_gem_{gem}").as_str())
        .perform();

    let hero = scenario.entity("hero");
    let world = &scenario.engine_state.world;
    assert_eq!(
        systems::inventory::item_count(world, hero, &ItemId::from(item.as_str())),
        0
    );
    let came = systems::called::called_by(world, hero);
    assert_eq!(came.len(), 1);
    let elemental = came[0];
    let called = systems::called::called(world, elemental).unwrap();
    assert_eq!(called.terms.initiative, CalledInitiative::AfterCaller);
    assert_eq!(called.terms.idle, IdleConduct::Guard);
    assert_eq!(called.monster, Some(MonsterId::from(monster)));
    let feet = systems::geometry::distance_between_entities(world, hero, elemental).unwrap();
    assert!(feet < Length::new::<foot>(6.0), "{feet:?}");

    // Sent away for a Bonus Action
    orders::dismiss(&mut scenario.engine_state, hero, elemental).unwrap();
    scenario
        .probe("hero")
        .assert_resource("resource.bonus_action", Operator::Equal(0));
    assert_eq!(ends(&scenario), vec![CalledEnd::Dismissed]);
}

#[test]
fn the_elemental_is_gone_after_an_hour() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", "hero.fighter")
        .level(1)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .probe("hero")
        .give_item("item.elemental_gem_emerald")
        .act("action.item.break_elemental_gem_emerald")
        .perform();
    assert!(ends(&scenario).is_empty());
    let hero = scenario.entity("hero");
    let came = systems::called::called_by(&scenario.engine_state.world, hero);
    scenario.add_handle("elemental".to_string(), came[0]);
    pass_hours(&mut scenario, "elemental", 0.9);
    assert!(ends(&scenario).is_empty());
    pass_hours(&mut scenario, "elemental", 0.2);
    assert_eq!(ends(&scenario), vec![CalledEnd::RanOut]);
}

fn ends(scenario: &Scenario) -> Vec<CalledEnd> {
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter_map(|event| match event.kind {
            EventKind::CalledGone { reason, .. } => Some(reason),
            _ => None,
        })
        .collect()
}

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
    scenario.update(0.0);
}

// -- The Fire Elemental --

#[test]
fn the_fire_aura_burns_everybody_within_10_feet_at_the_end_of_its_turn() {
    let mut scenario = fight(&[
        ("fire", FIRE, 0.0),
        ("near", "monster.ogre", 4.0),
        ("kin", FIRE, -4.0),
        ("far", "monster.ogre", 9.0),
    ]);
    let whole = |scenario: &mut Scenario, handle: &str| {
        let probe = scenario.probe(handle);
        probe.max_hp() - probe.hp()
    };
    assert_eq!(whole(&mut scenario, "near"), 0);
    scenario.probe("fire").end_turn();
    // The ogre's own turn has started, so the fire it caught has burned it once more
    let lost = whole(&mut scenario, "near");
    assert!((2..=14).contains(&lost), "{lost}");
    scenario.probe("near").assert_effect(BURNING);
    for untouched in ["far", "kin", "fire"] {
        assert_eq!(whole(&mut scenario, untouched), 0, "{untouched}");
    }
    scenario.probe("far").assert_no_effect(BURNING);

    // Nobody's turn but its own does it
    scenario
        .probe("near")
        .act("action.extinguish_burning")
        .perform();
    scenario.probe("near").assert_no_effect(BURNING);
    scenario.probe("near").end_turn();
    scenario.probe("near").assert_no_effect(BURNING);
}

#[test]
fn what_the_fire_elemental_hits_starts_burning() {
    let mut scenario = fight(&[("fire", FIRE, 0.0), ("ogre", "monster.ogre", 2.7)]);
    scenario
        .probe("fire")
        .d20_force_outcome(MELEE, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("ogre")
        .perform();
    scenario.probe("ogre").assert_effect(BURNING);
}

// -- The Air Elemental --

#[test]
fn the_whirlwind_flings_a_creature_20_feet_and_lays_it_flat() {
    let mut scenario = fight(&[
        ("air", AIR, 0.0),
        ("knight", "monster.knight", 2.5),
        ("ogre", "monster.ogre", -2.7),
    ]);
    // "One Medium or smaller creature"
    scenario
        .probe("air")
        .act(WHIRLWIND)
        .target_entity("ogre")
        .assert_perform_fails();
    let before = scenario.position("knight");
    scenario
        .probe("knight")
        .d20_force_outcome(save(Ability::Strength), D20CheckOutcome::Failure);
    scenario
        .probe("air")
        .act(WHIRLWIND)
        .target_entity("knight")
        .perform();
    scenario.update(2.0);
    let flung =
        Length::new::<uom::si::length::meter>((scenario.position("knight") - before).norm());
    assert!((flung.get::<foot>() - 20.0).abs() < 1.0, "{flung:?}");
    scenario.probe("knight").assert_effect(PRONE);
}

// -- The Earth Elemental --

#[test]
fn a_launched_rock_knocks_a_large_creature_down() {
    let mut scenario = fight(&[("earth", EARTH, 0.0), ("ogre", "monster.ogre", 15.0)]);
    scenario
        .probe("earth")
        .d20_force_outcome(RANGED, D20CheckOutcome::Success)
        .act("action.ranged_attack")
        .target_entity("ogre")
        .perform();
    scenario.update(2.0);
    scenario.probe("ogre").assert_effect(PRONE);
}

// -- The Water Elemental --

fn whelm(scenario: &mut Scenario, targets: Vec<&str>) {
    for target in &targets {
        scenario
            .probe(*target)
            .d20_force_outcome(save(Ability::Strength), D20CheckOutcome::Failure);
    }
    scenario
        .probe("water")
        .act(WHELM)
        .target_entities(targets)
        .perform();
}

#[test]
fn whelm_holds_two_and_batters_them_on_each_of_its_turns() {
    let mut scenario = fight(&[
        ("water", WATER, 0.0),
        ("left", "monster.ogre", -2.7),
        ("right", "monster.ogre", 2.7),
    ]);
    whelm(&mut scenario, vec!["left", "right"]);
    for held in ["left", "right"] {
        scenario
            .probe(held)
            .assert_effect(GRAPPLED)
            .assert_effect("effect.condition.restrained")
            .assert_effect(WHELMED);
    }
    scenario.probe("water").assert_on_cooldown(WHELM);
    let after = scenario.probe("left").hp();
    scenario.probe("water").end_turn();
    scenario.probe("left").end_turn();
    assert_eq!(scenario.probe("left").hp(), after);
    scenario.probe("right").end_turn();
    let battered = after - scenario.probe("left").hp();
    assert!((2..=16).contains(&battered), "{battered}");
}

#[test]
fn somebody_beside_it_pulls_a_creature_out_of_the_water() {
    let mut scenario = fight(&[
        ("water", WATER, 0.0),
        ("held", "monster.knight", 2.5),
        ("friend", "monster.knight", 4.0),
    ]);
    whelm(&mut scenario, vec!["held"]);
    scenario.probe("water").end_turn();
    scenario.probe("held").end_turn();
    scenario
        .probe("friend")
        .d20_force_outcome(
            D20CheckKind::Skill(Skill::Athletics),
            D20CheckOutcome::Success,
        )
        .act(PULL_OUT)
        .target_entity("held")
        .perform();
    scenario
        .probe("held")
        .assert_no_effect(GRAPPLED)
        .assert_no_effect(WHELMED)
        .assert_no_effect("effect.condition.restrained");
    // Nobody else is held
    scenario
        .probe("friend")
        .act(PULL_OUT)
        .target_entity("held")
        .assert_perform_fails();
}

#[rstest]
#[case(DamageType::Cold, true)]
#[case(DamageType::Acid, false)]
fn cold_slows_the_water_until_the_end_of_its_next_turn(
    #[case] damage_type: DamageType,
    #[case] slowed: bool,
) {
    let mut scenario = fight(&[("other", "monster.ogre", 9.0), ("water", WATER, 0.0)]);
    let feet = |scenario: &mut Scenario| {
        scenario
            .probe("water")
            .movement_speed()
            .get::<foot>()
            .round() as u32
    };
    assert_eq!(feet(&mut scenario), 30);
    for _ in 0..2 {
        scenario.probe("water").damage(5, damage_type);
    }
    assert_eq!(feet(&mut scenario), if slowed { 10 } else { 30 });
    scenario.probe("other").end_turn();
    assert_eq!(feet(&mut scenario), if slowed { 10 } else { 30 });
    scenario.probe("water").end_turn();
    assert_eq!(feet(&mut scenario), 30);
}

// -- The Wight and the Shadow --

/// What slays them leaves on the two it kills: a Commoner and a Giant Rat
fn corpses(slayer: &str, slay: impl Fn(&mut Scenario, &str)) -> Scenario {
    let mut scenario = fight(&[
        ("slayer", slayer, 0.0),
        ("human", COMMONER, 1.5),
        ("rat", RAT, -1.5),
    ]);
    let slayer_entity = scenario.entity("slayer");
    for victim in ["human", "rat"] {
        let hp = scenario.probe(victim).hp();
        scenario.probe(victim).damage(hp - 1, DamageType::Force);
        systems::resources::recharge(
            &mut scenario.engine_state.world,
            slayer_entity,
            &RechargeRule::Turn,
        );
        slay(&mut scenario, victim);
        assert!(!scenario.probe(victim).is_alive());
    }
    scenario
}

#[test]
fn a_human_the_wight_drains_dead_will_rise_as_a_zombie() {
    let mut scenario = corpses("monster.wight", |scenario, victim| {
        scenario
            .probe(victim)
            .d20_force_outcome(save(Ability::Constitution), D20CheckOutcome::Failure);
        scenario
            .probe("slayer")
            .act("action.monster.wight_life_drain")
            .target_entity(victim)
            .perform();
    });
    let risen = "effect.monster.rises_as_zombie";
    scenario.probe("human").assert_effect(risen);
    scenario.probe("rat").assert_no_effect(risen);
}

#[test]
fn a_human_the_shadow_slays_will_rise_as_a_shadow() {
    let mut scenario = corpses("monster.shadow", |scenario, victim| {
        scenario
            .probe("slayer")
            .d20_force_outcome(MELEE, D20CheckOutcome::Success)
            .act("action.melee_attack")
            .target_entity(victim)
            .perform();
    });
    let risen = "effect.monster.rises_as_shadow";
    scenario.probe("human").assert_effect(risen);
    scenario.probe("rat").assert_no_effect(risen);
}

#[test]
fn a_human_the_wights_sword_slays_stays_dead() {
    let mut scenario = corpses("monster.wight", |scenario, victim| {
        scenario
            .probe("slayer")
            .d20_force_outcome(MELEE, D20CheckOutcome::Success)
            .act("action.melee_attack")
            .target_entity(victim)
            .perform();
    });
    scenario
        .probe("human")
        .assert_no_effect("effect.monster.rises_as_zombie");
}
