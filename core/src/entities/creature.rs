//! Characters and Monsters share a lot of functionality, so might as well put them
//! together in the same file :^)

use std::collections::HashMap;

use hecs::{Bundle, Entity};
use serde::{Deserialize, Serialize};
use tracing::{debug, error, info, warn};
use uom::si::{f32::Length, length::meter};

use crate::{
    components::{
        ability::AbilityScoreMap,
        actions::{
            action::{ActionCooldownMap, ActionMap, ActionTimeline, DEFAULT_ACTIONS},
            execution::{ActionExecution, ExecutionMailbox, ExecutionStatus},
        },
        activity::{ActivityState, ActivityStateTag},
        damage::DamageResistances,
        effects::effect_manager::EffectManager,
        faction::FactionSet,
        health::{
            hit_point_dice::HitPointDice,
            hit_points::HitPoints,
            life_state::{DeathPolicy, LifeState},
        },
        id::{AIControllerId, BackgroundId, FeatId, MonsterId, Name, SpeciesId, SubspeciesId},
        items::{
            equipment::{armor::ArmorTrainingMap, loadout::Loadout, weapon::WeaponProficiencyMap},
            inventory::Inventory,
            tool::ToolProficiencyMap,
        },
        level::{ChallengeRating, CharacterLevels},
        resource::ResourceMap,
        saving_throw::SavingThrowSet,
        scratchpad::Scratchpad,
        skill::SkillSet,
        species::{CreatureSize, CreatureType},
        speed::Speed,
        spells::spellbook::Spellbook,
        time::{EntityClock, TimeStep},
    },
    engine::engine_state::EngineState,
    entities::{
        self,
        common::{EntityTemplate, EntityUpdater},
    },
    registry::{self, registry::rules},
    systems::monsters::SpawnMonsterError,
    systems::{
        self,
        combat::CombatState,
        entities::EntityKind,
        geometry::Pose,
        level_up::{ApplyLevelUpError, LevelUpDecision},
        movement::{MOVEMENT_SPEED, MoveMode},
        time::RestKind,
    },
};

#[derive(Bundle, Clone)]
pub struct Character {
    pub entity_kind: EntityKind,
    /// Only used while no player controls this character
    pub brain: AIControllerId,
    pub pose: Pose,
    pub time: EntityClock,
    pub activity_state: ActivityState,
    pub combat_state: CombatState,
    pub name: Name,
    pub species: SpeciesId,
    pub subspecies: Option<SubspeciesId>,
    pub size: CreatureSize,
    pub creature_type: CreatureType,
    pub speed: Speed,
    pub background: BackgroundId,
    pub levels: CharacterLevels,
    pub hit_points: HitPoints,
    pub hit_point_dice: HitPointDice,
    pub life_state: LifeState,
    pub death_policy: DeathPolicy,
    pub ability_scores: AbilityScoreMap,
    pub skills: SkillSet,
    pub saving_throws: SavingThrowSet,
    pub resistances: DamageResistances,
    pub weapon_proficiencies: WeaponProficiencyMap,
    pub armor_training: ArmorTrainingMap,
    pub tool_proficiencies: ToolProficiencyMap,
    pub inventory: Inventory,
    pub loadout: Loadout,
    pub spellbook: Spellbook,
    pub resources: ResourceMap,
    pub effects: EffectManager,
    pub feats: Vec<FeatId>,
    pub actions: ActionMap,
    pub action_execution: Option<ActionExecution>,
    pub execution_mailbox: ExecutionMailbox,
    pub cooldowns: ActionCooldownMap,
    pub factions: FactionSet,
    pub scratchpad: Scratchpad,
    pub resting: Option<RestKind>,
}

impl Character {
    pub fn new(name: Name) -> Self {
        Self {
            entity_kind: EntityKind::Character,
            // TODO: Update to an actual ID
            brain: registry::ai::RANDOM_CONTROLLER_ID.clone(),
            pose: Pose::identity(),
            time: EntityClock::new(),
            activity_state: ActivityState::default(),
            combat_state: CombatState::default(),
            name,
            species: SpeciesId::new("nat20_core", ""),
            subspecies: None,
            background: BackgroundId::new("nat20_core", ""),
            size: CreatureSize::Medium,
            creature_type: CreatureType::Humanoid,
            speed: Speed::default(),
            levels: CharacterLevels::new(),
            hit_points: HitPoints::new(1),
            hit_point_dice: HitPointDice::new(),
            life_state: LifeState::Normal,
            death_policy: DeathPolicy::Unconscious,
            ability_scores: AbilityScoreMap::new(),
            skills: SkillSet::default(),
            saving_throws: SavingThrowSet::default(),
            resistances: DamageResistances::new(),
            armor_training: ArmorTrainingMap::default(),
            weapon_proficiencies: WeaponProficiencyMap::default(),
            tool_proficiencies: ToolProficiencyMap::default(),
            loadout: Loadout::new(),
            inventory: Inventory::new(),
            spellbook: Spellbook::new(),
            resources: ResourceMap::default(),
            effects: EffectManager::new(),
            feats: Vec::new(),
            actions: DEFAULT_ACTIONS.clone(),
            action_execution: None,
            execution_mailbox: None,
            cooldowns: HashMap::new(),
            factions: FactionSet::from([rules().default_character_faction.clone()]),
            scratchpad: Scratchpad::default(),
            resting: None,
        }
    }
}

impl Default for Character {
    fn default() -> Self {
        Character::new(Name::new("John Doe"))
    }
}

pub struct CharacterUpdater;

impl EntityUpdater for CharacterUpdater {
    fn should_update(&self, engine_state: &EngineState, entity: Entity) -> bool {
        should_update(engine_state, entity)
    }

    fn update(&self, engine_state: &mut EngineState, delta_time: f32, entity: Entity) {
        update(engine_state, delta_time, entity);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterTemplate {
    pub name: Name,
    pub levels: u8,
    // TODO: Should these be stored somewhere else?
    pub level_up_decisions: Vec<LevelUpDecision>,
}

impl EntityTemplate for CharacterTemplate {
    type TemplateError = ApplyLevelUpError;

    fn spawn(
        &self,
        engine_state: &mut EngineState,
        id: Option<Entity>,
    ) -> Result<Entity, Self::TemplateError> {
        let character = Character::new(self.name.clone());
        let entity = entities::common::spawn_bundle(engine_state, character, id);
        if let Err(error) = systems::level_up::apply_level_up_decision(
            engine_state,
            entity,
            self.levels,
            &self.level_up_decisions,
        ) {
            // Don't leave a half-built character behind
            engine_state.despawn(entity).unwrap();
            return Err(error);
        }

        systems::helpers::get_component_mut::<CharacterLevels>(&mut engine_state.world, entity)
            .add_experience(
                rules()
                    .experience_per_level
                    .get(&self.levels)
                    .cloned()
                    .unwrap_or(0),
            );

        Ok(entity)
    }
}

#[derive(Bundle, Clone)]
pub struct Monster {
    pub entity_kind: EntityKind,
    pub name: Name,
    // Monsters can be player controlled e.g. if they're Mind Controlled
    pub brain: AIControllerId,
    pub pose: Pose,
    pub time: EntityClock,
    pub activity_state: ActivityState,
    pub combat_state: CombatState,
    pub challenge_rating: ChallengeRating,
    pub hit_points: HitPoints,
    pub life_state: LifeState,
    pub death_policy: DeathPolicy,
    pub size: CreatureSize,
    pub creature_type: CreatureType,
    pub speed: Speed,
    pub abilities: AbilityScoreMap,
    pub skills: SkillSet,
    pub saving_throws: SavingThrowSet,
    pub resistances: DamageResistances,
    // TODO: alignment?
    // TODO: ArmorClass or just Loadout?
    pub loadout: Loadout,
    pub inventory: Inventory,
    pub spellbook: Spellbook,
    pub resources: ResourceMap,
    pub effects: EffectManager,
    pub actions: ActionMap,
    pub action_execution: Option<ActionExecution>,
    pub execution_mailbox: ExecutionMailbox,
    pub cooldowns: ActionCooldownMap,
    pub weapon_proficiencies: WeaponProficiencyMap,
    pub armor_training: ArmorTrainingMap,
    pub factions: FactionSet,
    pub scratchpad: Scratchpad,
    pub resting: Option<RestKind>,
}

impl Monster {
    pub fn new(
        name: Name,
        brain: AIControllerId,
        challenge_rating: ChallengeRating,
        hit_points: HitPoints,
        size: CreatureSize,
        creature_type: CreatureType,
        speed: Speed,
        abilities: AbilityScoreMap,
        factions: FactionSet,
    ) -> Self {
        Self {
            entity_kind: EntityKind::Monster,
            name,
            brain,
            pose: Pose::default(),
            time: EntityClock::new(),
            activity_state: ActivityState::default(),
            combat_state: CombatState::default(),
            challenge_rating,
            hit_points,
            life_state: LifeState::Normal,
            death_policy: DeathPolicy::Die,
            size,
            creature_type,
            speed,
            abilities,
            skills: SkillSet::default(),
            saving_throws: SavingThrowSet::default(),
            resistances: DamageResistances::default(),
            loadout: Loadout::default(),
            inventory: Inventory::default(),
            spellbook: Spellbook::new(),
            resources: ResourceMap::default(),
            effects: EffectManager::new(),
            actions: DEFAULT_ACTIONS.clone(),
            action_execution: None,
            execution_mailbox: None,
            cooldowns: ActionCooldownMap::default(),
            weapon_proficiencies: WeaponProficiencyMap::default(),
            armor_training: ArmorTrainingMap::default(),
            factions,
            scratchpad: Scratchpad::default(),
            resting: None,
        }
    }
}

pub struct MonsterUpdater;

impl EntityUpdater for MonsterUpdater {
    fn should_update(&self, engine_state: &EngineState, entity: Entity) -> bool {
        should_update(engine_state, entity)
    }

    fn update(&self, engine_state: &mut EngineState, delta_time: f32, entity: Entity) {
        update(engine_state, delta_time, entity);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonsterTemplate {
    pub monster_id: MonsterId,
}

#[derive(Debug, Clone)]
pub enum MonsterTemplateError {
    MonsterNotFound(MonsterId),
    Spawn(SpawnMonsterError),
}

impl EntityTemplate for MonsterTemplate {
    type TemplateError = MonsterTemplateError;

    fn spawn(
        &self,
        engine_state: &mut EngineState,
        id: Option<Entity>,
    ) -> Result<Entity, Self::TemplateError> {
        systems::monsters::spawn_at(engine_state, &self.monster_id, id).map_err(|error| match error
        {
            SpawnMonsterError::UnknownMonster(id) => MonsterTemplateError::MonsterNotFound(id),
            error => MonsterTemplateError::Spawn(error),
        })
    }
}

fn should_update(engine_state: &EngineState, entity: Entity) -> bool {
    if let Some(scope) = engine_state.scope_for_entity(entity)
        && let Some(pending_event) = scope.pending_events().front()
    {
        pending_event.blocked_by.contains(&entity)
    } else {
        true
    }
}

fn update(engine_state: &mut EngineState, delta_time: f32, entity: Entity) {
    let time_step = TimeStep::RealTime {
        delta_seconds: delta_time,
    };

    systems::time::advance_time(engine_state, entity, time_step);

    update_effects(engine_state, entity);

    handle_ai(engine_state, entity);

    update_activity(engine_state, delta_time, entity);
}

fn update_effects(engine_state: &mut EngineState, entity: Entity) {
    let marked_effects =
        systems::effects::effects_mut(&mut engine_state.world, entity).take_marked_for_removal();
    if !marked_effects.is_empty() {
        systems::effects::remove_effects(
            engine_state,
            entity,
            &marked_effects.into_iter().collect::<Vec<_>>(),
        );
    }
}

fn handle_ai(engine_state: &mut EngineState, entity: Entity) {
    if systems::control::controller(engine_state, entity).is_none()
        && systems::helpers::get_component::<ActivityState>(&engine_state.world, entity).is_idle()
        && let Some(prompt) = engine_state.next_prompt_entity(entity).cloned()
        && prompt.kind.actors().contains(&entity)
    {
        if let Some(activity) = systems::ai::decide_activity(engine_state, &prompt, entity) {
            let result = engine_state.submit_activity(activity);
            info!("AI submitted activity: {:?}", result);
        } else {
            // Ended outside the log line, which runs only when INFO is enabled
            let ended = systems::combat::end_turn(engine_state, entity);
            info!(
                "Entity {:?} has no decided activity, ending turn: {:?}",
                entity, ended
            );
        }
    }
}

fn update_activity(engine_state: &mut EngineState, delta_time: f32, entity: Entity) {
    let tag = systems::helpers::get_component::<ActivityState>(&engine_state.world, entity).tag();

    match tag {
        ActivityStateTag::Idle => { /* Do nothing */ }
        ActivityStateTag::Moving => update_moving(engine_state, delta_time, entity),
        ActivityStateTag::Acting => update_acting(engine_state, delta_time, entity),
        ActivityStateTag::Displaced => update_displaced(engine_state, delta_time, entity),
    }
}

fn update_moving(engine_state: &mut EngineState, delta_time: f32, entity: Entity) {
    // A creature at 0 Hit Points walks no further: an opportunity attack that
    // drops it ends the walk it was waiting to finish.
    if !systems::health::is_alive(&engine_state.world, entity) {
        systems::helpers::get_component_mut::<ActivityState>(&mut engine_state.world, entity)
            .set_idle();
        return;
    }

    let target_point = {
        let activity =
            systems::helpers::get_component::<ActivityState>(&engine_state.world, entity);
        let ActivityState::Moving {
            path,
            current_target,
            ..
        } = &*activity
        else {
            return;
        };

        if *current_target >= path.points.len() {
            warn!(
                "Current target index {} is out of bounds for path with length {}. Target appears to have reached goal, but follow up state was not set correctly. Did the action submission fail?",
                current_target,
                path.points.len()
            );
            None
        } else {
            Some(path.points[*current_target])
        }
    };

    let Some(target_point) = target_point else {
        warn!(
            "Entity {:?} is moving but has no target point. Setting to idle.",
            entity
        );
        systems::helpers::get_component_mut::<ActivityState>(&mut engine_state.world, entity)
            .set_idle();
        return;
    };

    let position = systems::geometry::get_foot_position(&engine_state.world, entity).unwrap();
    let direction = target_point - position;
    let distance_to_target = direction.norm();
    let movement_distance = (MOVEMENT_SPEED * delta_time).min(distance_to_target);

    if distance_to_target != 0.0 {
        systems::movement::move_entity(
            engine_state,
            entity,
            &(position + direction.normalize() * movement_distance),
            MoveMode::Voluntary,
        );
    }

    // Haven't reached the target yet
    if distance_to_target > movement_distance {
        return;
    }

    // Actually reached the target. We're reborrowing since moving can trigger an
    // opportunity attack which can change the activity state
    let follow_up = {
        let Ok(mut activity) = engine_state.world.get::<&mut ActivityState>(entity) else {
            return;
        };
        let ActivityState::Moving {
            path,
            current_target,
            action,
            ..
        } = &mut *activity
        else {
            return;
        };

        let path_length = path.points.len();
        *current_target += 1;

        // Haven't reached the end of the path yet
        if *current_target < path_length {
            return;
        }

        // Reached the end of the path
        debug!("Entity {:?} reached destination {:?}", entity, target_point);

        let follow_up = action.take();
        if follow_up.is_none() {
            debug!(
                "Entity {:?} has no follow-up action, setting to idle",
                entity
            );
            activity.set_idle();
        }
        follow_up
    };

    let Some(action_decision) = follow_up else {
        return;
    };

    debug!(
        "Entity {:?} has a follow-up action, setting to act after movement",
        entity
    );
    if let Err(error) = engine_state.submit_decision(action_decision) {
        error!("Failed to submit action decision: {:?}", error);
    }
}

fn update_acting(engine_state: &mut EngineState, delta_time: f32, entity: Entity) {
    let status = systems::actions::execution_status(engine_state, entity);

    let (advance, finished) = {
        let Ok(mut activity) = engine_state.world.get::<&mut ActivityState>(entity) else {
            return;
        };
        let ActivityState::Acting {
            timeline:
                ActionTimeline {
                    total_duration,
                    perform_time,
                    step_spacing,
                },
            elapsed_time,
            phase_cooldown,
            blocking_event,
            interrupted_walk,
        } = &mut *activity
        else {
            return;
        };

        *elapsed_time += delta_time;

        let mut advance = false;
        if *elapsed_time >= *perform_time && status == Some(ExecutionStatus::Running) {
            *phase_cooldown += delta_time;

            if *phase_cooldown >= *step_spacing {
                debug!(
                    "Action phase cooldown elapsed for entity {:?}, advancing execution",
                    entity
                );
                *phase_cooldown = 0.0;
                advance = true;
            }
        }

        let finished = *elapsed_time >= *total_duration
            && status.is_none_or(|status| status == ExecutionStatus::Done);

        if finished {
            debug!(
                "Entity {:?} finished action after {:?} seconds",
                entity, total_duration
            );

            let scope = engine_state.scope_id_for_entity(entity);
            if let Some(blocking_event) = blocking_event {
                engine_state
                    .prompts
                    .scope_mut(scope)
                    .clear_blocker(blocking_event, entity);
            }

            // A reaction taken mid-walk hands the creature back to its walk.
            match interrupted_walk.take() {
                Some(walk) => *activity = *walk,
                None => activity.set_idle(),
            }
        }

        (advance, finished)
    };

    if advance {
        systems::actions::advance_execution(engine_state, entity);
    }

    if !finished {
        return;
    }

    debug!(
        "Action completed for entity {:?}, clearing blockers and resuming pending events if ready",
        entity
    );

    systems::helpers::get_component_mut::<Option<ActionExecution>>(&mut engine_state.world, entity)
        .take();

    // The Cleave mastery's attack, readied by a hit of the action just over
    systems::mastery::after_action(engine_state, entity);
    // Horde Breaker's second attack, readied by an attack of the action just over
    systems::horde_breaker::after_action(engine_state, entity);
    // Chromatic Orb's leap, readied by a hit of the action just over
    systems::chromatic_orb::after_action(engine_state, entity);
    // The Metamagic options of the spell just cast are spent
    systems::metamagic::after_action(engine_state, entity);

    let scope = engine_state.scope_id_for_entity(entity);
    engine_state.resume_pending_events_if_ready(scope);
}

fn update_displaced(engine_state: &mut EngineState, delta_time: f32, entity: Entity) {
    let (new_position, fall_distance) = {
        let Ok(mut activity) = engine_state.world.get::<&mut ActivityState>(entity) else {
            return;
        };
        let ActivityState::Displaced {
            trajectory,
            elapsed_time,
        } = &mut *activity
        else {
            return;
        };

        let (max_time, origin_y) = (trajectory.max_time, trajectory.origin.y);

        *elapsed_time += delta_time;
        let new_position = trajectory.position_at_time(elapsed_time.min(max_time));

        if *elapsed_time < max_time {
            (new_position, None)
        } else {
            debug!(
                "Entity {:?} finished displacement after {:?} seconds",
                entity, max_time
            );
            (
                new_position,
                Some(Length::new::<meter>(origin_y - new_position.y)),
            )
        }
    };

    systems::movement::move_entity(engine_state, entity, &new_position, MoveMode::Displace);

    let Some(fall_distance) = fall_distance else {
        return;
    };

    systems::movement::apply_fall_damage(engine_state, entity, fall_distance);

    let Ok(mut activity) = engine_state.world.get::<&mut ActivityState>(entity) else {
        return;
    };
    if matches!(*activity, ActivityState::Displaced { .. }) {
        activity.set_idle();
    }
}
