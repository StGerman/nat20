//! Music that sways whoever comes near it (SRD 5.2.1, Magic Items, Pipes of the Sewers: "Whenever
//! a Swarm of Rats that isn't under another creature's control comes within 30 feet of you while
//! you are playing the pipes, the swarm makes a DC 15 Wisdom saving throw").
//!
//! An effect on the piper says whom it sways ([`SwaysDefinition`]), and lasts as long as the
//! music does.
//!
//! - A creature it is for that comes near, by its own way, the piper's or the music's start, saves
//!   at once ([`play`]). One that fails answers to the piper, on the terms the effect names. One
//!   that saves "can't be swayed by the pipes' music for the next 24 hours".
//! - It answers "for as long as you continue to play": with the effect over, or the piper down,
//!   it is let go.
//! - One that "starts its turn more than 30 feet away from you" is let go too, and can't be swayed
//!   for as long as one that saved ([`on_turn_start`]).

use hecs::Entity;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::{f32::Length, length::foot};

use super::{called, end, is_quiet, lay_for, orders, sway, waits};
use crate::{
    components::{
        ability::Ability,
        called::{CallTerms, CalledEnd},
        d20::D20CheckDC,
        effects::effect_manager::EffectManager,
        id::EffectId,
        modifier::{ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        time::TimeDuration,
    },
    engine::engine_state::EngineState,
    registry::registry::EffectsRegistry,
    systems,
};

/// Whom the music of an effect's creature sways, and how
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SwaysDefinition {
    /// The effect that tells the creatures it is for: one that only their stat block gives
    pub creatures_with: EffectId,
    pub within_feet: f32,
    pub ability: Ability,
    pub dc: u32,
    /// How one that fails its save answers to the effect's creature
    pub terms: CallTerms,
    /// The effect on one that saves, or strays: it isn't swayed while it has it
    pub deaf: EffectId,
    pub deaf_for: TimeDuration,
}

/// The pipers, and the effect each plays by
fn pipers(engine_state: &EngineState) -> Vec<(Entity, EffectId)> {
    engine_state
        .world
        .query::<(Entity, &EffectManager)>()
        .iter()
        .flat_map(|(entity, effects)| {
            effects
                .values()
                .filter(|instance| instance.effect().sways.is_some())
                .map(|instance| (entity, instance.effect_id.clone()))
                .collect::<Vec<_>>()
        })
        .filter(|(entity, _)| orders::can_speak(engine_state, *entity))
        .collect()
}

/// The music that holds the creature, and whoever plays it
fn held_by(
    engine_state: &EngineState,
    entity: Entity,
) -> Option<(Option<Entity>, EffectId, &'static SwaysDefinition)> {
    let called = called(&engine_state.world, entity).filter(|called| called.swayed)?;
    let ModifierSource::Effect(effect) = called.source else {
        return None;
    };
    let sways = EffectsRegistry::get(&effect)?.sways.as_ref()?;
    Some((
        called.caller.live_entity(&engine_state.world),
        effect,
        sways,
    ))
}

fn hears(
    engine_state: &EngineState,
    piper: Entity,
    entity: Entity,
    sways: &SwaysDefinition,
) -> bool {
    systems::geometry::distance_between_entities(&engine_state.world, piper, entity)
        .is_some_and(|distance| distance <= Length::new::<foot>(sways.within_feet))
}

/// Lets go whoever has no music to follow, and has every creature the music has reached save. Does
/// nothing while an action is under way
pub(crate) fn play(engine_state: &mut EngineState) {
    if !is_quiet(&engine_state.world) {
        return;
    }
    let pipers = pipers(engine_state);
    let creatures: Vec<Entity> = engine_state
        .world
        .query::<(Entity, &EffectManager)>()
        .iter()
        .map(|(entity, _)| entity)
        .collect();
    for entity in &creatures {
        if let Some((piper, effect, _)) = held_by(engine_state, *entity)
            && !piper.is_some_and(|piper| pipers.contains(&(piper, effect)))
        {
            end(engine_state, *entity, CalledEnd::LetGo);
        }
    }
    for (piper, effect) in pipers {
        let Some(sways) = EffectsRegistry::get(&effect).and_then(|effect| effect.sways.as_ref())
        else {
            continue;
        };
        for entity in &creatures {
            if can_be_swayed(engine_state, *entity, sways)
                && hears(engine_state, piper, *entity, sways)
                && !waits(engine_state, *entity)
            {
                save(engine_state, piper, *entity, &effect, sways);
            }
        }
    }
}

fn can_be_swayed(engine_state: &EngineState, entity: Entity, sways: &SwaysDefinition) -> bool {
    called(&engine_state.world, entity).is_none()
        && systems::health::is_alive(&engine_state.world, entity)
        && systems::effects::has_effect(engine_state, entity, &sways.creatures_with)
        && !systems::effects::has_effect(engine_state, entity, &sways.deaf)
}

fn save(
    engine_state: &mut EngineState,
    piper: Entity,
    entity: Entity,
    effect: &EffectId,
    sways: &'static SwaysDefinition,
) {
    let source = ModifierSource::Effect(effect.clone());
    let dc = D20CheckDC::SavingThrow {
        saving_throw: SavingThrowKind::Ability(sways.ability),
        dc: ModifierMap::from(source.clone(), sways.dc as i32).evaluate(),
    };
    let event = systems::d20::check_on(engine_state, entity, &dc, None, Default::default());
    systems::d20::settle(engine_state, event, move |engine_state, result, dc| {
        if result.is_success(dc) {
            deafen(engine_state, piper, entity, &source, sways);
        } else {
            let _ = sway(engine_state, piper, entity, &source, &sways.terms);
        }
    });
}

fn deafen(
    engine_state: &mut EngineState,
    piper: Entity,
    entity: Entity,
    source: &ModifierSource,
    sways: &SwaysDefinition,
) {
    lay_for(
        engine_state,
        piper,
        entity,
        source,
        &sways.deaf,
        sways.deaf_for,
    );
}

/// The creature's turn starts: one out of the music's reach is let go
pub(crate) fn on_turn_start(engine_state: &mut EngineState, entity: Entity) {
    let Some((Some(piper), effect, sways)) = held_by(engine_state, entity) else {
        return;
    };
    if !hears(engine_state, piper, entity, sways) {
        end(engine_state, entity, CalledEnd::LetGo);
        deafen(
            engine_state,
            piper,
            entity,
            &ModifierSource::Effect(effect),
            sways,
        );
        super::settle(engine_state);
    }
}
