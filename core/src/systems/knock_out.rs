//! Knocking out a creature (SRD 5.2.1, Damage and Healing): an attacker whose melee
//! attack would reduce a creature to 0 Hit Points can leave it at 1 Hit Point with
//! the Unconscious condition instead. The condition lasts for a Short Rest, and ends
//! early if the creature regains any Hit Points or if someone gives it first aid, an
//! action and a DC 10 Wisdom (Medicine) check (`action.help.first_aid`).
//!
//! The choice is the attacker's: [`spare`] says beforehand which creatures it means to
//! leave alive, and it holds until it is taken back. The creature that is knocked out
//! holds `effect.knocked_out`, with Unconscious its child, for an hour. Its
//! life state stays `Normal`, as it is above 0 Hit Points.
//!
//! A creature immune to Unconscious can't be knocked out: the blow falls as any other.

use std::collections::HashSet;

use hecs::{Entity, World};

use crate::{
    components::{
        actions::action::{ActionCondition, ActionConditionResolution, ActionContext},
        effects::effect::{EffectEntiyReference, EffectInstanceTemplate, EffectLifetimeTemplate},
        health::hit_points::HitPoints,
        id::{ActionId, ActionVariantId, EffectId},
        modifier::ModifierSource,
        time::{TimeDuration, TurnBoundary},
    },
    engine::{action_prompt::ActionData, engine_state::EngineState},
    systems,
};

/// How long a creature lies knocked out: the Short Rest it starts, 1 hour
const DURATION_SECONDS: f32 = 60.0 * 60.0;

/// The creatures an attacker means to leave alive
#[derive(Debug, Clone, Default)]
struct Spared(HashSet<Entity>);

/// The mark of a creature knocked out by a melee attack
pub fn knocked_out() -> EffectId {
    EffectId::new("nat20_core", "effect.knocked_out")
}

/// Whether the creature lies knocked out, at 1 Hit Point
pub fn is_knocked_out(world: &World, entity: Entity) -> bool {
    let knocked_out = knocked_out();
    systems::effects::effects(world, entity)
        .values()
        .any(|instance| instance.effect_id == knocked_out)
}

/// `attacker` means to leave `target` alive (`alive`), or no longer does. Only its
/// melee attacks can: see [`can_spare`].
pub fn spare(world: &mut World, attacker: Entity, target: Entity, alive: bool) {
    if let Ok(mut spared) = world.get::<&mut Spared>(attacker) {
        if alive {
            spared.0.insert(target);
        } else {
            spared.0.remove(&target);
        }
        return;
    }
    if alive {
        let _ = world.insert_one(attacker, Spared(HashSet::from([target])));
    }
}

/// Whether `actor` can knock a creature out with the action: a melee attack
/// ([`is_melee_attack`])
pub fn can_spare(
    world: &World,
    actor: Entity,
    action_id: &ActionId,
    variant: Option<&ActionVariantId>,
    context: &ActionContext,
) -> bool {
    is_melee_attack(world, actor, action_id, variant, context)
}

/// Whether the action is an attack in melee: with a weapon, unarmed or with a spell (Shocking
/// Grasp). A thrown weapon is a ranged attack.
pub(crate) fn is_melee_attack(
    world: &World,
    actor: Entity,
    action_id: &ActionId,
    variant: Option<&ActionVariantId>,
    context: &ActionContext,
) -> bool {
    if context.attack.is_some() {
        return context.is_melee_attack();
    }
    let attack_roll = systems::actions::get_action(action_id).is_some_and(|action| {
        action
            .kind
            .phases(variant)
            .iter()
            .any(|phase| matches!(phase.condition, ActionCondition::AttackRoll(_)))
    });
    attack_roll
        && systems::actions::targeting_context(world, actor, action_id, context)
            .range
            .is_melee()
}

/// The creature whose melee attack deals the damage, if one does
pub(crate) fn striker(
    world: &World,
    action: Option<&ActionData>,
    resolution: Option<&ActionConditionResolution>,
) -> Option<Entity> {
    let action = action?;
    let actor = action.actor.id();
    (resolution?.is_attack_roll()
        && can_spare(
            world,
            actor,
            &action.action_id,
            action.variant.as_ref(),
            &action.context,
        ))
    .then_some(actor)
}

/// Damage of a melee attack by `attacker` has just reduced `target` from above 0 to 0
/// Hit Points: if the attacker means to spare it, it is at 1 Hit Point and knocked out.
pub(crate) fn on_reduced_to_zero(engine_state: &mut EngineState, target: Entity, attacker: Entity) {
    let spared = engine_state
        .world
        .get::<&Spared>(attacker)
        .is_ok_and(|spared| spared.0.contains(&target));
    if !spared
        || systems::effects::is_immune(
            &engine_state.world,
            target,
            &systems::unconscious::unconscious(),
        )
    {
        return;
    }
    // Left at 1 Hit Point by the damage, which is no healing
    if let Ok(mut hit_points) = engine_state.world.get::<&mut HitPoints>(target) {
        hit_points.restore(1);
    }
    if is_knocked_out(&engine_state.world, target) {
        return;
    }
    systems::effects::add_effect_template(
        engine_state,
        attacker,
        target,
        ModifierSource::Custom("Knocked out".to_string()),
        &EffectInstanceTemplate {
            effect_id: knocked_out(),
            lifetime: EffectLifetimeTemplate::TurnBoundary {
                entity: EffectEntiyReference::Target,
                boundary: TurnBoundary::End,
                duration: TimeDuration::from_seconds(DURATION_SECONDS),
            },
            end_condition: None,
            grapple: None,
        },
        None,
        ActionConditionResolution::Unconditional,
    );
}

/// A creature knocked out that has regained any Hit Points comes to
pub fn settle(engine_state: &mut EngineState) {
    let awake: Vec<Entity> = {
        let world = &engine_state.world;
        world
            .query::<(Entity, &HitPoints)>()
            .iter()
            .filter(|(entity, hit_points)| {
                hit_points.current() > 1 && is_knocked_out(world, *entity)
            })
            .map(|(entity, _)| entity)
            .collect()
    };
    for entity in awake {
        systems::effects::end_condition(engine_state, entity, &knocked_out());
    }
}
