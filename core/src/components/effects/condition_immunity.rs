//! Condition immunity by word, as a monster's stat block lists it (`"poisoned"`,
//! `"prone"`, ...). A condition is the effect `effect.condition.<word>`, so the
//! immunity holds for every condition core has an effect for, and a word core has
//! no effect for yet (e.g. `"petrified"`) is kept and holds once that effect
//! exists. Exhaustion's effects are its levels (`effect.condition.exhaustion_<n>`),
//! each of which reads as the word `"exhaustion"`; the Exhaustion levels
//! themselves are refused by [`crate::systems::exhaustion`].

use serde::{Deserialize, Serialize};

use crate::components::id::EffectId;

/// The id prefix every condition effect shares, after the namespace.
pub const CONDITION_EFFECT_PREFIX: &str = "effect.condition.";

/// The conditions a creature can't have, by word, in lowercase.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConditionImmunities(pub Vec<String>);

impl ConditionImmunities {
    /// Whether `effect` is a condition this creature is immune to: its id is
    /// `effect.condition.<word>` (in any namespace, with an optional
    /// `.<part>` after the word) and the list holds `<word>`.
    pub fn blocks(&self, effect: &EffectId) -> bool {
        condition_word(effect).is_some_and(|word| self.0.iter().any(|immune| immune == word))
    }
}

/// The condition word of an effect id `effect.condition.<word>[.<part>]`, or
/// `None` for an effect that isn't a condition.
/// An Exhaustion level's effect, `effect.condition.exhaustion_<n>`, is the word
/// `exhaustion`.
pub fn condition_word(effect: &EffectId) -> Option<&str> {
    let rest = effect.id().strip_prefix(CONDITION_EFFECT_PREFIX)?;
    let word = rest.split('.').next().filter(|word| !word.is_empty())?;
    match word.strip_prefix(EXHAUSTION_LEVEL_PREFIX) {
        Some(level) if !level.is_empty() && level.bytes().all(|b| b.is_ascii_digit()) => {
            Some(EXHAUSTION)
        }
        _ => Some(word),
    }
}

/// The condition word of Exhaustion.
pub const EXHAUSTION: &str = "exhaustion";

/// What an Exhaustion level's condition word starts with, before its level.
const EXHAUSTION_LEVEL_PREFIX: &str = "exhaustion_";
