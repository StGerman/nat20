use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use hecs::Entity;
use rand::{
    RngExt,
    seq::{IndexedRandom, IteratorRandom},
};
use tracing::{debug, error};

use crate::{
    components::{
        actions::{
            action::ActionContext,
            action_builder::{ActionBuilder, ActionBuilderState, ReactionBuilder},
            targeting::TargetingKind,
        },
        activity::Activity,
        ai::AIController,
        id::{AIControllerId, ActionId, ActionVariantId},
        resource::ResourceAmountMap,
        rng,
    },
    engine::{
        action_prompt::{ActionData, ActionPrompt, ActionPromptKind},
        engine_state::EngineState,
    },
    systems::{self},
};

pub static AI_CONTROLLER_REGISTRY: LazyLock<HashMap<AIControllerId, Box<dyn AIController>>> =
    LazyLock::new(|| {
        HashMap::from([(
            RANDOM_CONTROLLER_ID.clone(),
            Box::new(RandomController) as Box<dyn AIController>,
        )])
    });

pub static RANDOM_CONTROLLER_ID: LazyLock<AIControllerId> =
    LazyLock::new(|| AIControllerId::new("nat20_core", "ai_controller.random"));

pub struct RandomController;

impl AIController for RandomController {
    fn decide(
        &self,
        engine_state: &mut EngineState,
        prompt: &ActionPrompt,
        actor: Entity,
    ) -> Option<Activity> {
        let rng = &mut rng::rng();

        match &prompt.kind {
            ActionPromptKind::Action { actor } => random_action(engine_state, *actor, rng),

            ActionPromptKind::Reactions { options, .. } => {
                let mut reaction_builder = ReactionBuilder::new(engine_state, actor);

                reaction_builder.option_index(rng.random_range(0..options.get(&actor)?.len()));

                match reaction_builder.build() {
                    Ok(reaction) => Some(reaction),
                    Err(error) => {
                        error!("AI actor {:?} failed to build reaction: {:?}", actor, error);
                        None
                    }
                }
            }
        }
    }
}

/// Builds a random action one choice at a time, until it can be built or nothing is
/// left to pick
fn random_action(
    engine_state: &mut EngineState,
    actor: Entity,
    rng: &mut impl RngExt,
) -> Option<Activity> {
    let mut action_builder = ActionBuilder::available(engine_state, actor);
    // Actions that turned out to have nothing the actor can do with them:
    // no possible targets, e.g. Help's Stabilize when nobody is dying, or no
    // variant it can use
    let mut unusable = HashSet::new();

    loop {
        let state = match action_builder.state() {
            Ok(state) => state,
            Err(error) => {
                error!("Failed to build action: {:?}", error);
                return None;
            }
        };

        match state {
            ActionBuilderState::Action { actions } => {
                let action = actions
                    .keys()
                    .filter(|action| !unusable.contains(*action))
                    .choose(rng)
                    .cloned()?;
                action_builder.action(engine_state, &action);
            }

            ActionBuilderState::Variant {
                action,
                contexts_and_costs,
                variants,
            } => {
                let variant = usable_variant(
                    engine_state,
                    actor,
                    action,
                    contexts_and_costs,
                    variants,
                    rng,
                );
                if let Some(variant) = variant {
                    action_builder.variant(&engine_state.world, &variant);
                } else {
                    // Pick again among the other actions
                    unusable.insert(action.clone());
                    action_builder = ActionBuilder::available(engine_state, actor);
                }
            }

            ActionBuilderState::Context {
                contexts_and_costs, ..
            } => {
                action_builder.context_index(
                    &engine_state.world,
                    rng.random_range(0..contexts_and_costs.len()),
                );
            }

            // The targets were populated on the previous iteration
            ActionBuilderState::Targets { action, .. } if !action.targets.is_empty() => {
                return match action_builder.build(engine_state) {
                    Ok(activity) => Some(activity),
                    Err(error) => {
                        error!("AI actor {:?} failed to build action: {:?}", actor, error);
                        None
                    }
                };
            }

            ActionBuilderState::Targets { action, .. } => {
                if let Some(targets) = random_targets(engine_state, actor, action, rng) {
                    for target in targets {
                        action_builder.target_entity(engine_state, target);
                    }
                } else {
                    // Pick again among the other actions
                    unusable.insert(action.action_id.clone());
                    action_builder = ActionBuilder::available(engine_state, actor);
                }
            }
        }
    }
}

/// One of the variants the actor can use, e.g. Help with a skill it is proficient in
fn usable_variant(
    engine_state: &EngineState,
    actor: Entity,
    action: &ActionId,
    contexts_and_costs: &[(ActionContext, ResourceAmountMap)],
    variants: &[ActionVariantId],
    rng: &mut impl RngExt,
) -> Option<ActionVariantId> {
    let usable = |variant: &ActionVariantId| {
        // It has nothing of its own to say
        systems::compelled::may_say(action, Some(variant), None).is_ok()
            && contexts_and_costs.iter().any(|(context, cost)| {
                systems::actions::action_usable(
                    engine_state,
                    actor,
                    action,
                    Some(variant),
                    context,
                    cost,
                    &[],
                )
                .is_ok()
            })
    };
    let variant = variants
        .iter()
        .filter(|variant| usable(variant))
        .choose(rng)
        .cloned();
    if variant.is_none() {
        debug!(
            "AI actor {:?} has no usable variant for action: {:?}",
            actor, action
        );
    }
    variant
}

/// Whom to aim `action` at, or `None` when the AI has nothing to aim it at
fn random_targets(
    engine_state: &EngineState,
    actor: Entity,
    action: &ActionData,
    rng: &mut impl RngExt,
) -> Option<Vec<Entity>> {
    let possible_targets = systems::ai::possible_targets(engine_state, action);

    if possible_targets.is_empty() {
        debug!(
            "AI actor {:?} has no possible targets for action: {:?}",
            actor, action.action_id
        );
        return None;
    }

    match systems::actions::targeting_context_data(&engine_state.world, action).kind {
        TargetingKind::SelfTarget => Some(vec![actor]),

        TargetingKind::Single => possible_targets.choose(rng).map(|target| vec![*target]),

        TargetingKind::Multiple {
            max_targets,
            allow_duplicates: true,
        } => Some(possible_targets.iter().copied().sample(rng, max_targets)),

        TargetingKind::Multiple {
            max_targets,
            allow_duplicates: false,
        } => {
            let max_unique_targets = max_targets.min(possible_targets.len());
            Some(possible_targets[0..max_unique_targets].to_vec())
        }

        TargetingKind::Area { .. } => {
            // The random AI can't aim an area yet, so it picks again among the
            // other actions rather than panic (a Dragonborn's Breath Weapon is
            // open to every Dragonborn, whatever its class)
            debug!(
                "AI actor {:?} can't aim area action: {:?}",
                actor, action.action_id
            );
            None
        }
    }
}
