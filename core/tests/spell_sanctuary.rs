//! Sanctuary (SRD 5.2.1): the save whoever targets the warded creature makes, what a failure
//! does to the attack or the spell, and the acts of the creature's own that end the ward.

use nat20_core::{
    components::{
        ability::{Ability, AbilityScoreMap},
        activity::{ActivityState, ActivityStateTag},
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        id::{ActionId, SpeciesId, SpellId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        saving_throw::SavingThrowKind,
        spells::spellbook::{GrantedSpellSource, SpellSource},
        time::TimeMode,
    },
    engine::event::{EventFilter, EventKind},
    systems,
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;

const WARD: &str = "effect.spell.sanctuary";
const MAIN: EquipmentSlot = EquipmentSlot::MeleeMainHand;
const MELEE_ATTACK: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const WISDOM_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));
const PLAYERS: &str = "faction.players";
const GOBLINS: &str = "faction.goblins";

/// `handle` casts `spell` at `level` for nothing, as a creature its species gave it to
fn know(scenario: &mut Scenario, handle: &str, spell: &str, level: u8) {
    let entity = scenario.entity(handle);
    systems::spells::add_spell(
        &mut scenario.engine_state,
        entity,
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

fn stand(scenario: &mut Scenario, handle: &str, hero: &str, faction: &str, at: [f32; 3]) {
    scenario
        .spawn_hero(handle, hero)
        .level(4)
        .faction(faction)
        .position(at, false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
}

/// A cleric, a fighter she can ward, and a foe beside him; a squire stands `squire` metres the
/// other side of the foe, 1 within its reach. The cleric acts first, then the foe
fn fight(squire: f32) -> Scenario {
    fight_of(["hero.fighter"; 2], squire)
}

/// [`fight`] with these heroes as the ward and the squire
fn fight_of([ward, second]: [&str; 2], squire: f32) -> Scenario {
    let mut scenario = Scenario::new();
    let places: [(&str, &str, &str, [f32; 3]); 4] = [
        ("cleric", "hero.cleric", PLAYERS, [-4.0, 0.0, 0.0]),
        ("ward", ward, PLAYERS, [-1.0, 0.0, 0.0]),
        ("foe", "hero.fighter", GOBLINS, [0.0, 0.0, 0.0]),
        ("squire", second, PLAYERS, [squire, 0.0, 0.0]),
    ];
    for (handle, hero, faction, at) in places {
        stand(&mut scenario, handle, hero, faction, at);
    }
    know(&mut scenario, "cleric", "sanctuary", 1);
    scenario
        .encounter()
        .initiative_order(vec!["cleric", "foe", "ward", "squire"])
        .build();
    scenario
}

/// [`fight`] on the foe's turn, the fighter warded and the foe's save to end as `outcome`
fn warded(squire: f32, outcome: D20CheckOutcome) -> Scenario {
    ward(fight(squire), outcome)
}

fn ward(mut scenario: Scenario, outcome: D20CheckOutcome) -> Scenario {
    sanctuary(&mut scenario, "ward");
    scenario.probe("cleric").end_turn();
    scenario
        .probe("foe")
        .d20_force_outcome(WISDOM_SAVE, outcome)
        .d20_force_outcome(MELEE_ATTACK, D20CheckOutcome::Success);
    scenario
}

fn sanctuary(scenario: &mut Scenario, target: &str) {
    cast(scenario, "cleric", "sanctuary", &[target]);
}

fn cast(scenario: &mut Scenario, caster: &str, spell: &str, targets: &[&str]) {
    scenario
        .probe(caster)
        .act(format!("action.{spell}").as_str())
        .target_entities(targets.to_vec())
        .perform();
}

fn strike(scenario: &mut Scenario, attacker: &str, target: &str) {
    scenario
        .probe(attacker)
        .act("action.melee_attack")
        .context_filter(|context, _| context.equipped_slot() == Some(&MAIN))
        .target_entity(target)
        .perform();
}

/// The DCs of the saves made against a ward so far
fn saves(scenario: &Scenario) -> Vec<i32> {
    let sanctuary = ActionId::new("nat20_core", "action.sanctuary");
    scenario
        .filter_events(EventFilter::new(move |event| {
            matches!(&event.kind, EventKind::D20CheckPerformed { result, .. }
                if result.check.action() == Some(&sanctuary))
        }))
        .into_iter()
        .map(|event| match &event.kind {
            EventKind::D20CheckPerformed {
                dc: D20CheckDC::SavingThrow { dc, .. },
                ..
            } => dc.total(),
            other => panic!("a save against the ward, not {other:?}"),
        })
        .collect()
}

fn wisdom(scenario: &Scenario, handle: &str) -> i32 {
    systems::helpers::get_component::<AbilityScoreMap>(
        &scenario.engine_state.world,
        scenario.entity(handle),
    )
    .ability_modifier(&Ability::Wisdom)
    .total()
}

/// Each creature's Hit Points lost
fn hurt(scenario: &mut Scenario, handle: &str) -> u32 {
    let probe = scenario.probe(handle);
    probe.max_hp() - probe.hp()
}

#[test]
fn sanctuary_is_a_bonus_action_and_lasts_a_minute_without_concentration() {
    let mut scenario = fight(1.0);
    sanctuary(&mut scenario, "ward");
    scenario
        .probe("cleric")
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource("resource.action", Operator::Equal(1))
        .assert_no_concentration();
    let probe = scenario.probe("ward");
    assert_eq!(probe.effect_remaining_turns(WARD), Some(10));
}

#[test]
fn a_failed_save_turns_the_attack_to_the_nearest_other_foe() {
    let mut scenario = warded(1.0, D20CheckOutcome::Failure);
    strike(&mut scenario, "foe", "ward");
    assert_eq!(hurt(&mut scenario, "ward"), 0);
    assert!(hurt(&mut scenario, "squire") > 0);
    // 8 + the cleric's Proficiency Bonus and Wisdom modifier
    assert_eq!(saves(&scenario), vec![8 + 2 + wisdom(&scenario, "cleric")]);
    scenario.probe("ward").assert_effect(WARD);
}

/// Deflect Attacks answers a hit on oneself: what comes after the turned attack knows whom it
/// went at
#[rstest]
#[case(["hero.fighter", "hero.monk"], Some("squire"))]
#[case(["hero.monk", "hero.fighter"], None)]
fn the_one_the_attack_is_turned_to_may_answer_it(
    #[case] heroes: [&str; 2],
    #[case] answers: Option<&str>,
) {
    let mut scenario = ward(fight_of(heroes, 1.0), D20CheckOutcome::Failure);
    strike(&mut scenario, "foe", "ward");
    let deflect = ActionId::from("action.monk.deflect_attacks");
    match answers {
        Some(monk) => {
            scenario
                .react(monk)
                .option_filter(|option| option.action_id == deflect)
                .perform();
            scenario
                .probe(monk)
                .assert_resource("resource.reaction", Operator::Equal(0));
        }
        None => assert!(hurt(&mut scenario, "squire") > 0, "no reaction to wait for"),
    }
}

#[test]
fn with_no_new_target_the_attack_is_lost_and_its_action_spent() {
    let mut scenario = warded(6.0, D20CheckOutcome::Failure);
    strike(&mut scenario, "foe", "ward");
    assert_eq!(hurt(&mut scenario, "ward"), 0);
    assert_eq!(hurt(&mut scenario, "squire"), 0);
    scenario
        .event_filter()
        .actor("foe")
        .action_performed("action.melee_attack")
        .assert_event_count(0);
    scenario
        .probe("foe")
        .assert_resource("resource.action", Operator::Equal(0))
        .assert_activity_state(ActivityStateTag::Idle);
    // The game goes on
    scenario.probe("foe").end_turn();
    strike(&mut scenario, "ward", "foe");
}

#[test]
fn a_successful_save_lets_the_attack_through_and_the_ward_stays() {
    let mut scenario = warded(1.0, D20CheckOutcome::Success);
    strike(&mut scenario, "foe", "ward");
    assert!(hurt(&mut scenario, "ward") > 0);
    assert_eq!(hurt(&mut scenario, "squire"), 0);
    assert_eq!(saves(&scenario).len(), 1);
    scenario.probe("ward").assert_effect(WARD);
}

/// Magic Missile at the warded fighter twice and the squire once: one save, and both darts
/// move to the squire on a failure
#[rstest]
#[case(D20CheckOutcome::Failure, false)]
#[case(D20CheckOutcome::Success, true)]
fn a_damaging_spell_makes_one_save_for_all_it_aims_at_the_ward(
    #[case] outcome: D20CheckOutcome,
    #[case] hits: bool,
) {
    let mut scenario = warded(3.0, outcome);
    know(&mut scenario, "foe", "magic_missile", 1);
    cast(
        &mut scenario,
        "foe",
        "magic_missile",
        &["ward", "ward", "squire"],
    );
    assert_eq!(saves(&scenario).len(), 1);
    assert_eq!(hurt(&mut scenario, "ward") > 0, hits);
    let least = if hits { 2 } else { 6 };
    assert!(hurt(&mut scenario, "squire") >= least);
}

/// Inflict Wounds reaches nobody but the warded fighter: it is lost, and its casting still ends
/// the caster's Invisibility. A lost attack made no attack roll, so it ends nothing
#[rstest]
#[case(Some("inflict_wounds"), false)]
#[case(None, true)]
fn a_lost_spell_was_cast_all_the_same(#[case] spell: Option<&str>, #[case] unseen: bool) {
    let mut scenario = warded(6.0, D20CheckOutcome::Failure);
    scenario
        .probe("foe")
        .apply_effect("effect.spell.invisibility");
    match spell {
        Some(spell) => {
            know(&mut scenario, "foe", spell, 1);
            cast(&mut scenario, "foe", spell, &["ward"]);
        }
        None => strike(&mut scenario, "foe", "ward"),
    }
    assert_eq!(saves(&scenario).len(), 1);
    assert_eq!(hurt(&mut scenario, "ward"), 0);
    let probe = scenario.probe("foe");
    assert_eq!(probe.has_effect("effect.spell.invisibility"), unseen);
}

/// Hold Person makes no attack roll and deals no damage
#[test]
fn a_spell_that_deals_no_damage_makes_no_save_against_the_ward() {
    let mut scenario = warded(1.0, D20CheckOutcome::Failure);
    know(&mut scenario, "foe", "hold_person", 2);
    cast(&mut scenario, "foe", "hold_person", &["ward"]);
    assert!(saves(&scenario).is_empty());
}

/// "This spell doesn't protect the warded creature from areas of effect"
#[test]
fn an_area_takes_the_warded_creature_in() {
    let mut scenario = warded(6.0, D20CheckOutcome::Failure);
    know(&mut scenario, "foe", "shatter", 2);
    scenario
        .probe("foe")
        .act("action.shatter")
        .target_point([-2.5, 0.0, 0.0])
        .perform();
    assert!(saves(&scenario).is_empty());
    assert!(hurt(&mut scenario, "ward") > 0);
}

#[test]
fn the_ward_ends_when_its_creature_attacks_and_not_when_it_is_hurt() {
    let mut scenario = warded(1.0, D20CheckOutcome::Success);
    strike(&mut scenario, "foe", "ward");
    scenario.probe("ward").damage(1, DamageType::Fire);
    scenario.probe("foe").end_turn();
    scenario.probe("ward").assert_effect(WARD);
    strike(&mut scenario, "ward", "foe");
    scenario.probe("ward").assert_no_effect(WARD);
}

/// Casting it on oneself doesn't end it; casting any spell later does, Sanctuary on another too
#[test]
fn the_ward_ends_when_its_creature_casts_a_spell() {
    let mut scenario = fight(1.0);
    sanctuary(&mut scenario, "cleric");
    scenario.probe("cleric").assert_effect(WARD).end_turn();
    for handle in ["foe", "ward", "squire"] {
        scenario.probe(handle).end_turn();
    }
    scenario.probe("cleric").assert_effect(WARD);
    sanctuary(&mut scenario, "ward");
    scenario.probe("cleric").assert_no_effect(WARD);
    scenario.probe("ward").assert_effect(WARD);
}

/// A cast at the point where one stands is a cast on oneself
#[test]
fn a_ward_laid_at_one_s_own_feet_stays() {
    let mut scenario = fight(1.0);
    let feet = scenario.position("cleric");
    scenario
        .probe("cleric")
        .act("action.sanctuary")
        .target_point(feet)
        .perform();
    scenario.probe("cleric").assert_effect(WARD);
}

/// The ward she bears ends with her casting, though the spell she casts is another ward on herself
#[test]
fn a_new_ward_on_oneself_ends_the_one_from_before() {
    let mut scenario = fight(1.0);
    sanctuary(&mut scenario, "cleric");
    for handle in ["cleric", "foe", "ward", "squire"] {
        scenario.probe(handle).end_turn();
    }
    sanctuary(&mut scenario, "cleric");
    scenario.probe("cleric").assert_effect_instances(WARD, 1);
}

/// "the most potent effect" of two castings applies (Spellcasting > Combining Spell Effects),
/// though the weaker came first
#[test]
fn of_two_wards_the_save_is_against_the_stronger() {
    let mut scenario = fight(1.0);
    know(&mut scenario, "squire", "sanctuary", 1);
    scenario.probe("squire").teleport([-1.0, 0.0, 4.0]);
    for handle in ["cleric", "foe", "ward"] {
        scenario.probe(handle).end_turn();
    }
    cast(&mut scenario, "squire", "sanctuary", &["ward"]);
    scenario.probe("squire").end_turn();
    let mut scenario = ward(scenario, D20CheckOutcome::Success);
    strike(&mut scenario, "foe", "ward");
    assert_eq!(saves(&scenario), vec![8 + 2 + wisdom(&scenario, "cleric")]);
    assert!(wisdom(&scenario, "cleric") > wisdom(&scenario, "squire"));
}

/// The ward lasts its minute, whoever laid it gone from the world or not
#[test]
fn the_ward_outlasts_its_caster() {
    let mut scenario = warded(1.0, D20CheckOutcome::Success);
    let wisdom = wisdom(&scenario, "cleric");
    scenario.despawn("cleric");
    strike(&mut scenario, "foe", "ward");
    assert_eq!(saves(&scenario), vec![8 + 2 + wisdom]);
}

/// An Opportunity Attack answers what one creature did, so it has nobody else to turn to: it is
/// lost, and the walk it waited on goes on
#[test]
fn a_reaction_turned_aside_is_lost_and_the_walk_goes_on() {
    let mut scenario = warded(1.0, D20CheckOutcome::Failure);
    scenario.probe("foe").end_turn();
    scenario.movement("ward", [-4.0, 0.0, 3.0]);
    scenario.react("foe").option_index(0).perform();
    assert_eq!(saves(&scenario).len(), 1);
    assert_eq!(hurt(&mut scenario, "ward"), 0);
    assert_eq!(hurt(&mut scenario, "squire"), 0);
    let ward = scenario.entity("ward");
    let activity =
        systems::helpers::get_component::<ActivityState>(&scenario.engine_state.world, ward).tag();
    assert_eq!(activity, ActivityStateTag::Idle);
    assert!(scenario.position("ward").z > 2.9);
    scenario
        .probe("foe")
        .assert_resource("resource.reaction", Operator::Equal(0));
}
