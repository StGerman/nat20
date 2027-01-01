//! The Invisible condition's end on its creature's own acts (SRD 5.2.1,
//! Invisibility: "The spell ends early immediately after the target makes an
//! attack roll, deals damage, or casts a spell"). An effect that says so
//! (`ends_on_attack_damage_or_spell`) ends after its creature's attack roll is
//! settled, after a result in which it dealt damage, and after a result of a
//! spell it cast, other than the casting that laid it on the creature itself.
//! Sanctuary ends on the same three acts ([`crate::systems::sanctuary`]).
//!
//! What the condition does is the vision system's ([`crate::systems::vision`]):
//! a creature that can't see the invisible doesn't see it, so attacks against it
//! have Disadvantage, its own have Advantage, and what needs it seen can't take
//! it. Advantage on Initiative is the condition's own modifier.

use hecs::Entity;

use crate::{
    components::{
        actions::action::ActionResultComponent,
        d20::D20CheckDC,
        effects::{effect::EffectInstanceId, effect_manager::EffectManager},
        id::{ActionId, SpellId},
        modifier::ModifierSource,
    },
    engine::{
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    registry::registry::SpellsRegistry,
    systems,
};

/// Ends what `event` ends: an effect that ends on its creature's attack roll,
/// damage or spell.
pub fn on_event(engine_state: &mut EngineState, event: &Event) {
    let (actor, spell) = match &event.kind {
        EventKind::D20CheckResolved {
            actor,
            dc: D20CheckDC::AttackRoll { .. },
            ..
        } => (actor.id(), None),
        EventKind::ActionResult {
            actor: Some(actor),
            action,
            result,
        } => {
            let is_spell = action
                .as_ref()
                .is_some_and(|action| SpellsRegistry::get(&SpellId::from(action)).is_some());
            let dealt_damage = result.components.iter().any(|component| {
                matches!(component, ActionResultComponent::Damage(damage)
                    if damage.damage_taken.as_ref().is_some_and(|taken| taken.total > 0))
            });
            if !is_spell && !dealt_damage {
                return;
            }
            // Cast on others alone, the same spell ends the one it bears itself
            let on_itself = is_spell && aimed_at(engine_state, event, actor.id());
            (actor.id(), action.clone().filter(|_| on_itself))
        }
        _ => return,
    };
    end(engine_state, actor, spell.as_ref());
}

/// Ends what casting a spell ends, when the spell was lost and left no result
pub fn on_spell_lost(engine_state: &mut EngineState, caster: Entity) {
    end(engine_state, caster, None);
}

fn end(engine_state: &mut EngineState, actor: Entity, spell: Option<&ActionId>) {
    for id in ending(engine_state, actor, spell) {
        systems::effects::remove_effect(engine_state, actor, &id);
    }
}

/// Whether the action behind this result was aimed at `entity`, among others or alone
fn aimed_at(engine_state: &EngineState, result: &Event, entity: Entity) -> bool {
    engine_state
        .event_log
        .action_behind(result)
        .is_none_or(|action| {
            action.targets.is_empty()
                || systems::actions::get_targeted_entities(engine_state, action, None)
                    .contains(&entity)
        })
}

/// The instances on `entity` that end on its act, leaving out the last one the spell
/// it cast on itself laid: this casting's own (the casting of Invisibility on oneself
/// doesn't end it, but ends the one from a casting before)
fn ending(
    engine_state: &EngineState,
    entity: Entity,
    spell: Option<&ActionId>,
) -> Vec<EffectInstanceId> {
    let Ok(manager) = engine_state.world.get::<&EffectManager>(entity) else {
        return Vec::new();
    };
    let mut ending: Vec<_> = manager
        .iter()
        .filter(|(_, instance)| instance.effect().ends_on_attack_damage_or_spell)
        .collect();
    if let Some(spell) = spell {
        let source = ModifierSource::Action(spell.clone());
        let laid = ending
            .iter()
            .rposition(|(_, instance)| instance.source == source);
        laid.map(|at| ending.remove(at));
    }
    ending.into_iter().map(|(id, _)| *id).collect()
}
