//! The Ethereal Plane, and the Phase Spider who goes there (SRD 5.2.1): who can reach whom from
//! plane to plane, whose space is whose, and how it comes back.

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        actions::targeting::LineOfSightTrajectory,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        health::life_state::LifeState,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
    },
    engine::command::PlayerId,
    systems,
    test_utils::scenario::{Operator, Scenario},
};
use uom::si::{f32::Length, length::foot};
use uuid::Uuid;

const JAUNT: &str = "action.monster.phase_spider_ethereal_jaunt";
const RETURN: &str = "action.monster.phase_spider_ethereal_return";
const ETHEREAL: &str = "effect.monster.ethereal";
const MELEE: AttackSource = AttackSource::Weapon(WeaponKind::Melee);

#[test]
fn the_spiders_bite_matches_the_srd() {
    common::attacks_match_the_srd(&[("phase_spider", "phase-spider")]);
}

/// Nobody the AI plays
fn player() -> Option<PlayerId> {
    Some(PlayerId(Uuid::from_u128(1)))
}

/// A Phase Spider's turn in a fight with a level 5 `hero` beside it
fn fight(hero: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", hero)
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    scenario
        .spawn_monster("spider", "monster.phase_spider")
        .position([2.0, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["spider", "hero"])
        .build();
    scenario
}

/// The same with the spider gone to the Ethereal Plane
fn jaunted(hero: &str) -> Scenario {
    let mut scenario = fight(hero);
    scenario.act("spider", JAUNT).perform();
    scenario.probe("spider").assert_effect(ETHEREAL);
    scenario
}

fn sees(scenario: &Scenario, viewer: &str, target: &str) -> bool {
    systems::vision::can_see(
        &scenario.engine_state,
        scenario.entity(viewer),
        scenario.entity(target),
    )
}

#[test]
fn a_jaunt_is_a_bonus_action_there_or_back() {
    let mut scenario = fight("hero.fighter");
    scenario.probe("spider").assert_action_available(JAUNT);
    scenario.act("spider", RETURN).assert_perform_fails();

    scenario.act("spider", JAUNT).perform();

    // The Bonus Action is spent; the other way opens with the next one
    scenario
        .probe("spider")
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .end_turn();
    scenario.probe("hero").end_turn();
    scenario.act("spider", JAUNT).assert_perform_fails();
    scenario.act("spider", RETURN).perform();
    scenario.probe("spider").assert_no_effect(ETHEREAL);
}

#[test]
fn neither_can_attack_the_other_across_the_planes() {
    let mut scenario = jaunted("hero.fighter");

    scenario
        .act("spider", "action.melee_attack")
        .target_entity("hero")
        .assert_perform_fails();
    scenario.probe("spider").end_turn();
    scenario
        .act("hero", "action.melee_attack")
        .target_entity("spider")
        .assert_perform_fails();
}

#[test]
fn an_area_catches_only_what_is_on_its_plane() {
    let mut scenario = fight("hero.wizard");
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([10.0, 0.0, 2.0], true)
        .owner(player())
        .spawn();
    scenario.probe("spider").teleport([10.0, 0.0, 0.0]);
    scenario.act("spider", JAUNT).perform();
    scenario.probe("spider").end_turn();
    let whole = scenario.probe("spider").hp();
    let goblin = scenario.probe("goblin").hp();

    scenario
        .act("hero", "action.fireball")
        .context_spell_level(3)
        .target_point([10.0, 0.0, 0.0])
        .perform();

    assert!(scenario.probe("goblin").hp() < goblin);
    scenario.probe("spider").assert_hp(Operator::Equal(whole));
}

#[test]
fn it_sees_across_and_nobody_sees_it() {
    let mut scenario = fight("hero.fighter");
    assert!(sees(&scenario, "hero", "spider"));

    scenario.act("spider", JAUNT).perform();

    assert!(!sees(&scenario, "hero", "spider"));
    assert!(sees(&scenario, "spider", "hero"));
    // Ethereal Sight: "60 feet"
    scenario.probe("spider").teleport([21.5, 0.0, 0.0]);
    assert!(!sees(&scenario, "spider", "hero"));
}

#[test]
fn it_hides_nobody_behind_it() {
    let mut scenario = fight("hero.fighter");
    scenario
        .spawn_monster("ogre", "monster.ogre")
        .position([6.0, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    let open = |scenario: &Scenario| {
        systems::geometry::line_of_sight_entity_entity(
            &scenario.engine_state.world,
            &scenario.engine_state.geometry,
            scenario.entity("hero"),
            scenario.entity("ogre"),
            &LineOfSightTrajectory::Ray,
        )
        .has_line_of_sight
    };
    assert!(!open(&scenario));

    scenario.act("spider", JAUNT).perform();

    assert!(open(&scenario));
}

#[test]
fn nobody_gets_an_opportunity_attack_on_it() {
    let mut scenario = jaunted("hero.fighter");
    let whole = scenario.probe("spider").hp();

    scenario.movement("spider", [8.0, 0.0, 0.0]);
    scenario.update(5.0);

    scenario
        .probe("spider")
        .assert_hp(Operator::Equal(whole))
        .assert_position([8.0, 0.0, 0.0], Length::new::<foot>(1.0));
    scenario
        .probe("hero")
        .assert_resource("resource.reaction", Operator::Equal(1));
}

#[test]
fn a_grapple_does_not_cross_the_planes() {
    let mut scenario = Scenario::new();
    for (handle, monster, x) in [
        ("spider", "monster.phase_spider", 0.0),
        ("ankheg", "monster.ankheg", 1.5),
    ] {
        scenario
            .spawn_monster(handle, monster)
            .position([x, 0.0, 0.0], true)
            .owner(player())
            .spawn();
    }
    scenario
        .probe("ankheg")
        .d20_force_outcome(D20CheckKind::AttackRoll(MELEE), D20CheckOutcome::Success);
    scenario
        .act("ankheg", "action.melee_attack")
        .target_entity("spider")
        .perform();
    scenario
        .probe("spider")
        .assert_effect("effect.condition.grappled");

    scenario.act("spider", JAUNT).perform();

    scenario
        .probe("spider")
        .assert_no_effect("effect.condition.grappled");
}

#[test]
fn its_space_is_free_and_it_comes_back_beside_who_took_it() {
    let mut scenario = jaunted("hero.fighter");
    scenario.probe("spider").end_turn();
    let place = scenario.position("spider");

    scenario.movement("hero", place);
    scenario.update(5.0);
    scenario
        .probe("hero")
        .assert_position(place, Length::new::<foot>(1.0))
        .end_turn();
    scenario.act("spider", RETURN).perform();

    let spider = scenario.entity("spider");
    let back = scenario.position("spider");
    assert!((back - place).norm() > 0.5, "it came back at {back}");
    assert!(
        systems::movement::is_free_spot(&scenario.engine_state, spider, &back),
        "it came back into somebody at {back}"
    );
    assert!((back - place).norm() < 4.0, "the nearest spot, not {back}");
}

/// "If this damage reduces the target to 0 Hit Points, the target becomes Stable, and it has the
/// Poisoned condition for 1 hour. While Poisoned, the target also has the Paralyzed condition."
#[test]
fn whoever_its_bite_brings_down_is_stable_and_paralyzed() {
    let mut scenario = fight("hero.fighter");
    let hp = scenario.probe("hero").hp();
    scenario
        .probe("hero")
        .unequip(&EquipmentSlot::Armor)
        .damage(hp - 1, DamageType::Force);
    scenario
        .probe("spider")
        .d20_force_outcome(D20CheckKind::AttackRoll(MELEE), D20CheckOutcome::Success);

    scenario
        .act("spider", "action.melee_attack")
        .target_entity("hero")
        .perform();

    scenario
        .probe("hero")
        .assert_hp(Operator::Equal(0))
        .assert_effect("effect.monster.phase_spider_poison")
        .assert_effect("effect.condition.paralyzed");
    let hero = scenario.entity("hero");
    assert!(matches!(
        *scenario.engine_state.world.get::<&LifeState>(hero).unwrap(),
        LifeState::Stable
    ));
}
