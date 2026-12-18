//! The Charmed condition (ENG-60), laid by the SRD 5.2.1 Pirate's Enthralling
//! Panache. One test per clause of the bestiary design's §5 rows C1, Fr3 and T4;
//! C2 (the charmer's Advantage on social checks) waits for Charm Person.
//!
//! SRD 5.2.1, Conditions > Charmed: "Can't Harm the Charmer. You can't attack
//! the charmer or target the charmer with damaging abilities or magical
//! effects." Pirate, Enthralling Panache: "Wisdom Saving Throw: DC 12, one
//! creature the pirate can see within 30 feet. Failure: The target has the
//! Charmed condition until the start of the pirate's next turn."

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        actions::{
            action::{ActionConditionResolution, ActionContext},
            targeting::{EntityFilter, TargetInstance, TargetingError},
        },
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome},
        effects::effect::{
            EffectEndCondition, EffectEndVerb, EffectEntiyReference, EffectEventFilter,
            EffectInstanceTemplate, EffectLifetimeTemplate,
        },
        id::{ActionId, EntityIdentifier},
        items::equipment::slots::EquipmentSlot,
        modifier::{ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    systems::{self, actions::ActionUsabilityError},
    test_utils::scenario::Scenario,
};

const CHARMED: &str = "effect.condition.charmed";
const PANACHE: &str = "action.monster.pirate_enthralling_panache";
const MELEE: &str = "action.melee_attack";
const MOCKERY: &str = "action.monster.satyr_mockery";
const ROAR: &str = "action.monster.lion_roar";

fn wisdom_save() -> D20CheckKind {
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom))
}

/// A Fighter at the origin, a Pirate 1 m east of it (within the Fighter's
/// reach) and a goblin 1 m west of it.
fn pirate_scenario() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("pirate", "monster.pirate")
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([-1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

fn panache(scenario: &mut Scenario, target: &str, save: D20CheckOutcome) {
    scenario
        .probe(target)
        .d20_force_outcome(wisdom_save(), save);
    scenario
        .probe("pirate")
        .act(PANACHE)
        .target_entity(target)
        .perform();
}

/// The Fighter, charmed by the pirate's Enthralling Panache.
fn charmed_by_the_pirate() -> Scenario {
    let mut scenario = pirate_scenario();
    panache(&mut scenario, "fighter", D20CheckOutcome::Failure);
    scenario.probe("fighter").assert_effect(CHARMED);
    scenario
}

/// Spawns `block` at `position` and has the pirate charm it.
fn charm_a(scenario: &mut Scenario, handle: &str, block: &str, position: [f32; 3]) {
    scenario
        .spawn_monster(handle, block)
        .position(position, false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    panache(scenario, handle, D20CheckOutcome::Failure);
    scenario.probe(handle).assert_effect(CHARMED);
}

/// Whether `actor` may use `action` on `target` (a weapon attack with the main
/// hand), as core checks it before anything is spent.
fn usable_on(
    scenario: &Scenario,
    actor: &str,
    action: &str,
    target: &str,
) -> Result<(), ActionUsabilityError> {
    let engine_state = &scenario.engine_state;
    let actor = scenario.entity(actor);
    let action_id = ActionId::from(action);
    let (context, cost) = systems::actions::all_actions(engine_state, actor)[&action_id]
        .iter()
        .find(|(context, _)| {
            action != MELEE || context == &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
        })
        .cloned()
        .unwrap();
    let target = TargetInstance::entity(EntityIdentifier::from_world(
        &engine_state.world,
        scenario.entity(target),
    ));
    systems::actions::action_usable_on_targets(
        engine_state,
        actor,
        &action_id,
        None,
        &context,
        &cost,
        &[target],
        &[],
    )
}

/// Core's invalid target refusal, the charmer filter violated.
#[track_caller]
fn assert_refused_as_charmer(result: Result<(), ActionUsabilityError>) {
    match result {
        Err(ActionUsabilityError::TargetingError(TargetingError::InvalidTarget {
            violated_filters,
            ..
        })) => assert_eq!(violated_filters, vec![EntityFilter::NotCharmer.into()]),
        other => panic!("expected the charmer refused as a target, got {other:?}"),
    }
}

#[test]
fn the_panache_charms_on_a_failed_dc_12_wisdom_save() {
    let scenario = charmed_by_the_pirate();
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(wisdom_save(), 12)
        .assert_event();

    let mut scenario = pirate_scenario();
    panache(&mut scenario, "fighter", D20CheckOutcome::Success);
    scenario.probe("fighter").assert_no_effect(CHARMED);
}

#[test]
fn c1_an_attack_on_the_charmer_is_refused_and_spends_nothing() {
    let mut scenario = pirate_scenario();
    assert_eq!(usable_on(&scenario, "fighter", MELEE, "pirate"), Ok(()));

    panache(&mut scenario, "fighter", D20CheckOutcome::Failure);
    assert_refused_as_charmer(usable_on(&scenario, "fighter", MELEE, "pirate"));

    let actions = scenario.probe("fighter").resource("resource.action");
    scenario
        .probe("fighter")
        .act(MELEE)
        .context_filter(|context, _| {
            context == &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
        })
        .target_entity("pirate")
        .assert_perform_fails();
    for _ in 0..10 {
        scenario.update(0.5);
    }
    assert_eq!(
        scenario.probe("fighter").resource("resource.action"),
        actions
    );
    scenario
        .event_filter()
        .actor("fighter")
        .action_performed(MELEE)
        .assert_event_count(0);
}

#[test]
fn c1_a_damaging_save_action_on_the_charmer_is_refused() {
    // The satyr's Mockery: a Wisdom save, Psychic damage on a failure, no
    // attack roll
    let mut scenario = pirate_scenario();
    charm_a(&mut scenario, "satyr", "monster.satyr", [0.0, 0.0, 3.0]);
    assert_refused_as_charmer(usable_on(&scenario, "satyr", MOCKERY, "pirate"));
}

#[test]
fn c1_others_may_still_be_attacked_and_harmed() {
    let scenario = charmed_by_the_pirate();
    assert_eq!(usable_on(&scenario, "fighter", MELEE, "goblin"), Ok(()));

    let mut scenario = pirate_scenario();
    charm_a(&mut scenario, "satyr", "monster.satyr", [0.0, 0.0, 3.0]);
    assert_eq!(usable_on(&scenario, "satyr", MOCKERY, "fighter"), Ok(()));
}

#[test]
fn c1_an_action_that_neither_attacks_nor_deals_damage_is_not_refused() {
    // The lion's Roar lays Frightened and deals no damage, and is not magic
    let mut scenario = pirate_scenario();
    charm_a(&mut scenario, "lion", "monster.lion", [0.0, 0.0, 3.0]);
    assert_eq!(usable_on(&scenario, "lion", ROAR, "pirate"), Ok(()));
}

#[test]
fn c1_the_refusal_ends_with_the_condition() {
    let mut scenario = charmed_by_the_pirate();
    let fighter = scenario.entity("fighter");
    systems::effects::remove_effects_by_id(&mut scenario.engine_state, fighter, &CHARMED.into());
    assert_eq!(usable_on(&scenario, "fighter", MELEE, "pirate"), Ok(()));
}

#[test]
fn fr3_the_panache_s_charm_ends_at_the_start_of_the_pirate_s_next_turn() {
    let mut scenario = pirate_scenario();
    scenario
        .encounter()
        .initiative_order(vec!["pirate", "fighter", "goblin"])
        .build();
    let pirate = scenario.entity("pirate");
    let current = |scenario: &Scenario| {
        let encounter = scenario.engine_state.encounter_for_entity(pirate).unwrap();
        encounter.current_entity()
    };
    let end_current_turn = |scenario: &mut Scenario| {
        let entity = current(scenario);
        systems::combat::end_turn(&mut scenario.engine_state, entity);
        scenario.update(0.0);
    };
    while current(&scenario) != pirate {
        end_current_turn(&mut scenario);
    }

    panache(&mut scenario, "fighter", D20CheckOutcome::Failure);
    scenario.probe("fighter").assert_effect(CHARMED);
    // Not at the end of the pirate's turn, nor at the others'
    end_current_turn(&mut scenario);
    while current(&scenario) != pirate {
        scenario.probe("fighter").assert_effect(CHARMED);
        end_current_turn(&mut scenario);
    }
    // At the start of the pirate's next turn
    scenario.probe("fighter").assert_no_effect(CHARMED);
}

#[test]
fn fr3_a_repeated_save_the_block_states_ends_it() {
    // No SRD block in core yet repeats a save against Charmed; one that does
    // states it as Hold Person does, an end condition on the effect it lays
    let mut scenario = pirate_scenario();
    let (pirate, fighter) = (scenario.entity("pirate"), scenario.entity("fighter"));
    let dc = D20CheckDC::SavingThrow {
        saving_throw: SavingThrowKind::Ability(Ability::Wisdom),
        dc: ModifierMap::from(ModifierSource::Custom("Test DC".into()), 12).evaluate(),
    };
    scenario
        .probe("fighter")
        .d20_force_outcome(wisdom_save(), D20CheckOutcome::Failure);
    let result = systems::d20::check_no_event(&scenario.engine_state, fighter, &dc, None);
    let template = EffectInstanceTemplate {
        effect_id: CHARMED.into(),
        lifetime: EffectLifetimeTemplate::Permanent,
        end_condition: Some(EffectEndCondition {
            event_filter: EffectEventFilter::TurnBoundary {
                entity: EffectEntiyReference::Target,
                boundary: nat20_core::components::time::TurnBoundary::End,
            },
            on_trigger: EffectEndVerb::RepeatApplyCondition,
        }),
        grapple: None,
    };
    systems::effects::add_effect_template(
        &mut scenario.engine_state,
        pirate,
        fighter,
        ModifierSource::Custom("Charming song".to_string()),
        &template,
        None,
        ActionConditionResolution::Conditional { dc, result },
    );
    scenario.probe("fighter").assert_effect(CHARMED);

    // A failed repeat at the end of its turn keeps it
    scenario.probe("fighter").end_turn();
    scenario.probe("fighter").assert_effect(CHARMED);

    // A success ends it
    scenario
        .probe("fighter")
        .d20_force_outcome(wisdom_save(), D20CheckOutcome::Success);
    scenario.probe("fighter").end_turn();
    scenario.probe("fighter").assert_no_effect(CHARMED);
}

#[test]
fn fr3_the_condition_ends_when_the_charmer_dies() {
    let mut scenario = charmed_by_the_pirate();
    scenario.probe("pirate").kill();
    scenario.probe("fighter").assert_no_effect(CHARMED);
}

#[test]
fn fr3_the_condition_ends_when_the_charmer_is_gone() {
    let mut scenario = charmed_by_the_pirate();
    scenario.despawn("pirate");
    scenario.probe("fighter").assert_no_effect(CHARMED);
}

#[test]
fn t4_the_condition_records_who_laid_it() {
    let scenario = charmed_by_the_pirate();
    assert_eq!(
        systems::charmed::charmers(&scenario.engine_state.world, scenario.entity("fighter")),
        vec![scenario.entity("pirate")]
    );
}

#[test]
fn a_creature_immune_to_charmed_is_not_charmed() {
    for block in [
        "monster.animated_armor",
        "monster.lemure",
        "monster.ettin",
        "monster.ghoul",
    ] {
        let mut scenario = pirate_scenario();
        scenario
            .spawn_monster("immune", block)
            .position([0.0, 0.0, 2.0], false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
        panache(&mut scenario, "immune", D20CheckOutcome::Failure);
        scenario.probe("immune").assert_no_effect(CHARMED);
    }
}

#[test]
fn a_charmed_caster_can_t_target_the_charmer_with_a_magical_effect_that_deals_no_damage() {
    // Codex review finding 33: "You can't [...] target the charmer with
    // damaging abilities or magical effects". Hold Person deals no damage
    let mut scenario = pirate_scenario();
    scenario
        .spawn_hero("warlock", "hero.warlock")
        .level(5)
        .position([0.0, 0.0, 1.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    panache(&mut scenario, "warlock", D20CheckOutcome::Failure);
    scenario.probe("warlock").assert_effect(CHARMED);
    assert_refused_as_charmer(usable_on(
        &scenario,
        "warlock",
        "action.hold_person",
        "pirate",
    ));
    // Another Humanoid is fair game
    assert!(usable_on(&scenario, "warlock", "action.hold_person", "fighter").is_ok());
}

#[test]
fn fr3_the_condition_ends_when_the_charmer_leaves_the_fight_off_its_turn() {
    // Copilot on core #164: as the Lion's Roar, Enthralling Panache timed on
    // the pirate's turns ends when the pirate is despawned on another's turn
    let mut scenario = pirate_scenario();
    scenario
        .encounter()
        .initiative_order(vec!["pirate", "fighter", "goblin"])
        .build();
    let pirate = scenario.entity("pirate");
    let current = |scenario: &Scenario| {
        let encounter = scenario.engine_state.encounter_for_entity(pirate).unwrap();
        encounter.current_entity()
    };
    while current(&scenario) != pirate {
        let entity = current(&scenario);
        systems::combat::end_turn(&mut scenario.engine_state, entity);
        scenario.update(0.0);
    }
    panache(&mut scenario, "fighter", D20CheckOutcome::Failure);
    let fighter = scenario.entity("fighter");
    while current(&scenario) != fighter {
        let entity = current(&scenario);
        systems::combat::end_turn(&mut scenario.engine_state, entity);
        scenario.update(0.0);
    }
    scenario.probe("fighter").assert_effect(CHARMED);
    scenario.despawn("pirate");
    scenario.probe("fighter").assert_no_effect(CHARMED);
}
