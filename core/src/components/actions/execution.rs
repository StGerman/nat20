use crate::components::actions::make::{Made, TableResult};
use core::panic;
use std::{collections::VecDeque, fmt::Debug, sync::Arc};

use hecs::{Entity, World};
use serde::{Deserialize, Serialize};
use tracing::{debug, error};

use crate::{
    components::{
        actions::{
            action::{
                ActionCondition, ActionConditionKind, ActionConditionResolution,
                ActionPayloadComponent, ActionPhaseSpec, ActionResult, ActionResultComponent,
                DamageFunction, DamageOnFailure, DamageResult, EffectResult, EffectResultKind,
                HealingResult, LifeStateResult, NarratedResult, PayloadDelivery, PhaseOutcomes,
                PhaseRequirement, PhaseTargets,
            },
            reaction::{ReactionBody, ReactionResult},
            targeting::TargetInstance,
        },
        d20::D20CheckDC,
        damage::DamageRollResult,
        effects::effect::EffectInstanceTemplate,
        faction::Attitude,
        health::life_state::LifeStateChange,
        id::{EffectId, EntityIdentifier},
        modifier::{ModifierKindResult, ModifierMap, ModifierResult, ModifierSource},
        spells::{concentration::ConcentrationInstance, spell::SpellFlag},
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{CallbackResult, Event, EventCallback, EventKind},
    },
    entities::{
        common::EntityTemplate,
        projectile::{ProjectileData, ProjectileTemplate},
    },
    registry::registry::SpellsRegistry,
    systems::{
        self,
        effects::EffectApplicationResult,
        geometry::{Displacement, DisplacementTemplate},
    },
};

/// The current state of an action being executed by an entity
#[derive(Debug, Clone)]
pub struct ActionExecution {
    pub action: ActionData,
    pending: VecDeque<PhaseState>,
    current: Option<PhaseState>,
    status: ExecutionStatus,
}

impl ActionExecution {
    pub fn new(action: ActionData, phases: Vec<PhaseState>) -> Self {
        Self {
            action,
            pending: phases.into(),
            current: None,
            status: ExecutionStatus::Running,
        }
    }

    pub fn status(&self) -> ExecutionStatus {
        self.status
    }

    pub fn is_done(&self) -> bool {
        self.status == ExecutionStatus::Done
    }

    /// Start the next phase. Called by the action timeline when the execution
    /// is `Running` and the phase spacing has elapsed.
    pub fn advance(&mut self, engine_state: &mut EngineState) {
        debug_assert_eq!(self.status, ExecutionStatus::Running);

        let Some(phase) = self.pending.pop_front() else {
            self.status = ExecutionStatus::Done;
            return;
        };

        if !phase.requirement_met() {
            debug!(
                "Skipping phase {} for target {:?}: requirement {:?} not met",
                phase.phase_index, phase.target, phase.requires
            );
            return self.advance(engine_state);
        }

        self.run(engine_state, phase);
    }

    /// Re-run the current phase after an event it was waiting on resolved.
    /// Safe to call speculatively: if the result hasn't arrived yet the phase
    /// simply parks again.
    pub fn resume_from_event(&mut self, engine_state: &mut EngineState) {
        if self.status != ExecutionStatus::Waiting(WaitReason::EventResolution) {
            return;
        }
        let phase = self.current.take().unwrap();
        self.run(engine_state, phase);
    }

    /// Deliver the current phase's payload now that its projectile has landed.
    pub fn resume_from_projectile(&mut self, engine_state: &mut EngineState) {
        debug_assert_eq!(
            self.status,
            ExecutionStatus::Waiting(WaitReason::ProjectileImpact)
        );
        let phase = self.current.take().unwrap();
        self.run(engine_state, phase);
    }

    fn run(&mut self, engine_state: &mut EngineState, mut phase: PhaseState) {
        let result = phase.perform(engine_state);

        for (from, to) in phase.redirects.drain(..) {
            for pending in self
                .pending
                .iter_mut()
                .filter(|pending| pending.target_index == phase.target_index)
            {
                pending.retarget(&engine_state.world, from, to);
            }
        }

        match result {
            PhasePerformResult::Applied => {
                self.status = if self.pending.is_empty() {
                    ExecutionStatus::Done
                } else {
                    ExecutionStatus::Running
                };
            }
            PhasePerformResult::AwaitingEvent => {
                self.current = Some(phase);
                self.status = ExecutionStatus::Waiting(WaitReason::EventResolution);
            }
            PhasePerformResult::ProjectileLaunched => {
                self.current = Some(phase);
                self.status = ExecutionStatus::Waiting(WaitReason::ProjectileImpact);
            }
        }
    }
}

// TODO: Not sure what to call this guy
#[derive(Debug, Clone)]
pub struct PhaseState {
    pub action: ActionData,
    pub steps: Vec<StepState>,
    pub delivery: PayloadDelivery,
    pub condition: ActionConditionKind,
    pub target: TargetInstance,
    pub requires: PhaseRequirement,
    pub phase_index: usize,
    pub target_index: usize,
    pub outcomes: Arc<PhaseOutcomes>,
    /// Attacks redirected while resolving this phase, as (from, to), for the
    /// execution to carry over to the phases that follow it
    redirects: Vec<(Entity, Entity)>,
}

impl PhaseState {
    pub fn new(
        engine_state: &EngineState,
        action: &ActionData,
        phase: &ActionPhaseSpec,
        target: TargetInstance,
        (phase_index, target_index): (usize, usize),
        outcomes: Arc<PhaseOutcomes>,
    ) -> Self {
        let targets = match &phase.targets {
            PhaseTargets::Inherited => systems::actions::get_targeted_entities(
                engine_state,
                action,
                Some(vec![target.clone()]),
            ),
            PhaseTargets::Shape(shape) => {
                let targeting_context =
                    systems::actions::targeting_context_data(&engine_state.world, action);

                systems::actions::entities_in_shape_at_target(
                    engine_state,
                    action,
                    &target,
                    shape.as_ref(),
                    &targeting_context.allowed_entities,
                )
            }
            PhaseTargets::MostWoundedFriend(shape) => {
                systems::actions::most_wounded_friend_in_shape_at_target(
                    engine_state,
                    action,
                    &target,
                    shape.as_ref(),
                )
                .into_iter()
                .collect()
            }
            PhaseTargets::Actor => vec![action.actor.id()],
        };

        let steps = targets
            .iter()
            .map(|entity| StepState::new(*entity, phase))
            .collect();

        Self {
            action: action.clone(),
            steps,
            delivery: phase.payload.delivery().clone(),
            condition: phase.condition.kind(),
            target,
            requires: phase.requires,
            phase_index,
            target_index,
            outcomes,
            redirects: Vec::new(),
        }
    }

    pub fn requirement_met(&self) -> bool {
        let previous = self
            .phase_index
            .checked_sub(1)
            .and_then(|previous| self.outcomes.get(previous, self.target_index));
        match self.requires {
            PhaseRequirement::None => true,
            PhaseRequirement::Success => previous == Some(true),
            PhaseRequirement::Failure => previous == Some(false),
        }
    }

    pub fn perform(&mut self, engine_state: &mut EngineState) -> PhasePerformResult {
        match self.delivery.clone() {
            PayloadDelivery::Immediate => {
                if !self.resolve_condition(engine_state) {
                    return PhasePerformResult::AwaitingEvent;
                }
                if !self.resolve_payload(engine_state) {
                    return PhasePerformResult::AwaitingEvent;
                }
                self.apply_payload(engine_state);
                PhasePerformResult::Applied
            }

            PayloadDelivery::Projectile { trajectory } => {
                match self.condition {
                    ActionConditionKind::None
                    | ActionConditionKind::AttackRoll
                    | ActionConditionKind::SkillCheck
                    | ActionConditionKind::EscapeCheck
                    | ActionConditionKind::BreakVines
                    | ActionConditionKind::StudyPhantasm => {
                        if !self.resolve_condition(engine_state) {
                            return PhasePerformResult::AwaitingEvent;
                        }
                        if !self.resolve_payload(engine_state) {
                            return PhasePerformResult::AwaitingEvent;
                        }
                    }
                    ActionConditionKind::SavingThrow => { /* Don't resolve anything in advance */ }
                }

                let template = ProjectileTemplate {
                    trajectory,
                    actor: self.action.actor.id(),
                    target: self.target.clone(),
                };

                match template.spawn(engine_state, None) {
                    Ok(entity) => {
                        debug!(
                            "Instantiated projectile {:?}",
                            systems::helpers::get_component::<ProjectileData>(
                                &engine_state.world,
                                entity
                            )
                        );
                        // The steps are applied when the projectile lands and the
                        // execution resumes this phase
                        self.delivery = PayloadDelivery::Immediate;
                        PhasePerformResult::ProjectileLaunched
                    }
                    Err(error) => {
                        error!(
                            "Failed to instantiate projectile for action instance {:?}: {:?}",
                            self.action.instance_id, error
                        );
                        self.steps.clear();
                        PhasePerformResult::Applied
                    }
                }
            }
        }
    }

    /// Returns false while a step is waiting on an event round-trip
    fn resolve_condition(&mut self, engine_state: &mut EngineState) -> bool {
        for index in 0..self.steps.len() {
            let original = self.steps[index].target;
            if !self.steps[index].resolve_condition(engine_state, &self.action) {
                return false;
            }
            let redirected = self.steps[index].target;
            if redirected != original {
                self.retarget(&engine_state.world, original, redirected);
                self.redirects.push((original, redirected));
            }
        }

        let success = self.steps.iter().any(|step| {
            step.resolution
                .ready()
                .is_some_and(|resolution| resolution.is_success())
        });
        self.outcomes
            .record(self.phase_index, self.target_index, success);
        true
    }

    /// Points this phase at `to` wherever it was aimed at `from`
    fn retarget(&mut self, world: &World, from: Entity, to: Entity) {
        if let TargetInstance::Entity { entity, .. } = &self.target
            && entity.id() == from
        {
            self.target = TargetInstance::entity(EntityIdentifier::from_world(world, to));
        }
        for step in self.steps.iter_mut() {
            if step.target == from {
                step.target = to;
            }
        }
    }

    /// Returns false while a step is waiting on an event round-trip
    fn resolve_payload(&mut self, engine_state: &mut EngineState) -> bool {
        for step in self.steps.iter_mut() {
            if !step.resolve_payload(engine_state, &self.action) {
                return false;
            }
        }
        true
    }

    fn apply_payload(&mut self, engine_state: &mut EngineState) {
        for step in self.steps.iter_mut() {
            step.apply_payload(engine_state, &self.action);
        }
    }
}

/// One value awaited from an event round-trip. `Requested` marks that the
/// event has been emitted, so a re-run doesn't emit it again.
#[derive(Debug, Clone)]
pub enum Awaitable<T> {
    NotRequested,
    Requested,
    Ready(T),
}

impl<T> Awaitable<T> {
    pub fn ready(&self) -> Option<&T> {
        match self {
            Awaitable::Ready(value) => Some(value),
            _ => None,
        }
    }

    pub fn is_ready(&self) -> bool {
        matches!(self, Awaitable::Ready(_))
    }
}

/// A result delivered to a waiting execution by an event response callback.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResumePayload {
    Condition(ActionConditionResolution),
    DamageRoll(DamageRollResult),
}

pub type ExecutionMailbox = Option<ResumePayload>;

/// Why an execution is suspended. The single suspension primitive: whatever a
/// phase is waiting on, the execution stays here with the phase held as
/// `current` until the corresponding `resume_*` call.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WaitReason {
    /// A d20/damage event round-trip is out (possibly parked behind a reaction)
    EventResolution,
    ProjectileImpact,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExecutionStatus {
    /// Ready to advance to the next phase when the action timeline allows
    Running,
    Waiting(WaitReason),
    Done,
}

/// What happened when a phase was performed, so the owning `ActionExecution`
/// knows whether to move on or wait.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PhasePerformResult {
    Applied,
    /// A step is waiting on an event round-trip (e.g. a d20 roll parked behind
    /// a reaction); re-perform once the event resolves
    AwaitingEvent,
    ProjectileLaunched,
}

#[derive(Debug, Clone)]
pub struct StepState {
    pub target: Entity,
    condition: ActionCondition,
    /// A willing target doesn't make the saving throw
    unwilling_only: bool,
    pub resolution: Awaitable<ActionConditionResolution>,
    components: Vec<StepComponent>,
    /// Set once the payload has been applied and its result reported, so a
    /// payload with no components (a narrated one) is still reported once
    applied: bool,
    narrated: bool,
}

impl StepState {
    pub fn new(target: Entity, phase: &ActionPhaseSpec) -> Self {
        let payload = &phase.payload;
        Self {
            target,
            condition: phase.condition.clone(),
            unwilling_only: phase.unwilling_only,
            resolution: Awaitable::NotRequested,
            components: payload
                .components()
                .iter()
                .map(StepComponent::new)
                .collect(),
            applied: false,
            narrated: payload.is_narrated(),
        }
    }

    fn is_applied(&self) -> bool {
        self.applied
    }

    /// Whether the target lets the actor do this to it: it is the actor or its friend
    fn is_willing(&self, engine_state: &EngineState, action: &ActionData) -> bool {
        systems::factions::attitude_from_to(&engine_state.world, self.target, action.actor.id())
            == Attitude::Friendly
    }

    /// Returns false while waiting on an event round-trip
    fn resolve_condition(&mut self, engine_state: &mut EngineState, action: &ActionData) -> bool {
        if self.resolution.is_ready() {
            return true;
        }

        if matches!(self.resolution, Awaitable::NotRequested) {
            if matches!(self.condition, ActionCondition::None)
                || (self.unwilling_only && self.is_willing(engine_state, action))
            {
                debug!("No condition to resolve, marking as automatically successful");
                self.resolution = Awaitable::Ready(ActionConditionResolution::Unconditional);
                return true;
            }
            self.request_condition_resolution(engine_state, action);
            self.resolution = Awaitable::Requested;
        }

        // The response callback delivers synchronously unless the event got
        // parked behind a reaction window
        match systems::helpers::get_component_mut::<ExecutionMailbox>(
            &mut engine_state.world,
            action.actor.id(),
        )
        .take()
        {
            Some(ResumePayload::Condition(resolution)) => {
                // A reaction can redirect the attack (Redirect Attack), and the
                // resolved check is the record of who was actually attacked
                if let ActionConditionResolution::Conditional {
                    dc: D20CheckDC::AttackRoll { target, .. },
                    ..
                } = &resolution
                {
                    self.target = target.id();
                }
                self.resolution = Awaitable::Ready(resolution);
                true
            }
            Some(other) => panic!("Expected condition resolution in mailbox, got {:?}", other),
            None => false,
        }
    }

    /// The target's save against the action, with what the caster gives it
    fn request_save(
        &self,
        engine_state: &mut EngineState,
        action: &ActionData,
        dc: &D20CheckDC,
    ) -> Event {
        let (caster, action) = (action.actor.id(), &action.action_id);
        let advantage = systems::charmed::wary_of(engine_state, caster, self.target, action);
        let succeeds = systems::charmed::deaf_to(engine_state, caster, self.target, action);
        let disadvantage =
            systems::enchantments::hinders_save(&engine_state.world, self.target, action);
        let terms = systems::d20::CheckTerms {
            advantage,
            disadvantage,
            succeeds,
            ..Default::default()
        };
        systems::d20::check_on(engine_state, self.target, dc, Some(action), terms)
    }

    /// Emits the d20 event for this step's condition; the response callback
    /// delivers the resolution into the actor's execution mailbox
    fn request_condition_resolution(&self, engine_state: &mut EngineState, action: &ActionData) {
        let actor = action.actor.id();

        debug!(
            "Resolving condition for action instance {:?}: {:?}",
            action.instance_id, self.condition
        );

        let event = match &self.condition {
            ActionCondition::None => unreachable!(),

            ActionCondition::AttackRoll(attack_roll) => {
                let (source, mut check) =
                    attack_roll(&engine_state.world, actor, self.target, &action.context);
                check.set_action(action.action_id.clone());

                let mut event =
                    systems::d20::check_attack(engine_state, actor, self.target, source, check);
                // An attack on a web is made against the web's Armor Class
                if let Some(web_armor_class) = crate::components::effects::web::armor_class(
                    &engine_state.world,
                    &action.action_id,
                    self.target,
                ) && let EventKind::D20CheckPerformed {
                    dc: D20CheckDC::AttackRoll { armor_class, .. },
                    ..
                } = &mut event.kind
                {
                    *armor_class = web_armor_class;
                }
                event
            }

            ActionCondition::SavingThrow(saving_throw) => {
                let mut saving_throw_dc = saving_throw(&engine_state.world, actor, &action.context);
                if systems::unarmed::is_option(&action.action_id) {
                    saving_throw_dc = systems::unarmed::with_targets_choice(
                        &engine_state.world,
                        self.target,
                        saving_throw_dc,
                    );
                }

                debug!(
                    "Performing saving throw for action instance {:?} with DC {:?}...",
                    action.instance_id, saving_throw_dc
                );

                self.request_save(engine_state, action, &saving_throw_dc)
            }

            // Unlike a saving throw, the actor makes the check
            ActionCondition::SkillCheck(dc) => {
                systems::d20::check_with_action(engine_state, actor, dc, Some(&action.action_id))
            }

            ActionCondition::BreakVines(skill) => {
                let dc = systems::smites::vines_dc(engine_state, self.target, *skill);
                systems::d20::check_with_action(engine_state, actor, &dc, Some(&action.action_id))
            }

            ActionCondition::StudyPhantasm(skill) => {
                let dc = systems::phantasm::study_dc(engine_state, self.target, *skill);
                systems::d20::check_with_action(engine_state, actor, &dc, Some(&action.action_id))
            }

            ActionCondition::EscapeCheck(skill) => {
                // The Escape action targets the grappler whose hold it breaks
                let escape_dc =
                    systems::grapple::escape_dc_from(engine_state, actor, self.target).unwrap_or(0);
                let dc = D20CheckDC::Skill {
                    skill: *skill,
                    dc: ModifierMap::from(
                        ModifierSource::Effect(systems::grapple::grappled()),
                        i32::from(escape_dc),
                    )
                    .evaluate(),
                };
                systems::d20::check_escape(
                    engine_state,
                    actor,
                    self.target,
                    &dc,
                    Some(&action.action_id),
                )
            }
        }
        .with_parent(engine_state.event_log.action_event_id(&action.instance_id));

        let callback = EventCallback::new(move |engine_state, event, _| match &event.kind {
            EventKind::D20CheckResolved { result, dc, .. } => {
                systems::helpers::get_component_mut::<ExecutionMailbox>(
                    &mut engine_state.world,
                    actor,
                )
                .replace(ResumePayload::Condition(
                    ActionConditionResolution::Conditional {
                        dc: dc.clone(),
                        result: result.clone(),
                    },
                ));

                CallbackResult::None
            }
            _ => panic!(
                "Expected D20CheckResolved event in callback, got {:?}",
                event.kind
            ),
        });

        engine_state.process_event_with_response_callback(event, callback);
    }

    /// Returns false while a component is waiting on an event round-trip
    fn resolve_payload(&mut self, engine_state: &mut EngineState, action: &ActionData) -> bool {
        let Some(resolution) = self.resolution.ready() else {
            return false;
        };
        let resolution = resolution.clone();

        for component in self.components.iter_mut() {
            if !component.resolve(engine_state, action, self.target, &resolution) {
                return false;
            }
        }
        true
    }

    fn apply_payload(&mut self, engine_state: &mut EngineState, action: &ActionData) {
        if self.is_applied() {
            return;
        }
        let Some(resolution) = self.resolution.ready() else {
            return;
        };
        let resolution = resolution.clone();

        // Before applying, since a payload can despawn its target (picking up an item)
        let target = EntityIdentifier::from_world(&engine_state.world, self.target);

        for component in self.components.iter_mut() {
            component.apply(engine_state, action, self.target, &resolution);
        }
        self.applied = true;

        let components = if self.narrated {
            vec![ActionResultComponent::Narrated(NarratedResult {
                resolution,
            })]
        } else {
            self.components
                .iter()
                .filter_map(|component| component.action_result.clone())
                .collect()
        };
        let result = ActionResult { target, components };

        let event = Event::new(EventKind::ActionResult {
            result,
            actor: Some(action.actor.clone()),
            action: Some(action.action_id.clone()),
        })
        .with_parent(engine_state.event_log.action_event_id(&action.instance_id));

        engine_state.process_event(event);
    }
}

/// One payload component of one step: what to do to the target, the rolled
/// (but not yet applied) result, and the applied outcome
#[derive(Clone)]
struct StepComponent {
    payload: ActionPayloadComponent,
    payload_result: Awaitable<PayloadResult>,
    action_result: Option<ActionResultComponent>,
}

#[derive(Debug, Clone)]
enum PayloadResult {
    /// None: the condition failed and there is no fallback damage
    Damage(Option<DamageRollResult>),
    Healing(ModifierResult),
    /// None: the condition failed, so the effect is not applied
    Effect(Option<EffectInstanceTemplate>),
    Reaction,
    /// None: the condition failed, so the target is not displaced
    Displacement(Option<DisplacementTemplate>),
    /// None: the condition failed, so the target's life state is unchanged
    LifeState(Option<LifeStateChange>),
    /// False: the condition failed, so no condition ends
    EndCondition(bool),
    /// The condition succeeded against a target at or below a damage payload's
    /// threshold: it drops to 0 Hit Points instead of taking the damage
    DropToZero,
    /// Nothing when the condition failed
    Make(Made),
    /// None: the condition failed, so the table is not rolled on
    Table(Option<TableResult>),
    /// false: the condition failed, so nobody comes
    Summon(bool),
    /// false: the condition failed, so the script doesn't run
    Script(bool),
}

/// Half the damage, for an attack that missed or a save that succeeded
pub(crate) fn halve(damage_roll: &mut DamageRollResult, resolution: &ActionConditionResolution) {
    let failure_label = if resolution.is_attack_roll() {
        "Attack Miss".to_string()
    } else {
        "Successful Save".to_string()
    };

    for component in damage_roll.components.iter_mut() {
        let total = component.result.total();
        component.result.add_modifier_result(
            ModifierSource::Custom(failure_label.clone()),
            ModifierKindResult::Flat(-(total as f32 / 2.0).ceil() as i32),
        );
    }
    damage_roll.recalculate_total();
}

impl StepComponent {
    fn new(payload: &ActionPayloadComponent) -> Self {
        Self {
            payload: payload.clone(),
            payload_result: Awaitable::NotRequested,
            action_result: None,
        }
    }

    /// Returns false while waiting on an event round-trip (only damage rolls
    /// round-trip, everything else resolves synchronously)
    fn resolve(
        &mut self,
        engine_state: &mut EngineState,
        action: &ActionData,
        target: Entity,
        resolution: &ActionConditionResolution,
    ) -> bool {
        if self.payload_result.is_ready() {
            return true;
        }

        if matches!(self.payload_result, Awaitable::Requested) {
            return self.take_mailed_damage(engine_state, action.actor.id());
        }

        match &self.payload {
            ActionPayloadComponent::Damage {
                damage,
                damage_on_failure,
                drops_to_zero_at_most,
            } => {
                // "If the target has 20 Hit Points or fewer, it drops to 0 Hit
                // Points. Otherwise, the target takes 13 (3d8) Psychic damage"
                if let Some(at_most) = drops_to_zero_at_most
                    && resolution.is_success()
                    && engine_state
                        .world
                        .get::<&crate::components::health::hit_points::HitPoints>(target)
                        .is_ok_and(|hit_points| hit_points.current() <= *at_most)
                {
                    self.payload_result = Awaitable::Ready(PayloadResult::DropToZero);
                    return true;
                }
                let (damage, damage_on_failure) = (damage.clone(), damage_on_failure.clone());
                self.resolve_damage(
                    engine_state,
                    action,
                    target,
                    resolution,
                    damage,
                    damage_on_failure,
                )
            }

            ActionPayloadComponent::Healing(healing) => {
                // TODO: No events yet for healing, might introduce them in the future?
                let mut healing = healing(&engine_state.world, action.actor.id(), &action.context);
                systems::effects::effects(&engine_state.world, action.actor.id()).healing(
                    engine_state,
                    action.actor.id(),
                    target,
                    action,
                    &mut healing,
                );
                let healing_amount = healing.evaluate();
                self.payload_result = Awaitable::Ready(PayloadResult::Healing(healing_amount));
                true
            }

            ActionPayloadComponent::Effect(_) | ActionPayloadComponent::EffectIfFailedBy { .. } => {
                let mut effect = self.payload.effect_laid(resolution).cloned();
                if let Some(effect) = &mut effect {
                    systems::unarmed::state_escape_dc(effect, resolution);
                }
                self.payload_result = Awaitable::Ready(PayloadResult::Effect(effect));
                true
            }

            ActionPayloadComponent::Reaction(_) => {
                self.payload_result = Awaitable::Ready(PayloadResult::Reaction);
                true
            }

            ActionPayloadComponent::Displacement(displacement) => {
                let displacement = resolution
                    .is_success()
                    .then(|| displacement(&engine_state.world, action.actor.id(), &action.context));
                self.payload_result = Awaitable::Ready(PayloadResult::Displacement(displacement));
                true
            }

            ActionPayloadComponent::LifeState(change) => {
                let change = resolution.is_success().then_some(*change);
                self.payload_result = Awaitable::Ready(PayloadResult::LifeState(change));
                true
            }

            ActionPayloadComponent::EndCondition(_)
            | ActionPayloadComponent::EndConditionFromTarget(_) => {
                self.payload_result =
                    Awaitable::Ready(PayloadResult::EndCondition(resolution.is_success()));
                true
            }

            ActionPayloadComponent::Make(made) => {
                let made = resolution.is_success().then(|| made.clone());
                self.payload_result =
                    Awaitable::Ready(PayloadResult::Make(made.unwrap_or_default()));
                true
            }

            ActionPayloadComponent::Table(table) => {
                let result = resolution.is_success().then(|| table.roll());
                self.payload_result = Awaitable::Ready(PayloadResult::Table(result));
                true
            }

            ActionPayloadComponent::Summon(_) => {
                self.payload_result =
                    Awaitable::Ready(PayloadResult::Summon(resolution.is_success()));
                true
            }

            ActionPayloadComponent::Script(_) => {
                self.payload_result =
                    Awaitable::Ready(PayloadResult::Script(resolution.is_success()));
                true
            }
        }
    }

    /// Rolls the damage and sends it on its event round-trip. Returns false while
    /// the answer has not come back
    fn resolve_damage(
        &mut self,
        engine_state: &mut EngineState,
        action: &ActionData,
        target: Entity,
        resolution: &ActionConditionResolution,
        damage: Arc<DamageFunction>,
        damage_on_failure: Option<DamageOnFailure>,
    ) -> bool {
        // A duplicate was hit instead: not even a miss's damage reaches the target
        if resolution.is_diverted() {
            self.payload_result = Awaitable::Ready(PayloadResult::Damage(None));
            return true;
        }
        // An effect can give an action without damage on failure half damage
        // instead (e.g. Potent Cantrip)
        let damage_on_failure = damage_on_failure.or_else(|| {
            (!resolution.is_success()
                && systems::effects::effects(&engine_state.world, action.actor.id())
                    .half_damage_on_failure(engine_state, action.actor.id(), action))
            .then_some(DamageOnFailure::Half)
        });
        let damage_on_failure = damage_on_failure.as_ref();
        // Careful Spell: no damage where the save it made would halve it
        if !resolution.is_success()
            && matches!(damage_on_failure, Some(DamageOnFailure::Half))
            && !resolution.is_attack_roll()
            && systems::metamagic::careful_spares(engine_state, action, target)
        {
            self.payload_result = Awaitable::Ready(PayloadResult::Damage(None));
            return true;
        }
        let damage_fn = if resolution.is_success() {
            debug!("Condition resolved successfully, using standard damage function");
            Some(damage)
        } else if let Some(damage_on_failure) = damage_on_failure {
            debug!("Condition resolved unsuccessfully, using damage on failure function");
            match damage_on_failure {
                // If we're using half damage on failure, we still need to roll
                // the original damage and then halve it after
                DamageOnFailure::Half => Some(damage),
                DamageOnFailure::Custom(func) => Some(func.clone()),
            }
        } else {
            debug!(
                "Condition resolved unsuccessfully, but no applicable damage on failure, so no damage will be applied"
            );
            None
        };

        let Some(damage_fn) = damage_fn else {
            self.payload_result = Awaitable::Ready(PayloadResult::Damage(None));
            return true;
        };

        let mut damage_roll =
            systems::damage::damage_roll_fn(damage_fn.as_ref(), engine_state, action, resolution);

        if let Some(DamageOnFailure::Half) = damage_on_failure
            && !resolution.is_success()
        {
            halve(&mut damage_roll, resolution);
        }

        let damage_event = Event::new(EventKind::DamageRollPerformed {
            actor: action.actor.clone(),
            result: damage_roll,
        })
        .with_parent(engine_state.event_log.action_event_id(&action.instance_id));

        let actor = action.actor.id();
        let callback = EventCallback::new(move |engine_state, event, _| match &event.kind {
            EventKind::DamageRollResolved { result, .. } => {
                systems::helpers::get_component_mut::<ExecutionMailbox>(
                    &mut engine_state.world,
                    actor,
                )
                .replace(ResumePayload::DamageRoll(result.clone()));

                CallbackResult::None
            }
            _ => panic!(
                "Expected DamageRollResolved event in callback, got {:?}",
                event.kind
            ),
        });

        self.payload_result = Awaitable::Requested;
        engine_state.process_event_with_response_callback(damage_event, callback);

        self.take_mailed_damage(engine_state, actor)
    }

    /// Takes the damage roll the event round-trip left for the actor, if it is there
    fn take_mailed_damage(&mut self, engine_state: &mut EngineState, actor: Entity) -> bool {
        match systems::helpers::get_component_mut::<ExecutionMailbox>(
            &mut engine_state.world,
            actor,
        )
        .take()
        {
            Some(ResumePayload::DamageRoll(damage_result)) => {
                self.payload_result = Awaitable::Ready(PayloadResult::Damage(Some(damage_result)));
                true
            }
            Some(other) => panic!("Expected damage roll in mail, got {:?}", other),
            None => false,
        }
    }

    /// Hit Point loss, not damage: logged as HitPointsLost, and the fall it causes as its own
    /// LifeStateChanged. The result names no new life state, or the engine would log the same
    /// fall a second time
    fn apply_drop_to_zero(
        engine_state: &mut EngineState,
        target: Entity,
        resolution: &ActionConditionResolution,
    ) -> ActionResultComponent {
        let current = systems::helpers::get_component::<
            crate::components::health::hit_points::HitPoints,
        >(&engine_state.world, target)
        .current();
        systems::health::lose_hit_points(engine_state, target, current);
        ActionResultComponent::Damage(DamageResult {
            resolution: resolution.clone(),
            damage_roll: None,
            damage_taken: None,
            new_life_state: None,
        })
    }

    fn apply(
        &mut self,
        engine_state: &mut EngineState,
        action: &ActionData,
        target: Entity,
        resolution: &ActionConditionResolution,
    ) {
        if self.action_result.is_some() {
            return;
        }
        let Some(result) = self.payload_result.ready() else {
            panic!("Cannot apply unresolved payload component");
        };

        self.action_result = Some(match result.clone() {
            PayloadResult::Damage(damage_result) => {
                Self::apply_damage(engine_state, target, action, resolution, damage_result)
            }
            PayloadResult::DropToZero => Self::apply_drop_to_zero(engine_state, target, resolution),
            PayloadResult::Healing(healing_amount) => {
                Self::apply_healing(engine_state, target, action, healing_amount)
            }
            PayloadResult::Effect(effect) => {
                let (ActionPayloadComponent::Effect(template)
                | ActionPayloadComponent::EffectIfFailedBy {
                    effect: template, ..
                }) = &self.payload
                else {
                    unreachable!()
                };
                let effect_id = template.effect_id.clone();
                Self::apply_effect(engine_state, action, target, resolution, effect_id, effect)
            }
            PayloadResult::Reaction => {
                let ActionPayloadComponent::Reaction(reaction) = &self.payload else {
                    unreachable!()
                };
                Self::apply_reaction(engine_state, action, resolution, reaction)
            }
            PayloadResult::Displacement(displacement) => {
                ActionResultComponent::Displacement(displacement.and_then(|displacement| {
                    Self::apply_displacement(engine_state, action, target, displacement)
                }))
            }
            PayloadResult::LifeState(change) => {
                Self::apply_life_state(engine_state, action, target, resolution, change)
            }
            PayloadResult::EndCondition(ends) => match &self.payload {
                ActionPayloadComponent::EndCondition(condition) => {
                    let condition = condition.clone();
                    Self::apply_end_condition(engine_state, target, resolution, condition, ends)
                }
                ActionPayloadComponent::EndConditionFromTarget(condition) => {
                    let condition = condition.clone();
                    Self::apply_end_condition_from_target(
                        engine_state,
                        action.actor.id(),
                        target,
                        resolution,
                        condition,
                        ends,
                    )
                }
                _ => unreachable!(),
            },
            PayloadResult::Make(made) => {
                systems::make::put(engine_state, target, &made);
                ActionResultComponent::Made(made)
            }
            PayloadResult::Table(result) => {
                if let Some(result) = &result {
                    systems::make::put(engine_state, target, &result.row.make);
                    for summon in &result.row.calls {
                        systems::called::summon(engine_state, action, summon);
                    }
                }
                ActionResultComponent::Table(result)
            }
            PayloadResult::Summon(comes) => {
                let ActionPayloadComponent::Summon(summon) = &self.payload else {
                    unreachable!()
                };
                ActionResultComponent::Summoned(
                    comes
                        .then(|| systems::called::summon(engine_state, action, summon))
                        .flatten(),
                )
            }
            PayloadResult::Script(success) => {
                let ActionPayloadComponent::Script(script) = &self.payload else {
                    unreachable!()
                };
                if success {
                    systems::scripts::evaluate_action_payload(
                        script,
                        engine_state,
                        action,
                        target,
                        resolution,
                    );
                }
                ActionResultComponent::Script(success)
            }
        });
    }

    fn apply_damage(
        engine_state: &mut EngineState,
        target: Entity,
        action: &ActionData,
        resolution: &ActionConditionResolution,
        mut damage_result: Option<DamageRollResult>,
    ) -> ActionResultComponent {
        let (damage_taken, new_life_state) = if let Some(damage_result) = &mut damage_result
            && crate::components::effects::web::attacks_web(&action.action_id)
        {
            // An attack on a web damages the web, not the creature it holds
            (
                crate::components::effects::web::damage(engine_state, target, damage_result),
                None,
            )
        } else if let Some(damage_result) = &mut damage_result {
            systems::health::damage(
                engine_state,
                target,
                damage_result,
                Some(action),
                Some(resolution),
            )
        } else {
            (None, None)
        };

        ActionResultComponent::Damage(DamageResult {
            resolution: resolution.clone(),
            damage_roll: damage_result,
            damage_taken,
            new_life_state,
        })
    }

    fn apply_healing(
        engine_state: &mut EngineState,
        target: Entity,
        action: &ActionData,
        healing_amount: ModifierResult,
    ) -> ActionResultComponent {
        // A creature that can't regain Hit Points (the Mummy's curse) regains
        // none, and the result says so; the roll stays as rolled
        let prevented = systems::health::cant_regain_hit_points(&engine_state.world, target);
        let hit_points = |engine_state: &EngineState| {
            engine_state
                .world
                .get::<&crate::components::health::hit_points::HitPoints>(target)
                .map(|hit_points| hit_points.current())
                .unwrap_or(0)
        };
        let before = hit_points(engine_state);
        let new_life_state = systems::health::heal(
            &mut engine_state.world,
            target,
            healing_amount.total() as u32,
        );
        // A spell that restores Hit Points ends what such a spell closes (the
        // infernal wound: "after a spell restores Hit Points to the target");
        // one that restores none, on a creature at its maximum, closes nothing
        if hit_points(engine_state) > before
            && SpellsRegistry::get(&action.action_id.clone().into()).is_some()
        {
            systems::effects::remove_effects_by_filter(engine_state, target, |instance| {
                instance.effect().ends_on_spell_healing
            });
        }

        let regained = hit_points(engine_state).saturating_sub(before);
        systems::called::power::share_healing(engine_state, target, action, regained);

        ActionResultComponent::Healing(HealingResult {
            healing: healing_amount,
            new_life_state,
            prevented,
        })
    }

    fn apply_effect(
        engine_state: &mut EngineState,
        action: &ActionData,
        target: Entity,
        resolution: &ActionConditionResolution,
        effect_id: EffectId,
        effect: Option<EffectInstanceTemplate>,
    ) -> ActionResultComponent {
        let Some(effect) = effect else {
            return ActionResultComponent::Effect(EffectResult {
                resolution: resolution.clone(),
                effects: vec![effect_id],
                result: EffectResultKind::None,
            });
        };

        let effect_application = systems::effects::add_effect_template(
            engine_state,
            action.actor.id(),
            target,
            ModifierSource::Action(action.action_id.clone()),
            &effect,
            Some(&action.context),
            resolution.clone(),
        );

        match effect_application {
            EffectApplicationResult::Added(instance) => {
                // A thing appears where the action is aimed
                systems::things::appear(engine_state, target, &instance, action);
                if let Some(words) = &action.words {
                    systems::compelled::keep_words(
                        &mut engine_state.world,
                        target,
                        &instance,
                        words,
                    );
                }
                // Add concentration tracking if needed
                let spell_id = action.action_id.clone().into();
                if let Some(spell) = SpellsRegistry::get(&spell_id)
                    && spell.has_flag(SpellFlag::Concentration)
                {
                    systems::spells::add_concentration_instance(
                        engine_state,
                        action.actor.id(),
                        ConcentrationInstance::Effect {
                            entity: target,
                            effect: effect.effect_id.clone(),
                            instance,
                        },
                        &action.instance_id,
                    );
                }
            }

            EffectApplicationResult::RefreshedDuration(_uuid) => {
                // TODO
            }

            EffectApplicationResult::Immune => {}
        }

        ActionResultComponent::Effect(EffectResult {
            resolution: resolution.clone(),
            effects: systems::effects::effect_id_and_children(&effect.effect_id),
            result: effect_application.into(),
        })
    }

    fn apply_reaction(
        engine_state: &mut EngineState,
        action: &ActionData,
        resolution: &ActionConditionResolution,
        reaction: &ReactionBody,
    ) -> ActionResultComponent {
        if !resolution.is_success() {
            return ActionResultComponent::Reaction(ReactionResult::NoEffect);
        }

        let result = reaction.execute(engine_state, action);

        ActionResultComponent::Reaction(result)
    }

    fn apply_end_condition(
        engine_state: &mut EngineState,
        target: Entity,
        resolution: &ActionConditionResolution,
        condition: EffectId,
        ends: bool,
    ) -> ActionResultComponent {
        let ended =
            ends && !systems::effects::end_condition(engine_state, target, &condition).is_empty();
        ActionResultComponent::Effect(EffectResult {
            resolution: resolution.clone(),
            effects: vec![condition],
            result: if ended {
                EffectResultKind::Removed
            } else {
                EffectResultKind::None
            },
        })
    }

    /// Ends `condition` on the actor, only the instances `target` laid on it
    fn apply_end_condition_from_target(
        engine_state: &mut EngineState,
        actor: Entity,
        target: Entity,
        resolution: &ActionConditionResolution,
        condition: EffectId,
        ends: bool,
    ) -> ActionResultComponent {
        let ended = ends
            && !systems::effects::end_condition_where(
                engine_state,
                actor,
                &condition,
                |world, instance| instance.applier(world) == Some(target),
            )
            .is_empty();
        ActionResultComponent::Effect(EffectResult {
            resolution: resolution.clone(),
            effects: vec![condition],
            result: if ended {
                EffectResultKind::Removed
            } else {
                EffectResultKind::None
            },
        })
    }

    fn apply_life_state(
        engine_state: &mut EngineState,
        action: &ActionData,
        target: Entity,
        resolution: &ActionConditionResolution,
        change: Option<LifeStateChange>,
    ) -> ActionResultComponent {
        let new_life_state = change.and_then(|change| match change {
            LifeStateChange::Stable => systems::health::stabilize(&mut engine_state.world, target),
        });

        if let Some(new_state) = new_life_state {
            let event = Event::new(EventKind::LifeStateChanged {
                entity: EntityIdentifier::from_world(&engine_state.world, target),
                new_state,
                actor: Some(action.actor.clone()),
            })
            .with_parent(engine_state.event_log.action_event_id(&action.instance_id));
            engine_state.process_event(event);
        }

        ActionResultComponent::LifeState(LifeStateResult {
            resolution: resolution.clone(),
            new_life_state,
        })
    }

    fn apply_displacement(
        engine_state: &mut EngineState,
        action: &ActionData,
        target: Entity,
        displacement: DisplacementTemplate,
    ) -> Option<Displacement> {
        let Some(displacement) = displacement.instantiate(engine_state, action, target) else {
            error!("Failed to instantiate displacement, cannot apply");
            return None;
        };

        match &displacement {
            Displacement::Teleport => {
                let Some(target_position) = action
                    .targets
                    .iter()
                    .find_map(|target| target.position(&engine_state.world))
                else {
                    error!("No valid target position for teleport displacement");
                    return None;
                };

                // A charge goes in a straight line, stopped short of a creature
                // it can't move through, and tramples the ones it can
                let charge = systems::actions::get_action(&action.action_id)
                    .and_then(|definition| definition.charge.clone())
                    .filter(|_| target == action.actor.id());
                let from = systems::geometry::get_foot_position(&engine_state.world, target);
                let (target_position, entered) = match (&charge, from) {
                    (Some(charge), Some(from)) => crate::components::actions::charge::path(
                        engine_state,
                        target,
                        charge,
                        from,
                        target_position,
                    ),
                    _ => (target_position, Vec::new()),
                };

                systems::geometry::teleport_to_ground(
                    &mut engine_state.world,
                    &engine_state.geometry,
                    target,
                    &target_position,
                );

                if let Some(charge) = &charge {
                    crate::components::actions::charge::trample(
                        engine_state,
                        target,
                        &action.action_id,
                        charge,
                        &entered,
                    );
                }

                Some(Displacement::Teleport)
            }

            Displacement::Push { trajectory } | Displacement::Pull { trajectory } => {
                let pulled = matches!(displacement, Displacement::Pull { .. });
                systems::shove::send_off(engine_state, target, trajectory.clone(), pulled);

                Some(displacement)
            }
        }
    }
}

impl Debug for StepComponent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StepComponent")
            .field("payload_result", &self.payload_result)
            .field("action_result", &self.action_result)
            .finish()
    }
}
