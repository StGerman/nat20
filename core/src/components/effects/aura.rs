//! A save that a creature's presence forces on another creature as that one
//! starts its turn near it (the Sea Hag's Vile Appearance: "Wisdom Saving
//! Throw: DC 11, any Beast or Humanoid that starts its turn within 30 feet of
//! the hag and can see the hag's true form. Failure: The target has the
//! Frightened condition until the start of its next turn. Success: The target
//! is immune to this hag's Vile Appearance for 24 hours.").
//!
//! The save is an ordinary save action in the registry, with the creature whose
//! effect names it (the aura's source) as its actor and the creature starting
//! its turn as its one target. The action's targeting says who it reaches: its
//! range, its line of sight ("can see"), and its target filters (creature
//! types, an immunity the source laid). The turn's start runs it at once, out of
//! the source's turn and with no resource spent, so it is resolved here rather
//! than by the action's timeline: the target saves against the action's DC, a
//! failure lays the action's effects with the source as their applier, and the
//! source's action riders see the result as they see any other (a success's
//! `on_success` immunity). Only effects are laid: an aura's other payloads are
//! not run.
//!
//! A dead or unconscious source projects nothing, and a creature is never its
//! own aura's target.

use hecs::Entity;
use tracing::debug;

use crate::{
    components::{
        actions::{
            action::{
                ActionCondition, ActionConditionResolution, ActionContext, ActionPayloadComponent,
                ActionResult, ActionResultComponent, EffectResult, EffectResultKind,
            },
            targeting::TargetInstance,
        },
        d20::{D20CheckDC, D20CheckResult},
        effects::effect_manager::EffectManager,
        health::life_state::LifeState,
        id::{ActionId, EntityIdentifier},
        modifier::ModifierSource,
        resource::ResourceAmountMap,
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    systems::{self, effects::EffectApplicationResult},
};

/// A benefit on Initiative rolls a creature's effect gives it and its allies
/// within `range_feet` (the Weapon of Warning: "you and allies within 30 feet
/// of you gain the following benefits ... Each subject has Advantage on its
/// Initiative rolls"). A dead or unconscious creature gives none
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct InitiativeAura {
    pub range_feet: u32,
    pub modifier: crate::registry::serialize::modifier::D20Modifier,
}

/// `entity`'s Initiative check, with what the initiative auras of the
/// creatures around it give it: its own, and those of its allies within range
pub fn initiative_check(
    engine_state: &EngineState,
    entity: Entity,
) -> crate::components::d20::D20Check {
    use crate::components::{
        faction::Attitude,
        skill::{Skill, SkillSet},
    };
    let world = &engine_state.world;
    let mut check = systems::helpers::get_component::<SkillSet>(world, entity)
        .get(&Skill::Initiative)
        .clone();
    for (source, effects) in world.query::<(Entity, &EffectManager)>().iter() {
        for instance in effects.values() {
            let Some(aura) = &instance.effect().initiative_aura else {
                continue;
            };
            let awake = world
                .get::<&LifeState>(source)
                .is_ok_and(|life_state| *life_state == LifeState::Normal);
            let reaches = source == entity
                || (systems::factions::attitude_from_to(world, source, entity)
                    == Attitude::Friendly
                    && systems::geometry::distance_between_entities(world, source, entity)
                        .is_some_and(|distance| {
                            distance.get::<uom::si::length::foot>() <= aura.range_feet as f32
                        }));
            if awake && reaches {
                aura.modifier.apply(
                    &mut check,
                    ModifierSource::Effect(instance.effect_id.clone()),
                );
            }
        }
    }
    check
}

/// Runs every aura near `entity` as it starts its turn.
pub fn on_turn_start(engine_state: &mut EngineState, entity: Entity) {
    let sources: Vec<(Entity, ActionId)> = engine_state
        .world
        .query::<(Entity, &EffectManager)>()
        .iter()
        .filter(|(source, _)| *source != entity)
        .flat_map(|(source, effects)| {
            effects
                .values()
                .filter_map(|instance| instance.effect().turn_start_aura.clone())
                .map(move |action| (source, action))
                .collect::<Vec<_>>()
        })
        .collect();
    for (source, action_id) in sources {
        let awake = engine_state
            .world
            .get::<&LifeState>(source)
            .is_ok_and(|life_state| *life_state == LifeState::Normal);
        if awake && !systems::ethereal::apart(&engine_state.world, source, entity) {
            run(engine_state, source, entity, &action_id);
        }
    }
}

fn run(engine_state: &mut EngineState, source: Entity, target: Entity, action_id: &ActionId) {
    let Some(action) = systems::actions::get_action(action_id) else {
        debug!("Aura action {action_id} is not in the registry");
        return;
    };
    let context = ActionContext::empty();
    let target_instance =
        TargetInstance::entity(EntityIdentifier::from_world(&engine_state.world, target));
    // Range, line of sight and the target filters are the action's own
    let targeting =
        systems::actions::targeting_context(&engine_state.world, source, action_id, &context);
    if targeting
        .validate_targets(
            engine_state,
            source,
            std::slice::from_ref(&target_instance),
            &[],
        )
        .is_err()
    {
        return;
    }
    let action_data = ActionData::new(
        EntityIdentifier::from_world(&engine_state.world, source),
        action_id.clone(),
        context.clone(),
        ResourceAmountMap::new(),
        vec![target_instance],
    );

    for phase in action.kind.phases(None) {
        let ActionCondition::SavingThrow(saving_throw) = &phase.condition else {
            debug!("Aura action {action_id}: a phase without a saving throw is not run");
            continue;
        };
        let dc = saving_throw(&engine_state.world, source, &context);
        // The effects follow the save once it is settled, after any reaction
        // that changes it (Indomitable's reroll)
        let action = action_id.clone();
        let action_data = action_data.clone();
        let payload: Vec<ActionPayloadComponent> = phase.payload.components().to_vec();
        systems::d20::check_then(
            engine_state,
            target,
            &dc,
            Some(action_id),
            move |engine_state, save, dc| {
                after_save(
                    engine_state,
                    source,
                    target,
                    &action,
                    &action_data,
                    &payload,
                    dc,
                    save,
                );
            },
        );
    }
}

/// `target`'s save against the aura is settled: on a failure it gets the
/// phase's effects, and the source's riders see the result.
#[allow(clippy::too_many_arguments)]
fn after_save(
    engine_state: &mut EngineState,
    source: Entity,
    target: Entity,
    action_id: &ActionId,
    action_data: &ActionData,
    payload: &[ActionPayloadComponent],
    dc: &D20CheckDC,
    save: &D20CheckResult,
) {
    let context = &action_data.context;
    let resolution = ActionConditionResolution::Conditional {
        dc: dc.clone(),
        result: save.clone(),
    };

    let mut components = Vec::new();
    for component in payload {
        let ActionPayloadComponent::Effect(template) = component else {
            continue;
        };
        // For a saving throw, a "success" of the action is a failed save
        let result = if resolution.is_success() {
            match systems::effects::add_effect_template(
                engine_state,
                source,
                target,
                ModifierSource::Action(action_id.clone()),
                template,
                Some(context),
                resolution.clone(),
            ) {
                EffectApplicationResult::Added(_) => EffectResultKind::Applied,
                _ => EffectResultKind::None,
            }
        } else {
            EffectResultKind::None
        };
        components.push(ActionResultComponent::Effect(EffectResult {
            resolution: resolution.clone(),
            effects: vec![template.effect_id.clone()],
            result,
        }));
    }
    let result = ActionResult {
        target: EntityIdentifier::from_world(&engine_state.world, target),
        components,
    };
    engine_state.process_event(Event::new(EventKind::ActionResult {
        result: result.clone(),
        actor: Some(action_data.actor),
        action: Some(action_id.clone()),
    }));
    // The source's riders (Vile Appearance's immunity on a success)
    let hooks = systems::effects::effects(&engine_state.world, source)
        .collect_hooks(|effect| effect.on_action_result.as_ref());
    for hook in hooks {
        hook(engine_state, action_data, &result);
    }
}
