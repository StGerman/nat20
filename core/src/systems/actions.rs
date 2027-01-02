use std::collections::HashSet;

use hecs::{Entity, World};
use parry3d::na::Point3;
use tracing::{debug, trace};
use uom::si::length::foot;

use crate::{
    components::{
        actions::{
            action::{
                Action, ActionCondition, ActionContext, ActionCooldownMap, ActionKind, ActionMap,
                ActionProvider, AreaShapeFunction,
            },
            execution::{ActionExecution, ExecutionStatus, PhaseState, WaitReason},
            reaction::{ReactionTargets, ReactionTrigger},
            targeting::{
                AreaFilter, AreaShape, EntityFilter, LineOfSightTrajectory, TargetInstance,
                TargetingCheck, TargetingContext, TargetingError, TargetingKind,
            },
        },
        activity::ActivityState,
        dice::{DiceSet, DieSize},
        faction::Attitude,
        health::{hit_points::HitPoints, life_state::LifeState},
        id::{ActionId, ActionVariantId, EntityIdentifier, ResourceId},
        items::{equipment::loadout::Loadout, inventory::Inventory},
        resource::{RechargeRule, ResourceAmountMap},
        speed::Speed,
        spells::{concentration::ConcentrationError, spell::SpellFlag, spellbook::Spellbook},
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventId, EventKind, EventKindTag, EventScope},
    },
    registry::registry::{ActionsRegistry, SpellsRegistry},
    systems::{self, geometry::RaycastFilter},
};

pub fn get_action(action_id: &ActionId) -> Option<&Action> {
    // Start by checking if the action exists in the action registry
    if let Some(action) = ActionsRegistry::get(action_id) {
        return Some(action);
    }
    // If not found, check the spell registry
    let spell_id = action_id.into();
    if let Some(spell) = SpellsRegistry::get(&spell_id) {
        return Some(spell.action());
    }

    None
}

pub fn add_action(world: &mut World, entity: Entity, action_id: &ActionId) {
    if let Some(action) = systems::actions::get_action(action_id) {
        let action_map = systems::helpers::get_component_mut::<ActionMap>(world, entity);
        for context in &action.contexts {
            add_action_to_map(action_map, action_id, context, &action.resource_cost);
        }
    } else {
        panic!("Action {} not found in registry", action_id);
    }
}

// TODO: New type for ActionMap and add this as a method?
pub fn add_action_to_map(
    action_map: &mut ActionMap,
    action_id: &ActionId,
    context: &ActionContext,
    resource_cost: &ResourceAmountMap,
) {
    action_map
        .entry(action_id.clone())
        .and_modify(|action_data| {
            // Granted twice (Grappled by two grapplers, each granting Escape), it
            // is still one way to take the action
            let entry = (context.clone(), resource_cost.clone());
            if !action_data.contains(&entry) {
                action_data.push(entry);
            }
        })
        .or_insert(vec![(context.clone(), resource_cost.clone())]);
}

pub fn remove_action(world: &mut World, entity: Entity, action_id: &ActionId) {
    let action_map = systems::helpers::get_component_mut::<ActionMap>(world, entity);
    action_map.remove(action_id);
}

pub fn on_cooldown(world: &World, entity: Entity, action_id: &ActionId) -> Option<RechargeRule> {
    if let Ok(cooldowns) = world.get::<&ActionCooldownMap>(entity) {
        cooldowns.get(action_id).cloned()
    } else {
        None
    }
}

pub fn set_cooldown(
    world: &mut World,
    entity: Entity,
    action_id: &ActionId,
    cooldown: RechargeRule,
) {
    let cooldowns = systems::helpers::get_component_mut::<ActionCooldownMap>(world, entity);
    cooldowns.insert(action_id.clone(), cooldown);
}

/// At the start of the entity's turn, rolls 1d6 for each of its spent Recharge X–Y
/// actions (SRD 5.2.1, Parts of a Stat Block): on X or more the action is back. Each
/// roll is logged as `EventKind::RechargeRolled`. An action that is not spent rolls
/// nothing.
pub fn roll_recharges(engine_state: &mut EngineState, entity: Entity) {
    let mut spent: Vec<(ActionId, u8)> = engine_state
        .world
        .get::<&ActionCooldownMap>(entity)
        .map(|cooldowns| {
            cooldowns
                .iter()
                .filter_map(|(action, rule)| match rule {
                    RechargeRule::Roll(min) => Some((action.clone(), *min)),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    // One order for the rolls, so a seeded run repeats
    spent.sort_by_key(|(action, _)| action.to_string());
    for (action, min) in spent {
        let roll = DiceSet::new(1, DieSize::D6).roll();
        let recharged = roll.total() >= u32::from(min);
        if recharged {
            systems::helpers::get_component_mut::<ActionCooldownMap>(
                &mut engine_state.world,
                entity,
            )
            .remove(&action);
        }
        engine_state.process_event(Event::new(EventKind::RechargeRolled {
            entity: EntityIdentifier::from_world(&engine_state.world, entity),
            action,
            roll,
            min,
            recharged,
        }));
    }
}

pub fn all_actions(engine_state: &EngineState, entity: Entity) -> ActionMap {
    let mut actions =
        systems::helpers::get_component_clone::<ActionMap>(&engine_state.world, entity);

    merge_action_maps(
        &mut actions,
        systems::helpers::get_component::<Spellbook>(&engine_state.world, entity)
            .actions(&engine_state.world, entity),
    );
    merge_action_maps(
        &mut actions,
        systems::helpers::get_component::<Loadout>(&engine_state.world, entity)
            .actions(&engine_state.world, entity),
    );
    // Not every creature carries an inventory (e.g. monsters)
    if let Ok(inventory) = engine_state.world.get::<&Inventory>(entity) {
        merge_action_maps(&mut actions, inventory.actions(&engine_state.world, entity));
    }

    // Make sure we have the correct resource costs
    actions
        .iter_mut()
        .for_each(|(action_id, contexts_and_costs)| {
            contexts_and_costs
                .iter_mut()
                .for_each(|(action_context, resource_cost)| {
                    systems::effects::effects(&engine_state.world, entity).resource_cost(
                        engine_state,
                        entity,
                        action_id,
                        action_context,
                        resource_cost,
                    );
                    // A Metamagic option chosen for the next spell adds its Sorcery Points
                    systems::metamagic::resource_cost(
                        engine_state,
                        entity,
                        action_context,
                        resource_cost,
                    );
                    systems::called::familiar::companion_slot(
                        &engine_state.world,
                        entity,
                        action_id,
                        resource_cost,
                    );
                })
        });

    actions
}

/// Whether taking the action this way spends the creature's Action, whatever else it offers
pub fn spends_the_action(
    engine_state: &EngineState,
    entity: Entity,
    action_id: &ActionId,
    action_context: &ActionContext,
) -> bool {
    let action = ResourceId::new("nat20_core", "resource.action");
    all_actions(engine_state, entity)
        .get(action_id)
        .is_some_and(|ways| {
            let mut costs = ways
                .iter()
                .filter(|(context, _)| context == action_context)
                .map(|(_, cost)| cost)
                .peekable();
            costs.peek().is_some() && costs.all(|cost| cost.contains_key(&action))
        })
}

fn merge_action_maps(destination: &mut ActionMap, source: ActionMap) {
    for (action_id, contexts) in source {
        destination
            .entry(action_id)
            .and_modify(|existing| {
                // Granted twice (a lit Torch's strike, with another Torch carried), it
                // is still one way to take the action
                for entry in &contexts {
                    if !existing.contains(entry) {
                        existing.push(entry.clone());
                    }
                }
            })
            .or_insert(contexts);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ActionUsabilityError {
    ActionDoesNotExist(ActionId),
    ActorNotAlive(Entity),
    OnCooldown(RechargeRule),
    NotEnoughResources(Vec<ResourceId>),
    ResourceNotFound(ResourceId),
    InvalidContext(ActionContext),
    TargetingError(TargetingError),
    ConcentrationError(ConcentrationError),
    UsabilityFunctionError(String),
    ActionNotKnown {
        action_id: Option<ActionId>,
        context: Option<ActionContext>,
        resource_cost: Option<ResourceAmountMap>,
    },
    VariantError(VariantUsabilityError),
    ReactionError(ReactionUsabilityError),
    /// The item in the action's context has fewer charges left than the action
    /// spends
    NotEnoughCharges {
        item: crate::components::id::ItemId,
        left: u32,
    },
    /// The action would make the target larger, and there is no room for it where it stands
    /// ([`systems::size::has_room_for`])
    NoRoom(Entity),
    /// The item casts the spell once a day, and has cast it since the last dawn
    SpellCastToday {
        item: crate::components::id::ItemId,
        spell: crate::components::id::SpellId,
    },
    /// The words said with the action are not what it takes, or are missing
    Words(systems::compelled::WordsError),
}

// TODO: Not sure if this is the best way to handle skipping checks. All the call
// sites get contaminated, and it's only used in one place so far
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ActionUsabilityCheck {
    Alive,
    Cooldown,
    Resources,
    Targeting(Vec<TargetingCheck>),
    ActionKnown,
    Variant,
    /// Whether the terms a creature was called on let it attack
    CallTerms,
}

/// Whether the action makes an attack, in any of its variants
fn is_attack(action: &Action, context: &ActionContext) -> bool {
    let variants = match action.kind() {
        ActionKind::Variant { variants, .. } => variants.iter().map(Some).collect(),
        _ => vec![None],
    };
    context.is_attack_action()
        || variants
            .into_iter()
            .flat_map(|variant| action.kind().phases(variant))
            .any(|phase| matches!(phase.condition, ActionCondition::AttackRoll(_)))
}

/// A spell whose casting takes minutes isn't cast in a fight, nor one that asks for Concentration
/// by who can't concentrate
fn spell_usable(
    engine_state: &EngineState,
    actor: Entity,
    action_id: &ActionId,
) -> Result<(), ActionUsabilityError> {
    let Some(spell) = SpellsRegistry::get(&action_id.into()) else {
        return Ok(());
    };
    if let Some(time) = spell.casting_time()
        && systems::combat::is_in_combat(engine_state, actor)
    {
        return Err(ActionUsabilityError::UsabilityFunctionError(format!(
            "it takes {:.0} minutes to cast",
            time.as_seconds() / 60.0
        )));
    }
    if spell.has_flag(SpellFlag::Concentration) {
        systems::spells::can_concentrate(&engine_state.world, actor)
            .map_err(ActionUsabilityError::ConcentrationError)?;
    }
    Ok(())
}

pub fn action_usable(
    engine_state: &EngineState,
    actor: Entity,
    action_id: &ActionId,
    variant_id: Option<&ActionVariantId>,
    action_context: &ActionContext,
    resource_cost: &ResourceAmountMap,
    skip_checks: &[ActionUsabilityCheck],
) -> Result<(), ActionUsabilityError> {
    let Some(action) = get_action(action_id) else {
        return Err(ActionUsabilityError::ActionDoesNotExist(action_id.clone()));
    };

    if !skip_checks.contains(&ActionUsabilityCheck::Alive)
        && !systems::health::is_alive(&engine_state.world, actor)
    {
        return Err(ActionUsabilityError::ActorNotAlive(actor));
    }

    if !skip_checks.contains(&ActionUsabilityCheck::ActionKnown) {
        let all_actions = all_actions(engine_state, actor);

        let Some(context_and_cost) = all_actions.get(action_id) else {
            return Err(ActionUsabilityError::ActionNotKnown {
                action_id: Some(action_id.clone()),
                context: None,
                resource_cost: None,
            });
        };

        context_and_cost
            .iter()
            .find(|(context, cost)| context == action_context && cost == resource_cost)
            .ok_or(ActionUsabilityError::ActionNotKnown {
                action_id: Some(action_id.clone()),
                context: Some(action_context.clone()),
                resource_cost: Some(resource_cost.clone()),
            })?;
    }

    if !skip_checks.contains(&ActionUsabilityCheck::Variant) {
        variant_usable(action, variant_id).map_err(ActionUsabilityError::VariantError)?;

        if let Some(variant) = variant_id.and_then(|variant_id| action.kind().variant(variant_id))
            && let Some(usability_fn) = &variant.usability
            && let Some(reason) = usability_fn(engine_state, actor, action_id, action_context)
        {
            return Err(ActionUsabilityError::UsabilityFunctionError(reason));
        }
    }

    if !skip_checks.contains(&ActionUsabilityCheck::Cooldown)
        && let Some(cooldown) = on_cooldown(&engine_state.world, actor, action_id)
    {
        return Err(ActionUsabilityError::OnCooldown(cooldown));
    }

    if !skip_checks.contains(&ActionUsabilityCheck::Resources)
        && let Err(missing_resources) =
            systems::resources::can_afford(&engine_state.world, actor, resource_cost)
    {
        return Err(ActionUsabilityError::NotEnoughResources(missing_resources));
    }

    // A weapon drawn or imbued for an attack to come has given that attack the Action
    if !skip_checks.contains(&ActionUsabilityCheck::Resources)
        && systems::weapon_change::action_is_owed(
            &engine_state.world,
            actor,
            action_context,
            resource_cost,
        )
    {
        return Err(ActionUsabilityError::UsabilityFunctionError(
            "the Action is taken by the attack a weapon was drawn, stowed or imbued for"
                .to_string(),
        ));
    }

    if !systems::cantrips::is_context_of(action, action_context) {
        return Err(ActionUsabilityError::InvalidContext(action_context.clone()));
    }

    if !skip_checks.contains(&ActionUsabilityCheck::CallTerms)
        && !systems::called::can_attack(&engine_state.world, actor)
        && is_attack(action, action_context)
    {
        return Err(ActionUsabilityError::UsabilityFunctionError(
            "a creature called on these terms can't attack".to_string(),
        ));
    }

    items_usable(engine_state, actor, action, action_context)?;

    spell_usable(engine_state, actor, action_id)?;

    if let Some(usability_fn) = &action.usability
        && let Some(reason) = usability_fn(engine_state, actor, action_id, action_context)
    {
        return Err(ActionUsabilityError::UsabilityFunctionError(reason));
    }

    if let Some(reason) = refused_by_a_rule(
        engine_state,
        actor,
        action_id,
        action_context,
        resource_cost,
    ) {
        return Err(ActionUsabilityError::UsabilityFunctionError(reason));
    }

    Ok(())
}

/// Why something the creature is under refuses it the action: what swallowed it, Incapacitated,
/// what compels it, what a creature that can't attack was told in words,
/// a Metamagic option it chose, or an effect of its own
fn refused_by_a_rule(
    engine_state: &EngineState,
    actor: Entity,
    action_id: &ActionId,
    action_context: &ActionContext,
    resource_cost: &ResourceAmountMap,
) -> Option<String> {
    crate::components::effects::swallow::barred(engine_state, actor, action_id, action_context)
        .or_else(|| incapacitated(engine_state, actor, action_id))
        .or_else(|| {
            systems::compelled::refuses_action(
                engine_state,
                actor,
                action_id,
                action_context,
                resource_cost,
            )
        })
        .or_else(|| {
            systems::called::words::refuses_action(engine_state, actor, action_id, action_context)
        })
        .or_else(|| systems::metamagic::usability(engine_state, actor, action_id, action_context))
        .or_else(|| {
            systems::effects::effects(&engine_state.world, actor).action_usability(
                engine_state,
                actor,
                action_id,
                action_context,
            )
        })
}

/// SRD 5.2.1, Incapacitated: "You can't take any action, Bonus Action, or Reaction." Its effect
/// disables the three resources; this is for what spends none of them, such as Action Surge or
/// Font of Magic. Answering what compels a creature is no action it takes.
fn incapacitated(
    engine_state: &EngineState,
    actor: Entity,
    action_id: &ActionId,
) -> Option<String> {
    (is_incapacitated(engine_state, actor) && !systems::compelled::is_answer(action_id))
        .then(|| "an Incapacitated creature can't take any action".to_string())
}

/// Whether the creature is Incapacitated, by itself or through a condition that brings it
pub fn is_incapacitated(engine_state: &EngineState, actor: Entity) -> bool {
    let incapacitated =
        crate::components::id::EffectId::new("nat20_core", "effect.condition.incapacitated");
    systems::effects::has_effect(engine_state, actor, &incapacitated)
}

/// Whether the items the action is used with are there: its charges, the thing carried, worn or
/// held
fn items_usable(
    engine_state: &EngineState,
    actor: Entity,
    action: &Action,
    action_context: &ActionContext,
) -> Result<(), ActionUsabilityError> {
    if let Some((item, cost)) =
        systems::item_spells::charges_spent(action_context, action.item_charges)
        && !systems::charges::can_spend(engine_state, &item, cost)
    {
        return Err(ActionUsabilityError::NotEnoughCharges {
            left: systems::charges::left(engine_state, &item).unwrap_or(0),
            item,
        });
    }

    if let Some(item) = systems::charges::used_out(engine_state, action, action_context) {
        return Err(ActionUsabilityError::NotEnoughCharges { item, left: 0 });
    }

    if systems::called::item_form::rests(engine_state, action) {
        return Err(ActionUsabilityError::UsabilityFunctionError(
            "it was a creature, and can't be one again yet".to_string(),
        ));
    }

    if !systems::made_items::can_bring(&engine_state.world, action) {
        return Err(ActionUsabilityError::UsabilityFunctionError(
            "no more of it can be made while what was made before is left".to_string(),
        ));
    }

    if let Some((item, spell)) = systems::item_spells::cast_once_a_day(action_context)
        && engine_state
            .item_charges
            .cast_today(&item)
            .any(|cast| *cast == spell)
    {
        return Err(ActionUsabilityError::SpellCastToday { item, spell });
    }

    if let Some(item) = action_context.carried_item()
        && (systems::inventory::item_count(&engine_state.world, actor, item) == 0
            || systems::inventory::item_count(
                &engine_state.world,
                actor,
                &systems::inventory::spent_item(item),
            ) == 0)
    {
        return Err(ActionUsabilityError::InvalidContext(action_context.clone()));
    }

    // A worn item's action needs the item in one of the creature's slots
    if let Some(item) = action_context.worn_item() {
        let loadout = systems::helpers::get_component::<Loadout>(&engine_state.world, actor);
        if !<crate::components::items::equipment::slots::EquipmentSlot as strum::IntoEnumIterator>::iter()
            .any(|slot| loadout.item_in_slot(&slot) == Some(item))
        {
            return Err(ActionUsabilityError::InvalidContext(action_context.clone()));
        }
    }

    if action_context.attack.is_some() {
        let loadout = systems::helpers::get_component::<Loadout>(&engine_state.world, actor);
        if !loadout.is_valid_context(action_context) {
            return Err(ActionUsabilityError::InvalidContext(action_context.clone()));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReactionUsabilityError {
    NoTriggerEvent,
    NoPendingEvent,
}

pub fn reaction_usable(
    engine_state: &EngineState,
    actor: Entity,
    trigger_event: Option<&EventId>,
) -> Result<(), ReactionUsabilityError> {
    if trigger_event.is_none() {
        return Err(ReactionUsabilityError::NoTriggerEvent);
    }

    if let Some(scope) = engine_state.scope_for_entity(actor)
        && scope.pending_events().is_empty()
    {
        return Err(ReactionUsabilityError::NoPendingEvent);
    }

    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum VariantUsabilityError {
    VariantRequired {
        action_id: ActionId,
        variants: Vec<ActionVariantId>,
    },
    UnknownVariant {
        action_id: ActionId,
        options: Vec<ActionVariantId>,
        choice: ActionVariantId,
    },
    UnexpectedVariant {
        action_id: ActionId,
        variant: ActionVariantId,
    },
}

fn variant_usable(
    action: &Action,
    variant_id: Option<&ActionVariantId>,
) -> Result<(), VariantUsabilityError> {
    match (action.kind(), variant_id) {
        (ActionKind::Variant { variants, .. }, None) => {
            Err(VariantUsabilityError::VariantRequired {
                action_id: action.id.clone(),
                variants: variants.clone(),
            })
        }

        (ActionKind::Variant { variants, .. }, Some(variant_id)) => {
            if action.kind().variant(variant_id).is_some() {
                Ok(())
            } else {
                Err(VariantUsabilityError::UnknownVariant {
                    action_id: action.id.clone(),
                    options: variants.clone(),
                    choice: variant_id.clone(),
                })
            }
        }

        (_, Some(variant_id)) => Err(VariantUsabilityError::UnexpectedVariant {
            action_id: action.id.clone(),
            variant: variant_id.clone(),
        }),

        (_, None) => Ok(()),
    }
}

/// Why the action can't be aimed at the creature `entity`, whatever its range
fn refused_target(
    engine_state: &EngineState,
    actor: Entity,
    action_id: &ActionId,
    context: &ActionContext,
    resource_cost: &ResourceAmountMap,
    entity: Entity,
) -> Option<String> {
    systems::grapple::refused_target(engine_state, actor, action_id, context, entity)
        // A swallowed creature has Total Cover from everything outside its swallower
        .or_else(|| {
            crate::components::effects::swallow::refused_target(
                engine_state,
                actor,
                action_id,
                entity,
            )
        })
        .or_else(|| systems::ethereal::refused_target(&engine_state.world, actor, entity))
        // A rider's follow-up attack is made only against the creature it hit
        .or_else(|| {
            crate::components::effects::attack_rider::refused_follow_up_target(
                engine_state,
                actor,
                context,
                resource_cost,
                entity,
            )
        })
}

pub fn action_usable_on_targets(
    engine_state: &EngineState,
    actor: Entity,
    action_id: &ActionId,
    variant_id: Option<&ActionVariantId>,
    context: &ActionContext,
    resource_cost: &ResourceAmountMap,
    targets: &[TargetInstance],
    skip_checks: &[ActionUsabilityCheck],
) -> Result<(), ActionUsabilityError> {
    action_usable(
        engine_state,
        actor,
        action_id,
        variant_id,
        context,
        resource_cost,
        skip_checks,
    )?;

    let skip_targeting = skip_checks
        .iter()
        .find_map(|check| match check {
            ActionUsabilityCheck::Targeting(checks) => Some(checks.as_slice()),
            _ => None,
        })
        .unwrap_or_default();
    targets_allowed(
        engine_state,
        actor,
        action_id,
        variant_id,
        context,
        resource_cost,
        targets,
        skip_targeting,
    )
}

/// Whether the action, which its maker can take, can be aimed at `targets`: what
/// [`action_usable_on_targets`] asks besides [`action_usable`]
pub(crate) fn targets_allowed(
    engine_state: &EngineState,
    actor: Entity,
    action_id: &ActionId,
    variant_id: Option<&ActionVariantId>,
    context: &ActionContext,
    resource_cost: &ResourceAmountMap,
    targets: &[TargetInstance],
    skip_targeting: &[TargetingCheck],
) -> Result<(), ActionUsabilityError> {
    let targeting_context = targeting_context(&engine_state.world, actor, action_id, context);

    // The creatures targeted: a point aimed by a single- or multiple-target
    // action targets the creature standing there (`get_targeted_entities`)
    let resolves_points = matches!(
        targeting_context.kind,
        TargetingKind::SelfTarget | TargetingKind::Single | TargetingKind::Multiple { .. }
    );
    let targeted: Vec<Entity> = targets
        .iter()
        .filter_map(|target| match target {
            TargetInstance::Entity { entity, .. } => Some(entity.id()),
            TargetInstance::Point(point) if resolves_points => {
                aimed_at(engine_state, &targeting_context, actor, *point)
            }
            TargetInstance::Point(_) => None,
        })
        .collect();
    let target_usability = get_action(action_id).and_then(|action| action.target_usability.clone());
    for entity in targeted {
        if get_action(action_id).is_some_and(|action| {
            !systems::size::has_room_for(engine_state, entity, action, variant_id)
        }) {
            return Err(ActionUsabilityError::NoRoom(entity));
        }
        if let Some(reason) = target_usability
            .as_ref()
            .and_then(|usable| usable(engine_state, actor, entity, action_id, context))
        {
            return Err(ActionUsabilityError::UsabilityFunctionError(reason));
        }
        if let Some(reason) = refused_target(
            engine_state,
            actor,
            action_id,
            context,
            resource_cost,
            entity,
        ) {
            return Err(ActionUsabilityError::UsabilityFunctionError(reason));
        }
    }

    // A Frightened creature's charge may not take it closer to the source of
    // its fear (SRD 5.2.1, Conditions > Frightened)
    if let Some(charge) = get_action(action_id).and_then(|action| action.charge.as_ref()) {
        for target in targets {
            let TargetInstance::Point(point) = target else {
                continue;
            };
            if let Some(reason) =
                crate::components::actions::charge::refused(engine_state, actor, charge, *point)
            {
                return Err(ActionUsabilityError::UsabilityFunctionError(reason));
            }
        }
    }

    // A charmed creature can't attack the charmer or target it with damaging
    // abilities (SRD 5.2.1, Conditions > Charmed)
    if let Some(action) = get_action(action_id) {
        for target in targets {
            if let Some(error) = systems::charmed::refused_target(
                engine_state,
                actor,
                action,
                variant_id,
                context,
                target,
            ) {
                return Err(ActionUsabilityError::TargetingError(error));
            }
        }
    }

    if let Some(reason) =
        systems::called::refused_room(engine_state, actor, action_id, variant_id, targets)
    {
        return Err(ActionUsabilityError::UsabilityFunctionError(reason));
    }

    if let Err(mut targeting_error) =
        targeting_context.validate_targets(engine_state, actor, targets, skip_targeting)
    {
        // A familiar can deliver a touch its caster is too far away for
        if targeting_error.is_about_place()
            && systems::called::familiar::reaches_for(
                engine_state,
                actor,
                action_id,
                context,
                targets,
            )
        {
            let anywhere = [TargetingCheck::Range, TargetingCheck::LineOfSight];
            match targeting_context.validate_targets(engine_state, actor, targets, &anywhere) {
                Ok(()) => return Ok(()),
                Err(error) => targeting_error = error,
            }
        }
        return Err(ActionUsabilityError::TargetingError(targeting_error));
    }

    Ok(())
}

pub fn available_actions(engine_state: &EngineState, entity: Entity) -> ActionMap {
    let mut actions = all_actions(engine_state, entity);

    actions.retain(|action_id, action_data| {
        action_data.retain_mut(|(action_context, resource_cost)| {
            action_usable(
                engine_state,
                entity,
                action_id,
                None,
                action_context,
                resource_cost,
                &[
                    // We're looping over all the entity's actions, so checking
                    // if it's known is redundant
                    ActionUsabilityCheck::ActionKnown,
                    // We've not yet decided on a variant (if relevant), so don't
                    // check it yet
                    ActionUsabilityCheck::Variant,
                ],
            )
            .is_ok()
        });

        // Keep the action if there's at least one usable context
        !action_data.is_empty()
    });

    actions
}

/// The effects an action lays as a payload, in any of its phases (its variants'
/// too), for a saving throw against it to know what it guards against
pub fn effects_laid_by(action_id: &ActionId) -> Vec<crate::components::id::EffectId> {
    let Some(action) = get_action(action_id) else {
        return Vec::new();
    };
    let mut phases = action.kind.phases(None);
    let shared = phases.len();
    if let ActionKind::Variant { variants, .. } = &action.kind {
        for variant in variants {
            phases.extend(action.kind.phases(Some(variant)).into_iter().skip(shared));
        }
    }
    let mut effects = Vec::new();
    for phase in phases {
        for component in phase.payload.components() {
            if let crate::components::actions::action::ActionPayloadComponent::Effect(template) =
                component
                && !effects.contains(&template.effect_id)
            {
                effects.push(template.effect_id.clone());
            }
        }
    }
    effects
}

pub fn perform_action(engine_state: &mut EngineState, action_data: &ActionData) {
    // TODO: Handle missing action
    let action = get_action(&action_data.action_id)
        .expect("Action not found in character's actions or registry");

    // Set the action on cooldown if applicable
    if let Some(cooldown) = action.cooldown {
        set_cooldown(
            &mut engine_state.world,
            action_data.actor.id(),
            &action_data.action_id,
            cooldown,
        );
    }

    // A consumable is used up as its action starts; an item with charges spends
    // them, and may be destroyed by its last; a scroll is gone with its cast
    if let Some(item) = action_data.context.carried_item()
        && systems::inventory::is_consumable(item)
    {
        let spent = systems::inventory::spent_item(item);
        systems::inventory::use_up_item(&mut engine_state.world, action_data.actor.id(), &spent);
    }
    if let Some((item, cost)) =
        systems::item_spells::charges_spent(&action_data.context, action.item_charges)
    {
        systems::charges::spend(engine_state, action_data.actor.id(), &item, cost);
    }
    systems::charges::spend_use(
        engine_state,
        action_data.actor.id(),
        action,
        &action_data.context,
    );
    if let Some((item, spell)) = systems::item_spells::cast_once_a_day(&action_data.context) {
        engine_state.item_charges.cast(&item, &spell);
    }
    // An action that destroys its item (the A5E Bubble Wand's snap)
    if action.destroys_item
        && let Some(item) = action_data
            .context
            .carried_item()
            .or(action_data.context.worn_item())
            .cloned()
    {
        systems::charges::destroy(engine_state, action_data.actor.id(), &item);
    }
    // A spell cast from a thing that is gone once it is cast (a Spell Scroll)
    if let Some(item) = systems::item_spells::used_up(&action_data.context) {
        systems::inventory::use_up_item(&mut engine_state.world, action_data.actor.id(), &item);
    }

    // A scroll's spell above what the reader can cast takes a reading check
    // first; on a failure the spell is gone with no other effect
    if let Some(dc) = systems::item_spells::reading_check(
        &engine_state.world,
        action_data.actor.id(),
        &action_data.context,
    ) {
        let reading = action_data.clone();
        systems::d20::check_then(
            engine_state,
            action_data.actor.id(),
            &dc,
            Some(&action_data.action_id),
            move |engine_state, result, dc| {
                if result.is_success(dc) {
                    systems::sanctuary::face_wards(engine_state, reading.clone());
                }
            },
        );
        return;
    }

    // A warded creature may turn the attack or the damaging spell aside
    systems::sanctuary::face_wards(engine_state, action_data.clone());
}

/// Performs an action whose costs are paid: its phases start
pub(crate) fn begin_action(engine_state: &mut EngineState, action_data: &ActionData) {
    let action =
        get_action(&action_data.action_id).expect("the action was found when it was performed");
    // The walk before this action is what a charge rider on it reads; a later
    // action finds the walk since this one began, so an action between a walk and
    // an attack spoils the charge
    systems::helpers::get_component_mut::<Speed>(&mut engine_state.world, action_data.actor.id())
        .begin_action();

    // An attack of the Attack action with a Light weapon leaves the other hand its extra attack
    systems::light::after_attack(engine_state, action_data);
    // An attack of the Attack action lets its maker draw or stow one weapon
    systems::weapon_change::after_attack(engine_state, action_data);
    // A weapon made sacred owes the Action to an attack
    systems::channel_divinity::begin(engine_state, action_data);
    // An attack with a weapon readies Horde Breaker's second attack
    systems::horde_breaker::after_attack(engine_state, action_data);
    // A spell its caster's stat block ends when it is cast again
    systems::spells::end_stat_block_cast(engine_state, action_data);
    // A spell takes the Metamagic options chosen for it
    systems::metamagic::begin_cast(engine_state, action_data);

    // What moves a thing does the rest only if the thing gets there
    let Some(action_data) = systems::things::get_there(engine_state, action_data) else {
        return;
    };
    let action_data = action_data.as_ref();

    let phases = action.perform(engine_state, action_data);

    start_execution(engine_state, action, action_data.clone(), phases);
}

/// An action whose costs are paid and that comes to nothing before its phases start, as an
/// attack or a spell lost to Sanctuary does: what waited for it waits no longer
pub(crate) fn lose_action(engine_state: &mut EngineState, action_data: &ActionData) {
    let actor = action_data.actor.id();
    if action_data.context.spell.is_some() {
        // The spell was cast all the same: its Metamagic is spent with it
        systems::metamagic::begin_cast(engine_state, action_data);
        systems::metamagic::after_action(engine_state, actor);
        systems::invisible::on_spell_lost(engine_state, actor);
    }
    let scope = engine_state.scope_id_for_entity(actor);
    if let Some(trigger_event) = &action_data.trigger_event {
        engine_state
            .prompts
            .scope_mut(scope)
            .clear_blocker(trigger_event, actor);
    }
    engine_state.resume_pending_events_if_ready(scope);
}

/// Begin executing an action: the `ActionExecution` owns the phases from here
/// on; the actor's activity state drives it along the action's timeline.
pub fn start_execution(
    engine_state: &mut EngineState,
    action: &Action,
    action_data: ActionData,
    phases: Vec<PhaseState>,
) {
    if phases.is_empty() {
        debug!("No phases for action, nothing to execute");
        return;
    }

    let actor = action_data.actor.id();
    systems::helpers::get_component_mut::<Option<ActionExecution>>(&mut engine_state.world, actor)
        .replace(ActionExecution::new(action_data.clone(), phases));
    systems::helpers::get_component_mut::<ActivityState>(&mut engine_state.world, actor)
        .set_acting(action, action_data.trigger_event);
}

pub fn execution_status(engine_state: &EngineState, entity: Entity) -> Option<ExecutionStatus> {
    systems::helpers::get_component::<Option<ActionExecution>>(&engine_state.world, entity)
        .as_ref()
        .map(ActionExecution::status)
}

/// Runs `operation` on the entity's execution with full access to the game
/// state; the execution is temporarily taken out of the table for borrow
/// separation
fn with_execution(
    engine_state: &mut EngineState,
    entity: Entity,
    operation: impl FnOnce(&mut ActionExecution, &mut EngineState),
) {
    let Some(mut execution) = systems::helpers::get_component_mut::<Option<ActionExecution>>(
        &mut engine_state.world,
        entity,
    )
    .take() else {
        return;
    };

    operation(&mut execution, engine_state);

    systems::helpers::get_component_mut::<Option<ActionExecution>>(&mut engine_state.world, entity)
        .replace(execution);
}

pub fn advance_execution(engine_state: &mut EngineState, entity: Entity) {
    with_execution(engine_state, entity, |execution, engine_state| {
        execution.advance(engine_state)
    });
}

pub fn projectile_impact(engine_state: &mut EngineState, entity: Entity) {
    with_execution(engine_state, entity, |execution, engine_state| {
        execution.resume_from_projectile(engine_state)
    });
}

/// Re-run executions in this scope that are waiting on an event resolution.
/// Safe to call speculatively: an execution whose result hasn't arrived yet
/// simply parks again.
pub fn resume_waiting_executions(engine_state: &mut EngineState, scope: EventScope) {
    let waiting: Vec<Entity> = engine_state
        .world
        .query::<(Entity, &Option<ActionExecution>)>()
        .iter()
        .filter(|(entity, execution)| {
            let Some(execution) = execution else {
                return false;
            };

            execution.status() == ExecutionStatus::Waiting(WaitReason::EventResolution)
                && engine_state.scope_id_for_entity(*entity) == scope
        })
        .map(|(entity, _)| entity)
        .collect();

    debug!(
        "Resuming waiting executions in scope {:?}: {:?}",
        scope, waiting
    );

    for entity in waiting {
        with_execution(engine_state, entity, |execution, engine_state| {
            execution.resume_from_event(engine_state)
        });
    }
}

/// The target at a point is the first thing there the action may target: an attack aimed
/// at a dropped item finds no creature, and an item dropped at a creature's feet hides
/// neither the creature from an attack nor itself from a pick-up
fn aimed_at(
    engine_state: &EngineState,
    targeting_context: &TargetingContext,
    actor: Entity,
    point: Point3<f32>,
) -> Option<Entity> {
    systems::geometry::entities_at_point(&engine_state.world, point)
        .into_iter()
        .find(|entity| {
            targeting_context
                .allowed_target(engine_state, *entity, Some(actor))
                .is_ok()
        })
}

pub fn get_targeted_entities(
    engine_state: &EngineState,
    action_data: &ActionData,
    specific_targets: Option<Vec<TargetInstance>>,
) -> Vec<Entity> {
    let mut entities = Vec::new();
    let targeting_context = targeting_context(
        &engine_state.world,
        action_data.actor.id(),
        &action_data.action_id,
        &action_data.context,
    );

    let targets = specific_targets.unwrap_or_else(|| action_data.targets.clone());

    match &targeting_context.kind {
        TargetingKind::SelfTarget | TargetingKind::Single | TargetingKind::Multiple { .. } => {
            for target in &targets {
                match target {
                    TargetInstance::Entity { entity, .. } => entities.push(entity.id()),
                    TargetInstance::Point(point) => entities.extend(aimed_at(
                        engine_state,
                        &targeting_context,
                        action_data.actor.id(),
                        *point,
                    )),
                }
            }
        }

        TargetingKind::Area {
            shape,
            fixed_on_actor,
            filters,
        } => {
            // An unoccupied area (Misty Step) is about creatures: an item lying there is
            // neither in the way nor a target
            let caught = if filters.contains(&AreaFilter::Unoccupied) {
                EntityFilter::Creatures
            } else {
                EntityFilter::All
            };
            for target in &targets {
                let point = target_point(engine_state, target);
                entities.extend(entities_in_area(
                    engine_state,
                    action_data,
                    &targeting_context,
                    shape,
                    *fixed_on_actor,
                    &point,
                    &[caught.clone()],
                ));
            }

            // Edge case handling for targeting unoccupied areas, e.g. Misty Step
            // If there are no targets the corresponding `PhaseState` will not have
            // any steps, so the action won't do anything. To avoid this, we return
            // the actor as the target
            for filter in filters {
                if filter == &AreaFilter::Unoccupied && entities.is_empty() {
                    return vec![action_data.actor.id()];
                }
            }
        }
    }
    entities
}

/// Entities inside `shape` centered on `target`, filtered by the action's own
/// allowed-target rules. Used by action phases that derive their targets from a
/// previously chosen target (e.g. Ice Knife's burst around the struck creature).
pub fn entities_in_shape_at_target(
    engine_state: &EngineState,
    action_data: &ActionData,
    target: &TargetInstance,
    shape: &AreaShapeFunction,
    filters: &[EntityFilter],
) -> Vec<Entity> {
    let targeting_context = targeting_context_data(&engine_state.world, action_data);
    let shape = shape(
        &engine_state.world,
        action_data.actor.id(),
        &action_data.context,
    );
    let point = target_point(engine_state, target);
    entities_in_area(
        engine_state,
        action_data,
        &targeting_context,
        &shape,
        false,
        &point,
        filters,
    )
}

/// The creature friendly to the actor, itself included, that needs healing most
/// inside `shape` at `target`: one at 0 Hit Points before the others, then the one
/// that has lost the most. Whom the action itself may target doesn't matter here.
pub fn most_wounded_friend_in_shape_at_target(
    engine_state: &EngineState,
    action_data: &ActionData,
    target: &TargetInstance,
    shape: &AreaShapeFunction,
) -> Option<Entity> {
    let world = &engine_state.world;
    let actor = action_data.actor.id();
    let mut targeting_context = targeting_context_data(world, action_data);
    targeting_context.allowed_entities = vec![
        EntityFilter::Creatures,
        EntityFilter::NotLifeStates(HashSet::from([LifeState::Dead])),
    ];
    let shape = shape(world, actor, &action_data.context);
    let point = target_point(engine_state, target);
    entities_in_area(
        engine_state,
        action_data,
        &targeting_context,
        &shape,
        false,
        &point,
        &[EntityFilter::Creatures],
    )
    .into_iter()
    .filter(|entity| {
        *entity == actor
            || systems::factions::mutual_attitude(world, actor, *entity) == Attitude::Friendly
    })
    .filter(|entity| !systems::health::cant_regain_hit_points(world, *entity))
    .filter_map(|entity| {
        let hit_points = world.get::<&HitPoints>(entity).ok()?;
        let lost = hit_points.max().saturating_sub(hit_points.current());
        (lost > 0).then_some((entity, hit_points.current() == 0, lost))
    })
    .max_by_key(|(entity, down, lost)| (*down, *lost, std::cmp::Reverse(entity.id())))
    .map(|(entity, _, _)| entity)
}

fn target_point(engine_state: &EngineState, target: &TargetInstance) -> Point3<f32> {
    match target {
        TargetInstance::Entity { entity, .. } => {
            systems::geometry::get_foot_position(&engine_state.world, entity.id()).unwrap()
        }
        TargetInstance::Point(point) => *point,
    }
}

fn entities_in_area(
    engine_state: &EngineState,
    action_data: &ActionData,
    targeting_context: &TargetingContext,
    shape: &AreaShape,
    fixed_on_actor: bool,
    point: &Point3<f32>,
    filters: &[EntityFilter],
) -> Vec<Entity> {
    let shape_transform = shape.parry3d_shape(
        &engine_state.world,
        action_data.actor.id(),
        fixed_on_actor,
        point,
    );

    let mut entities_in_shape = systems::geometry::entities_in_shape(
        &engine_state.world,
        shape_transform.shape.as_ref(),
        &shape_transform.transform,
        filters,
        Some(action_data.actor.id()),
    );

    // Only keep the entities that are valid targets
    entities_in_shape.retain(|entity| {
        targeting_context
            .allowed_target(engine_state, *entity, Some(action_data.actor.id()))
            .is_ok()
    });

    // Check if any of the entities are behind cover and remove them
    // TODO: Not sure what the best way to do this is, I guess it
    // depends on the shape?

    if fixed_on_actor {
        let actor_shape =
            systems::geometry::get_shape(&engine_state.world, action_data.actor.id()).unwrap();
        let actor_position = actor_shape.position();

        entities_in_shape.retain(|entity| {
            systems::geometry::line_of_sight_entity_point_filter(
                &engine_state.world,
                &engine_state.geometry,
                *entity,
                &actor_position,
                &LineOfSightTrajectory::Ray,
                &RaycastFilter::World,
            )
            .has_line_of_sight
        });
    } else if let AreaShape::Sphere { .. } = shape {
        entities_in_shape.retain(|entity| {
            systems::geometry::line_of_sight_entity_point_filter(
                &engine_state.world,
                &engine_state.geometry,
                *entity,
                point,
                &LineOfSightTrajectory::Ray,
                // TODO: Can't hide behind other entities?
                &RaycastFilter::World,
            )
            .has_line_of_sight
        });
    }

    entities_in_shape
}

pub fn targeting_context(
    world: &World,
    entity: Entity,
    action_id: &ActionId,
    context: &ActionContext,
) -> TargetingContext {
    // TODO: Handle missing action
    let action = get_action(action_id).unwrap();
    let mut targeting = action.targeting()(world, entity, context);
    systems::metamagic::targeting(world, entity, action, context, &mut targeting);
    systems::invocations::targeting(world, entity, context, &mut targeting);
    systems::spells::stat_block_targeting(world, entity, context, &mut targeting);
    targeting
}

pub fn targeting_context_data(world: &World, action_data: &ActionData) -> TargetingContext {
    targeting_context(
        world,
        action_data.actor.id(),
        &action_data.action_id,
        &action_data.context,
    )
}

/// Who a triggered reaction may be aimed at. Only a broad phase: `action_usable_on_targets` does
/// the exact range, filter and line of sight checks.
fn reaction_candidates(
    engine_state: &EngineState,
    reactor: Entity,
    event: &Event,
    trigger: &ReactionTrigger,
    reaction_id: &ActionId,
    context: &ActionContext,
) -> Vec<Entity> {
    let world = &engine_state.world;
    let in_range = || {
        let targeting_context = targeting_context(world, reactor, reaction_id, context);
        systems::geometry::entities_in_range_of_entity(
            world,
            reactor,
            &targeting_context.range.max(),
            &targeting_context.allowed_entities,
        )
    };
    match trigger.targets {
        ReactionTargets::Reactor => vec![reactor],
        ReactionTargets::TriggerActor => vec![event.actor().unwrap()],
        ReactionTargets::Choose => in_range(),
        ReactionTargets::ChooseByAttack {
            melee_feet,
            ranged_feet,
        } => {
            let Some(action) = engine_state.event_log.action_behind(event) else {
                return Vec::new();
            };
            let feet = if action.context.is_melee_attack() {
                melee_feet
            } else {
                ranged_feet
            };
            let mut candidates = in_range();
            candidates.retain(|candidate| {
                systems::geometry::distance_between_entities(world, reactor, *candidate)
                    .is_some_and(|distance| distance.get::<foot>() <= feet.into())
            });
            candidates.sort_by_key(|candidate| Some(*candidate) != event.actor());
            candidates
        }
    }
}

pub fn available_reactions_to_event(
    engine_state: &EngineState,
    reactor: Entity,
    event: &Event,
    skip_checks: &[ActionUsabilityCheck],
) -> Vec<ActionData> {
    let mut reactions = Vec::new();

    let available = systems::actions::available_actions(engine_state, reactor);
    let world = &engine_state.world;
    for (reaction_id, contexts_and_costs) in available {
        let Some(reaction) = systems::actions::get_action(&reaction_id) else {
            continue;
        };

        let Some(trigger) = &reaction.reaction_trigger else {
            continue;
        };

        // Only run the (Lua) trigger function for event kinds it has declared
        if !trigger.events.contains(&EventKindTag::from(&event.kind)) {
            continue;
        }

        if (trigger.function)(engine_state, &reactor, event) {
            for (context, resource_cost) in &contexts_and_costs {
                let candidates = reaction_candidates(
                    engine_state,
                    reactor,
                    event,
                    trigger,
                    &reaction_id,
                    context,
                );

                for candidate in candidates {
                    let target =
                        TargetInstance::entity(EntityIdentifier::from_world(world, candidate));

                    let usability_result = action_usable_on_targets(
                        engine_state,
                        reactor,
                        &reaction_id,
                        // TODO: For now assume that no reaction has variants
                        None,
                        context,
                        resource_cost,
                        &[target.clone()],
                        skip_checks,
                    );

                    if usability_result.is_ok() {
                        reactions.push(
                            ActionData::new(
                                EntityIdentifier::from_world(world, reactor),
                                reaction_id.clone(),
                                context.clone(),
                                resource_cost.clone(),
                                vec![target],
                            )
                            .with_trigger_event(event.id),
                        );
                    }
                }
            }
        }
    }

    reactions
}
