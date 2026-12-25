//! Magical sleep (SRD 5.2.1, Sleep): "The spell ends on a target if it takes
//! damage or someone within 5 feet of it takes an action to shake it out of the
//! spell's effect. Creatures that don't sleep, such as elves, or that have
//! Immunity to the Exhaustion condition automatically succeed on saves against
//! this spell."
//!
//! Each effect of a magical sleep holds `effect.spell.asleep` among its children.
//! Damage ends it ([`wake`]), and so does `action.shake_awake`. A save against an
//! effect that holds it is a save against sleep ([`SaveAgainst::Sleep`]): an
//! Elf's Trance reads it, and a creature immune to Exhaustion succeeds on it
//! without a roll ([`apply_to_check`]).

use hecs::Entity;

use crate::{
    components::{
        d20::{D20Check, D20CheckKind, D20CheckOutcome},
        effects::condition_immunity::{ConditionImmunities, EXHAUSTION},
        id::EffectId,
        modifier::ModifierSource,
        saving_throw::SaveAgainst,
    },
    engine::engine_state::EngineState,
    systems,
};

/// The mark of a magical sleep, a child of each of its effects
pub fn asleep() -> EffectId {
    EffectId::new("nat20_core", "effect.spell.asleep")
}

/// Damage ends a magical sleep on the creature that takes it.
pub fn wake(engine_state: &mut EngineState, entity: Entity) {
    let asleep = asleep();
    if systems::effects::has_effect(engine_state, entity, &asleep) {
        systems::effects::end_condition(engine_state, entity, &asleep);
    }
}

/// A creature with Immunity to the Exhaustion condition succeeds on a save
/// against sleep without a roll.
pub fn apply_to_check(engine_state: &EngineState, entity: Entity, check: &mut D20Check) {
    if !matches!(check.kind(), D20CheckKind::SavingThrow(_)) || !SaveAgainst::Sleep.matches(check) {
        return;
    }
    let immune_to_exhaustion = engine_state
        .world
        .get::<&ConditionImmunities>(entity)
        .is_ok_and(|immunities| immunities.0.iter().any(|word| word == EXHAUSTION));
    if immune_to_exhaustion {
        check.set_forced_outcome(
            ModifierSource::Custom("Immunity to Exhaustion".to_string()),
            D20CheckOutcome::Success,
        );
    }
}
