//! One size up or down (SRD 5.2.1: Enlarge/Reduce and the Potion of Growth): the size, what every
//! limit by size then reads, Strength, damage, the save of an unwilling target, and the room it
//! takes to grow (`systems::size`).

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionContext,
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageRollResult},
        health::life_state::LifeState,
        id::{ActionVariantId, SpeciesId, SpellId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
        skill::Skill,
        species::CreatureSize,
        spells::spellbook::{GrantedSpellSource, SpellSource},
        time::TimeMode,
    },
    engine::event::EventKind,
    systems::{self, actions::ActionUsabilityError, size::stepped},
    test_utils::scenario::Scenario,
};
use parry3d::{na::Point3, shape::TriMesh};
use rstest::rstest;

const SPELL: &str = "action.enlarge_reduce";
const ENLARGED: &str = "effect.spell.enlarge_reduce.enlarge";
const REDUCED: &str = "effect.spell.enlarge_reduce.reduce";
const POTION: &str = "action.item.drink_potion_of_growth";
const MELEE: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

fn save(ability: Ability) -> D20CheckKind {
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(ability))
}

/// A wizard who knows the spell, a friend 3 m away and a foe 6 m away, one beside the other
fn scene() -> Scenario {
    let mut scenario = Scenario::new();
    for (handle, hero, faction, x) in [
        ("caster", "hero.wizard", "faction.players", 0.0),
        ("friend", "hero.fighter", "faction.players", 3.0),
        ("foe", "hero.fighter", "faction.goblins", 6.0),
    ] {
        scenario
            .spawn_hero(handle, hero)
            .level(5)
            .faction(faction)
            .position([x, 0.0, 0.0], false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    let caster = scenario.entity("caster");
    systems::spells::add_spell(
        &mut scenario.engine_state,
        caster,
        &SpellId::new("nat20_core", "spell.enlarge_reduce"),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species(
                "nat20_core::species.human".parse::<SpeciesId>().unwrap(),
            ),
            level: 2,
        },
    )
    .unwrap();
    scenario
}

fn variant(way: &str) -> ActionVariantId {
    format!("variant.enlarge_reduce.{way}").as_str().into()
}

fn cast(scenario: &mut Scenario, way: &str, target: &str) {
    scenario
        .probe("caster")
        .act(SPELL)
        .variant(variant(way))
        .target_entity(target)
        .perform();
}

fn size(scenario: &Scenario, handle: &str) -> CreatureSize {
    let world = &scenario.engine_state.world;
    (*systems::helpers::get_component::<CreatureSize>(world, scenario.entity(handle))).clone()
}

#[rstest]
#[case(CreatureSize::Medium, 1, CreatureSize::Large)]
#[case(CreatureSize::Medium, -1, CreatureSize::Small)]
#[case(CreatureSize::Gargantuan, 1, CreatureSize::Gargantuan)]
#[case(CreatureSize::Tiny, -1, CreatureSize::Tiny)]
fn a_step_is_one_category(
    #[case] size: CreatureSize,
    #[case] steps: i32,
    #[case] expected: CreatureSize,
) {
    assert_eq!(stepped(&size, steps), expected);
}

#[rstest]
#[case("enlarge", ENLARGED, CreatureSize::Large, AdvantageType::Advantage)]
#[case("reduce", REDUCED, CreatureSize::Small, AdvantageType::Disadvantage)]
fn a_friend_is_willing_and_one_size_larger_or_smaller(
    #[case] way: &str,
    #[case] effect: &str,
    #[case] expected: CreatureSize,
    #[case] roll: AdvantageType,
) {
    let mut scenario = scene();
    cast(&mut scenario, way, "friend");
    assert_eq!(size(&scenario, "friend"), expected);
    let source = ModifierSource::Effect(effect.into());
    for kind in [
        save(Ability::Strength),
        D20CheckKind::Skill(Skill::Athletics),
    ] {
        scenario
            .probe("friend")
            .assert_d20_advantage(&kind, &source, roll.clone());
    }
    // A willing creature makes no save
    let saves = scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter(|event| matches!(&event.kind, EventKind::D20CheckPerformed { .. }));
    assert_eq!(saves.count(), 0);

    // It ends with the caster's Concentration
    scenario.probe("caster").assert_concentration(effect);
    let caster = scenario.entity("caster");
    systems::spells::break_concentration(&mut scenario.engine_state, caster);
    scenario.engine_state.update(0.0);
    scenario.probe("friend").assert_no_effect(effect);
    assert_eq!(size(&scenario, "friend"), CreatureSize::Medium);
}

#[rstest]
#[case(D20CheckOutcome::Success, CreatureSize::Medium)]
#[case(D20CheckOutcome::Failure, CreatureSize::Small)]
fn an_unwilling_creature_makes_a_constitution_save(
    #[case] outcome: D20CheckOutcome,
    #[case] expected: CreatureSize,
) {
    let mut scenario = scene();
    scenario
        .probe("foe")
        .d20_force_outcome(save(Ability::Constitution), outcome);
    cast(&mut scenario, "reduce", "foe");
    assert_eq!(size(&scenario, "foe"), expected);
}

// -- Damage --

/// The damage of a hit by `friend` with `context`, and the roll itself
fn hit(scenario: &mut Scenario, action: &str, context: ActionContext) -> DamageRollResult {
    scenario.probe("friend").teleport([4.5, 0.0, 0.0]);
    scenario
        .probe("friend")
        .d20_force_outcome(MELEE, D20CheckOutcome::Success)
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Unarmed)),
            D20CheckOutcome::Success,
        )
        .act(action)
        .context_filter(move |other, _| *other == context)
        .target_entity("foe")
        .perform();
    let events = scenario.engine_state.event_log.events.iter().rev();
    events
        .filter_map(|event| match &event.kind {
            EventKind::DamageRollResolved { result, .. } => Some(result.clone()),
            _ => None,
        })
        .next()
        .expect("a hit rolls damage")
}

#[test]
fn an_enlarged_weapon_deals_1d4_more_of_its_own_type() {
    let mut scenario = scene();
    cast(&mut scenario, "enlarge", "friend");
    let weapon = ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand);
    let roll = hit(&mut scenario, "action.melee_attack", weapon);
    let source = ModifierSource::Effect(ENLARGED.into());
    let extra: Vec<_> = roll
        .components
        .iter()
        .filter(|component| component.result.get(&source).is_some())
        .collect();
    assert_eq!(extra.len(), 1);
    assert!((1..=4).contains(&extra[0].result.total()));
    assert_eq!(extra[0].damage_type, roll.components[0].damage_type);
}

#[test]
fn a_reduced_weapon_deals_1d4_less_and_never_below_1() {
    for _ in 0..20 {
        let mut scenario = scene();
        cast(&mut scenario, "reduce", "friend");
        // A Strength of 1 and a Dagger: 1d4 - 5
        scenario.probe("friend").equip("item.dagger");
        let friend = scenario.entity("friend");
        systems::helpers::get_component_mut::<nat20_core::components::ability::AbilityScoreMap>(
            &mut scenario.engine_state.world,
            friend,
        )
        .set(
            Ability::Strength,
            nat20_core::components::ability::AbilityScore::new(Ability::Strength, 10),
        );
        let weapon = ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand);
        let roll = hit(&mut scenario, "action.melee_attack", weapon);
        assert_eq!(roll.reductions.len(), 1);
        assert!(roll.reductions[0].taken <= 4);
        assert!(roll.total >= 1, "{roll:?}");
    }
}

// -- Limits by size, forms and room --

#[test]
fn what_has_a_limit_by_size_reads_the_new_one() {
    // Constrict takes "one Medium or smaller creature"
    let mut scenario = scene();
    scenario
        .spawn_monster("snake", "monster.constrictor_snake")
        .position([7.0, 0.0, 0.0], false)
        .spawn();
    let constrict = |scenario: &mut Scenario| {
        let foe = scenario.target("foe");
        let snake = scenario.probe("snake");
        snake.usable_on("action.monster.constrictor_snake_constrict", foe)
    };
    assert_eq!(constrict(&mut scenario), Ok(()));
    scenario.probe("foe").apply_effect(ENLARGED);
    assert!(constrict(&mut scenario).is_err());
}

#[test]
fn a_form_has_its_own_size_and_the_step_on_top() {
    let rat = "effect.druid.wild_shape_rat";
    let mut scenario = scene();
    scenario.probe("friend").apply_effect(ENLARGED);
    scenario.probe("friend").apply_effect(rat);
    assert_eq!(size(&scenario, "friend"), CreatureSize::Small);
    let friend = scenario.entity("friend");
    let remove = |scenario: &mut Scenario, effect: &str| {
        systems::effects::remove_effects_by_id(&mut scenario.engine_state, friend, &effect.into());
    };
    remove(&mut scenario, ENLARGED);
    assert_eq!(size(&scenario, "friend"), CreatureSize::Tiny);
    remove(&mut scenario, rat);
    assert_eq!(size(&scenario, "friend"), CreatureSize::Medium);

    // Enlarged and Reduced at once is its own size, whichever ends first
    scenario.probe("friend").apply_effect(ENLARGED);
    scenario.probe("friend").apply_effect(REDUCED);
    assert_eq!(size(&scenario, "friend"), CreatureSize::Medium);
    remove(&mut scenario, ENLARGED);
    assert_eq!(size(&scenario, "friend"), CreatureSize::Small);
}

#[test]
fn a_second_enlarge_is_no_second_size_and_the_size_survives_a_save() {
    let mut scenario = scene();
    cast(&mut scenario, "enlarge", "friend");
    scenario.probe("friend").give_item("item.potion_of_growth");
    scenario.probe("friend").act(POTION).perform();
    assert_eq!(size(&scenario, "friend"), CreatureSize::Large);

    scenario.save().unwrap();
    scenario.load(true).unwrap();
    assert_eq!(size(&scenario, "friend"), CreatureSize::Large);
    let friend = scenario.entity("friend");
    systems::effects::remove_effects_by_id(&mut scenario.engine_state, friend, &ENLARGED.into());
    assert_eq!(size(&scenario, "friend"), CreatureSize::Medium);
}

/// A floor, and a wall or ceiling between two opposite corners
fn floor_and(a: [f32; 3], b: [f32; 3]) -> TriMesh {
    let sheet = |a: [f32; 3], b: [f32; 3]| {
        // The corners differ in z and in one more coordinate
        [a, [a[0], a[1], b[2]], [b[0], b[1], a[2]], b].map(Point3::from)
    };
    let mut points = sheet([-20.0, 0.0, -20.0], [20.0, 0.0, 20.0]).to_vec();
    points.extend(sheet(a, b));
    let triangles = [0, 4]
        .iter()
        .flat_map(|i| [[*i, i + 1, i + 2], [i + 1, i + 3, i + 2]]);
    TriMesh::new(points, triangles.collect()).unwrap()
}

#[test]
fn to_grow_takes_room() {
    let mut scenario = scene();
    // Shoulder to shoulder: a Medium creature fits, a Large one doesn't
    scenario.probe("foe").teleport([3.95, 0.0, 0.0]);
    let (caster, friend) = (scenario.entity("caster"), scenario.entity("friend"));
    let slots = |scenario: &mut Scenario| {
        let actions = systems::actions::available_actions(&scenario.engine_state, caster);
        actions[&SPELL.into()][0].clone()
    };
    let (context, cost) = slots(&mut scenario);
    let usable = |scenario: &Scenario, way: &str| {
        systems::actions::action_usable_on_targets(
            &scenario.engine_state,
            caster,
            &SPELL.into(),
            Some(&variant(way)),
            &context,
            &cost,
            &[scenario.target("friend")],
            &[],
        )
    };
    assert_eq!(
        usable(&scenario, "enlarge"),
        Err(ActionUsabilityError::NoRoom(friend))
    );
    assert_eq!(usable(&scenario, "reduce"), Ok(()));
    // Nor does it fit between walls, or under a low ceiling
    scenario.probe("foe").teleport([6.0, 0.0, 0.0]);
    for (corner, side, fits) in [
        ([3.55, 0.0, -5.0], [3.55, 3.0, 5.0], false),
        ([3.7, 0.0, -5.0], [3.7, 3.0, 5.0], true),
        ([2.0, 2.2, -5.0], [4.0, 2.2, 5.0], false),
        ([2.0, 2.6, -5.0], [4.0, 2.6, 5.0], true),
    ] {
        scenario.engine_state.geometry.trimesh = floor_and(corner, side);
        assert_eq!(usable(&scenario, "enlarge").is_ok(), fits, "{corner:?}");
    }
    scenario.probe("foe").teleport([3.95, 0.0, 0.0]);

    // The potion asks the same of its drinker, and is not spent
    scenario.probe("friend").give_item("item.potion_of_growth");
    scenario.probe("friend").act(POTION).assert_perform_fails();
    // The dead take up no space
    let foe = scenario.entity("foe");
    let world = &mut scenario.engine_state.world;
    systems::helpers::set_component(world, foe, LifeState::Dead);
    assert_eq!(usable(&scenario, "enlarge"), Ok(()));
    scenario.probe("friend").act(POTION).perform();
    assert_eq!(size(&scenario, "friend"), CreatureSize::Large);
    // Grown already, it takes no more room to be enlarged anew
    systems::helpers::set_component(&mut scenario.engine_state.world, foe, LifeState::Normal);
    scenario.probe("foe").teleport([4.15, 0.0, 0.0]);
    assert_eq!(usable(&scenario, "enlarge"), Ok(()));
    assert_eq!(
        systems::inventory::item_count(
            &scenario.engine_state.world,
            friend,
            &"item.potion_of_growth".into()
        ),
        0
    );
}
