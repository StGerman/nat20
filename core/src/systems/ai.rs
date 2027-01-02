use hecs::{Entity, World};

use crate::{
    components::{
        actions::{
            action::{ActionCondition, ActionKind, ActionPayloadComponent},
            targeting::EntityFilter,
        },
        activity::Activity,
        effects::effect::EffectKind,
        faction::Attitude,
        id::{AIControllerId, ActionVariantId},
    },
    engine::{
        action_prompt::{ActionData, ActionPrompt, ActionPromptKind},
        engine_state::EngineState,
    },
    registry::{self},
    systems,
};

pub fn decide_activity(
    engine_state: &mut EngineState,
    prompt: &ActionPrompt,
    actor: Entity,
) -> Option<Activity> {
    // A Resist or an order leaves the AI little to choose
    if matches!(prompt.kind, ActionPromptKind::Action { .. })
        && systems::compelled::leaves_no_choice(engine_state, actor)
    {
        return systems::compelled::decide(engine_state, actor);
    }

    // A turned Undead flees, and does nothing else
    if matches!(prompt.kind, ActionPromptKind::Action { .. })
        && systems::effects::has_effect(engine_state, actor, &systems::turn_undead::turned())
    {
        return systems::turn_undead::flight_goal(engine_state, actor).map(|goal| Activity::Move {
            entity: actor,
            goal,
        });
    }

    // One that was called obeys whoever called it
    if matches!(prompt.kind, ActionPromptKind::Action { .. })
        && systems::called::called(&engine_state.world, actor).is_some()
    {
        return systems::called::turn::decide(engine_state, actor);
    }

    // One that a phantasm hurts looks at it harder
    if matches!(prompt.kind, ActionPromptKind::Action { .. })
        && let Some(study) = systems::phantasm::studies(engine_state, actor)
    {
        return Some(study);
    }

    let controller_id =
        systems::helpers::get_component_clone::<AIControllerId>(&engine_state.world, actor);

    registry::ai::AI_CONTROLLER_REGISTRY
        .get(&controller_id)
        .unwrap()
        .decide(engine_state, prompt, actor)
}

pub fn recommeneded_target_attitude(
    _world: &World,
    _actor: Entity,
    action_kind: &ActionKind,
    variant: Option<&ActionVariantId>,
) -> Attitude {
    match action_kind {
        ActionKind::Standard { .. } | ActionKind::Variant { .. } => {
            for (phase, component) in action_kind.phases(variant).iter().flat_map(|phase| {
                phase
                    .payload
                    .components()
                    .iter()
                    .map(move |component| (phase, component))
            }) {
                match component {
                    ActionPayloadComponent::Damage { .. } => return Attitude::Hostile,
                    ActionPayloadComponent::Effect(effect_instance_template) => {
                        return match effect_instance_template.effect().kind {
                            EffectKind::Buff => Attitude::Friendly,
                            EffectKind::Debuff => Attitude::Hostile,
                        };
                    }
                    ActionPayloadComponent::Healing(_) => {
                        return Attitude::Friendly;
                    }
                    ActionPayloadComponent::Reaction(_) => {
                        // TODO: Reactions can be hostile or friendly
                    }
                    ActionPayloadComponent::Displacement(_) => return Attitude::Hostile,
                    ActionPayloadComponent::LifeState(_) => return Attitude::Friendly,
                    ActionPayloadComponent::EndCondition(_) => return Attitude::Friendly,
                    // The target laid the condition on the actor (its grappler)
                    ActionPayloadComponent::EndConditionFromTarget(_) => {
                        return Attitude::Hostile;
                    }
                    ActionPayloadComponent::Make(_)
                    | ActionPayloadComponent::Table(_)
                    | ActionPayloadComponent::EffectIfFailedBy { .. }
                    | ActionPayloadComponent::Summon(_) => {}
                    // What a save guards against is an enemy's (the Rust Monster's
                    // Antennae). TODO: Other scripts can be hostile or friendly
                    ActionPayloadComponent::Script(_)
                        if matches!(phase.condition, ActionCondition::SavingThrow(_)) =>
                    {
                        return Attitude::Hostile;
                    }
                    ActionPayloadComponent::Script(_) => {}
                }
            }
            Attitude::Neutral
        }

        ActionKind::Reaction { .. } => {
            todo!()
        }
    }
}

pub fn possible_targets(engine_state: &EngineState, action_data: &ActionData) -> Vec<Entity> {
    let targeting = systems::actions::targeting_context_data(&engine_state.world, action_data);

    if let Some(encounter) = engine_state.encounter_for_entity(action_data.actor.id())
        && let Some(action) = systems::actions::get_action(&action_data.action_id)
    {
        // The filters are checked here rather than by the encounter, which has no actor to
        // check an attitude filter against
        let actor = action_data.actor.id();
        // Friends and foes are the driver's on a turn the actor is compelled
        let side = systems::compelled::decided_by(engine_state, actor);
        encounter
            .participants(&engine_state.world, &[EntityFilter::All])
            .into_iter()
            .filter(|target| {
                targeting
                    .allowed_entities
                    .iter()
                    .all(|filter| filter.matches_in(engine_state, *target, Some(actor)))
            })
            .filter(|target| {
                let target_attitude =
                    systems::factions::mutual_attitude(&engine_state.world, side, *target);
                let harms_itself = *target == actor && target_attitude == Attitude::Hostile;
                !harms_itself
                    && target_attitude
                        == recommeneded_target_attitude(
                            &engine_state.world,
                            action_data.actor.id(),
                            &action.kind,
                            action_data.variant.as_ref(),
                        )
            })
            .collect::<Vec<Entity>>()
    } else {
        Vec::new()
    }
}
