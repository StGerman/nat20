//! An order in the caller's own words (nat20-table decision 0193): "fly over, knock the lamp over
//! and come back".
//!
//! It is for the creature's next turn and nothing after it. Core keeps the words as they were
//! given and reads none of them. That turn is played by whoever can read them, with what the
//! creature has on any turn: its Speed, its actions, and one ability check in the place of its
//! action ([`systems::d20::check_as_action`]). [`standing`] says that a turn is such a one.
//! Nothing on it comes from what the creature does untold.
//!
//! - A caller tells one creature something in words on a turn of theirs, in a fight. Out of one
//!   there are no turns, and whoever tells the story moves the creature.
//! - A creature called on terms that forbid it to attack has nothing that harms to choose from, a
//!   web or a glare somebody has to save against included ([`refuses_action`]), whatever the
//!   words say.
//! - Words that can't be done are let go ([`let_go`]): the creature does what it does untold with
//!   what is left of its turn, and nothing that was paid comes back.
//! - What it does on that turn is its caller's deed ([`super::acts_for`]).

use hecs::Entity;

use crate::{
    components::{
        actions::action::ActionContext,
        called::{Order, OrderEnd},
        id::ActionId,
    },
    engine::engine_state::EngineState,
    systems::{
        self,
        called::orders::{self, OrderError},
        compelled::MOST_WORDS,
    },
};

/// The mark, on a caller and in the turn it is made, of an order in words
const TOLD: &str = "called.told_in_words";

/// Whether `caller` can tell a creature something in these words now
pub(super) fn may_tell(
    engine_state: &EngineState,
    caller: Entity,
    words: &str,
) -> Result<(), OrderError> {
    if !systems::combat::is_in_combat(engine_state, caller) {
        return Err(OrderError::NoFight);
    }
    if engine_state.used_this_turn(caller, TOLD) {
        return Err(OrderError::ToldAlready);
    }
    let count = words.split_whitespace().count();
    (1..=MOST_WORDS)
        .contains(&count)
        .then_some(())
        .ok_or(OrderError::WrongLength(count))
}

/// `caller` has told a creature something in words on this turn
pub(super) fn told(engine_state: &EngineState, caller: Entity) {
    engine_state.use_once_per_turn(caller, TOLD);
}

/// The words the creature's turn is to be spent on, if this is that turn
pub fn standing(engine_state: &EngineState, entity: Entity) -> Option<String> {
    if !engine_state.is_turn_of(entity) || !systems::combat::is_in_combat(engine_state, entity) {
        return None;
    }
    match super::called(&engine_state.world, entity)?.order? {
        Order::Words { words } => Some(words),
        _ => None,
    }
}

/// The words are given up on the turn that was for them. Whether there were any
pub fn let_go(engine_state: &mut EngineState, entity: Entity) -> bool {
    let stood = standing(engine_state, entity).is_some();
    if stood {
        orders::end(engine_state, entity, OrderEnd::Undone);
    }
    stood
}

/// The fight is over for the creature, and the turn its words were for never came
pub(crate) fn on_combat_end(engine_state: &mut EngineState, entity: Entity) {
    let told = super::called(&engine_state.world, entity)
        .is_some_and(|called| matches!(called.order, Some(Order::Words { .. })));
    if told {
        orders::end(engine_state, entity, OrderEnd::Undone);
    }
}

/// Why a creature that can't attack doesn't take an action on a turn spent on words, if it
/// doesn't
pub(crate) fn refuses_action(
    engine_state: &EngineState,
    entity: Entity,
    action: &ActionId,
    context: &ActionContext,
) -> Option<String> {
    let harmless =
        standing(engine_state, entity).is_some() && !super::can_attack(&engine_state.world, entity);
    let harms = || {
        systems::compelled::can_harm(action, context) || systems::compelled::forces_a_save(action)
    };
    (harmless && harms())
        .then(|| "a creature called on these terms harms nobody on a word".to_string())
}
