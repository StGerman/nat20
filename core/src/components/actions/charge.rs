//! A charge that moves the actor in a straight line through smaller creatures,
//! each of which makes a save (the Centaur Trooper's Trampling Charge).
//!
//! SRD 5.2.1 (CC-BY-4.0), Centaur Trooper, Trampling Charge: "The centaur moves
//! up to its Speed without provoking Opportunity Attacks and can move through
//! the spaces of Medium or smaller creatures. Each creature whose space the
//! centaur enters is targeted once by the following effect. Strength Saving
//! Throw: DC 14. Failure: 7 (1d6 + 4) Bludgeoning damage, and the target has the
//! Prone condition."
//!
//! The action picks a point within its range (the Speed on the block) and moves
//! the actor toward it, no farther than its Speed at the time (0 while Grappled),
//! in a straight line with the teleport displacement, which provokes no
//! Opportunity Attacks. The line stops short of the first creature it can't move
//! through. Each creature whose space the actor's space enters on the way (the
//! line passes closer to its centre than the two half-spaces together) makes the
//! save once; a failure takes the damage and the effect.
//!
//! The Gelatinous Cube's Engulf is a charge whose effect is a swallow: "The cube can move through
//! the spaces of Large or smaller creatures if it has room inside itself to contain them ...
//! Failure: 10 (3d6) Acid damage, and the target is engulfed ... Success: Half damage, and the
//! target moves to an unoccupied space within 5 feet of the cube. If there is no unoccupied
//! space, the target fails the save instead." It stops short of a creature it has no room for,
//! and goes over one it already touches.

use hecs::Entity;
use parry3d::na::Point3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::{f32::Length, length::foot, length::meter};

use crate::{
    components::{
        ability::Ability,
        actions::action::{
            ActionConditionResolution, ActionResult, ActionResultComponent, DamageResult,
            EffectResult, EffectResultKind,
        },
        actions::execution::halve,
        d20::{D20CheckDC, D20CheckResult},
        damage::{DamageRoll, DamageType},
        dice::DiceSet,
        effects::effect::{EffectInstanceTemplate, EffectLifetimeTemplate},
        health::life_state::LifeState,
        id::{ActionId, EffectId, EntityIdentifier},
        modifier::{ModifierKind, ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        species::CreatureSize,
    },
    engine::{
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    registry::registry::EffectsRegistry,
    systems::{self, effects::EffectApplicationResult},
};

/// What a charge does to the creatures on its line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChargeDefinition {
    /// The sizes of creature the actor can move through ("Medium or smaller");
    /// the line stops short of any other creature
    pub through_sizes: Vec<CreatureSize>,
    /// The ability of the save each creature makes ("Strength Saving Throw")
    pub saving_throw: Ability,
    /// The save's DC ("DC 14")
    pub dc: u8,
    /// The damage on a failure ("7 (1d6 + 4) Bludgeoning damage")
    pub damage: ChargeDamage,
    /// The effect a failure lays, permanent until it ends by its own rule ("the
    /// target has the Prone condition")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect_on_failure: Option<EffectId>,
    /// Whether a success takes half the damage ("Success: Half damage")
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub half_on_success: bool,
}

impl ChargeDefinition {
    /// Whether a creature that fails ends up inside the actor
    fn engulfs(&self) -> bool {
        self.effect_on_failure
            .as_ref()
            .and_then(EffectsRegistry::get)
            .is_some_and(|effect| effect.swallow.is_some())
    }
}

/// Rolled damage: dice plus a flat bonus, of one type.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChargeDamage {
    /// The dice, e.g. `1d6`
    pub dice: DiceSet,
    /// The flat bonus, e.g. 4
    #[serde(default)]
    pub bonus: i32,
    /// The damage type, e.g. Bludgeoning
    pub damage_type: DamageType,
}

/// The side of a creature's square space in feet (SRD 5.2.1, Creature Size).
pub fn space_feet(size: &CreatureSize) -> f32 {
    match size {
        CreatureSize::Tiny => 2.5,
        CreatureSize::Small | CreatureSize::Medium => 5.0,
        CreatureSize::Large => 10.0,
        CreatureSize::Huge => 15.0,
        CreatureSize::Gargantuan => 20.0,
    }
}

fn half_space(engine_state: &EngineState, entity: Entity) -> Length {
    let size = engine_state
        .world
        .get::<&CreatureSize>(entity)
        .map(|size| CreatureSize::clone(&size))
        .unwrap_or(CreatureSize::Medium);
    Length::new::<foot>(space_feet(&size) / 2.0)
}

/// Where along the line from `from` to `to` (0 to 1) the point nearest `point`
/// lies, and how far it is from `point`, on the ground plane.
fn nearest_on_line(from: &Point3<f32>, to: &Point3<f32>, point: &Point3<f32>) -> (f32, f32) {
    let (dx, dz) = (to.x - from.x, to.z - from.z);
    let length_squared = dx * dx + dz * dz;
    let t = if length_squared > 0.0 {
        (((point.x - from.x) * dx + (point.z - from.z) * dz) / length_squared).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (nx, nz) = (from.x + dx * t, from.z + dz * t);
    (t, ((point.x - nx).powi(2) + (point.z - nz).powi(2)).sqrt())
}

/// Where the charge from `from` toward `to` ends, stopped short of the first
/// creature it can't move through, and the creatures whose space it enters on
/// the way, nearest first. "Moves up to its Speed": the line is cut at the
/// actor's Speed as it is now, so a Grappled centaur (Speed 0) goes nowhere.
pub fn path(
    engine_state: &EngineState,
    actor: Entity,
    charge: &ChargeDefinition,
    from: Point3<f32>,
    to: Point3<f32>,
) -> (Point3<f32>, Vec<Entity>) {
    let to = within_speed(engine_state, actor, from, to);
    // Some slack so a creature beside the line, or adjacent at the start, is
    // not entered
    let slack = Length::new::<foot>(0.5).get::<meter>();
    let actor_half = half_space(engine_state, actor);
    let engulfs = charge.engulfs();
    let mut crossed = Vec::new();
    for (entity, life_state) in engine_state.world.query::<(Entity, &LifeState)>().iter() {
        if entity == actor
            || *life_state == LifeState::Dead
            || systems::ethereal::apart(&engine_state.world, actor, entity)
            || systems::engulf::holder(&engine_state.world, entity).is_some()
        {
            continue;
        }
        let Some(position) = systems::geometry::get_foot_position(&engine_state.world, entity)
        else {
            continue;
        };
        let full_reach = (actor_half + half_space(engine_state, entity)).get::<meter>();
        let reach = full_reach - slack;
        let (_, distance) = nearest_on_line(&from, &to, &position);
        // Already touching at the start: the charge does not enter it, unless it goes over it
        let (_, at_start) = nearest_on_line(&from, &from, &position);
        let goes_over = engulfs && distance < at_start - slack;
        if distance < reach && (at_start >= reach || goes_over) {
            crossed.push((
                first_contact(&from, &to, &position, reach),
                first_contact(&from, &to, &position, full_reach),
                entity,
            ));
        }
    }

    // The charge stops where the actor's space would first touch a creature it
    // can't move through, whichever blocker that is
    let line = to - from;
    let mut stop: Option<f32> = None;
    let mut entered = Vec::new();
    let mut room = systems::engulf::room_left(&engine_state.world, actor);
    crossed.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (entry, touch, entity) in crossed {
        let size = engine_state
            .world
            .get::<&CreatureSize>(entity)
            .map(|size| CreatureSize::clone(&size))
            .unwrap_or(CreatureSize::Medium);
        let places = systems::engulf::places(&size).unwrap_or(u32::MAX);
        if charge.through_sizes.contains(&size) && (!engulfs || places <= room) {
            if engulfs {
                room -= places;
            }
            entered.push((entry, entity));
        } else {
            stop = Some(stop.map_or(touch, |stop: f32| stop.min(touch)));
        }
    }
    let end = match stop {
        Some(stop) => from + line * stop,
        None => to,
    };
    // A creature whose space the actor's entered before the stop was entered,
    // though the line's nearest point to it lies past the stop
    let stop = stop.unwrap_or(1.0);
    entered.retain(|(entry, _)| *entry <= stop);
    (end, entered.into_iter().map(|(_, entity)| entity).collect())
}

/// Where along the line from `from` to `to` (0 to 1) the actor's space first
/// touches a creature's standing at `point`, `reach` apart centre to centre:
/// the nearer root of |point - line(s)| = reach on the whole line, so a creature
/// past the line's end is touched where the actor's space reaches it, not where
/// the end does. 0 when the line starts inside that reach.
fn first_contact(from: &Point3<f32>, to: &Point3<f32>, point: &Point3<f32>, reach: f32) -> f32 {
    let (dx, dz) = (to.x - from.x, to.z - from.z);
    let length_squared = dx * dx + dz * dz;
    if length_squared <= 0.0 {
        return 0.0;
    }
    let (px, pz) = (point.x - from.x, point.z - from.z);
    // Unclamped: where the whole line passes nearest the point, and how near
    let t = (px * dx + pz * dz) / length_squared;
    let distance_squared = (px - dx * t).powi(2) + (pz - dz * t).powi(2);
    let back = (reach * reach - distance_squared).max(0.0).sqrt() / length_squared.sqrt();
    (t - back).max(0.0)
}

/// Why the charge toward `to` is refused: the actor is Frightened and its line,
/// cut where it stops, would take it closer to the source of its fear ("You
/// can't willingly move closer to the source of fear"). The charge spares it
/// Opportunity Attacks, not its fear.
pub fn refused(
    engine_state: &EngineState,
    actor: Entity,
    charge: &ChargeDefinition,
    to: Point3<f32>,
) -> Option<String> {
    let from = systems::geometry::get_foot_position(&engine_state.world, actor)?;
    let (end, _) = path(engine_state, actor, charge, from, to);
    let line = crate::engine::geometry::WorldPath::new(vec![from, end]);
    systems::frightened::refuses_path(engine_state, actor, &line)
        .then(|| "Frightened: the charge would take it closer to the source of its fear".into())
}

/// `to`, or the point the actor's Speed reaches on the way there.
fn within_speed(
    engine_state: &EngineState,
    actor: Entity,
    from: Point3<f32>,
    to: Point3<f32>,
) -> Point3<f32> {
    let speed = systems::movement::speed(engine_state, actor)
        .total_speed()
        .get::<meter>()
        .max(0.0);
    let line = to - from;
    let length = (line.x * line.x + line.z * line.z).sqrt();
    if length <= speed {
        return to;
    }
    from + line * (speed / length)
}

/// Each creature the charge entered makes the save; a failure takes the damage
/// and the effect.
pub fn trample(
    engine_state: &mut EngineState,
    actor: Entity,
    action_id: &ActionId,
    charge: &ChargeDefinition,
    entered: &[Entity],
) {
    let dc = D20CheckDC::SavingThrow {
        saving_throw: SavingThrowKind::Ability(charge.saving_throw),
        dc: ModifierMap::from(ModifierSource::Base, charge.dc as i32).evaluate(),
    };
    for &target in entered {
        // The consequences follow the save once it is settled, after any
        // reaction that changes it (Indomitable's reroll)
        let action = action_id.clone();
        let charge = charge.clone();
        systems::d20::check_then(
            engine_state,
            target,
            &dc,
            Some(action_id),
            move |engine_state, save, dc| {
                trample_one(engine_state, actor, target, &action, &charge, dc, save);
            },
        );
    }
}

/// `target`'s save is settled: a failure takes the charge's damage, its roll
/// logged first, and the charge's effect. One that keeps out of an engulfing
/// creature needs a place to go to, or fails after all.
fn trample_one(
    engine_state: &mut EngineState,
    actor: Entity,
    target: Entity,
    action_id: &ActionId,
    charge: &ChargeDefinition,
    dc: &D20CheckDC,
    save: &D20CheckResult,
) {
    let saved = save.is_success(dc)
        && (!charge.engulfs() || systems::engulf::kept_out(engine_state, target, actor));
    if saved && !charge.half_on_success {
        return;
    }
    let source = ModifierSource::Action(action_id.clone());
    let resolution = ActionConditionResolution::Conditional {
        dc: dc.clone(),
        result: save.clone(),
    };
    let kind = ModifierKind::Composite(vec![
        ModifierKind::Dice(charge.damage.dice),
        ModifierKind::Flat(charge.damage.bonus),
    ]);
    let mut damage_roll = DamageRoll::new(
        ModifierMap::from(source.clone(), kind),
        charge.damage.damage_type,
    )
    .roll(false);
    // Logged as an action's damage roll is, before the damage it deals
    engine_state.process_event(Event::new(EventKind::DamageRollResolved {
        actor: EntityIdentifier::from_world(&engine_state.world, actor),
        result: damage_roll.clone(),
    }));
    if saved {
        halve(&mut damage_roll, &resolution);
    }
    let (damage_taken, new_life_state) = systems::health::damage(
        engine_state,
        target,
        &mut damage_roll,
        None,
        Some(&resolution),
    );
    let mut components = vec![ActionResultComponent::Damage(DamageResult {
        resolution: resolution.clone(),
        damage_roll: Some(damage_roll),
        damage_taken,
        new_life_state,
    })];
    if let Some(effect_id) = charge.effect_on_failure.as_ref().filter(|_| !saved) {
        let applied = systems::effects::add_effect_template(
            engine_state,
            actor,
            target,
            source.clone(),
            &EffectInstanceTemplate {
                effect_id: effect_id.clone(),
                lifetime: EffectLifetimeTemplate::Permanent,
                end_condition: None,
                grapple: None,
            },
            None,
            resolution.clone(),
        );
        if let EffectApplicationResult::Added(_) = applied {
            components.push(ActionResultComponent::Effect(EffectResult {
                resolution,
                effects: systems::effects::effect_id_and_children(effect_id),
                result: EffectResultKind::Applied,
            }));
        }
    }
    engine_state.process_event(Event::new(EventKind::ActionResult {
        result: ActionResult {
            target: EntityIdentifier::from_world(&engine_state.world, target),
            components,
        },
        actor: Some(EntityIdentifier::from_world(&engine_state.world, actor)),
        action: Some(action_id.clone()),
    }));
}
