//! Familiars (SRD 5.2.1, Find Familiar; the Druid's Wild Companion; the Warlock's Pact of the
//! Chain): called creatures whose terms say so
//! ([`CallTerms::familiar`](crate::components::called::CallTerms::familiar)).
//!
//! - "You can't have more than one familiar at a time. If you cast this spell while you have a
//!   familiar, you instead cause it to adopt a new eligible form": the new form is a creature of
//!   its own, which appears where the old one was ([`take_place`]).
//! - "As a Magic action, you can temporarily dismiss the familiar to a pocket dimension": what
//!   sending it away does ([`leave`]). It keeps its Hit Points there, and nothing else. "As a Magic
//!   action while it is temporarily dismissed, you can cause it to reappear in an unoccupied space
//!   within 30 feet of you" ([`bring_back`]).
//! - "When you cast a spell with a range of touch, your familiar can deliver the touch. Your
//!   familiar must be within 100 feet of you, and it must take a Reaction to deliver the touch
//!   when you cast the spell" ([`delivers`]): it touches whoever its caster can't.
//! - Pact of the Chain: "when you take the Attack action, you can forgo one of your own attacks to
//!   allow your familiar to make one attack of its own with its Reaction" ([`strike`]).
//!
//! While its caller has one, an effect on them offers what else they can do with it.

use hecs::{Entity, World};
use uom::si::{f32::Length, length::foot};

use super::{Call, CallError, Called, CalledEnd, called, called_by, end, free_spot, orders};
use crate::{
    components::{
        actions::{
            action::ActionContext,
            targeting::{TargetInstance, TargetingContext, TargetingKind},
        },
        called::{CallDuration, Pocketed},
        health::hit_points::HitPoints,
        id::{ActionId, EffectId, EntityIdentifier, ResourceId, SpellId},
        modifier::ModifierSource,
        resource::{ResourceAmount, ResourceAmountMap},
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
        geometry::WorldGeometry,
    },
    entities::common::place_creature,
    registry::registry::SpellsRegistry,
    systems::{
        self,
        actions::{ActionUsabilityCheck, ActionUsabilityError},
        called::orders::OrderError,
        geometry::Pose,
    },
};

/// How far from the old form the new one may appear, in feet
const NEW_FORM_WITHIN: f32 = 10.0;
/// Touch, in feet: the engine writes it as a range of 5 feet
const TOUCH_FEET: f32 = 5.0;
/// How far from its caster a familiar can deliver a touch, in feet
const TOUCH_WITHIN: f32 = 100.0;
/// A strike within 5 feet that is no touch: Flame Blade's "melee spell attack with the fiery blade"
const NO_TOUCH: &str = "spell.flame_blade_strike";

fn bond() -> EffectId {
    EffectId::new("nat20_core", "effect.familiar.bond")
}

fn pocket() -> EffectId {
    EffectId::new("nat20_core", "effect.familiar.pocket")
}

/// The Warlock's Pact of the Chain
fn chain() -> EffectId {
    EffectId::new("nat20_core", "effect.warlock.invocation.pact_of_the_chain")
}

fn one_of(resource: &str) -> ResourceAmountMap {
    ResourceAmountMap::from_iter([(
        ResourceId::new("nat20_core", resource),
        ResourceAmount::Flat(1),
    )])
}

/// The familiar `caller` has in the world
pub fn of(world: &World, caller: Entity) -> Option<Entity> {
    called_by(world, caller).into_iter().find(|entity| {
        called(world, *entity)
            .is_some_and(|called| called.terms.familiar && called.ending.is_none())
    })
}

/// The familiar `caller` has in its pocket
pub fn pocketed(world: &World, caller: Entity) -> Option<Pocketed> {
    world
        .get::<&Pocketed>(caller)
        .ok()
        .map(|pocketed| (*pocketed).clone())
}

// -- Coming and going --

/// Puts a familiar's new form, just spawned, where the old one stands. Whether there is an old one
/// with room beside it
pub(super) fn take_place(engine_state: &mut EngineState, entity: Entity, call: &Call) -> bool {
    let Some(earlier) = of(&engine_state.world, call.caller) else {
        return false;
    };
    let within = Length::new::<foot>(NEW_FORM_WITHIN);
    let spot = systems::geometry::get_foot_position(&engine_state.world, earlier)
        .and_then(|wanted| free_spot(engine_state, entity, earlier, &wanted, within));
    let Some(spot) = spot else {
        return false;
    };
    let pose = Pose::translation(spot.x, spot.y, spot.z);
    place_creature(engine_state, entity, &pose);
    true
}

/// The caller's old familiar makes room for the one just called, out of its pocket too
pub(super) fn end_earlier(engine_state: &mut EngineState, caller: Entity) {
    if let Some(earlier) = of(&engine_state.world, caller) {
        end(engine_state, earlier, CalledEnd::NewForm);
    }
    empty_pocket(engine_state, caller);
}

fn empty_pocket(engine_state: &mut EngineState, caller: Entity) {
    if engine_state.world.remove_one::<Pocketed>(caller).is_ok() {
        systems::effects::remove_effects_by_id(engine_state, caller, &pocket());
    }
}

/// Offers the caller of a familiar what they can do with it
pub(super) fn attend(engine_state: &mut EngineState, caller: Entity) {
    if of(&engine_state.world, caller).is_some()
        && !systems::effects::has_effect(engine_state, caller, &bond())
    {
        let source = ModifierSource::Effect(bond());
        systems::effects::add_permanent_effect(engine_state, caller, bond(), &source, None);
    }
}

/// A familiar is about to leave the world. One that was sent away goes into its caller's pocket
pub(super) fn leave(
    engine_state: &mut EngineState,
    entity: Entity,
    called: &Called,
    reason: CalledEnd,
) {
    let world = &mut engine_state.world;
    let Some(caller) = called.caller.live_entity(world) else {
        return;
    };
    // A new form is there already
    if of(world, caller).is_some_and(|familiar| familiar != entity) {
        return;
    }
    let hit_points = world
        .get::<&HitPoints>(entity)
        .ok()
        .map(|hit_points| (*hit_points).clone());
    systems::effects::remove_effects_by_id(engine_state, caller, &bond());
    if reason == CalledEnd::Dismissed
        && let (Some(monster), Some(hit_points)) = (called.monster.clone(), hit_points)
    {
        let pocketed = Pocketed {
            monster,
            source: called.source.clone(),
            terms: called.terms.clone(),
            hit_points,
        };
        systems::helpers::set_component(&mut engine_state.world, caller, pocketed);
        let source = ModifierSource::Effect(pocket());
        systems::effects::add_permanent_effect(engine_state, caller, pocket(), &source, None);
    }
}

/// A familiar that stays until its caller's Long Rest doesn't outstay it in its pocket
pub(super) fn on_long_rest(engine_state: &mut EngineState, caller: Entity) {
    let is_over = pocketed(&engine_state.world, caller)
        .is_some_and(|pocketed| pocketed.terms.lasts == CallDuration::UntilLongRest);
    if is_over {
        empty_pocket(engine_state, caller);
    }
}

/// Calls the familiar out of its pocket, to its caller's side. `None` when there is none there. A
/// refusal leaves it where it is
pub fn bring_back(
    engine_state: &mut EngineState,
    caller: Entity,
    within: Length,
) -> Option<Result<Entity, CallError>> {
    let Pocketed {
        monster,
        source,
        terms,
        hit_points,
    } = pocketed(&engine_state.world, caller)?;
    let call = Call {
        caller,
        monster,
        source,
        terms,
        at: None,
        within,
    };
    let familiar = super::call(engine_state, &call);
    if let Ok(familiar) = &familiar {
        systems::helpers::set_component(&mut engine_state.world, *familiar, hit_points);
    }
    Some(familiar)
}

// -- Touch --

/// The familiar that touches `target` for its caster, when this is a spell with a range of Touch
/// whose caster can't reach them: within 100 feet of its caster, with its Reaction left, and as
/// near to the target as a touch asks
pub fn delivers(
    engine_state: &EngineState,
    caster: Entity,
    action: &ActionId,
    context: &ActionContext,
    target: Entity,
) -> Option<Entity> {
    let world = &engine_state.world;
    let familiar = of(world, caster).filter(|familiar| *familiar != target)?;
    let targeting = touch(engine_state, caster, action, context)?;
    let touched = [TargetInstance::entity(EntityIdentifier::from_world(
        world, target,
    ))];
    let out_of_reach = matches!(
        targeting.validate_targets(engine_state, caster, &touched, &[]),
        Err(error) if error.is_about_place()
    );
    let near = is_within(world, caster, familiar, TOUCH_WITHIN)
        && is_within(world, familiar, target, TOUCH_FEET)
        && sees(
            world,
            &engine_state.geometry,
            familiar,
            &touched[0],
            &targeting,
        );
    (out_of_reach && near && can_react(engine_state, familiar)).then_some(familiar)
}

/// How a spell with a range of Touch is aimed; `None` for anything else
fn touch(
    engine_state: &EngineState,
    caster: Entity,
    action: &ActionId,
    context: &ActionContext,
) -> Option<TargetingContext> {
    let spell: SpellId = action.into();
    if SpellsRegistry::get(&spell).is_none() || spell.id() == NO_TOUCH {
        return None;
    }
    let targeting =
        systems::actions::targeting_context(&engine_state.world, caster, action, context);
    let at_somebody = matches!(
        targeting.kind,
        TargetingKind::Single | TargetingKind::Multiple { .. }
    );
    (at_somebody && targeting.range.max().get::<foot>() < TOUCH_FEET + 0.01).then_some(targeting)
}

fn is_within(world: &World, entity: Entity, other: Entity, feet: f32) -> bool {
    systems::geometry::distance_between_entities(world, entity, other)
        .is_some_and(|distance| distance <= Length::new::<foot>(feet))
}

fn sees(
    world: &World,
    geometry: &WorldGeometry,
    familiar: Entity,
    target: &TargetInstance,
    targeting: &TargetingContext,
) -> bool {
    systems::geometry::line_of_sight_entity_target(
        world,
        geometry,
        familiar,
        target,
        &targeting.line_of_sight,
    )
    .has_line_of_sight
}

/// It has its Reaction, and is able to take it
fn can_react(engine_state: &EngineState, familiar: Entity) -> bool {
    systems::health::is_alive(&engine_state.world, familiar)
        && !systems::actions::is_incapacitated(engine_state, familiar)
        && systems::resources::can_afford(
            &engine_state.world,
            familiar,
            &one_of("resource.reaction"),
        )
        .is_ok()
}

/// Whether a familiar makes up for every target its caster can't reach
pub(crate) fn reaches_for(
    engine_state: &EngineState,
    caster: Entity,
    action: &ActionId,
    context: &ActionContext,
    targets: &[TargetInstance],
) -> bool {
    let Some(targeting) = touch(engine_state, caster, action, context) else {
        return false;
    };
    targets.iter().all(|target| {
        targeting
            .validate_targets(engine_state, caster, std::slice::from_ref(target), &[])
            .is_ok()
            || matches!(target, TargetInstance::Entity { entity, .. }
                if delivers(engine_state, caster, action, context, entity.id()).is_some())
    })
}

/// A spell is cast: the familiar that delivers its touch takes its Reaction
pub(crate) fn deliver(engine_state: &mut EngineState, action: &ActionData) {
    let caster = action.actor.id();
    let familiar = action.targets.iter().find_map(|target| match target {
        TargetInstance::Entity { entity, .. } => delivers(
            engine_state,
            caster,
            &action.action_id,
            &action.context,
            entity.id(),
        ),
        TargetInstance::Point(_) => None,
    });
    if let Some(familiar) = familiar {
        react(engine_state, familiar);
    }
}

/// Out of a fight a Reaction is back before it is missed
fn react(engine_state: &mut EngineState, familiar: Entity) {
    if !systems::combat::is_in_combat(engine_state, familiar) {
        return;
    }
    let reaction = one_of("resource.reaction");
    let _ = systems::resources::spend(&mut engine_state.world, familiar, &reaction);
}

// -- Striking for its caller --

/// The attack the familiar would make on `against` in place of one of its caller's own
pub fn may_strike(
    engine_state: &EngineState,
    caller: Entity,
    entity: Entity,
    against: Entity,
) -> Result<ActionData, OrderError> {
    let called = orders::may_command(engine_state, caller, entity)?;
    if !called.terms.familiar || !systems::effects::has_effect(engine_state, caller, &chain()) {
        return Err(OrderError::DoesNotAttack);
    }
    orders::is_within(engine_state, caller, entity, called.terms.order_within_feet)?;
    if !orders::is_standing_enemy(&engine_state.world, entity, against) {
        return Err(OrderError::WrongTarget);
    }
    orders::can_afford(
        engine_state,
        caller,
        &attack_cost(&engine_state.world, caller),
    )?;
    if !can_react(engine_state, entity) {
        return Err(OrderError::NoReaction);
    }
    attack_on(engine_state, entity, against).ok_or(OrderError::WrongTarget)
}

/// The caller forgoes one attack of their Attack action, and the familiar makes one of its own
/// with its Reaction
pub fn strike(
    engine_state: &mut EngineState,
    caller: Entity,
    entity: Entity,
    against: Entity,
) -> Result<(), OrderError> {
    let attack = may_strike(engine_state, caller, entity, against)?;
    let cost = attack_cost(&engine_state.world, caller);
    orders::pay(engine_state, caller, &cost)?;
    react(engine_state, entity);
    if let Ok(mut called) = engine_state.world.get::<&mut Called>(entity) {
        called.on_order = true;
    }
    let scope = engine_state.scope_id_for_entity(entity);
    let event = Event::new(EventKind::ActionRequested { action: attack });
    engine_state.process_event_scoped(scope, event);
    Ok(())
}

/// What one attack of the caller's Attack action costs: one it has left, or the action itself
fn attack_cost(world: &World, caller: Entity) -> ResourceAmountMap {
    let extra = one_of("resource.extra_attack");
    if systems::resources::can_afford(world, caller, &extra).is_ok() {
        extra
    } else {
        one_of("resource.action")
    }
}

/// The first of the familiar's attacks that reaches `against` from where it stands
fn attack_on(engine_state: &EngineState, entity: Entity, against: Entity) -> Option<ActionData> {
    let world = &engine_state.world;
    let mut known: Vec<_> = systems::actions::all_actions(engine_state, entity)
        .into_iter()
        .filter(|(action, _)| {
            systems::actions::get_action(action).is_some_and(super::turn::deals_damage)
        })
        .collect();
    known.sort_by(|(a, _), (b, _)| a.cmp(b));
    known
        .into_iter()
        .flat_map(|(action, contexts)| {
            contexts
                .into_iter()
                .map(move |(context, _)| (action.clone(), context))
        })
        .map(|(action, context)| {
            ActionData::new(
                EntityIdentifier::from_world(world, entity),
                action,
                context,
                ResourceAmountMap::new(),
                vec![TargetInstance::entity(EntityIdentifier::from_world(
                    world, against,
                ))],
            )
        })
        .find(|attack| stands(engine_state, attack).is_ok())
}

fn stands(engine_state: &EngineState, attack: &ActionData) -> Result<(), ActionUsabilityError> {
    systems::actions::action_usable_on_targets(
        engine_state,
        attack.actor.id(),
        &attack.action_id,
        None,
        &attack.context,
        &attack.resource_cost,
        &attack.targets,
        &[
            // At no cost of its own, and for once it can attack
            ActionUsabilityCheck::ActionKnown,
            ActionUsabilityCheck::CallTerms,
        ],
    )
}

// -- Wild Companion --

/// "You can expend a spell slot or a use of Wild Shape": the lowest slot the druid has left
pub(crate) fn companion_slot(
    world: &World,
    entity: Entity,
    action: &ActionId,
    cost: &mut ResourceAmountMap,
) {
    if action.id() != "action.druid.wild_companion_slot" {
        return;
    }
    let slot = ResourceId::new("nat20_core", "resource.spell_slot");
    let lowest = (1..=9)
        .map(|tier| ResourceAmount::Tiered { tier, amount: 1 })
        .find(|amount| {
            let cost = ResourceAmountMap::from_iter([(slot.clone(), amount.clone())]);
            systems::resources::can_afford(world, entity, &cost).is_ok()
        });
    if let Some(lowest) = lowest {
        cost.insert(slot, lowest);
    }
}
