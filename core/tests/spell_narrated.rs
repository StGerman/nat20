//! A narrated spell: the engine records the cast and resolves any condition, but
//! the effect is told, not modelled (Prestidigitation's sparks, a warmed cup).

use nat20_core::{
    components::{
        actions::action::{ActionPayload, ActionPayloadError, PayloadDelivery},
        id::{ResourceId, SpeciesId, SpellId},
        spells::spellbook::{GrantedSpellSource, SpellSource},
    },
    engine::event::EventKind,
    registry::registry::SpellsRegistry,
    systems,
    test_utils::scenario::{Operator, Scenario},
};

const PRESTIDIGITATION: &str = "nat20_core::spell.prestidigitation";

fn id<T: std::str::FromStr>(id: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    id.parse().unwrap()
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

    let wizard = scenario.entity("wizard");
    systems::spells::add_spell(
        &mut scenario.engine_state,
        wizard,
        &id(PRESTIDIGITATION),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species(id::<SpeciesId>("nat20_core::species.dragonborn")),
            level: 0,
        },
    )
    .unwrap();

    let action = id::<ResourceId>("nat20_core::resource.action");
    let actions_before = scenario.probe("wizard").resource(action.clone());

    scenario
        .probe("wizard")
        .assert_action_available("action.prestidigitation")
        .act("action.prestidigitation")
        .perform();

    scenario
        .event_filter()
        .actor("wizard")
        .action_requested("action.prestidigitation")
        .assert_event();
    scenario
        .event_filter()
        .actor("wizard")
        .action_performed("action.prestidigitation")
        .assert_event_count(1);

    let results = scenario
        .event_filter()
        .actor("wizard")
        .action_performed("action.prestidigitation")
        .filter()
        .into_iter()
        .map(|event| match &event.kind {
            EventKind::ActionResult { result, .. } => result.clone(),
            _ => unreachable!(),
        })
        .collect::<Vec<_>>();
    assert_eq!(results[0].target.id(), wizard);
    assert!(results[0].is_empty(), "{:?}", results[0].components);

    scenario
        .probe("wizard")
        .assert_resource(action, Operator::Equal(actions_before - 1));
}

#[test]
fn an_empty_payload_needs_the_narrated_mark() {
    assert_eq!(
        ActionPayload::new(Vec::new(), PayloadDelivery::Immediate).err(),
        Some(ActionPayloadError::EmptyPayload)
    );
    assert!(ActionPayload::narrated(Vec::new(), PayloadDelivery::Immediate).is_ok());
}
