//! A creature compelled from turn to turn (ENG-93; nat20-table decision 0157): a possession, the
//! lycanthropes' curse, Suggestion and Dominate Person (SRD 5.2.1). One test for each clause of
//! the decision and of the texts.

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionConditionResolution,
        activity::Activity,
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        effects::{
            compelled::{CompelledKind, CompulsionEnd, OwnSheet},
            effect::{EffectInstanceTemplate, EffectLifetimeTemplate},
        },
        id::{ActionId, SpeciesId, SpellId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::{ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        spells::spellbook::{GrantedSpellSource, SpellSource},
    },
    engine::{
        command::{Command, CommandError, InventoryCommand, InventoryCommandError},
        event::EventKind,
    },
    registry::registry::EffectsRegistry,
    systems::{self, compelled, compelled::WordsError},
    test_utils::{
        players::GUEST,
        scenario::{Operator, Scenario},
    },
};
use rstest::rstest;

const MELEE_ATTACK: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const RESIST: &str = "action.compelled.resist";
const CHARMED: &str = "effect.condition.charmed";
const SUGGESTION: &str = "effect.spell.suggestion";
const DOMINATE: &str = "effect.spell.dominate_person";
const POSSESSION: &str = "effect.monster.possession";
const CURSE: &str = "effect.monster.lycanthropy";
const RISEN: &str = "effect.monster.lycanthropy.risen";
const LASTING: [&str; 4] = [SUGGESTION, DOMINATE, POSSESSION, RISEN];
const FAILED: D20CheckOutcome = D20CheckOutcome::CriticalFailure;
const MADE: D20CheckOutcome = D20CheckOutcome::CriticalSuccess;

fn save(ability: Ability) -> D20CheckKind {
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(ability))
}

/// The caster, a player's; the target, another player's hero of the other side, 1.5 meters away;
/// and the target's friend beyond it. In a fight: it is the caster's turn, and the target's is
/// next
fn fight() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("caster", "hero.fighter")
        .level(1)
        .owner(Some(GUEST))
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    for (name, x) in [("target", 1.5), ("friend", 3.0)] {
        scenario
            .spawn_hero(name, "hero.fighter")
            .level(5)
            .faction("faction.goblins")
            .position([x, 0.0, 0.0], true)
            .spawn();
    }
    scenario
        .encounter()
        .initiative_order(vec!["caster", "target", "friend"])
        .build();
    scenario
}

/// Lays the effect on the target by a failed Wisdom save, as a spell, a bite or a ghost does
fn lay(scenario: &mut Scenario, effect: &str) {
    let (caster, target) = (scenario.entity("caster"), scenario.entity("target"));
    let dc = D20CheckDC::SavingThrow {
        saving_throw: SavingThrowKind::Ability(Ability::Wisdom),
        dc: ModifierMap::from(ModifierSource::Custom("Test DC".into()), 12).evaluate(),
    };
    force(scenario, FAILED);
    let result = systems::d20::check_no_event(&scenario.engine_state, target, &dc, None);
    systems::effects::add_effect_template(
        &mut scenario.engine_state,
        caster,
        target,
        ModifierSource::Custom("Test hold".into()),
        &EffectInstanceTemplate {
            effect_id: effect.into(),
            lifetime: EffectLifetimeTemplate::Permanent,
            end_condition: None,
            grapple: None,
        },
        None,
        ActionConditionResolution::Conditional { dc, result },
    );
    scenario.probe("target").assert_effect(effect);
}

/// How the target's next Wisdom saves come out
fn force(scenario: &mut Scenario, outcome: D20CheckOutcome) {
    scenario
        .probe("target")
        .d20_force_outcome(save(Ability::Wisdom), outcome);
}

/// The target's turn has just opened under the effect
fn held(effect: &str) -> Scenario {
    let mut scenario = fight();
    lay(&mut scenario, effect);
    scenario.probe("caster").end_turn();
    scenario
}

fn resist(scenario: &mut Scenario, outcome: D20CheckOutcome) {
    force(scenario, outcome);
    scenario.probe("target").act(RESIST).perform();
}

/// The target has failed to resist: its turn is the driver's
fn driven(effect: &str) -> Scenario {
    let mut scenario = held(effect);
    resist(&mut scenario, FAILED);
    scenario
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

/// The target steps aside, still within everyone's reach; whether it could
fn steps(scenario: &mut Scenario) -> bool {
    let before = scenario.probe("target").position();
    let entity = scenario.entity("target");
    let goal = [before.x, before.y, before.z + 1.0].into();
    let walked = scenario
        .engine_state
        .submit_activity(Activity::Move { entity, goal })
        .is_ok();
    for _ in 0..40 {
        scenario.update(0.1);
    }
    let moved = (scenario.probe("target").position() - before).norm() > 0.5;
    assert_eq!(walked, moved);
    moved
}

fn is_driven(scenario: &Scenario) -> bool {
    compelled::driven(&scenario.engine_state, scenario.entity("target")).is_some()
}

fn end_fight(scenario: &mut Scenario) {
    let target = scenario.entity("target");
    let encounter = *scenario
        .engine_state
        .encounter_for_entity(target)
        .unwrap()
        .id();
    systems::combat::end_encounter(&mut scenario.engine_state, &encounter);
}

/// Why the last hold on the target ended, by the log
fn ended(scenario: &Scenario, effect: &str) -> Option<CompulsionEnd> {
    let log = scenario.event_filter();
    log.filter()
        .into_iter()
        .find_map(|event| match &event.kind {
            EventKind::CompulsionEnded {
                entity,
                effect: ended,
                reason,
                ..
            } if entity.id() == scenario.entity("target") && *ended == effect.into() => {
                Some(*reason)
            }
            _ => None,
        })
}

/// The caster learns the spell, with slots of its level to cast it
fn learn(scenario: &mut Scenario, spell: &str, level: u8) {
    let caster = scenario.entity("caster");
    systems::spells::add_spell(
        &mut scenario.engine_state,
        caster,
        &SpellId::from(format!("spell.{spell}").as_str()),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species(SpeciesId::from("species.dragonborn")),
            level,
        },
    )
    .unwrap();
}

fn cast(scenario: &mut Scenario, spell: &str, outcome: D20CheckOutcome) {
    force(scenario, outcome);
    scenario
        .probe("caster")
        .act(format!("action.{spell}").as_str())
        .target_entity("target")
        .perform();
}

// -- The effects --

#[rstest]
#[case(SUGGESTION, CompelledKind::Word, OwnSheet::NoAttacks)]
#[case(DOMINATE, CompelledKind::Word, OwnSheet::All)]
#[case(POSSESSION, CompelledKind::Possession, OwnSheet::All)]
#[case(RISEN, CompelledKind::Curse, OwnSheet::All)]
fn each_lasting_hold_says_its_kind_and_who_laid_it(
    #[case] effect: &str,
    #[case] kind: CompelledKind,
    #[case] sheet: OwnSheet,
) {
    assert!(EffectsRegistry::get(&effect.into()).is_some());
    let scenario = held(effect);
    let compelled =
        compelled::compelled(&scenario.engine_state.world, scenario.entity("target")).unwrap();
    assert_eq!(compelled.definition.kind, kind);
    assert_eq!(compelled.definition.own_sheet, Some(sheet));
    assert!(compelled.definition.resisted);
    assert_eq!(compelled.by, Some(scenario.entity("caster")));
}

// -- The save that opens the turn --

#[test]
fn a_held_creatures_turn_opens_with_nothing_but_the_save() {
    for effect in LASTING {
        let mut scenario = held(effect);
        assert_eq!(open_actions(&scenario), [RESIST], "{effect}");
        assert!(!steps(&mut scenario), "{effect}");
        // and the decision to make it is its own player's
        let target = scenario.entity("target");
        assert!(!is_driven(&scenario));
        assert_ne!(
            systems::control::controller(&scenario.engine_state, target),
            Some(GUEST)
        );
    }
}

#[test]
fn a_made_save_ends_the_hold_and_the_whole_turn_is_its_own() {
    for effect in LASTING {
        let mut scenario = held(effect);
        resist(&mut scenario, MADE);
        assert_eq!(ended(&scenario, effect), Some(CompulsionEnd::Resisted));
        scenario
            .probe("target")
            .assert_no_effect(effect)
            .assert_no_effect(CHARMED)
            .assert_no_action(RESIST)
            .assert_action_available("action.fighter.second_wind")
            .assert_resource("resource.action", Operator::Equal(1))
            .assert_resource("resource.bonus_action", Operator::Equal(1));
        assert!(!is_driven(&scenario));
        assert!(steps(&mut scenario), "{effect}");
    }
}

#[test]
fn a_failed_save_leaves_the_turn_to_whoever_holds_it() {
    for effect in LASTING {
        let mut scenario = driven(effect);
        assert_eq!(ended(&scenario, effect), None);
        let target = scenario.entity("target");
        scenario.probe("target").assert_effect(effect);
        assert!(is_driven(&scenario));
        assert_eq!(
            systems::control::controller(&scenario.engine_state, target),
            Some(GUEST)
        );
        assert!(steps(&mut scenario), "{effect}");
        scenario.probe("target").end_turn();
        assert_ne!(
            systems::control::controller(&scenario.engine_state, target),
            Some(GUEST)
        );
    }
}

#[test]
fn it_resists_once_a_turn_and_again_on_the_next() {
    let mut scenario = driven(POSSESSION);
    scenario.probe("target").assert_action_unavailable(RESIST);
    for name in ["target", "friend", "caster"] {
        // Not on another's turn either
        scenario.probe("target").assert_action_unavailable(RESIST);
        scenario.probe(name).end_turn();
    }
    assert_eq!(open_actions(&scenario), [RESIST]);
    resist(&mut scenario, MADE);
    scenario.probe("target").assert_no_effect(POSSESSION);
}

#[test]
fn an_incapacitated_creature_resists_too() {
    let mut scenario = fight();
    lay(&mut scenario, POSSESSION);
    scenario
        .probe("target")
        .apply_effect("effect.condition.incapacitated");
    scenario.probe("caster").end_turn();
    resist(&mut scenario, MADE);
    scenario.probe("target").assert_no_effect(POSSESSION);
}

// -- What the driver may use --

#[test]
fn the_driver_uses_its_weapons_and_spends_nothing_it_would_miss() {
    for effect in [DOMINATE, POSSESSION, RISEN] {
        let mut scenario = driven(effect);
        scenario
            .probe("target")
            .assert_action_available("action.melee_attack")
            .assert_action_available("action.dash")
            .assert_action_available("action.dodge")
            // Limited uses
            .assert_action_unavailable("action.fighter.second_wind")
            .assert_action_unavailable("action.fighter.action_surge");
        let target = scenario.entity("target");
        let carried = systems::actions::available_actions(&scenario.engine_state, target)
            .into_values()
            .flatten()
            .filter(|(context, _)| context.carried_item().is_some())
            .count();
        assert_eq!(carried, 0, "{effect}: something it carries");
    }
}

#[test]
fn a_driven_attack_can_be_followed_by_its_second() {
    let mut scenario = driven(POSSESSION);
    for _ in 0..2 {
        scenario
            .probe("target")
            .act("action.melee_attack")
            .target_entity("friend")
            .perform();
    }
    let attacks = scenario
        .event_filter()
        .actor("target")
        .action_performed("action.melee_attack")
        .filter()
        .len();
    assert_eq!(attacks, 2);
}

#[test]
fn a_driven_creature_spends_no_spell_slot_and_keeps_its_cantrips() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("caster", "hero.fighter")
        .owner(Some(GUEST))
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("target", "hero.wizard")
        .level(3)
        .position([1.5, 0.0, 0.0], true)
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["caster", "target"])
        .build();
    let target = scenario.entity("target");
    let known = systems::actions::all_actions(&scenario.engine_state, target);
    let slots = |contexts: &[(_, nat20_core::components::resource::ResourceAmountMap)]| {
        contexts
            .iter()
            .any(|(_, cost)| cost.keys().any(|spent| spent.id().contains("spell_slot")))
    };
    assert!(known.values().any(|contexts| slots(contexts)));

    lay(&mut scenario, POSSESSION);
    scenario.probe("caster").end_turn();
    resist(&mut scenario, FAILED);
    let open = systems::actions::available_actions(&scenario.engine_state, target);
    assert!(!open.values().any(|contexts| slots(contexts)));
    assert!(
        open.contains_key(&ActionId::from("action.fire_bolt")),
        "{:?}",
        open.keys()
    );
}

#[test]
fn its_gear_is_not_the_drivers_to_handle_and_it_drops_nothing() {
    let mut scenario = driven(DOMINATE);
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

// -- What ends it --

#[test]
fn damage_calls_for_the_save_at_once() {
    for effect in LASTING {
        for (outcome, holds) in [(FAILED, true), (MADE, false)] {
            let mut scenario = fight();
            lay(&mut scenario, effect);
            force(&mut scenario, outcome);
            scenario.probe("target").damage(1, DamageType::Fire);
            assert_eq!(
                scenario.probe("target").has_effect(effect),
                holds,
                "{effect}"
            );
            let resisted = (!holds).then_some(CompulsionEnd::Resisted);
            assert_eq!(ended(&scenario, effect), resisted);
        }
    }
}

#[test]
fn a_blow_that_shakes_it_off_gives_the_rest_of_the_turn_back() {
    let mut scenario = driven(DOMINATE);
    force(&mut scenario, MADE);
    scenario.probe("target").damage(1, DamageType::Fire);
    assert!(!is_driven(&scenario));
    scenario
        .probe("target")
        .assert_no_effect(DOMINATE)
        .assert_action_available("action.fighter.second_wind");
}

#[test]
fn damage_gives_no_new_save_against_a_command() {
    let mut scenario = fight();
    lay(&mut scenario, "effect.spell.command.halt");
    force(&mut scenario, MADE);
    scenario
        .probe("target")
        .damage(1, DamageType::Fire)
        .assert_effect("effect.spell.command.halt");
}

#[test]
fn it_ends_at_0_hit_points() {
    for effect in LASTING {
        let mut scenario = fight();
        lay(&mut scenario, effect);
        let left = scenario.probe("target").hp();
        scenario
            .probe("target")
            .damage(left, DamageType::Fire)
            .assert_hp(Operator::Equal(0))
            .assert_no_effect(effect);
        assert_eq!(ended(&scenario, effect), Some(CompulsionEnd::ZeroHitPoints));
    }
}

#[test]
fn it_ends_with_the_fight() {
    for effect in LASTING.into_iter().chain([CURSE]) {
        let mut scenario = fight();
        lay(&mut scenario, effect);
        end_fight(&mut scenario);
        scenario
            .probe("target")
            .assert_no_effect(effect)
            .assert_no_effect(CHARMED);
        let over = (effect != CURSE).then_some(CompulsionEnd::FightOver);
        assert_eq!(ended(&scenario, effect), over);
    }
}

#[test]
fn a_possession_ends_with_the_possessor_and_a_curse_outlives_the_one_that_bit() {
    for (effect, ends) in [(POSSESSION, true), (RISEN, false)] {
        for despawned in [false, true] {
            let mut scenario = fight();
            // The fight goes on without the one that holds the target
            scenario
                .spawn_monster("goblin", "monster.goblin_warrior")
                .position([20.0, 0.0, 0.0], true)
                .spawn();
            lay(&mut scenario, effect);
            if despawned {
                scenario.despawn("caster");
            } else {
                let caster = scenario.entity("caster");
                systems::health::die(&mut scenario.engine_state, caster, None);
                scenario.update(0.0);
            }
            assert_eq!(
                scenario.probe("target").has_effect(effect),
                !ends,
                "{effect}, despawned: {despawned}"
            );
            let gone = ends.then_some(CompulsionEnd::SourceGone);
            assert_eq!(ended(&scenario, effect), gone);
        }
    }
}

#[test]
fn whoever_knows_that_it_is_over_lets_go() {
    let mut scenario = driven(SUGGESTION);
    let target = scenario.entity("target");
    compelled::release(&mut scenario.engine_state, target, CompulsionEnd::Completed);
    assert!(!is_driven(&scenario));
    scenario
        .probe("target")
        .assert_no_effect(SUGGESTION)
        .assert_no_effect(CHARMED);
    assert_eq!(ended(&scenario, SUGGESTION), Some(CompulsionEnd::Completed));
}

// -- Suggestion --

#[test]
fn suggestion_holds_after_a_failed_wisdom_save_while_the_caster_concentrates() {
    let mut scenario = fight();
    learn(&mut scenario, "suggestion", 2);
    cast(&mut scenario, "suggestion", MADE);
    scenario.probe("target").assert_no_effect(SUGGESTION);

    let mut scenario = fight();
    learn(&mut scenario, "suggestion", 2);
    cast(&mut scenario, "suggestion", FAILED);
    scenario
        .probe("target")
        .assert_effect(SUGGESTION)
        .assert_effect(CHARMED);
    scenario.probe("caster").assert_concentration(SUGGESTION);
    let caster = scenario.entity("caster");
    systems::spells::break_concentration(&mut scenario.engine_state, caster);
    scenario
        .probe("target")
        .assert_no_effect(SUGGESTION)
        .assert_no_effect(CHARMED);
    assert_eq!(ended(&scenario, SUGGESTION), Some(CompulsionEnd::RanOut));
}

#[test]
fn a_suggested_course_holds_no_attack_and_no_harm() {
    let mut scenario = driven(SUGGESTION);
    let target = scenario.entity("target");
    for (action, contexts) in systems::actions::available_actions(&scenario.engine_state, target) {
        let definition = systems::actions::get_action(&action).unwrap();
        for (context, _) in contexts {
            assert!(
                !systems::charmed::harms(definition, None, &context),
                "{action}"
            );
        }
    }
    scenario
        .probe("target")
        .assert_action_available("action.dash");
}

#[test]
fn suggestion_ends_when_the_casters_side_hurts_the_target() {
    for (attacker, ends) in [("caster", true), ("friend", false)] {
        let mut scenario = fight();
        lay(&mut scenario, SUGGESTION);
        if attacker == "friend" {
            for name in ["caster", "target"] {
                scenario.probe(name).end_turn();
            }
        }
        scenario
            .probe(attacker)
            .d20_force_outcome(MELEE_ATTACK, D20CheckOutcome::Success);
        let before = scenario.probe("target").hp();
        scenario
            .probe(attacker)
            .act("action.melee_attack")
            .target_entity("target")
            .perform();
        assert!(scenario.probe("target").hp() < before);
        assert_eq!(scenario.probe("target").has_effect(SUGGESTION), !ends);
        let hurt = ends.then_some(CompulsionEnd::HurtBySource);
        assert_eq!(ended(&scenario, SUGGESTION), hurt);
    }
}

#[test]
fn a_course_of_no_more_than_25_words_is_kept_with_the_suggestion() {
    let mut scenario = held(SUGGESTION);
    let target = scenario.entity("target");
    let world = &mut scenario.engine_state.world;
    assert_eq!(
        compelled::set_words(world, target, &"go ".repeat(26)),
        Err(WordsError::TooManyWords(26))
    );
    assert_eq!(compelled::compelled(world, target).unwrap().words, None);
    let course = "Stop fighting, leave this library peacefully, and don't return.";
    compelled::set_words(world, target, course).unwrap();
    assert_eq!(
        compelled::compelled(world, target)
            .unwrap()
            .words
            .as_deref(),
        Some(course)
    );

    // Nothing was said to a possessed body, nor to one that nothing holds
    let mut scenario = held(POSSESSION);
    let (target, friend) = (scenario.entity("target"), scenario.entity("friend"));
    for entity in [target, friend] {
        assert_eq!(
            compelled::set_words(&mut scenario.engine_state.world, entity, course),
            Err(WordsError::NotTold)
        );
    }
}

// -- Dominate Person --

#[test]
fn dominate_person_is_saved_against_with_advantage_by_one_the_caster_is_fighting() {
    let mut scenario = fight();
    learn(&mut scenario, "dominate_person", 5);
    cast(&mut scenario, "dominate_person", FAILED);
    scenario
        .probe("target")
        .assert_effect(DOMINATE)
        .assert_effect(CHARMED);
    scenario.probe("caster").assert_concentration(DOMINATE);
    scenario
        .event_filter()
        .actor("target")
        .d20_advantage(
            save(Ability::Wisdom),
            ModifierSource::Action("action.dominate_person".into()),
            nat20_core::components::d20::AdvantageType::Advantage,
        )
        .assert_event_count(1);
}

#[test]
fn dominate_person_is_for_humanoids_and_suggestion_for_any_creature() {
    let mut scenario = fight();
    scenario
        .spawn_monster("wolf", "monster.wolf")
        .position([0.0, 0.0, 3.0], true)
        .spawn();
    learn(&mut scenario, "dominate_person", 5);
    learn(&mut scenario, "suggestion", 2);
    let (wolf, target) = (scenario.target("wolf"), scenario.target("target"));
    let caster = scenario.probe("caster");
    assert!(
        caster
            .usable_on("action.dominate_person", wolf.clone())
            .is_err()
    );
    assert!(caster.usable_on("action.dominate_person", target).is_ok());
    assert!(caster.usable_on("action.suggestion", wolf).is_ok());
}

// -- The curse --

#[test]
fn a_cursed_creature_that_would_fall_in_a_fight_stands_at_10_on_its_own_sheet() {
    let mut scenario = fight();
    lay(&mut scenario, CURSE);
    // The curse alone holds no one
    let (caster, target) = (scenario.entity("caster"), scenario.entity("target"));
    assert!(compelled::compelled(&scenario.engine_state.world, target).is_none());
    let armor_class = scenario.probe("target").armor_class();

    // The blow that raises it calls for no save against what it raised
    force(&mut scenario, MADE);
    scenario
        .probe("target")
        .kill()
        .assert_hp(Operator::Equal(10))
        .assert_effect(RISEN)
        .assert_no_effect("effect.condition.unconscious")
        .assert_no_effect("effect.condition.prone");
    let risen = compelled::compelled(&scenario.engine_state.world, target).unwrap();
    assert_eq!(risen.definition.kind, CompelledKind::Curse);
    assert_eq!(risen.by, Some(caster));
    assert_eq!(scenario.probe("target").armor_class(), armor_class);

    // It resists with the save the bite was laid with
    scenario.probe("caster").end_turn();
    resist(&mut scenario, MADE);
    scenario
        .probe("target")
        .assert_no_effect(RISEN)
        .assert_hp(Operator::Equal(10))
        .assert_action_available("action.melee_attack");
}

#[test]
fn the_curse_stands_it_up_once_a_fight() {
    let mut scenario = fight();
    lay(&mut scenario, CURSE);
    scenario
        .probe("target")
        .kill()
        .assert_hp(Operator::Equal(10));
    // Bitten again after it stood up, it still falls
    lay(&mut scenario, CURSE);
    scenario
        .probe("target")
        .damage(10, DamageType::Fire)
        .assert_hp(Operator::Equal(0))
        .assert_no_effect(RISEN)
        .assert_effect("effect.condition.unconscious");
}

#[test]
fn out_of_a_fight_a_cursed_creature_falls() {
    let mut scenario = fight();
    end_fight(&mut scenario);
    lay(&mut scenario, CURSE);
    let left = scenario.probe("target").hp();
    scenario
        .probe("target")
        .damage(left, DamageType::Fire)
        .assert_hp(Operator::Equal(0))
        .assert_no_effect(RISEN);
}

// -- A driver without a player --

/// Someone the AI plays holds a hero: the AI resists for no one, and the driven turn it plays
/// takes the holder's foes for its own
#[test]
fn an_ai_that_drives_it_takes_its_friends_for_foes() {
    let mut scenario = fight();
    lay(&mut scenario, POSSESSION);
    let caster = scenario.entity("caster");
    systems::control::set_owner(&mut scenario.engine_state.world, caster, None).unwrap();
    systems::combat::end_turn(&mut scenario.engine_state, caster).unwrap();
    for _ in 0..40 {
        scenario.update(0.05);
    }
    assert_eq!(open_actions(&scenario), [RESIST]);

    let entity = scenario.entity("target");
    for _ in 0..20 {
        if !is_driven(&scenario) && open_actions(&scenario) == [RESIST] {
            force(&mut scenario, FAILED);
            let decision = compelled::decide(&scenario.engine_state, entity).unwrap();
            scenario.engine_state.submit_activity(decision).unwrap();
        }
        for _ in 0..200 {
            scenario.update(0.05);
        }
        for name in ["friend", "caster"] {
            let entity = scenario.entity(name);
            let _ = systems::combat::end_turn(&mut scenario.engine_state, entity);
            scenario.update(0.0);
        }
    }
    let hit_by_target = scenario
        .event_filter()
        .actor("target")
        .action_requested("action.melee_attack")
        .filter()
        .len();
    assert!(hit_by_target > 0);
}

/// A creature the AI plays, held by a player's hero: it makes its save by itself, and the driven
/// turn is the player's
#[test]
fn a_creature_with_no_player_resists_by_itself() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("caster", "hero.fighter")
        .owner(Some(GUEST))
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("target", "monster.goblin_warrior")
        .position([1.5, 0.0, 0.0], true)
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["caster", "target"])
        .build();
    lay(&mut scenario, DOMINATE);
    scenario.probe("caster").end_turn();
    for _ in 0..40 {
        scenario.update(0.05);
    }
    let resisted = scenario
        .event_filter()
        .actor("target")
        .action_performed(RESIST)
        .filter()
        .len();
    assert_eq!(resisted, 1);
    assert!(is_driven(&scenario));
    scenario
        .probe("target")
        .assert_action_available("action.melee_attack");
}
