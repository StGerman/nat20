//! SRD 5.2.1, "Vision and Light", "Unseen Attackers and Targets" and Conditions >
//! Blinded: Bright Light, Dim Light (Lightly Obscured) and Darkness (Heavily Obscured);
//! a creature trying to see in Darkness is Blinded; Darkvision sees one step brighter
//! within its range; a Torch, Lamp or Lantern casts light around its carrier.

extern crate nat20_core;

use nat20_core::{
    components::{
        d20::{D20CheckDC, D20CheckKind, RollMode},
        id::{EffectId, ItemId},
        items::{
            equipment::slots::EquipmentSlot,
            inventory::{InventoryItemIdentifier, ItemIdFilter},
        },
        modifier::{ModifierMap, ModifierSource},
        skill::Skill,
        time::TimeMode,
        vision::LightLevel,
    },
    systems::{self, inventory::ItemLocation, vision},
    test_utils::scenario::{Operator, Scenario},
};

const TORCH: &str = "item.torch";
const LAMP: &str = "item.lamp";
const OIL: &str = "item.oil";

/// A Halfling Fighter (no Darkvision) with a Goblin Warrior (Darkvision 60 ft.) beside it,
/// in the given light
fn scenario(light: LightLevel) -> Scenario {
    let mut scenario = Scenario::new();
    scenario.engine_state.ambient_light = light;
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .species("species.halfling", None)
        .level(1)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    scenario
}

fn halfling(scenario: &mut Scenario, handle: &str, at: [f32; 3]) {
    scenario
        .spawn_hero(handle, "hero.fighter")
        .species("species.halfling", None)
        .level(1)
        .position(at, false)
        .spawn();
}

fn attack(scenario: &mut Scenario, attacker: &str, target: &str) -> (RollMode, Vec<String>) {
    let check = scenario.probe(attacker).preview_attack_roll(
        target,
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
    );
    let tracker = check.advantage_tracker();
    let sources = tracker
        .summary()
        .keys()
        .map(|source| source.to_string())
        .collect();
    (tracker.roll_mode(), sources)
}

fn blinded() -> ModifierSource {
    ModifierSource::Effect(EffectId::from(vision::BLINDED))
}

fn blinded_target() -> ModifierSource {
    ModifierSource::Effect(EffectId::from(vision::BLINDED_TARGET))
}

fn perception(scenario: &mut Scenario, handle: &str) -> RollMode {
    scenario.probe(handle).d20_check(&D20CheckDC::Skill {
        skill: Skill::Perception,
        dc: ModifierMap::from(ModifierSource::Custom("Test check".into()), 10).evaluate(),
    });
    let modes: Vec<RollMode> = scenario
        .event_filter()
        .actor(handle)
        .filter()
        .iter()
        .filter_map(|event| match &event.kind {
            nat20_core::engine::event::EventKind::D20CheckPerformed { result, .. }
                if result.check.kind() == &D20CheckKind::Skill(Skill::Perception) =>
            {
                Some(result.advantage_tracker().roll_mode())
            }
            _ => None,
        })
        .collect();
    *modes.last().expect("a Perception check was made")
}

fn give(scenario: &mut Scenario, handle: &str, item: &str, count: usize) {
    let entity = scenario.entity(handle);
    for _ in 0..count {
        systems::inventory::add_item(&mut scenario.engine_state.world, entity, ItemId::from(item));
    }
}

fn count(scenario: &Scenario, handle: &str, item: &str) -> usize {
    systems::inventory::item_count(
        &scenario.engine_state.world,
        scenario.entity(handle),
        &ItemId::from(item),
    )
}

#[test]
fn in_bright_light_nobody_is_blinded() {
    let mut scenario = scenario(LightLevel::Bright);
    assert_eq!(
        attack(&mut scenario, "fighter", "goblin").0,
        RollMode::Normal
    );
    assert_eq!(
        attack(&mut scenario, "goblin", "fighter").0,
        RollMode::Normal
    );
}

#[test]
fn in_darkness_a_creature_without_darkvision_attacks_as_blinded() {
    let mut scenario = scenario(LightLevel::Darkness);
    let (mode, sources) = attack(&mut scenario, "fighter", "goblin");
    assert_eq!(mode, RollMode::Disadvantage);
    assert!(sources.contains(&blinded().to_string()));
}

#[test]
fn in_darkness_attacks_against_a_creature_that_can_t_see_have_advantage() {
    let mut scenario = scenario(LightLevel::Darkness);
    // The goblin sees the fighter by Darkvision; the fighter can't see the goblin
    let (mode, sources) = attack(&mut scenario, "goblin", "fighter");
    assert_eq!(mode, RollMode::Advantage);
    assert!(sources.contains(&blinded_target().to_string()));
    assert!(!sources.contains(&blinded().to_string()));
}

#[test]
fn when_neither_side_sees_the_other_advantage_and_disadvantage_cancel() {
    let mut scenario = scenario(LightLevel::Darkness);
    halfling(&mut scenario, "other", [-1.0, 0.0, 0.0]);
    let (mode, sources) = attack(&mut scenario, "fighter", "other");
    assert_eq!(mode, RollMode::Normal);
    assert!(sources.contains(&blinded().to_string()));
    assert!(sources.contains(&blinded_target().to_string()));
}

#[test]
fn darkvision_sees_darkness_as_dim_light_within_its_range_only() {
    let mut scenario = scenario(LightLevel::Darkness);
    // 60 ft. is about 18.3 m: one halfling within, one beyond
    halfling(&mut scenario, "near", [10.0, 0.0, 0.0]);
    halfling(&mut scenario, "far", [25.0, 0.0, 0.0]);
    let (_, near) = attack(&mut scenario, "goblin", "near");
    assert!(!near.contains(&blinded().to_string()));
    let (_, far) = attack(&mut scenario, "goblin", "far");
    assert!(far.contains(&blinded().to_string()));
}

#[test]
fn dim_light_gives_disadvantage_on_perception_but_not_on_attacks() {
    let mut scenario = scenario(LightLevel::Dim);
    assert_eq!(perception(&mut scenario, "fighter"), RollMode::Disadvantage);
    assert_eq!(
        attack(&mut scenario, "fighter", "goblin").0,
        RollMode::Normal
    );
    assert_eq!(
        attack(&mut scenario, "goblin", "fighter").0,
        RollMode::Normal
    );
}

#[test]
fn dim_light_lowers_passive_perception_by_5() {
    let mut scenario = scenario(LightLevel::Bright);
    let fighter = scenario.entity("fighter");
    let bright = systems::d20::passive_score(&scenario.engine_state, fighter, Skill::Perception);
    scenario.engine_state.ambient_light = LightLevel::Dim;
    let dim = systems::d20::passive_score(&scenario.engine_state, fighter, Skill::Perception);
    assert_eq!(dim, bright - 5);
}

#[test]
fn a_blinded_creature_has_disadvantage_on_perception_in_bright_light() {
    let mut scenario = scenario(LightLevel::Bright);
    scenario.probe("fighter").apply_effect(vision::BLINDED);
    assert_eq!(perception(&mut scenario, "fighter"), RollMode::Disadvantage);
}

#[test]
fn darkvision_stays_while_another_instance_of_its_effect_lasts() {
    let mut scenario = scenario(LightLevel::Darkness);
    let fighter = scenario.entity("fighter");
    let darkvision = "effect.senses.darkvision_60";
    scenario
        .probe("fighter")
        .apply_effect(darkvision)
        .apply_effect(darkvision);
    let removed = systems::effects::remove_effects_by_id(
        &mut scenario.engine_state,
        fighter,
        &EffectId::from(darkvision),
    );
    assert_eq!(removed.len(), 2);
    assert_eq!(vision::darkvision_feet(&scenario.engine_state, fighter), 0);

    scenario
        .probe("fighter")
        .apply_effect(darkvision)
        .apply_effect(darkvision);
    let first = systems::effects::effects(&scenario.engine_state.world, fighter)
        .iter()
        .find(|(_, instance)| instance.effect_id == EffectId::from(darkvision))
        .map(|(id, _)| id.clone())
        .expect("an instance");
    systems::effects::remove_effect(&mut scenario.engine_state, fighter, &first);
    assert_eq!(vision::darkvision_feet(&scenario.engine_state, fighter), 60);
}

#[test]
fn bright_light_gives_no_disadvantage_on_perception() {
    let mut scenario = scenario(LightLevel::Bright);
    assert_eq!(perception(&mut scenario, "fighter"), RollMode::Normal);
}

#[test]
fn darkvision_reads_dim_light_as_bright_for_perception() {
    let mut scenario = scenario(LightLevel::Dim);
    scenario
        .spawn_hero("dwarf", "hero.fighter")
        .species("species.dwarf", None)
        .level(1)
        .position([0.0, 3.0, 0.0], false)
        .spawn();
    assert_eq!(perception(&mut scenario, "dwarf"), RollMode::Normal);
}

#[test]
fn a_lit_torch_lights_its_radius_and_no_further() {
    let mut scenario = scenario(LightLevel::Darkness);
    // 20 ft. Bright is about 6.1 m, and Dim to 40 ft. about 12.2 m
    halfling(&mut scenario, "dim", [10.0, 0.0, 0.0]);
    halfling(&mut scenario, "dark", [16.0, 0.0, 0.0]);
    give(&mut scenario, "fighter", TORCH, 2);
    scenario.act("fighter", "action.item.light_torch").perform();

    let fighter = scenario.entity("fighter");
    let goblin = scenario.entity("goblin");
    let dim = scenario.entity("dim");
    let dark = scenario.entity("dark");
    let state = &scenario.engine_state;
    assert_eq!(
        vision::light_seen(state, fighter, goblin),
        LightLevel::Bright
    );
    assert_eq!(vision::light_seen(state, fighter, dim), LightLevel::Dim);
    assert_eq!(
        vision::light_seen(state, fighter, dark),
        LightLevel::Darkness
    );

    assert_eq!(
        attack(&mut scenario, "fighter", "goblin").0,
        RollMode::Normal
    );
    assert_eq!(
        attack(&mut scenario, "goblin", "fighter").0,
        RollMode::Normal
    );
    let (_, far) = attack(&mut scenario, "fighter", "dark");
    assert!(far.contains(&blinded().to_string()));
}

#[test]
fn lighting_a_torch_is_a_bonus_action_and_burns_the_torch() {
    let mut scenario = scenario(LightLevel::Darkness);
    // The Fighter's pack holds 10 Torches
    assert_eq!(count(&scenario, "fighter", TORCH), 10);
    scenario.act("fighter", "action.item.light_torch").perform();
    assert_eq!(count(&scenario, "fighter", TORCH), 9);
    scenario
        .probe("fighter")
        .assert_effect("effect.light.torch")
        .assert_resource("resource.bonus_action", Operator::Equal(0));
}

#[test]
fn a_torch_s_light_ends_with_its_effect() {
    let mut scenario = scenario(LightLevel::Darkness);
    give(&mut scenario, "fighter", TORCH, 1);
    scenario.act("fighter", "action.item.light_torch").perform();
    assert_eq!(
        attack(&mut scenario, "fighter", "goblin").0,
        RollMode::Normal
    );

    let fighter = scenario.entity("fighter");
    systems::effects::remove_effects_by_id(
        &mut scenario.engine_state,
        fighter,
        &EffectId::from("effect.light.torch"),
    );
    assert_eq!(
        attack(&mut scenario, "fighter", "goblin").0,
        RollMode::Disadvantage
    );
}

#[test]
fn a_lamp_burns_a_flask_of_oil_and_can_t_be_lit_without_one() {
    let mut scenario = scenario(LightLevel::Darkness);
    // The Cleric's pack holds a Lamp and no Oil
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .level(1)
        .position([0.0, 1.0, 0.0], false)
        .spawn();
    assert_eq!(count(&scenario, "cleric", LAMP), 1);
    scenario
        .probe("cleric")
        .assert_action_unavailable("action.item.light_lamp");

    give(&mut scenario, "cleric", OIL, 1);
    scenario.act("cleric", "action.item.light_lamp").perform();
    assert_eq!(count(&scenario, "cleric", LAMP), 1);
    assert_eq!(count(&scenario, "cleric", OIL), 0);
    scenario.probe("cleric").assert_effect("effect.light.lamp");

    let cleric = scenario.entity("cleric");
    let goblin = scenario.entity("goblin");
    assert_eq!(
        vision::light_seen(&scenario.engine_state, cleric, goblin),
        LightLevel::Bright
    );
}

#[test]
fn the_blinded_condition_works_in_bright_light() {
    let mut scenario = scenario(LightLevel::Bright);
    scenario.probe("fighter").apply_effect(vision::BLINDED);
    assert_eq!(
        attack(&mut scenario, "fighter", "goblin").0,
        RollMode::Disadvantage
    );
    assert_eq!(
        attack(&mut scenario, "goblin", "fighter").0,
        RollMode::Advantage
    );
}

#[test]
fn species_and_monsters_carry_their_darkvision() {
    let mut scenario = Scenario::new();
    for (handle, species, feet) in [
        ("halfling", "species.halfling", 0),
        ("dragonborn", "species.dragonborn", 60),
        ("dwarf", "species.dwarf", 120),
        ("orc", "species.orc", 120),
    ] {
        let subspecies = (species == "species.dragonborn").then_some("subspecies.dragonborn.red");
        scenario
            .spawn_hero(handle, "hero.fighter")
            .species(species, subspecies)
            .level(1)
            .spawn();
        let entity = scenario.entity(handle);
        assert_eq!(
            vision::darkvision_feet(&scenario.engine_state, entity),
            feet,
            "{species}"
        );
    }
    for monster in [
        "goblin_warrior",
        "goblin_boss",
        "wolf",
        "mastiff",
        "giant_rat",
        "goblin_minion",
    ] {
        scenario
            .spawn_monster(monster, &format!("monster.{monster}"))
            .spawn();
        let entity = scenario.entity(monster);
        assert_eq!(
            vision::darkvision_feet(&scenario.engine_state, entity),
            60,
            "{monster}"
        );
    }
    scenario.spawn_monster("guard", "monster.guard").spawn();
    let guard = scenario.entity("guard");
    assert_eq!(vision::darkvision_feet(&scenario.engine_state, guard), 0);
}

#[test]
fn the_fighter_s_pack_carries_torches_and_oil_and_the_cleric_s_a_lamp() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(1)
        .spawn();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .level(1)
        .spawn();
    assert_eq!(count(&scenario, "fighter", TORCH), 10);
    assert_eq!(count(&scenario, "fighter", OIL), 2);
    assert_eq!(count(&scenario, "cleric", LAMP), 1);
}

#[test]
fn the_light_and_darkvision_survive_a_save_and_load() {
    let mut scenario = scenario(LightLevel::Darkness);
    give(&mut scenario, "fighter", TORCH, 1);
    scenario.act("fighter", "action.item.light_torch").perform();
    scenario.save().expect("saves");
    scenario.load(true).expect("loads");

    assert_eq!(scenario.engine_state.ambient_light, LightLevel::Darkness);
    let goblin = scenario.entity("goblin");
    assert_eq!(vision::darkvision_feet(&scenario.engine_state, goblin), 60);
    assert_eq!(
        attack(&mut scenario, "fighter", "goblin").0,
        RollMode::Normal
    );
}

#[test]
fn a_dropped_lamp_takes_its_light_from_the_carrier() {
    let mut scenario = scenario(LightLevel::Darkness);
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .level(1)
        .position([0.0, 1.0, 0.0], false)
        .spawn();
    let cleric = scenario.entity("cleric");
    let goblin = scenario.entity("goblin");
    let unlit = vision::light_seen(&scenario.engine_state, cleric, goblin);
    give(&mut scenario, "cleric", OIL, 1);
    scenario.act("cleric", "action.item.light_lamp").perform();
    scenario.probe("cleric").assert_effect("effect.light.lamp");

    scenario.probe("cleric").drop_item(
        ItemLocation::Inventory(InventoryItemIdentifier::Id {
            id: LAMP.into(),
            filter: ItemIdFilter::First,
        }),
        "lamp",
    );

    scenario
        .probe("cleric")
        .assert_no_effect("effect.light.lamp");
    assert_eq!(
        vision::light_seen(&scenario.engine_state, cleric, goblin),
        unlit,
        "the goblin is as dark to the cleric as before the lamp was lit"
    );
}
