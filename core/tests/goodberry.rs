//! Goodberry (SRD 5.2.1): berries that are there only while the spell is. What the spell makes
//! and how it goes is core's `systems/made_items.rs`.

use nat20_core::{
    components::{
        damage::DamageType,
        exhaustion::Hunger,
        id::{EffectId, ItemId, SpeciesId, SpellId},
        items::inventory::InventoryItemIdentifier,
        spells::spellbook::{GrantedSpellSource, SpellSource},
        time::{TimeMode, TimeStep},
    },
    entities::item::WorldItem,
    systems::{
        self,
        exhaustion::{Meal, end_of_day},
        inventory::ItemLocation,
    },
    test_utils::scenario::Scenario,
};

const CAST: &str = "action.goodberry";
const SPELL: &str = "spell.goodberry";
const EAT: &str = "action.item.eat_goodberry";
const SUSTAINED: &str = "effect.spell.goodberry_sustained";
const KINDS: usize = 16;

/// Two heroes who know the spell, and a fighter who does not
fn camp() -> Scenario {
    let mut scenario = Scenario::new();
    for (handle, hero, x) in [
        ("caster", "hero.wizard", 0.0),
        ("other", "hero.wizard", 1.0),
        ("fighter", "hero.fighter", 2.0),
    ] {
        scenario
            .spawn_hero(handle, hero)
            .level(4)
            .position([x, 0.0, 0.0], false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    for handle in ["caster", "other"] {
        let entity = scenario.entity(handle);
        systems::spells::add_spell(
            &mut scenario.engine_state,
            entity,
            &SpellId::from(SPELL),
            &SpellSource::Granted {
                source: GrantedSpellSource::Species(
                    "nat20_core::species.human".parse::<SpeciesId>().unwrap(),
                ),
                level: 1,
            },
        )
        .unwrap();
    }
    scenario
}

fn cast(scenario: &mut Scenario, handle: &str) {
    recharge(scenario, handle);
    scenario.act(handle, CAST).perform();
}

fn recharge(scenario: &mut Scenario, handle: &str) {
    let entity = scenario.entity(handle);
    systems::time::on_turn_start(&mut scenario.engine_state, entity);
}

fn kind(number: usize) -> ItemId {
    ItemId::new("nat20_core", format!("item.goodberry_{number}"))
}

/// Passes `hours` on the creature's own clock, and sweeps what expired
fn hours(scenario: &mut Scenario, handle: &str, hours: f32) {
    let entity = scenario.entity(handle);
    systems::time::set_time_mode(&mut scenario.engine_state.world, entity, TimeMode::RealTime);
    let delta_seconds = hours * 60.0 * 60.0;
    let step = TimeStep::RealTime { delta_seconds };
    systems::time::advance_time(&mut scenario.engine_state, entity, step);
    scenario.engine_state.update(0.0);
}

/// How many of each kind the creature carries, the kinds it has none of left out
fn berries(scenario: &Scenario, handle: &str) -> Vec<(usize, usize)> {
    let world = &scenario.engine_state.world;
    (1..=KINDS)
        .map(|n| {
            let count = systems::inventory::item_count(world, scenario.entity(handle), &kind(n));
            (n, count)
        })
        .filter(|(_, count)| *count > 0)
        .collect()
}

fn lying(scenario: &Scenario) -> usize {
    scenario
        .engine_state
        .world
        .query::<&WorldItem>()
        .iter()
        .count()
}

fn end_spell(scenario: &mut Scenario, handle: &str, number: usize) {
    let entity = scenario.entity(handle);
    let removed = systems::effects::remove_effects_by_filter(
        &mut scenario.engine_state,
        entity,
        |instance| instance.item == Some(kind(number)),
    );
    assert_eq!(removed.len(), 1);
}

fn give(scenario: &mut Scenario, from: &str, to: &str, number: usize, count: usize) {
    let (from, to) = (scenario.entity(from), scenario.entity(to));
    for _ in 0..count {
        let world = &mut scenario.engine_state.world;
        assert!(systems::inventory::give_item(
            world,
            from,
            to,
            &kind(number)
        ));
    }
}

#[test]
fn ten_berries_come_and_a_bonus_action_eats_one() {
    let mut scenario = camp();
    cast(&mut scenario, "caster");
    assert_eq!(berries(&scenario, "caster"), [(1, 10)]);

    give(&mut scenario, "caster", "fighter", 1, 1);
    scenario.probe("fighter").damage(5, DamageType::Slashing);
    let hurt = scenario.probe("fighter").hp();
    scenario.act("fighter", EAT).perform();
    assert_eq!(scenario.probe("fighter").hp(), hurt + 1);
    assert_eq!(
        scenario.probe("fighter").resource("resource.bonus_action"),
        0
    );
    assert_eq!(scenario.probe("fighter").resource("resource.action"), 1);
    scenario
        .probe("fighter")
        .assert_effect(SUSTAINED)
        .assert_no_action(EAT);
    assert_eq!(berries(&scenario, "caster"), [(1, 9)]);
}

#[test]
fn a_berry_is_food_for_one_day() {
    let mut scenario = camp();
    cast(&mut scenario, "caster");
    let caster = scenario.entity("caster");
    scenario.act("caster", EAT).perform();

    let days = |scenario: &Scenario| {
        let world = &scenario.engine_state.world;
        world.get::<&Hunger>(caster).unwrap().days_without_food
    };
    // However long ago it was eaten when the day is counted
    hours(&mut scenario, "caster", 25.0);
    assert_eq!(
        end_of_day(&mut scenario.engine_state, caster, 0),
        Meal::Full
    );
    assert_eq!(days(&scenario), 0);
    scenario.probe("caster").assert_no_effect(SUSTAINED);
    assert_eq!(
        end_of_day(&mut scenario.engine_state, caster, 0),
        Meal::Nothing
    );
    assert_eq!(days(&scenario), 1);
}

#[test]
fn what_is_left_goes_with_the_spell_wherever_it_is() {
    let mut scenario = camp();
    cast(&mut scenario, "caster");
    cast(&mut scenario, "other");
    assert_eq!(berries(&scenario, "other"), [(2, 10)]);
    give(&mut scenario, "caster", "fighter", 1, 3);
    give(&mut scenario, "other", "fighter", 2, 2);
    scenario.probe("fighter").drop_item(
        ItemLocation::Inventory(InventoryItemIdentifier::id(kind(1))),
        "dropped",
    );
    assert_eq!(lying(&scenario), 1);

    end_spell(&mut scenario, "caster", 1);
    assert_eq!(berries(&scenario, "caster"), []);
    assert_eq!(berries(&scenario, "fighter"), [(2, 2)]);
    assert_eq!(berries(&scenario, "other"), [(2, 8)]);
    assert_eq!(lying(&scenario), 0);
}

#[test]
fn the_spell_ends_after_24_hours() {
    let mut scenario = camp();
    cast(&mut scenario, "caster");
    give(&mut scenario, "caster", "fighter", 1, 3);
    hours(&mut scenario, "caster", 23.9);
    assert_eq!(berries(&scenario, "fighter"), [(1, 3)]);
    hours(&mut scenario, "caster", 0.2);
    assert_eq!(berries(&scenario, "fighter"), []);
    assert_eq!(berries(&scenario, "caster"), []);
}

#[test]
fn a_second_casting_has_berries_of_its_own() {
    let mut scenario = camp();
    cast(&mut scenario, "caster");
    cast(&mut scenario, "caster");
    assert_eq!(berries(&scenario, "caster"), [(1, 10), (2, 10)]);
    end_spell(&mut scenario, "caster", 1);
    assert_eq!(berries(&scenario, "caster"), [(2, 10)]);
}

#[test]
fn a_kind_eaten_up_serves_again_and_its_old_spell_takes_nothing() {
    let mut scenario = camp();
    cast(&mut scenario, "caster");
    let caster = scenario.entity("caster");
    while systems::inventory::use_up_item(&mut scenario.engine_state.world, caster, &kind(1)) {}

    cast(&mut scenario, "other");
    assert_eq!(berries(&scenario, "other"), [(1, 10)]);
    scenario
        .probe("caster")
        .assert_no_effect("effect.spell.goodberry");
}

#[test]
fn the_last_free_kind_is_the_last_casting_and_the_next_costs_nothing() {
    let mut scenario = camp();
    let fighter = scenario.entity("fighter");
    for number in 2..=KINDS {
        systems::inventory::add_item(&mut scenario.engine_state.world, fighter, kind(number));
    }
    cast(&mut scenario, "caster");
    assert_eq!(berries(&scenario, "caster"), [(1, 10)]);
    recharge(&mut scenario, "caster");
    scenario.act("caster", CAST).assert_perform_fails();
    assert_eq!(scenario.probe("caster").resource("resource.action"), 1);
    assert_eq!(berries(&scenario, "caster"), [(1, 10)]);
}

#[test]
fn a_casting_under_way_has_a_kind_promised_to_it() {
    let mut scenario = camp();
    let fighter = scenario.entity("fighter");
    for number in 2..=KINDS {
        systems::inventory::add_item(&mut scenario.engine_state.world, fighter, kind(number));
    }
    scenario.act("caster", CAST).auto_update(false).perform();
    assert_eq!(berries(&scenario, "caster"), []);
    scenario.act("other", CAST).assert_perform_fails();
    assert_eq!(scenario.probe("other").resource("resource.action"), 1);
    scenario.update(1.0);
    assert_eq!(berries(&scenario, "caster"), [(1, 10)]);
}

#[test]
fn berries_whose_caster_is_gone_are_gone_at_dawn() {
    let mut scenario = camp();
    cast(&mut scenario, "caster");
    cast(&mut scenario, "other");
    give(&mut scenario, "caster", "fighter", 1, 3);
    give(&mut scenario, "other", "fighter", 2, 3);
    scenario.despawn("caster");
    assert_eq!(berries(&scenario, "fighter"), [(1, 3), (2, 3)]);

    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    assert_eq!(berries(&scenario, "fighter"), [(2, 3)]);
}

#[test]
fn a_save_keeps_the_berries_and_their_end() {
    let mut scenario = camp();
    cast(&mut scenario, "caster");
    give(&mut scenario, "caster", "fighter", 1, 3);
    scenario.save().unwrap();
    scenario.load(true).unwrap();
    assert_eq!(berries(&scenario, "caster"), [(1, 7)]);
    end_spell(&mut scenario, "caster", 1);
    assert_eq!(berries(&scenario, "fighter"), []);
}
