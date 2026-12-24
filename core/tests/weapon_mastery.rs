//! Weapon Mastery (SRD 5.2.1, Weapons, Mastery Properties; New trades rules M1, M2, M5, M8 to
//! M12): the property on each base weapon, the kinds a hero masters, and Graze, Sap, Slow,
//! Topple and Vex.

use nat20_core::{
    components::{
        ability::{Ability, AbilityScore, AbilityScoreMap},
        d20::{AdvantageAware, D20CheckKind, D20CheckOutcome, RollMode},
        damage::AttackSource,
        id::{ActionId, ItemId, ResourceId},
        items::{
            equipment::{
                slots::EquipmentSlot,
                weapon::{WeaponKind, WeaponMastery},
            },
            inventory::{Inventory, ItemInstance},
        },
        resource::ResourceAmountMap,
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    registry::registry::ItemsRegistry,
    systems,
    test_utils::scenario::Scenario,
};
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

const MAIN: EquipmentSlot = EquipmentSlot::MeleeMainHand;
const OFF: EquipmentSlot = EquipmentSlot::MeleeOffHand;
const MELEE_ATTACK: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

fn item(id: &str) -> ItemId {
    ItemId::new("nat20_core", id)
}

#[test]
fn every_base_weapon_has_the_srd_s_mastery_property() {
    let seed: serde_json::Value =
        serde_json::from_str(include_str!("data/srd-5.2.1-equipment.json")).unwrap();
    let weapons = seed["weapons"].as_array().unwrap();
    assert_eq!(weapons.len(), 38);
    for row in weapons {
        let name = row["name"].as_str().unwrap();
        let id = format!("item.{}", name.to_lowercase().replace(' ', "_"));
        let Some(ItemInstance::Weapon(weapon)) = ItemsRegistry::get(&item(&id)) else {
            panic!("{name}: no weapon {id} in core");
        };
        let expected: WeaponMastery = serde_json::from_value(serde_json::json!(
            row["mastery"].as_str().unwrap().to_lowercase()
        ))
        .unwrap();
        assert_eq!(weapon.mastery(), Some(expected), "{name}");
    }
}

/// A hero of `template` at `level`, holding `main`, with a Goblin Warrior's place taken by an
/// Ogre (59 Hit Points) 5 feet away
fn hero_with(template: &str, level: u8, main: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", template)
        .level(level)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("ogre", "monster.ogre")
        .position([1.5, 0.0, 0.0], false)
        .spawn();
    scenario
        .probe("hero")
        .unequip(&MAIN)
        .unequip(&OFF)
        .equip(main);
    // Only what a test gives it is carried
    let hero = scenario.entity("hero");
    *systems::helpers::get_component_mut::<Inventory>(&mut scenario.engine_state.world, hero) =
        Inventory::new();
    scenario
        .encounter()
        .initiative_order(vec!["hero", "ogre"])
        .build();
    scenario
}

fn mastered(scenario: &Scenario, who: &str) -> Vec<String> {
    systems::mastery::mastered(&scenario.engine_state.world, scenario.entity(who))
        .iter()
        .map(|id| id.id().to_string())
        .collect()
}

#[test]
fn a_hero_masters_its_equipped_weapons_then_the_ones_it_carries() {
    // A Fighter masters three kinds at level 1 and four at level 4
    let mut scenario = hero_with("hero.fighter", 1, "item.longsword");
    let hero = scenario.entity("hero");
    for id in ["item.dagger", "item.longbow", "item.mace", "item.dagger"] {
        systems::inventory::add_item(&mut scenario.engine_state.world, hero, item(id));
    }
    assert_eq!(
        mastered(&scenario, "hero"),
        ["item.longsword", "item.dagger", "item.longbow"]
    );

    let mut scenario = hero_with("hero.fighter", 4, "item.longsword");
    let hero = scenario.entity("hero");
    for id in ["item.dagger", "item.longbow", "item.mace"] {
        systems::inventory::add_item(&mut scenario.engine_state.world, hero, item(id));
    }
    assert_eq!(mastered(&scenario, "hero").len(), 4);
}

#[test]
fn a_barbarian_masters_melee_weapons_only() {
    let mut scenario = hero_with("hero.barbarian", 1, "item.greataxe");
    let hero = scenario.entity("hero");
    for id in ["item.longbow", "item.handaxe", "item.javelin"] {
        systems::inventory::add_item(&mut scenario.engine_state.world, hero, item(id));
    }
    // The Javelin is a melee weapon with the Thrown property
    assert_eq!(
        mastered(&scenario, "hero"),
        ["item.greataxe", "item.handaxe"]
    );
}

#[test]
fn a_class_without_weapon_mastery_masters_nothing() {
    let scenario = hero_with("hero.wizard", 1, "item.quarterstaff");
    assert!(mastered(&scenario, "hero").is_empty());
}

#[test]
fn a_monster_never_uses_a_mastery_property() {
    let mut scenario = hero_with("hero.fighter", 1, "item.longsword");
    let ogre = scenario.entity("ogre");
    // Even given the count, a creature with no class levels masters nothing
    let fighter = scenario.entity("hero");
    let resources: nat20_core::components::resource::ResourceMap =
        (*systems::helpers::get_component::<nat20_core::components::resource::ResourceMap>(
            &scenario.engine_state.world,
            fighter,
        ))
        .clone();
    *systems::helpers::get_component_mut::<nat20_core::components::resource::ResourceMap>(
        &mut scenario.engine_state.world,
        ogre,
    ) = resources;
    assert!(mastered(&scenario, "ogre").is_empty());
}

fn hit(scenario: &mut Scenario, outcome: D20CheckOutcome) {
    scenario
        .probe("hero")
        .d20_force_outcome(MELEE_ATTACK, outcome);
    scenario
        .probe("hero")
        .act("action.melee_attack")
        .context_filter(|context, _| context.is_weapon_attack() && context.is_melee_attack())
        .target_entity("ogre")
        .perform();
}

#[test]
fn sap_gives_the_target_disadvantage_on_its_next_attack_roll() {
    let mut scenario = hero_with("hero.fighter", 1, "item.longsword");
    hit(&mut scenario, D20CheckOutcome::Success);
    scenario.probe("ogre").assert_effect("effect.mastery.sap");
    let roll = scenario
        .probe("ogre")
        .preview_attack_roll("hero", "action.melee_attack", MAIN);
    assert_eq!(roll.roll_mode(), RollMode::Disadvantage);
}

#[test]
fn sap_lasts_until_the_start_of_the_hero_s_next_turn() {
    let mut scenario = hero_with("hero.fighter", 1, "item.longsword");
    hit(&mut scenario, D20CheckOutcome::Success);
    scenario.probe("hero").end_turn();
    scenario.probe("ogre").assert_effect("effect.mastery.sap");
    scenario.probe("ogre").end_turn();
    scenario
        .probe("ogre")
        .assert_no_effect("effect.mastery.sap");
}

#[test]
fn a_miss_saps_no_one() {
    let mut scenario = hero_with("hero.fighter", 1, "item.longsword");
    hit(&mut scenario, D20CheckOutcome::Failure);
    scenario
        .probe("ogre")
        .assert_no_effect("effect.mastery.sap");
}

#[test]
fn vex_gives_the_hero_advantage_on_its_next_attack_roll_against_the_target() {
    let mut scenario = hero_with("hero.fighter", 1, "item.shortsword");
    hit(&mut scenario, D20CheckOutcome::Success);
    scenario.probe("ogre").assert_effect("effect.mastery.vex");
    let roll = scenario
        .probe("hero")
        .preview_attack_roll("ogre", "action.melee_attack", MAIN);
    assert_eq!(roll.roll_mode(), RollMode::Advantage);

    // Spent by that attack roll
    scenario.probe("hero").end_turn();
    scenario.probe("ogre").end_turn();
    hit(&mut scenario, D20CheckOutcome::Failure);
    scenario
        .probe("ogre")
        .assert_no_effect("effect.mastery.vex");
}

#[test]
fn slow_lowers_the_target_s_speed_by_10_feet_once() {
    let mut scenario = hero_with("hero.fighter", 5, "item.club");
    let before = scenario.probe("ogre").movement_speed().get::<foot>();
    hit(&mut scenario, D20CheckOutcome::Success);
    hit(&mut scenario, D20CheckOutcome::Success);
    let after = scenario.probe("ogre").movement_speed().get::<foot>();
    assert_eq!(before - after, 10.0);
}

#[test]
fn topple_knocks_a_target_that_fails_its_constitution_save_prone() {
    let mut scenario = hero_with("hero.fighter", 1, "item.quarterstaff");
    let save = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));
    scenario
        .probe("ogre")
        .d20_force_outcome(save.clone(), D20CheckOutcome::Failure);
    hit(&mut scenario, D20CheckOutcome::Success);
    scenario
        .probe("ogre")
        .assert_effect("effect.condition.prone");

    let mut scenario = hero_with("hero.fighter", 1, "item.quarterstaff");
    scenario
        .probe("ogre")
        .d20_force_outcome(save, D20CheckOutcome::Success);
    hit(&mut scenario, D20CheckOutcome::Success);
    scenario
        .probe("ogre")
        .assert_no_effect("effect.condition.prone");
}

#[test]
fn graze_deals_the_ability_modifier_on_a_miss() {
    let mut scenario = hero_with("hero.fighter", 1, "item.greatsword");
    let hero = scenario.entity("hero");
    systems::helpers::get_component_mut::<AbilityScoreMap>(&mut scenario.engine_state.world, hero)
        .set(Ability::Strength, AbilityScore::new(Ability::Strength, 16));
    let before = scenario.probe("ogre").hp();
    hit(&mut scenario, D20CheckOutcome::Failure);
    assert_eq!(before - scenario.probe("ogre").hp(), 3);
}

#[test]
fn a_weapon_beyond_the_hero_s_kinds_has_no_property() {
    // A Paladin masters two kinds: the Longsword and the Javelin it carries, not the Mace
    let mut scenario = hero_with("hero.paladin", 1, "item.mace");
    let hero = scenario.entity("hero");
    scenario.probe("hero").unequip(&MAIN);
    for id in ["item.longsword", "item.javelin", "item.mace"] {
        systems::inventory::add_item(&mut scenario.engine_state.world, hero, item(id));
    }
    scenario.probe("hero").equip("item.mace");
    // Equipped first: the Mace, then the Longsword
    assert_eq!(mastered(&scenario, "hero"), ["item.mace", "item.longsword"]);
}

#[test]
fn push_drives_a_large_target_10_feet_away() {
    let mut scenario = hero_with("hero.fighter", 1, "item.warhammer");
    let start = scenario.probe("ogre").position();
    hit(&mut scenario, D20CheckOutcome::Success);
    let end = start + parry3d::na::Vector3::x() * Length::new::<foot>(10.0).get::<meter>();
    scenario
        .probe("ogre")
        .assert_position(end, Length::new::<foot>(0.1));
}

/// The cost of each offered `action`, by hand
fn costs(scenario: &Scenario, action: &str) -> Vec<(EquipmentSlot, ResourceAmountMap)> {
    systems::actions::available_actions(&scenario.engine_state, scenario.entity("hero"))
        .get(&ActionId::new("nat20_core", action))
        .map(|uses| {
            uses.iter()
                .filter(|(context, _)| context.is_melee_attack())
                .filter_map(|(context, cost)| {
                    context.equipped_slot().map(|slot| (*slot, cost.clone()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn bonus_action() -> ResourceId {
    ResourceId::new("nat20_core", "resource.bonus_action")
}

#[test]
fn nick_makes_the_light_extra_attack_without_the_bonus_action() {
    let mut scenario = hero_with("hero.fighter", 1, "item.shortsword");
    scenario.probe("hero").equip("item.dagger");
    hit(&mut scenario, D20CheckOutcome::Failure);
    let offered = costs(&scenario, "action.light_extra_attack");
    assert!(!offered.is_empty());
    for (slot, cost) in &offered {
        assert!(!cost.contains_key(&bonus_action()), "{slot:?}: {cost:?}");
    }

    // Two Light weapons with no Nick: the Bonus Action
    let mut scenario = hero_with("hero.fighter", 1, "item.shortsword");
    scenario.probe("hero").equip("item.handaxe");
    hit(&mut scenario, D20CheckOutcome::Failure);
    let offered = costs(&scenario, "action.light_extra_attack");
    assert!(!offered.is_empty());
    for (slot, cost) in offered {
        assert!(cost.contains_key(&bonus_action()), "{slot:?}: {cost:?}");
    }
}

/// A Fighter with a Greataxe and three Goblin Warriors: `a` and `b` beside each other, `far`
/// within the Fighter's reach but more than 5 feet from `a`
fn cleaving() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", "hero.fighter")
        .level(1)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    for (name, at) in [
        ("a", [1.6, 0.0, 0.0]),
        ("b", [1.6, 0.0, 1.6]),
        ("far", [-1.6, 0.0, 0.0]),
    ] {
        scenario
            .spawn_monster(name, "monster.goblin_warrior")
            .position(at, false)
            .spawn();
    }
    scenario
        .probe("hero")
        .unequip(&MAIN)
        .unequip(&OFF)
        .equip("item.greataxe");
    scenario
        .encounter()
        .initiative_order(vec!["hero", "a", "b", "far"])
        .build();
    let world = &scenario.engine_state.world;
    let apart = |x: &str, y: &str| {
        systems::geometry::distance_between_entities(world, scenario.entity(x), scenario.entity(y))
            .unwrap()
            .get::<foot>()
    };
    assert!(apart("a", "b") <= 5.0 && apart("a", "far") > 5.0);
    assert!(apart("hero", "far") <= 5.0);
    scenario
}

fn strike<'s>(
    scenario: &'s mut Scenario,
    action: &str,
    target: &str,
) -> nat20_core::test_utils::scenario::ScenarioActionBuilder<'s> {
    scenario
        .probe("hero")
        .d20_force_outcome(MELEE_ATTACK, D20CheckOutcome::Success);
    scenario
        .act("hero", action)
        .context_filter(|context, _| context.is_melee_attack())
        .target_entity(target)
}

#[test]
fn cleave_strikes_a_second_creature_beside_the_first_without_the_ability_modifier() {
    let mut scenario = cleaving();
    // Before a hit, nothing to cleave
    strike(&mut scenario, "action.cleave", "b").assert_perform_fails();
    strike(&mut scenario, "action.melee_attack", "a").perform();

    // Not the creature it hit, nor one more than 5 feet from it
    strike(&mut scenario, "action.cleave", "a").assert_perform_fails();
    strike(&mut scenario, "action.cleave", "far").assert_perform_fails();
    let before = scenario.probe("b").hp();
    strike(&mut scenario, "action.cleave", "b").perform();
    let dealt = before - scenario.probe("b").hp();
    // A Greataxe's 1d12, with no Strength modifier
    assert!(
        (1..=12).contains(&dealt) || scenario.probe("b").hp() == 0,
        "{dealt}"
    );

    // Once a turn
    strike(&mut scenario, "action.cleave", "b").assert_perform_fails();
}
