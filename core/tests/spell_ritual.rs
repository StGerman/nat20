//! A spell with the Ritual tag that its caster has ready is also offered as a
//! Ritual: out of a fight, at its own level, spending no spell slot (New trades
//! rule N3). A Wizard's Ritual Adept, casting from the book without preparing,
//! comes with the Wizard's own features.

use nat20_core::{
    components::{
        actions::action::ActionContext,
        class::ClassAndSubclass,
        id::{ActionId, ClassId, ResourceId, SpeciesId, SpellId},
        resource::ResourceAmountMap,
        spells::spellbook::{GrantedSpellSource, SpellSource},
    },
    systems,
    test_utils::scenario::{Operator, Scenario},
};

const DETECT_MAGIC: &str = "nat20_core::spell.detect_magic";
const SLOT: &str = "resource.spell_slot";

fn spell(id: &str) -> SpellId {
    id.parse().unwrap()
}

fn action_of(spell_id: &str) -> ActionId {
    nat20_core::registry::registry::SpellsRegistry::get(&spell(spell_id))
        .unwrap()
        .action()
        .id()
        .clone()
}

fn wizard_class() -> ClassAndSubclass {
    ClassAndSubclass {
        class: ClassId::new("nat20_core", "class.wizard"),
        subclass: None,
    }
}

/// A level 1 Wizard who has Detect Magic ready in place of Magic Missile
fn wizard() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(1)
        .position([0.0, 0.0, 0.0], false)
        .spawn();
    let entity = scenario.entity("wizard");
    // Out of the book, then out of the ready spells: each call takes it from one
    for _ in 0..2 {
        systems::spells::remove_spell(
            &mut scenario.engine_state,
            entity,
            &spell("nat20_core::spell.magic_missile"),
            &SpellSource::Class(wizard_class()),
        )
        .unwrap();
    }
    systems::spells::add_spell(
        &mut scenario.engine_state,
        entity,
        &spell(DETECT_MAGIC),
        &SpellSource::Class(wizard_class()),
    )
    .unwrap();
    scenario
}

fn contexts(
    scenario: &Scenario,
    handle: &str,
    spell_id: &str,
) -> Vec<(ActionContext, ResourceAmountMap)> {
    systems::actions::all_actions(&scenario.engine_state, scenario.entity(handle))
        .get(&action_of(spell_id))
        .cloned()
        .unwrap_or_default()
}

fn rituals(
    scenario: &Scenario,
    handle: &str,
    spell_id: &str,
) -> Vec<(ActionContext, ResourceAmountMap)> {
    contexts(scenario, handle, spell_id)
        .into_iter()
        .filter(|(context, _)| context.spell.as_ref().is_some_and(|spell| spell.ritual))
        .collect()
}

#[test]
fn a_ready_ritual_spell_is_offered_as_a_ritual_at_its_own_level_with_no_slot() {
    let scenario = wizard();
    let offered = rituals(&scenario, "wizard", DETECT_MAGIC);
    assert_eq!(offered.len(), 1, "{offered:#?}");
    let (context, cost) = &offered[0];
    assert_eq!(context.spell.as_ref().unwrap().level, 1);
    let slot: ResourceId = "nat20_core::resource.spell_slot".parse().unwrap();
    assert!(cost.get(&slot).is_none(), "{cost:?}");
    // The slot casts are still offered beside it
    assert!(contexts(&scenario, "wizard", DETECT_MAGIC).len() > 1);
}

#[test]
fn a_ritual_spends_no_slot() {
    let mut scenario = wizard();
    let action = action_of(DETECT_MAGIC);
    scenario
        .probe("wizard")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2));
    scenario
        .probe("wizard")
        .act(action.clone())
        .context_filter(|context, _| context.spell.as_ref().is_some_and(|spell| spell.ritual))
        .perform();
    scenario
        .probe("wizard")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2));
}

#[test]
fn a_ritual_is_cast_with_every_slot_spent() {
    let mut scenario = wizard();
    for _ in 0..2 {
        scenario
            .probe("wizard")
            .act(action_of(DETECT_MAGIC))
            .context_filter(|context, _| context.spell.as_ref().is_some_and(|spell| !spell.ritual))
            .perform();
        scenario.probe("wizard").end_turn();
    }
    scenario
        .probe("wizard")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(0));
    assert_eq!(rituals(&scenario, "wizard", DETECT_MAGIC).len(), 1);
    scenario
        .probe("wizard")
        .act(action_of(DETECT_MAGIC))
        .context_filter(|context, _| context.spell.as_ref().is_some_and(|spell| spell.ritual))
        .perform();
}

#[test]
fn no_ritual_is_offered_in_a_fight() {
    let mut scenario = wizard();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([5.0, 0.0, 0.0], false)
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["wizard", "goblin"])
        .build();
    assert!(rituals(&scenario, "wizard", DETECT_MAGIC).is_empty());
    assert!(!contexts(&scenario, "wizard", DETECT_MAGIC).is_empty());
}

#[test]
fn a_spell_without_the_tag_has_no_ritual_form() {
    let scenario = wizard();
    assert!(rituals(&scenario, "wizard", "nat20_core::spell.expeditious_retreat").is_empty());
    assert!(!contexts(&scenario, "wizard", "nat20_core::spell.expeditious_retreat").is_empty());
}

/// A granted spell is always ready, so it can be cast as a Ritual too
#[test]
fn a_granted_ritual_spell_is_offered_as_a_ritual() {
    let mut scenario = Scenario::new();
    scenario.spawn_hero("hero", "hero.fighter").level(1).spawn();
    let entity = scenario.entity("hero");
    systems::spells::add_spell(
        &mut scenario.engine_state,
        entity,
        &spell("nat20_core::spell.speak_with_animals"),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species(
                "nat20_core::species.gnome".parse::<SpeciesId>().unwrap(),
            ),
            level: 1,
        },
    )
    .unwrap();
    let offered = rituals(&scenario, "hero", "nat20_core::spell.speak_with_animals");
    assert_eq!(offered.len(), 1, "{offered:#?}");
    scenario
        .probe("hero")
        .act(action_of("nat20_core::spell.speak_with_animals"))
        .context_filter(|context, _| context.spell.as_ref().is_some_and(|spell| spell.ritual))
        .perform();
}
