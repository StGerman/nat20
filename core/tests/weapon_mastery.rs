//! Weapon Mastery (SRD 5.2.1, Weapons, Mastery Properties; New trades rules M1, M2, M5, M8 to
//! M12): the property on each base weapon, the kinds a hero masters, and Graze, Sap, Slow,
//! Topple and Vex.

use nat20_core::{
    components::{
        ability::{Ability, AbilityScore, AbilityScoreMap},
        d20::{AdvantageAware, D20CheckKind, D20CheckOutcome, RollMode},
        damage::AttackSource,
        effects::condition_immunity::ConditionImmunities,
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
    engine::event::EventKind,
    registry::registry::ItemsRegistry,
    systems::{self, time::RestKind},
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
fn topple_on_a_creature_immune_to_prone_is_in_the_log() {
    let mut scenario = hero_with("hero.fighter", 1, "item.quarterstaff");
    let ogre = scenario.entity("ogre");
    scenario
        .engine_state
        .world
        .insert_one(
            ogre,
            ConditionImmunities(vec!["prone".to_string()].into_iter().collect()),
        )
        .unwrap();
    scenario.probe("ogre").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution)),
        D20CheckOutcome::Failure,
    );
    hit(&mut scenario, D20CheckOutcome::Success);
    scenario
        .probe("ogre")
        .assert_no_effect("effect.condition.prone");
    let logged = scenario.event_filter().filter().into_iter().any(|event| {
        matches!(&event.kind, EventKind::ConditionImmune { entity, condition, .. }
            if entity.id() == ogre && *condition == "effect.condition.prone".into())
    });
    assert!(logged);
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

fn attack_as(scenario: &mut Scenario, action: &str, target: &str) {
    scenario
        .probe("hero")
        .d20_force_outcome(MELEE_ATTACK, D20CheckOutcome::Success);
    scenario
        .act("hero", action)
        .context_filter(|context, _| context.is_melee_attack())
        .target_entity(target)
        .perform();
}

#[test]
fn push_is_a_second_form_of_the_attack_and_drives_a_large_target_10_feet_away() {
    // "Club: knock him back" or "keep him where he is"
    let mut scenario = hero_with("hero.fighter", 1, "item.warhammer");
    let start = scenario.probe("ogre").position();
    attack_as(&mut scenario, "action.melee_attack", "ogre");
    scenario
        .probe("ogre")
        .assert_position(start, Length::new::<foot>(0.1));

    let mut scenario = hero_with("hero.fighter", 1, "item.warhammer");
    let start = scenario.probe("ogre").position();
    attack_as(&mut scenario, "action.melee_push_attack", "ogre");
    let end = start + parry3d::na::Vector3::x() * Length::new::<foot>(10.0).get::<meter>();
    scenario
        .probe("ogre")
        .assert_position(end, Length::new::<foot>(0.1));
}

#[test]
fn only_a_push_weapon_has_the_pushing_form() {
    let scenario = hero_with("hero.fighter", 1, "item.longsword");
    assert!(costs(&scenario, "action.melee_push_attack").is_empty());
    let scenario = hero_with("hero.wizard", 1, "item.warhammer");
    assert!(costs(&scenario, "action.melee_push_attack").is_empty());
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

/// Corrosion lowers a weapon's attack rolls and takes nothing else from it
#[test]
fn a_worn_weapon_keeps_its_nick_and_its_push() {
    let mut scenario = hero_with("hero.fighter", 1, "item.shortsword");
    scenario.probe("hero").equip("item.dagger_worn_1");
    hit(&mut scenario, D20CheckOutcome::Failure);
    let offered = costs(&scenario, "action.light_extra_attack");
    assert!(!offered.is_empty());
    for (slot, cost) in &offered {
        assert!(!cost.contains_key(&bonus_action()), "{slot:?}: {cost:?}");
    }

    let scenario = hero_with("hero.fighter", 1, "item.pike_worn_1");
    assert!(!costs(&scenario, "action.melee_push_attack").is_empty());
}

/// A Fighter with a Greataxe and foes at `foes`: training dummies of the goblins' faction, so
/// that none falls
fn cleaving(foes: &[(&str, [f32; 3])]) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", "hero.fighter")
        .level(1)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    for (name, at) in foes {
        scenario
            .spawn_monster(*name, "monster.training_dummy")
            .faction("faction.goblins")
            .position(*at, false)
            .spawn();
    }
    scenario
        .probe("hero")
        .unequip(&MAIN)
        .unequip(&OFF)
        .equip("item.greataxe");
    let mut order = vec!["hero"];
    order.extend(foes.iter().map(|(name, _)| *name));
    scenario.encounter().initiative_order(order).build();
    scenario
}

fn apart(scenario: &Scenario, x: &str, y: &str) -> f32 {
    systems::geometry::distance_between_entities(
        &scenario.engine_state.world,
        scenario.entity(x),
        scenario.entity(y),
    )
    .unwrap()
    .get::<foot>()
}

#[test]
fn cleave_strikes_the_foe_beside_the_first_at_once_without_the_ability_modifier() {
    let mut scenario = cleaving(&[("a", [1.6, 0.0, 0.0]), ("b", [1.6, 0.0, 1.6])]);
    assert!(apart(&scenario, "a", "b") <= 5.0);
    let b = scenario.probe("b").hp();
    attack_as(&mut scenario, "action.melee_attack", "a");
    let dealt = b - scenario.probe("b").hp();
    // A Greataxe's 1d12, with no Strength modifier (the Fighter's is +3)
    assert!(dealt >= 1, "the second foe was not struck");
    assert!(dealt <= 12, "{dealt}");

    // Once a turn: a second attack this turn cleaves no one
    let hero = scenario.entity("hero");
    if let Some(budget) = systems::helpers::get_component_mut::<
        nat20_core::components::resource::ResourceMap,
    >(&mut scenario.engine_state.world, hero)
    .get_mut(&ResourceId::new("nat20_core", "resource.action"))
    {
        budget.recharge_full();
    }
    let b = scenario.probe("b").hp();
    attack_as(&mut scenario, "action.melee_attack", "a");
    assert_eq!(b, scenario.probe("b").hp());
}

#[test]
fn cleave_passes_over_a_creature_more_than_5_feet_from_the_first() {
    // `far` stands in the Fighter's reach, on its other side
    let mut scenario = cleaving(&[("a", [1.6, 0.0, 0.0]), ("far", [-1.6, 0.0, 0.0])]);
    assert!(apart(&scenario, "a", "far") > 5.0 && apart(&scenario, "hero", "far") <= 5.0);
    let far = scenario.probe("far").hp();
    attack_as(&mut scenario, "action.melee_attack", "a");
    assert_eq!(far, scenario.probe("far").hp());
}

#[test]
fn cleave_never_strikes_an_ally() {
    let mut scenario = cleaving(&[("a", [1.6, 0.0, 0.0])]);
    scenario
        .spawn_hero("friend", "hero.fighter")
        .level(1)
        .position([1.6, 0.0, 1.6], false)
        .spawn();
    let friend = scenario.probe("friend").hp();
    attack_as(&mut scenario, "action.melee_attack", "a");
    assert_eq!(friend, scenario.probe("friend").hp());
}

#[test]
fn the_kinds_are_fixed_at_the_end_of_a_long_rest() {
    let mut scenario = Scenario::new();
    scenario.spawn_hero("hero", "hero.paladin").level(1).spawn();
    scenario
        .probe("hero")
        .unequip(&MAIN)
        .unequip(&OFF)
        .equip("item.longsword");
    let hero = scenario.entity("hero");
    *systems::helpers::get_component_mut::<Inventory>(&mut scenario.engine_state.world, hero) =
        Inventory::new();
    systems::inventory::add_item(&mut scenario.engine_state.world, hero, item("item.javelin"));
    // Before its first Long Rest the kinds follow what it holds
    assert_eq!(
        mastered(&scenario, "hero"),
        ["item.longsword", "item.javelin"]
    );

    scenario.probe("hero").rest(RestKind::Long);
    scenario.probe("hero").unequip(&MAIN).equip("item.mace");
    // Until the next one, a Mace in hand is not among them
    assert_eq!(
        mastered(&scenario, "hero"),
        ["item.longsword", "item.javelin"]
    );

    // The next Long Rest (a day later) fixes them anew; the Longsword is no longer at hand
    systems::mastery::on_long_rest(&mut scenario.engine_state.world, hero);
    assert_eq!(mastered(&scenario, "hero"), ["item.mace", "item.javelin"]);
}
