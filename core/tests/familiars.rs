//! Familiars (ENG-122, nat20-table's Summons design, rules F1 to F6): Find Familiar, the Druid's
//! Wild Companion and the Warlock's Pact of the Chain. What a called creature does on its turn is
//! in `called.rs`.

extern crate nat20_core;

use std::collections::BTreeSet;

use hecs::Entity;
use nat20_core::{
    components::{
        actions::action::{ActionKind, ActionResultComponent},
        called::{CalledEnd, Order},
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        id::{ActionId, EntityIdentifier, MonsterId, ResourceId, SpeciesId, SpellId},
        items::equipment::weapon::WeaponKind,
        level::ChallengeRating,
        modifier::ModifierSource,
        resource::{RechargeRule, ResourceAmount, ResourceAmountMap, ResourceMap},
        species::CreatureType,
        speed::Speed,
        spells::spellbook::{GrantedSpellSource, SpellSource},
    },
    engine::{command::PlayerId, event::EventKind},
    persistence::{engine::SaveFileTarget, registry::LoadPolicy},
    registry::registry::{MonstersRegistry, SpellsRegistry},
    systems::{
        self,
        called::{
            self, familiar,
            orders::{self, OrderError},
        },
        time::RestKind,
    },
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;
use uom::si::{
    f32::Length,
    length::{foot, meter},
};
use uuid::Uuid;

const FIND_FAMILIAR: &str = "action.find_familiar";
const CHAIN: &str = "action.warlock.pact_of_the_chain";
const CALL_BACK: &str = "action.familiar.call_back";
const SEE_THROUGH: &str = "action.familiar.see_through";
const METRES_PER_FOOT: f32 = 0.3048;

/// Nobody the AI plays
fn player() -> Option<PlayerId> {
    Some(PlayerId(Uuid::from_u128(1)))
}

/// A caster of `hero`'s class with a fighter for a foe, so many feet to the east
fn meet(hero: &str, level: u8, foe: f32) -> Scenario {
    let mut scenario = Scenario::new();
    for (handle, hero, level, faction, feet) in [
        ("caster", hero, level, "faction.players", 0.0),
        ("foe", "hero.fighter", 1, "faction.goblins", foe),
    ] {
        scenario
            .spawn_hero(handle, hero)
            .level(level)
            .faction(faction)
            .position([feet * METRES_PER_FOOT, 0.0, 0.0], true)
            .owner(player())
            .spawn();
    }
    scenario
}

fn begin(scenario: &mut Scenario) {
    scenario
        .encounter()
        .initiative_order(vec!["caster", "foe"])
        .build();
}

fn end_fight(scenario: &mut Scenario) {
    let encounter = scenario.encounter_id.unwrap();
    systems::combat::end_encounter(&mut scenario.engine_state, &encounter);
    rest_a_moment(scenario);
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

/// A warlock of the Chain
fn of_the_chain(foe: f32) -> Scenario {
    let mut scenario = meet("hero.warlock", 1, foe);
    scenario
        .probe("caster")
        .apply_effect("effect.warlock.invocation.pact_of_the_chain");
    scenario
}

/// The caster takes `action` to call a familiar in the form of `form`
fn take_form(scenario: &mut Scenario, action: &str, form: &str) -> Entity {
    let folder = if action.contains("wild_companion") {
        "wild_companion"
    } else {
        "familiar"
    };
    let form = format!("variant.{folder}.{form}");
    let mut probe = scenario.probe("caster");
    let mut act = probe.act(action).variant(form.as_str());
    if action == FIND_FAMILIAR {
        act = act
            .context_filter(|context, _| context.spell.as_ref().is_some_and(|spell| spell.ritual));
    }
    act.perform();
    rest_a_moment(scenario);
    the_familiar(scenario).expect("a familiar came")
}

/// Out of a fight the caster has their Action again
fn rest_a_moment(scenario: &mut Scenario) {
    let caster = scenario.entity("caster");
    if !systems::combat::is_in_combat(&scenario.engine_state, caster) {
        systems::resources::recharge(
            &mut scenario.engine_state.world,
            caster,
            &RechargeRule::Turn,
        );
    }
}

fn the_familiar(scenario: &Scenario) -> Option<Entity> {
    familiar::of(&scenario.engine_state.world, scenario.entity("caster"))
}

fn stat_block(scenario: &Scenario, entity: Entity) -> String {
    let called = called::called(&scenario.engine_state.world, entity).unwrap();
    called.monster.unwrap().to_string()
}

fn feet_between(scenario: &Scenario, one: Entity, other: Entity) -> f32 {
    systems::geometry::distance_between_entities(&scenario.engine_state.world, one, other)
        .unwrap()
        .get::<foot>()
}

fn move_to(scenario: &mut Scenario, entity: Entity, feet: f32, side: f32) {
    scenario.add_handle("familiar".to_string(), entity);
    scenario
        .probe("familiar")
        .teleport([feet * METRES_PER_FOOT, 0.0, side * METRES_PER_FOOT]);
}

fn dismiss(scenario: &mut Scenario) {
    let (caster, familiar) = (scenario.entity("caster"), the_familiar(scenario).unwrap());
    orders::dismiss(&mut scenario.engine_state, caster, familiar).unwrap();
    assert!(!scenario.engine_state.world.contains(familiar));
    rest_a_moment(scenario);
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

fn endings(scenario: &Scenario) -> Vec<CalledEnd> {
    kinds(scenario)
        .into_iter()
        .filter_map(|kind| match kind {
            EventKind::CalledGone { reason, .. } => Some(reason),
            _ => None,
        })
        .collect()
}

fn cost(resource: &str) -> ResourceAmountMap {
    ResourceAmountMap::from_iter([(ResourceId::from(resource), ResourceAmount::Flat(1))])
}

fn has(scenario: &Scenario, entity: Entity, resource: &str) -> bool {
    systems::resources::can_afford(&scenario.engine_state.world, entity, &cost(resource)).is_ok()
}

// -- F1: the call and its forms --

#[test]
fn a_familiar_comes_in_the_form_its_caster_names() {
    let mut scenario = meet("hero.wizard", 1, 60.0);
    know(&mut scenario, "find_familiar", 1);
    let cat = take_form(&mut scenario, FIND_FAMILIAR, "cat");
    let caster = scenario.entity("caster");
    assert_eq!(stat_block(&scenario, cat), "nat20_core::monster.cat");
    assert!(feet_between(&scenario, caster, cat) <= 10.0);
    assert_eq!(
        called::caller(&scenario.engine_state.world, cat),
        Some(caster)
    );
    // "It rolls its own Initiative"
    assert_eq!(called::acts_after(&scenario.engine_state.world, cat), None);
    let came = kinds(&scenario).into_iter().any(|kind| match kind {
        EventKind::ActionResult { result, .. } => {
            let who = EntityIdentifier::from_world(&scenario.engine_state.world, cat);
            result
                .components()
                .contains(&ActionResultComponent::Summoned(Some(who)))
        }
        _ => false,
    });
    assert!(came, "the result names who came");
}

#[test]
fn its_hour_is_not_for_a_fight() {
    let mut scenario = meet("hero.wizard", 1, 60.0);
    know(&mut scenario, "find_familiar", 1);
    scenario
        .probe("caster")
        .assert_action_available(FIND_FAMILIAR);
    begin(&mut scenario);
    scenario
        .probe("caster")
        .assert_action_unavailable(FIND_FAMILIAR);
    let spell = SpellsRegistry::get(&SpellId::from("spell.find_familiar")).unwrap();
    assert_eq!(spell.casting_time().unwrap().as_seconds(), 3600.0);
    assert!(spell.is_ritual());
}

#[test]
fn a_second_cast_gives_the_familiar_a_new_form_where_it_is() {
    let mut scenario = of_the_chain(200.0);
    let cat = take_form(&mut scenario, CHAIN, "cat");
    move_to(&mut scenario, cat, 80.0, 0.0);
    let rat = take_form(&mut scenario, CHAIN, "rat");
    scenario.update(0.1);
    assert!(!scenario.engine_state.world.contains(cat));
    assert_eq!(the_familiar(&scenario), Some(rat));
    assert_eq!(stat_block(&scenario, rat), "nat20_core::monster.rat");
    assert!(feet_between(&scenario, scenario.entity("caster"), rat) > 65.0);
    assert_eq!(endings(&scenario), vec![CalledEnd::NewForm]);
    scenario
        .probe("caster")
        .assert_action_available(SEE_THROUGH);
}

#[test]
fn a_familiar_with_no_room_is_refused() {
    let scenario = of_the_chain(200.0);
    let room = |feet: f32| {
        called::has_room(
            &scenario.engine_state,
            &MonsterId::from("monster.cat"),
            scenario.entity("caster"),
            None,
            Length::new::<foot>(feet),
        )
    };
    assert!(room(10.0));
    assert!(!room(0.0));
}

/// Every Beast of Challenge Rating 0 is a form, but a swarm or one that only swims
#[test]
fn every_beast_of_rating_0_is_a_form() {
    let eligible: BTreeSet<String> = MonstersRegistry::keys()
        .filter(|id| {
            let block = MonstersRegistry::get(id).unwrap();
            block.challenge_rating == ChallengeRating::Full(0)
                && block.creature_type == CreatureType::Beast
                && !id.id().starts_with("monster.swarm_of_")
        })
        .map(|id| id.id().trim_start_matches("monster.").to_string())
        .collect();
    let forms = |action: &str, folder: &str| -> BTreeSet<String> {
        let id = ActionId::from(action);
        let action = systems::actions::get_action(&id).unwrap();
        let ActionKind::Variant { variants, .. } = action.kind() else {
            panic!("a form is a variant")
        };
        let prefix = format!("variant.{folder}.");
        variants
            .iter()
            .map(|id| id.id().trim_start_matches(&prefix).to_string())
            .collect()
    };
    assert_eq!(forms(FIND_FAMILIAR, "familiar"), eligible);
    for companion in ["wild_companion", "wild_companion_slot"] {
        let action = format!("action.druid.{companion}");
        assert_eq!(forms(&action, "wild_companion"), eligible);
    }
    let special: BTreeSet<String> = forms(CHAIN, "familiar")
        .difference(&eligible)
        .cloned()
        .collect();
    assert_eq!(
        special,
        [
            "imp",
            "pseudodragon",
            "quasit",
            "skeleton",
            "sphinx_of_wonder",
            "sprite",
            "venomous_snake"
        ]
        .map(String::from)
        .into()
    );
}

// -- V1: what flies, before core has flying --

/// Only the blocks that lose little by standing on the ground have a Fly Speed: the other monsters
/// that fly wait for flying itself
#[test]
fn only_those_that_lose_little_on_the_ground_fly() {
    let flyers: BTreeSet<String> = MonstersRegistry::keys()
        .filter(|id| MonstersRegistry::get(id).unwrap().fly_speed.is_some())
        .map(|id| id.id().trim_start_matches("monster.").to_string())
        .collect();
    assert_eq!(
        flyers,
        [
            "air_elemental",
            "bat",
            "faerie",
            "hawk",
            "imp",
            "owl",
            "pseudodragon",
            "raven",
            "sphinx_of_wonder",
            "sprite"
        ]
        .map(String::from)
        .into()
    );
}

/// An owl walks 5 feet and flies 60, and a foe it leaves gets no Opportunity Attack; a hawk's
/// leaving is a moment for one
#[rstest]
#[case::owl("owl", false)]
#[case::hawk("hawk", true)]
fn a_flyer_goes_as_far_as_it_flies(#[case] form: &str, #[case] provokes: bool) {
    let mut scenario = of_the_chain(5.0);
    let familiar = take_form(&mut scenario, CHAIN, form);
    begin(&mut scenario);
    let speed = systems::movement::speed(&scenario.engine_state, familiar);
    assert_eq!(speed.total_speed().get::<foot>().round(), 60.0);

    let free = speed.free_movement_remaining().get::<foot>().round();
    assert_eq!(free, if provokes { 0.0 } else { 60.0 });
}

/// What slows it slows its flight as much: a Speed 10 feet lower leaves the owl 50
#[test]
fn a_flyer_is_slowed_as_it_flies() {
    let mut scenario = of_the_chain(5.0);
    let owl = take_form(&mut scenario, CHAIN, "owl");
    let source = ModifierSource::Custom("mud".to_string());
    systems::helpers::get_component_mut::<Speed>(&mut scenario.engine_state.world, owl)
        .add_flat_modifier(source, -Length::new::<foot>(10.0).get::<meter>());
    let speed = systems::movement::speed(&scenario.engine_state, owl);
    assert_eq!(speed.total_speed().get::<foot>().round(), 50.0);
}

// -- F2: it does not attack --

#[test]
fn a_familiar_is_told_everything_but_to_attack() {
    let mut scenario = of_the_chain(5.0);
    let cat = take_form(&mut scenario, CHAIN, "cat");
    begin(&mut scenario);
    let (caster, foe) = (scenario.entity("caster"), scenario.entity("foe"));
    let foe = EntityIdentifier::from_world(&scenario.engine_state.world, foe);
    let may = |order: Order| orders::may_give(&scenario.engine_state, caster, cat, &order);
    assert_eq!(
        may(Order::Attack { target: Some(foe) }),
        Err(OrderError::DoesNotAttack)
    );
    assert_eq!(may(Order::Help { against: foe }), Ok(()));
    assert_eq!(may(Order::Heel), Ok(()));
}

// -- F3: Wild Companion and Pact of the Chain --

fn uses(scenario: &Scenario, resource: &str) -> Vec<ResourceAmount> {
    systems::helpers::get_component::<ResourceMap>(
        &scenario.engine_state.world,
        scenario.entity("caster"),
    )
    .get(&ResourceId::from(resource))
    .unwrap()
    .current_uses()
}

#[test]
fn a_druids_companion_costs_a_use_of_wild_shape_and_goes_with_the_night() {
    let mut scenario = meet("hero.druid", 2, 200.0);
    let shape = "resource.druid.wild_shape";
    assert_eq!(uses(&scenario, shape), vec![ResourceAmount::Flat(2)]);
    begin(&mut scenario);
    take_form(&mut scenario, "action.druid.wild_companion", "deer");
    assert_eq!(uses(&scenario, shape), vec![ResourceAmount::Flat(1)]);
    scenario
        .probe("caster")
        .assert_resource("resource.action", Operator::Equal(0));
    end_fight(&mut scenario);
    scenario.probe("caster").rest(RestKind::Short);
    scenario.update(0.1);
    assert!(the_familiar(&scenario).is_some());
    scenario.probe("caster").rest(RestKind::Long);
    scenario.update(0.1);
    assert_eq!(the_familiar(&scenario), None);
    assert_eq!(endings(&scenario), vec![CalledEnd::Rest]);
    scenario
        .probe("caster")
        .assert_action_unavailable(SEE_THROUGH);
}

#[test]
fn a_companion_in_the_pocket_goes_with_the_night_too() {
    let mut scenario = meet("hero.druid", 2, 200.0);
    take_form(&mut scenario, "action.druid.wild_companion", "deer");
    dismiss(&mut scenario);
    scenario.probe("caster").assert_action_available(CALL_BACK);
    scenario.probe("caster").rest(RestKind::Long);
    scenario
        .probe("caster")
        .assert_action_unavailable(CALL_BACK);
}

#[test]
fn a_slot_for_a_companion_is_the_lowest_left() {
    let mut scenario = meet("hero.druid", 3, 200.0);
    let slots = |scenario: &Scenario| uses(scenario, "resource.spell_slot");
    let slot = |tier: u8, amount: u8| ResourceAmount::Tiered { tier, amount };
    assert_eq!(slots(&scenario), vec![slot(1, 4), slot(2, 2)]);
    for _ in 0..4 {
        take_form(&mut scenario, "action.druid.wild_companion_slot", "cat");
    }
    assert_eq!(slots(&scenario), vec![slot(1, 0), slot(2, 2)]);
    take_form(&mut scenario, "action.druid.wild_companion_slot", "cat");
    assert_eq!(slots(&scenario), vec![slot(1, 0), slot(2, 1)]);
}

/// The warlock of the Chain beside a foe, whose skeleton stands on the foe's other side
fn with_skeleton() -> Scenario {
    let mut scenario = of_the_chain(20.0);
    let skeleton = take_form(&mut scenario, CHAIN, "skeleton");
    move_to(&mut scenario, skeleton, 25.0, 0.0);
    begin(&mut scenario);
    scenario
}

fn strike(scenario: &mut Scenario) -> Result<(), OrderError> {
    let entity = |handle: &str| scenario.entity(handle);
    let (caster, skeleton, foe) = (entity("caster"), entity("familiar"), entity("foe"));
    familiar::strike(&mut scenario.engine_state, caster, skeleton, foe)
}

#[test]
fn a_familiar_of_the_chain_strikes_in_its_callers_stead() {
    let mut scenario = with_skeleton();
    let skeleton = scenario.entity("familiar");
    scenario.probe("familiar").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
        D20CheckOutcome::Success,
    );
    let before = scenario.probe("foe").hp();
    strike(&mut scenario).unwrap();
    for _ in 0..30 {
        scenario.update(0.1);
    }
    assert!(scenario.probe("foe").hp() < before);
    assert!(!has(&scenario, skeleton, "resource.reaction"));
    scenario
        .probe("caster")
        .assert_resource("resource.action", Operator::Equal(0));
    let world = &scenario.engine_state.world;
    assert_eq!(
        called::acts_for(world, skeleton),
        scenario.entity("caster"),
        "its deed is its caller's"
    );
    assert!(strike(&mut scenario).is_err(), "once a turn");
}

#[test]
fn only_the_chains_familiar_strikes_and_only_what_it_reaches() {
    let mut scenario = with_skeleton();
    let skeleton = scenario.entity("familiar");
    let reaction = cost("resource.reaction");
    systems::resources::spend(&mut scenario.engine_state.world, skeleton, &reaction).unwrap();
    assert_eq!(strike(&mut scenario), Err(OrderError::NoReaction));

    let mut scenario = of_the_chain(30.0);
    let cat = take_form(&mut scenario, CHAIN, "cat");
    move_to(&mut scenario, cat, 15.0, 0.0);
    begin(&mut scenario);
    assert_eq!(strike(&mut scenario), Err(OrderError::WrongTarget));

    let mut scenario = meet("hero.druid", 2, 20.0);
    let cat = take_form(&mut scenario, "action.druid.wild_companion", "cat");
    move_to(&mut scenario, cat, 17.0, 0.0);
    begin(&mut scenario);
    assert_eq!(strike(&mut scenario), Err(OrderError::DoesNotAttack));
}

// -- F4: a touch through it --

/// The warlock knows `spell`, and the cat sits so many feet from the foe, who is 60 feet away
fn with_cat_by_the_foe(spell: &str, level: u8, feet: f32) -> Scenario {
    let mut scenario = of_the_chain(60.0);
    know(&mut scenario, spell, level);
    let cat = take_form(&mut scenario, CHAIN, "cat");
    move_to(&mut scenario, cat, 60.0 - feet, 0.0);
    begin(&mut scenario);
    scenario
}

fn can_touch(scenario: &Scenario, spell: &str, target: &str) -> bool {
    let caster = scenario.entity("caster");
    let action = ActionId::new("nat20_core", format!("action.{spell}"));
    let known = systems::actions::available_actions(&scenario.engine_state, caster);
    let (context, cost) = known[&action][0].clone();
    let target =
        EntityIdentifier::from_world(&scenario.engine_state.world, scenario.entity(target));
    systems::actions::action_usable_on_targets(
        &scenario.engine_state,
        caster,
        &action,
        None,
        &context,
        &cost,
        &[nat20_core::components::actions::targeting::TargetInstance::entity(target)],
        &[],
    )
    .is_ok()
}

#[test]
fn a_touch_goes_through_the_familiar_with_its_reaction() {
    let mut scenario = with_cat_by_the_foe("shocking_grasp", 0, 4.0);
    let cat = scenario.entity("familiar");
    assert!(can_touch(&scenario, "shocking_grasp", "foe"));
    scenario.probe("caster").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Spell),
        D20CheckOutcome::Success,
    );
    let before = scenario.probe("foe").hp();
    scenario
        .probe("caster")
        .act("action.shocking_grasp")
        .target_entity("foe")
        .perform();
    assert!(scenario.probe("foe").hp() < before);
    assert!(!has(&scenario, cat, "resource.reaction"));
    assert!(!can_touch_again(&mut scenario), "its Reaction is gone");
}

/// On the caster's next turn, without the familiar's own in between
fn can_touch_again(scenario: &mut Scenario) -> bool {
    let caster = scenario.entity("caster");
    systems::helpers::get_component_mut::<ResourceMap>(&mut scenario.engine_state.world, caster)
        .restore_all(&cost("resource.action"))
        .unwrap();
    can_touch(scenario, "shocking_grasp", "foe")
}

#[test]
fn a_touch_goes_only_where_the_familiar_is() {
    assert!(!can_touch(
        &with_cat_by_the_foe("shocking_grasp", 0, 15.0),
        "shocking_grasp",
        "foe"
    ));
    // A spell with a range of its own goes no farther for it
    let mut scenario = with_cat_by_the_foe("poison_spray", 0, 4.0);
    assert!(!can_touch(&scenario, "poison_spray", "foe"));
    // Nor does one that is more than 100 feet from its caster
    know(&mut scenario, "shocking_grasp", 0);
    assert!(can_touch(&scenario, "shocking_grasp", "foe"));
    scenario
        .probe("caster")
        .teleport([-60.0 * METRES_PER_FOOT, 0.0, 0.0]);
    assert!(!can_touch(&scenario, "shocking_grasp", "foe"));
}

#[test]
fn a_caster_who_reaches_the_target_leaves_the_familiar_its_reaction() {
    let mut scenario = with_cat_by_the_foe("shocking_grasp", 0, 4.0);
    let cat = scenario.entity("familiar");
    scenario
        .probe("caster")
        .teleport([60.0 * METRES_PER_FOOT, 0.0, 1.2]);
    scenario
        .probe("caster")
        .act("action.shocking_grasp")
        .target_entity("foe")
        .perform();
    assert!(has(&scenario, cat, "resource.reaction"));
}

// -- F5 and F6: its eyes and its pocket --

#[test]
fn its_eyes_are_a_bonus_action_that_is_told() {
    let mut scenario = of_the_chain(60.0);
    scenario
        .probe("caster")
        .assert_action_unavailable(SEE_THROUGH);
    take_form(&mut scenario, CHAIN, "cat");
    begin(&mut scenario);
    scenario.probe("caster").act(SEE_THROUGH).perform();
    scenario
        .probe("caster")
        .assert_resource("resource.bonus_action", Operator::Equal(0));
}

#[rstest]
#[case::in_this_game(false)]
#[case::from_a_save(true)]
fn a_familiar_sent_away_waits_in_its_pocket_as_it_was(#[case] saved: bool) {
    let mut scenario = of_the_chain(60.0);
    let skeleton = take_form(&mut scenario, CHAIN, "skeleton");
    scenario.add_handle("skeleton".to_string(), skeleton);
    scenario.probe("skeleton").damage(4, DamageType::Slashing);
    let left = scenario.probe("skeleton").hp();
    begin(&mut scenario);
    dismiss(&mut scenario);
    scenario
        .probe("caster")
        .assert_resource("resource.action", Operator::Equal(0))
        .assert_action_unavailable(SEE_THROUGH)
        .assert_action_unavailable(CALL_BACK);
    end_fight(&mut scenario);
    if saved {
        let save = scenario.save_to_target(SaveFileTarget::String).unwrap();
        scenario
            .load_from_source(save, LoadPolicy::Strict, false)
            .unwrap();
    }
    scenario.probe("caster").act(CALL_BACK).perform();
    let back = the_familiar(&scenario).expect("it came back");
    scenario.add_handle("back".to_string(), back);
    assert_eq!(scenario.probe("back").hp(), left);
    assert_eq!(stat_block(&scenario, back), "nat20_core::monster.skeleton");
    scenario
        .probe("caster")
        .assert_action_unavailable(CALL_BACK)
        .assert_action_available(SEE_THROUGH);
}

#[test]
fn a_familiar_that_falls_is_gone_until_it_is_called_again() {
    let mut scenario = of_the_chain(60.0);
    let cat = take_form(&mut scenario, CHAIN, "cat");
    scenario.add_handle("cat".to_string(), cat);
    scenario.probe("cat").damage(10, DamageType::Slashing);
    scenario.update(0.1);
    assert_eq!(endings(&scenario), vec![CalledEnd::Killed]);
    scenario
        .probe("caster")
        .assert_action_unavailable(CALL_BACK)
        .assert_action_unavailable(SEE_THROUGH);
    take_form(&mut scenario, CHAIN, "cat");
}

#[test]
fn a_call_empties_the_pocket() {
    let mut scenario = of_the_chain(60.0);
    take_form(&mut scenario, CHAIN, "cat");
    dismiss(&mut scenario);
    take_form(&mut scenario, CHAIN, "rat");
    scenario
        .probe("caster")
        .assert_action_unavailable(CALL_BACK);
    assert!(familiar::pocketed(&scenario.engine_state.world, scenario.entity("caster")).is_none());
}
