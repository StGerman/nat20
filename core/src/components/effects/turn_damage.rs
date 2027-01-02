//! Damage an effect deals at the edge of a turn that isn't its bearer's.
//!
//! - [`Emanation`]: what a creature does to everybody near it when its turn ends (the Fire
//!   Elemental's Fire Aura: "At the end of each of the elemental's turns, each creature in a
//!   10-foot Emanation originating from the elemental takes 5 (1d10) Fire damage. Creatures and
//!   flammable objects in the Emanation start burning"). Nobody saves, and friends burn too.
//! - `damage_at_applier_turn_start`: what being held does to the held one (the Water Elemental's
//!   Whelm: "takes 9 (2d8) Bludgeoning damage at the start of each of the elemental's turns"). A
//!   swallow has its own ([`super::swallow`]).

use hecs::{Entity, World};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::{f32::Length, length::foot};

use crate::{
    components::{
        effects::{effect_manager::EffectManager, swallow},
        health::life_state::LifeState,
        id::EffectId,
        modifier::ModifierSource,
    },
    engine::engine_state::EngineState,
    registry::serialize::effect::TurnStartDamage,
    systems,
};

/// What the end of a creature's turn does to each other creature near it
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Emanation {
    /// How far it reaches, in feet
    pub within_feet: u32,
    /// The damage each creature takes
    pub damage: TurnStartDamage,
    /// An effect it leaves on them, until something ends it ("start burning")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<EffectId>,
}

/// Rounding in a measured distance
const SLACK_FEET: f32 = 0.1;

fn alive(world: &World, entity: Entity) -> bool {
    world
        .get::<&LifeState>(entity)
        .is_ok_and(|state| *state != LifeState::Dead)
}

/// The start of `entity`'s turn: each creature an effect of `entity`'s holds is hurt by it
pub(crate) fn on_turn_start(engine_state: &mut EngineState, entity: Entity) {
    let world = &engine_state.world;
    let hurt: Vec<(Entity, EffectId, TurnStartDamage)> = world
        .query::<(Entity, &EffectManager)>()
        .iter()
        .flat_map(|(held, effects)| {
            effects
                .values()
                .filter(|instance| instance.applier(world) == Some(entity))
                .filter_map(|instance| {
                    let damage = instance.effect().damage_at_applier_turn_start.clone()?;
                    Some((held, instance.effect_id.clone(), damage))
                })
                .collect::<Vec<_>>()
        })
        .collect();
    for (held, effect, damage) in hurt {
        deal(engine_state, held, &damage, &ModifierSource::Effect(effect));
    }
}

/// The end of `entity`'s turn: what comes off it reaches whoever is near
pub(crate) fn on_turn_end(engine_state: &mut EngineState, entity: Entity) {
    if !alive(&engine_state.world, entity) {
        return;
    }
    let emanations: Vec<(EffectId, Emanation)> =
        systems::effects::effects(&engine_state.world, entity)
            .values()
            .filter_map(|instance| {
                let emanation = instance.effect().emanation_at_turn_end.clone()?;
                Some((instance.effect_id.clone(), emanation))
            })
            .collect();
    for (by, emanation) in emanations {
        let source = ModifierSource::Effect(by);
        for near in near(&engine_state.world, entity, emanation.within_feet) {
            deal(engine_state, near, &emanation.damage, &source);
            if let Some(effect) = &emanation.effect
                && alive(&engine_state.world, near)
                && !systems::effects::has_effect(engine_state, near, effect)
            {
                systems::effects::add_permanent_effect(
                    engine_state,
                    near,
                    effect.clone(),
                    &source,
                    None,
                );
            }
        }
    }
}

/// The living creatures within so many feet of `entity`, itself left out, and whoever something
/// swallowed
fn near(world: &World, entity: Entity, feet: u32) -> Vec<Entity> {
    let reach = Length::new::<foot>(feet as f32 + SLACK_FEET);
    world
        .query::<(Entity, &LifeState)>()
        .iter()
        .filter(|(other, state)| *other != entity && **state != LifeState::Dead)
        .map(|(other, _)| other)
        .filter(|other| {
            !swallow::covered_from(world, entity, *other)
                && !systems::ethereal::apart(world, entity, *other)
                && systems::geometry::distance_between_entities(world, entity, *other)
                    .is_some_and(|distance| distance <= reach)
        })
        .collect()
}

fn deal(
    engine_state: &mut EngineState,
    target: Entity,
    damage: &TurnStartDamage,
    source: &ModifierSource,
) {
    systems::health::take_rolled_damage(
        engine_state,
        target,
        &damage.dice,
        damage.bonus,
        damage.damage_type,
        source,
    );
}
