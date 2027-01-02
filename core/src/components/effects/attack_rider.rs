//! A rider bound to one of a creature's attacks (SRD 5.2.1 monster stat blocks), e.g.
//! the Ghoul's Claw: "Hit: 4 (1d4 + 2) Slashing damage. If the target is a creature
//! that isn't an Undead or Elf, it is subjected to the following effect.
//! Constitution Saving Throw: DC 10. Failure: The target has the Paralyzed condition
//! until the end of its next turn."
//!
//! Or the Brown Bear's Claw, with no saving throw: "Hit: 5 (1d4 + 3) Slashing
//! damage. If the target is a Large or smaller creature, it has the Prone
//! condition."
//!
//! On a hit with the named weapon, a target that is not exempt and not too big
//! makes the saving throw against the DC the stat block states, if it states one;
//! on a failure, or on every hit when there is no save, the effect is applied
//! with its lifetime. A target that already has the effect is left as it is. A
//! condition immunity holds as for every other effect.
//!
//! A grappling rider also states the grapple (the Giant Crab's Claw: "If the
//! target is a Medium or smaller creature, it has the Grappled condition (escape
//! DC 11) from one of two claws"): its escape DC, and how many the claws hold. At
//! that number a hit grapples no one new.
//!
//! A charging rider fires only after a charge (the Elk's Ram: "If the target is a
//! Large or smaller creature and the elk moved 20+ feet straight toward it
//! immediately before the hit, the target takes an extra 3 (1d6) Bludgeoning
//! damage and has the Prone condition"), and may carry damage: extra dice, or
//! dice that stand in for the weapon's own (the Goat's Ram: "1 Bludgeoning
//! damage, or 2 (1d4) Bludgeoning damage if the goat moved 20+ feet straight
//! toward the target immediately before the hit").
//!
//! A rider may fire only while the attacker is in a state: the Swarm of Rats'
//! Bites deal "2 (1d4) Piercing damage if the swarm is Bloodied", dice that
//! stand in for the weapon's own while it is.
//!
//! A draining rider lowers what the target is: one of its ability scores, by a
//! roll (the Shadow's Draining Swipe: "the target's Strength score decreases by
//! 1d4. The target dies if this reduces that score to 0"), or its Hit Point
//! maximum, by the damage the hit dealt it after resistances and immunities (the
//! Specter's Life Drain: "its Hit Point maximum decreases by an amount equal to
//! the damage taken"). SRD 5.2.1 states no end for the decreased score, so it
//! lasts; a Long Rest returns the maximum to normal ([`HitPoints::restore_max`]).
//!
//! A rider may grant one more attack (the Allosaurus's Claws: "If the target is a
//! Large or smaller creature and the allosaurus moved 30+ feet straight toward it
//! immediately before the hit, the target has the Prone condition, and the
//! allosaurus can make one Bite attack against it"). A hit that passes the
//! rider's size and type limits and its charge, past any saving throw, makes one
//! attack with the named weapon ready against that target: it costs no Action,
//! and no other target may be chosen for it. Any other action of the attacker,
//! or the start of its next turn, forfeits it, so it is made right after the hit.
//!
//! A charge is read from the attacker's walk right before the attack's action
//! began, this turn ([`Speed::walk_before_action`]): counted back from the walk's
//! end, the steps that each point toward the target, within
//! [`CHARGE_MAX_ANGLE_DEGREES`] of the line from the step's start to where the
//! target stands at the hit, must add up to at least the rider's distance. The
//! first step that turns away ends the count, so a bent path or a walk away and
//! back counts only its last straight leg. An action taken after the walk (or a
//! new turn) leaves the attack with no walk before it.
//!
//! A rider may name no weapon and ride a coat instead (a poison on a blade: "You
//! can use the poison in this vial to coat one slashing or piercing weapon"): it
//! then rides any weapon hit of its bearer whose damage is of one of the coat's
//! types, and may deal damage only on a failed save ("must make a DC 13
//! Constitution saving throw or take 2d6 poison damage and be poisoned"). A rider
//! may be spent with the first hit it rides, which ends the effect that holds it.
//!
//! A rider may take only some creature types, and lay an effect on a successful
//! save (the Werewolf's Bite: "If the target is a Humanoid, it is subjected to the
//! following effect. [...] Success: The target is immune to this werewolf's curse
//! for 24 hours"): a target that has that effect from this attacker is not
//! subjected to the rider again.

use std::{str::FromStr, sync::Arc};

use hecs::Entity;
use parry3d::na::Point3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::{f32::Length, length::foot, length::meter};

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::action::{
            ActionConditionResolution, ActionContext, ActionResult, ActionResultComponent,
            EffectResult, EffectResultKind,
        },
        actions::targeting::TargetInstance,
        activity::ActivityState,
        d20::D20CheckDC,
        damage::{DamageComponent, DamageModifiable, DamageRoll, DamageType},
        dice::DiceSet,
        effects::{
            action_rider::RiderEffect,
            effect::{EffectInstanceTemplate, EffectLifetimeTemplate},
            grapple::GrappleTemplate,
            hooks::{
                ActionHook, ActionResultHook, DamageRollHook, ResourceCostHook, TurnStartHook,
            },
        },
        health::{bloodied::CreatureState, life_state::LifeState},
        id::{EffectId, EntityIdentifier, ItemId, ResourceId, SpeciesId},
        modifier::{KeyedFlatModifiable, Modifiable, ModifierKind, ModifierMap, ModifierSource},
        resource::ResourceAmountMap,
        saving_throw::SavingThrowKind,
        scratchpad::Scratchpad,
        species::{CreatureSize, CreatureType},
        speed::Speed,
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    systems::{
        self,
        effects::EffectApplicationResult,
        geometry::{Displacement, DisplacementTemplate},
    },
};

/// What a hit with one weapon does besides its damage: an effect, either on every
/// hit or on a failed saving throw against a fixed DC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AttackRiderDefinition {
    /// The weapon item whose hits carry the rider, e.g. the Ghoul's Claw; none for
    /// a coat, which `coat_damage_types` gives instead
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapon: Option<ItemId>,
    /// For a rider with no `weapon`, a coat (a poison on a blade): the rider rides
    /// any weapon hit whose damage is of one of these types, e.g. Piercing and
    /// Slashing
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coat_damage_types: Vec<DamageType>,
    /// When true the effect that holds the rider ends with the first hit the rider
    /// rides, whatever the save (a poison "retains its potency for 1 minute or
    /// until you hit with the weapon")
    #[serde(default)]
    pub spent_on_hit: bool,
    /// Damage the target takes only when it fails the saving throw, after the hit
    /// (a poison's "or take 2d6 poison damage"); rolled by the engine, with no
    /// attack
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_save_damage: Option<RiderDamage>,
    /// Only targets of these creature types are subjected to the rider (the
    /// Werewolf's Bite: "If the target is a Humanoid"); any type when empty
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only_creature_types: Vec<CreatureType>,
    /// Targets of these creature types are not subjected to the rider (Undead)
    #[serde(default)]
    pub unless_creature_types: Vec<CreatureType>,
    /// Targets of these species are not subjected to the rider (Elf)
    #[serde(default)]
    pub unless_species: Vec<SpeciesId>,
    /// Targets larger than this are not subjected to the rider (the Brown Bear's
    /// Claw: "a Large or smaller creature"); no limit when absent
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_size: Option<CreatureSize>,
    /// The saving throw the target makes; with none, every hit applies the effect
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saving_throw: Option<SavingThrowKind>,
    /// The DC the stat block states; given exactly when `saving_throw` is
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dc: Option<i32>,
    /// The effect a successful save lays on the target, the attacker its applier,
    /// which keeps the rider of this one attacker off the target while it lasts
    /// (the Werewolf's Bite: "Success: The target is immune to this werewolf's
    /// curse for 24 hours")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_success: Option<RiderEffect>,
    /// The effect the rider applies, e.g. `effect.condition.paralyzed`; none for a
    /// rider that only changes the damage (the Goat's Ram)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<EffectId>,
    /// How long that effect lasts, e.g. until the end of the target's next turn;
    /// given exactly when `effect` is
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifetime: Option<EffectLifetimeTemplate>,
    /// The grapple the effect holds its target by, for a rider that lays Grappled:
    /// its escape DC, range, how many it holds and what is tied to it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grapple: Option<GrappleTemplate>,
    /// The rider fires only after a charge of this many feet straight toward the
    /// target right before the hit (the Goat's Ram: "if the goat moved 20+ feet
    /// straight toward the target immediately before the hit")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charge: Option<ChargeDefinition>,
    /// The rider fires only while the attacker is in this state (the Swarm of
    /// Rats' Bites: "5 (2d4) Piercing damage, or 2 (1d4) Piercing damage if the
    /// swarm is Bloodied"); always when absent
    #[serde(default, rename = "while", skip_serializing_if = "Option::is_none")]
    pub while_state: Option<CreatureState>,
    /// Damage the rider deals with the hit, past the target's size and type limits
    /// and the charge, before any saving throw (which guards only the effect)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage: Option<RiderDamage>,
    /// The hit pushes the target this far straight away from the attacker, past
    /// the target's size and type limits (the Satyr's Hooves: "If the target is a
    /// Medium or smaller creature, the satyr pushes the target up to 10 feet
    /// straight away from itself"); with a saving throw, only on a failure
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push: Option<PushDefinition>,
    /// The hit decreases one of the target's ability scores by a roll (the Shadow's
    /// Draining Swipe); with a saving throw, only on a failure
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ability_drain: Option<AbilityDrain>,
    /// When true the hit decreases the target's Hit Point maximum by the damage it
    /// took (the Specter's Life Drain: "its Hit Point maximum decreases by an
    /// amount equal to the damage taken"); with a saving throw, only on a failure
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hit_point_maximum_drain: bool,
    /// When true the hit wears the target's nonmagical armor down a step (the Gray
    /// Ooze's Pseudopod: "Nonmagical armor worn by the target takes a −1 penalty to
    /// the AC it offers. The armor is destroyed if the penalty reduces its AC to
    /// 10"); past the size and type limits, and not guarded by a saving throw. See
    /// [`crate::systems::wear`]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub corrodes_armor: bool,
    /// When true a creature this hit reduces to 0 Hit Points dies outright, where
    /// it would fall Unconscious (the Mummy's Rotting Fist: "A creature dies and
    /// turns to dust if reduced to 0 Hit Points by this attack"); past the size
    /// and type limits, and not guarded by a saving throw
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dies_at_zero_hit_points: bool,
    /// The hit grants one more attack, against the same target and costing no
    /// Action (the Allosaurus's Claws: "and the allosaurus can make one Bite
    /// attack against it"); past the size and type limits and the charge, and not
    /// guarded by a saving throw
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow_up: Option<FollowUpDefinition>,
    /// What befalls a creature this hit reduces to 0 Hit Points (the Vampire
    /// Familiar's Umbral Dagger: "If the target is reduced to 0 Hit Points by this
    /// attack, the target becomes Stable but has the Poisoned condition for 1
    /// hour"); past the size and type limits, and not guarded by a saving throw
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_zero_hit_points: Option<AtZeroHitPointsDefinition>,
    /// What a failed save does to a target that already has the rider's effect
    /// (the Death Dog's Bite: "First Failure: The target has the Poisoned
    /// condition. [...] Subsequent Failures: The Poisoned target's Hit Point
    /// maximum decreases by 5 (1d10)"). Without it a target that has the effect
    /// makes no save
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subsequent_failure: Option<SubsequentFailureDefinition>,
    /// When true a target that already has the rider's effect gets another
    /// instance with its own lifetime (the Bearded Devil's Beard: each devil's
    /// poison lasts "until the start of the devil's next turn", so a second
    /// devil's hit is not swallowed by the first one's). Otherwise a target that
    /// has the effect, from any attacker, is skipped (the Infernal Glaive: "If
    /// the target [...] doesn't already have an infernal wound")
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stacks: bool,
}

/// What befalls a creature a rider's hit reduces to 0 Hit Points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AtZeroHitPointsDefinition {
    /// When true the creature becomes Stable ("the target becomes Stable"): it
    /// makes no Death Saving Throws but stays Unconscious at 0 Hit Points
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stable: bool,
    /// The effect the creature then has, e.g. Poisoned with Paralyzed as its child
    pub effect: EffectId,
    /// How long that effect lasts, e.g. 1 hour
    pub lifetime: EffectLifetimeTemplate,
}

impl AtZeroHitPointsDefinition {
    /// Makes the target Stable when it says so, then lays the effect
    fn lay(
        &self,
        engine_state: &mut EngineState,
        data: &ActionData,
        target: Entity,
        source: &ModifierSource,
    ) {
        let actor = data.actor.id();
        if self.stable
            && let Some(new_state) = systems::health::stabilize(&mut engine_state.world, target)
        {
            engine_state.process_event(Event::new(EventKind::LifeStateChanged {
                entity: EntityIdentifier::from_world(&engine_state.world, target),
                new_state,
                actor: Some(EntityIdentifier::from_world(&engine_state.world, actor)),
            }));
        }
        lay_effect(
            engine_state,
            actor,
            target,
            source,
            &data.context,
            &self.effect,
            self.lifetime,
            None,
            ActionConditionResolution::Unconditional,
        );
    }
}

/// What a failed save does to a target that already has a rider's effect.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SubsequentFailureDefinition {
    /// The target's Hit Point maximum decreases by this roll, e.g. `1d10`
    pub hit_point_maximum_decrease: DiceSet,
}

/// One more attack a rider's hit grants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FollowUpDefinition {
    /// The weapon item of that attack, e.g. the Allosaurus's Bite
    pub weapon: ItemId,
}

/// The hooks that carry a rider's follow-up attack on its effect.
pub struct FollowUpHooks {
    pub on_action: ActionHook,
    pub on_resource_cost: ResourceCostHook,
    pub on_turn_start: TurnStartHook,
}

const ACTION: &str = "nat20_core::resource.action";

/// The scratchpad key of the target a rider's follow-up attack is ready against.
fn follow_up_key(effect_id: &EffectId) -> String {
    format!("follow_up.{effect_id}")
}

/// The target the follow-up attack under `key` is ready against, if it is.
fn follow_up_target(engine_state: &EngineState, entity: Entity, key: &str) -> Option<u64> {
    systems::helpers::get_component::<Scratchpad>(&engine_state.world, entity)
        .get::<String>(key)
        .and_then(|bits| bits.parse().ok())
}

/// Whether `context` is an attack with `weapon`.
fn attacks_with(
    engine_state: &EngineState,
    entity: Entity,
    context: &ActionContext,
    weapon: &ItemId,
) -> bool {
    if !context.is_weapon_attack() {
        return false;
    }
    let Some(slot) = context.equipped_slot().copied() else {
        return false;
    };
    systems::loadout::loadout(&engine_state.world, entity).item_in_slot(&slot) == Some(weapon)
}

/// Why `target` can't be attacked with a rider's follow-up attack: that attack
/// (the follow-up weapon, with no Action in its cost) is ready against another
/// creature. None for any other attack or action.
pub fn refused_follow_up_target(
    engine_state: &EngineState,
    actor: Entity,
    context: &ActionContext,
    resource_cost: &ResourceAmountMap,
    target: Entity,
) -> Option<String> {
    let action = ResourceId::from_str(ACTION).unwrap();
    if resource_cost.contains_key(&action) {
        return None;
    }
    for instance in systems::effects::effects(&engine_state.world, actor).values() {
        let Some(follow_up) = instance
            .effect()
            .attack_rider
            .as_ref()
            .and_then(|rider| rider.follow_up.as_ref())
        else {
            continue;
        };
        if !attacks_with(engine_state, actor, context, &follow_up.weapon) {
            continue;
        }
        if let Some(ready) =
            follow_up_target(engine_state, actor, &follow_up_key(&instance.effect_id))
            && ready != target.to_bits().get()
        {
            return Some(format!(
                "{}'s follow-up attack is against the creature it hit",
                follow_up.weapon
            ));
        }
    }
    None
}

/// How a rider drains an ability score.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AbilityDrain {
    /// The score that decreases, e.g. Strength
    pub ability: Ability,
    /// The roll it decreases by, e.g. `1d4`; never below 0
    pub dice: DiceSet,
    /// When true the target dies if this reduces that score to 0 (the Shadow:
    /// "The target dies if this reduces that score to 0")
    #[serde(default)]
    pub dies_at_zero: bool,
}

/// How far a rider pushes its target.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PushDefinition {
    /// The distance in feet, e.g. 10 ("pushes the target up to 10 feet"); the
    /// engine pushes the full distance
    pub feet: u32,
}

/// How far the attacker must have moved straight toward the target right before
/// the hit, this turn.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChargeDefinition {
    /// The distance in feet, e.g. 20 ("moved 20+ feet straight toward it")
    pub feet: u32,
}

/// Damage a rider deals with the hit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RiderDamage {
    /// The dice, e.g. `1d6`
    pub dice: DiceSet,
    /// Their damage type
    pub damage_type: DamageType,
    /// When true the dice stand in for the weapon's own damage, keeping its
    /// ability modifier (the Goat's Ram: "1 Bludgeoning damage, or 2 (1d4)
    /// Bludgeoning damage if the goat moved 20+ feet"); when false they are
    /// extra damage ("takes an extra 3 (1d6) Bludgeoning damage")
    #[serde(default)]
    pub replaces: bool,
}

/// How far a step of a charge may turn from the line to the target, in degrees.
pub const CHARGE_MAX_ANGLE_DEGREES: f32 = 15.0;
/// Slack on a charge's distance, in meters, so a walk of exactly 20 feet counts.
const CHARGE_DISTANCE_TOLERANCE: f32 = 0.01;

/// How far `walk` (oldest point first) ran straight toward `target` at its end:
/// counted back from the last step, the steps that each point within
/// [`CHARGE_MAX_ANGLE_DEGREES`] of the line from their start to `target`, up to
/// the first that doesn't. Steps of no length are skipped. Heights are ignored,
/// so a slope doesn't bend a charge.
pub fn charge_distance(walk: &[Point3<f32>], target: &Point3<f32>) -> Length {
    let min_cos = CHARGE_MAX_ANGLE_DEGREES.to_radians().cos();
    // y is up
    let flat = |point: &Point3<f32>| parry3d::na::Vector2::new(point.x, point.z);
    let target = flat(target);
    let mut distance = 0.0;
    for step in walk.windows(2).rev() {
        let (from, to) = (flat(&step[0]), flat(&step[1]));
        let direction = to - from;
        let length = direction.norm();
        if length <= f32::EPSILON {
            continue;
        }
        let toward = target - from;
        if toward.norm() <= f32::EPSILON
            || direction.dot(&toward) / (length * toward.norm()) < min_cos
        {
            break;
        }
        distance += length;
    }
    Length::new::<meter>(distance)
}

impl AttackRiderDefinition {
    /// The hook that applies the rider, built when the registry loads.
    ///
    /// # Panics
    ///
    /// When only one of `saving_throw` and `dc` is given, so a malformed entry
    /// fails at load and not in the middle of a fight.
    pub fn on_action_result(&self, effect_id: &EffectId) -> ActionResultHook {
        self.save();
        self.effect_and_lifetime();
        assert!(
            self.weapon.is_some() != !self.coat_damage_types.is_empty(),
            "{}: an attack rider names a weapon or a coat's damage types, not both",
            self.label()
        );
        assert!(
            self.failed_save_damage.is_none() || self.saving_throw.is_some(),
            "{}: failed_save_damage needs a saving throw",
            self.label()
        );
        assert!(
            self.on_success.is_none() || self.saving_throw.is_some(),
            "{}: on_success needs a saving throw",
            self.label()
        );
        assert!(
            self.effect.is_some()
                || self.dies_at_zero_hit_points
                || self.damage.is_some()
                || self.failed_save_damage.is_some()
                || self.push.is_some()
                || self.drains()
                || self.follow_up.is_some()
                || self.corrodes_armor
                || self.at_zero_hit_points.is_some(),
            "{}: an attack rider needs an effect, damage, a push, a drain, corrosion, a follow-up or a fall at 0 Hit Points",
            self.label()
        );
        let rider = self.clone();
        let source = ModifierSource::Effect(effect_id.clone());
        let follow_up = follow_up_key(effect_id);
        Arc::new(move |engine_state, data, result| {
            rider.apply(engine_state, data, result, &source, &follow_up);
        })
    }

    /// The hooks that offer the rider's follow-up attack, when it grants one: the
    /// attack with its weapon costs no Action while it is ready, and any action or
    /// the start of the attacker's turn forfeits it.
    pub fn follow_up_hooks(&self, effect_id: &EffectId) -> Option<FollowUpHooks> {
        let weapon = self.follow_up.as_ref()?.weapon.clone();
        let key = follow_up_key(effect_id);

        let on_action: ActionHook = {
            let key = key.clone();
            Arc::new(move |engine_state, data| {
                // The follow-up attack, or another action that forfeits it
                systems::helpers::get_component_mut::<Scratchpad>(
                    &mut engine_state.world,
                    data.actor.id(),
                )
                .remove(&key);
            })
        };

        let on_resource_cost: ResourceCostHook = {
            let key = key.clone();
            let action = ResourceId::from_str(ACTION).unwrap();
            Arc::new(move |engine_state, entity, _action_id, context, cost| {
                if cost.contains_key(&action)
                    && follow_up_target(engine_state, entity, &key).is_some()
                    && attacks_with(engine_state, entity, context, &weapon)
                {
                    // Granted by the hit, not the Action
                    cost.remove(&action);
                }
            })
        };

        let on_turn_start: TurnStartHook = Arc::new(move |engine_state, entity| {
            systems::helpers::get_component_mut::<Scratchpad>(&mut engine_state.world, entity)
                .remove(&key);
        });

        Some(FollowUpHooks {
            on_action,
            on_resource_cost,
            on_turn_start,
        })
    }

    /// The hook that adds the rider's damage to the hit's damage roll, when the
    /// rider has damage.
    pub fn pre_damage_roll(&self, effect_id: &EffectId) -> Option<DamageRollHook> {
        let damage = self.damage?;
        let rider = self.clone();
        let source = ModifierSource::Effect(effect_id.clone());
        Some(Arc::new(
            move |engine_state, actor, roll, data, resolution| {
                if !resolution.is_attack_roll() || !resolution.is_success() {
                    return;
                }
                if !rider.is_rider_weapon(engine_state, actor, data)
                    || !rider.attacker_in_state(engine_state, actor)
                    || !rider.coat_holds(roll.components.iter().map(|c| &c.damage_type))
                {
                    return;
                }
                let [TargetInstance::Entity { entity, .. }] = data.targets.as_slice() else {
                    return;
                };
                let target = entity.id();
                if rider.is_exempt(engine_state, target)
                    || !rider.charged(engine_state, actor, target)
                {
                    return;
                }
                add_damage(roll, &damage, &source);
            },
        ))
    }

    /// Whether the attacker is in the state the rider fires in, if it names one.
    fn attacker_in_state(&self, engine_state: &EngineState, actor: Entity) -> bool {
        self.while_state
            .is_none_or(|state| state.holds(engine_state, actor))
    }

    /// Whether the action is a weapon attack with the rider's weapon.
    fn is_rider_weapon(
        &self,
        engine_state: &EngineState,
        actor: Entity,
        data: &ActionData,
    ) -> bool {
        let context = &data.context;
        if !context.is_weapon_attack() {
            return false;
        }
        let Some(slot) = context.equipped_slot().copied() else {
            return false;
        };
        let Some(rider_weapon) = &self.weapon else {
            // A coat rides any weapon; the hit's damage types decide
            return true;
        };
        systems::loadout::loadout(&engine_state.world, actor)
            .item_in_slot(&slot)
            .is_some_and(|weapon| weapon == rider_weapon)
    }

    /// Whether the rider's charge holds for this hit: always, for a rider without
    /// one; otherwise when the attacker's walk right before the action ran at
    /// least the charge's distance straight toward the target.
    fn charged(&self, engine_state: &EngineState, actor: Entity, target: Entity) -> bool {
        let Some(charge) = &self.charge else {
            return true;
        };
        let Some(target_position) =
            systems::geometry::get_foot_position(&engine_state.world, target)
        else {
            return false;
        };
        let speed = systems::helpers::get_component::<Speed>(&engine_state.world, actor);
        let run = charge_distance(speed.walk_before_action(), &target_position);
        run.get::<meter>() + CHARGE_DISTANCE_TOLERANCE
            >= Length::new::<foot>(charge.feet as f32).get::<meter>()
    }

    fn apply(
        &self,
        engine_state: &mut EngineState,
        data: &ActionData,
        result: &ActionResult,
        source: &ModifierSource,
        follow_up_key: &str,
    ) {
        let resolution = result.resolution();
        if !resolution.is_attack_roll() || !resolution.is_success() {
            return;
        }
        let context = &data.context;
        let actor = data.actor.id();
        if !self.attacker_in_state(engine_state, actor) {
            return;
        }
        if !self.is_rider_weapon(engine_state, actor, data) {
            return;
        }
        if !self.coat_holds(hit_damage_types(result)) {
            return;
        }
        if self.spent_on_hit
            && let ModifierSource::Effect(effect_id) = source
        {
            systems::effects::remove_effects_by_id(engine_state, actor, effect_id);
        }
        let target = result.target.id();
        if self.is_exempt(engine_state, target) {
            return;
        }
        if self.corrodes_armor {
            systems::wear::corrode_armor(engine_state, target);
        }
        if self.dies_at_zero_hit_points && reduced_to_zero(result) {
            // Dies outright, where it would fall Unconscious
            systems::health::die(engine_state, target, Some(actor));
            return;
        }
        if let Some(at_zero) = &self.at_zero_hit_points
            && reduced_to_zero(result)
        {
            at_zero.lay(engine_state, data, target, source);
        }
        let effect = self.effect_and_lifetime();
        if effect.is_none()
            && self.push.is_none()
            && !self.drains()
            && self.follow_up.is_none()
            && self.failed_save_damage.is_none()
        {
            return;
        }
        if !self.charged(engine_state, actor, target) || self.is_immune(engine_state, actor, target)
        {
            return;
        }

        if self.follow_up.is_some() {
            // Ready against this target until the attacker's next action
            systems::helpers::get_component_mut::<Scratchpad>(&mut engine_state.world, actor)
                .insert(
                    follow_up_key.to_string(),
                    target.to_bits().get().to_string(),
                );
        }

        if let Some((effect, _)) = effect
            && !self.stacks
            && self.already_laid(engine_state, actor, target, source, effect)
        {
            if let Some(subsequent) = &self.subsequent_failure {
                let dice = subsequent.hit_point_maximum_decrease;
                self.failed_save(
                    engine_state,
                    data,
                    target,
                    source,
                    move |engine_state, _| {
                        decrease_hit_point_maximum(engine_state, actor, target, &dice);
                    },
                );
            }
            return;
        }

        if let Some(grapple) = &self.grapple
            && systems::grapple::held_by(engine_state, actor, source).len()
                >= usize::from(grapple.holds)
        {
            return;
        }

        // What a failure brings follows the save once it is settled, after any
        // reaction that changes it (Indomitable's reroll)
        let rider = self.clone();
        let hit = data.clone();
        let result = result.clone();
        let rider_source = source.clone();
        self.failed_save(
            engine_state,
            data,
            target,
            source,
            move |engine_state, resolution| {
                rider.on_failure(engine_state, &hit, &result, &rider_source, resolution);
            },
        );
    }

    /// Whether an earlier save against this rider of `actor` made `target` immune.
    fn is_immune(&self, engine_state: &EngineState, actor: Entity, target: Entity) -> bool {
        let Some(immunity) = &self.on_success else {
            return false;
        };
        let world = &engine_state.world;
        systems::effects::effects(world, target)
            .values()
            .any(|instance| {
                instance.effect_id == immunity.effect && instance.applier(world) == Some(actor)
            })
    }

    /// Whether `target` already has what this rider lays, so the hit adds nothing.
    /// A grapple is one grappler's hold through one source, so only a hold of
    /// `actor` through `source` counts: a second crab's claw still grabs a creature
    /// the first crab holds (SRD 5.2.1, Rules Glossary > Grappling: "A creature can
    /// grapple another creature", each grapple with its grappler, escape DC and
    /// range). Any other effect counts from any applier
    fn already_laid(
        &self,
        engine_state: &EngineState,
        actor: Entity,
        target: Entity,
        source: &ModifierSource,
        effect: &EffectId,
    ) -> bool {
        if self.grapple.is_some() {
            return systems::grapple::held_by(engine_state, actor, source).contains(&target);
        }
        systems::effects::has_effect(engine_state, target, effect)
    }

    /// What the rider does to the target once its save failed (or at once, for a
    /// rider without one): drains, a push, the effect.
    fn on_failure(
        &self,
        engine_state: &mut EngineState,
        data: &ActionData,
        result: &ActionResult,
        source: &ModifierSource,
        resolution: ActionConditionResolution,
    ) {
        let context = &data.context;
        let actor = data.actor.id();
        let target = result.target.id();
        let effect = self.effect_and_lifetime();

        if let Some(damage) = &self.failed_save_damage {
            systems::health::take_rolled_damage(
                engine_state,
                target,
                &damage.dice,
                0,
                damage.damage_type,
                source,
            );
        }
        if let Some(drain) = &self.ability_drain {
            drain_ability(engine_state, actor, target, drain, source);
        }
        if self.hit_point_maximum_drain {
            drain_hit_point_maximum(engine_state, actor, target, result);
        }

        if let Some(push) = &self.push {
            let template = DisplacementTemplate::Push {
                distance: Length::new::<foot>(push.feet as f32),
            };
            if let Some(Displacement::Push { trajectory }) =
                template.instantiate(engine_state, data, target)
            {
                systems::helpers::get_component_mut::<ActivityState>(
                    &mut engine_state.world,
                    target,
                )
                .set_displaced(trajectory, false);
            }
        }

        let Some((effect, lifetime)) = effect else {
            return;
        };
        lay_effect(
            engine_state,
            actor,
            target,
            source,
            context,
            effect,
            lifetime,
            self.grapple.as_ref(),
            resolution,
        );
    }

    /// The target's saving throw against the rider's DC, logged, and `then` with
    /// the resolution once the save is settled and failed (after any reaction
    /// that changes it); at once, unconditionally, when the rider has no save. A
    /// successful save lays the rider's `on_success`.
    fn failed_save(
        &self,
        engine_state: &mut EngineState,
        data: &ActionData,
        target: Entity,
        source: &ModifierSource,
        then: impl Fn(&mut EngineState, ActionConditionResolution) + Send + Sync + 'static,
    ) {
        let Some((saving_throw, dc_value)) = self.save() else {
            then(engine_state, ActionConditionResolution::Unconditional);
            return;
        };
        let mut dc = ModifierMap::default();
        dc.add_modifier(source.clone(), dc_value);
        let dc = D20CheckDC::SavingThrow {
            saving_throw,
            dc: dc.evaluate(),
        };
        // The save guards against what the rider lays
        let guards: Vec<EffectId> = self
            .effect_and_lifetime()
            .map(|(effect, _)| effect.clone())
            .into_iter()
            .collect();
        let on_success = self.on_success.clone();
        let (actor, context, source) = (data.actor.id(), data.context.clone(), source.clone());
        systems::d20::check_guarding_then(
            engine_state,
            target,
            &dc,
            None,
            &guards,
            move |engine_state, save, dc| {
                let resolution = ActionConditionResolution::Conditional {
                    dc: dc.clone(),
                    result: save.clone(),
                };
                if !save.is_success(dc) {
                    then(engine_state, resolution);
                } else if let Some(on_success) = &on_success {
                    lay_effect(
                        engine_state,
                        actor,
                        target,
                        &source,
                        &context,
                        &on_success.effect,
                        on_success.lifetime,
                        None,
                        resolution,
                    );
                }
            },
        );
    }

    /// Whether the rider drains a score or the Hit Point maximum.
    /// The rider's weapon, or its coat's damage types, for a message.
    fn label(&self) -> String {
        match &self.weapon {
            Some(weapon) => weapon.to_string(),
            None => format!("a coat for {:?}", self.coat_damage_types),
        }
    }

    /// Whether a coat's rider rides damage of these types: any of them is one of
    /// the coat's (always, for a rider with a weapon).
    fn coat_holds<'a>(&self, mut damage_types: impl Iterator<Item = &'a DamageType>) -> bool {
        self.weapon.is_some()
            || damage_types.any(|damage_type| self.coat_damage_types.contains(damage_type))
    }

    fn drains(&self) -> bool {
        self.ability_drain.is_some() || self.hit_point_maximum_drain
    }

    /// The saving throw and its DC, when the rider has one. Panics when only one
    /// of the two is given (checked at load by [`Self::on_action_result`]).
    fn save(&self) -> Option<(SavingThrowKind, i32)> {
        match (self.saving_throw, self.dc) {
            (Some(saving_throw), Some(dc)) => Some((saving_throw, dc)),
            (None, None) => None,
            _ => panic!(
                "{}: an attack rider needs both saving_throw and dc, or neither",
                self.label()
            ),
        }
    }

    /// The effect and its lifetime, when the rider applies one. Panics when only
    /// one of the two is given (checked at load by [`Self::on_action_result`]).
    fn effect_and_lifetime(&self) -> Option<(&EffectId, EffectLifetimeTemplate)> {
        match (&self.effect, self.lifetime) {
            (Some(effect), Some(lifetime)) => Some((effect, lifetime)),
            (None, None) => None,
            _ => panic!(
                "{}: an attack rider needs both effect and lifetime, or neither",
                self.label()
            ),
        }
    }

    /// Whether the target is not a creature the rider can reach, is too big for
    /// it, or is one it names as exempt.
    fn is_exempt(&self, engine_state: &EngineState, target: Entity) -> bool {
        let world = &engine_state.world;
        let Ok(creature_type) = world.get::<&CreatureType>(target) else {
            // Not a creature
            return true;
        };
        if self.unless_creature_types.contains(&creature_type)
            || !(self.only_creature_types.is_empty()
                || self.only_creature_types.contains(&creature_type))
        {
            return true;
        }
        if let Some(max_size) = &self.max_size
            && world
                .get::<&CreatureSize>(target)
                .is_ok_and(|size| *size > *max_size)
        {
            return true;
        }
        world
            .get::<&SpeciesId>(target)
            .is_ok_and(|species| self.unless_species.contains(&species))
    }
}

/// Lays `effect` on `target` with `lifetime` and logs it, when the target has no
/// immunity that keeps it off.
#[allow(clippy::too_many_arguments)]
fn lay_effect(
    engine_state: &mut EngineState,
    actor: Entity,
    target: Entity,
    source: &ModifierSource,
    context: &ActionContext,
    effect: &EffectId,
    lifetime: EffectLifetimeTemplate,
    grapple: Option<&GrappleTemplate>,
    resolution: ActionConditionResolution,
) {
    let applied = systems::effects::add_effect_template(
        engine_state,
        actor,
        target,
        source.clone(),
        &EffectInstanceTemplate {
            effect_id: effect.clone(),
            lifetime,
            end_condition: None,
            grapple: grapple.cloned(),
        },
        Some(context),
        resolution.clone(),
    );
    if let EffectApplicationResult::Added(_) = applied {
        let mut effects = systems::effects::effect_id_and_children(effect);
        if let Some(grapple) = grapple {
            effects.extend(grapple.tied.iter().cloned());
        }
        engine_state.process_event(Event::action_result_event(
            EntityIdentifier::from_world(&engine_state.world, target),
            ActionResultComponent::Effect(EffectResult {
                resolution,
                effects,
                result: EffectResultKind::Applied,
            }),
        ));
    }
}

/// Decreases the target's Hit Point maximum by a roll of `dice` (the Death Dog's
/// Bite: "The Poisoned target's Hit Point maximum decreases by 5 (1d10)").
fn decrease_hit_point_maximum(
    engine_state: &mut EngineState,
    actor: Entity,
    target: Entity,
    dice: &DiceSet,
) {
    let roll = dice.roll();
    systems::health::reduce_hit_point_maximum(
        engine_state,
        target,
        roll.total(),
        Some(actor),
        Some(roll),
    );
}

/// Adds the rider's damage to the roll: in place of the weapon's own dice when it
/// replaces them, as a damage component of its own otherwise.
pub fn add_damage(roll: &mut DamageRoll, damage: &RiderDamage, source: &ModifierSource) {
    if damage.replaces
        && let Some(component) = roll.components.first_mut()
    {
        component.replace_modifier(ModifierSource::Base, ModifierKind::Dice(damage.dice));
        return;
    }
    let mut dice = ModifierMap::default();
    dice.add_modifier(source.clone(), ModifierKind::Dice(damage.dice));
    roll.add_damage_component(DamageComponent::new(dice, damage.damage_type));
}

/// Decreases the target's score by the drain's roll, not below 0, and kills the
/// target when the drain says a score of 0 does.
fn drain_ability(
    engine_state: &mut EngineState,
    actor: Entity,
    target: Entity,
    drain: &AbilityDrain,
    source: &ModifierSource,
) {
    let roll = drain.dice.roll();
    let Ok(score) = engine_state
        .world
        .query_one_mut::<&mut AbilityScoreMap>(target)
        .map(|scores| {
            let before = scores.total(&drain.ability);
            let decrease = (roll.total() as i32).min(before.max(0));
            scores.add_modifier(&drain.ability, source.clone(), -decrease);
            scores.total(&drain.ability)
        })
    else {
        return;
    };
    engine_state.process_event(Event::new(EventKind::AbilityScoreDecreased {
        entity: EntityIdentifier::from_world(&engine_state.world, target),
        ability: drain.ability,
        roll,
        score,
        actor: Some(EntityIdentifier::from_world(&engine_state.world, actor)),
    }));
    let dead = engine_state
        .world
        .get::<&LifeState>(target)
        .is_ok_and(|life_state| *life_state == LifeState::Dead);
    if drain.dies_at_zero && score <= 0 && !dead {
        systems::health::die(engine_state, target, Some(actor));
    }
}

/// Whether the hit's damage reduced its target to 0 Hit Points and left it
/// Unconscious: it had more before, so it starts its Death Saving Throws afresh.
/// The damage types of a hit's damage roll.
fn hit_damage_types(result: &ActionResult) -> impl Iterator<Item = &DamageType> {
    result
        .components
        .iter()
        .flat_map(|component| match component {
            ActionResultComponent::Damage(damage) => damage
                .damage_roll
                .as_ref()
                .map(|roll| roll.components.iter().map(|c| &c.damage_type).collect())
                .unwrap_or_default(),
            _ => Vec::new(),
        })
}

fn reduced_to_zero(result: &ActionResult) -> bool {
    result.components.iter().any(|component| {
        matches!(
            component,
            ActionResultComponent::Damage(damage)
                if damage.new_life_state == Some(LifeState::unconscious())
        )
    })
}

/// Decreases the target's Hit Point maximum by the damage the hit dealt it, after
/// resistances and immunities; nothing when it took none.
pub(crate) fn drain_hit_point_maximum(
    engine_state: &mut EngineState,
    actor: Entity,
    target: Entity,
    result: &ActionResult,
) {
    let taken: i32 = result
        .components
        .iter()
        .filter_map(|component| match component {
            ActionResultComponent::Damage(damage) => {
                damage.damage_taken.as_ref().map(|taken| taken.total)
            }
            _ => None,
        })
        .sum();
    let Ok(amount) = u32::try_from(taken) else {
        return;
    };
    systems::health::reduce_hit_point_maximum(engine_state, target, amount, Some(actor), None);
}
