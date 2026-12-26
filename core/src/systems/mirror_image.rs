//! Mirror Image (SRD 5.2.1): "Three illusory duplicates of yourself appear in your space. ...
//! Each time a creature hits you with an attack roll during the spell's duration, roll a d6 for
//! each of your remaining duplicates. If any of the d6s rolls a 3 or higher, one of the
//! duplicates is hit instead of you, and the duplicate is destroyed. ... A creature is
//! unaffected by this spell if it has the Blinded condition, Blindsight, or Truesight."
//!
//! Each duplicate is one instance of the spell's effect. The dice are rolled once the attack is
//! settled, after every reaction to its roll (Shield), and stay on the roll's result
//! ([`D20CheckResult::diverted`], or [`D20CheckResult::not_diverted`] when they let the hit
//! through). Blindsight and Truesight are no senses of core's.

use hecs::Entity;

use crate::{
    components::{
        d20::{D20CheckDC, D20CheckOutcome, D20CheckResult},
        dice::{DiceSet, DieSize},
        effects::{effect::EffectInstanceId, web},
        id::EffectId,
    },
    engine::engine_state::EngineState,
    systems,
};

/// "3 or higher"
const DIVERTS_FROM: u32 = 3;

/// The result of `attacker`'s attack roll with the dice rolled for the target's duplicates: a
/// miss once it has hit a duplicate, which is destroyed, and the same hit when no die says so.
/// `None` when no dice are rolled
pub fn divert(
    engine_state: &mut EngineState,
    attacker: Entity,
    result: &D20CheckResult,
    dc: &D20CheckDC,
) -> Option<D20CheckResult> {
    let D20CheckDC::AttackRoll { target, .. } = dc else {
        return None;
    };
    let target = target.id();
    // An attack on the web that holds the creature aims at none of its images
    let at_web = result.check.action().is_some_and(web::attacks_web);
    if !result.is_success(dc) || at_web {
        return None;
    }
    let duplicate = EffectId::new("nat20_core", "effect.spell.mirror_image");
    let mut left: Vec<EffectInstanceId> = systems::effects::effects(&engine_state.world, target)
        .iter()
        .filter(|(_, instance)| instance.effect_id == duplicate)
        .map(|(id, _)| *id)
        .collect();
    let blinded = EffectId::new("nat20_core", "effect.condition.blinded");
    if left.is_empty() || systems::effects::has_effect(engine_state, attacker, &blinded) {
        return None;
    }

    let rolls = DiceSet::new(left.len() as u32, DieSize::D6).roll();
    let dice = Some(rolls.rolls().iter().map(|die| *die as u8).collect());
    let mut result = result.clone();
    if rolls.rolls().iter().all(|die| *die < DIVERTS_FROM) {
        result.not_diverted = dice;
        return Some(result);
    }
    if let Some(destroyed) = left.pop() {
        systems::effects::remove_effect(engine_state, target, &destroyed);
    }
    result.outcome = Some(D20CheckOutcome::Failure);
    result.diverted = dice;
    Some(result)
}
