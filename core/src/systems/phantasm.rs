//! Phantasmal Force (SRD 5.2.1): a thing in one creature's mind, "no larger than a 10-foot Cube",
//! that hurts it where the thing stands.
//!
//! - The Cube stands where the target stood when the spell took hold, and it stays there
//!   ([`EffectInstance::place`]). Only its target perceives it, so nothing but that target meets
//!   it, and core draws it for no one.
//! - "On each of your turns, such a phantasm can deal 2d8 Psychic damage to the target if it is in
//!   the phantasm's area or within 5 feet of the phantasm": once as it is made, which the spell's
//!   own damage is, and then at the start of each later turn of the caster ([`on_turn_start`]).
//! - The target's way out is `action.study_phantasm`, an Intelligence (Investigation) check
//!   against the spell save DC it was made with. A scripted creature in the phantasm's reach
//!   spends its action on it ([`studies`]).

use hecs::{Entity, World};
use parry3d::{
    na::{Isometry3, Point3, Vector3},
    shape::Cuboid,
};
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

use crate::{
    components::{
        actions::{
            action::ActionContext, action_builder::ActionBuilder, targeting::TargetInstance,
        },
        activity::Activity,
        d20::D20CheckDC,
        damage::{DamageResistances, DamageType, MitigationOperation},
        dice::{DiceSet, DieSize},
        effects::{
            effect::{EffectInstance, EffectLifetime},
            effect_manager::EffectManager,
        },
        id::{ActionId, EffectId, EntityIdentifier},
        modifier::{ModifierKind, ModifierSource},
        resource::ResourceAmountMap,
        skill::Skill,
    },
    engine::{action_prompt::ActionData, engine_state::EngineState},
    systems,
};

const CUBE_FEET: f32 = 10.0;
const REACH_FEET: f32 = 5.0;

fn phantasm() -> EffectId {
    EffectId::new("nat20_core", "effect.spell.phantasmal_force")
}

/// Where the phantasm an effect of this id makes stands: under its target, whom it is laid on
pub(crate) fn place(world: &World, target: Entity, effect: &EffectId) -> Option<Point3<f32>> {
    if *effect != phantasm() {
        return None;
    }
    systems::geometry::get_foot_position(world, target)
}

/// Whether the creature is in the Cube that stands at `place`, or within 5 feet of it
fn reaches(world: &World, entity: Entity, place: &Point3<f32>) -> bool {
    let half = Length::new::<foot>(CUBE_FEET / 2.0).get::<meter>();
    let Some(body) = systems::geometry::get_shape(world, entity) else {
        return false;
    };
    let middle = Isometry3::translation(place.x, place.y + half, place.z);
    let cube = Cuboid::new(Vector3::repeat(half));
    parry3d::query::distance(&body.transform, body.shape.as_ref(), &middle, &cube)
        .is_ok_and(|away| away <= Length::new::<foot>(REACH_FEET).get::<meter>())
}

/// The phantasms that reach the creature where it stands
fn in_reach(world: &World, entity: Entity) -> Vec<EffectInstance> {
    let phantasm = phantasm();
    systems::effects::effects(world, entity)
        .values()
        .filter(|instance| instance.effect_id == phantasm)
        .filter(|instance| {
            instance
                .place
                .is_some_and(|place| reaches(world, entity, &place))
        })
        .cloned()
        .collect()
}

/// Whether the phantasm lasts past the turn that now starts
fn goes_on(instance: &EffectInstance) -> bool {
    match &instance.lifetime {
        EffectLifetime::TurnBoundary { remaining, .. } => remaining.as_turns() > 1,
        EffectLifetime::Permanent => true,
    }
}

/// The start of `caster`'s turn: their phantasms hurt whoever they reach
pub(crate) fn on_turn_start(engine_state: &mut EngineState, caster: Entity) {
    let world = &engine_state.world;
    let source = ModifierSource::Effect(phantasm());
    let minds: Vec<Entity> = world
        .query::<(Entity, &EffectManager)>()
        .iter()
        .map(|(entity, _)| entity)
        .collect();
    let hurt: Vec<(Entity, ActionData)> = minds
        .into_iter()
        .filter_map(|target| {
            let reaching = in_reach(world, target);
            let phantasm = reaching
                .iter()
                .find(|instance| instance.applier(world) == Some(caster) && goes_on(instance))?;
            Some((target, cast(world, caster, target, phantasm)?))
        })
        .collect();
    for (target, cast) in hurt {
        systems::health::take_damage_dealt_by(
            engine_state,
            target,
            ModifierKind::Dice(DiceSet::new(2, DieSize::D8)),
            DamageType::Psychic,
            &source,
            Some(&cast),
        );
    }
}

/// The casting a phantasm comes from, whose damage its own is
fn cast(
    world: &World,
    caster: Entity,
    target: Entity,
    phantasm: &EffectInstance,
) -> Option<ActionData> {
    let ModifierSource::Action(action_id) = &phantasm.source else {
        return None;
    };
    let context = ActionContext {
        spell: phantasm.spell.clone(),
        ..ActionContext::empty()
    };
    Some(ActionData::new(
        EntityIdentifier::from_world(world, caster),
        action_id.clone(),
        context,
        ResourceAmountMap::new(),
        vec![TargetInstance::entity(EntityIdentifier::from_world(
            world, target,
        ))],
    ))
}

/// The check that sees through the phantasm in `entity`'s mind: "an Intelligence (Investigation)
/// check against your spell save DC"
pub fn study_dc(engine_state: &EngineState, entity: Entity, skill: Skill) -> D20CheckDC {
    systems::smites::laid_dc(engine_state, entity, &phantasm(), skill)
}

/// What a scripted creature does about a phantasm that hurts it: it studies it, if it still has
/// its action. One that is out of its reach, or that it can't hurt, it leaves be
pub fn studies(engine_state: &EngineState, entity: Entity) -> Option<Activity> {
    let world = &engine_state.world;
    if in_reach(world, entity).is_empty() || is_immune(world, entity) {
        return None;
    }
    let study = ActionId::new("nat20_core", "action.study_phantasm");
    let mut builder = ActionBuilder::available(engine_state, entity);
    builder.action(engine_state, &study);
    builder.build(engine_state).ok()
}

fn is_immune(world: &World, entity: Entity) -> bool {
    world
        .get::<&DamageResistances>(entity)
        .ok()
        .and_then(|resistances| resistances.effective_resistance(DamageType::Psychic))
        .is_some_and(|effect| effect.operation == MitigationOperation::Immunity)
}
