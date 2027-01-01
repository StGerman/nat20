//! Wild Shape (ENG-82): the new trades design's §5 rules W1 and W3 to W8 as a
//! kit, tested on a bare creature (a level 2 Fighter in chain mail) given the
//! action and its uses: a Beast's form laid over a creature and lifted again
//! (`components::effects::form`).
//!
//! SRD 5.2.1, Druid, Wild Shape: "Your game statistics are replaced by the
//! Beast's stat block, but you retain your creature type; Hit Points; Hit Point
//! Dice; Intelligence, Wisdom, and Charisma scores; class features; languages;
//! and feats."

use nat20_core::{
    components::{
        ability::{Ability, AbilityScoreMap},
        damage::DamageType,
        health::hit_points::HitPoints,
        id::{ActionId, FeatId, ItemId, ResourceId},
        items::{equipment::slots::EquipmentSlot, inventory::Inventory},
        modifier::{FlatModifiable, ModifierSource},
        resource::{
            RechargeRule, ResourceBudget, ResourceBudgetKind, ResourceMap, ResourceMergePolicy,
        },
        skill::{Skill, SkillSet},
        species::CreatureSize,
        spells::spellbook::{GrantedSpellSource, SpellSource},
    },
    systems::{self, actions::ActionUsabilityError, time::RestKind},
    test_utils::scenario::{Operator, Scenario},
};
use uom::si::length::foot;

const WILD_SHAPE: &str = "action.druid.wild_shape";
const LEAVE: &str = "action.druid.leave_wild_shape";
const USES: &str = "resource.druid.wild_shape";
const IN_FORM: &str = "effect.druid.wild_shape";
const WOLF: &str = "effect.druid.wild_shape_wolf";
const RAT: &str = "effect.druid.wild_shape_rat";

/// The creature's own numbers, to see them come back
#[derive(Debug, PartialEq)]
struct Sheet {
    armor_class: i32,
    speed: i32,
    size: CreatureSize,
    strength: i32,
    dexterity: i32,
    constitution: i32,
    wisdom: i32,
    hit_points: (u32, u32),
    armor: Option<ItemId>,
    main_hand: Option<ItemId>,
    inventory: usize,
}

fn sheet(scenario: &mut Scenario, handle: &str) -> Sheet {
    let entity = scenario.entity(handle);
    let world = &scenario.engine_state.world;
    let scores = (*systems::helpers::get_component::<AbilityScoreMap>(world, entity)).clone();
    let hit_points = (*systems::helpers::get_component::<HitPoints>(world, entity)).clone();
    let size = (*systems::helpers::get_component::<CreatureSize>(world, entity)).clone();
    let loadout = systems::loadout::loadout(world, entity);
    let armor = loadout.item_in_slot(&EquipmentSlot::Armor).cloned();
    let main_hand = loadout.item_in_slot(&EquipmentSlot::MeleeMainHand).cloned();
    drop(loadout);
    let inventory = systems::helpers::get_component::<
        nat20_core::components::items::inventory::Inventory,
    >(world, entity)
    .items()
    .len();
    let total_scores = (
        scores.get(&Ability::Strength).total(),
        scores.get(&Ability::Dexterity).total(),
        scores.get(&Ability::Constitution).total(),
        scores.get(&Ability::Wisdom).total(),
    );
    let probe = scenario.probe(handle);
    Sheet {
        armor_class: probe.armor_class(),
        speed: probe.movement_speed().get::<foot>().round() as i32,
        size,
        strength: total_scores.0,
        dexterity: total_scores.1,
        constitution: total_scores.2,
        wisdom: total_scores.3,
        hit_points: (hit_points.current(), hit_points.max()),
        armor,
        main_hand,
        inventory,
    }
}

/// A level 2 Fighter given Wild Shape and its two uses
fn druid() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("druid", "hero.fighter")
        .level(2)
        .faction("faction.players")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    let entity = scenario.entity("druid");
    systems::actions::add_action(
        &mut scenario.engine_state.world,
        entity,
        &ActionId::from(WILD_SHAPE),
    );
    systems::helpers::get_component_mut::<ResourceMap>(&mut scenario.engine_state.world, entity)
        .add(
            ResourceId::from(USES),
            ResourceBudgetKind::Flat(
                ResourceBudget::with_max_uses(2, ModifierSource::Custom("test".into())).unwrap(),
            ),
            &ResourceMergePolicy::add_all(),
        )
        .unwrap();
    // The forms these tests take, as a Druid's Known Forms would teach them
    systems::helpers::get_component_mut::<Vec<FeatId>>(&mut scenario.engine_state.world, entity)
        .extend(
            ["wolf", "rat", "spider", "riding_horse"]
                .map(|beast| FeatId::new("nat20_core", format!("feat.wild_shape.{beast}"))),
        );
    scenario
}

fn shift(scenario: &mut Scenario, beast: &str) {
    scenario
        .probe("druid")
        .act(WILD_SHAPE)
        .variant(format!("variant.wild_shape.{beast}").as_str())
        .perform();
}

/// Leaves the form on her next turn: the Bonus Action went on taking it
fn leave(scenario: &mut Scenario) {
    scenario.probe("druid").end_turn();
    scenario.probe("druid").act(LEAVE).perform();
}

#[test]
fn a_level_2_druid_as_a_wolf() {
    let mut scenario = druid();
    let own = sheet(&mut scenario, "druid");
    shift(&mut scenario, "wolf");
    scenario
        .probe("druid")
        .assert_effect(WOLF)
        .assert_effect(IN_FORM);

    let wolf = sheet(&mut scenario, "druid");
    // The Wolf's Armor Class (10 + its Dexterity 15), Speed, size and Strength,
    // Dexterity and Constitution
    assert_eq!(wolf.armor_class, 12);
    assert_eq!(wolf.speed, 40);
    assert_eq!(wolf.size, CreatureSize::Medium);
    assert_eq!(
        (wolf.strength, wolf.dexterity, wolf.constitution),
        (14, 15, 12)
    );
    // Her own Hit Points and Wisdom
    assert_eq!(wolf.hit_points, own.hit_points);
    assert_eq!(wolf.wisdom, own.wisdom);
}

#[test]
fn what_she_wore_and_carried_merges_into_the_form() {
    let mut scenario = druid();
    let own = sheet(&mut scenario, "druid");
    assert!(own.armor.is_some());
    shift(&mut scenario, "wolf");
    let wolf = sheet(&mut scenario, "druid");
    assert_eq!(wolf.armor, None);
    // The Wolf's Bite is her attack
    assert_eq!(wolf.main_hand, Some(ItemId::from("item.wolf_bite")));

    leave(&mut scenario);
    assert_eq!(sheet(&mut scenario, "druid"), own);
}

/// The druid's coins, in copper, and how many of `item` she carries
fn holds(scenario: &Scenario, item: &str) -> (u64, usize) {
    let world = &scenario.engine_state.world;
    let inventory = systems::helpers::get_component::<Inventory>(world, scenario.entity("druid"));
    (
        inventory.money().total_in_copper(),
        inventory.count(&ItemId::from(item)),
    )
}

/// Coins stay at hand in a form, and what is given to a wolf is the druid's
/// when she is herself again; the wolf's bite is not
#[test]
fn what_she_comes_by_in_a_form_is_hers() {
    const POTION: &str = "item.potion_of_healing";
    let mut scenario = druid();
    let entity = scenario.entity("druid");
    let give = |scenario: &mut Scenario, coins: &str| {
        let world = &mut scenario.engine_state.world;
        systems::helpers::get_component_mut::<Inventory>(world, entity)
            .add_money(coins.parse().unwrap());
        systems::inventory::add_item(world, entity, ItemId::from(POTION));
    };
    let (coins, potions) = holds(&scenario, POTION);
    give(&mut scenario, "5 GP");
    shift(&mut scenario, "wolf");
    assert_eq!(holds(&scenario, POTION), (coins + 500, 0));
    give(&mut scenario, "2 GP");

    leave(&mut scenario);
    assert_eq!(holds(&scenario, POTION), (coins + 700, potions + 2));
    assert_eq!(holds(&scenario, "item.wolf_bite").1, 0);
}

/// A magic item that merged into the form does nothing there, and a rest in the
/// form does not end the attunement to it
#[test]
fn an_attunement_outlasts_a_rest_in_a_form() {
    let stone = ItemId::from("item.stone_of_good_luck");
    let luck = |scenario: &Scenario| {
        let world = &scenario.engine_state.world;
        systems::effects::effects(world, scenario.entity("druid"))
            .iter()
            .any(|(_, effect)| effect.source == ModifierSource::Item(stone.clone()))
    };
    let mut scenario = druid();
    let entity = scenario.entity("druid");
    let engine = &mut scenario.engine_state;
    systems::inventory::add_item(&mut engine.world, entity, stone.clone());
    systems::attunement::attune(engine, entity, &stone).unwrap();
    assert!(luck(&scenario));
    shift(&mut scenario, "wolf");
    assert!(!luck(&scenario));

    scenario.probe("druid").rest(RestKind::Short);
    let world = &scenario.engine_state.world;
    assert!(systems::attunement::is_attuned(world, entity, &stone));
    leave(&mut scenario);
    assert!(luck(&scenario));
}

#[test]
fn the_form_brings_the_beasts_traits_senses_and_skills() {
    let mut scenario = druid();
    shift(&mut scenario, "wolf");
    scenario
        .probe("druid")
        .assert_effect("effect.monster.pack_tactics")
        .assert_effect("effect.senses.darkvision_60");
    let entity = scenario.entity("druid");
    let stealth_proficient = |scenario: &Scenario| {
        systems::helpers::get_component::<SkillSet>(&scenario.engine_state.world, entity)
            .get(&Skill::Stealth)
            .proficiency()
            .is_some()
    };
    assert!(stealth_proficient(&scenario));

    leave(&mut scenario);
    scenario
        .probe("druid")
        .assert_no_effect("effect.monster.pack_tactics")
        .assert_no_effect(IN_FORM)
        .assert_no_effect(WOLF);
    assert!(!stealth_proficient(&scenario));
}

#[test]
fn wild_shape_is_a_bonus_action_that_spends_a_use() {
    let mut scenario = druid();
    shift(&mut scenario, "wolf");
    scenario
        .probe("druid")
        .assert_resource(USES, Operator::Equal(1))
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource("resource.action", Operator::Equal(1));

    let entity = scenario.entity("druid");
    systems::resources::recharge(
        &mut scenario.engine_state.world,
        entity,
        &RechargeRule::Rest(RestKind::Short),
    );
    scenario
        .probe("druid")
        .assert_resource(USES, Operator::Equal(2));
}

#[test]
fn no_spell_is_offered_in_a_form() {
    let mut scenario = druid();
    shift(&mut scenario, "wolf");
    scenario.probe("druid").end_turn();
    let entity = scenario.entity("druid");
    let spell: nat20_core::components::id::SpellId =
        "nat20_core::spell.healing_word".parse().unwrap();
    let source = SpellSource::Granted {
        source: GrantedSpellSource::Species("nat20_core::species.human".parse().unwrap()),
        level: 1,
    };
    systems::spells::add_spell(&mut scenario.engine_state, entity, &spell, &source).unwrap();
    let action = nat20_core::registry::registry::SpellsRegistry::get(&spell)
        .unwrap()
        .action()
        .id()
        .clone();
    let known = systems::actions::all_actions(&scenario.engine_state, entity);
    let (context, cost) = known
        .get(&action)
        .and_then(|contexts| contexts.first())
        .cloned()
        .expect("she knows Healing Word");
    let refused = systems::actions::action_usable(
        &scenario.engine_state,
        entity,
        &action,
        None,
        &context,
        &cost,
        &[],
    );
    assert!(
        matches!(&refused, Err(ActionUsabilityError::UsabilityFunctionError(reason)) if reason.contains("can't cast spells")),
        "{refused:?}"
    );
}

#[test]
fn the_form_ends_when_she_is_incapacitated() {
    let mut scenario = druid();
    let own = sheet(&mut scenario, "druid");
    shift(&mut scenario, "wolf");
    scenario
        .probe("druid")
        .apply_effect("effect.condition.incapacitated");
    scenario.engine_state.update(0.0);
    scenario.probe("druid").assert_no_effect(WOLF);
    let back = sheet(&mut scenario, "druid");
    assert_eq!(back.armor_class, own.armor_class);
    assert_eq!(back.strength, own.strength);
}

/// "... but shapeshifting doesn't break your Concentration or otherwise interfere with
/// a spell you've already cast."
#[test]
fn concentration_on_a_spell_already_cast_holds_in_and_out_of_a_form() {
    const SENSING: &str = "effect.spell.detect_magic";
    let mut scenario = druid();
    let entity = scenario.entity("druid");
    let source = SpellSource::Granted {
        source: GrantedSpellSource::Species("nat20_core::species.human".parse().unwrap()),
        level: 1,
    };
    let spell = "nat20_core::spell.detect_magic".parse().unwrap();
    systems::spells::add_spell(&mut scenario.engine_state, entity, &spell, &source).unwrap();
    scenario
        .probe("druid")
        .act("action.detect_magic")
        // Cast with its use, not as a Ritual
        .context_filter(|context, _| context.spell.as_ref().is_some_and(|spell| !spell.ritual))
        .perform();
    scenario.probe("druid").assert_concentration(SENSING);

    shift(&mut scenario, "wolf");
    scenario
        .probe("druid")
        .assert_effect(WOLF)
        .assert_effect(SENSING)
        .assert_concentration(SENSING);

    leave(&mut scenario);
    scenario
        .probe("druid")
        .assert_no_effect(WOLF)
        .assert_effect(SENSING)
        .assert_concentration(SENSING);
}

/// "... or die": a death that leaves no time to be Incapacitated first
#[test]
fn the_form_ends_when_she_dies() {
    let mut scenario = druid();
    let own = sheet(&mut scenario, "druid");
    shift(&mut scenario, "riding_horse");
    let entity = scenario.entity("druid");
    systems::health::die(&mut scenario.engine_state, entity, None);
    scenario
        .probe("druid")
        .assert_no_effect("effect.druid.wild_shape_riding_horse")
        .assert_no_effect(IN_FORM);
    assert!(!systems::health::is_alive(
        &scenario.engine_state.world,
        entity
    ));
    let back = sheet(&mut scenario, "druid");
    assert_eq!(back.size, own.size);
    assert_eq!(back.strength, own.strength);
    assert_eq!(back.armor, own.armor);
    assert_eq!(back.inventory, own.inventory);
}

#[test]
fn at_0_hit_points_she_is_herself_and_unconscious() {
    let mut scenario = druid();
    let own = sheet(&mut scenario, "druid");
    shift(&mut scenario, "wolf");
    scenario
        .probe("druid")
        .damage(own.hit_points.0, DamageType::Slashing);
    scenario
        .probe("druid")
        .assert_no_effect(WOLF)
        .assert_effect("effect.condition.unconscious");
    let back = sheet(&mut scenario, "druid");
    assert_eq!(back.hit_points.0, 0);
    assert_eq!(back.strength, own.strength);
    assert_eq!(back.size, own.size);
    assert_eq!(back.armor, own.armor);
}

#[test]
fn another_form_takes_the_place_of_the_first() {
    let mut scenario = druid();
    let own = sheet(&mut scenario, "druid");
    shift(&mut scenario, "wolf");
    scenario.probe("druid").end_turn();
    shift(&mut scenario, "rat");
    scenario.engine_state.update(0.0);
    scenario
        .probe("druid")
        .assert_no_effect(WOLF)
        .assert_effect(RAT)
        .assert_effect_instances(IN_FORM, 1);
    let rat = sheet(&mut scenario, "druid");
    assert_eq!(rat.size, CreatureSize::Tiny);
    assert_eq!(rat.speed, 20);
    assert_eq!(rat.main_hand, Some(ItemId::from("item.rat_bite")));

    leave(&mut scenario);
    assert_eq!(sheet(&mut scenario, "druid"), own);
}

#[test]
fn the_form_never_reads_the_blocks_hit_points() {
    let mut scenario = druid();
    let own = sheet(&mut scenario, "druid");
    // A Riding Horse has 13 Hit Points and the Rat 1: neither is hers
    shift(&mut scenario, "riding_horse");
    assert_eq!(sheet(&mut scenario, "druid").hit_points, own.hit_points);
    assert_eq!(sheet(&mut scenario, "druid").size, CreatureSize::Large);
}
