//! Sanctuary (SRD 5.2.1): "You ward a creature within range. Until the spell ends, any creature
//! who targets the warded creature with an attack roll or a damaging spell must succeed on a
//! Wisdom saving throw or either choose a new target or lose the attack or spell. This spell
//! doesn't protect the warded creature from areas of effect. The spell ends if the warded
//! creature makes an attack roll, casts a spell, or deals damage."
//!
//! The save is made once the action's costs are paid and before its phases start
//! ([`face_wards`]), against the spell save DC of whoever laid the ward. A success lets the
//! action through. On a failure the engine makes the choice, as it does for the Cleave mastery
//! and Chromatic Orb's leap: the new target is the hostile creature nearest the attacker that
//! no ward covers and the action can be aimed at, and with none of them the attack or the spell
//! is lost, its costs with it. What has no target to choose is lost at once: a reaction, which
//! answers what one creature did, and an attack that follows another at a creature beside its
//! target.
//!
//! An action aimed at several creatures (Magic Missile, Scorching Ray) makes one save for each
//! warded creature among them, and its darts or rays at that one move or are lost together.
//!
//! A smite (Divine Smite, Searing Smite) makes no save of its own. Its range is Self, and what it
//! deals is "extra" damage "from the attack", which made its save when it was aimed.
//!
//! The ward's end on the creature's own acts is [`crate::systems::invisible`]'s, by the
//! effect's `ends_on_attack_damage_or_spell`.

use hecs::Entity;
use parry3d::shape::Ball;
use uom::si::{f32::Length, length::meter};

use crate::{
    components::{
        ability::Ability,
        actions::{
            action::{ActionCondition, ActionContext, ActionPayloadComponent},
            targeting::{EntityFilter, TargetInstance, TargetingKind},
        },
        d20::D20CheckDC,
        faction::Attitude,
        id::{ActionId, EffectId, EntityIdentifier, SpellId},
    },
    engine::{action_prompt::ActionData, engine_state::EngineState},
    registry::registry::SpellsRegistry,
    systems,
};

/// The ward on a creature
pub fn warded() -> EffectId {
    EffectId::new("nat20_core", "effect.spell.sanctuary")
}

/// The spell, which the saves against the ward name
fn sanctuary() -> ActionId {
    ActionId::new("nat20_core", "action.sanctuary")
}

/// How much wider than the action's range the search for a new target is, for the bodies at
/// both ends of it
const BODIES: f32 = 6.0;

/// Begins an action whose costs are paid, once its maker has got past the ward of every
/// creature it targets; an action turned aside begins at its new target, or is lost
pub(crate) fn face_wards(engine_state: &mut EngineState, action: ActionData) {
    face_next(engine_state, action, Vec::new());
}

fn face_next(engine_state: &mut EngineState, action: ActionData, faced: Vec<Entity>) {
    let Some((holder, dc)) = next_ward(engine_state, &action, &faced) else {
        systems::actions::begin_action(engine_state, &action);
        return;
    };
    systems::d20::check_then(
        engine_state,
        action.actor.id(),
        &dc,
        Some(&sanctuary()),
        move |engine_state, result, dc| {
            let mut faced = faced.clone();
            faced.push(holder);
            if result.is_success(dc) {
                face_next(engine_state, action.clone(), faced);
                return;
            }
            match turned_aside(engine_state, &action, holder) {
                Some(action) => {
                    engine_state.event_log.turn_aside(&action);
                    face_next(engine_state, action, faced);
                }
                None => systems::actions::lose_action(engine_state, &action),
            }
        },
    );
}

/// The first warded creature the action targets that its maker hasn't faced yet, and the DC of
/// the save against its ward
fn next_ward(
    engine_state: &EngineState,
    action: &ActionData,
    faced: &[Entity],
) -> Option<(Entity, D20CheckDC)> {
    if !is_warded_against(engine_state, action) {
        return None;
    }
    let actor = action.actor.id();
    systems::actions::get_targeted_entities(engine_state, action, None)
        .into_iter()
        .filter(|target| *target != actor && !faced.contains(target))
        .find_map(|target| save_dc(engine_state, target).map(|dc| (target, dc)))
}

/// "with an attack roll or a damaging spell", and not "areas of effect"
fn is_warded_against(engine_state: &EngineState, data: &ActionData) -> bool {
    let Some(action) = systems::actions::get_action(&data.action_id) else {
        return false;
    };
    // An attack on a web is made against the web, not the creature it holds
    if crate::components::effects::web::attacks_web(&data.action_id) {
        return false;
    }
    let is_spell = SpellsRegistry::get(&SpellId::from(&data.action_id)).is_some();
    let harms = action
        .kind
        .phases(data.variant.as_ref())
        .iter()
        .any(|phase| {
            matches!(phase.condition, ActionCondition::AttackRoll(_))
                || (is_spell
                    && phase.payload.components().iter().any(|component| {
                        matches!(component, ActionPayloadComponent::Damage { .. })
                    }))
        });
    harms
        && matches!(
            systems::actions::targeting_context_data(&engine_state.world, data).kind,
            TargetingKind::Single | TargetingKind::Multiple { .. }
        )
}

/// The save a ward `caster` lays asks for: the caster's spell save DC, for the casting that lays
/// it. It stays what it was, whatever becomes of the caster. `None` for any other effect
pub(crate) fn ward(
    engine_state: &EngineState,
    caster: Entity,
    effect: &EffectId,
    context: Option<&ActionContext>,
) -> Option<D20CheckDC> {
    (*effect == warded()).then(|| {
        let context = context.cloned().unwrap_or_else(ActionContext::empty);
        systems::smites::spell_save_dc(engine_state, caster, &context, Ability::Wisdom)
    })
}

/// The DC of the save against `entity`'s ward. The highest counts where several cover it ("the
/// most potent effect", Spellcasting > Combining Spell Effects). `None` when none does
fn save_dc(engine_state: &EngineState, entity: Entity) -> Option<D20CheckDC> {
    systems::effects::effects(&engine_state.world, entity)
        .values()
        .filter_map(|instance| instance.ward.clone())
        .max_by_key(D20CheckDC::total)
}

/// The action with whatever it aimed at `holder` aimed at a new target, or without it; `None`
/// when that leaves it no target
fn turned_aside(
    engine_state: &EngineState,
    action: &ActionData,
    holder: Entity,
) -> Option<ActionData> {
    let at_holder = |target: &TargetInstance| {
        systems::actions::get_targeted_entities(engine_state, action, Some(vec![target.clone()]))
            .contains(&holder)
    };
    let (held, kept): (Vec<_>, Vec<_>) = action.targets.iter().cloned().partition(at_holder);
    let mut turned = action.clone();
    for next in new_targets(engine_state, action) {
        let next = TargetInstance::entity(EntityIdentifier::from_world(&engine_state.world, next));
        turned.targets = action
            .targets
            .iter()
            .map(|target| match held.contains(target) {
                true => next.clone(),
                false => target.clone(),
            })
            .collect();
        if can_be_aimed(engine_state, &turned) {
            return Some(turned);
        }
    }
    turned.targets = kept;
    (!turned.targets.is_empty()).then_some(turned)
}

fn can_be_aimed(engine_state: &EngineState, action: &ActionData) -> bool {
    systems::actions::targets_allowed(
        engine_state,
        action.actor.id(),
        &action.action_id,
        action.variant.as_ref(),
        &action.context,
        &action.resource_cost,
        &action.targets,
        &[],
    )
    .is_ok()
}

/// The creatures the action's maker may turn to, the nearest first: hostile to it, and under no
/// ward. None for an action that has one creature to be aimed at
fn new_targets(engine_state: &EngineState, action: &ActionData) -> Vec<Entity> {
    let follows_another = [
        systems::mastery::cleave(),
        systems::horde_breaker::horde_breaker(),
        systems::chromatic_orb::leap(),
    ]
    .contains(&action.action_id);
    if action.trigger_event.is_some() || follows_another {
        return Vec::new();
    }
    let world = &engine_state.world;
    let actor = action.actor.id();
    let Some(shape) = systems::geometry::get_shape(world, actor) else {
        return Vec::new();
    };
    let range = systems::actions::targeting_context_data(world, action)
        .range
        .max();
    let warded = warded();
    let mut near: Vec<(Length, Entity)> = systems::geometry::entities_in_shape(
        world,
        &Ball {
            radius: range.get::<meter>() + BODIES,
        },
        &shape.transform,
        &[EntityFilter::Creatures, EntityFilter::not_dead()],
        Some(actor),
    )
    .into_iter()
    .filter(|other| *other != actor)
    .filter(|other| systems::factions::mutual_attitude(world, actor, *other) == Attitude::Hostile)
    .filter(|other| !systems::effects::has_effect(engine_state, *other, &warded))
    .filter_map(|other| {
        systems::geometry::distance_between_entities(world, actor, other)
            .map(|distance| (distance, other))
    })
    .collect();
    near.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    near.into_iter().map(|(_, other)| other).collect()
}
