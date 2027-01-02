use std::collections::{HashMap, HashSet};

use hecs::{Entity, NoSuchEntity, World};
use parry3d::{na::Point3, shape::Ball};
use tracing::{debug, info, warn};
use uom::si::{f32::Length, length::meter};

use crate::{
    components::{
        actions::targeting::EntityFilter,
        activity::{Activity, ActivityError, ActivityState},
        d20::{D20CheckDC, D20CheckResult},
        effects::effect_manager::EffectManager,
        health::life_state::LifeState,
        id::{EntityIdentifier, Name},
        items::charges::ItemCharges,
        scratchpad::Scratchpad,
        spells::spellbook::Spellbook,
        vision::LightLevel,
    },
    engine::{
        action_prompt::{
            ActionData, ActionDecision, ActionDecisionKind, ActionError, ActionPrompt,
            ActionPromptId, ActionPromptKind,
        },
        encounter::{Encounter, EncounterId},
        entity_census::EntityCensus,
        event::{
            Event, EventCallback, EventDispatcher, EventFilter, EventKind, EventListener, EventLog,
            EventScope, ListenerSource,
        },
        geometry::WorldGeometry,
        prompt::{PendingEvent, PromptManager, PromptScope},
        session::Session,
    },
    systems::{self, actions::ActionUsabilityError, combat::CombatState, movement::MovementError},
};

// TODO: WorldState instead?
pub struct EngineState {
    pub world: World,
    pub geometry: WorldGeometry,

    pub encounters: HashMap<EncounterId, Encounter>,
    pub prompts: PromptManager,
    pub event_log: EventLog,
    pub event_dispatcher: EventDispatcher,
    pub entity_census: EntityCensus,
    /// The light where the creatures are, before any light they carry (SRD 5.2.1,
    /// "Vision and Light"); Bright unless the place says otherwise
    pub ambient_light: LightLevel,
    /// The charges spent of each item, for the whole game (`systems::charges`)
    pub item_charges: ItemCharges,

    pub session: Session,
}

impl EngineState {
    pub fn new(geometry: WorldGeometry) -> Self {
        Self {
            world: World::new(),
            geometry,
            encounters: HashMap::new(),
            prompts: PromptManager::default(),
            event_log: EventLog::new(),
            event_dispatcher: EventDispatcher::new(),
            entity_census: EntityCensus::default(),
            ambient_light: LightLevel::default(),
            item_charges: ItemCharges::default(),
            session: Session::default(),
        }
    }

    pub fn entity_name(&self, identifier: &EntityIdentifier) -> Name {
        self.entity_census.name(&self.world, identifier)
    }

    pub fn encounter(&self, encounter_id: &EncounterId) -> Option<&Encounter> {
        self.encounters.get(encounter_id)
    }

    pub fn encounter_mut(&mut self, encounter_id: &EncounterId) -> Option<&mut Encounter> {
        self.encounters.get_mut(encounter_id)
    }

    pub fn encounter_for_entity(&self, entity: Entity) -> Option<&Encounter> {
        match &*systems::helpers::get_component::<CombatState>(&self.world, entity) {
            CombatState::InCombat(encounter_id) => self.encounters.get(encounter_id),
            _ => None,
        }
    }

    /// Whether it is `entity`'s turn. Outside combat there are no turns, so this is
    /// always true.
    pub fn is_turn_of(&self, entity: Entity) -> bool {
        self.encounter_for_entity(entity)
            .is_none_or(|encounter| encounter.current_entity() == entity)
    }

    /// Marks a once-per-turn feature (keyed by `key`, e.g. a feat ID) as used by
    /// `entity` on the current turn. Returns true if it had not been used yet this
    /// turn, false if it had. Outside combat there are no turns, so this always
    /// returns true and records nothing.
    ///
    /// Takes `&self` so read-only hooks (e.g. damage roll hooks) can call it; the
    /// mark is kept in the entity's [`Scratchpad`].
    pub fn use_once_per_turn(&self, entity: Entity, key: &str) -> bool {
        let Some(encounter) = self.encounter_for_entity(entity) else {
            return true;
        };
        let turn = format!(
            "{}:{}:{}",
            encounter.id(),
            encounter.round(),
            encounter.current_entity().to_bits()
        );

        let Ok(mut scratchpad) = self.world.get::<&mut Scratchpad>(entity) else {
            warn!("Entity {entity:?} has no scratchpad to track once-per-turn uses");
            return true;
        };
        let scratch_key = format!("once_per_turn.{key}");
        if scratchpad.get::<String>(&scratch_key) == Some(&turn) {
            return false;
        }
        scratchpad.insert(scratch_key, turn);
        true
    }

    /// Whether [`Self::use_once_per_turn`] was called with `key` in the current turn, without
    /// using it; always `false` out of a fight
    pub fn used_this_turn(&self, entity: Entity, key: &str) -> bool {
        let Some(encounter) = self.encounter_for_entity(entity) else {
            return false;
        };
        let turn = format!(
            "{}:{}:{}",
            encounter.id(),
            encounter.round(),
            encounter.current_entity().to_bits()
        );
        self.world
            .get::<&Scratchpad>(entity)
            .is_ok_and(|scratchpad| {
                scratchpad.get::<String>(&format!("once_per_turn.{key}")) == Some(&turn)
            })
    }

    pub fn submit_activity(&mut self, activity: Activity) -> Result<(), ActivityError> {
        if let Activity::Act { action: decision }
        | Activity::MoveAndAct {
            action: decision, ..
        } = &activity
            && let ActionDecisionKind::Action { action } = &decision.kind
        {
            // Before a step is walked to where the action can be taken
            systems::compelled::may_say(
                &action.action_id,
                action.variant.as_ref(),
                action.words.as_deref(),
            )
            .map_err(|error| ActionError::Usability(ActionUsabilityError::Words(error)))?;
        }
        match activity {
            Activity::Move { entity, goal } => {
                self.submit_movement(entity, goal, None)?;
            }
            Activity::Act { action } => {
                self.submit_decision(action)?;
            }
            Activity::MoveAndAct { goal, action } => {
                self.submit_movement(action.actor(), goal, Some(action))?;
            }
        }
        Ok(())
    }

    fn submit_movement(
        &mut self,
        entity: Entity,
        goal: Point3<f32>,
        action: Option<ActionDecision>,
    ) -> Result<(), MovementError> {
        if !systems::health::is_alive(&self.world, entity) {
            return Err(MovementError::NotAlive);
        }

        if let Some(encounter) = self.encounter_for_entity(entity)
            && encounter.current_entity() != entity
        {
            return Err(MovementError::NotYourTurn);
        }

        info!("Submitting movement for {:?} to goal {:?}", entity, goal);

        let path = systems::movement::walk(self, entity, &goal)?;

        // A rider goes on the mount, and the mount is the one that moves
        let entity = systems::riding::mover(&self.world, entity);
        if systems::movement::speed(self, entity).remaining_movement() <= Length::new::<meter>(0.0)
        {
            return Err(MovementError::InsufficientSpeed);
        }

        systems::helpers::get_component_mut::<ActivityState>(&mut self.world, entity)
            .set_moving(path.taken_path, action);

        Ok(())
    }

    pub(crate) fn scope_id_for_entity(&self, entity: Entity) -> EventScope {
        match *systems::helpers::get_component::<CombatState>(&self.world, entity) {
            CombatState::InCombat(encounter_id) => EventScope::Encounter(encounter_id),
            CombatState::OutOfCombat => EventScope::Global,
        }
    }

    pub fn scope_for_entity(&self, entity: Entity) -> Option<&PromptScope> {
        let scope = self.scope_id_for_entity(entity);
        self.prompts.scope(&scope)
    }

    pub fn scope_for_entity_mut(&mut self, entity: Entity) -> &mut PromptScope {
        let scope = self.scope_id_for_entity(entity);
        self.prompts.scope_mut(scope)
    }

    pub fn next_prompt(&self, scope: EventScope) -> Option<&ActionPrompt> {
        self.prompts.scope(&scope).and_then(|s| s.next_prompt())
    }

    pub fn next_promt_encounter(&self, encounter_id: &EncounterId) -> Option<&ActionPrompt> {
        self.next_prompt(EventScope::Encounter(*encounter_id))
    }

    pub fn next_prompt_entity(&self, entity: Entity) -> Option<&ActionPrompt> {
        self.next_prompt(self.scope_id_for_entity(entity))
    }

    pub(crate) fn submit_decision(&mut self, decision: ActionDecision) -> Result<(), ActionError> {
        // Check if the action or reaction is even valid before proceeding
        match &decision.kind {
            ActionDecisionKind::Action { action } => {
                self.validate_action(action)?;
                self.initiate_action(action)?;
            }

            ActionDecisionKind::Reaction { choice, .. } => {
                if let Some(choice) = choice {
                    self.validate_action(choice)?;
                    self.initiate_action(choice)?;
                    systems::actions::reaction_usable(
                        &self,
                        decision.actor(),
                        choice.trigger_event.as_ref(),
                    )
                    .map_err(|e| ActionError::Usability(ActionUsabilityError::ReactionError(e)))?;
                }
            }
        }

        let scope = self.scope_id_for_entity(decision.actor());

        let prompt_id = self.validate_against_prompt(decision, scope)?;

        self.try_process_prompt_decisions(scope, prompt_id)
    }

    fn validate_against_prompt(
        &mut self,
        mut decision: ActionDecision,
        scope_id: EventScope,
    ) -> Result<ActionPromptId, ActionError> {
        let scope = self.prompts.scope_mut(scope_id);

        // Ensure there is a prompt to respond to; lazily create one for Global.
        if scope
            .pending_prompts()
            .iter()
            .all(|p| p.id != decision.response_to)
        {
            if matches!(scope_id, EventScope::Global) {
                // "Open world" behavior, allow ad-hoc Action prompts.
                scope.queue_prompt(
                    ActionPrompt::new(ActionPromptKind::Action {
                        actor: decision.actor(),
                    }),
                    false,
                );
                decision.response_to = scope.pending_prompts().back().unwrap().id;
            } else {
                // In encounter scope, a missing prompt is a hard error.
                return Err(ActionError::MissingPrompt {
                    decision: decision.clone(),
                    prompts: scope.pending_prompts().iter().cloned().collect(),
                });
            }
        }

        // Validate against the found prompt.
        let prompt = scope
            .find_prompt(&decision.response_to)
            .expect("Prompt must exist at this point");

        // TODO: If the prompt validation failed in global scope, and we've just
        // added a prompt, should we remove it again?
        prompt.is_valid_decision(&decision)?;

        let id = prompt.id;

        scope.record_decision(decision);

        Ok(id)
    }

    fn try_process_prompt_decisions(
        &mut self,
        scope_id: EventScope,
        prompt_id: ActionPromptId,
    ) -> Result<(), ActionError> {
        let scope = self.prompts.scope_mut(scope_id);

        if !scope.all_actors_submitted(&prompt_id) {
            return Ok(());
        }

        let decisions = scope
            .take_decisions_for_prompt(&prompt_id)
            .ok_or_else(|| panic!("Decisions not found for prompt id {:?}", prompt_id))?;

        // Convert decisions -> actions/reactions and execute
        for (entity, decision) in &decisions {
            match &decision.kind {
                ActionDecisionKind::Action { action } => {
                    self.process_event_scoped(
                        scope_id,
                        Event::new(EventKind::ActionRequested {
                            action: action.clone(),
                        }),
                    );
                }

                ActionDecisionKind::Reaction {
                    event,
                    reactor,
                    choice,
                } => {
                    self.event_log.record_reaction(event.clone(), *reactor);

                    // Declined, reactor is no longer a blocker on the pending event
                    let Some(reaction_data) = choice else {
                        debug!(
                            "Clearing blocker for {:?} on prompt {:?} (reaction declined)",
                            entity, prompt_id
                        );
                        self.prompts
                            .scope_mut(scope_id)
                            .clear_blocker(&event, *entity);
                        continue;
                    };

                    self.process_event_scoped(
                        scope_id,
                        Event::new(EventKind::ActionRequested {
                            action: reaction_data.clone(),
                        }),
                    );
                }
            }
        }

        // Pop prompt & clear decisions
        {
            let scope = self.prompts.scope_mut(scope_id);
            scope.pop_prompt_by_id(&prompt_id);
        }

        // If we are in encounter scope, validate the next prompt (reactions may prune options)
        self.validate_or_refill_prompt_queue(scope_id);

        // If no reactions are pending, resume paused events.
        self.resume_pending_events_if_ready(scope_id);

        systems::combat::finish_ending_turns(self);

        Ok(())
    }

    pub fn process_event(&mut self, event: Event) {
        if let Some(actor) = event.actor() {
            self.process_event_scoped(self.scope_id_for_entity(actor), event)
        } else {
            panic!("Cannot process event without actor: {:#?}", event);
        }
    }

    pub(crate) fn process_event_scoped(&mut self, scope_id: EventScope, event: Event) {
        let mut event = event.with_scope(scope_id);
        // Out of a fight a held die joins its holder's failed D20 Test before the
        // test is logged; nobody is asked
        systems::held_die::roll_out_of_fight(self, &mut event);
        self.event_log.push(event.clone());

        let triggerd_listeners = self.event_dispatcher.dispatch(&event);
        for listener_id in &triggerd_listeners {
            if let Some(listener) = self.event_dispatcher.get_listener(listener_id) {
                let callback = listener.callback.clone();
                callback.run(self, &event, &listener.source.clone());
            }
            if let Some(listener) = self.event_dispatcher.get_listener(listener_id)
                && listener.one_shot
            {
                self.event_dispatcher.remove_listener_by_id(listener_id);
            }
        }

        // Invisibility ends after its creature's attack roll, damage or spell
        systems::invisible::on_event(self, &event);
        // Shillelagh ends once its weapon is let go
        systems::cantrips::on_event(self, &event);
        // Magic Weapon ends with its weapon let go, and so does the metal's heat
        systems::enchanted_items::on_event(self, &event);
        // Divine Sense ends on an Incapacitated Paladin
        systems::channel_divinity::end_sense(self);
        // A grapple ends once its grappler can't hold on (Incapacitated, at 0 Hit
        // Points, dead, gone) or is out of its range, whatever event did that
        systems::grapple::end_broken_grapples(self);
        // So does a Frightened condition whose source is dead or gone
        systems::frightened::end_orphaned(self);
        // And a Charmed condition whose charmer is
        systems::charmed::end_orphaned(self);
        systems::compelled::end_orphaned(self);
        // A Warding Bond ends when its caster is down or the two are too far apart
        systems::warding_bond::settle(self);
        // A creature at 0 Hit Points has the Unconscious condition, and one up
        // again no longer has it
        systems::unconscious::settle(self);
        // One knocked out comes to with any Hit Points it regains
        systems::knock_out::settle(self);
        // An injury ends on a creature healed to its Hit Point maximum
        systems::injury::settle(self);
        // A Beast's form ends on a creature Incapacitated (Unconscious included) or
        // dead, and an earlier form ends when another is taken
        crate::components::effects::form::settle(self);

        // Reaction window
        if let Some(actor) = event.actor()
            && let Some(reaction_options) = self.collect_reactions(actor, &event)
        {
            // Announce and prompt. The set of potential reactors is exactly the
            // initial `blocked_by`: each reactor stays on the event until their
            // decision resolves (cleared if decline / instant) or their chosen
            // reaction activity completes.
            let blocked_by: HashSet<Entity> = reaction_options.keys().copied().collect();
            let scope = self.prompts.scope_mut(scope_id);
            scope.queue_prompt(
                ActionPrompt::new(ActionPromptKind::Reactions {
                    event: event.clone(),
                    options: reaction_options,
                }),
                true,
            );

            scope.queue_pending_event(PendingEvent::new(event, blocked_by), true);

            return;
        }

        // No reaction window -> advance now
        self.advance_event(event, false);
    }

    fn validate_or_refill_prompt_queue(&mut self, scope_id: EventScope) {
        let new_options = if let Some(scope) = self.prompts.scope(&scope_id)
            && let Some(front) = scope.next_prompt()
        {
            match &front.kind {
                ActionPromptKind::Reactions { event, options } => {
                    let mut new_options = HashMap::new();
                    for reactor in options.keys() {
                        let reactions = systems::actions::available_reactions_to_event(
                            self,
                            *reactor,
                            event,
                            &[],
                        );
                        if !reactions.is_empty() {
                            new_options.insert(*reactor, reactions);
                        }
                    }
                    Some(new_options)
                }
                ActionPromptKind::Action { .. } => None,
            }
        } else {
            None
        };

        let scope = self.prompts.scope_mut(scope_id);

        if let Some(new_options) = new_options {
            if new_options.is_empty() {
                // No valid reactions remain; clear the prompt to skip the reaction window.
                scope.pop_prompt();
            } else {
                // Update the prompt with the new options.
                if let Some(front) = scope.next_prompt_mut()
                    && let ActionPromptKind::Reactions { options, .. } = &mut front.kind
                {
                    *options = new_options;
                }
            }
        }

        match scope_id {
            EventScope::Global => { /* don't auto-refill */ }
            EventScope::Encounter(encounter_id) => {
                let encounter = self
                    .encounters
                    .get(&encounter_id)
                    .expect("Inconsistent state: encounter not found");
                let current_entity = encounter.current_entity();

                if scope.pending_prompts().is_empty() && !encounter.is_turn_ending() {
                    scope.queue_prompt(
                        ActionPrompt::new(ActionPromptKind::Action {
                            actor: current_entity,
                        }),
                        false,
                    );
                }
            }
        }
    }

    pub(crate) fn resume_pending_events_if_ready(&mut self, scope: EventScope) {
        let Some(pending_event) = self.prompts.scope_mut(scope).pop_front_if_ready() else {
            return;
        };

        if pending_event.canceled {
            // If the pending event was canceled, and there's more pending events
            // in the queue, the next event might have been waiting for the actor
            // of the canceled event to unblock it, in which case we should remove
            // the actor manually from the next pending event.
            if let Some(next_pending) = self
                .prompts
                .scope_mut(scope)
                .pending_events_mut()
                .front_mut()
                && let Some(actor) = pending_event.event.actor()
            {
                debug!(
                    "Removing actor {:?} from blocked_by of next pending event {:?}",
                    actor, next_pending.event.id
                );
                next_pending.blocked_by.remove(&actor);
            }

            self.resume_pending_events_if_ready(scope);
            return;
        }

        let event = pending_event.event;

        debug!("Resuming pending event: {:?}", event.id);

        self.advance_event(event, true);

        // The event advance may have delivered results the waiting
        // executions were parked on; drive them forward
        systems::actions::resume_waiting_executions(self, scope);
    }

    fn collect_reactions(
        &mut self,
        actor: Entity,
        event: &Event,
    ) -> Option<HashMap<Entity, Vec<ActionData>>> {
        let reactors = self.get_potential_reactors(actor);

        info!(
            "Collecting reactions to event {:?} from reactors: {:?}",
            event.id, reactors
        );

        let mut reaction_options = HashMap::new();

        for reactor in &reactors {
            if self.event_log.has_reacted(&event.id, reactor) {
                continue;
            }

            let reactions =
                systems::actions::available_reactions_to_event(self, *reactor, event, &[]);

            if !reactions.is_empty() {
                reaction_options.insert(*reactor, reactions);
            }
        }

        if reaction_options.is_empty() {
            info!("No reaction options available for event {:?}", event.id);
            None
        } else {
            info!(
                "Found reactors for event {:?}: {:?}",
                event.id,
                reaction_options.keys()
            );
            Some(reaction_options)
        }
    }

    pub fn get_potential_reactors(&self, actor: Entity) -> Vec<Entity> {
        // If in combat, only consider participants. Otherwise, consider all entities
        // that are nearby
        if let Some(encounter) = self.encounter_for_entity(actor) {
            return encounter.participants(&self.world, &[EntityFilter::not_dead()]);
        } else if let Some(shape) = systems::geometry::get_shape(&self.world, actor) {
            return systems::geometry::entities_in_shape(
                &self.world,
                // TODO: Not entirely sure what the right shape is here
                &Ball { radius: 100.0 },
                &shape.transform,
                &[EntityFilter::Creatures],
                Some(actor),
            );
        } else {
            Vec::new()
        }
    }

    // TODO: This is really just a wrapper, not sure if it's necessary?
    pub fn validate_action(&self, action: &ActionData) -> Result<(), ActionError> {
        systems::actions::action_usable_on_targets(
            self,
            action.actor.id(),
            &action.action_id,
            action.variant.as_ref(),
            &action.context,
            &action.resource_cost,
            &action.targets,
            &[],
        )
        .map_err(ActionError::Usability)?;

        Ok(())
    }

    /// Whether an attack that follows another (the Cleave mastery's, Chromatic Orb's leap) can be
    /// made as it stands: it is the engine's, not one of the creature's known actions, and costs
    /// nothing
    pub(crate) fn validate_follow_up(&self, action: &ActionData) -> Result<(), ActionError> {
        systems::actions::action_usable_on_targets(
            self,
            action.actor.id(),
            &action.action_id,
            action.variant.as_ref(),
            &action.context,
            &action.resource_cost,
            &action.targets,
            &[systems::actions::ActionUsabilityCheck::ActionKnown],
        )
        .map_err(ActionError::Usability)
    }

    // TODO: This had to be moved out of validate_action to make it take a non-mut ref
    pub fn initiate_action(&mut self, action: &ActionData) -> Result<(), ActionError> {
        systems::resources::spend(&mut self.world, action.actor.id(), &action.resource_cost)
            .map_err(ActionError::Resource)?;
        systems::called::familiar::deliver(self, action);

        systems::spells::break_concentration_if_spell(self, action);

        Ok(())
    }

    // TODO: I guess this is where the event actually "does" something? New name?
    // TODO: Maybe this function should live in the events
    /// What a check is made against once the reactions to its roll are over: an attack's Armor
    /// Class is worked out again, in case one of them changed it
    fn dc_after_reactions(&self, result: &D20CheckResult, dc: &D20CheckDC) -> D20CheckDC {
        // TODO: Do we ever need to recalculate DCs for saving throws or skills?
        let D20CheckDC::AttackRoll {
            target,
            source,
            armor_class: against,
        } = dc
        else {
            return dc.clone();
        };
        // An attack on a web is made against the web's
        let armor_class = result
            .check
            .action()
            .and_then(|action| {
                crate::components::effects::web::armor_class(&self.world, action, target.id())
            })
            .unwrap_or_else(|| {
                systems::loadout::armor_class(self, target.id()).with_reactions(against)
            });
        D20CheckDC::AttackRoll {
            target: target.clone(),
            source: *source,
            armor_class,
        }
    }

    fn advance_event(&mut self, event: Event, process_pending_events: bool) {
        match &event.kind {
            EventKind::ActionRequested { action } => {
                systems::actions::perform_action(self, action);
            }

            EventKind::ActionResult { result, actor, .. } => {
                systems::called::on_action_result(self, actor.as_ref(), result);
                if let Some(action) = self.event_log.action_behind(&event)
                    // An attack on a web hits the web, not the creature it holds:
                    // what a hit does to a creature (a rider's grapple or mark,
                    // Adhesive) has no creature to befall
                    && !crate::components::effects::web::attacks_web(&action.action_id)
                {
                    let action = action.clone();
                    let hooks = systems::effects::effects(&self.world, action.actor.id())
                        .collect_hooks(|effect| effect.on_action_result.as_ref());
                    for hook in hooks {
                        hook(self, &action, result);
                    }
                    // A melee hit on an adhesive creature sticks the attacker
                    crate::components::effects::adhesive::on_hit(self, &action, result);
                    // One on a creature that burns whoever touches it hurts the attacker
                    crate::components::effects::contact_damage::on_hit(self, &action, result);
                    // A hero's weapon mastery property
                    systems::mastery::on_action_result(self, &action, result, &event.id);
                    // A Warlock's Repelling Blast
                    systems::invocations::on_action_result(self, &action, result);
                    // Chromatic Orb's leap
                    systems::chromatic_orb::on_action_result(self, &action, result, &event.id);
                    // A weapon that touched a corrosive creature, last: it may be gone
                    systems::wear::on_hit(self, &action, result);
                    // Whoever it slew may rise one day
                    crate::components::effects::rises::on_action_result(self, &action, result);
                }

                for new_state in result.new_life_states() {
                    self.process_event(
                        Event::new(EventKind::LifeStateChanged {
                            entity: result.target.clone(),
                            new_state,
                            actor: actor.clone(),
                        })
                        .with_parent(Some(&event.id)),
                    );
                }
            }

            EventKind::LifeStateChanged {
                entity,
                new_state: LifeState::Dead,
                ..
            } => {
                systems::experience::award_for_defeat(self, entity.id(), &event.id);
            }

            EventKind::D20CheckPerformed { actor, result, dc } => {
                let dc = self.dc_after_reactions(result, dc);
                // A hit may strike one of Mirror Image's duplicates instead
                let result = systems::mirror_image::divert(self, actor.id(), result, &dc)
                    .unwrap_or_else(|| result.clone());

                self.process_event_scoped(
                    self.scope_id_for_entity(actor.id()),
                    Event::new(EventKind::D20CheckResolved {
                        actor: actor.clone(),
                        result,
                        dc,
                    })
                    .as_response_to(event.id)
                    .with_parent(event.parent.as_ref()),
                );
            }

            EventKind::DamageRollPerformed { actor, result } => {
                self.process_event_scoped(
                    self.scope_id_for_entity(actor.id()),
                    Event::new(EventKind::DamageRollResolved {
                        actor: actor.clone(),
                        result: result.clone(),
                    })
                    .as_response_to(event.id)
                    .with_parent(event.parent.as_ref()),
                );
            }

            _ => {} // No follow-up event
        }

        if process_pending_events {
            self.resume_pending_events_if_ready(
                self.scope_id_for_entity(
                    event
                        .actor()
                        .expect("Event must have an actor to resume pending events"),
                ),
            );
        }
    }

    pub fn process_event_with_response_callback(&mut self, event: Event, callback: EventCallback) {
        if let Some(actor) = event.actor() {
            self.event_dispatcher.register_listener(EventListener::new(
                EventFilter::response_to_event_id(event.id),
                callback,
                ListenerSource::EventResponse {
                    trigger_id: event.id,
                },
                true,
            ));

            self.process_event_scoped(self.scope_id_for_entity(actor), event);
        } else {
            panic!(
                "Cannot process event with callback for event without actor: {:#?}",
                event
            );
        }
    }

    pub fn update(&mut self, delta_time: f32) {
        systems::entities::update(self, delta_time);
        // A reaction to the end of a turn may have been carried out just now
        systems::combat::finish_ending_turns(self);
    }

    pub fn despawn(&mut self, entity: Entity) -> Result<(), NoSuchEntity> {
        info!("Despawning entity {:?}", entity);

        // Despawn is called for *all* entities, so can't guarantee their components
        // e.g. projectiles don't have a CombatState component
        let encounter_id = if let Ok(combat_state) = self.world.get::<&CombatState>(entity)
            && let CombatState::InCombat(encounter_id) = *combat_state
        {
            Some(encounter_id)
        } else {
            None
        };

        // Break any concentration the entity is maintaining
        if self.world.satisfies::<&Spellbook>(entity) {
            systems::spells::break_concentration(self, entity);
        }

        // Release any concentration on this entity by other casters
        let appliers: Vec<_> = self
            .world
            .get::<&EffectManager>(entity)
            .map(|effects| {
                effects
                    .effects
                    .values()
                    .map(|effect| effect.applier(&self.world))
                    .collect()
            })
            .unwrap_or_default();
        systems::spells::release_concentration_on(&mut self.world, entity, appliers);

        systems::effects::unregister_all_end_conditions(self, entity);

        // A Frightened or Charmed condition timed by this entity's turns ends
        // with it. Ended here, while it is still in the world: leaving its
        // encounter hands the lifetimes timed on its turns to the next
        // participant, and after that they no longer read as its own
        systems::effects::end_timed_by(self, entity, &systems::frightened::frightened());
        systems::effects::end_timed_by(self, entity, &systems::charmed::charmed());

        self.entity_census.record_departure(&self.world, entity);
        self.world.despawn(entity)?;

        if let Some(encounter_id) = encounter_id {
            systems::combat::remove_participant(self, encounter_id, entity);
        }

        // A grapple whose grappler is gone ends
        systems::grapple::end_broken_grapples(self);
        // So does a Frightened condition whose source is dead or gone
        systems::frightened::end_orphaned(self);
        // And a Charmed condition whose charmer is
        systems::charmed::end_orphaned(self);
        systems::compelled::end_orphaned(self);

        Ok(())
    }
}
