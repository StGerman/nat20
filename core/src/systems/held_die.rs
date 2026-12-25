//! A die one creature gives another to add to a D20 Test of its own (SRD 5.2.1,
//! Bardic Inspiration: "Once within the next hour when the creature fails a D20
//! Test, the creature can roll the Bardic Inspiration die and add the number
//! rolled, potentially turning the failure into a success. A creature can have
//! only one Bardic Inspiration die at a time").
//!
//! The die is an effect on its holder whose `held_die` names it. In a fight the
//! holder is offered it as a reaction to its own failed D20 Test, before the
//! test is settled; it spends no Reaction (`action.held_die`, whose trigger and
//! body are this module's). Out of a fight nobody is asked: the engine rolls it
//! on the holder's first failed D20 Test, before the test is logged
//! ([`roll_out_of_fight`]). Either way the die is its own entry on the roll,
//! under the effect's id, and the effect ends.

use hecs::Entity;

use crate::{
    components::{
        actions::reaction::ReactionResult,
        dice::DiceSet,
        effects::{effect::EffectInstanceId, effect_manager::EffectManager},
        id::EffectId,
        modifier::{ModifierKind, ModifierSource},
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    systems,
};

/// The die `entity` holds: the effect instance that holds it, the effect and the
/// die. A creature holds one at a time; should two effects hold one, the first
/// laid is rolled first
pub fn held(
    engine_state: &EngineState,
    entity: Entity,
) -> Option<(EffectInstanceId, EffectId, DiceSet)> {
    let manager = engine_state.world.get::<&EffectManager>(entity).ok()?;
    manager.iter().find_map(|(id, instance)| {
        instance
            .effect()
            .held_die
            .map(|die| (*id, instance.effect_id.clone(), die))
    })
}

/// Whether `event` is a D20 Test `holder` made and failed while it holds a die
pub fn joins(engine_state: &EngineState, holder: Entity, event: &Event) -> bool {
    let EventKind::D20CheckPerformed { actor, result, dc } = &event.kind else {
        return false;
    };
    actor.id() == holder && !result.is_success(dc) && held(engine_state, holder).is_some()
}

/// Rolls the die `holder` holds into the failed D20 Test of `event` and ends the
/// effect that held it. Whether a die was rolled
pub fn roll_into(engine_state: &mut EngineState, holder: Entity, event: &mut Event) -> bool {
    if !joins(engine_state, holder, event) {
        return false;
    }
    let Some((instance, effect_id, die)) = held(engine_state, holder) else {
        return false;
    };
    let EventKind::D20CheckPerformed { result, .. } = &mut event.kind else {
        return false;
    };
    result.add_modifier(ModifierSource::Effect(effect_id), ModifierKind::Dice(die));
    systems::effects::remove_effect(engine_state, holder, &instance);
    true
}

/// Out of a fight, the engine rolls a held die on its holder's failed D20 Test
/// (rule A4: nobody is asked out of a fight)
pub fn roll_out_of_fight(engine_state: &mut EngineState, event: &mut Event) {
    let EventKind::D20CheckPerformed { actor, .. } = &event.kind else {
        return;
    };
    let holder = actor.id();
    if engine_state.encounter_for_entity(holder).is_some() {
        return;
    }
    roll_into(engine_state, holder, event);
}

/// The reaction's trigger: in a fight, the holder's own failed D20 Test
pub fn reaction_trigger(engine_state: &EngineState, reactor: &Entity, event: &Event) -> bool {
    engine_state.encounter_for_entity(*reactor).is_some() && joins(engine_state, *reactor, event)
}

/// The reaction's body: the die is rolled into the test
pub fn reaction_body(
    engine_state: &mut EngineState,
    reaction: &ActionData,
    event: &mut Event,
) -> Option<ReactionResult> {
    roll_into(engine_state, reaction.actor.id(), event);
    None
}
