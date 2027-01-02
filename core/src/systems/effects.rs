use hecs::{Entity, Ref, World};
use tracing::debug;

use crate::{
    components::{
        actions::action::{
            ActionConditionResolution, ActionContext, ActionResultComponent, EffectResult,
            EffectResultKind,
        },
        d20::D20CheckDC,
        effects::{
            compelled::CompulsionEnd,
            condition_immunity::{ConditionImmunities, condition_word},
            effect::{
                EffectGrantedAction, EffectInstance, EffectInstanceId, EffectInstanceTemplate,
                EffectLifetime, EffectLifetimeTemplate, EffectStackingPolicy, EffectsMap,
            },
            effect_manager::EffectManager,
        },
        health::life_state::LifeState,
        id::{EffectId, EntityIdentifier},
        items::equipment::armor::ArmorClass,
        modifier::{FlatModifiable, ModifierSource},
        spells::spellbook::{GrantedSpellSource, SpellSource, Spellbook},
        time::TimeDuration,
    },
    engine::{
        engine_state::EngineState,
        event::{Event, EventKind, EventListener, ListenerSource},
    },
    registry::registry::EffectsRegistry,
    systems,
};

/// This gets used so often that it deserves its own function
pub fn effects(world: &World, entity: Entity) -> Ref<'_, EffectManager> {
    systems::helpers::get_component::<EffectManager>(world, entity)
}

pub fn effects_mut(world: &mut World, entity: Entity) -> &mut EffectManager {
    systems::helpers::get_component_mut::<EffectManager>(world, entity)
}

#[derive(Debug, Clone, PartialEq)]
pub enum EffectApplicationResult {
    Added(EffectInstanceId),
    RefreshedDuration(EffectInstanceId),
    /// Nothing was added: the effect is a condition the target is immune to
    /// ([`ConditionImmunities`]).
    Immune,
    // TODO: Does anyone care about the replaced effects?
    // Replaced(Vec<EffectInstance>),
}

impl From<EffectApplicationResult> for EffectResultKind {
    fn from(val: EffectApplicationResult) -> Self {
        match val {
            EffectApplicationResult::Added(_) => EffectResultKind::Applied,
            EffectApplicationResult::RefreshedDuration(_) => EffectResultKind::RefreshedDuration,
            EffectApplicationResult::Immune => EffectResultKind::None,
        }
    }
}

pub fn add_effect_template(
    engine_state: &mut EngineState,
    applier: Entity,
    target: Entity,
    source: ModifierSource,
    template: &EffectInstanceTemplate,
    context: Option<&ActionContext>,
    action_resolution: ActionConditionResolution,
) -> EffectApplicationResult {
    // Every effect reaches a creature through here (attacks, spells, scripts,
    // permanent effects), so a condition immunity holds against every source
    if is_immune(&engine_state.world, target, &template.effect_id)
        || systems::protection::bars(&engine_state.world, target, applier, &template.effect_id)
    {
        debug!(
            "Entity {:?} is immune to {:?}; not adding it",
            target, template.effect_id
        );
        log_immunity(engine_state, applier, target, &template.effect_id);
        return EffectApplicationResult::Immune;
    }

    // A new failure against an effect the creature already has is its second
    // failure, for an effect that turns into another one then
    if let Some(second_failure) =
        EffectsRegistry::get(&template.effect_id).and_then(|effect| effect.second_failure.clone())
    {
        let existing = effects(&engine_state.world, target)
            .iter()
            .find(|(_, instance)| instance.effect_id == template.effect_id)
            .map(|(id, _)| *id);
        if let Some(existing) = existing {
            return replace_with_second_failure(engine_state, target, &existing, &second_failure);
        }
    }

    let (parent_id, mut effect_instances) = template.instantiate(
        EntityIdentifier::from_world(&engine_state.world, applier),
        target,
        source.clone(),
        action_resolution,
    );

    {
        let applier_effects = effects(&engine_state.world, applier);
        for instance in effect_instances.values_mut() {
            instance.spell = context.and_then(|context| context.spell.clone());
            instance.item =
                systems::enchanted_items::object(&engine_state.world, target, &instance.effect_id)
                    .or_else(|| {
                        systems::made_items::kind_for(&engine_state.world, &instance.effect_id)
                    });
            instance.place =
                systems::phantasm::place(&engine_state.world, target, &instance.effect_id);
            instance.ward =
                systems::sanctuary::ward(engine_state, applier, &instance.effect_id, context);
            applier_effects.effect_lifetime(
                engine_state,
                applier,
                target,
                &instance.effect_id,
                &mut instance.lifetime,
            );
            // Extended Spell doubles a lasting effect of the spell it changes
            systems::metamagic::effect_lifetime(engine_state, applier, &mut instance.lifetime);
            // A stat block may give its spell a duration of its own
            systems::spells::stat_block_lifetime(
                &engine_state.world,
                applier,
                context,
                &mut instance.lifetime,
            );
        }
    }

    debug!(
        "Instantiated effect instances from template {:?} -> {:?}",
        template, effect_instances
    );

    let result = add_effect_instance(
        engine_state,
        target,
        parent_id,
        &mut effect_instances,
        context,
    );

    debug!(
        "Result of adding effect instance {:?} to entity {:?}: {:?}",
        parent_id, target, result
    );

    if let EffectApplicationResult::Added(parent_id) = result {
        register_end_conditions(engine_state, applier, target, &parent_id);
        // An Incapacitated grappler lets go, whatever laid the condition
        systems::grapple::end_broken_grapples(engine_state);
        // A swallowed creature isn't Grappled by its swallower
        crate::components::effects::swallow::settle(engine_state);
        // An Incapacitated creature leaves its Beast's form, and a form taken
        // over another ends the earlier one
        crate::components::effects::form::settle(engine_state);
        // An Incapacitated Paladin loses Divine Sense
        systems::channel_divinity::end_sense(engine_state);
        // A spell that ends when it is cast again
        if EffectsRegistry::get(&template.effect_id)
            .is_some_and(|effect| effect.ends_when_cast_again)
        {
            end_earlier_casts(engine_state, applier, &source, |id, instance| {
                *id != parent_id && instance.effect().ends_when_cast_again
            });
        }
        systems::warding_bond::on_added(engine_state, target, &template.effect_id);
        // Alter Self's new form takes the old one's place
        systems::alter_self::on_added(engine_state, target, &template.effect_id, &parent_id);
        // Unconscious lays Prone, which stays when it ends
        systems::unconscious::on_added(engine_state, applier, target, &template.effect_id);
        // Prone shakes a rider, or their mount
        systems::riding::on_added(engine_state, target, &template.effect_id);
    }
    log_immunity(engine_state, applier, target, &template.effect_id);

    result
}

/// Logs the condition an immunity of the living `target` just kept off it, when somebody else
/// tried to lay it: the effect itself, or the one it brings with it (a spell's Charmed). What a
/// condition brings with it (Paralyzed's Incapacitated) is that condition's own affair.
fn log_immunity(engine_state: &mut EngineState, applier: Entity, target: Entity, laid: &EffectId) {
    let world = &engine_state.world;
    if applier == target || !systems::health::is_alive(world, target) {
        return;
    }
    let kept_off = |effect: &EffectId| {
        condition_word(effect).is_some()
            && (is_immune(world, target, effect)
                || systems::protection::bars(world, target, applier, effect))
    };
    let condition = if condition_word(laid).is_some() {
        kept_off(laid).then(|| laid.clone())
    } else {
        EffectsRegistry::get(laid).and_then(|effect| {
            effect
                .children
                .iter()
                .find(|child| kept_off(child))
                .cloned()
        })
    };
    let Some(condition) = condition else {
        return;
    };
    let event = Event::new(EventKind::ConditionImmune {
        entity: EntityIdentifier::from_world(world, target),
        condition,
        by: EntityIdentifier::from_world(world, applier),
    });
    engine_state.process_event(event);
}

/// Registers the end conditions of every effect on `entity`, for an entity whose
/// effects didn't arrive through `add_effect_template` (loaded from a save)
pub fn register_all_end_conditions(engine_state: &mut EngineState, entity: Entity) {
    // A departed applier still has its effects end on their other conditions, while
    // conditions about the applier can no longer match anyone
    let parents: Vec<_> = effects(&engine_state.world, entity)
        .effects
        .iter()
        .filter(|(_, instance)| instance.is_parent())
        .map(|(id, instance)| {
            let applier = instance
                .applier(&engine_state.world)
                .unwrap_or(Entity::DANGLING);
            (*id, applier)
        })
        .collect();

    for (instance, applier) in parents {
        register_end_conditions(engine_state, applier, entity, &instance);
    }
}

/// Counterpart to `register_all_end_conditions`, for an entity leaving the world with
/// its effects still on it. Entities without effects (projectiles) are skipped.
pub fn unregister_all_end_conditions(engine_state: &mut EngineState, entity: Entity) {
    let Ok(effect_manager) = engine_state.world.get::<&EffectManager>(entity) else {
        return;
    };
    let instances: Vec<_> = effect_manager.effects.keys().copied().collect();
    drop(effect_manager);

    for id in instances {
        engine_state
            .event_dispatcher
            .remove_listeners_by_source(&ListenerSource::EffectInstance { id, entity });
    }
}

pub(crate) fn register_end_conditions(
    engine_state: &mut EngineState,
    applier: Entity,
    target: Entity,
    parent_instance: &EffectInstanceId,
) {
    debug!(
        "Registering end conditions for effect instance {:?} on entity {:?}",
        parent_instance, target
    );

    if let Some(parent_instance) = effects(&engine_state.world, target).get(parent_instance) {
        // End conditions can come from the applying action (e.g. Hold Person's
        // save DC) or from the effect definition itself (e.g. Rage)
        let end_conditions = &parent_instance
            .end_condition
            .iter()
            .chain(parent_instance.effect().end_conditions.iter())
            .collect::<Vec<_>>();

        for end_condition in end_conditions {
            engine_state.event_dispatcher.register_listener(
                EventListener::new(
                    end_condition.event_filter.instantiate(applier, target),
                    end_condition.on_trigger.callback(),
                    ListenerSource::EffectInstance {
                        id: parent_instance.instance_id,
                        entity: target,
                    },
                    false,
                )
                .with_kinds(end_condition.event_filter.kinds()),
            );
        }
    }
}

pub fn add_permanent_effect(
    engine_state: &mut EngineState,
    entity: Entity,
    effect_id: EffectId,
    source: &ModifierSource,
    context: Option<&ActionContext>,
) {
    add_effect_template(
        engine_state,
        entity,
        entity,
        source.clone(),
        &EffectInstanceTemplate {
            effect_id,
            lifetime: EffectLifetimeTemplate::Permanent,
            end_condition: None,
            grapple: None,
        },
        context,
        ActionConditionResolution::Unconditional,
    );
}

pub fn add_permanent_effects(
    engine_state: &mut EngineState,
    entity: Entity,
    effects: &[EffectId],
    source: &ModifierSource,
    context: Option<&ActionContext>,
) {
    for effect_id in effects {
        add_permanent_effect(engine_state, entity, effect_id.clone(), source, context);
    }
}

/// Whether `entity` is immune to the condition `effect_id` by its
/// [`ConditionImmunities`]; always `false` for an effect that isn't a condition.
pub fn is_immune(world: &World, entity: Entity, effect_id: &EffectId) -> bool {
    if world
        .get::<&ConditionImmunities>(entity)
        .is_ok_and(|immunities| immunities.blocks(effect_id))
    {
        return true;
    }
    // An effect the creature has may make it immune for as long as it lasts
    // (Petrified: "You have Immunity to the Poisoned condition")
    let Some(word) = condition_word(effect_id) else {
        return false;
    };
    world.get::<&EffectManager>(entity).is_ok_and(|manager| {
        manager.values().any(|instance| {
            instance
                .effect()
                .condition_immunities
                .iter()
                .any(|immune| immune == word)
        })
    })
}

/// Ends the effect instance `id` on `entity` and lays, from the same applier and
/// source, the effect a second failed save against it turns it into (the
/// Basilisk's Petrifying Gaze: "Second Failure: The target has the Petrified
/// condition instead of the Restrained condition"). The new effect is permanent
/// when the old one was, and otherwise lasts what was left of the old one, under
/// the same concentration (Sleep: "the target has the Unconscious condition for
/// the duration").
pub fn replace_with_second_failure(
    engine_state: &mut EngineState,
    entity: Entity,
    id: &EffectInstanceId,
    second_failure: &EffectId,
) -> EffectApplicationResult {
    let Some(lifetime) = effects(&engine_state.world, entity)
        .get(id)
        .map(|instance| instance.lifetime.clone())
    else {
        return EffectApplicationResult::Immune;
    };
    replace_with_second_failure_lasting(engine_state, entity, id, second_failure, lifetime)
}

/// Makes again the saving throw the effect instance `id` was laid with, as Hold Person's
/// target does at the end of each of its turns: a success ends the effect, and a failure
/// turns it into its second failure, if it has one, for `lifetime_after`. `advantage` is
/// what gives this one save Advantage (Hideous Laughter's, "triggered by damage").
pub fn repeat_save(
    engine_state: &mut EngineState,
    entity: Entity,
    id: &EffectInstanceId,
    lifetime_after: EffectLifetime,
    advantage: Option<ModifierSource>,
) {
    if let Some(dc) = save_laid_with(&engine_state.world, entity, id) {
        save_to_end(engine_state, entity, id, &dc, lifetime_after, advantage);
    }
}

/// The saving throw the effect instance `id` was laid with, if it was laid with one
pub fn save_laid_with(world: &World, entity: Entity, id: &EffectInstanceId) -> Option<D20CheckDC> {
    let resolution = effects(world, entity).get(id)?.action_resolution.clone();
    match resolution {
        // No check to repeat
        ActionConditionResolution::Unconditional => None,
        ActionConditionResolution::Conditional {
            dc: dc @ D20CheckDC::SavingThrow { .. },
            ..
        } => Some(dc),
        // TODO: Is this used anywhere?
        ActionConditionResolution::Conditional { .. } => todo!(
            "Repeat apply condition for attack roll or skill check DCs is not yet implemented"
        ),
    }
}

/// [`repeat_save`] against `dc`, for an effect no save was made against as it was laid
/// (Searing Smite's fire)
pub fn save_to_end(
    engine_state: &mut EngineState,
    entity: Entity,
    id: &EffectInstanceId,
    dc: &D20CheckDC,
    lifetime_after: EffectLifetime,
    advantage: Option<ModifierSource>,
) {
    save_to_end_then(
        engine_state,
        entity,
        id,
        dc,
        lifetime_after,
        advantage,
        |_| {},
    );
}

/// [`save_to_end`], with `then` run once the save is settled and what it brings is done
pub fn save_to_end_then(
    engine_state: &mut EngineState,
    entity: Entity,
    id: &EffectInstanceId,
    dc: &D20CheckDC,
    lifetime_after: EffectLifetime,
    advantage: Option<ModifierSource>,
    then: impl Fn(&mut EngineState) + Send + Sync + 'static,
) {
    let Some(instance) = effects(&engine_state.world, entity).get(id).cloned() else {
        return;
    };
    let second_failure = instance.effect().second_failure.clone();
    // The repeat is a save against what laid the effect, as the first was: Magic
    // Resistance and the DC's source read the action
    let action = match &instance.source {
        ModifierSource::Action(action) => Some(action.clone()),
        _ => None,
    };
    // Protected from the creature that laid it, the target has Advantage
    let advantage =
        advantage.or_else(|| systems::protection::steadies(&engine_state.world, entity, &instance));
    let id = *id;
    // ...and it guards against the effect it would end
    let event = systems::d20::check_on(
        engine_state,
        entity,
        dc,
        action.as_ref(),
        systems::d20::CheckTerms {
            guards: std::slice::from_ref(&instance.effect_id),
            advantage,
            ..Default::default()
        },
    );
    systems::d20::settle(engine_state, event, move |engine_state, result, dc| {
        if result.is_success(dc) {
            systems::compelled::end(engine_state, entity, &[id], CompulsionEnd::Resisted);
        } else if let Some(second_failure) = &second_failure {
            // A failed repeat save is the second failure: the effect gives way to the
            // one it turns into
            replace_with_second_failure_lasting(
                engine_state,
                entity,
                &id,
                second_failure,
                lifetime_after.clone(),
            );
        }
        then(engine_state);
    });
}

/// [`replace_with_second_failure`], with the new effect lasting `lifetime`: what
/// is left of the old one after the turn boundary at which its repeated save
/// failed, as the old one would have counted it down there.
pub fn replace_with_second_failure_lasting(
    engine_state: &mut EngineState,
    entity: Entity,
    id: &EffectInstanceId,
    second_failure: &EffectId,
    lifetime: EffectLifetime,
) -> EffectApplicationResult {
    let Some((applier, source)) = effects(&engine_state.world, entity)
        .get(id)
        .map(|instance| {
            (
                instance.applier(&engine_state.world).unwrap_or(entity),
                instance.source.clone(),
            )
        })
    else {
        return EffectApplicationResult::Immune;
    };
    // Laid before the old one ends, so that the concentration on it moves over
    // rather than ending with nothing held
    let result = add_effect_template(
        engine_state,
        applier,
        entity,
        source,
        &EffectInstanceTemplate {
            effect_id: second_failure.clone(),
            lifetime: EffectLifetimeTemplate::Permanent,
            end_condition: None,
            grapple: None,
        },
        None,
        ActionConditionResolution::Unconditional,
    );
    if let EffectApplicationResult::Added(new_id) = result {
        if !matches!(lifetime, EffectLifetime::Permanent) {
            let manager = effects_mut(&mut engine_state.world, entity);
            let mut pending = vec![new_id];
            while let Some(instance_id) = pending.pop() {
                if let Some(instance) = manager.get_mut(&instance_id) {
                    instance.lifetime = lifetime.clone();
                    pending.extend(instance.children.iter().copied());
                }
            }
        }
        if let Ok(spellbook) = engine_state.world.query_one_mut::<&mut Spellbook>(applier) {
            spellbook
                .concentration_tracker_mut()
                .replace_effect_instance(entity, id, second_failure.clone(), new_id);
        }
    }
    remove_effect(engine_state, entity, id);
    result
}

fn add_effect_instance(
    engine_state: &mut EngineState,
    entity: Entity,
    instance_id: EffectInstanceId,
    effect_instances: &mut EffectsMap,
    context: Option<&ActionContext>,
) -> EffectApplicationResult {
    if let Some(instance) = effect_instances.shift_remove(&instance_id) {
        // A child condition the creature is immune to (e.g. Paralyzed's
        // Incapacitated) is left out, while the rest of the effect still applies
        let world = &engine_state.world;
        let applier = instance.applier(world);
        let immune = |effect: &EffectId| {
            is_immune(world, entity, effect)
                || applier.is_some_and(|applier| {
                    systems::protection::bars(world, entity, applier, effect)
                })
        };
        if immune(&instance.effect_id) {
            debug!(
                "Entity {:?} is immune to {:?}; leaving it out",
                entity, instance.effect_id
            );
            return EffectApplicationResult::Immune;
        }

        let effect = instance.effect();

        // An effect that holds only with its children is not laid at all on a
        // creature immune to one of them (no poison, no hold on healing; no
        // poison, no paralysis)
        if effect
            .children
            .iter()
            .any(|child| effect.requires_child(child) && immune(child))
        {
            debug!(
                "Entity {:?} is immune to a child of {:?}; leaving it out",
                entity, instance.effect_id
            );
            return EffectApplicationResult::Immune;
        }

        match instance.effect().stacking_policy {
            EffectStackingPolicy::Stack => { /* Don't need to do anything here? */ }

            EffectStackingPolicy::Replace => {
                if has_effect(engine_state, entity, effect.id()) {
                    debug!("Replacing effect {:?} on entity {:?}", effect.id(), entity);
                    remove_effects_by_id(engine_state, entity, effect.id());
                }
            }

            EffectStackingPolicy::RefreshDuration => {
                if has_effect(engine_state, entity, effect.id()) {
                    debug!(
                        "Refreshing duration of effect {:?} on entity {:?}",
                        effect.id(),
                        entity
                    );
                    refresh_effect_duration(engine_state, entity, effect.id());
                    return EffectApplicationResult::RefreshedDuration(instance_id);
                }
            }
        }

        debug!(
            "Adding effect instance to entity {:?}: {:?} ",
            entity, instance,
        );

        apply_and_replace(engine_state, entity, &instance, context);

        for child_instance in &instance.children {
            add_effect_instance(
                engine_state,
                entity,
                *child_instance,
                effect_instances,
                context,
            );
        }

        effects_mut(&mut engine_state.world, entity).insert(instance);
    }

    EffectApplicationResult::Added(instance_id)
}

fn apply_and_replace(
    engine_state: &mut EngineState,
    entity: Entity,
    effect_instance: &EffectInstance,
    context: Option<&ActionContext>,
) -> Vec<EffectInstance> {
    let effect = effect_instance.effect();

    let replaced = if let Some(replaces) = &effect.replaces {
        // TODO: Not sure how best to find the instance that should be replaced.
        // It's probably always just one?
        remove_effects_by_id(engine_state, entity, replaces)
    } else {
        Vec::new()
    };

    if let Some(on_apply) = &effect.on_apply {
        on_apply(engine_state, entity, context);
    }
    systems::made_items::bring(engine_state, entity, effect_instance);

    for action in &effect.actions {
        debug!(
            "Applying action granted by effect {:?} to entity {:?}: {:?}",
            effect.id, entity, action
        );

        match action {
            EffectGrantedAction::Action { id } => {
                // TODO: Might need some work under the hood
                systems::actions::add_action(&mut engine_state.world, entity, id);
            }
            EffectGrantedAction::Spell { id, .. } => {
                let level = granted_level(action, effect_instance);
                let _ = systems::spells::add_spell(
                    engine_state,
                    entity,
                    id,
                    &SpellSource::Granted {
                        source: GrantedSpellSource::Effect(effect.id.clone()),
                        level,
                    },
                );
            }
        }
    }

    replaced
}

/// The level a spell an effect grants is cast at
fn granted_level(action: &EffectGrantedAction, instance: &EffectInstance) -> u8 {
    match action {
        EffectGrantedAction::Spell {
            level,
            at_cast_level: true,
            ..
        } => instance
            .spell
            .as_ref()
            .map_or(*level, |spell| spell.level.max(*level)),
        EffectGrantedAction::Spell { level, .. } => *level,
        EffectGrantedAction::Action { .. } => 0,
    }
}

/// An Armor Class an effect holds no lower than a number (Barkskin's 17), after everything
/// else that changes it
pub fn raise_armor_class(world: &World, entity: Entity, armor_class: &mut ArmorClass) {
    let effects = effects(world, entity);
    let highest = effects
        .values()
        .filter_map(|instance| Some((instance.effect().armor_class_at_least?, instance)))
        .max_by_key(|(at_least, _)| *at_least);
    if let Some((at_least, instance)) = highest {
        let lacks = at_least - armor_class.total();
        if lacks > 0 {
            armor_class.add_modifier(ModifierSource::Effect(instance.effect_id.clone()), lacks);
        }
    }
}

/// "The spell ends early if you cast it again": what `applier` laid earlier with `source`, of
/// what `ends` picks
pub(crate) fn end_earlier_casts(
    engine_state: &mut EngineState,
    applier: Entity,
    source: &ModifierSource,
    ends: impl Fn(&EffectInstanceId, &EffectInstance) -> bool,
) {
    let world = &engine_state.world;
    let mut earlier = Vec::new();
    for (entity, manager) in world.query::<(Entity, &EffectManager)>().iter() {
        for (id, instance) in manager.iter() {
            if instance.source == *source
                && instance.applier(world) == Some(applier)
                && ends(id, instance)
            {
                earlier.push((entity, *id));
            }
        }
    }
    for (entity, id) in earlier {
        remove_effect(engine_state, entity, &id);
    }
}

/// Ends every instance of `effect_id` that waits for a turn of the creature that
/// laid it, now dead or gone: a condition that lasts until its source's next
/// turn, a turn that never comes (the Lion's Roar, the Pirate's Enthralling
/// Panache). An instance timed by its target's own turns stays, with its repeat
/// saves: the Quasit's Scare lasts its minute after the Quasit dies.
pub fn end_orphaned(engine_state: &mut EngineState, effect_id: &EffectId) {
    let orphaned: Vec<(Entity, EffectInstanceId)> = {
        let world = &engine_state.world;
        let mut orphaned = Vec::new();
        for (entity, manager) in world.query::<(Entity, &EffectManager)>().iter() {
            for (id, instance) in manager.iter() {
                if instance.effect_id != *effect_id || !instance.timed_by_applier() {
                    continue;
                }
                let gone = match instance.applier(world) {
                    None => true,
                    Some(source) => world
                        .get::<&LifeState>(source)
                        .is_ok_and(|state| *state == LifeState::Dead),
                };
                if gone {
                    orphaned.push((entity, *id));
                }
            }
        }
        orphaned
    };

    for (entity, id) in orphaned {
        remove_effect(engine_state, entity, &id);
    }
}

/// Ends every `effect_id` instance `applier` laid that is timed by its own
/// turns: the ones [`end_orphaned`] would end once `applier` is gone, ended
/// while it is still here (it is about to leave the world).
pub fn end_timed_by(engine_state: &mut EngineState, applier: Entity, effect_id: &EffectId) {
    let timed: Vec<(Entity, EffectInstanceId)> = {
        let world = &engine_state.world;
        let mut timed = Vec::new();
        for (entity, manager) in world.query::<(Entity, &EffectManager)>().iter() {
            for (id, instance) in manager.iter() {
                if instance.effect_id == *effect_id
                    && instance.timed_by_applier()
                    && instance.applier(world) == Some(applier)
                {
                    timed.push((entity, *id));
                }
            }
        }
        timed
    };

    for (entity, id) in timed {
        remove_effect(engine_state, entity, &id);
    }
}

/// Ends an effect instance and lays `effect` in its place, permanent and by the same
/// applier (oil that catches); see
/// [`crate::components::effects::effect::EffectEndVerb::Become`]. A creature that has
/// `effect` already keeps the one it has: what set the oil alight may have set the
/// creature alight too, and one fire burns once
pub fn replace_with(
    engine_state: &mut EngineState,
    entity: Entity,
    instance_id: &EffectInstanceId,
    effect: &EffectId,
) {
    let removed = remove_effect(engine_state, entity, instance_id);
    let Some(ended) = removed
        .iter()
        .find(|instance| instance.instance_id == *instance_id)
    else {
        return;
    };
    let dead = engine_state
        .world
        .get::<&LifeState>(entity)
        .is_ok_and(|life_state| *life_state == LifeState::Dead);
    if dead {
        return;
    }
    if has_effect(engine_state, entity, effect) {
        return;
    }
    let applier = ended.applier(&engine_state.world).unwrap_or(entity);
    let result = add_effect_template(
        engine_state,
        applier,
        entity,
        ModifierSource::Effect(ended.effect_id.clone()),
        &EffectInstanceTemplate {
            effect_id: effect.clone(),
            lifetime: EffectLifetimeTemplate::Permanent,
            end_condition: None,
            grapple: None,
        },
        None,
        ActionConditionResolution::Unconditional,
    );
    if matches!(result, EffectApplicationResult::Added(_)) {
        engine_state.process_event(Event::action_result_event(
            EntityIdentifier::from_world(&engine_state.world, entity),
            ActionResultComponent::Effect(EffectResult {
                resolution: ActionConditionResolution::Unconditional,
                effects: effect_id_and_children(effect),
                result: EffectResultKind::Applied,
            }),
        ));
    }
}

/// Whether a log tells that `instance` ended. A grapple has no duration but its end is news, as
/// is what was tied to it, and so is a web's (destroyed), an injury's (healed), and that of an
/// effect that ended with its child (the Death Dog's poison)
fn end_is_news(instance: &EffectInstance) -> bool {
    let effect = instance.effect();
    instance.is_parent()
        && (!instance.is_permanent()
            || instance.grapple.is_some()
            || effect.web.is_some()
            || effect.ends_at_full_hit_points
            || effect.requires_children
            || !effect.requires.is_empty())
}

pub fn remove_effect(
    engine_state: &mut EngineState,
    entity: Entity,
    instance_id: &EffectInstanceId,
) -> Vec<EffectInstance> {
    debug!("Removing effect {:?} from entity {:?}", instance_id, entity);

    let mut removed_effects = Vec::new();

    if let Ok(effects) = engine_state
        .world
        .query_one_mut::<&mut EffectManager>(entity)
        && let Some(effect_instance) = effects.remove(instance_id)
    {
        let effect = effect_instance.effect();
        if let Some(on_unapply) = &effect.on_unapply {
            on_unapply(engine_state, entity);
        }
        systems::made_items::on_end(engine_state, &effect_instance);

        for action in &effect.actions {
            debug!(
                "Removing action granted by effect {:?} from entity {:?}: {:?}",
                effect.id, entity, action
            );

            match action {
                EffectGrantedAction::Action { id } => {
                    // Another instance may still grant it: held by two grapplers,
                    // the creature escaped from one keeps its Escape action
                    let still_granted =
                        self::effects(&engine_state.world, entity)
                            .values()
                            .any(|other| {
                                other.effect().actions.iter().any(|granted| match granted {
                                    EffectGrantedAction::Action { id: granted_id } => {
                                        granted_id == id
                                    }
                                    EffectGrantedAction::Spell { .. } => false,
                                })
                            });
                    if !still_granted {
                        systems::actions::remove_action(&mut engine_state.world, entity, id);
                    }
                }
                EffectGrantedAction::Spell { id, .. } => {
                    let level = granted_level(action, &effect_instance);
                    let _ = systems::spells::remove_spell(
                        engine_state,
                        entity,
                        id,
                        &SpellSource::Granted {
                            source: GrantedSpellSource::Effect(effect.id.clone()),
                            level,
                        },
                    );
                }
            }
        }

        // An effect the applier concentrates on no longer holds its concentration
        // once it's gone, whether it ran out or was removed
        if let Some(applier) = effect_instance.applier(&engine_state.world)
            && let Ok(spellbook) = engine_state.world.query_one_mut::<&mut Spellbook>(applier)
        {
            spellbook
                .concentration_tracker_mut()
                .remove_effect_instance(entity, instance_id);
        }

        engine_state
            .event_dispatcher
            .remove_listeners_by_source(&ListenerSource::EffectInstance {
                id: *instance_id,
                entity,
            });

        systems::compelled::log_end(engine_state, entity, &effect_instance);
        systems::things::log_end(engine_state, entity, &effect_instance);
        if effect.ethereal || effect.swallow.is_some() {
            systems::movement::to_a_free_spot(engine_state, entity);
        }
        if effect.suffocating {
            systems::exhaustion::breathe(engine_state, entity);
        }

        if end_is_news(&effect_instance) {
            let mut effects = systems::effects::effect_id_and_children(&effect_instance.effect_id);
            if let Some(grapple) = &effect_instance.grapple {
                effects.extend(grapple.tied.iter().cloned());
            }
            engine_state.process_event(Event::action_result_event(
                EntityIdentifier::from_world(&engine_state.world, entity),
                ActionResultComponent::Effect(EffectResult {
                    resolution: ActionConditionResolution::Unconditional,
                    effects,
                    result: EffectResultKind::Removed,
                }),
            ));
        }

        for child_id in effect_instance.children.iter() {
            removed_effects.extend(remove_effect(engine_state, entity, child_id));
        }

        // The end of a child ends a parent that holds only with it (the Chuul's
        // tentacles end with their Poisoned, and their Paralyzed with them)
        if let Some(parent_id) = effect_instance.parent
            && systems::effects::effects(&engine_state.world, entity)
                .get(&parent_id)
                .is_some_and(|parent| parent.effect().requires_child(&effect_instance.effect_id))
        {
            removed_effects.extend(remove_effect(engine_state, entity, &parent_id));
        }

        removed_effects.push(effect_instance);
    }

    removed_effects
}

pub fn remove_effects(
    engine_state: &mut EngineState,
    entity: Entity,
    effects: &[EffectInstanceId],
) -> Vec<EffectInstance> {
    let mut removed_effects = Vec::new();
    for effect_id in effects {
        removed_effects.extend(remove_effect(engine_state, entity, effect_id));
    }
    removed_effects
}

pub fn remove_effects_by_source(
    engine_state: &mut EngineState,
    entity: Entity,
    source: &ModifierSource,
) -> Vec<EffectInstance> {
    remove_effects_by_filter(engine_state, entity, |effect_instance| {
        effect_instance.source == *source
    })
}

pub fn remove_effects_by_id(
    engine_state: &mut EngineState,
    entity: Entity,
    effect_id: &EffectId,
) -> Vec<EffectInstance> {
    remove_effects_by_filter(engine_state, entity, |effect_instance| {
        effect_instance.effect_id == *effect_id
    })
}

pub fn remove_temporary_effects(
    engine_state: &mut EngineState,
    entity: Entity,
) -> Vec<EffectInstance> {
    remove_effects_by_filter(engine_state, entity, |effect_instance| {
        !effect_instance.is_permanent()
    })
}

/// Ends `condition` on `entity`: every temporary instance of it goes, together with the
/// effect that imposed it (its topmost parent, e.g. Hold Person for Paralyzed). Permanent
/// effects stay, except one that lasts until something ends it (Burning). Returns what was removed.
pub fn end_condition(
    engine_state: &mut EngineState,
    entity: Entity,
    condition: &EffectId,
) -> Vec<EffectInstance> {
    end_condition_where(engine_state, entity, condition, |_, _| true)
}

/// [`end_condition`] for only the instances of `condition` that `filter` keeps
/// (the Escape action ends one grappler's Grappled, not another's)
pub fn end_condition_where(
    engine_state: &mut EngineState,
    entity: Entity,
    condition: &EffectId,
    filter: impl Fn(&World, &EffectInstance) -> bool,
) -> Vec<EffectInstance> {
    let roots: Vec<EffectInstanceId> = {
        let world = &engine_state.world;
        let manager = effects(world, entity);
        let mut roots = Vec::new();
        for (id, instance) in manager.iter() {
            if instance.effect_id != *condition || !filter(world, instance) {
                continue;
            }
            let (mut root_id, mut root) = (*id, instance);
            while let Some(parent_id) = root.parent
                && let Some(parent) = manager.get(&parent_id)
            {
                (root_id, root) = (parent_id, parent);
            }
            // A grapple has no duration, and still ends (the Escape action); so
            // does an effect that lasts until something ends it, named itself
            // (Burning, put out by action.extinguish_burning)
            let lasts_until_ended = root_id == *id && root.effect().lasts_until_ended;
            // An effect that holds only with this condition ends with it (the
            // Death Dog's poison, ended on a successful repeated save)
            let tied = root.effect().requires_child(condition);
            if (!root.is_permanent() || root.grapple.is_some() || lasts_until_ended || tied)
                && !roots.contains(&root_id)
            {
                roots.push(root_id);
            }
        }
        roots
    };
    remove_effects(engine_state, entity, &roots)
}

pub fn remove_effects_by_filter(
    engine_state: &mut EngineState,
    entity: Entity,
    filter: impl Fn(&EffectInstance) -> bool,
) -> Vec<EffectInstance> {
    let instance_ids: Vec<EffectInstanceId> = effects(&engine_state.world, entity)
        .iter()
        .filter_map(|(id, effect_instance)| {
            if filter(effect_instance) {
                Some(*id)
            } else {
                None
            }
        })
        .collect();

    let mut removed_effects = Vec::new();

    for instance_id in instance_ids {
        removed_effects.extend(remove_effect(engine_state, entity, &instance_id));
    }

    removed_effects
}

/// Whether `entity` is under the effect. A thing lying on the ground is under none: an action's
/// target script may be asked about one before its allowed targets rule it out.
pub fn has_effect(engine_state: &EngineState, entity: Entity, effect_id: &EffectId) -> bool {
    let Ok(effects) = engine_state.world.get::<&EffectManager>(entity) else {
        return false;
    };
    effects
        .iter()
        .any(|(_, effect_instance)| effect_instance.effect_id == *effect_id)
}

/// Whether the creature has the effect from `applier`, and not only from somebody else
pub fn has_effect_from(
    engine_state: &EngineState,
    entity: Entity,
    effect_id: &EffectId,
    applier: Entity,
) -> bool {
    engine_state
        .world
        .get::<&EffectManager>(entity)
        .is_ok_and(|effects| {
            effects.iter().any(|(_, effect)| {
                effect.effect_id == *effect_id
                    && effect.applier(&engine_state.world) == Some(applier)
            })
        })
}

pub fn effect_remaining_duration(
    engine_state: &EngineState,
    entity: Entity,
    effect_id: &EffectId,
) -> Option<TimeDuration> {
    effects(&engine_state.world, entity)
        .iter()
        .find_map(|(_, effect_instance)| {
            if effect_instance.effect_id == *effect_id {
                match effect_instance.lifetime {
                    EffectLifetime::Permanent => Some(TimeDuration::permanent()),
                    EffectLifetime::TurnBoundary { remaining, .. } => Some(remaining),
                }
            } else {
                None
            }
        })
}

fn instances_by_id(
    engine_state: &EngineState,
    entity: Entity,
    effect_id: &EffectId,
) -> Vec<EffectInstanceId> {
    effects(&engine_state.world, entity)
        .iter()
        .filter_map(|(id, effect_instance)| {
            if effect_instance.effect_id == *effect_id {
                Some(*id)
            } else {
                None
            }
        })
        .collect()
}

fn children_by_parent_id(
    engine_state: &EngineState,
    entity: Entity,
    parent_id: &EffectInstanceId,
) -> Vec<EffectInstanceId> {
    effects(&engine_state.world, entity)
        .iter()
        .filter_map(|(id, effect_instance)| {
            if effect_instance.parent == Some(*parent_id) {
                Some(*id)
            } else {
                None
            }
        })
        .collect()
}

fn instances_and_children_by_id(
    engine_state: &EngineState,
    entity: Entity,
    effect_id: &EffectId,
) -> Vec<EffectInstanceId> {
    let mut instances = instances_by_id(engine_state, entity, effect_id);
    let mut children = Vec::new();

    for instance_id in &instances {
        children.extend(children_by_parent_id(engine_state, entity, instance_id));
    }

    instances.extend(children);
    instances
}

pub fn extend_effect_duration(
    engine_state: &mut EngineState,
    entity: Entity,
    effect_id: &EffectId,
    duration: &TimeDuration,
) {
    let instance_ids = instances_and_children_by_id(engine_state, entity, effect_id);

    let effects = effects_mut(&mut engine_state.world, entity);
    for instance_id in instance_ids {
        if let Some(effect_instance) = effects.effects.get_mut(&instance_id) {
            effect_instance.extend_remaing_duration(duration);
        }
    }
}

pub fn refresh_effect_duration(
    engine_state: &mut EngineState,
    entity: Entity,
    effect_id: &EffectId,
) {
    let instance_ids = instances_and_children_by_id(engine_state, entity, effect_id);

    let effects = effects_mut(&mut engine_state.world, entity);
    for instance_id in instance_ids {
        if let Some(effect_instance) = effects.effects.get_mut(&instance_id) {
            effect_instance.refresh_remaining_duration();
        }
    }
}

pub fn effect_id_and_children(effect_id: &EffectId) -> Vec<EffectId> {
    // Root first, then children recursively
    let mut ids = vec![effect_id.clone()];

    let effect = EffectsRegistry::get(effect_id)
        .unwrap_or_else(|| panic!("Effect definition not found for {}", effect_id));

    for child in &effect.children {
        ids.extend(effect_id_and_children(child));
    }

    ids
}
