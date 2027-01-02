//! A5E magic items that call something (A5E System Reference Document, Enchanted Items;
//! nat20-table's Summons design §6): the four True Names, the Archaic Creed, Death's Essence
//! Pendant, the Faerie Love Letter, the Unliving Rune's zombie and what grows from the Seeds of
//! Necessity.

extern crate nat20_core;

use hecs::Entity;
use nat20_core::{
    components::{
        ability::Ability,
        called::{Called, CalledEnd, Order},
        d20::{D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageType},
        dice::{DiceSet, DieSize},
        faction::{Attitude, FactionSet},
        health::life_state::LifeState,
        id::{ActionId, EffectId, FactionId, ItemId, Name},
        items::equipment::weapon::WeaponKind,
        modifier::{ModifierKindResult, ModifierSource},
        resource::RechargeRule,
        rng,
        saving_throw::SavingThrowKind,
        time::{TimeMode, TimeStep},
    },
    engine::{action_prompt::ActionPromptKind, command::PlayerId, event::EventKind},
    systems::{
        self,
        called::orders::{self, OrderError},
    },
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;
use uom::si::{f32::Length, length::foot};
use uuid::Uuid;

const AERODITE: &str = "aerodite_the_autumn_queens_true_name";
const CULDARATH: &str = "culdarath_the_ninth_rings_true_name";
const PERDITA: &str = "perdita_ravenwings_true_name";
const HOLTRATHAMOGG: &str = "that_which_spies_from_infinitys_true_name";
const PENDANT: &str = "deaths_essence_pendant";
const CHARMED: &str = "effect.condition.charmed";
const INCAPACITATED: &str = "effect.condition.incapacitated";
const INDIFFERENT: &str = "effect.spell.calm_emotions.indifferent";

/// Nobody the AI plays
fn player() -> Option<PlayerId> {
    Some(PlayerId(Uuid::from_u128(1)))
}

fn save(ability: Ability) -> D20CheckKind {
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(ability))
}

/// A fighter with the item, attuned to it where it asks, and two foes 5 and 15 feet away who
/// fail the saves this file asks for
fn fighter_with(item: &str) -> Scenario {
    let mut scenario = Scenario::new();
    for (handle, faction, x, z) in [
        ("hero", "faction.players", 0.0, 0.0),
        ("foe", "faction.goblins", 1.5, 0.0),
        ("other", "faction.goblins", 4.5, 1.5),
    ] {
        scenario
            .spawn_hero(handle, "hero.fighter")
            .level(4)
            .faction(faction)
            .position([x, 0.0, z], true)
            .owner(player())
            .spawn();
    }
    let id = format!("item.{item}");
    scenario.probe("hero").give_item(id.as_str());
    let hero = scenario.entity("hero");
    let _ =
        systems::attunement::attune(&mut scenario.engine_state, hero, &ItemId::from(id.as_str()));
    systems::attunement::sync_carried(&mut scenario.engine_state, hero);
    for handle in ["foe", "other"] {
        for ability in [
            Ability::Dexterity,
            Ability::Wisdom,
            Ability::Charisma,
            Ability::Constitution,
        ] {
            scenario
                .probe(handle)
                .d20_force_outcome(save(ability), D20CheckOutcome::Failure);
        }
    }
    scenario
}

fn fight(scenario: &mut Scenario) {
    scenario
        .encounter()
        .initiative_order(vec!["hero", "foe", "other"])
        .build();
}

fn new_turn(scenario: &mut Scenario) {
    let hero = scenario.entity("hero");
    systems::resources::recharge(&mut scenario.engine_state.world, hero, &RechargeRule::Turn);
}

fn act(scenario: &mut Scenario, action: &str) {
    new_turn(scenario);
    let action = format!("action.item.{action}");
    scenario.probe("hero").act(action.as_str()).perform();
}

fn act_on(scenario: &mut Scenario, action: &str, target: &str) {
    new_turn(scenario);
    let action = format!("action.item.{action}");
    scenario
        .probe("hero")
        .act(action.as_str())
        .target_entity(target)
        .perform();
}

/// Starts the fight and says the name on the parchment
fn with_vision(item: &str) -> Scenario {
    let mut scenario = fighter_with(item);
    fight(&mut scenario);
    act(&mut scenario, &format!("invoke_{item}"));
    scenario
        .probe("hero")
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_effect(format!("effect.item.{item}_vision").as_str());
    scenario
}

fn has_item(scenario: &Scenario, item: &str) -> bool {
    systems::attunement::has_item(
        &scenario.engine_state.world,
        scenario.entity("hero"),
        &ItemId::from(format!("item.{item}").as_str()),
    )
}

/// The claim given up: no parchment, no vision
fn assert_revoked(scenario: &mut Scenario, item: &str) {
    assert!(!has_item(scenario, item));
    scenario
        .probe("hero")
        .assert_no_effect(format!("effect.item.{item}_vision").as_str());
}

fn called(scenario: &Scenario) -> Vec<(Entity, Called)> {
    let world = &scenario.engine_state.world;
    systems::called::called_by(world, scenario.entity("hero"))
        .into_iter()
        .map(|entity| (entity, systems::called::called(world, entity).unwrap()))
        .collect()
}

fn the_creature(scenario: &mut Scenario) -> Entity {
    let called = called(scenario);
    assert_eq!(called.len(), 1);
    scenario.add_handle("creature".to_string(), called[0].0);
    called[0].0
}

fn name(scenario: &Scenario, entity: Entity) -> String {
    systems::helpers::get_component::<Name>(&scenario.engine_state.world, entity)
        .as_str()
        .to_string()
}

fn attitude(scenario: &Scenario, of: Entity, handle: &str) -> Attitude {
    systems::factions::mutual_attitude(&scenario.engine_state.world, of, scenario.entity(handle))
}

fn round(scenario: &mut Scenario) {
    for handle in ["hero", "foe", "other"] {
        scenario.probe(handle).end_turn();
    }
}

/// Lets the AI play a called creature until its turn is over, nobody taking a Reaction
fn play(scenario: &mut Scenario, creature: Entity) {
    for _ in 0..400 {
        let on = scenario
            .engine_state
            .encounter_for_entity(scenario.entity("hero"))
            .unwrap()
            .current_entity();
        if on != creature {
            return;
        }
        for handle in ["hero", "foe", "other"] {
            let asked = scenario
                .engine_state
                .next_prompt_entity(scenario.entity(handle))
                .is_some_and(|prompt| matches!(prompt.kind, ActionPromptKind::Reactions { .. }));
            if asked {
                scenario.react(handle).option_none().perform();
            }
        }
        scenario.update(0.1);
    }
    panic!("the creature's turn doesn't end");
}

/// How the last attack roll `by` somebody was made
fn last_attack(scenario: &Scenario, by: &str) -> (i32, RollMode) {
    let by = scenario.entity(by);
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .rev()
        .find_map(|event| match &event.kind {
            EventKind::D20CheckResolved { actor, result, .. }
                if actor.id() == by
                    && matches!(result.check.kind(), D20CheckKind::AttackRoll(_)) =>
            {
                Some((
                    result.total_modifier(),
                    result.advantage_tracker().roll_mode(),
                ))
            }
            _ => None,
        })
        .unwrap()
}

/// The dice of every damage roll, in order
fn damage_dice(scenario: &Scenario) -> Vec<Vec<(DiceSet, DamageType)>> {
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::DamageRollResolved { result, .. } => Some(
                result
                    .components
                    .iter()
                    .flat_map(|component| {
                        component.result.iter().filter_map(|(_, kind)| match kind {
                            ModifierKindResult::Dice(dice) => {
                                Some((dice.dice(), component.damage_type))
                            }
                            _ => None,
                        })
                    })
                    .collect(),
            ),
            _ => None,
        })
        .collect()
}

// -- The four True Names --

#[rstest]
#[case(AERODITE, "revoke_claim_on_aerodite")]
#[case(CULDARATH, "revoke_claim_on_culdarath")]
#[case(PERDITA, "revoke_claim_on_perdita")]
#[case(HOLTRATHAMOGG, "revoke_claim_on_holtrathamogg")]
fn a_vision_comes_once_a_day_for_a_minute(#[case] item: &str, #[case] revoke: &str) {
    let invoke = format!("action.item.invoke_{item}");
    let revoke = format!("action.item.{revoke}");
    let mut scenario = fighter_with(item);
    scenario.probe("hero").assert_no_action(revoke.as_str());
    fight(&mut scenario);
    act(&mut scenario, &format!("invoke_{item}"));
    scenario.probe("hero").assert_has_action(revoke.as_str());
    for _ in 0..10 {
        round(&mut scenario);
    }
    scenario
        .probe("hero")
        .assert_no_action(revoke.as_str())
        .assert_action_unavailable(invoke.as_str());
    assert!(has_item(&scenario, item));
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    act(&mut scenario, &format!("invoke_{item}"));
}

#[test]
fn aerodite_whispers_to_a_creature_beside_her_summoner() {
    let mut scenario = with_vision(AERODITE);
    act(&mut scenario, "ask_aerodite_for_nature");
    act_on(&mut scenario, "ask_aerodite_to_charm", "foe");
    scenario.probe("foe").assert_effect(CHARMED);
    // "Until the end of their next turn"
    scenario.probe("hero").end_turn();
    scenario.probe("foe").assert_effect(CHARMED).end_turn();
    scenario.probe("foe").assert_no_effect(CHARMED);
}

/// A 30-foot cube around the two foes, clear of the hero, who aims past them: with a foe in the
/// way the hero would walk up first
fn dream(scenario: &mut Scenario) {
    new_turn(scenario);
    scenario.probe("hero").teleport([-6.0, 0.0, 0.0]);
    scenario
        .probe("hero")
        .act("action.item.revoke_claim_on_aerodite")
        .target_point([3.0, 0.0, -2.5])
        .perform();
}

#[test]
fn aerodite_s_dream_holds_everybody_in_it_until_harm_or_a_shake() {
    let mut scenario = with_vision(AERODITE);
    dream(&mut scenario);
    assert_revoked(&mut scenario, AERODITE);
    for handle in ["foe", "other"] {
        scenario
            .probe(handle)
            .assert_effect("effect.item.dreaming_entranced")
            .assert_effect(CHARMED)
            .assert_effect(INCAPACITATED)
            .assert_movement_speed(Operator::Equal(Length::new::<foot>(0.0)));
    }
    scenario.probe("foe").damage(1, DamageType::Fire);
    act_on_action(&mut scenario, "action.shake_out_of_stupor", "other");
    for handle in ["foe", "other"] {
        scenario
            .probe(handle)
            .assert_no_effect("effect.item.dreaming_entranced")
            .assert_no_effect(CHARMED)
            .assert_no_effect(INCAPACITATED);
    }
}

/// Anyone beside the target can do it: the hero steps up to it
fn act_on_action(scenario: &mut Scenario, action: &str, target: &str) {
    let mut beside = scenario.position(target);
    beside.x -= 1.5;
    new_turn(scenario);
    scenario.probe("hero").teleport(beside);
    scenario
        .probe("hero")
        .act(action)
        .target_entity(target)
        .perform();
}

#[test]
fn culdarath_shines_and_then_burns() {
    let mut scenario = with_vision(CULDARATH);
    act(&mut scenario, "ask_culdarath_for_a_flame");
    act(&mut scenario, "ask_culdarath_to_translate");
    act(&mut scenario, "ask_culdarath_to_shine");
    scenario
        .probe("hero")
        .assert_effect("effect.item.culdarath_shining");
    new_turn(&mut scenario);
    scenario
        .probe("hero")
        .act("action.item.revoke_claim_on_culdarath")
        .target_point([0.0, 0.0, 1.5])
        .perform();
    assert_revoked(&mut scenario, CULDARATH);
    assert_eq!(
        systems::things::things(&scenario.engine_state.world).len(),
        1
    );
    assert_eq!(damage_dice(&scenario), Vec::<Vec<_>>::new());
    let before = scenario.probe("other").hp();
    act_on(&mut scenario, "roll_culdarath", "other");
    let fire = vec![(DiceSet::new(2, DieSize::D6), DamageType::Fire)];
    assert_eq!(damage_dice(&scenario), vec![fire.clone()]);
    assert!(scenario.probe("other").hp() < before);
    // And whoever ends their turn beside it
    scenario.probe("hero").end_turn();
    scenario.probe("foe").end_turn();
    let burned = damage_dice(&scenario).len();
    scenario.probe("other").end_turn();
    assert_eq!(damage_dice(&scenario).len(), burned + 1);
}

/// Perdita curses the foe in the way chosen
fn cursed(variant: &str) -> Scenario {
    let mut scenario = with_vision(PERDITA);
    new_turn(&mut scenario);
    scenario
        .probe("hero")
        .act("action.item.revoke_claim_on_perdita")
        .variant(format!("variant.perdita_curse.{variant}").as_str())
        .target_entity("foe")
        .perform();
    assert_revoked(&mut scenario, PERDITA);
    scenario
        .probe("foe")
        .assert_effect(format!("effect.item.perdita_curse_{variant}").as_str());
    scenario
}

fn strike(scenario: &mut Scenario, by: &str, target: &str) {
    scenario
        .probe(by)
        .act("action.unarmed_attack")
        .target_entity(target)
        .perform();
}

#[test]
fn perdita_s_curse_spoils_a_save() {
    let scenario = cursed("wisdom");
    let foe = scenario.entity("foe");
    let world = &scenario.engine_state.world;
    for (ability, mode) in [
        (Ability::Wisdom, RollMode::Disadvantage),
        (Ability::Strength, RollMode::Normal),
    ] {
        let kind = save(ability);
        let check = systems::d20::get(world, foe, kind);
        assert_eq!(check.advantage_tracker().roll_mode(), mode, "{ability:?}");
    }
}

#[test]
fn perdita_s_curse_spoils_the_cursed_one_s_attacks_on_her_summoner() {
    let mut scenario = cursed("attacks");
    scenario.probe("hero").end_turn();
    strike(&mut scenario, "foe", "hero");
    assert_eq!(last_attack(&scenario, "foe").1, RollMode::Disadvantage);
    scenario.probe("foe").end_turn();
    scenario.probe("other").teleport([-1.5, 0.0, 0.0]);
    strike(&mut scenario, "other", "hero");
    assert_eq!(last_attack(&scenario, "other").1, RollMode::Normal);
}

#[test]
fn the_curse_on_attacks_is_about_the_one_it_was_laid_for() {
    let mut scenario = cursed("attacks");
    // Another summoner, with a curse of their own on somebody else
    let other = scenario.entity("other");
    let ward = EffectId::new("nat20_core", "effect.item.perdita_ward");
    systems::effects::add_permanent_effect(
        &mut scenario.engine_state,
        other,
        ward,
        &ModifierSource::Base,
        None,
    );
    scenario.probe("other").teleport([-1.5, 0.0, 0.0]);
    scenario.probe("hero").end_turn();
    strike(&mut scenario, "foe", "other");
    assert_eq!(last_attack(&scenario, "foe").1, RollMode::Normal);
}

#[rstest]
#[case(D20CheckOutcome::Failure, false)]
#[case(D20CheckOutcome::Success, true)]
fn perdita_s_curse_leaves_a_creature_its_dodge(
    #[case] outcome: D20CheckOutcome,
    #[case] free: bool,
) {
    let mut scenario = cursed("dodge");
    scenario
        .probe("foe")
        .d20_force_outcome(save(Ability::Wisdom), outcome);
    scenario.probe("hero").end_turn();
    if free {
        strike(&mut scenario, "foe", "hero");
    } else {
        scenario
            .probe("foe")
            .assert_action_unavailable("action.unarmed_attack");
        // "must use its action to take the Dodge action": a Bonus Action is still its own
        scenario
            .probe("foe")
            .give_item("item.potion_of_healing")
            .assert_action_available("action.potion_of_healing");
        scenario.probe("foe").act("action.dodge").perform();
    }
}

#[test]
fn perdita_s_curse_deepens_her_summoner_s_wounds() {
    let mut scenario = cursed("wounds");
    new_turn(&mut scenario);
    scenario.probe("hero").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Unarmed)),
        D20CheckOutcome::Success,
    );
    let before = scenario.probe("foe").hp();
    strike(&mut scenario, "hero", "foe");
    let plain = {
        let hero = scenario.entity("hero");
        1 + systems::helpers::get_component::<nat20_core::components::ability::AbilityScoreMap>(
            &scenario.engine_state.world,
            hero,
        )
        .ability_modifier(&Ability::Strength)
        .total() as u32
    };
    assert!(before - scenario.probe("foe").hp() > plain);
}

#[test]
fn what_spies_from_infinity_frightens_and_then_reaches_in() {
    let mut scenario = with_vision(HOLTRATHAMOGG);
    act(&mut scenario, "ask_holtrathamogg_for_darkness");
    act(&mut scenario, "ask_holtrathamogg_to_translate");
    act_on(&mut scenario, "ask_holtrathamogg_for_madness", "foe");
    scenario
        .probe("foe")
        .assert_effect("effect.condition.frightened");
    new_turn(&mut scenario);
    scenario
        .probe("hero")
        .act("action.item.revoke_claim_on_holtrathamogg")
        .target_point([4.5, 0.0, 3.5])
        .perform();
    assert_revoked(&mut scenario, HOLTRATHAMOGG);
    scenario.probe("hero").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Spell),
        D20CheckOutcome::Success,
    );
    let stood = systems::things::things(&scenario.engine_state.world)[0]
        .thing
        .at;
    act_on(&mut scenario, "lash_with_tentacle", "other");
    assert_eq!(last_attack(&scenario, "hero").0, 6);
    assert_eq!(
        damage_dice(&scenario),
        vec![vec![(DiceSet::new(1, DieSize::D8), DamageType::Cold)]]
    );
    let slowed = "effect.item.tentacle_slowed";
    scenario.probe("other").assert_effect(slowed);
    round(&mut scenario);
    scenario.probe("other").assert_no_effect(slowed);
    // It reaches 10 feet and no more, and stays where it is
    scenario.probe("foe").teleport([-9.0, 0.0, -9.0]);
    act_on(&mut scenario, "lash_with_tentacle", "foe");
    assert_eq!(damage_dice(&scenario).len(), 1);
    assert_eq!(
        systems::things::things(&scenario.engine_state.world)[0]
            .thing
            .at,
        stood
    );
}

// -- Archaic Creed --

#[rstest]
#[case("imp", "Imp")]
#[case("quasit", "Quasit")]
fn the_archaic_creed_becomes_a_familiar(#[case] form: &str, #[case] stat_block: &str) {
    let mut scenario = fighter_with("archaic_creed");
    act(&mut scenario, "study_archaic_creed");
    scenario
        .probe("hero")
        .assert_effect("effect.item.archaic_creed_studied")
        .assert_action_unavailable("action.item.study_archaic_creed");
    new_turn(&mut scenario);
    let recite = "action.item.recite_archaic_creed";
    let variant = format!("variant.familiar.{form}");
    scenario
        .probe("hero")
        .act(recite)
        .variant(variant.as_str())
        .perform();
    let familiar = the_creature(&mut scenario);
    assert_eq!(name(&scenario, familiar), stat_block);
    assert!(called(&scenario)[0].1.terms.familiar);
    assert!(!has_item(&scenario, "archaic_creed"));
}

#[test]
fn there_is_no_minute_to_recite_in_a_fight() {
    let mut scenario = fighter_with("archaic_creed");
    fight(&mut scenario);
    scenario
        .probe("hero")
        .assert_action_unavailable("action.item.recite_archaic_creed");
}

// -- Death's Essence Pendant --

fn calm(scenario: &mut Scenario) {
    new_turn(scenario);
    let here = scenario.position("hero");
    scenario
        .probe("hero")
        .act("action.item.calm_undead_with_pendant")
        .target_point(here)
        .perform();
}

#[test]
fn the_pendant_calms_weak_undead_that_are_no_friends() {
    let mut scenario = fighter_with(PENDANT);
    for (handle, monster, x) in [
        ("zombie", "monster.zombie", -4.0),
        ("ogre", "monster.ogre_zombie", -7.0),
        ("far", "monster.skeleton", -14.0),
    ] {
        scenario
            .spawn_monster(handle, monster)
            .position([x, 0.0, 0.0], true)
            .owner(player())
            .spawn();
    }
    calm(&mut scenario);
    scenario.probe("zombie").assert_effect(INDIFFERENT);
    for handle in ["ogre", "far", "foe", "hero"] {
        scenario.probe(handle).assert_no_effect(INDIFFERENT);
    }
    scenario.probe("zombie").damage(1, DamageType::Fire);
    scenario.probe("zombie").assert_no_effect(INDIFFERENT);
}

fn raise(scenario: &mut Scenario, what: &str) {
    new_turn(scenario);
    scenario
        .probe("hero")
        .act("action.item.raise_undead_with_pendant")
        .variant(format!("variant.{PENDANT}.{what}").as_str())
        .perform();
}

#[test]
fn the_pendant_raises_three_undead_a_day_who_take_orders_until_dawn() {
    let mut scenario = fighter_with(PENDANT);
    scenario.probe("foe").teleport([12.0, 0.0, 0.0]);
    scenario.probe("other").teleport([12.0, 0.0, 3.0]);
    raise(&mut scenario, "skeleton");
    let skeleton = the_creature(&mut scenario);
    assert_eq!(name(&scenario, skeleton), "Skeleton");
    assert_eq!(attitude(&scenario, skeleton, "foe"), Attitude::Hostile);
    raise(&mut scenario, "zombie");
    raise(&mut scenario, "zombie");
    scenario
        .probe("hero")
        .assert_resource(
            format!("resource.item.{PENDANT}").as_str(),
            Operator::Equal(0),
        )
        .assert_action_unavailable("action.item.raise_undead_with_pendant")
        // Two charges are left for the undead it calms
        .assert_has_action("action.item.calm_undead_with_pendant");
    fight(&mut scenario);
    let hero = scenario.entity("hero");
    orders::give(&mut scenario.engine_state, hero, skeleton, Order::Heel).unwrap();
    // Free, as commanding it costs nothing
    scenario
        .probe("hero")
        .assert_resource("resource.bonus_action", Operator::Equal(1));
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    assert!(called(&scenario).is_empty());
}

// -- Faerie Love Letter --

/// The faerie that came with the spell
fn faerie(scenario: &mut Scenario) -> Entity {
    let faerie = the_creature(scenario);
    assert_eq!(name(scenario, faerie), "Faerie");
    assert!(!has_item(scenario, "faerie_love_letter"));
    faerie
}

#[test]
fn the_faerie_lights_up_a_cube_and_then_looks_after_itself() {
    let mut scenario = fighter_with("faerie_love_letter");
    fight(&mut scenario);
    new_turn(&mut scenario);
    scenario
        .probe("hero")
        .act("action.item.ask_faerie_for_fire")
        .target_point([4.0, 0.0, 0.0])
        .perform();
    for handle in ["foe", "other"] {
        scenario
            .probe(handle)
            .assert_effect("effect.spell.faerie_fire");
    }
    let faerie = faerie(&mut scenario);
    assert_eq!(scenario.probe("creature").hp(), 1);
    assert_eq!(scenario.probe("creature").armor_class(), 15);
    let hero = scenario.entity("hero");
    assert_eq!(
        orders::give(&mut scenario.engine_state, hero, faerie, Order::Heel),
        Err(OrderError::TooFar)
    );
    for turn in 1..=10 {
        assert_eq!(called(&scenario).len(), 1, "round {turn}");
        scenario.probe("hero").end_turn();
        play(&mut scenario, faerie);
        scenario.probe("foe").end_turn();
        scenario.probe("other").end_turn();
    }
    assert!(called(&scenario).is_empty());
    assert!(damage_dice(&scenario).is_empty());
}

#[test]
fn the_faerie_heals() {
    let mut scenario = fighter_with("faerie_love_letter");
    scenario.probe("hero").damage(20, DamageType::Fire);
    let before = scenario.probe("hero").hp();
    act_on(&mut scenario, "ask_faerie_for_healing", "hero");
    let healed = scenario.probe("hero").hp() - before;
    assert!((4..=10).contains(&healed), "{healed}");
    faerie(&mut scenario);
}

#[test]
fn the_faerie_makes_a_creature_laugh_until_it_saves() {
    let mut scenario = fighter_with("faerie_love_letter");
    fight(&mut scenario);
    act_on(&mut scenario, "ask_faerie_for_laughter", "foe");
    let laughing = "effect.spell.hideous_laughter";
    scenario.probe("foe").assert_effect(laughing);
    let faerie = faerie(&mut scenario);
    scenario
        .probe("foe")
        .d20_force_outcome(save(Ability::Wisdom), D20CheckOutcome::Success);
    scenario.probe("hero").end_turn();
    play(&mut scenario, faerie);
    scenario.probe("foe").assert_effect(laughing).end_turn();
    scenario.probe("foe").assert_no_effect(laughing);
}

#[test]
fn the_letter_casts_a_cantrip_once_a_day() {
    let mut scenario = fighter_with("faerie_love_letter");
    let druidcraft = ActionId::from("action.druidcraft");
    scenario.probe("hero").act(druidcraft.clone()).perform();
    scenario
        .probe("hero")
        .assert_action_unavailable("action.druidcraft")
        .assert_action_unavailable("action.mending")
        // The favour is still there to be called in
        .assert_has_action("action.item.ask_faerie_for_fire");
}

// -- The Unliving Rune on a corpse --

/// The foe is a corpse
fn lay_low(scenario: &mut Scenario) {
    let foe = scenario.entity("foe");
    scenario.probe("foe").kill();
    let world = &mut scenario.engine_state.world;
    systems::helpers::set_component(world, foe, LifeState::Dead);
}

fn lay_rune(scenario: &mut Scenario, hit_points: u32) {
    new_turn(scenario);
    scenario
        .probe("hero")
        .act("action.item.lay_unliving_rune_on_corpse")
        .variant(format!("variant.unliving_rune.{hit_points}_hit_points").as_str())
        .target_entity("foe")
        .perform();
}

#[test]
fn a_corpse_obeys_for_as_many_rounds_as_hit_points_and_then_turns() {
    let mut scenario = fighter_with("unliving_rune");
    fight(&mut scenario);
    new_turn(&mut scenario);
    scenario
        .probe("hero")
        .act("action.item.lay_unliving_rune_on_corpse")
        .variant("variant.unliving_rune.1_hit_points")
        .target_entity("foe")
        .assert_perform_fails();
    lay_low(&mut scenario);
    let before = scenario.probe("hero").hp();
    lay_rune(&mut scenario, 5);
    assert_eq!(scenario.probe("hero").hp(), before - 5);
    assert!(!has_item(&scenario, "unliving_rune"));
    scenario
        .probe("foe")
        .assert_effect("effect.item.animated_corpse");
    let zombie = the_creature(&mut scenario);
    assert_eq!(name(&scenario, zombie), "Zombie");
    let from = scenario.position("creature") - scenario.position("foe");
    assert!(from.norm() < 2.0, "rose {} m away", from.norm());
    assert_eq!(attitude(&scenario, zombie, "hero"), Attitude::Friendly);

    for turn in 1..=5 {
        assert_eq!(called(&scenario).len(), 1, "round {turn}");
        scenario.probe("hero").end_turn();
        play(&mut scenario, zombie);
        scenario.probe("other").end_turn();
    }
    assert!(called(&scenario).is_empty());
    assert!(scenario.probe("creature").is_alive());
    assert_eq!(attitude(&scenario, zombie, "hero"), Attitude::Hostile);
    let monsters = FactionSet::from([FactionId::new("nat20_core", "faction.monsters")]);
    let goblin = scenario.entity("other");
    systems::helpers::set_component(&mut scenario.engine_state.world, goblin, monsters);
    assert_eq!(attitude(&scenario, zombie, "other"), Attitude::Hostile);
    let gone: Vec<CalledEnd> = scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter_map(|event| match event.kind {
            EventKind::CalledGone { reason, .. } => Some(reason),
            _ => None,
        })
        .collect();
    assert_eq!(gone, vec![CalledEnd::TurnedHostile]);
    // It still has its turns
    scenario.probe("hero").end_turn();
    play(&mut scenario, zombie);
}

#[test]
fn nobody_feeds_the_rune_more_than_they_have() {
    let mut scenario = fighter_with("unliving_rune");
    lay_low(&mut scenario);
    let all_but_ten = scenario.probe("hero").hp() - 10;
    scenario.probe("hero").damage(all_but_ten, DamageType::Fire);
    new_turn(&mut scenario);
    scenario
        .probe("hero")
        .act("action.item.lay_unliving_rune_on_corpse")
        .variant("variant.unliving_rune.10_hit_points")
        .target_entity("foe")
        .assert_perform_fails();
    lay_rune(&mut scenario, 5);
    assert_eq!(scenario.probe("hero").hp(), 5);
}

// -- Seeds of Necessity --

/// Seeded until the seed grows `what`; what came is everybody nobody spawned
fn plant_until(what: &str) -> (Scenario, Vec<Entity>) {
    for seed in 0..2000 {
        let mut scenario = fighter_with("seeds_of_necessity");
        let everybody = |scenario: &Scenario| -> Vec<Entity> {
            let world = &scenario.engine_state.world;
            world
                .query::<(Entity, &Name)>()
                .iter()
                .map(|(entity, _)| entity)
                .collect()
        };
        let before = everybody(&scenario);
        fight(&mut scenario);
        rng::seed(seed);
        act(&mut scenario, "plant_seed_of_necessity");
        let came: Vec<Entity> = everybody(&scenario)
            .into_iter()
            .filter(|entity| !before.contains(entity))
            .collect();
        let names: Vec<String> = came.iter().map(|entity| name(&scenario, *entity)).collect();
        if names.join("") == what {
            return (scenario, came);
        }
    }
    panic!("no seed grew {what:?}")
}

#[test]
fn a_seed_grows_what_was_pictured() {
    let (scenario, _) = plant_until("");
    assert!(called(&scenario).is_empty());
}

#[test]
fn a_bad_seed_grows_an_enemy_into_the_fight() {
    let (scenario, came) = plant_until("Awakened Tree");
    assert!(called(&scenario).is_empty());
    let hero = scenario.entity("hero");
    let in_the_fight = scenario
        .engine_state
        .encounter_for_entity(hero)
        .unwrap()
        .initiative_order()
        .iter()
        .any(|(entity, _)| *entity == came[0]);
    assert!(in_the_fight);
    for handle in ["hero", "foe"] {
        assert_eq!(attitude(&scenario, came[0], handle), Attitude::Hostile);
    }
}

#[test]
fn the_best_seed_grows_a_friend() {
    let (scenario, came) = plant_until("Awakened Shrub");
    assert_eq!(called(&scenario).len(), 1);
    assert_eq!(attitude(&scenario, came[0], "hero"), Attitude::Friendly);
}

#[test]
fn a_shake_wakes_nobody_who_is_not_in_a_stupor() {
    let mut scenario = fighter_with(AERODITE);
    let stupor = EffectId::from("effect.spell.stupor");
    let foe = scenario.entity("foe");
    assert!(!systems::effects::has_effect(
        &scenario.engine_state,
        foe,
        &stupor
    ));
    scenario
        .probe("hero")
        .act("action.shake_out_of_stupor")
        .target_entity("foe")
        .assert_perform_fails();
}

/// Time out of a fight, kept for the pendant's hour
#[test]
fn the_calm_lasts_an_hour() {
    let mut scenario = fighter_with(PENDANT);
    scenario
        .spawn_monster("zombie", "monster.zombie")
        .position([-4.0, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    calm(&mut scenario);
    for handle in ["hero", "zombie"] {
        let entity = scenario.entity(handle);
        systems::time::set_time_mode(&mut scenario.engine_state.world, entity, TimeMode::RealTime);
        systems::time::advance_time(
            &mut scenario.engine_state,
            entity,
            TimeStep::RealTime {
                delta_seconds: 3601.0,
            },
        );
    }
    scenario.update(0.0);
    scenario.probe("zombie").assert_no_effect(INDIFFERENT);
}
