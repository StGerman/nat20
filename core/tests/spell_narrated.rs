//! A narrated spell: the engine records the cast and resolves any condition, but
//! the effect is told, not modelled (Prestidigitation's sparks, a warmed cup).

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::{
            ActionConditionResolution, ActionPayload, ActionPayloadComponent, ActionPayloadError,
            ActionResult, ActionResultComponent, NarratedResult, PayloadDelivery,
        },
        d20::{D20CheckKind, D20CheckOutcome},
        health::life_state::LifeStateChange,
        id::{ResourceId, SpeciesId, SpellId},
        saving_throw::SavingThrowKind,
        spells::spellbook::{GrantedSpellSource, SpellSource},
    },
    engine::event::EventKind,
    registry::registry::SpellsRegistry,
    systems,
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;

const PRESTIDIGITATION: &str = "nat20_core::spell.prestidigitation";
const COMMAND: &str = "nat20_core::spell.command";
const PRONE: &str = "nat20_core::effect.condition.prone";

fn id<T: std::str::FromStr>(id: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    id.parse().unwrap()
}

fn grant(scenario: &mut Scenario, handle: &str, spell: &str, level: u8) {
    let entity = scenario.entity(handle);
    systems::spells::add_spell(
        &mut scenario.engine_state,
        entity,
        &id(spell),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species(id::<SpeciesId>("nat20_core::species.dragonborn")),
            level,
        },
    )
    .unwrap();
}

fn narrated_results(scenario: &Scenario, actor: &str, action: &str) -> Vec<ActionResult> {
    scenario
        .event_filter()
        .actor(actor)
        .action_performed(action)
        .filter()
        .into_iter()
        .map(|event| match &event.kind {
            EventKind::ActionResult { result, .. } => result.clone(),
            _ => unreachable!(),
        })
        .collect()
}

#[test]
fn a_narrated_spell_loads_from_the_registry() {
    let spell = SpellsRegistry::get(&id::<SpellId>(PRESTIDIGITATION)).unwrap();
    assert!(spell.is_cantrip());
}

#[test]
fn a_narrated_spell_is_cast_and_recorded_with_no_payload() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(1)
        .spawn();
    grant(&mut scenario, "wizard", PRESTIDIGITATION, 0);

    let action = id::<ResourceId>("nat20_core::resource.action");
    let actions_before = scenario.probe("wizard").resource(action.clone());

    scenario
        .probe("wizard")
        .assert_action_available("action.prestidigitation")
        .act("action.prestidigitation")
        .target_entity("wizard")
        .perform();

    scenario
        .event_filter()
        .actor("wizard")
        .action_requested("action.prestidigitation")
        .assert_event();
    let results = narrated_results(&scenario, "wizard", "action.prestidigitation");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].target.id(), scenario.entity("wizard"));
    assert_eq!(
        results[0].components,
        vec![ActionResultComponent::Narrated(NarratedResult {
            resolution: ActionConditionResolution::Unconditional,
        })]
    );
    assert!(results[0].resolution().is_success());

    scenario
        .probe("wizard")
        .assert_resource(action, Operator::Equal(actions_before - 1));
}

#[test]
fn prestidigitation_reaches_another_creature_within_10_feet_only() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(1)
        .spawn();
    scenario
        .spawn_monster("near", "monster.goblin_warrior")
        .position([2.0, 0.0, 0.0], false)
        .spawn();
    scenario
        // Far enough that the builder can't walk the wizard into range either
        .spawn_monster("far", "monster.goblin_warrior")
        .position([100.0, 0.0, 0.0], false)
        .spawn();
    grant(&mut scenario, "wizard", PRESTIDIGITATION, 0);

    scenario
        .probe("wizard")
        .act("action.prestidigitation")
        .target_entity("far")
        .assert_perform_fails();

    scenario
        .probe("wizard")
        .act("action.prestidigitation")
        .target_entity("near")
        .perform();
    let results = narrated_results(&scenario, "wizard", "action.prestidigitation");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].target.id(), scenario.entity("near"));
}

/// Command's Wisdom save is rolled and recorded on the narrated result: a made
/// save reads as a failure of the spell, a failed one as a success
#[rstest]
#[case(D20CheckOutcome::CriticalFailure, true)]
#[case(D20CheckOutcome::CriticalSuccess, false)]
fn a_narrated_phase_records_its_saving_throw(#[case] save: D20CheckOutcome, #[case] obeys: bool) {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(1)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .spawn();
    grant(&mut scenario, "wizard", COMMAND, 1);

    scenario.probe("goblin").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom)),
        save,
    );
    scenario
        .probe("wizard")
        .act("action.command")
        .variant("variant.command.halt")
        .target_entity("goblin")
        .perform();

    let results = narrated_results(&scenario, "wizard", "action.command");
    assert_eq!(results.len(), 1);
    let [ActionResultComponent::Narrated(narrated)] = results[0].components.as_slice() else {
        panic!("Expected one narrated result: {:?}", results[0].components);
    };
    assert!(matches!(
        narrated.resolution,
        ActionConditionResolution::Conditional { .. }
    ));
    assert_eq!(results[0].resolution().is_success(), obeys);
    scenario.probe("goblin").assert_no_effect(PRONE);
}

#[rstest]
#[case(D20CheckOutcome::CriticalFailure, true)]
#[case(D20CheckOutcome::CriticalSuccess, false)]
fn command_grovel_knocks_prone_on_a_failed_save(
    #[case] save: D20CheckOutcome,
    #[case] prone: bool,
) {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(1)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .spawn();
    grant(&mut scenario, "wizard", COMMAND, 1);

    scenario.probe("goblin").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom)),
        save,
    );
    scenario
        .probe("wizard")
        .act("action.command")
        .variant("variant.command.grovel")
        .target_entity("goblin")
        .perform();

    assert_eq!(scenario.probe("goblin").has_effect(PRONE), prone);
}

#[test]
fn an_empty_payload_needs_the_narrated_mark_and_a_narrated_one_has_no_components() {
    assert_eq!(
        ActionPayload::new(Vec::new(), PayloadDelivery::Immediate).err(),
        Some(ActionPayloadError::EmptyPayload)
    );
    assert!(ActionPayload::narrated(Vec::new(), PayloadDelivery::Immediate).is_ok());
    assert_eq!(
        ActionPayload::narrated(
            vec![ActionPayloadComponent::LifeState(LifeStateChange::Stable)],
            PayloadDelivery::Immediate
        )
        .err(),
        Some(ActionPayloadError::NarratedWithComponents)
    );
}
