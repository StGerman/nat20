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
        actions::{action::ActionResultComponent, targeting::TargetInstance},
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
    result
        .parent
        .as_ref()
        .and_then(|parent| engine_state.event_log.get(parent))
        .is_none_or(|parent| match &parent.kind {
            EventKind::ActionRequested { action } => {
                action.targets.is_empty()
                    || action.targets.iter().any(|target| match target {
                        TargetInstance::Entity { entity: aimed, .. } => aimed.id() == entity,
                        TargetInstance::Point(_) => false,
                    })
            }
            _ => true,
        })
}

/// The instances on `entity` that end on its act, leaving out one the spell it
/// cast on itself laid (the casting of Invisibility on oneself doesn't end it)
fn ending(
    engine_state: &EngineState,
    entity: Entity,
    spell: Option<&ActionId>,
) -> Vec<EffectInstanceId> {
    let Ok(manager) = engine_state.world.get::<&EffectManager>(entity) else {
        return Vec::new();
    };
    manager
        .iter()
        .filter(|(_, instance)| instance.effect().ends_on_attack_damage_or_spell)
        .filter(|(_, instance)| {
            spell.is_none_or(|spell| instance.source != ModifierSource::Action(spell.clone()))
        })
        .map(|(id, _)| *id)
        .collect()
}
