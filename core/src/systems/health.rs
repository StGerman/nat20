use std::{cmp::max, ops::Deref};

use hecs::{Entity, World};
use tracing::debug;

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::action::{
            ActionConditionResolution, ActionResult, ActionResultComponent, DamageResult,
        },
        d20::D20CheckDC,
        damage::{
            DamageMitigationResult, DamageResistances, DamageRoll, DamageRollResult, DamageType,
        },
        dice::{DiceSet, DiceSetResult, DieSize},
        effects::{compelled::CompulsionEnd, effect_manager::EffectManager},
        health::{
            bloodied::{is_bloodied, record_before_damage},
            hit_point_dice::{HitPointDice, HitPointDiceError},
            hit_points::HitPoints,
            life_state::{DeathPolicy, DeathSavingThrows, LifeState},
        },
        id::EntityIdentifier,
        level::CharacterLevels,
        modifier::{ModifierKind, ModifierKindResult, ModifierMap, ModifierResult, ModifierSource},
        saving_throw::SavingThrowKind,
        spells::{concentration::CONCENTRATION_SAVING_THROW_DC_DEFAULT, spellbook::Spellbook},
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{CallbackResult, Event, EventCallback, EventKind},
    },
    registry::registry::ClassesRegistry,
    systems::{self, time::RestKind},
};

/// Heals the creature. Healing never brings back the dead: a dead creature is left unchanged.
/// A creature that can't regain Hit Points ([`cant_regain_hit_points`]) is left unchanged too.
pub fn heal(world: &mut World, target: Entity, amount: u32) -> Option<LifeState> {
    if cant_regain_hit_points(world, target) {
        return None;
    }
    regain(world, target, amount)
}

/// Whether the creature can't regain Hit Points: it is a swarm ([`systems::swarm`]),
/// or an effect on it says so (the Mummy's curse, the Bearded Devil's Beard poison).
pub fn cant_regain_hit_points(world: &World, target: Entity) -> bool {
    systems::swarm::is_swarm(world, target)
        || world.get::<&EffectManager>(target).is_ok_and(|effects| {
            effects
                .values()
                .any(|instance| instance.effect().cant_regain_hit_points)
        })
}

/// Whether an effect on the creature keeps a Long Rest from returning its
/// decreased Hit Point maximum to normal (the Mummy's curse).
pub fn holds_hit_point_maximum(world: &World, target: Entity) -> bool {
    world.get::<&EffectManager>(target).is_ok_and(|effects| {
        effects
            .values()
            .any(|instance| instance.effect().holds_hit_point_maximum)
    })
}

/// The creature loses a roll of `dice` Hit Points ([`lose_hit_points`]), e.g. the
/// infernal wound's 1d10 at the start of each of its turns. The roll rides on the
/// [`EventKind::HitPointsLost`] it logs.
pub fn lose_rolled_hit_points(engine_state: &mut EngineState, target: Entity, dice: &DiceSet) {
    let roll = dice.roll();
    lose(engine_state, target, roll.total(), Some(roll));
}

/// The creature takes a roll of `dice` damage of `damage_type` from `source`, with
/// no attack or saving throw (Burning's 1d4 Fire damage at the start of each of
/// its turns): resistance, immunity and Temporary Hit Points meet it as they meet
/// any damage. Its roll is logged as a [`EventKind::DamageRollResolved`], the
/// damage as an action result. A dead creature takes none.
pub fn take_rolled_damage(
    engine_state: &mut EngineState,
    target: Entity,
    dice: &DiceSet,
    bonus: i32,
    damage_type: DamageType,
    source: &ModifierSource,
) {
    if engine_state
        .world
        .get::<&LifeState>(target)
        .is_ok_and(|life_state| *life_state == LifeState::Dead)
    {
        return;
    }
    let kind = if bonus == 0 {
        ModifierKind::Dice(*dice)
    } else {
        ModifierKind::Composite(vec![ModifierKind::Dice(*dice), ModifierKind::Flat(bonus)])
    };
    take_damage_of(engine_state, target, kind, damage_type, source);
}

/// As [`take_rolled_damage`], for any amount: dice, a number or both (the A5E Box
/// of Bees' "takes 1 point of damage", from a script)
pub fn take_damage_of(
    engine_state: &mut EngineState,
    target: Entity,
    kind: ModifierKind,
    damage_type: DamageType,
    source: &ModifierSource,
) {
    take_damage_dealt_by(engine_state, target, kind, damage_type, source, None);
}

/// As [`take_damage_of`], dealt by what its `dealer` did, if someone did it: a spell that hurts
/// again on a later turn is still its caster's damage (Phantasmal Force), to whoever answers it
pub fn take_damage_dealt_by(
    engine_state: &mut EngineState,
    target: Entity,
    kind: ModifierKind,
    damage_type: DamageType,
    source: &ModifierSource,
    dealer: Option<&ActionData>,
) {
    if engine_state
        .world
        .get::<&LifeState>(target)
        .is_ok_and(|life_state| *life_state == LifeState::Dead)
    {
        return;
    }
    let mut damage_roll =
        DamageRoll::new(ModifierMap::from(source.clone(), kind), damage_type).roll(false);
    // Logged as an action's damage roll is, before the damage it deals. Damage that is no one's
    // is rolled by the creature that takes it
    let victim = EntityIdentifier::from_world(&engine_state.world, target);
    engine_state.process_event(Event::new(EventKind::DamageRollResolved {
        actor: dealer.map_or(victim, |dealer| dealer.actor),
        result: damage_roll.clone(),
    }));
    let (damage_taken, new_life_state) =
        damage(engine_state, target, &mut damage_roll, dealer, None);
    let Some(dealer) = dealer else {
        return announce_damage(
            engine_state,
            target,
            damage_roll,
            damage_taken,
            new_life_state,
        );
    };
    engine_state.process_event(Event::new(EventKind::ActionResult {
        result: ActionResult {
            target: victim,
            components: vec![ActionResultComponent::Damage(DamageResult {
                resolution: ActionConditionResolution::Unconditional,
                damage_roll: Some(damage_roll),
                damage_taken,
                new_life_state,
            })],
        },
        actor: Some(dealer.actor),
        action: Some(dealer.action_id.clone()),
    }));
}

/// Reports damage no action dealt (an effect's own) as an action result event.
pub fn announce_damage(
    engine_state: &mut EngineState,
    target: Entity,
    damage_roll: DamageRollResult,
    damage_taken: Option<DamageMitigationResult>,
    new_life_state: Option<LifeState>,
) {
    engine_state.process_event(Event::action_result_event(
        EntityIdentifier::from_world(&engine_state.world, target),
        ActionResultComponent::Damage(DamageResult {
            resolution: ActionConditionResolution::Unconditional,
            damage_roll: Some(damage_roll),
            damage_taken,
            new_life_state,
        }),
    ));
}

/// Decreases the creature's Hit Point maximum by `amount` (a Death Dog's 1d10, a
/// Specter's Life Drain), logged as [`EventKind::HitPointMaximumDecreased`] with
/// the `roll` it came from, if a die set it. Current Hit Points above the new
/// maximum are lost. "A creature dies if its Hit Point maximum reaches 0" (SRD
/// 5.2.1, Damage and Healing): one whose maximum is now 0 dies, `actor` its killer.
pub fn reduce_hit_point_maximum(
    engine_state: &mut EngineState,
    target: Entity,
    amount: u32,
    actor: Option<Entity>,
    roll: Option<DiceSetResult>,
) {
    if amount == 0 {
        return;
    }
    let Ok(max) = engine_state
        .world
        .query_one_mut::<&mut HitPoints>(target)
        .map(|hit_points| {
            hit_points.reduce_max(amount);
            hit_points.max()
        })
    else {
        return;
    };
    engine_state.process_event(Event::new(EventKind::HitPointMaximumDecreased {
        entity: EntityIdentifier::from_world(&engine_state.world, target),
        amount,
        max,
        actor: actor.map(|actor| EntityIdentifier::from_world(&engine_state.world, actor)),
        roll,
    }));
    if max == 0
        && engine_state
            .world
            .get::<&LifeState>(target)
            .is_ok_and(|life_state| *life_state != LifeState::Dead)
    {
        die(engine_state, target, actor);
    }
}

/// The creature loses `amount` Hit Points: not damage, so no resistance, immunity,
/// Temporary Hit Points or concentration save meets it. Logged as
/// [`EventKind::HitPointsLost`]. Reduced to 0 from above it, the creature falls as
/// damage would leave it (its [`DeathPolicy`]), its Concentration broken; at 0
/// already it loses nothing more. A dead creature is left unchanged.
pub fn lose_hit_points(engine_state: &mut EngineState, target: Entity, amount: u32) {
    lose(engine_state, target, amount, None);
}

/// [`lose_hit_points`], with the roll the loss came from, if a die set it.
fn lose(engine_state: &mut EngineState, target: Entity, amount: u32, roll: Option<DiceSetResult>) {
    if amount == 0
        || engine_state
            .world
            .get::<&LifeState>(target)
            .is_ok_and(|life_state| *life_state == LifeState::Dead)
    {
        return;
    }
    let was_bloodied = is_bloodied(&engine_state.world, target);
    let Ok((before, current)) = engine_state
        .world
        .query_one_mut::<&mut HitPoints>(target)
        .map(|hit_points| {
            let before = hit_points.current();
            hit_points.lose(amount);
            (before, hit_points.current())
        })
    else {
        return;
    };
    engine_state.process_event(Event::new(EventKind::HitPointsLost {
        entity: EntityIdentifier::from_world(&engine_state.world, target),
        amount: before - current,
        current,
        roll,
    }));
    systems::split::on_loss(engine_state, target, was_bloodied);
    if before > 0 && current == 0 {
        if systems::compelled::rise(engine_state, target) {
            return;
        }
        systems::compelled::release(engine_state, target, CompulsionEnd::ZeroHitPoints);
        let new_state = engine_state
            .world
            .get::<&DeathPolicy>(target)
            .map(|policy| policy.state_when_killed())
            .unwrap_or_else(|_| LifeState::unconscious());
        if new_state == LifeState::Dead {
            die(engine_state, target, None);
            return;
        }
        if let Ok(mut life_state) = engine_state.world.get::<&mut LifeState>(target) {
            *life_state = new_state;
        }
        // Down at 0, it is Incapacitated: "Your Concentration ends if you have the
        // Incapacitated condition", as it does when damage drops it (no save, as
        // a loss calls for none)
        systems::spells::break_concentration(engine_state, target);
        engine_state.process_event(Event::new(EventKind::LifeStateChanged {
            entity: EntityIdentifier::from_world(&engine_state.world, target),
            new_state,
            actor: None,
        }));
    }
}

/// Raises the creature's Hit Points by `amount`, up to its maximum, unless it is dead.
fn regain(world: &mut World, target: Entity, amount: u32) -> Option<LifeState> {
    if world
        .get::<&LifeState>(target)
        .is_ok_and(|life_state| *life_state == LifeState::Dead)
    {
        return None;
    }
    if let Ok(mut hit_points) = world.get::<&mut HitPoints>(target) {
        let hit_points_before = hit_points.current();
        hit_points.heal(amount);
        if let Ok(mut life_state) = world.get::<&mut LifeState>(target)
            && hit_points.current() > 0
            && hit_points_before == 0
        {
            *life_state = LifeState::Normal;
            return Some(LifeState::Normal);
        }
    }
    None
}

/// A creature at 0 HP that is making Death Saving Throws stops making them. Its
/// saves start over if it takes damage and falls Unconscious again.
pub fn stabilize(world: &mut World, target: Entity) -> Option<LifeState> {
    if let Ok(mut life_state) = world.get::<&mut LifeState>(target)
        && matches!(*life_state, LifeState::Unconscious(_))
    {
        *life_state = LifeState::Stable;
        return Some(LifeState::Stable);
    }
    None
}

/// Restores a saved Hit Point total on a creature rebuilt from a save, such as a townsperson
/// the party left hurt and meets again later. The current HP is set to `current`, clamped to
/// at least 1 and at most the maximum, and the creature is conscious. This is not healing or
/// damage: no effect is triggered, and Temporary Hit Points are left as they are. It is for a
/// creature that was alive when it was saved: a saved total of 0 comes back as 1 HP, so a
/// caller keeps the dead out of a save instead of restoring them. A creature with no Hit
/// Points is left unchanged.
pub fn restore(world: &mut World, target: Entity, current: u32) {
    let Ok(mut hit_points) = world.get::<&mut HitPoints>(target) else {
        return;
    };
    hit_points.restore(current);
    drop(hit_points);
    if let Ok(mut life_state) = world.get::<&mut LifeState>(target) {
        *life_state = LifeState::Normal;
    }
}

/// Brings the creature to its Hit Point maximum, as it is when it enters the world. A swarm
/// too: it is filled, not healed, so a Long Rest asks [`systems::swarm::is_swarm`] first.
pub fn heal_full(world: &mut World, target: Entity) -> Option<LifeState> {
    // TODO: Bit of a convoluted way to get avoid repeating the life state logic
    let hit_point_max = if let Ok(hit_points) = world.get::<&HitPoints>(target) {
        Some(hit_points.max())
    } else {
        None
    };
    if let Some(max) = hit_point_max {
        return regain(world, target, max);
    }
    None
}

/// Kills the creature outright, whatever its Hit Points (Exhaustion level 6, or a
/// rule that says "the target dies"): it drops to 0 Hit Points and is Dead, and
/// what follows any death follows. `killer` caused it, if anyone did.
pub fn die(engine_state: &mut EngineState, entity: Entity, killer: Option<Entity>) {
    let max = engine_state
        .world
        .get::<&HitPoints>(entity)
        .map(|hp| hp.max())
        .unwrap_or(0);
    let _ = engine_state
        .world
        .insert(entity, (HitPoints::with_current(0, max), LifeState::Dead));
    finalize_death(engine_state, entity, killer);
    systems::spells::break_concentration(engine_state, entity);
    let event = Event::new(EventKind::LifeStateChanged {
        entity: EntityIdentifier::from_world(&engine_state.world, entity),
        new_state: LifeState::Dead,
        actor: killer.map(|killer| EntityIdentifier::from_world(&engine_state.world, killer)),
    });
    engine_state.process_event(event);
}

/// What follows any death, whatever caused it: the dying creature's death hooks run, its
/// effects that are not permanent end (with any concentration on them), and no pending
/// event waits for it any more. Its life state is the caller's to set.
pub(crate) fn finalize_death(
    engine_state: &mut EngineState,
    target: Entity,
    killer: Option<Entity>,
) {
    // Trigger death hooks and remove effects that are not permanent
    let death_hooks: Vec<_> = systems::effects::effects(&engine_state.world, target)
        .collect_hooks_with_applier(&engine_state.world, |effect| effect.on_death.as_ref());
    for (hook, applier) in death_hooks {
        hook(engine_state, target, killer, applier);
    }
    // A Warlock's pact weapon bond ends when she dies
    systems::invocations::end_bond(engine_state, target);
    // and a Cleric's Turn Undead on every creature she turned
    systems::turn_undead::on_death(engine_state, target);
    // Nothing compels a dead creature
    systems::compelled::release(engine_state, target, CompulsionEnd::ZeroHitPoints);

    let temporary_effects = systems::effects::remove_temporary_effects(engine_state, target);
    // A creature that dies is attuned to nothing (SRD 5.2.1, Magic Items)
    systems::attunement::on_death(engine_state, target);

    let appliers: Vec<_> = temporary_effects
        .iter()
        .map(|effect| effect.applier(&engine_state.world))
        .collect();
    systems::spells::release_concentration_on(&mut engine_state.world, target, appliers);

    // Unblock pending events waiting for the entity to act (if any)
    // TODO: I can't think of a scenario where this would happen, but I've got
    // a feeling that this might be necessary in some edge cases.
    for pending_event in engine_state
        .scope_for_entity_mut(target)
        .pending_events_mut()
    {
        pending_event.blocked_by.remove(&target);
    }
}

/// The effects that the damage `attacker` has just dealt the creature ends or gives another
/// save against. `rose` if that damage has just stood it up compelled
fn end_what_damage_ends(
    engine_state: &mut EngineState,
    target: Entity,
    attacker: Option<Entity>,
    rose: bool,
) {
    // A magical sleep (Sleep)
    systems::sleep::wake(engine_state, target);
    // and a Cleric's Turn Undead
    systems::turn_undead::on_damage(engine_state, target);
    // The charmer's side has hurt the one it charmed
    systems::charmed::on_damage(engine_state, target, attacker);
    // Hideous Laughter: a save with Advantage
    systems::enchantments::on_damage(engine_state, target);
    // A blow shakes what compels it, unless it is the one that raised it so
    if !rose {
        systems::compelled::on_damage(engine_state, target);
    }
}

/// What the creature's own body does about the damage it was dealt
fn answer_damage(engine_state: &mut EngineState, target: Entity, damage: &DamageMitigationResult) {
    crate::components::effects::damage_lays::on_damage(engine_state, target, damage);
    systems::split::on_damage(engine_state, target, damage);
}

/// What damage did to a creature's Hit Points
struct HitPointLoss {
    damage_taken: u32,
    killed_by_damage: bool,
    new_life_state: Option<LifeState>,
    removed_temp_hp_source: Option<ModifierSource>,
}

/// Takes the damage from the creature's Hit Points; at 0 it fails Death Saving Throws instead.
/// `None` for a creature with no Hit Points to lose
fn apply_damage(
    world: &mut World,
    target: Entity,
    mitigation_result: &DamageMitigationResult,
    crit: bool,
) -> Option<HitPointLoss> {
    let (hit_points, life_state) = world
        .query_one_mut::<(&mut HitPoints, &mut LifeState)>(target)
        .ok()?;
    // Track any changes to the life state of the target
    let mut new_life_state = None;
    // Check if the target is already at 0 HP. Damage that mitigation brings
    // down to zero is no damage, so it costs no Death Saving Throw
    let hp_before_damage = hit_points.current();
    if hit_points.current() == 0 && mitigation_result.total > 0 {
        match life_state {
            LifeState::Stable => {
                // "If the creature takes damage, it stops being Stable and starts making
                // Death Saving Throws again", and damage at 0 HP is a failure (two on a
                // Critical Hit)
                let failures = if crit { 2 } else { 1 };
                let mut death_saving_throws = DeathSavingThrows::new();
                death_saving_throws.record_failure(failures);
                new_life_state = Some(LifeState::Unconscious(death_saving_throws));
            }

            LifeState::Unconscious(death_saving_throws) => {
                if crit {
                    death_saving_throws.record_failure(2);
                } else {
                    death_saving_throws.record_failure(1);
                }

                let next_state = death_saving_throws.next_state();
                if !matches!(next_state, LifeState::Unconscious(_)) {
                    // If the next state is not still unconscious, we need to update it
                    new_life_state = Some(next_state);
                }
            }

            _ => {
                // Other valid states where HP would be zero are some form of
                // dead, so no-op
                // TODO: Validate that this is the case?
            }
        }
    }

    let damage_taken = mitigation_result.total.max(0) as u32;

    let removed_temp_hp_source = hit_points.damage(damage_taken);
    debug!(
        "Entity {:?} took {} damage (HP: {} -> {})",
        target,
        damage_taken,
        hp_before_damage,
        hit_points.current()
    );

    Some(HitPointLoss {
        damage_taken,
        killed_by_damage: hp_before_damage > 0 && hit_points.current() == 0,
        new_life_state,
        removed_temp_hp_source,
    })
}

fn run_pre_death_hooks(engine_state: &mut EngineState, target: Entity, killer: Option<Entity>) {
    let pre_death_hooks: Vec<_> = systems::effects::effects(&engine_state.world, target)
        .collect_hooks_with_applier(&engine_state.world, |effect| effect.pre_death.as_ref());
    for (hook, applier) in pre_death_hooks {
        hook(engine_state, target, killer, applier);
    }
}

/// The Concentration a damaged creature must save to keep, and a dead one loses
fn keep_concentration(
    engine_state: &mut EngineState,
    target: Entity,
    damage_taken: u32,
    died: bool,
) {
    let is_concentrating = {
        let spellbook = systems::helpers::get_component::<Spellbook>(&engine_state.world, target);
        spellbook.concentration_tracker().is_concentrating()
    };

    if !is_concentrating {
        return;
    }

    debug!(
        "Entity {:?} is concentrating; checking for concentration break due to damage",
        target
    );

    if died {
        debug!("Entity {:?} is dead; breaking concentration", target);
        systems::spells::break_concentration(engine_state, target);
    } else {
        let saving_throw_event = systems::d20::check(
            engine_state,
            target,
            &D20CheckDC::SavingThrow {
                saving_throw: SavingThrowKind::Concentration,
                dc: ModifierMap::from(
                    ModifierSource::Base,
                    max(
                        CONCENTRATION_SAVING_THROW_DC_DEFAULT,
                        damage_taken as i32 / 2,
                    ),
                )
                .evaluate(),
            },
        );
        let callback = EventCallback::new({
            move |engine_state, event, _| {
                if let EventKind::D20CheckResolved { result, dc, .. } = &event.kind
                    && !result.is_success(dc)
                {
                    systems::spells::break_concentration(engine_state, target);
                }
                CallbackResult::None
            }
        });
        engine_state.process_event_with_response_callback(saving_throw_event, callback);
    }
}

pub fn damage(
    engine_state: &mut EngineState,
    target: Entity,
    damage_roll_result: &mut DamageRollResult,
    action: Option<&ActionData>,
    resolution: Option<&ActionConditionResolution>,
) -> (Option<DamageMitigationResult>, Option<LifeState>) {
    let striker = systems::knock_out::striker(&engine_state.world, action, resolution);
    damage_of_blow(
        engine_state,
        target,
        damage_roll_result,
        action,
        resolution,
        striker,
    )
}

/// [`damage`], where `striker` is the creature whose melee attack deals it, if one does:
/// it may leave the target alive ([`systems::knock_out`])
pub(crate) fn damage_of_blow(
    engine_state: &mut EngineState,
    target: Entity,
    damage_roll_result: &mut DamageRollResult,
    action: Option<&ActionData>,
    resolution: Option<&ActionConditionResolution>,
    striker: Option<Entity>,
) -> (Option<DamageMitigationResult>, Option<LifeState>) {
    // What Rampage asks of the damage it follows: "a creature that is already
    // Bloodied"
    record_before_damage(&mut engine_state.world, target);

    let resistances =
        if let Ok(resistances) = engine_state.world.get::<&mut DamageResistances>(target) {
            resistances.deref().clone()
        } else {
            DamageResistances::new()
        };

    systems::effects::effects(&engine_state.world, target).pre_damage_mitigation(
        engine_state,
        target,
        damage_roll_result,
        action,
        resolution,
    );

    let mut mitigation_result = resistances.apply(damage_roll_result);

    systems::effects::effects(&engine_state.world, target).post_damage_mitigation(
        engine_state,
        target,
        &mut mitigation_result,
        action,
        resolution,
    );

    // A holder that shares its damage takes half, the held creature the same
    let mut shared = crate::components::effects::swallow::share_damage(
        engine_state,
        target,
        &mut mitigation_result,
    );
    // The caster of a Warding Bond takes the same damage as the creature it wards
    shared.extend(systems::warding_bond::share_damage(
        &engine_state.world,
        target,
        &mitigation_result,
    ));

    let Some(HitPointLoss {
        damage_taken,
        killed_by_damage,
        mut new_life_state,
        removed_temp_hp_source,
    }) = apply_damage(
        &mut engine_state.world,
        target,
        &mitigation_result,
        damage_roll_result.crit,
    )
    else {
        return (None, None);
    };

    let killer = action.map(|action| action.actor.id());

    // Knocked out instead, by a striker who means to spare it: nothing that follows
    // from falling to 0 Hit Points happens
    if killed_by_damage && let Some(striker) = striker {
        systems::knock_out::on_reduced_to_zero(engine_state, target, striker);
    }
    let killed_by_damage = killed_by_damage && !is_alive(&engine_state.world, target);

    if killed_by_damage {
        // Undead Fortitude: a save that leaves the creature at 1 Hit Point
        crate::components::health::undead_fortitude::on_reduced_to_zero(
            engine_state,
            target,
            damage_taken,
            &mitigation_result,
            damage_roll_result.crit,
        );

        run_pre_death_hooks(engine_state, target, killer);
    }

    // The lycanthropes' curse stands up what is still at 0 Hit Points after that
    let rose = killed_by_damage && systems::compelled::rise(engine_state, target);

    // Dark One's Blessing: a creature that stays at 0 Hit Points blesses the Fiend's Warlocks
    if killed_by_damage
        && systems::helpers::get_component::<HitPoints>(&engine_state.world, target).current() == 0
    {
        systems::fiend::on_reduced_to_zero(engine_state, target, killer);
    }

    // Check if they actually died after applying pre-death hooks
    let died = killed_by_damage && !is_alive(&engine_state.world, target);

    if died {
        if let Ok(death_policy) = engine_state.world.get::<&DeathPolicy>(target) {
            new_life_state = Some(death_policy.state_when_killed());
        }

        finalize_death(engine_state, target, killer);
    }

    if let Some(new_life_state) = new_life_state
        && let Ok(mut life_state) = engine_state.world.get::<&mut LifeState>(target)
    {
        *life_state = new_life_state;
    }

    // Before anything else reads the Unconscious condition a creature at 0 Hit Points has
    if damage_taken > 0 {
        end_what_damage_ends(engine_state, target, killer, rose);
    }
    systems::unconscious::sync_one(engine_state, target);

    if let Some(ModifierSource::Effect(effect_id)) = &removed_temp_hp_source {
        debug!("Entity {target:?} lost temporary hit points from effect {effect_id:?}");
        // TODO: Source should be EffectInstanceId?
        // An effect that is a part of another lasts as long as the whole does: a
        // Beast's form outlives the Temporary Hit Points it came with
        systems::effects::remove_effects_by_filter(engine_state, target, |instance| {
            instance.effect_id == *effect_id && instance.parent.is_none()
        });
    }

    answer_damage(engine_state, target, &mitigation_result);

    // "Whenever you take damage": a blow that dealt none asks for no save
    if damage_taken > 0 || died {
        keep_concentration(engine_state, target, damage_taken, died);
    }

    // A grappler at 0 Hit Points lets go
    systems::grapple::end_broken_grapples(engine_state);
    // A dead source of fear frightens no more
    systems::frightened::end_orphaned(engine_state);
    // Nor does a dead charmer charm
    systems::charmed::end_orphaned(engine_state);
    // Nor does the dead possess
    systems::compelled::end_orphaned(engine_state);
    // A dead swallower holds no one
    crate::components::effects::swallow::settle(engine_state);
    crate::components::effects::swallow::deal_shared_damage(engine_state, shared);

    (Some(mitigation_result), new_life_state)
}

pub fn is_alive(world: &World, entity: Entity) -> bool {
    if let Ok(hit_points) = world.get::<&HitPoints>(entity) {
        hit_points.current() > 0
    } else {
        false
    }
}

/// The Hit Point maximum, bonuses and decreases included; 0 for an entity with no Hit Points
pub fn max_hit_points(world: &World, entity: Entity) -> u32 {
    world
        .get::<&HitPoints>(entity)
        .map_or(0, |hit_points| hit_points.max())
}

/// Raises the current Hit Points by what the maximum gained since it was `max_before`, as
/// gaining a level does. SRD 5.2.1 names the maximum alone ("add the total to your Hit Point
/// maximum"); left there, a character at full Hit Points gains a level and stands hurt by what
/// the level gave. A creature at 0 Hit Points stays down, and a maximum that fell gives nothing.
pub fn gain_with_max(world: &mut World, entity: Entity, max_before: u32) {
    if let Ok(mut hit_points) = world.get::<&mut HitPoints>(entity) {
        let gained = hit_points.max().saturating_sub(max_before);
        if gained > 0 && hit_points.current() > 0 {
            hit_points.heal(gained);
        }
    }
}

pub fn update_hit_points(world: &mut World, entity: Entity) {
    if let Ok(mut hit_points) = world.get::<&mut HitPoints>(entity)
        && let Ok(class_levels) = world.get::<&CharacterLevels>(entity)
    {
        let mut new_hp = 0;

        let total_level = class_levels.total_level();

        if total_level == 0 {
            // TODO: Not sure if this ever happens
            return;
        }

        // Calculate the hit points based on the class levels and the
        // Constitution modifier. Hit points are calculated on a per-level
        // basis. Hit points are calculated as follows:
        // - For level 1, the hit points are the hit die of the first class
        //   + Constitution modifier
        // - For subsequent levels, the hit points are increased by a fixed
        //   amount based on the class + Constitution modifier.

        let constitution_modifier =
            systems::helpers::get_component::<AbilityScoreMap>(world, entity)
                .get(&Ability::Constitution)
                .ability_modifier()
                .total();

        for (class_id, class_level) in class_levels.all_classes() {
            if let Some(class) = ClassesRegistry::get(class_id) {
                for level in 1..=class_level.level() {
                    let hp_increase =
                        if class_id == class_levels.first_class().unwrap() && level == 1 {
                            class.hit_die as u32
                        } else {
                            class.hp_per_level as u32
                        };

                    new_hp += (hp_increase + (constitution_modifier as u32)).max(1);
                }
            }
        }

        new_hp += hit_points.per_level_bonus() * total_level as u32;

        hit_points.update_max(new_hp);
    }

    update_hit_point_dice(world, entity);
}

/// One Hit Point Die per class level, of that class's Hit Die
fn update_hit_point_dice(world: &mut World, entity: Entity) {
    let Ok(class_levels) = world.get::<&CharacterLevels>(entity) else {
        return;
    };
    let mut dice_per_size: Vec<(DieSize, u8)> = Vec::new();
    for (class_id, class_level) in class_levels.all_classes() {
        if let Some(class) = ClassesRegistry::get(class_id) {
            match dice_per_size
                .iter_mut()
                .find(|(die, _)| *die == class.hit_die)
            {
                Some((_, count)) => *count += class_level.level(),
                None => dice_per_size.push((class.hit_die, class_level.level())),
            }
        }
    }
    drop(class_levels);

    if let Ok(mut hit_point_dice) = world.get::<&mut HitPointDice>(entity) {
        for (die, count) in dice_per_size {
            hit_point_dice.set_max(die, count);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpendHitPointDieError {
    /// Hit Point Dice can only be spent during a Short Rest
    NotShortResting,
    /// Rolling Initiative interrupts a Short Rest, so no dice during combat
    InCombat,
    HitPointDice(HitPointDiceError),
}

/// Spends one Hit Point Die during a Short Rest: roll it, add the Constitution
/// modifier and regain that many Hit Points (minimum 1). Returns the roll.
pub fn spend_hit_point_die(
    engine_state: &mut EngineState,
    entity: Entity,
    die: DieSize,
) -> Result<ModifierResult, SpendHitPointDieError> {
    if *systems::helpers::get_component::<Option<RestKind>>(&engine_state.world, entity)
        != Some(RestKind::Short)
    {
        return Err(SpendHitPointDieError::NotShortResting);
    }
    if systems::combat::is_in_combat(engine_state, entity) {
        return Err(SpendHitPointDieError::InCombat);
    }

    // Monsters can rest too, but they have no Hit Point Dice
    engine_state
        .world
        .get::<&mut HitPointDice>(entity)
        .map_err(|_| SpendHitPointDieError::HitPointDice(HitPointDiceError::NoSuchDie(die)))?
        .spend(die)
        .map_err(SpendHitPointDieError::HitPointDice)?;

    let constitution_modifier =
        systems::helpers::get_component::<AbilityScoreMap>(&engine_state.world, entity)
            .get(&Ability::Constitution)
            .ability_modifier()
            .total();

    let mut healing = ModifierMap::default();
    healing.add_modifier(
        ModifierSource::Custom("Hit Point Die".to_string()),
        DiceSet {
            num_dice: 1,
            die_size: die,
        },
    );
    healing.add_modifier(
        ModifierSource::Ability(Ability::Constitution),
        constitution_modifier,
    );
    let mut result = healing.evaluate();
    let doubling = engine_state
        .world
        .get::<&HitPointDice>(entity)
        .ok()
        .and_then(|dice| dice.doubling().cloned());
    if let Some(source) = doubling {
        // "double the number of Hit Points it restores": the die and the
        // Constitution modifier, at least 1, twice over
        let restored = result.total().max(1);
        result.add_modifier_result(
            source,
            ModifierKindResult::Flat(2 * restored - result.total()),
        );
    }

    debug!(
        "Entity {:?} spent a {:?} Hit Point Die and regains {} HP",
        entity,
        die,
        result.total().max(1)
    );
    heal(
        &mut engine_state.world,
        entity,
        result.total().max(1) as u32,
    );
    systems::injury::settle(engine_state);

    Ok(result)
}
