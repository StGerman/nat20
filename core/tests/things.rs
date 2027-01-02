//! Things with a place (ENG-66, nat20-table's Summons design, rules P1 to P5): Spiritual Weapon,
//! Flaming Sphere and the A5E Listening Quills' hurled quill. They stand somewhere, their owner
//! moves them, and they go with the effect that put them there.

extern crate nat20_core;

use hecs::Entity;
use nat20_core::{
    components::{
        ability::{Ability, AbilityScore, AbilityScoreMap},
        actions::action::ActionResultComponent,
        called::CalledEnd,
        d20::{D20Check, D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageRollResult, DamageType},
        dice::{DiceSet, DiceSetResult, DieSize},
        id::{ActionId, ItemId, ResourceId, SpeciesId, SpellId},
        modifier::{ModifierKindResult, ModifierSource},
        resource::{ResourceBudget, ResourceBudgetKind, ResourceMap, ResourceMergePolicy},
        rng,
        saving_throw::SavingThrowKind,
        spells::spellbook::{GrantedSpellSource, SpellSource},
        time::TimeMode,
        vision::LightLevel,
    },
    engine::{command::PlayerId, event::EventKind},
    persistence::{engine::SaveFileTarget, registry::LoadPolicy},
    systems::{self, things::Placed},
    test_utils::scenario::{Operator, Scenario},
};
use parry3d::na::Point3;
use rstest::rstest;
use uom::si::{f32::Length, length::foot};
use uuid::Uuid;

const CUTTING_WORDS: &str = "action.bard.cutting_words";
const SPELL_ATTACK: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Spell);
const DEXTERITY_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity));
const METRES_PER_FOOT: f32 = 0.3048;

/// Nobody the AI plays
fn player() -> Option<PlayerId> {
    Some(PlayerId(Uuid::from_u128(1)))
}

/// `side` metres out of the caster's line, so that one foe doesn't hide the other
fn stand(scenario: &mut Scenario, handle: &str, hero: &str, faction: &str, (x, side): (f32, f32)) {
    scenario
        .spawn_hero(handle, hero)
        .level(4)
        .faction(faction)
        .position([x, 0.0, side], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .owner(player())
        .spawn();
}

fn know(scenario: &mut Scenario, spell: &str, level: u8) {
    let caster = scenario.entity("caster");
    systems::spells::add_spell(
        &mut scenario.engine_state,
        caster,
        &SpellId::new("nat20_core", format!("spell.{spell}")),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species(
                "nat20_core::species.human".parse::<SpeciesId>().unwrap(),
            ),
            level,
        },
    )
    .unwrap();
}

/// A wizard who knows `spell`, a foe and another foe so many feet to the east, on the wizard's
/// turn
fn fight(spell: &str, level: u8, foe: f32, other: f32) -> Scenario {
    let mut scenario = Scenario::new();
    stand(
        &mut scenario,
        "caster",
        "hero.wizard",
        "faction.players",
        (0.0, 0.0),
    );
    for (handle, feet, side) in [("foe", foe, 0.0), ("other", other, 1.5)] {
        stand(
            &mut scenario,
            handle,
            "hero.fighter",
            "faction.goblins",
            (feet * METRES_PER_FOOT, side),
        );
    }
    know(&mut scenario, spell, level);
    scenario
        .encounter()
        .initiative_order(vec!["caster", "foe", "other"])
        .build();
    scenario
}

fn act(scenario: &mut Scenario, action: &str, target: &str) {
    scenario
        .probe("caster")
        .act(format!("action.{action}").as_str())
        .target_entity(target)
        .perform();
}

fn round(scenario: &mut Scenario) {
    for handle in ["caster", "foe", "other"] {
        scenario.probe(handle).end_turn();
    }
}

fn the_thing(scenario: &Scenario) -> Placed {
    let things = systems::things::things(&scenario.engine_state.world);
    assert_eq!(things.len(), 1, "{things:?}");
    things.into_iter().next().unwrap()
}

fn feet_from(scenario: &Scenario, handle: &str) -> f32 {
    systems::things::feet_from(
        &scenario.engine_state.world,
        &the_thing(scenario),
        scenario.entity(handle),
    )
    .unwrap()
}

fn kinds(scenario: &Scenario) -> Vec<EventKind> {
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .map(|event| event.kind.clone())
        .collect()
}

/// Where the thing went each time, from its first place on
fn moves(scenario: &Scenario) -> Vec<(Option<Point3<f32>>, Point3<f32>)> {
    kinds(scenario)
        .into_iter()
        .filter_map(|kind| match kind {
            EventKind::ThingMoved { from, to, .. } => Some((from, to)),
            _ => None,
        })
        .collect()
}

fn ends(scenario: &Scenario) -> Vec<CalledEnd> {
    kinds(scenario)
        .into_iter()
        .filter_map(|kind| match kind {
            EventKind::ThingGone { reason, .. } => Some(reason),
            _ => None,
        })
        .collect()
}

fn damage_rolls(scenario: &Scenario, by: Entity) -> Vec<DamageRollResult> {
    kinds(scenario)
        .into_iter()
        .filter_map(|kind| match kind {
            EventKind::DamageRollResolved { actor, result } if actor.id() == by => Some(result),
            _ => None,
        })
        .collect()
}

fn attacks(scenario: &Scenario, by: Entity) -> usize {
    attack_bonuses(scenario, by).len()
}

/// The modifier of every attack roll made
fn attack_bonuses(scenario: &Scenario, by: Entity) -> Vec<i32> {
    kinds(scenario)
        .into_iter()
        .filter_map(|kind| match kind {
            EventKind::D20CheckResolved { actor, result, .. }
                if actor.id() == by
                    && matches!(result.check.kind(), D20CheckKind::AttackRoll(_)) =>
            {
                Some(result.total_modifier())
            }
            _ => None,
        })
        .collect()
}

/// The dice in a part of a roll, a flat part beside them or not
fn dice_sets(kind: &ModifierKindResult) -> Vec<&DiceSetResult> {
    match kind {
        ModifierKindResult::Dice(dice) => vec![dice],
        ModifierKindResult::Composite(parts) => parts.iter().flat_map(dice_sets).collect(),
        _ => Vec::new(),
    }
}

fn dice(roll: &DamageRollResult) -> Vec<(DiceSet, DamageType)> {
    roll.components
        .iter()
        .flat_map(|component| {
            component
                .result
                .iter()
                .flat_map(|(_, kind)| dice_sets(kind))
                .map(|dice| (dice.dice(), component.damage_type))
        })
        .collect()
}

fn faces(roll: &DamageRollResult) -> u32 {
    roll.components
        .iter()
        .flat_map(|component| component.result.iter())
        .flat_map(|(_, kind)| dice_sets(kind))
        .flat_map(|dice| dice.rolls().to_vec())
        .sum()
}

// -- Spiritual Weapon --

#[rstest]
#[case(2, 1)]
#[case(3, 2)]
fn the_weapon_appears_beside_the_foe_and_strikes(#[case] level: u8, #[case] count: u32) {
    let mut scenario = fight("spiritual_weapon", level, 50.0, 55.0);
    scenario
        .probe("caster")
        .assert_no_action("action.spiritual_weapon_strike")
        .d20_force_outcome(SPELL_ATTACK, D20CheckOutcome::Success);
    act(&mut scenario, "spiritual_weapon", "foe");

    let feet = feet_from(&scenario, "foe");
    assert!((0.5..=5.0).contains(&feet), "{feet} feet from the foe");
    assert!(matches!(moves(&scenario)[..], [(None, _)]));
    let caster = scenario.entity("caster");
    let rolls = damage_rolls(&scenario, caster);
    assert_eq!(rolls.len(), 1);
    assert_eq!(
        dice(&rolls[0]),
        vec![(DiceSet::new(count, DieSize::D8), DamageType::Force)]
    );
    scenario
        .probe("caster")
        .assert_concentration("effect.spell.spiritual_weapon")
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        // "As a Bonus Action on your later turns"
        .assert_action_unavailable("action.spiritual_weapon_strike");
}

/// It goes as near as it must, and its owner stays where they are
#[test]
fn the_weapon_moves_up_to_20_feet_and_strikes() {
    let mut scenario = fight("spiritual_weapon", 2, 30.0, 52.0);
    act(&mut scenario, "spiritual_weapon", "foe");
    let first = the_thing(&scenario).thing.at;
    round(&mut scenario);
    let caster = scenario.entity("caster");
    let stood = scenario.position("caster");
    let before = attacks(&scenario, caster);
    act(&mut scenario, "spiritual_weapon_strike", "other");

    let now = the_thing(&scenario).thing.at;
    assert!((now - first).norm() <= 20.1 * METRES_PER_FOOT);
    assert!(feet_from(&scenario, "other") <= 5.2);
    assert_eq!(attacks(&scenario, caster), before + 1);
    assert_eq!(moves(&scenario).last(), Some(&(Some(first), now)));
    scenario
        .probe("caster")
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource("resource.action", Operator::Equal(1))
        .assert_position(stood, Length::new::<foot>(0.1));
}

#[test]
fn a_foe_too_far_is_not_struck_until_the_weapon_gets_there() {
    let mut scenario = fight("spiritual_weapon", 2, 10.0, 50.0);
    act(&mut scenario, "spiritual_weapon", "foe");
    round(&mut scenario);
    let caster = scenario.entity("caster");
    let before = attacks(&scenario, caster);
    let first = the_thing(&scenario).thing.at;
    act(&mut scenario, "spiritual_weapon_strike", "other");
    let on_the_way = the_thing(&scenario).thing.at;
    let gone = (on_the_way - first).norm() / METRES_PER_FOOT;
    assert!((19.0..=20.1).contains(&gone), "{gone} feet");
    assert_eq!(attacks(&scenario, caster), before);
    scenario
        .probe("caster")
        .assert_resource("resource.bonus_action", Operator::Equal(0));

    round(&mut scenario);
    act(&mut scenario, "spiritual_weapon_strike", "other");
    assert_eq!(attacks(&scenario, caster), before + 1);
}

/// "The force appears within range in a space of your choice": with nobody there it waits
#[test]
fn the_weapon_goes_to_a_bare_place_and_strikes_nobody() {
    let mut scenario = fight("spiritual_weapon", 2, 40.0, 45.0);
    scenario
        .probe("caster")
        .act("action.spiritual_weapon")
        .target_point([0.0, 0.0, 6.0])
        .perform();
    let at = the_thing(&scenario).thing.at;
    assert!((at - Point3::new(0.0, at.y, 6.0)).norm() < 0.5, "{at}");
    let caster = scenario.entity("caster");
    assert_eq!(attacks(&scenario, caster), 0);
    round(&mut scenario);
    scenario
        .probe("caster")
        .act("action.spiritual_weapon_strike")
        .target_point([0.0, 0.0, 9.0])
        .perform();
    let at = the_thing(&scenario).thing.at;
    assert!((at - Point3::new(0.0, at.y, 9.0)).norm() < 0.5, "{at}");
    assert_eq!(attacks(&scenario, caster), 0);
}

#[test]
fn the_weapon_goes_with_its_concentration() {
    let mut scenario = fight("spiritual_weapon", 2, 10.0, 15.0);
    act(&mut scenario, "spiritual_weapon", "foe");
    let caster = scenario.entity("caster");
    systems::spells::break_concentration(&mut scenario.engine_state, caster);
    assert!(systems::things::things(&scenario.engine_state.world).is_empty());
    assert_eq!(ends(&scenario), vec![CalledEnd::Concentration]);
    scenario
        .probe("caster")
        .assert_no_action("action.spiritual_weapon_strike");
}

#[test]
fn the_weapon_is_gone_after_a_minute() {
    let mut scenario = fight("spiritual_weapon", 2, 10.0, 15.0);
    act(&mut scenario, "spiritual_weapon", "foe");
    for _ in 0..9 {
        round(&mut scenario);
    }
    assert!(ends(&scenario).is_empty());
    round(&mut scenario);
    assert!(systems::things::things(&scenario.engine_state.world).is_empty());
    assert_eq!(ends(&scenario), vec![CalledEnd::RanOut]);
}

#[test]
fn a_saved_game_keeps_the_thing_where_it_was() {
    let mut scenario = fight("spiritual_weapon", 2, 10.0, 15.0);
    act(&mut scenario, "spiritual_weapon", "foe");
    let before = the_thing(&scenario).thing;
    let source = scenario.save_to_target(SaveFileTarget::String).unwrap();
    scenario
        .load_from_source(source, LoadPolicy::Strict, false)
        .unwrap();
    assert_eq!(the_thing(&scenario).thing, before);
}

/// The Cultist Fanatic: "Spiritual Weapon (2/Day). The cultist casts the Spiritual Weapon spell",
/// with +4 to hit, the weapon's later strikes included
#[test]
fn the_cultist_fanatic_has_her_weapon() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("caster", "monster.cultist_fanatic")
        .position([0.0, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    for (handle, x, side) in [("foe", 6.0, 0.0), ("other", 8.0, 1.5)] {
        scenario
            .spawn_hero(handle, "hero.fighter")
            .level(5)
            .position([x, 0.0, side], true)
            .owner(player())
            .spawn();
    }
    scenario
        .encounter()
        .initiative_order(vec!["caster", "foe", "other"])
        .build();
    scenario
        .probe("caster")
        .assert_resource("resource.monster.spiritual_weapon", Operator::Equal(2));
    act(&mut scenario, "spiritual_weapon", "foe");
    round(&mut scenario);
    act(&mut scenario, "spiritual_weapon_strike", "other");
    scenario
        .probe("caster")
        .assert_resource("resource.monster.spiritual_weapon", Operator::Equal(1));
    let caster = scenario.entity("caster");
    assert_eq!(attack_bonuses(&scenario, caster), vec![4, 4]);
}

/// "+5 to hit" is the scroll's own, whoever reads it, and the weapon is the scroll's to the end
#[test]
fn a_scrolls_weapon_keeps_the_scrolls_attack_bonus() {
    let scroll = ItemId::from("item.spell_scroll_spiritual_weapon");
    let mut scenario = Scenario::new();
    for (handle, hero, faction, place) in [
        ("caster", "hero.cleric", "faction.players", (0.0, 0.0)),
        ("foe", "hero.fighter", "faction.goblins", (6.0, 0.0)),
        ("other", "hero.fighter", "faction.goblins", (9.0, 1.5)),
    ] {
        stand(&mut scenario, handle, hero, faction, place);
    }
    let caster = scenario.entity("caster");
    systems::helpers::get_component_mut::<AbilityScoreMap>(
        &mut scenario.engine_state.world,
        caster,
    )
    .set(Ability::Wisdom, AbilityScore::new(Ability::Wisdom, 20));
    scenario
        .probe("caster")
        .give_item("item.spell_scroll_spiritual_weapon");
    scenario
        .encounter()
        .initiative_order(vec!["caster", "foe", "other"])
        .build();
    scenario
        .probe("caster")
        .act("action.spiritual_weapon")
        .context_filter(move |context, _| {
            context
                .spell
                .as_ref()
                .is_some_and(|spell| systems::item_spells::item_of(&spell.source) == Some(&scroll))
        })
        .target_entity("foe")
        .perform();
    round(&mut scenario);
    act(&mut scenario, "spiritual_weapon_strike", "other");
    assert_eq!(attack_bonuses(&scenario, caster), vec![5, 5]);
}

// -- Flaming Sphere --

/// "in an unoccupied space": beside the foe, who is burned only as they end their turn there
#[rstest]
#[case(2, 2, D20CheckOutcome::Failure)]
#[case(3, 3, D20CheckOutcome::Success)]
fn the_sphere_burns_who_ends_a_turn_beside_it(
    #[case] level: u8,
    #[case] count: u32,
    #[case] save: D20CheckOutcome,
) {
    let mut scenario = fight("flaming_sphere", level, 40.0, 60.0);
    let caster = scenario.entity("caster");
    act(&mut scenario, "flaming_sphere", "foe");
    let feet = feet_from(&scenario, "foe");
    assert!((0.5..=5.0).contains(&feet), "{feet} feet from the foe");
    assert!(damage_rolls(&scenario, caster).is_empty());

    let whole = scenario.probe("foe").hp();
    let other = scenario.probe("other").hp();
    scenario
        .probe("foe")
        .d20_force_outcome(DEXTERITY_SAVE, save.clone());
    round(&mut scenario);
    let rolls = damage_rolls(&scenario, caster);
    assert_eq!(rolls.len(), 1, "the other foe and the caster are too far");
    assert_eq!(
        dice(&rolls[0]),
        vec![(DiceSet::new(count, DieSize::D6), DamageType::Fire)]
    );
    let rolled = faces(&rolls[0]);
    let taken = match save {
        D20CheckOutcome::Failure => rolled,
        _ => rolled / 2,
    };
    assert_eq!(scenario.probe("foe").hp(), whole - taken);
    assert_eq!(scenario.probe("other").hp(), other);
}

#[test]
fn the_sphere_does_not_burn_who_went_to_the_ethereal_plane() {
    let mut scenario = fight("flaming_sphere", 2, 40.0, 60.0);
    let caster = scenario.entity("caster");
    act(&mut scenario, "flaming_sphere", "foe");
    scenario
        .probe("foe")
        .apply_effect("effect.monster.ethereal");
    round(&mut scenario);
    assert!(damage_rolls(&scenario, caster).is_empty());
}

#[test]
fn a_sphere_sent_where_it_is_stays_there() {
    let mut scenario = fight("flaming_sphere", 2, 40.0, 60.0);
    act(&mut scenario, "flaming_sphere", "foe");
    let stood = the_thing(&scenario).thing.at;
    round(&mut scenario);
    scenario
        .probe("caster")
        .act("action.flaming_sphere_roll")
        .target_point(stood)
        .perform();
    let moved = (the_thing(&scenario).thing.at - stood).norm();
    assert!(moved < 0.1, "{moved} m");
}

#[test]
fn the_sphere_rolls_into_a_foe_who_saves_at_once() {
    let mut scenario = fight("flaming_sphere", 2, 20.0, 45.0);
    let caster = scenario.entity("caster");
    act(&mut scenario, "flaming_sphere", "foe");
    act(&mut scenario, "flaming_sphere_roll", "other");
    assert_eq!(feet_from(&scenario, "other"), 0.0, "in its space");
    assert_eq!(damage_rolls(&scenario, caster).len(), 1);
    scenario
        .probe("caster")
        .assert_resource("resource.action", Operator::Equal(0))
        .assert_resource("resource.bonus_action", Operator::Equal(0));
    // And it burns on: the other foe ends their turn in it
    round(&mut scenario);
    assert_eq!(damage_rolls(&scenario, caster).len(), 2);
}

/// The sphere beside the foe, rolled at the other one with somebody in between
fn with_somebody_in_the_way(faction: &str, down: bool) -> Scenario {
    let mut scenario = Scenario::new();
    for (handle, hero, faction, feet) in [
        ("caster", "hero.wizard", "faction.players", 0.0),
        ("between", "hero.fighter", faction, 30.0),
        ("other", "hero.fighter", "faction.goblins", 40.0),
    ] {
        // Off the line of the others, to see past the nearer one
        let side = if handle == "caster" { 6.0 } else { 0.0 };
        stand(
            &mut scenario,
            handle,
            hero,
            faction,
            (feet * METRES_PER_FOOT, side),
        );
    }
    know(&mut scenario, "flaming_sphere", 2);
    scenario
        .encounter()
        .initiative_order(vec!["caster", "between", "other"])
        .build();
    scenario
        .probe("caster")
        .act("action.flaming_sphere")
        .target_point([15.0 * METRES_PER_FOOT, 0.0, 0.0])
        .perform();
    if down {
        let hit_points = scenario.probe("between").hp();
        scenario
            .probe("between")
            .damage(hit_points, DamageType::Slashing);
        assert_eq!(scenario.probe("between").hp(), 0);
    }
    act(&mut scenario, "flaming_sphere_roll", "other");
    scenario
}

/// Neither is a creature at 0 Hit Points out of its way, which has no Hit Points left to lose but
/// fails a Death Saving Throw
#[rstest]
#[case::up(false)]
#[case::down(true)]
fn the_sphere_stops_in_the_first_foe_it_rolls_into(#[case] down: bool) {
    let scenario = with_somebody_in_the_way("faction.goblins", down);
    assert_eq!(feet_from(&scenario, "between"), 0.0);
    assert!(feet_from(&scenario, "other") > 0.0);
    let burnt: Vec<Entity> = kinds(&scenario)
        .into_iter()
        .filter_map(|kind| match kind {
            EventKind::ActionResult { result, .. } => Some(result),
            _ => None,
        })
        .filter(|result| {
            let damage =
                |part: &ActionResultComponent| matches!(part, ActionResultComponent::Damage(_));
            result.components().iter().any(damage)
        })
        .map(|result| result.target.id())
        .collect();
    assert_eq!(burnt, vec![scenario.entity("between")]);
}

#[test]
fn the_sphere_stops_short_of_a_friend_in_its_way() {
    let scenario = with_somebody_in_the_way("faction.players", false);
    let feet = feet_from(&scenario, "between");
    assert!(feet > 0.0 && feet < 2.0, "{feet}");
    assert!(damage_rolls(&scenario, scenario.entity("caster")).is_empty());
}

#[test]
fn the_damage_of_a_thing_is_its_owners() {
    let mut scenario = fight("flaming_sphere", 2, 25.0, 60.0);
    know(&mut scenario, "charm_person", 1);
    scenario.probe("foe").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom)),
        D20CheckOutcome::Failure,
    );
    act(&mut scenario, "charm_person", "foe");
    scenario
        .probe("foe")
        .assert_effect("effect.spell.charm_person");
    round(&mut scenario);
    act(&mut scenario, "flaming_sphere", "foe");
    scenario
        .probe("foe")
        .assert_effect("effect.spell.charm_person");
    scenario.probe("caster").end_turn();
    scenario.probe("foe").end_turn();
    scenario
        .probe("foe")
        .assert_no_effect("effect.spell.charm_person");
}

/// A Reaction to a damage roll answers a thing's too: Cutting Words against the sphere's owner
#[test]
fn a_bard_takes_a_die_off_the_damage_of_a_thing() {
    let mut scenario = fight("flaming_sphere", 2, 30.0, 40.0);
    let (caster, bard) = (scenario.entity("caster"), scenario.entity("other"));
    let world = &mut scenario.engine_state.world;
    systems::actions::add_action(world, bard, &ActionId::from(CUTTING_WORDS));
    systems::helpers::get_component_mut::<ResourceMap>(world, bard)
        .add(
            ResourceId::from("resource.bard.bardic_inspiration"),
            ResourceBudgetKind::Flat(
                ResourceBudget::with_max_uses(1, ModifierSource::Custom("test".into())).unwrap(),
            ),
            &ResourceMergePolicy::add_all(),
        )
        .unwrap();
    act(&mut scenario, "flaming_sphere", "foe");
    let whole = scenario.probe("foe").hp();
    scenario
        .probe("foe")
        .d20_force_outcome(DEXTERITY_SAVE, D20CheckOutcome::Failure);
    scenario.probe("caster").end_turn();
    scenario.probe("foe").end_turn();
    assert_eq!(
        scenario.probe("foe").hp(),
        whole,
        "the bard may still speak"
    );

    scenario
        .react("other")
        .option_filter(|option| option.action_id == ActionId::from(CUTTING_WORDS))
        .perform();
    let rolls = damage_rolls(&scenario, caster);
    assert_eq!(rolls.len(), 1);
    let taken = whole - scenario.probe("foe").hp();
    assert_eq!(taken as i32, rolls[0].total.max(0));
    assert!(taken < faces(&rolls[0]), "{taken}");

    // The turn ended once: the sphere burns nobody twice, and the next creature is up
    scenario.engine_state.update(0.0);
    assert_eq!(damage_rolls(&scenario, caster).len(), 1);
    let encounter = scenario.engine_state.encounter_for_entity(bard).unwrap();
    assert_eq!(encounter.current_entity(), bard);
}

#[test]
fn the_sphere_sheds_light_where_it_is() {
    let mut scenario = fight("flaming_sphere", 2, 50.0, 90.0);
    scenario.engine_state.ambient_light = LightLevel::Darkness;
    scenario
        .probe("caster")
        .act("action.flaming_sphere")
        .target_point([14.0, 0.0, -4.0])
        .perform();
    let light = |scenario: &Scenario, handle: &str| {
        systems::vision::light_on(&scenario.engine_state, scenario.entity(handle))
    };
    assert_eq!(light(&scenario, "foe"), LightLevel::Bright);
    assert_eq!(light(&scenario, "other"), LightLevel::Darkness);
    assert_eq!(light(&scenario, "caster"), LightLevel::Darkness);
    scenario
        .probe("caster")
        .act("action.flaming_sphere_roll")
        .target_point([23.0, 0.0, -1.0])
        .perform();
    assert_eq!(light(&scenario, "other"), LightLevel::Bright);
}

// -- The hurled quill --

const QUILLS: &str = "nat20_core::item.listening_quills";
const INK_PEN: &str = "nat20_core::item.ink_pen";

fn with_quill() -> Scenario {
    let mut scenario = fight("light", 0, 8.0, 50.0);
    scenario.probe("caster").give_item(QUILLS);
    let (caster, quills) = (scenario.entity("caster"), QUILLS.parse::<ItemId>().unwrap());
    systems::attunement::attune(&mut scenario.engine_state, caster, &quills).unwrap();
    scenario
}

fn carries(scenario: &Scenario, item: &str) -> bool {
    let item = item.parse::<ItemId>().unwrap();
    systems::inventory::item_count(
        &scenario.engine_state.world,
        scenario.entity("caster"),
        &item,
    ) > 0
}

/// The next attack roll lands on a die that `suits`
fn next_attack(suits: impl Fn(u8) -> bool) {
    let plain = D20Check::new(SPELL_ATTACK, None);
    let seed = (0..10_000)
        .find(|seed| {
            rng::seed(*seed);
            suits(plain.roll().selected_roll)
        })
        .expect("a seed that rolls it");
    rng::seed(seed);
}

#[test]
fn a_hurled_quill_follows_its_target_and_stabs_as_its_owner_ends_a_turn() {
    let mut scenario = with_quill();
    let caster = scenario.entity("caster");
    scenario
        .probe("caster")
        .d20_force_outcome(SPELL_ATTACK, D20CheckOutcome::Success);
    act(&mut scenario, "item.hurl_listening_quill", "foe");
    assert_eq!(attacks(&scenario, caster), 0);
    // Neither the natural 1 that ends the quill nor a critical hit
    next_attack(|die| (2..20).contains(&die));
    scenario
        .probe("caster")
        .assert_action_unavailable("action.item.hurl_listening_quill")
        .assert_action_unavailable("action.item.set_listening_quill")
        .end_turn();
    let rolls = damage_rolls(&scenario, caster);
    assert_eq!(rolls.len(), 1);
    assert_eq!(
        dice(&rolls[0]),
        vec![(DiceSet::new(1, DieSize::D4), DamageType::Piercing)]
    );
    scenario.probe("foe").teleport([0.0, 0.0, 15.0]).end_turn();
    scenario.probe("other").end_turn();
    next_attack(|die| (2..20).contains(&die));
    scenario.probe("caster").end_turn();
    assert_eq!(attacks(&scenario, caster), 2);
    assert!(feet_from(&scenario, "foe") < 0.2);
    assert!(carries(&scenario, QUILLS));
}

#[test]
fn a_natural_1_takes_the_quills_magic() {
    let mut scenario = with_quill();
    act(&mut scenario, "item.hurl_listening_quill", "foe");
    next_attack(|die| die == 1);
    scenario.probe("caster").end_turn();
    assert!(systems::things::things(&scenario.engine_state.world).is_empty());
    assert_eq!(ends(&scenario).len(), 1);
    assert!(!carries(&scenario, QUILLS));
    assert!(carries(&scenario, INK_PEN));
}
