//! Things a spell makes that are there only while it lasts (SRD 5.2.1, Goodberry: "Ten berries
//! appear in your hand ... Uneaten berries disappear when the spell ends").
//!
//! The spell's effect names the kinds of item it may make and how many ([`BringsDefinition`]).
//! The kinds are one thing to whoever holds it, and differ only in which casting they come from:
//! items are known by kind alone, so that is how a berry keeps its casting through a gift, a
//! drop and a save.
//!
//! - A casting takes the first kind that nobody holds and that lies nowhere. With none the spell
//!   can't be cast, and nothing is spent ([`can_bring`]).
//! - When the effect ends, whatever is left of its kind is gone: from every pack and from the
//!   ground.
//! - A thing made can outlive its maker, who may leave the world with the spell's effect on them.
//!   What no spell holds any more is gone at the next dawn.

use hecs::{Entity, World};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::{
            action::{Action, ActionPayloadComponent},
            execution::ActionExecution,
        },
        effects::{
            effect::{EffectInstance, EffectInstanceId},
            effect_manager::EffectManager,
        },
        id::{EffectId, ItemId},
        items::inventory::Inventory,
    },
    engine::engine_state::EngineState,
    entities::item::WorldItem,
    registry::registry::EffectsRegistry,
    systems,
};

/// What an effect brings its creature for as long as it lasts
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BringsDefinition {
    /// The kinds it may make; one effect makes one of them
    pub one_of: Vec<ItemId>,
    pub count: u32,
}

/// Whether what the action makes, if it makes such a thing, can be made now. Castings under way
/// have spent their slots, and each has a free kind promised to it
pub fn can_bring(world: &World, action: &Action) -> bool {
    let Some(brings) = brought_by(action) else {
        return true;
    };
    let promised = world
        .query::<&Option<ActionExecution>>()
        .iter()
        .filter_map(|execution| execution.as_ref())
        .filter(|execution| !execution.is_done())
        .filter_map(|execution| systems::actions::get_action(&execution.action.action_id))
        .filter(|under_way| brought_by(under_way) == Some(brings))
        .count();
    free_kinds(world, brings).count() > promised
}

fn brought_by(action: &Action) -> Option<&'static BringsDefinition> {
    action
        .kind
        .phases(None)
        .iter()
        .flat_map(|phase| phase.payload.components())
        .find_map(|component| match component {
            ActionPayloadComponent::Effect(template) => {
                EffectsRegistry::get(&template.effect_id)?.brings.as_ref()
            }
            _ => None,
        })
}

/// The kind a new effect of this id makes
pub(crate) fn kind_for(world: &World, effect: &EffectId) -> Option<ItemId> {
    let brings = EffectsRegistry::get(effect)?.brings.as_ref()?;
    free_kinds(world, brings).next().cloned()
}

fn free_kinds<'a>(
    world: &'a World,
    brings: &'a BringsDefinition,
) -> impl Iterator<Item = &'a ItemId> {
    brings
        .one_of
        .iter()
        .filter(|kind| !is_anywhere(world, kind))
}

fn is_anywhere(world: &World, kind: &ItemId) -> bool {
    world
        .query::<&Inventory>()
        .iter()
        .any(|inventory| inventory.items().contains(kind))
        || world
            .query::<&WorldItem>()
            .iter()
            .any(|lying| lying.item == *kind)
}

/// The effect has been laid on `entity`: what it makes is in the pack
pub(crate) fn bring(engine_state: &mut EngineState, entity: Entity, instance: &EffectInstance) {
    let (Some(brings), Some(kind)) = (&instance.effect().brings, &instance.item) else {
        return;
    };
    // An earlier casting of this kind has nothing left, and has nothing more to end
    let spent: Vec<(Entity, EffectInstanceId)> = holding(&engine_state.world, kind);
    for (holder, id) in spent {
        systems::effects::remove_effect(engine_state, holder, &id);
    }
    for _ in 0..brings.count {
        systems::inventory::add_item(&mut engine_state.world, entity, kind.clone());
    }
}

/// The effects that hold things of this kind in the world
fn holding(world: &World, kind: &ItemId) -> Vec<(Entity, EffectInstanceId)> {
    world
        .query::<(Entity, &EffectManager)>()
        .iter()
        .flat_map(|(entity, effects)| {
            effects
                .iter()
                .filter(|(_, instance)| {
                    instance.item.as_ref() == Some(kind) && instance.effect().brings.is_some()
                })
                .map(|(id, _)| (entity, *id))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The effect is over, and so is what it made
pub(crate) fn on_end(engine_state: &mut EngineState, instance: &EffectInstance) {
    if instance.effect().brings.is_some()
        && let Some(kind) = &instance.item
    {
        vanish(engine_state, kind);
    }
}

/// Everything of this kind is gone, whoever has it and wherever it lies
fn vanish(engine_state: &mut EngineState, kind: &ItemId) {
    let world = &mut engine_state.world;
    let holders: Vec<Entity> = world
        .query::<(Entity, &Inventory)>()
        .iter()
        .filter(|(_, inventory)| inventory.items().contains(kind))
        .map(|(entity, _)| entity)
        .collect();
    for holder in holders {
        while systems::inventory::use_up_item(world, holder, kind) {}
    }
    let lying: Vec<Entity> = world
        .query::<(Entity, &WorldItem)>()
        .iter()
        .filter(|(_, lying)| lying.item == *kind)
        .map(|(entity, _)| entity)
        .collect();
    for entity in lying {
        let _ = engine_state.despawn(entity);
    }
}

/// Dawn, which the caller tells core of
pub(crate) fn on_dawn(engine_state: &mut EngineState) {
    let abandoned: Vec<ItemId> = EffectsRegistry::values()
        .filter_map(|effect| effect.brings.as_ref())
        .flat_map(|brings| &brings.one_of)
        .filter(|kind| {
            is_anywhere(&engine_state.world, kind) && holding(&engine_state.world, kind).is_empty()
        })
        .cloned()
        .collect();
    for kind in abandoned {
        vanish(engine_state, &kind);
    }
}
