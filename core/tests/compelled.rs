//! A compelled creature (ENG-65; nat20-table decision 0157): on its own turn it is driven by the
//! side of whoever compels it, within what the effect allows. Command (SRD 5.2.1) is the first
//! case, one test for each clause of its text.

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionConditionResolution,
        activity::{Activity, ActivityError},
        d20::{D20CheckKind, D20CheckOutcome},
        effects::{
            compelled::{CompelledKind, CompelledMovement},
            effect::{EffectGrantedAction, EffectInstanceTemplate, EffectLifetimeTemplate},
        },
        id::{ActionId, SpeciesId, SpellId},
        items::equipment::slots::EquipmentSlot,
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
        spells::spellbook::{GrantedSpellSource, SpellSource},
    },
    engine::command::{Command, CommandError, InventoryCommand, InventoryCommandError},
    registry::registry::{ActionsRegistry, EffectsRegistry},
    systems::{self, compelled, movement::MovementError},
    test_utils::{
        players::GUEST,
        scenario::{Operator, Scenario},
    },
};
use rstest::rstest;

const COMMAND: &str = "action.command";
const PRONE: &str = "effect.condition.prone";
const DROP: &str = "action.compelled.drop";
const GROVEL: &str = "action.compelled.grovel";
const WISDOM_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));
const WORDS: [&str; 5] = ["approach", "drop", "flee", "grovel", "halt"];

fn word_effect(word: &str) -> String {
    format!("effect.spell.command.{word}")
}

/// The caster, who knows Command and is a player's, and the hero of another player 6 meters from
/// them, in a fight: it is the caster's turn, and the target's is next
fn caster_and_target() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("caster", "hero.fighter")
        .level(1)
        .owner(Some(GUEST))
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("target", "hero.fighter")
        .level(1)
        .position([6.0, 0.0, 0.0], true)
        .spawn();
    let caster = scenario.entity("caster");
    systems::spells::add_spell(
        &mut scenario.engine_state,
        caster,
        &SpellId::from("spell.command"),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species(SpeciesId::from("species.dragonborn")),
            level: 1,
        },
    )
    .unwrap();
    scenario
        .probe("target")
        .d20_force_outcome(WISDOM_SAVE, D20CheckOutcome::CriticalFailure);
    scenario
        .encounter()
        .initiative_order(vec!["caster", "target"])
        .build();
    scenario
}

fn speak(scenario: &mut Scenario, caster: &str, word: &str) {
    scenario
        .probe(caster)
        .act(COMMAND)
        .variant(format!("variant.command.{word}").as_str())
        .target_entity("target")
        .perform();
}

/// The target on the turn it is driven, told `word`
fn told(word: &str) -> Scenario {
    let mut scenario = caster_and_target();
    speak(&mut scenario, "caster", word);
    scenario.probe("caster").end_turn();
    scenario
}

fn walk(scenario: &mut Scenario, goal: [f32; 3]) -> Result<(), ActivityError> {
    let entity = scenario.entity("target");
    scenario.engine_state.submit_activity(Activity::Move {
        entity,
        goal: goal.into(),
    })?;
    for _ in 0..40 {
        scenario.update(0.1);
    }
    Ok(())
}

#[track_caller]
fn assert_walk_refused(scenario: &mut Scenario, goal: [f32; 3]) {
    let before = scenario.probe("target").position();
    let refused = walk(scenario, goal);
    assert!(
        matches!(
            refused,
            Err(ActivityError::MovementError(
                MovementError::ConditionPrevents
            ))
        ),
        "{refused:?}"
    );
    assert_eq!(scenario.probe("target").position(), before);
}

/// The actions and Bonus Actions open to the target
fn open_actions(scenario: &Scenario) -> Vec<String> {
    let target = scenario.entity("target");
    systems::actions::available_actions(&scenario.engine_state, target)
        .into_iter()
        .filter(|(_, contexts)| {
            contexts
                .iter()
                .any(|(_, cost)| !cost.contains_key(&"resource.reaction".into()))
        })
        .map(|(action, _)| action.id().to_string())
        .collect()
}

fn distance_feet(scenario: &Scenario) -> f32 {
    systems::geometry::distance_between_entities(
        &scenario.engine_state.world,
        scenario.entity("caster"),
        scenario.entity("target"),
    )
    .unwrap()
    .get::<uom::si::length::foot>()
}

// -- The effect --

#[test]
fn every_word_compels_and_names_actions_that_exist() {
    for word in WORDS {
        let effect = EffectsRegistry::get(&word_effect(word).as_str().into()).unwrap();
        let compelled = effect.compelled.as_ref().unwrap();
        assert_eq!(compelled.kind, CompelledKind::Word, "{word}");
        for action in &compelled.actions {
            assert!(ActionsRegistry::get(action).is_some(), "{word}: {action}");
        }
        for granted in &effect.actions {
            let EffectGrantedAction::Action { id } = granted else {
                panic!("{word} grants a spell");
            };
            assert!(compelled.actions.contains(id), "{word}: {id}");
        }
    }
}

#[rstest]
fn a_failed_wisdom_save_lays_the_word_and_a_made_one_nothing(
    #[values("approach", "drop", "flee", "grovel", "halt")] word: &str,
    #[values(true, false)] saved: bool,
) {
    let mut scenario = caster_and_target();
    if saved {
        scenario
            .probe("target")
            .d20_force_outcome(WISDOM_SAVE, D20CheckOutcome::CriticalSuccess);
    }
    speak(&mut scenario, "caster", word);
    assert_eq!(
        scenario
            .probe("target")
            .has_effect(word_effect(word).as_str()),
        !saved
    );
    // Nothing happens at the word: the target follows it on its next turn
    scenario.probe("target").assert_no_effect(PRONE);
    let world = &scenario.engine_state.world;
    let compelled = compelled::compelled(world, scenario.entity("target"));
    assert_eq!(
        compelled.and_then(|compelled| compelled.by),
        (!saved).then(|| scenario.entity("caster"))
    );
}

#[test]
fn one_more_creature_obeys_for_each_slot_level_above_1() {
    let mut scenario = caster_and_target();
    let caster = scenario.entity("caster");
    systems::spells::add_spell(
        &mut scenario.engine_state,
        caster,
        &SpellId::from("spell.command"),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species(SpeciesId::from("species.elf")),
            level: 2,
        },
    )
    .unwrap();
    scenario
        .spawn_hero("second", "hero.fighter")
        .level(1)
        .position([6.0, 0.0, 3.0], true)
        .spawn();
    scenario
        .probe("second")
        .d20_force_outcome(WISDOM_SAVE, D20CheckOutcome::CriticalFailure);
    scenario
        .probe("caster")
        .act(COMMAND)
        .variant("variant.command.halt")
        .context_spell_level(2)
        .target_entities(vec!["target", "second"])
        .perform();
    for obeys in ["target", "second"] {
        scenario
            .probe(obeys)
            .assert_effect(word_effect("halt").as_str());
    }
}

// -- Whose turn it is --

#[test]
fn the_casters_player_decides_on_the_targets_turn_and_only_then() {
    let mut scenario = caster_and_target();
    let target = scenario.entity("target");
    let own = systems::control::controller(&scenario.engine_state, target);
    assert_ne!(own, Some(GUEST));

    speak(&mut scenario, "caster", "halt");
    // Still the caster's turn: the target's decisions, its Reactions, are its own
    assert_eq!(
        systems::control::controller(&scenario.engine_state, target),
        own
    );
    assert_eq!(compelled::driven(&scenario.engine_state, target), None);

    scenario.probe("caster").end_turn();
    assert_eq!(
        systems::control::controller(&scenario.engine_state, target),
        Some(GUEST)
    );

    scenario.probe("target").end_turn();
    scenario
        .probe("target")
        .assert_no_effect(word_effect("halt").as_str());
    assert_eq!(
        systems::control::controller(&scenario.engine_state, target),
        own
    );
}

#[test]
fn the_next_turn_after_the_driven_one_is_its_own() {
    let mut scenario = told("halt");
    scenario.probe("target").end_turn();
    scenario.probe("caster").end_turn();
    scenario
        .probe("target")
        .assert_action_available("action.dodge");
    walk(&mut scenario, [6.0, 0.0, 3.0]).unwrap();
}

#[test]
fn the_word_holds_when_its_speaker_is_gone_and_the_owner_follows_it() {
    let mut scenario = caster_and_target();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([20.0, 0.0, 0.0], true)
        .spawn();
    let target = scenario.entity("target");
    let own = systems::control::controller(&scenario.engine_state, target);
    speak(&mut scenario, "caster", "halt");
    scenario.probe("caster").end_turn();
    scenario.despawn("caster");
    let driven = compelled::driven(&scenario.engine_state, target).unwrap();
    assert_eq!(driven.by, None);
    assert_eq!(
        systems::control::controller(&scenario.engine_state, target),
        own
    );
    assert_eq!(open_actions(&scenario), Vec::<String>::new());
}

#[test]
fn out_of_a_fight_no_turn_is_driven() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("target", "hero.fighter")
        .level(1)
        .spawn();
    scenario
        .probe("target")
        .apply_effect(word_effect("halt").as_str());
    let target = scenario.entity("target");
    assert!(compelled::compelled(&scenario.engine_state.world, target).is_some());
    assert_eq!(compelled::driven(&scenario.engine_state, target), None);
    walk(&mut scenario, [3.0, 0.0, 0.0]).unwrap();
}

#[test]
fn a_driven_creatures_gear_is_not_the_drivers_to_handle() {
    let mut scenario = told("halt");
    let entity = scenario.entity("target");
    let slot = EquipmentSlot::MeleeMainHand;
    let expected = scenario.probe("target").equipped_item(&slot).unwrap();
    let refused = Command::Inventory(InventoryCommand::Drop {
        entity,
        item: slot.into(),
        expected,
    })
    .apply(&mut scenario.engine_state);
    assert!(matches!(
        refused,
        Err(CommandError::Inventory(InventoryCommandError::Compelled))
    ));
}

// -- The words --

#[test]
fn halt_leaves_no_move_no_action_and_no_bonus_action() {
    let mut scenario = told("halt");
    scenario
        .probe("target")
        .assert_has_action("action.fighter.second_wind");
    assert_eq!(open_actions(&scenario), Vec::<String>::new());
    assert_walk_refused(&mut scenario, [9.0, 0.0, 0.0]);
}

#[rstest]
fn a_prone_creature_that_may_not_move_stays_down(#[values("drop", "grovel", "halt")] word: &str) {
    let mut scenario = caster_and_target();
    speak(&mut scenario, "caster", word);
    scenario.probe("target").apply_effect(PRONE);
    scenario.probe("caster").end_turn();
    scenario.probe("target").assert_effect(PRONE);
}

#[test]
fn a_prone_creature_stands_up_to_flee() {
    let mut scenario = caster_and_target();
    speak(&mut scenario, "caster", "flee");
    scenario.probe("target").apply_effect(PRONE);
    scenario.probe("caster").end_turn();
    scenario.probe("target").assert_no_effect(PRONE);
}

#[test]
fn approach_walks_straight_to_the_speaker_and_stops_within_5_feet() {
    let mut scenario = told("approach");
    assert_eq!(open_actions(&scenario), Vec::<String>::new());
    // Not away, and not by the scenic route
    assert_walk_refused(&mut scenario, [9.0, 0.0, 0.0]);
    assert_walk_refused(&mut scenario, [3.0, 0.0, 3.0]);

    let entity = scenario.entity("target");
    assert!(compelled::approach_goal(&scenario.engine_state, entity).is_some());
    walk(&mut scenario, [0.0, 0.0, 0.0]).unwrap();
    let feet = distance_feet(&scenario);
    assert!(feet <= 5.0 && feet > 3.5, "{feet}");

    // "ending its turn if it moves within 5 feet of you"
    assert_walk_refused(&mut scenario, [0.0, 0.0, 0.0]);
    assert_eq!(
        compelled::approach_goal(&scenario.engine_state, entity),
        None
    );
}

/// A Frightened creature can't *willingly* move closer, and an order isn't its will
#[test]
fn a_frightened_creature_told_to_approach_approaches() {
    let mut scenario = caster_and_target();
    speak(&mut scenario, "caster", "approach");
    let (caster, target) = (scenario.entity("caster"), scenario.entity("target"));
    systems::effects::add_effect_template(
        &mut scenario.engine_state,
        caster,
        target,
        ModifierSource::Base,
        &EffectInstanceTemplate {
            effect_id: "effect.condition.frightened".into(),
            lifetime: EffectLifetimeTemplate::Permanent,
            end_condition: None,
            grapple: None,
        },
        None,
        ActionConditionResolution::Unconditional,
    );
    scenario.probe("caster").end_turn();
    walk(&mut scenario, [0.0, 0.0, 0.0]).unwrap();
    assert!(distance_feet(&scenario) <= 5.0);
}

#[test]
fn approach_goes_no_farther_than_the_speed() {
    let mut scenario = caster_and_target();
    speak(&mut scenario, "caster", "approach");
    scenario.probe("target").teleport([15.0, 0.0, 0.0]);
    scenario.probe("caster").end_turn();
    walk(&mut scenario, [0.0, 0.0, 0.0]).unwrap();
    let walked = 15.0 - scenario.probe("target").position().x;
    assert!((walked - 9.144).abs() < 0.2, "{walked}");
}

#[test]
fn drop_lets_go_of_every_weapon_and_keeps_the_shield() {
    let mut scenario = caster_and_target();
    scenario
        .probe("target")
        .equip("item.longsword")
        .equip("item.shield");
    speak(&mut scenario, "caster", "drop");
    scenario.probe("caster").end_turn();
    let held: Vec<_> = EquipmentSlot::weapon_slots()
        .iter()
        .filter(|slot| {
            systems::loadout::loadout(&scenario.engine_state.world, scenario.entity("target"))
                .has_weapon_in_hand(slot)
        })
        .collect();
    assert!(held.contains(&&EquipmentSlot::MeleeMainHand));
    assert_eq!(open_actions(&scenario), [DROP]);

    scenario.probe("target").act(DROP).perform();
    let target = scenario.entity("target");
    let loadout = systems::loadout::loadout(&scenario.engine_state.world, target);
    assert!(loadout.shield().is_some());
    for slot in EquipmentSlot::weapon_slots() {
        assert!(!loadout.has_weapon_in_hand(slot), "{slot}");
    }
    drop(loadout);
    // "and then ends its turn"
    assert_eq!(open_actions(&scenario), Vec::<String>::new());
    assert_walk_refused(&mut scenario, [9.0, 0.0, 0.0]);
}

#[test]
fn what_was_dropped_lies_at_its_feet_to_be_picked_up() {
    let mut scenario = told("drop");
    let held = scenario
        .probe("target")
        .equipped_item(&EquipmentSlot::MeleeMainHand)
        .unwrap()
        .to_string();
    scenario.assert_world_items(&[]);
    scenario.probe("target").act(DROP).perform();
    scenario.assert_world_items(&[held.as_str()]);
}

#[test]
fn a_bite_is_not_held_and_does_not_drop() {
    let mut scenario = caster_and_target();
    scenario
        .spawn_monster("wolf", "monster.wolf")
        .owner(Some(GUEST))
        .position([3.0, 0.0, 3.0], true)
        .spawn();
    scenario
        .probe("wolf")
        .apply_effect(word_effect("drop").as_str())
        .assert_has_action(DROP)
        .assert_action_unavailable(DROP);
    let wolf = scenario.entity("wolf");
    compelled::drop_held(&mut scenario.engine_state, wolf);
    scenario
        .probe("wolf")
        .assert_equipped(&EquipmentSlot::MeleeMainHand, Some("item.wolf_bite"));
}

#[test]
fn flee_moves_away_and_may_dash_and_nothing_else() {
    let mut scenario = told("flee");
    assert_eq!(open_actions(&scenario), ["action.dash"]);
    assert_walk_refused(&mut scenario, [3.0, 0.0, 0.0]);
    // Past the speaker and out on the other side comes nearer first
    assert_walk_refused(&mut scenario, [-6.0, 0.0, 0.0]);

    let entity = scenario.entity("target");
    let goal = compelled::flight_goal(&scenario.engine_state, entity).unwrap();
    walk(&mut scenario, goal.into()).unwrap();
    let after_walk = distance_feet(&scenario);
    assert!(after_walk > 40.0, "{after_walk}");
    assert_eq!(compelled::flight_goal(&scenario.engine_state, entity), None);

    scenario.probe("target").act("action.dash").perform();
    let goal = compelled::flight_goal(&scenario.engine_state, entity).unwrap();
    walk(&mut scenario, goal.into()).unwrap();
    assert!(distance_feet(&scenario) > after_walk + 20.0);
    assert_eq!(open_actions(&scenario), Vec::<String>::new());
}

#[test]
fn grovel_knocks_prone_on_its_turn_until_its_next() {
    let mut scenario = told("grovel");
    assert_eq!(open_actions(&scenario), [GROVEL]);
    scenario.probe("target").assert_no_effect(PRONE);
    scenario.probe("target").act(GROVEL).perform();
    scenario.probe("target").assert_effect(PRONE);
    assert_eq!(open_actions(&scenario), Vec::<String>::new());
    assert_walk_refused(&mut scenario, [9.0, 0.0, 0.0]);

    scenario.probe("target").end_turn();
    // The speaker's side has the turn to strike it while it is down
    scenario.probe("target").assert_effect(PRONE);
    scenario.probe("caster").end_turn();
    scenario.probe("target").assert_no_effect(PRONE);
}

// -- The AI's side --

/// A hero told `word` by a monster: no player decides, so the AI has it follow the order and
/// ends the turn
#[rstest]
#[case("approach")]
#[case("drop")]
#[case("flee")]
#[case("grovel")]
#[case("halt")]
fn a_monsters_word_is_followed_by_the_ai_and_the_turn_ends(#[case] word: &str) {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("caster", "monster.cultist_fanatic")
        .owner(Some(GUEST))
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("target", "hero.fighter")
        .level(5)
        .position([6.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .probe("target")
        .d20_force_outcome(WISDOM_SAVE, D20CheckOutcome::CriticalFailure);
    scenario
        .encounter()
        .initiative_order(vec!["caster", "target"])
        .build();
    speak(&mut scenario, "caster", word);
    scenario
        .probe("caster")
        .assert_resource("resource.monster.command", Operator::Equal(1));
    // The fanatic's player leaves the rest of the fight to the AI
    let caster = scenario.entity("caster");
    systems::control::set_owner(&mut scenario.engine_state.world, caster, None).unwrap();
    let start = distance_feet(&scenario);
    scenario.probe("caster").end_turn();
    let mut at_the_end = start;
    for _ in 0..400 {
        scenario.update(0.05);
        let world = &scenario.engine_state.world;
        if compelled::compelled(world, scenario.entity("target")).is_none() {
            break;
        }
        at_the_end = distance_feet(&scenario);
    }
    scenario
        .probe("target")
        .assert_no_effect(word_effect(word).as_str());
    let target = scenario.entity("target");
    let armed = systems::loadout::loadout(&scenario.engine_state.world, target)
        .has_weapon_in_hand(&EquipmentSlot::MeleeMainHand);
    assert_eq!(armed, word != "drop");
    assert_eq!(scenario.probe("target").has_effect(PRONE), word == "grovel");
    match word {
        "approach" => assert!(at_the_end <= 5.0, "{at_the_end}"),
        "flee" => assert!(at_the_end > start + 50.0, "{at_the_end}"),
        _ => assert_eq!(at_the_end, start),
    }
    let attacked = scenario
        .event_filter()
        .actor("target")
        .action_performed(ActionId::from("action.melee_attack"))
        .filter()
        .len();
    assert_eq!(attacked, 0);
}

#[test]
fn a_reaction_stays_the_creatures_own() {
    let scenario = told("halt");
    let target = scenario.entity("target");
    let reaction = systems::actions::all_actions(&scenario.engine_state, target)
        .remove(&ActionId::from("action.opportunity_attack"))
        .unwrap();
    let (context, cost) = &reaction[0];
    assert_eq!(
        compelled::refuses_action(
            &scenario.engine_state,
            target,
            &ActionId::from("action.opportunity_attack"),
            context,
            cost
        ),
        None
    );
}

#[test]
fn of_two_words_the_last_one_spoken_holds() {
    let mut scenario = caster_and_target();
    scenario
        .probe("target")
        .apply_effect(word_effect("flee").as_str())
        .apply_effect(word_effect("halt").as_str());
    let target = scenario.entity("target");
    let compelled = compelled::compelled(&scenario.engine_state.world, target).unwrap();
    assert_eq!(compelled.definition.movement, CompelledMovement::None);
}
