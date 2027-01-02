use std::collections::HashSet;

use hecs::{Entity, World};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::{
    components::{
        actions::targeting::EntityFilter,
        d20::{AdvantageAware, AdvantageType, D20CheckDC, D20CheckOutcome, D20CheckResult},
        effects::effect_manager::EffectManager,
        health::life_state::{DEATH_SAVING_THROW_DC, LifeState},
        modifier::{ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        time::{EntityClock, TimeMode, TimeStep, TurnBoundary},
    },
    engine::{
        action_prompt::{ActionPrompt, ActionPromptKind},
        encounter::{Encounter, EncounterId, put_after},
        engine_state::EngineState,
        event::{CallbackResult, EncounterEvent, Event, EventCallback, EventKind, EventScope},
    },
    systems,
};

// TODO: Not sure where this should live
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CombatState {
    #[default]
    OutOfCombat,
    InCombat(EncounterId),
}

impl CombatState {
    pub fn enter_combat(&mut self, encounter_id: EncounterId) {
        *self = CombatState::InCombat(encounter_id);
    }

    pub fn leave_combat(&mut self) {
        *self = CombatState::OutOfCombat;
    }

    pub fn is_in_combat(&self) -> bool {
        matches!(self, CombatState::InCombat(_))
    }
}

/// Used often enough to warrant a helper function
pub fn is_in_combat(engine_state: &EngineState, entity: Entity) -> bool {
    if let Ok(combat_state) = engine_state.world.get::<&CombatState>(entity) {
        combat_state.is_in_combat()
    } else {
        false
    }
}

pub fn start_encounter(
    engine_state: &mut EngineState,
    participants: HashSet<Entity>,
) -> EncounterId {
    start_encounter_with_id(engine_state, participants, EncounterId::new_v4())
}

pub fn start_encounter_with_id(
    engine_state: &mut EngineState,
    participants: HashSet<Entity>,
    encounter_id: EncounterId,
) -> EncounterId {
    start_surprised_encounter_with_id(engine_state, participants, HashSet::new(), encounter_id)
}

pub fn start_surprised_encounter(
    engine_state: &mut EngineState,
    participants: HashSet<Entity>,
    surprised: HashSet<Entity>,
) -> EncounterId {
    start_surprised_encounter_with_id(engine_state, participants, surprised, EncounterId::new_v4())
}

/// Starts an encounter where the `surprised` participants were caught unawares, so they
/// roll Initiative with Disadvantage (SRD 5.2.1 Surprise)
pub fn start_surprised_encounter_with_id(
    engine_state: &mut EngineState,
    participants: HashSet<Entity>,
    surprised: HashSet<Entity>,
    encounter_id: EncounterId,
) -> EncounterId {
    for entity in &participants {
        systems::helpers::get_component_mut::<CombatState>(&mut engine_state.world, *entity)
            .enter_combat(encounter_id);
        systems::time::set_time_mode(
            &mut engine_state.world,
            *entity,
            TimeMode::TurnBased {
                encounter_id: Some(encounter_id),
            },
        );
    }

    engine_state
        .event_log
        .push(Event::encounter_event(EncounterEvent::EncounterStarted(
            encounter_id,
        )));

    let initiative_order = roll_initiative(engine_state, &participants, &surprised);
    let encounter = Encounter::new(encounter_id, participants, initiative_order);
    log_new_round(engine_state, encounter_id, encounter.round());

    // The encounter has to be in the engine state before the first turn starts,
    // otherwise nothing that happens during that turn can find it
    engine_state.encounters.insert(encounter_id, encounter);
    start_turn(engine_state, encounter_id);

    encounter_id
}

fn roll_initiative(
    engine_state: &EngineState,
    participants: &HashSet<Entity>,
    surprised: &HashSet<Entity>,
) -> Vec<(Entity, D20CheckResult)> {
    // Roll in a fixed order rather than HashSet order, so a seeded run gets
    // the same initiative every time (ties also keep this order).
    let mut in_order: Vec<&Entity> = participants.iter().collect();
    in_order.sort();
    // A called creature that acts right after its caller has no roll
    let (mut followers, rollers): (Vec<&Entity>, Vec<&Entity>) = in_order
        .into_iter()
        .partition(|entity| leads_to_a_roll(&engine_state.world, participants, **entity));

    let mut rolls: Vec<(Entity, D20CheckResult)> = rollers
        .into_iter()
        .map(|entity| {
            let mut check =
                crate::components::effects::aura::initiative_check(engine_state, *entity);
            if surprised.contains(entity) {
                check.add_advantage(
                    AdvantageType::Disadvantage,
                    ModifierSource::Custom("Surprised".to_string()),
                );
            }
            let roll = check.roll_hooks(engine_state, *entity);
            (*entity, roll)
        })
        .collect();

    rolls.sort_by_key(|(_, roll)| -roll.total());
    // A follower's caller may be a follower too, and come later in the list
    while !followers.is_empty() {
        let waiting = followers.len();
        followers.retain(
            |follower| match place_after(&engine_state.world, &rolls, **follower) {
                Some(leader) => put_after(&mut rolls, **follower, leader).is_none(),
                None => true,
            },
        );
        if followers.len() == waiting {
            break;
        }
    }
    rolls
}

/// Whether `entity` acts right after a caller, who acts after theirs, and so on to one among the
/// `participants` who rolls. Not if the callers go round in a ring: then each of them rolls
fn leads_to_a_roll(world: &World, participants: &HashSet<Entity>, entity: Entity) -> bool {
    let leader_of = |entity: Entity| {
        systems::called::acts_after(world, entity).filter(|leader| participants.contains(leader))
    };
    let Some(mut leader) = leader_of(entity) else {
        return false;
    };
    for _ in participants {
        match leader_of(leader) {
            Some(next) => leader = next,
            None => return true,
        }
    }
    false
}

/// Whether `entity` acts after `leader`, or after one who does
fn is_led_by(world: &World, entity: Entity, leader: Entity, order: usize) -> bool {
    std::iter::successors(Some(entity), |entity| {
        systems::called::acts_after(world, *entity)
    })
    .take(order + 1)
    .any(|entity| entity == leader)
}

/// Whom a called creature that acts right after its caller comes after in `order`: the last of
/// those who already act after the same caller, with whoever acts after them, or the caller.
/// `None` if it rolls for its place, or its caller has none
fn place_after(
    world: &World,
    order: &[(Entity, D20CheckResult)],
    entity: Entity,
) -> Option<Entity> {
    let leader = systems::called::acts_after(world, entity)?;
    let place = order.iter().position(|(other, _)| *other == leader)?;
    order[place..]
        .iter()
        .map(|(other, _)| *other)
        .take_while(|other| is_led_by(world, *other, leader, order.len()))
        .last()
}

fn log_new_round(engine_state: &mut EngineState, encounter_id: EncounterId, round: usize) {
    engine_state.event_log.push(
        Event::encounter_event(EncounterEvent::NewRound(encounter_id, round))
            .with_scope(EventScope::Encounter(encounter_id)),
    );
}

/// Brings `entity` into a running encounter, e.g. reinforcements arriving
/// mid-fight. It rolls Initiative and takes its turn at its place in the order; a called
/// creature that acts right after its caller takes its place there without a roll.
/// A creature already in combat, in this encounter or another, is left as it is
pub fn join_encounter(engine_state: &mut EngineState, encounter_id: &EncounterId, entity: Entity) {
    let Some(encounter) = engine_state.encounter(encounter_id) else {
        return;
    };
    let after = place_after(&engine_state.world, encounter.initiative_order(), entity);
    if let Some(after) = after {
        join_encounter_after(engine_state, encounter_id, entity, after);
        return;
    }
    if !enter_combat(engine_state, encounter_id, entity) {
        return;
    }
    let roll = crate::components::effects::aura::initiative_check(engine_state, entity)
        .roll_hooks(engine_state, entity);
    engine_state
        .encounter_mut(encounter_id)
        .expect("Inconsistent state: encounter not found")
        .add_participant(entity, roll);
}

/// [`join_encounter`] with no roll: `entity` takes its turns right after `leader`, who has to be
/// in the encounter
pub fn join_encounter_after(
    engine_state: &mut EngineState,
    encounter_id: &EncounterId,
    entity: Entity,
    leader: Entity,
) {
    let led = engine_state
        .encounter(encounter_id)
        .is_some_and(|encounter| {
            let mut order = encounter.initiative_order().iter();
            order.any(|(other, _)| *other == leader)
        });
    if !led || !enter_combat(engine_state, encounter_id, entity) {
        return;
    }
    engine_state
        .encounter_mut(encounter_id)
        .expect("Inconsistent state: encounter not found")
        .add_participant_after(entity, leader);
}

/// Whether `entity` is in the encounter's time now. One in a fight already stays in that
fn enter_combat(
    engine_state: &mut EngineState,
    encounter_id: &EncounterId,
    entity: Entity,
) -> bool {
    if is_in_combat(engine_state, entity) || engine_state.encounter(encounter_id).is_none() {
        return false;
    }
    systems::helpers::get_component_mut::<CombatState>(&mut engine_state.world, entity)
        .enter_combat(*encounter_id);
    systems::time::set_time_mode(
        &mut engine_state.world,
        entity,
        TimeMode::TurnBased {
            encounter_id: Some(*encounter_id),
        },
    );
    true
}

pub fn end_encounter(engine_state: &mut EngineState, encounter_id: &EncounterId) {
    if let Some(encounter) = engine_state.encounters.remove(encounter_id) {
        let participants = encounter.participants(&engine_state.world, &[EntityFilter::All]);
        for entity in participants {
            systems::compelled::on_combat_end(engine_state, entity);
            systems::called::words::on_combat_end(engine_state, entity);
            systems::helpers::get_component_mut::<CombatState>(&mut engine_state.world, entity)
                .leave_combat();
            systems::time::set_time_mode(&mut engine_state.world, entity, TimeMode::RealTime);
            systems::weapon_change::lapse(&mut engine_state.world, entity);
            systems::riding::on_combat_end(&mut engine_state.world, entity);
        }
        engine_state
            .event_log
            .push(Event::encounter_event(EncounterEvent::EncounterEnded(
                *encounter_id,
            )));
    }
}

#[derive(Debug)]
pub enum EndTurnError {
    NotCurrentEntity {
        entity: Entity,
        current_entity: Entity,
    },
    PendingPrompt {
        entity: Entity,
        prompt_for: Entity,
    },
}

pub fn end_turn(engine_state: &mut EngineState, entity: Entity) -> Result<(), EndTurnError> {
    if let Some(scope) = engine_state.scope_for_entity(entity)
        && !scope.pending_events().is_empty()
    {
        warn!(
            "Ending turn for {:?} while there are pending events: {:#?}",
            entity,
            scope.pending_events()
        );
    }

    let Some(encounter) = engine_state.encounter_for_entity(entity) else {
        // TODO: Not in an encounter, should this be an error?
        return Ok(());
    };
    let encounter_id = *encounter.id();

    if entity != encounter.current_entity() {
        return Err(EndTurnError::NotCurrentEntity {
            entity,
            current_entity: encounter.current_entity(),
        });
    }

    settle_open_prompts(engine_state, encounter_id, entity)?;

    advance_time(engine_state, encounter_id, entity, TurnBoundary::End);
    systems::riding::on_turn_end(engine_state, entity);

    // Whatever happened at the boundary might already have moved the turn on,
    // e.g. if the entity got removed from the encounter
    if engine_state
        .encounter(&encounter_id)
        .is_none_or(|encounter| encounter.current_entity() != entity)
    {
        return Ok(());
    }

    // What the end of the turn set off can be reacted to (Cutting Words, a held die). The turn
    // has ended all the same: the next one starts once that is answered
    let scope = engine_state
        .prompts
        .scope_mut(EventScope::Encounter(encounter_id));
    if scope.awaits_reaction() {
        scope.drop_action_prompts();
        if let Some(encounter) = engine_state.encounter_mut(&encounter_id) {
            encounter.mark_turn_ending();
        }
        return Ok(());
    }

    pass_turn(engine_state, encounter_id);

    Ok(())
}

/// Nothing of a turn's end happens while somebody else still has to answer. A reaction `entity`
/// itself left open it declines by ending its turn
fn settle_open_prompts(
    engine_state: &mut EngineState,
    encounter_id: EncounterId,
    entity: Entity,
) -> Result<(), EndTurnError> {
    let scope_id = EventScope::Encounter(encounter_id);
    loop {
        let scope = engine_state.prompts.scope_mut(scope_id);
        let other = scope
            .pending_prompts()
            .iter()
            .flat_map(|prompt| prompt.actors())
            .find(|respondent| *respondent != entity);
        if let Some(prompt_for) = other {
            return Err(EndTurnError::PendingPrompt { entity, prompt_for });
        }
        let own = scope
            .pending_prompts()
            .iter()
            .find_map(|prompt| match &prompt.kind {
                ActionPromptKind::Reactions { event, .. } => Some((prompt.id, event.id)),
                ActionPromptKind::Action { .. } => None,
            });
        let Some((prompt, event)) = own else {
            return Ok(());
        };
        scope.pop_prompt_by_id(&prompt);
        scope.clear_blocker(&event, entity);
        engine_state.resume_pending_events_if_ready(scope_id);
    }
}

/// Passes the turn on in every fight whose turn ended with a reaction still to come, once no
/// reaction is left
pub(crate) fn finish_ending_turns(engine_state: &mut EngineState) {
    let over: Vec<EncounterId> = engine_state
        .encounters
        .values()
        .filter(|encounter| encounter.is_turn_ending())
        .map(|encounter| *encounter.id())
        .collect();
    for encounter_id in over {
        let scope = engine_state
            .prompts
            .scope_mut(EventScope::Encounter(encounter_id));
        if !scope.awaits_reaction() {
            pass_turn(engine_state, encounter_id);
        }
    }
}

fn pass_turn(engine_state: &mut EngineState, encounter_id: EncounterId) {
    advance_turn(engine_state, encounter_id);
    start_turn(engine_state, encounter_id);
}

/// Hands the turn to the next participant, without starting it
fn advance_turn(engine_state: &mut EngineState, encounter_id: EncounterId) {
    engine_state
        .prompts
        .scope_mut(EventScope::Encounter(encounter_id))
        .clear_prompts();

    let encounter = engine_state
        .encounter_mut(&encounter_id)
        .expect("Inconsistent state: encounter not found");

    if encounter.advance_turn() {
        let round = encounter.round();
        log_new_round(engine_state, encounter_id, round);
    }
}

fn start_turn(engine_state: &mut EngineState, encounter_id: EncounterId) {
    let current_entity = current_entity(engine_state, encounter_id);

    // A mount has had its turn with its rider's
    if systems::riding::skips_turn(engine_state, current_entity) {
        pass_turn(engine_state, encounter_id);
        return;
    }

    advance_time(
        engine_state,
        encounter_id,
        current_entity,
        TurnBoundary::Start,
    );
    systems::riding::on_turn_start(engine_state, current_entity);

    if should_skip_turn(engine_state, current_entity) {
        // TODO: EndTurnError?
        end_turn(engine_state, current_entity);
        return;
    }

    engine_state
        .prompts
        .scope_mut(EventScope::Encounter(encounter_id))
        .queue_prompt(
            ActionPrompt::new(ActionPromptKind::Action {
                actor: current_entity,
            }),
            false,
        );
}

fn current_entity(engine_state: &EngineState, encounter_id: EncounterId) -> Entity {
    engine_state
        .encounter(&encounter_id)
        .expect("Inconsistent state: encounter not found")
        .current_entity()
}

/// The start or the end of the turn a creature has on another's, for everybody in its fight
pub(crate) fn advance_time_for(
    engine_state: &mut EngineState,
    entity: Entity,
    boundary: TurnBoundary,
) {
    let fight = engine_state
        .encounter_for_entity(entity)
        .map(|encounter| *encounter.id());
    if let Some(fight) = fight {
        advance_time(engine_state, fight, entity, boundary);
    }
}

/// The start or the end of `current_entity`'s turn, for everybody
fn advance_time(
    engine_state: &mut EngineState,
    encounter_id: EncounterId,
    current_entity: Entity,
    boundary: TurnBoundary,
) {
    let encounter = engine_state
        .encounter(&encounter_id)
        .expect("Inconsistent state: encounter not found");

    // The creature whose turn it is comes first: what its turn does through an effect on another
    // (Phantasmal Force) is done before that effect counts the turn
    let mut participants = encounter.participants(&engine_state.world, &[EntityFilter::All]);
    participants.sort_by_key(|entity| *entity != current_entity);
    let time_step = TimeStep::TurnBoundary {
        entity: current_entity,
        boundary,
    };
    // What each participant's boundary hooks lay (a turn-start aura's fear on
    // any creature) starts counting at the next boundary, not this one
    let existing = systems::time::effect_instances(&engine_state.world);
    for entity in &participants {
        systems::time::advance_time_of_existing(engine_state, *entity, time_step, &existing);
    }

    // An effect that lasts until a participant's turn can be on a creature
    // outside the encounter, e.g. an ally it helped before the fight, so their
    // effects see the boundary too. A creature in real time already counts the
    // time down as it passes, so only the ones whose time passes in turns
    let outsiders: Vec<Entity> = engine_state
        .world
        .query::<(Entity, (&EffectManager, &EntityClock))>()
        .iter()
        .filter(|(entity, (_, clock))| {
            !participants.contains(entity) && clock.mode() != TimeMode::RealTime
        })
        .map(|(entity, _)| entity)
        .collect();
    for entity in outsiders {
        systems::effects::effects_mut(&mut engine_state.world, entity)
            .advance_time_of(time_step, &existing);
    }
}

// TODO: Some of this feels like it should belong somewhere else?
fn should_skip_turn(engine_state: &mut EngineState, current_entity: Entity) -> bool {
    let is_unconscious = matches!(
        *systems::helpers::get_component::<LifeState>(&engine_state.world, current_entity),
        LifeState::Unconscious(_)
    );

    if is_unconscious {
        let death_saving_throw_event = systems::d20::check(
            engine_state,
            current_entity,
            &D20CheckDC::SavingThrow {
                saving_throw: SavingThrowKind::Death,
                dc: ModifierMap::from(
                    ModifierSource::Custom("Death Saving Throw".to_string()),
                    DEATH_SAVING_THROW_DC as i32,
                )
                .evaluate(),
            },
        );

        engine_state.process_event_with_response_callback(
            death_saving_throw_event,
            EventCallback::new({
                move |engine_state, event, _source| match &event.kind {
                    EventKind::D20CheckResolved {
                        actor,
                        result,
                        dc: _,
                    } => {
                        // A natural 20: the creature regains 1 Hit Point instead of
                        // counting a success (SRD 5.2.1, Death Saving Throws)
                        if matches!(result.outcome, Some(D20CheckOutcome::CriticalSuccess))
                            && let Some(new_state) =
                                systems::health::heal(&mut engine_state.world, actor.id(), 1)
                        {
                            return CallbackResult::Event(Event::new(
                                EventKind::LifeStateChanged {
                                    entity: actor.clone(),
                                    new_state,
                                    actor: None,
                                },
                            ));
                        }

                        let life_state = systems::helpers::get_component_mut::<LifeState>(
                            &mut engine_state.world,
                            actor.id(),
                        );

                        if let LifeState::Unconscious(ref mut death_saving_throws) = *life_state {
                            death_saving_throws.update(result);

                            let next_state = death_saving_throws.next_state();

                            if next_state != *life_state {
                                *life_state = next_state;

                                CallbackResult::Event(
                                    Event::new(EventKind::LifeStateChanged {
                                        entity: actor.clone(),
                                        new_state: next_state,
                                        actor: None,
                                    })
                                    .with_parent(Some(&event.id)),
                                )
                            } else {
                                CallbackResult::None
                            }
                        } else {
                            CallbackResult::None
                        }
                    }
                    _ => panic!("Expected D20CheckResolved event"),
                }
            }),
        );

        // A natural 20 wakes the creature at the start of its turn, so it takes the turn
        if !matches!(
            *systems::helpers::get_component::<LifeState>(&engine_state.world, current_entity),
            LifeState::Normal
        ) {
            return true;
        }
    }

    if matches!(
        *systems::helpers::get_component::<LifeState>(&engine_state.world, current_entity),
        LifeState::Normal
    ) {
        // What compels it is resisted all the same: the save is no action. Nor is a walk
        return systems::resources::can_act(&engine_state.world, current_entity).is_err()
            && systems::compelled::owes_resist(engine_state, current_entity).is_none()
            && !may_walk(engine_state, current_entity);
    }

    // Normal / other states => decide if they can act
    true
}

/// Whether a creature that can't act still has somewhere to go. Incapacitated takes the action, the
/// Bonus Action and the Reaction and leaves the Speed (SRD 5.2.1, Rules Glossary): a Stunned hero
/// may stagger off, one Paralyzed, Petrified or Unconscious has a Speed of 0. A turned Undead only
/// goes away from the Cleric.
fn may_walk(engine_state: &EngineState, entity: Entity) -> bool {
    let turned = systems::turn_undead::turned();
    if systems::effects::has_effect(engine_state, entity, &turned) {
        return systems::turn_undead::flight_goal(engine_state, entity).is_some();
    }
    systems::movement::speed(engine_state, entity).can_move()
        && !systems::compelled::held_in_place(engine_state, entity)
}

pub fn remove_participant(
    engine_state: &mut EngineState,
    encounter_id: EncounterId,
    entity: Entity,
) {
    let Some(encounter) = engine_state.encounter(&encounter_id) else {
        return;
    };

    // If the current participant is removed make sure their turn actually ends
    // and is advanced to the next participant
    let was_current = encounter.current_entity() == entity;
    let next_entity = encounter.next_in_initiative(entity);

    // If the current participant is removed, effect lifetimes keyed on their turn
    // will never fire.
    // As a little trick, we therefore hand over the lifetimes to the next participant
    // in the encounter, which allows the effect lifetimes to continue progressing
    // as before, even though the original participant is no longer active.
    if let Some(next_entity) = next_entity {
        handover_lifetimes(
            engine_state,
            encounter_id,
            entity,
            TurnBoundary::End,
            next_entity,
        );
    }

    if was_current {
        advance_turn(engine_state, encounter_id);
    }

    let encounter = engine_state
        .encounter_mut(&encounter_id)
        .expect("Inconsistent state: encounter not found");
    encounter.remove_participant(entity);
    // The fight is over for the one that leaves it
    systems::compelled::on_combat_end(engine_state, entity);
    systems::called::words::on_combat_end(engine_state, entity);
    systems::riding::on_combat_end(&mut engine_state.world, entity);

    let encounter = engine_state
        .encounter(&encounter_id)
        .expect("Inconsistent state: encounter not found");

    if encounter.is_empty() {
        end_encounter(engine_state, &encounter_id);
        return;
    }

    if was_current {
        start_turn(engine_state, encounter_id);
    }

    if let Some(next_entity) = next_entity {
        handover_lifetimes(
            engine_state,
            encounter_id,
            entity,
            TurnBoundary::Start,
            next_entity,
        );
    }
}

fn handover_lifetimes(
    engine_state: &mut EngineState,
    encounter_id: EncounterId,
    from: Entity,
    boundary: TurnBoundary,
    to: Entity,
) {
    let Some(encounter) = engine_state.encounter(&encounter_id) else {
        return;
    };
    // `from` may already be gone from the world (despawned) but not yet from the encounter
    for participant in encounter.participants(&engine_state.world, &[EntityFilter::All]) {
        if participant != from {
            systems::effects::effects_mut(&mut engine_state.world, participant)
                .handover_lifetimes(from, boundary, to);
        }
    }
}
