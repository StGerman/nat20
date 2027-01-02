use std::collections::{HashMap, HashSet};

use hecs::{Entity, World};
use serde::{Deserialize, Serialize};
use tracing::{debug, error, info};

use crate::{
    components::{
        effects::{effect::EffectInstanceId, effect_manager::EffectManager},
        health::{hit_point_dice::HitPointDice, hit_points::HitPoints},
        id::EntityIdentifier,
        resource::RechargeRule,
        time::{EntityClock, TimeMode, TimeStep, TurnBoundary},
    },
    engine::{
        engine_state::EngineState,
        event::{Event, EventId, EventKind},
    },
    systems,
};

pub fn set_time_mode(world: &mut World, entity: Entity, mode: TimeMode) {
    let clock = systems::helpers::get_component_mut::<EntityClock>(world, entity);
    clock.set_mode(mode);
}

pub fn advance_time(engine_state: &mut EngineState, entity: Entity, time_step: TimeStep) {
    // Only this entity's effects count down here, so the ones it has now
    let existing: HashSet<EffectInstanceId> =
        systems::effects::effects(&engine_state.world, entity)
            .effects
            .keys()
            .copied()
            .collect();
    advance_time_of_existing(engine_state, entity, time_step, &existing);
}

/// Every effect instance in the world now, on any creature: what a turn
/// boundary counts down. An effect laid at the boundary itself (Vile
/// Appearance's fear at the start of a turn) is not counted down by it.
pub fn effect_instances(world: &World) -> HashSet<EffectInstanceId> {
    world
        .query::<&EffectManager>()
        .iter()
        .flat_map(|manager| manager.effects.keys().copied().collect::<Vec<_>>())
        .collect()
}

/// [`advance_time`], counting down only the effects in `existing`, the ones
/// the entity had before the boundary: an effect laid by the boundary's own
/// hooks (a turn-start aura) starts counting at the next boundary.
pub fn advance_time_of_existing(
    engine_state: &mut EngineState,
    entity: Entity,
    time_step: TimeStep,
    existing: &HashSet<EffectInstanceId>,
) {
    // TODO: Recharge resources on time advance?
    {
        let clock =
            systems::helpers::get_component_mut::<EntityClock>(&mut engine_state.world, entity);

        match (clock.mode(), time_step) {
            (TimeMode::Paused, _) | (TimeMode::TurnBased { .. }, TimeStep::RealTime { .. }) => {
                return;
            }
            _ => { /* valid combination, continue */ }
        }

        clock.update(time_step);
    }

    match time_step {
        TimeStep::TurnBoundary {
            entity: turn_entity,
            boundary,
        } => {
            debug!(
                "Advancing turn-based time for entity {:?} at turn boundary {:?} of entity {:?}",
                entity, boundary, turn_entity
            );

            if turn_entity == entity {
                engine_state.process_event(Event::new(EventKind::TurnBoundary {
                    entity: EntityIdentifier::from_world(&engine_state.world, entity),
                    boundary,
                }));

                match boundary {
                    TurnBoundary::Start => systems::time::on_turn_start(engine_state, entity),
                    TurnBoundary::End => systems::time::on_turn_end(engine_state, entity),
                }
            }
        }
        TimeStep::RealTime { .. } => systems::called::on_time(engine_state, entity, &time_step),
    }

    systems::effects::effects_mut(&mut engine_state.world, entity)
        .advance_time_of(time_step, existing);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestKind {
    Short,
    Long,
}

impl RestKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            RestKind::Short => "short",
            RestKind::Long => "long",
        }
    }
}

#[derive(Debug, Clone)]
pub enum RestError {
    InCombat {
        entities: Vec<Entity>,
    },
    AlreadyResting {
        entities: Vec<Entity>,
    },
    NotResting {
        entities: Vec<Entity>,
    },
    DifferentRestKinds {
        entities: HashMap<Entity, RestKind>,
    },
    /// A Long Rest needs at least 1 Hit Point to start
    NoHitPoints {
        entities: Vec<Entity>,
    },
    /// Less than 16 hours have passed since these entities finished a Long Rest
    TooSoon {
        entities: Vec<Entity>,
    },
}
/// After a Long Rest ends, a creature must wait at least 16 hours before starting
/// another one (SRD 5.2.1, Long Rest).
pub const LONG_REST_WAIT_SECONDS: f32 = 16.0 * 60.0 * 60.0;

/// When the entity last finished a Long Rest, on its own clock.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LongRestFinished {
    pub at_seconds: f32,
}

fn local_time(world: &World, entity: Entity) -> f32 {
    world
        .get::<&EntityClock>(entity)
        .map(|clock| clock.local_time_seconds())
        .unwrap_or(0.0)
}

/// How long the entity must still wait before it can start a Long Rest, in seconds;
/// 0 when it can start one now.
pub fn long_rest_wait_left(world: &World, entity: Entity) -> f32 {
    match world.get::<&LongRestFinished>(entity) {
        Ok(finished) => {
            let since = local_time(world, entity) - finished.at_seconds;
            (LONG_REST_WAIT_SECONDS - since).max(0.0)
        }
        Err(_) => 0.0,
    }
}

pub fn on_turn_start(engine_state: &mut EngineState, entity: Entity) {
    debug!("Starting turn for entity {:?}", entity);
    systems::actions::roll_recharges(engine_state, entity);
    systems::resources::recharge(&mut engine_state.world, entity, &RechargeRule::Turn);
    systems::movement::recharge_movement(&mut engine_state.world, entity);
    systems::light::on_turn_start(&mut engine_state.world, entity);
    systems::weapon_change::lapse(&mut engine_state.world, entity);
    systems::called::on_turn_start(engine_state, entity);
    systems::called::music::on_turn_start(engine_state, entity);

    let hooks = systems::effects::effects(&engine_state.world, entity)
        .collect_hooks(|effect| effect.on_turn_start.as_ref());
    for hook in hooks {
        hook(engine_state, entity);
    }
    // Heroism's Temporary Hit Points, then what Searing Smite and Ensnaring Strike do
    systems::enchantments::on_turn_start(engine_state, entity);
    systems::smites::on_turn_start(engine_state, entity);
    systems::phantasm::on_turn_start(engine_state, entity);
    // A Gelatinous Cube's turn start hurts what it has engulfed
    crate::components::effects::swallow::on_turn_start(engine_state, entity);
    // And a Water Elemental's what it holds
    crate::components::effects::turn_damage::on_turn_start(engine_state, entity);
    // Auras of other creatures near it (the Sea Hag's Vile Appearance)
    crate::components::effects::aura::on_turn_start(engine_state, entity);
}

pub fn on_turn_end(engine_state: &mut EngineState, entity: Entity) {
    debug!("Ending turn for entity {:?}", entity);
    // A swallower's turn end hurts what it has swallowed
    crate::components::effects::swallow::on_turn_end(engine_state, entity);
    // A Fire Elemental's burns whoever is near it
    crate::components::effects::turn_damage::on_turn_end(engine_state, entity);
    systems::exhaustion::suffocate(engine_state, entity);
    // Acid Arrow's later damage
    systems::enchantments::on_turn_end(engine_state, entity);
    // A Flaming Sphere beside it, a Listening Quill it hurled
    systems::things::on_turn_end(engine_state, entity);
    systems::called::on_turn_end(engine_state, entity);
}

pub fn start_rest(
    engine_state: &mut EngineState,
    participants: Vec<Entity>,
    kind: &RestKind,
) -> Result<(), RestError> {
    info!("Starting {:?} rest for entities {:?}", kind, participants);

    let entities_in_combat = entities_in_combat(engine_state, &participants);
    if !entities_in_combat.is_empty() {
        error!("Entities in combat cannot rest: {:?}", entities_in_combat);
        return Err(RestError::InCombat {
            entities: entities_in_combat,
        });
    }

    if *kind == RestKind::Long {
        let no_hit_points: Vec<Entity> = participants
            .iter()
            .copied()
            .filter(|&entity| !systems::health::is_alive(&engine_state.world, entity))
            .collect();
        if !no_hit_points.is_empty() {
            error!(
                "Entities with 0 Hit Points cannot start a Long Rest: {:?}",
                no_hit_points
            );
            return Err(RestError::NoHitPoints {
                entities: no_hit_points,
            });
        }
        let too_soon: Vec<Entity> = participants
            .iter()
            .copied()
            .filter(|&entity| long_rest_wait_left(&engine_state.world, entity) > 0.0)
            .collect();
        if !too_soon.is_empty() {
            error!(
                "Entities finished a Long Rest less than 16 hours ago: {:?}",
                too_soon
            );
            return Err(RestError::TooSoon { entities: too_soon });
        }
    }

    let already_resting_entities: Vec<Entity> = participants
        .iter()
        .cloned()
        .filter(|entity| {
            systems::helpers::get_component::<Option<RestKind>>(&engine_state.world, *entity)
                .is_some()
        })
        .collect();
    if !already_resting_entities.is_empty() {
        error!("Entities already resting: {:?}", already_resting_entities);
        return Err(RestError::AlreadyResting {
            entities: already_resting_entities,
        });
    }

    participants.iter().for_each(|&entity| {
        systems::helpers::get_component_mut::<Option<RestKind>>(&mut engine_state.world, entity)
            .replace(*kind);
    });

    let event = Event::new(EventKind::RestStarted {
        kind: *kind,
        participants: participants
            .iter()
            .map(|&entity| EntityIdentifier::from_world(&engine_state.world, entity))
            .collect(),
    });
    engine_state.process_event(event);

    Ok(())
}

pub fn finish_rest(
    engine_state: &mut EngineState,
    participants: Vec<Entity>,
) -> Result<(), RestError> {
    info!("Finishing rest for entities {:?}", participants);

    // Check that all participants are actually resting and of the same kind
    let mut not_resting_entities: Vec<Entity> = Vec::new();
    let mut rest_kinds = HashMap::new();
    for &entity in &participants {
        if let Some(kind) =
            systems::helpers::get_component_mut::<Option<RestKind>>(&mut engine_state.world, entity)
                .take()
        {
            rest_kinds.insert(entity, kind);
        } else {
            not_resting_entities.push(entity);
        }
    }

    if !not_resting_entities.is_empty() {
        error!("Entities not resting: {:?}", not_resting_entities);
        return Err(RestError::NotResting {
            entities: not_resting_entities,
        });
    }

    let first_kind = rest_kinds
        .values()
        .next()
        .expect("At least one participant should be present");

    if rest_kinds.values().any(|kind| kind != first_kind) {
        error!("Entities with different rest kinds: {:#?}", rest_kinds);
        return Err(RestError::DifferentRestKinds {
            entities: rest_kinds,
        });
    }

    let rest_finished = Event::new(EventKind::RestFinished {
        kind: *first_kind,
        participants: participants
            .iter()
            .map(|&entity| EntityIdentifier::from_world(&engine_state.world, entity))
            .collect(),
    });
    let rest_finished_id = rest_finished.id;
    engine_state.process_event(rest_finished);

    on_rest_end(
        engine_state,
        &participants,
        first_kind,
        Some(&rest_finished_id),
    );

    Ok(())
}

fn entities_in_combat(engine_state: &EngineState, participants: &[Entity]) -> Vec<Entity> {
    // Can only rest if no one is in combat
    participants
        .iter()
        .cloned()
        .filter(|entity| systems::combat::is_in_combat(&engine_state, *entity))
        .collect()
}

pub fn on_rest_end(
    engine_state: &mut EngineState,
    participants: &[Entity],
    kind: &RestKind,
    parent: Option<&EventId>,
) {
    for &entity in participants {
        let world = &mut engine_state.world;
        let new_life_state = match kind {
            RestKind::Short => {
                systems::resources::recharge(world, entity, &RechargeRule::Rest(RestKind::Short));
                // Healing comes from the Hit Point Dice spent during the rest,
                // see `systems::health::spend_hit_point_die`
                None
            }

            RestKind::Long => {
                systems::resources::recharge(world, entity, &RechargeRule::Rest(RestKind::Long));
                // The kinds of weapon a hero masters are fixed anew
                systems::mastery::on_long_rest(world, entity);
                // "If your Hit Point maximum was reduced, it returns to normal"
                // (SRD 5.2.1), before the rest heals up to it
                // unless an effect holds it there (the Mummy's curse)
                if !systems::health::holds_hit_point_maximum(world, entity)
                    && let Ok(mut hit_points) = world.get::<&mut HitPoints>(entity)
                {
                    hit_points.restore_max();
                }
                // A swarm, or a creature an effect keeps from it, regains no Hit
                // Points (systems::swarm, systems::health::cant_regain_hit_points)
                let new_life_state = if systems::health::cant_regain_hit_points(world, entity) {
                    None
                } else {
                    systems::health::heal_full(world, entity)
                };
                if let Ok(mut hit_point_dice) = world.get::<&mut HitPointDice>(entity) {
                    hit_point_dice.restore_all();
                }
                // Temporary Hit Points last until spent or a Long Rest ends (SRD 5.2.1)
                if let Ok(mut hit_points) = world.get::<&mut HitPoints>(entity) {
                    hit_points.clear_all_temp();
                }
                // The 16-hour wait before the next Long Rest counts from here. Effects
                // with a duration end as the rest's hours pass, which the caller advances;
                // the SRD ends nothing else at the end of a Long Rest.
                let at_seconds = local_time(world, entity);
                let _ = world.insert_one(entity, LongRestFinished { at_seconds });
                new_life_state
            }
        };

        if let Some(new_state) = new_life_state {
            engine_state.process_event(
                Event::new(EventKind::LifeStateChanged {
                    entity: EntityIdentifier::from_world(&engine_state.world, entity),
                    new_state,
                    actor: None,
                })
                .with_parent(parent),
            );
        }

        // Finishing a Long Rest removes one Exhaustion level (SRD 5.2.1)
        if *kind == RestKind::Long {
            systems::exhaustion::reduce_after_long_rest(engine_state, entity);
            systems::called::on_long_rest(engine_state, entity);
        }

        // An attunement to an item no longer carried ends at the end of any rest
        systems::attunement::on_rest_end(engine_state, entity);

        // Hooks run last so they see the recharged, healed-up creature
        let rest_hooks = systems::effects::effects(&engine_state.world, entity)
            .collect_hooks(|effect| effect.on_rest.as_ref());
        for hook in rest_hooks {
            hook(engine_state, entity, kind);
        }
    }
    // The rest may have healed somebody whole, and healing that wakes nobody logs no event
    systems::injury::settle(engine_state);
}
