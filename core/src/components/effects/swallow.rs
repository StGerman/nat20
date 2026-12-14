//! A creature held inside another (the Giant Toad's Swallow) and the bars and
//! shared damage a hold puts on its holder (the Animated Rug of Smothering's
//! Smother). All three live on the effect laid on the held creature, whose
//! applier is the holder.
//!
//! - [`SwallowDefinition`]: the Giant Toad's Swallow (SRD 5.2.1, CC-BY-4.0): "While
//!   swallowed, the target isn't Grappled [...] and it has Total Cover against
//!   attacks and other effects outside the toad. In addition, the target takes 10
//!   (3d6) Acid damage at the end of each of the toad's turns. [...] If the toad
//!   dies, a swallowed creature is no longer Restrained and can escape from the
//!   corpse using 5 feet of movement, exiting with the Prone condition." Core has
//!   no cover, so Total Cover is the narrowest honest form: no creature but the
//!   swallower can target the swallowed one, nor can it be picked out of an area.
//!   The swallowed creature stays where it was swallowed (core does not move a
//!   held creature with its holder), and on the swallower's death it leaves at
//!   once, its 5 feet of movement not spent.
//! - [`BarsApplierDefinition`]: "it can't use Bite while it has a swallowed
//!   target"; "While grappling the target, the rug can't take this action".
//! - `shares_applier_damage`: "the rug halves the damage it takes (round down),
//!   and the target takes the same amount of damage".

use hecs::{Entity, World};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::action::ActionContext,
        damage::{DamageMitigationResult, DamageRoll, DamageType},
        effects::{effect::EffectInstanceId, effect_manager::EffectManager},
        health::life_state::LifeState,
        id::{ActionId, EffectId, ItemId},
        modifier::{ModifierKind, ModifierMap, ModifierSource},
    },
    engine::engine_state::EngineState,
    registry::serialize::effect::TurnStartDamage,
    systems,
};

/// What being swallowed does, besides the effect's children (the Giant Toad's
/// Blinded and Restrained).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SwallowDefinition {
    /// Damage the swallowed creature takes at the end of each of the swallower's
    /// turns ("10 (3d6) Acid damage at the end of each of the toad's turns")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage_at_swallower_turn_end: Option<TurnStartDamage>,
    /// The effect the creature leaves the dead swallower's corpse with, the
    /// swallow ending ("exiting with the Prone condition")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exits_dead_swallower_with: Option<EffectId>,
}

/// What the effect's applier can't use while the effect lasts.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct BarsApplierDefinition {
    /// Weapons the applier can't attack with (the Giant Toad's Bite)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weapons: Vec<ItemId>,
    /// Actions the applier can't take (the toad's Swallow, the rug's Smother)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<ActionId>,
}

/// Why `actor` can't target `target`: `target` is swallowed by another creature
/// and has Total Cover against everything outside it.
pub fn refused_target(engine_state: &EngineState, actor: Entity, target: Entity) -> Option<String> {
    if actor == target {
        return None;
    }
    let swallower = swallower(&engine_state.world, target)?;
    (swallower != actor).then(|| "the target is swallowed, with Total Cover".to_string())
}

/// Whether `entity` is swallowed by a creature other than `actor`: an area
/// effect from outside does not reach it.
pub fn covered_from(world: &World, actor: Entity, entity: Entity) -> bool {
    actor != entity && swallower(world, entity).is_some_and(|swallower| swallower != actor)
}

fn swallower(world: &World, entity: Entity) -> Option<Entity> {
    let manager = world.get::<&EffectManager>(entity).ok()?;
    manager
        .values()
        .find(|instance| instance.effect().swallow.is_some())
        .and_then(|instance| instance.applier(world))
}

/// Why `actor` can't take this action: an effect it laid bars the action or the
/// weapon in the action's slot while it lasts.
pub fn barred(
    engine_state: &EngineState,
    actor: Entity,
    action_id: &ActionId,
    context: &ActionContext,
) -> Option<String> {
    let world = &engine_state.world;
    let weapon = context
        .attack
        .as_ref()
        .and_then(|attack| attack.slot)
        .and_then(|slot| {
            systems::loadout::loadout(world, actor)
                .item_in_slot(&slot)
                .cloned()
        });
    for (_, manager) in world.query::<(Entity, &EffectManager)>().iter() {
        for instance in manager.values() {
            let Some(bars) = &instance.effect().bars_applier else {
                continue;
            };
            if instance.applier(world) != Some(actor) {
                continue;
            }
            if bars.actions.contains(action_id)
                || weapon.as_ref().is_some_and(|w| bars.weapons.contains(w))
            {
                return Some(format!("{} bars it", instance.effect_id));
            }
        }
    }
    None
}

/// The end of `entity`'s turn: each creature it has swallowed takes the swallow's
/// damage.
pub fn on_turn_end(engine_state: &mut EngineState, entity: Entity) {
    let hits: Vec<(Entity, TurnStartDamage, EffectId)> = {
        let world = &engine_state.world;
        let mut hits = Vec::new();
        for (held, manager) in world.query::<(Entity, &EffectManager)>().iter() {
            for instance in manager.values() {
                if let Some(swallow) = &instance.effect().swallow
                    && let Some(damage) = swallow.damage_at_swallower_turn_end
                    && instance.applier(world) == Some(entity)
                {
                    hits.push((held, damage, instance.effect_id.clone()));
                }
            }
        }
        hits
    };
    for (held, damage, effect_id) in hits {
        systems::health::take_rolled_damage(
            engine_state,
            held,
            &damage.dice,
            damage.bonus,
            damage.damage_type,
            &ModifierSource::Effect(effect_id),
        );
    }
}

/// Settles every swallow: the swallowed creature isn't Grappled by its swallower,
/// and a swallow whose swallower is dead or gone ends, laying the effect the
/// creature exits with.
pub fn settle(engine_state: &mut EngineState) {
    let grappled = systems::grapple::grappled();
    let mut released: Vec<(Entity, EffectInstanceId)> = Vec::new();
    let mut exits: Vec<(Entity, EffectInstanceId, Option<EffectId>)> = Vec::new();
    {
        let world = &engine_state.world;
        for (held, manager) in world.query::<(Entity, &EffectManager)>().iter() {
            for (id, instance) in manager.iter() {
                let Some(swallow) = &instance.effect().swallow else {
                    continue;
                };
                let swallower = instance.applier(world);
                let alive = swallower.is_some_and(|swallower| {
                    world
                        .get::<&LifeState>(swallower)
                        .is_ok_and(|state| *state != LifeState::Dead)
                });
                if !alive {
                    exits.push((held, *id, swallow.exits_dead_swallower_with.clone()));
                    continue;
                }
                for (grapple_id, grapple) in manager.iter() {
                    if grapple.effect_id == grappled && grapple.applier(world) == swallower {
                        released.push((held, *grapple_id));
                    }
                }
            }
        }
    }
    for (held, id) in released {
        systems::effects::remove_effect(engine_state, held, &id);
    }
    for (held, id, exit) in exits {
        let source = systems::effects::effects(&engine_state.world, held)
            .get(&id)
            .map(|instance| ModifierSource::Effect(instance.effect_id.clone()));
        systems::effects::remove_effect(engine_state, held, &id);
        if let (Some(exit), Some(source)) = (exit, source) {
            systems::effects::add_permanent_effect(engine_state, held, exit, &source, None);
        }
    }
}

/// Halves the damage `target` takes (round down) while it holds a creature by an
/// effect that shares its damage; returns each such creature with the amount it
/// takes in turn and its damage type (the largest share's).
pub fn share_damage(
    engine_state: &EngineState,
    target: Entity,
    mitigation: &mut DamageMitigationResult,
) -> Vec<(Entity, i32, DamageType, EffectId)> {
    let world = &engine_state.world;
    let mut shares = Vec::new();
    for (held, manager) in world.query::<(Entity, &EffectManager)>().iter() {
        for instance in manager.values() {
            if instance.effect().shares_applier_damage && instance.applier(world) == Some(target) {
                shares.push((held, instance.effect_id.clone()));
            }
        }
    }
    if shares.is_empty() || mitigation.total <= 0 {
        return Vec::new();
    }
    let half = mitigation.total / 2;
    let damage_type = mitigation
        .components
        .iter()
        .max_by_key(|component| component.after_mods)
        .map(|component| component.damage_type);
    // Take the halving off the components, the largest first, so they add up
    let mut cut = mitigation.total - half;
    let mut order: Vec<usize> = (0..mitigation.components.len()).collect();
    order.sort_by_key(|i| -mitigation.components[*i].after_mods);
    for i in order {
        let component = &mut mitigation.components[i];
        let take = cut.min(component.after_mods.max(0));
        component.after_mods -= take;
        cut -= take;
    }
    mitigation.total = half;
    let Some(damage_type) = damage_type else {
        return Vec::new();
    };
    shares
        .into_iter()
        .map(|(held, effect_id)| (held, half, damage_type, effect_id))
        .collect()
}

/// Deals each shared amount as damage to its held creature.
pub fn deal_shared_damage(
    engine_state: &mut EngineState,
    shares: Vec<(Entity, i32, DamageType, EffectId)>,
) {
    for (held, amount, damage_type, effect_id) in shares {
        if amount <= 0 {
            continue;
        }
        let mut roll = DamageRoll::new(
            ModifierMap::from(
                ModifierSource::Effect(effect_id),
                ModifierKind::Flat(amount),
            ),
            damage_type,
        )
        .roll(false);
        let (damage_taken, new_life_state) =
            systems::health::damage(engine_state, held, &mut roll, None, None);
        systems::health::announce_damage(engine_state, held, roll, damage_taken, new_life_state);
    }
}
