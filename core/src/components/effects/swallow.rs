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
//!   It goes where the swallower goes ([`crate::systems::engulf`]), and on the
//!   swallower's death it leaves at once, its 5 feet of movement not spent. The
//!   Gelatinous Cube's Engulf is a swallow too.
//! - [`BarsDefinition`]: "it can't use Bite while it has a swallowed target";
//!   "While grappling the target, the rug can't take this action". The same bars
//!   on an effect's own creature are a form it shape-shifted into: "Bite (Wolf or
//!   Hybrid Form Only)" is barred in the humanoid form (the Werewolf).
//! - `shares_applier_damage`: "the rug halves the damage it takes (round down),
//!   and the target takes the same amount of damage".

use hecs::{Entity, World};
use parry3d::na::Point3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::action::ActionContext,
        damage::{DamageComponent, DamageMitigationResult, DamageRoll, DamageType},
        effects::{effect::EffectInstanceId, effect_manager::EffectManager},
        health::life_state::LifeState,
        id::{ActionId, EffectId, ItemId},
        modifier::{ModifierKind, ModifierMap, ModifierSource},
        spells::spell::SpellFlag,
    },
    engine::engine_state::EngineState,
    registry::{registry::SpellsRegistry, serialize::effect::TurnStartDamage},
    systems::{self, metamagic::Metamagic},
};

/// What being swallowed does, besides the effect's children (the Giant Toad's
/// Blinded and Restrained).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SwallowDefinition {
    /// Damage the swallowed creature takes at the end of each of the swallower's
    /// turns ("10 (3d6) Acid damage at the end of each of the toad's turns")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage_at_swallower_turn_end: Option<TurnStartDamage>,
    /// Damage the swallowed creature takes at the start of each of the swallower's
    /// turns (the Gelatinous Cube's Engulf: "takes 10 (3d6) Acid damage at the start
    /// of each of the cube's turns")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage_at_swallower_turn_start: Option<TurnStartDamage>,
    /// The action that reaches the creature from outside (the cube's Ooze Cube: "As an
    /// action, a creature within 5 feet of the cube can pull a creature ... out of the
    /// cube")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pulled_out_by: Option<ActionId>,
    /// The effect the creature leaves the dead swallower's corpse with, the
    /// swallow ending ("exiting with the Prone condition")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exits_dead_swallower_with: Option<EffectId>,
    /// When true the damage comes once, at the end of the swallower's next turn,
    /// not at the end of the turn it swallowed in (the Giant Frog: "At the end
    /// of the frog's next turn, the swallowed target takes 5 (2d4) Acid
    /// damage")
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub damage_once: bool,
    /// The effect the creature leaves with when the damage doesn't kill it, the
    /// swallow ending (the Giant Frog: "If that damage doesn't kill it, the frog
    /// disgorges it, causing it to exit Prone")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disgorges_with: Option<EffectId>,
}

/// What a creature can't use while an effect lasts: the effect's applier
/// (`bars_applier`) or the creature that has it (`bars`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct BarsDefinition {
    /// Weapons it can't attack with (the Giant Toad's Bite)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weapons: Vec<ItemId>,
    /// Actions it can't take (the toad's Swallow, the rug's Smother)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<ActionId>,
    /// Whether it "can't cast spells with a Verbal component" (the Gelatinous Cube's
    /// Engulf)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub verbal_spells: bool,
}

/// Why `actor` can't target `target`: `target` is swallowed by another creature
/// and has Total Cover against everything outside it, or `actor` is swallowed
/// and everything outside its swallower has Total Cover from it, the swallower's
/// body between them. From inside, the swallower itself is still a target. The one
/// action that pulls the creature out reaches it from outside.
pub fn refused_target(
    engine_state: &EngineState,
    actor: Entity,
    action_id: &ActionId,
    target: Entity,
) -> Option<String> {
    if actor == target {
        return None;
    }
    let world = &engine_state.world;
    let pulled_out = swallow(world, target)
        .is_some_and(|(_, swallow)| swallow.pulled_out_by.as_ref() == Some(action_id));
    if swallower(world, target).is_some_and(|swallower| swallower != actor) && !pulled_out {
        return Some("the target is swallowed, with Total Cover".to_string());
    }
    swallower(world, actor)
        .is_some_and(|swallower| swallower != target)
        .then(|| "the actor is swallowed: the target has Total Cover from it".to_string())
}

/// Whether `entity` is swallowed by a creature other than `actor`, or `actor` is
/// swallowed and `entity` isn't its swallower: an area effect doesn't cross the
/// swallower's body, from outside in or from inside out.
pub fn covered_from(world: &World, actor: Entity, entity: Entity) -> bool {
    actor != entity
        && (swallower(world, entity).is_some_and(|swallower| swallower != actor)
            || swallower(world, actor).is_some_and(|swallower| swallower != entity))
}

/// The creature that swallowed `entity`
pub(crate) fn swallower(world: &World, entity: Entity) -> Option<Entity> {
    swallow(world, entity).and_then(|(swallower, _)| swallower)
}

/// The swallow `entity` is in, and whose it is
fn swallow(world: &World, entity: Entity) -> Option<(Option<Entity>, SwallowDefinition)> {
    let manager = world.get::<&EffectManager>(entity).ok()?;
    manager.values().find_map(|instance| {
        let swallow = instance.effect().swallow.clone()?;
        Some((instance.applier(world), swallow))
    })
}

/// The start of `entity`'s turn: what it does to each creature inside it
pub fn on_turn_start(engine_state: &mut EngineState, entity: Entity) {
    for held in systems::engulf::held(&engine_state.world, entity) {
        let Some((id, damage)) = systems::effects::effects(&engine_state.world, held)
            .values()
            .find_map(|instance| {
                let swallow = instance.effect().swallow.as_ref()?;
                let damage = swallow.damage_at_swallower_turn_start.clone()?;
                Some((instance.effect_id.clone(), damage))
            })
        else {
            continue;
        };
        systems::health::take_rolled_damage(
            engine_state,
            held,
            &damage.dice,
            damage.bonus,
            damage.damage_type,
            &ModifierSource::Effect(id),
        );
    }
}

/// Why `actor` can't take this action: an effect it laid, or one of its own (a
/// form), bars the action or the weapon in the action's slot while it lasts.
pub fn barred(
    engine_state: &EngineState,
    actor: Entity,
    action_id: &ActionId,
    context: &ActionContext,
) -> Option<String> {
    let world = &engine_state.world;
    let weapon = context.equipped_slot().copied().and_then(|slot| {
        systems::loadout::loadout(world, actor)
            .item_in_slot(&slot)
            .cloned()
    });
    let spoken = context
        .spell
        .as_ref()
        .and_then(|spell| SpellsRegistry::get(&spell.id))
        .is_some_and(|spell| spell.has_flag(SpellFlag::Verbal))
        && !systems::metamagic::chosen(engine_state, actor).contains(&Metamagic::Subtle);
    let holds = |bars: &BarsDefinition| {
        bars.actions.contains(action_id)
            || spoken && bars.verbal_spells
            || weapon.as_ref().is_some_and(|w| bars.weapons.contains(w))
    };
    for (creature, manager) in world.query::<(Entity, &EffectManager)>().iter() {
        for instance in manager.values() {
            let effect = instance.effect();
            let own = creature == actor && effect.bars.as_ref().is_some_and(holds);
            let laid = effect.bars_applier.as_ref().is_some_and(holds)
                && instance.applier(world) == Some(actor);
            if own || laid {
                return Some(format!("{} bars it", instance.effect_id));
            }
        }
    }
    None
}

/// The end of `entity`'s turn: each creature it has swallowed takes the swallow's
/// damage. A swallow whose damage comes once waits for the end of the
/// swallower's next turn, and then disgorges a creature the damage didn't kill.
pub fn on_turn_end(engine_state: &mut EngineState, entity: Entity) {
    type Hit = (
        Entity,
        EffectInstanceId,
        TurnStartDamage,
        EffectId,
        Option<EffectId>,
    );
    let mut hits: Vec<Hit> = Vec::new();
    let mut waiting: Vec<(Entity, EffectInstanceId, SwallowDefinition, EffectId)> = Vec::new();
    {
        let world = &engine_state.world;
        for (held, manager) in world.query::<(Entity, &EffectManager)>().iter() {
            for (id, instance) in manager.iter() {
                let Some(swallow) = &instance.effect().swallow else {
                    continue;
                };
                if swallow.damage_at_swallower_turn_end.is_none()
                    || instance.applier(world) != Some(entity)
                {
                    continue;
                }
                waiting.push((held, *id, swallow.clone(), instance.effect_id.clone()));
            }
        }
    }
    for (held, id, swallow, effect_id) in waiting {
        if swallow.damage_once {
            // The turn it swallowed in ends first; the next one hurts
            let manager = systems::effects::effects_mut(&mut engine_state.world, held);
            let Some(instance) = manager.get_mut(&id) else {
                continue;
            };
            instance.swallower_turn_ends += 1;
            if instance.swallower_turn_ends != 2 {
                continue;
            }
        }
        if let Some(damage) = swallow.damage_at_swallower_turn_end {
            hits.push((held, id, damage, effect_id, swallow.disgorges_with));
        }
    }
    for (held, id, damage, effect_id, disgorges_with) in hits {
        let source = ModifierSource::Effect(effect_id);
        systems::health::take_rolled_damage(
            engine_state,
            held,
            &damage.dice,
            damage.bonus,
            damage.damage_type,
            &source,
        );
        let Some(exit) = disgorges_with else {
            continue;
        };
        let killed = engine_state
            .world
            .get::<&LifeState>(held)
            .is_ok_and(|state| *state == LifeState::Dead);
        let still_swallowed = systems::effects::effects(&engine_state.world, held)
            .get(&id)
            .is_some();
        if !killed && still_swallowed {
            systems::effects::remove_effect(engine_state, held, &id);
            systems::effects::add_permanent_effect(engine_state, held, exit, &source, None);
        }
    }
}

/// Settles every swallow: the swallowed creature isn't Grappled, by its swallower
/// or anyone else (each grapple ends with what is tied to it, and frees the hold
/// it took) and is where its swallower is, and a swallow whose swallower is dead or gone
/// ends, laying the effect the creature exits with.
pub fn settle(engine_state: &mut EngineState) {
    let grappled = systems::grapple::grappled();
    let mut released: Vec<Entity> = Vec::new();
    let mut exits: Vec<(Entity, EffectInstanceId, Option<EffectId>)> = Vec::new();
    let mut inside: Vec<(Entity, Point3<f32>)> = Vec::new();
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
                inside.extend(
                    swallower
                        .and_then(|swallower| {
                            systems::geometry::get_foot_position(world, swallower)
                        })
                        .map(|at| (held, at)),
                );
                if manager
                    .values()
                    .any(|grapple| grapple.effect_id == grappled)
                    && !released.contains(&held)
                {
                    released.push(held);
                }
            }
        }
    }
    for (held, at) in inside {
        systems::geometry::teleport_to(&mut engine_state.world, held, &at);
    }
    for held in released {
        systems::effects::end_condition(engine_state, held, &grappled);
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

/// The damage a holder shares with one creature it holds: that creature, the
/// damage of each type it takes, and the effect it comes from.
pub type SharedDamage = (Entity, Vec<(DamageType, i32)>, EffectId);

/// Halves the damage `target` takes (round down) while it holds a creature by an
/// effect that shares its damage; returns each such creature with the damage it
/// takes in turn: the same amount, of the same types as the holder keeps.
///
/// Each type keeps half its damage, rounded down, and the odd points left over
/// make up the rounded-down half of the whole, the largest type first (8
/// Slashing and 6 Fire keep 4 and 3, so a Fire-immune creature held takes the 4
/// Slashing only).
pub fn share_damage(
    engine_state: &EngineState,
    target: Entity,
    mitigation: &mut DamageMitigationResult,
) -> Vec<SharedDamage> {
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
    let before: Vec<i32> = mitigation
        .components
        .iter()
        .map(|component| component.after_mods.max(0))
        .collect();
    let mut kept = 0;
    for (component, before) in mitigation.components.iter_mut().zip(&before) {
        component.after_mods = before / 2;
        kept += component.after_mods;
    }
    // The odd points: one more to a type that had one, the largest first, until
    // the whole is half
    let mut odd: Vec<usize> = (0..before.len()).filter(|i| before[*i] % 2 == 1).collect();
    odd.sort_by_key(|i| -before[*i]);
    for i in odd {
        if kept >= half {
            break;
        }
        mitigation.components[i].after_mods += 1;
        kept += 1;
    }
    mitigation.total = half;
    let by_type = damage_by_type(mitigation);
    shares
        .into_iter()
        .map(|(held, effect_id)| (held, by_type.clone(), effect_id))
        .collect()
}

/// The damage taken of each type, those of none left out
pub fn damage_by_type(mitigation: &DamageMitigationResult) -> Vec<(DamageType, i32)> {
    let mut by_type: Vec<(DamageType, i32)> = Vec::new();
    for component in &mitigation.components {
        if component.after_mods <= 0 {
            continue;
        }
        match by_type
            .iter_mut()
            .find(|(damage_type, _)| *damage_type == component.damage_type)
        {
            Some((_, amount)) => *amount += component.after_mods,
            None => by_type.push((component.damage_type, component.after_mods)),
        }
    }
    by_type
}

/// Deals each shared share as one damage, of the types it came in, to its held
/// creature, whose own Resistances and Immunities then apply to each type.
pub fn deal_shared_damage(engine_state: &mut EngineState, shares: Vec<SharedDamage>) {
    for (held, amounts, effect_id) in shares {
        let source = ModifierSource::Effect(effect_id);
        let mut components =
            amounts
                .into_iter()
                .filter(|(_, amount)| *amount > 0)
                .map(|(damage_type, amount)| {
                    DamageComponent::new(
                        ModifierMap::from(source.clone(), ModifierKind::Flat(amount)),
                        damage_type,
                    )
                });
        let Some(first) = components.next() else {
            continue;
        };
        let mut damage = DamageRoll {
            components: vec![first],
        };
        damage.components.extend(components);
        let mut roll = damage.roll(false);
        let (damage_taken, new_life_state) =
            systems::health::damage(engine_state, held, &mut roll, None, None);
        systems::health::announce_damage(engine_state, held, roll, damage_taken, new_life_state);
    }
}
