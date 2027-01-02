//! Items that become the creature they call (SRD 5.2.1, Magic Items: the Figurine of Wondrous
//! Power, the Staff of the Python), whose terms say so
//! ([`CallTerms::item`](crate::components::called::CallTerms::item)).
//!
//! - The item leaves its thrower's hand or pack as the creature comes ([`leave_hand`]).
//! - When the call is over it is an item again, "in its current space": in its caller's pack when
//!   they are beside it, and on the ground where it stood otherwise ([`revert`]). It keeps
//!   nothing of the creature, which comes whole the next time.
//! - It "can't be used again until a certain amount of time has passed" ([`rests`]), which its
//!   caller's clock counts, whoever has the item.
//! - Where the item says so, it is destroyed when the creature drops to 0 Hit Points.

use hecs::Entity;
use uom::si::{f32::Length, length::foot};

use super::{Call, Called, CalledEnd, lay_for, summons};
use crate::{
    components::{actions::action::Action, id::ItemId, modifier::ModifierSource},
    engine::engine_state::EngineState,
    entities::{common::EntityTemplate, item::WorldItemTemplate},
    systems,
};

/// How near its caller has to be to take the item up as it reverts, in feet
const AT_HAND_FEET: f32 = 5.0;

fn item_of(source: &ModifierSource) -> Option<&ItemId> {
    match source {
        ModifierSource::Item(item) => Some(item),
        _ => None,
    }
}

/// The item that called the creature is the creature now
pub(super) fn leave_hand(engine_state: &mut EngineState, call: &Call) {
    let (Some(form), Some(item)) = (&call.terms.item, item_of(&call.source)) else {
        return;
    };
    if !systems::charges::take_off(engine_state, call.caller, item) {
        systems::inventory::use_up_item(&mut engine_state.world, call.caller, item);
        systems::attunement::sync_carried(engine_state, call.caller);
    }
    if let Some(meanwhile) = &form.meanwhile {
        systems::effects::add_permanent_effect(
            engine_state,
            call.caller,
            meanwhile.clone(),
            &ModifierSource::Effect(meanwhile.clone()),
            None,
        );
    }
}

/// The creature is about to leave the world, and the item is there again
pub(super) fn revert(
    engine_state: &mut EngineState,
    entity: Entity,
    called: &Called,
    reason: CalledEnd,
) {
    let (Some(form), Some(item)) = (&called.terms.item, item_of(&called.source)) else {
        return;
    };
    let caller = called.caller.live_entity(&engine_state.world);
    if let (Some(caller), Some(meanwhile)) = (caller, &form.meanwhile) {
        systems::effects::remove_effects_by_id(engine_state, caller, meanwhile);
    }
    if form.shatters && reason == CalledEnd::Killed {
        return;
    }
    let at_hand = caller.filter(|caller| {
        systems::geometry::distance_between_entities(&engine_state.world, *caller, entity)
            .is_some_and(|distance| distance <= Length::new::<foot>(AT_HAND_FEET))
    });
    if let Some(caller) = at_hand {
        systems::inventory::add_item(&mut engine_state.world, caller, item.clone());
        systems::attunement::sync_carried(engine_state, caller);
    } else if let Some(position) = systems::geometry::get_foot_position(&engine_state.world, entity)
    {
        let _ = WorldItemTemplate {
            item: item.clone(),
            position,
        }
        .spawn(engine_state, None);
    }
    if let Some(caller) = caller {
        let source = ModifierSource::Effect(form.rests.clone());
        lay_for(
            engine_state,
            caller,
            caller,
            &source,
            &form.rests,
            form.rests_for,
        );
    }
}

/// Whether the action would make a creature of an item that can't be one again yet
pub(crate) fn rests(engine_state: &EngineState, action: &Action) -> bool {
    summons(action, None)
        .into_iter()
        .filter_map(|summon| summon.terms.item.as_ref())
        .any(|form| {
            engine_state
                .world
                .query::<Entity>()
                .iter()
                .any(|entity| systems::effects::has_effect(engine_state, entity, &form.rests))
        })
}
