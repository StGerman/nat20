// TODO: Consider a different name?

use std::{collections::HashMap, ops::Deref};

use parry3d::na::Point3;
use serde::{Deserialize, Serialize};
use tracing::warn;
use uom::si::{f32::Length, length::meter};

use crate::components::modifier::ModifierSource;

/// Movement speed of an entity, internally stored in meters (per turn).
///
/// This tracks the base speed and multipliers, as well as the distance moved this
/// turn and the free movement used this turn.
/// Since some effects can (conditionally) modify the speed, stuff like the total
/// and remaining movement is retrieved from [`EffectiveSpeed`] instead, which is
/// a wrapper where all the effect hooks have been applied. This can be grabbed via
/// [`crate::systems::movement::speed`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Speed {
    flat: HashMap<ModifierSource, f32>,
    /// The Fly Speed of a creature that has one. Until core has flying, such a creature moves on
    /// its turn up to the larger of its Speed and its Fly Speed, along the ground, where it also
    /// is whenever it isn't moving.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fly: Option<f32>,
    multipliers: HashMap<ModifierSource, f32>,
    /// Extra movement equal to the speed, counted per source: each Dash adds one (SRD 5.2.1,
    /// Dash: "extra movement equal to your Speed"), so two Dashes in a turn give three times it.
    extra_speeds: HashMap<ModifierSource, u32>,
    /// Extra movement as a share of Speed, by source, e.g. Rampage's half Speed
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    extra_movement: HashMap<ModifierSource, f32>,
    moved_this_turn: f32,

    free_movement_multipliers: HashMap<ModifierSource, f32>,
    free_movement_used: f32,

    /// The points the creature has walked through since its last action began
    /// this turn, oldest first: where the walk started, then each step's end. A
    /// step that doesn't start where the last one ended (the creature was moved
    /// some other way) starts a new walk. Turn state, as `moved_this_turn` is.
    #[serde(default, skip)]
    walk: Vec<Point3<f32>>,
    /// The walk that came right before the action now resolving: `walk` as it
    /// stood when that action began. A charge rider reads it ("moved 20+ feet
    /// straight toward it immediately before the hit").
    #[serde(default, skip)]
    walk_before_action: Vec<Point3<f32>>,
}

impl Speed {
    // Construct a new Speed with a base value from any length unit
    pub fn new(base: Length) -> Self {
        let mut flat = HashMap::new();
        flat.insert(ModifierSource::Base, base.get::<meter>());
        Self {
            flat,
            fly: None,
            multipliers: HashMap::new(),
            extra_speeds: HashMap::new(),
            extra_movement: HashMap::new(),
            moved_this_turn: 0.0,
            free_movement_multipliers: HashMap::new(),
            free_movement_used: 0.0,
            walk: Vec::new(),
            walk_before_action: Vec::new(),
        }
    }

    pub fn with_fly_speed(mut self, fly: Option<Length>) -> Self {
        self.fly = fly.map(|fly| fly.get::<meter>());
        self
    }

    pub fn fly_speed(&self) -> Option<Length> {
        self.fly.map(Length::new::<meter>)
    }

    pub fn add_flat_modifier<T>(&mut self, source: ModifierSource, value: T)
    where
        T: Into<f32>,
    {
        self.flat.insert(source, value.into());
    }

    pub fn remove_flat_modifier(&mut self, source: &ModifierSource) {
        self.flat.remove(source);
    }

    pub fn add_multiplier<T>(&mut self, source: ModifierSource, value: T)
    where
        T: Into<f32>,
    {
        self.multipliers.insert(source, value.into());
    }

    pub fn remove_multiplier(&mut self, source: &ModifierSource) {
        self.multipliers.remove(source);
    }

    /// Adds extra movement equal to the speed, once more for `source`. Unlike a multiplier,
    /// it stacks: each call adds one more speed's worth.
    pub fn add_extra_speed(&mut self, source: ModifierSource) {
        *self.extra_speeds.entry(source).or_insert(0) += 1;
    }

    /// Extra movement of `share` of the Speed (0.5 for "half its Speed") while the
    /// source lasts
    pub fn add_extra_movement(&mut self, source: ModifierSource, share: f32) {
        self.extra_movement.insert(source, share);
    }

    pub fn remove_extra_movement(&mut self, source: &ModifierSource) {
        self.extra_movement.remove(source);
    }

    pub fn extra_speeds(&self) -> &HashMap<ModifierSource, u32> {
        &self.extra_speeds
    }

    pub fn moved_this_turn(&self) -> Length {
        Length::new::<meter>(self.moved_this_turn)
    }

    // Both counters are pure turn state, so this stays correct on the stored component even
    // though the totals they're measured against depend on effect hooks.
    pub fn record_movement(&mut self, distance: Length) {
        let distance = distance.get::<meter>();
        self.moved_this_turn += distance;
        self.free_movement_used += distance;
    }

    /// Should be called at the start (or end?) of each turn
    pub fn reset(&mut self) {
        self.moved_this_turn = 0.0;
        self.free_movement_used = 0.0;
        self.walk.clear();
        self.walk_before_action.clear();
    }

    /// Records one step of a walk, from `from` to `to`. A step that doesn't start
    /// where the walk ended starts a new walk. Only the last [`MAX_WALK_POINTS`]
    /// points are kept, more than any charge needs.
    pub fn record_step(&mut self, from: Point3<f32>, to: Point3<f32>) {
        let continues = self
            .walk
            .last()
            .is_some_and(|last| (last - from).norm() <= WALK_JOIN_TOLERANCE);
        if !continues {
            self.walk.clear();
            self.walk.push(from);
        }
        self.walk.push(to);
        if self.walk.len() > MAX_WALK_POINTS {
            let excess = self.walk.len() - MAX_WALK_POINTS;
            self.walk.drain(..excess);
        }
    }

    /// Called as an action begins: the walk so far becomes the walk before this
    /// action, and a new walk starts empty. So an action taken between a walk and
    /// an attack leaves that attack with no walk before it.
    pub fn begin_action(&mut self) {
        self.walk_before_action = std::mem::take(&mut self.walk);
    }

    /// The walk right before the action now resolving, oldest point first.
    pub fn walk_before_action(&self) -> &[Point3<f32>] {
        &self.walk_before_action
    }

    pub fn add_free_movement_multiplier<T>(&mut self, source: ModifierSource, value: T)
    where
        T: Into<f32>,
    {
        let value = value.into();

        if value <= 0.0 || value > 1.0 {
            warn!(
                "Free movement multipliers should be between 0 and 1. Value of {} from source {:?} is invalid and will be ignored.",
                value, source
            );
            return;
        }
        self.free_movement_multipliers.insert(source, value);
    }

    pub fn remove_free_movement_multiplier(&mut self, source: &ModifierSource) {
        self.free_movement_multipliers.remove(source);
    }

    pub fn flat_bonuses(&self) -> &HashMap<ModifierSource, f32> {
        &self.flat
    }

    pub fn multipliers(&self) -> &HashMap<ModifierSource, f32> {
        &self.multipliers
    }

    pub fn free_movement_multipliers(&self) -> &HashMap<ModifierSource, f32> {
        &self.free_movement_multipliers
    }
}

/// How many points of a walk [`Speed`] keeps.
pub const MAX_WALK_POINTS: usize = 64;
/// How close, in meters, a step must start to where the walk ended to continue it.
const WALK_JOIN_TOLERANCE: f32 = 0.01;

impl Default for Speed {
    fn default() -> Self {
        Self::new(Length::new::<meter>(10.0))
    }
}

/// A [`Speed`] with every effect hook applied. It owns all the derived values,
/// so reading one is proof that the hooks ran.
/// The only way to get one is [`crate::systems::movement::speed`].
///
/// TODO: Not sure if I'm sold on the name
#[derive(Debug, Clone)]
pub struct EffectiveSpeed(Speed);

impl EffectiveSpeed {
    pub(crate) fn new(speed: Speed) -> Self {
        Self(speed)
    }

    pub fn total_speed(&self) -> Length {
        // What changes the Speed changes the Fly Speed by as much (SRD 5.2.1, Speed)
        let walk = self.0.flat.get(&ModifierSource::Base).copied();
        let flies_farther = self
            .0
            .fly
            .map_or(0.0, |fly| (fly - walk.unwrap_or_default()).max(0.0));
        let base_speed = self.0.flat.values().sum::<f32>() + flies_farther;

        let total_multiplier: f32 = if self.0.multipliers.is_empty() {
            1.0
        } else {
            self.0.multipliers.values().product()
        };

        Length::new::<meter>(base_speed * total_multiplier * (1.0 + self.extra_share()))
    }

    /// What of the total is extra movement: a Dash's, which is for the turn it was taken on
    pub fn extra_movement(&self) -> Length {
        let extra = self.extra_share();
        self.total_speed() * (extra / (1.0 + extra))
    }

    fn extra_share(&self) -> f32 {
        self.0.extra_speeds.values().sum::<u32>() as f32
            + self.0.extra_movement.values().sum::<f32>()
    }

    pub fn remaining_movement(&self) -> Length {
        let total_speed = self.total_speed().get::<meter>();
        let remaining = (total_speed - self.0.moved_this_turn).max(0.0);
        Length::new::<meter>(remaining)
    }

    pub fn can_move(&self) -> bool {
        self.remaining_movement().get::<meter>() > 0.0
    }

    pub fn free_movement_remaining(&self) -> Length {
        let remaining = (self.max_free_movement() - self.0.free_movement_used).max(0.0);
        Length::new::<meter>(remaining)
    }

    fn max_free_movement(&self) -> f32 {
        if self.0.free_movement_multipliers.is_empty() {
            0.0
        } else {
            let free_movement_multiplier = self
                .0
                .free_movement_multipliers
                .values()
                .sum::<f32>()
                .min(1.0);
            free_movement_multiplier * self.total_speed().get::<meter>()
        }
    }
}

/// Convenience implementation to acces the underlying [`Speed`] as read-only.
impl Deref for EffectiveSpeed {
    type Target = Speed;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use crate::components::id::{EffectId, ItemId};

    use super::*;

    // Stands in for `systems::movement::speed` when there are no hooks to run
    fn effective(speed: &Speed) -> EffectiveSpeed {
        EffectiveSpeed::new(speed.clone())
    }

    #[test]
    fn new_speed() {
        let speed = Speed::default();
        assert_eq!(effective(&speed).total_speed().get::<meter>(), 10.0);
        assert_eq!(speed.moved_this_turn().get::<meter>(), 0.0);
    }

    #[test]
    fn add_flat_modifier() {
        let mut speed = Speed::default();
        speed.add_flat_modifier(
            ModifierSource::Item(ItemId::new("nat20_core", "Boots of Speed!")),
            5.0,
        );
        assert_eq!(effective(&speed).total_speed().get::<meter>(), 15.0);
    }

    #[test]
    fn remove_flat_modifier() {
        let mut speed = Speed::default();
        speed.add_flat_modifier(
            ModifierSource::Item(ItemId::new("nat20_core", "Boots of Speed!")),
            5.0,
        );
        speed.remove_flat_modifier(&ModifierSource::Item(ItemId::new(
            "nat20_core",
            "Boots of Speed!",
        )));
        assert_eq!(effective(&speed).total_speed().get::<meter>(), 10.0);
    }

    #[test]
    fn add_multiplier() {
        let mut speed = Speed::default();
        speed.add_multiplier(
            ModifierSource::Effect(EffectId::new("nat20_core", "Expeditious Retreat!")),
            2.0,
        );
        assert_eq!(effective(&speed).total_speed().get::<meter>(), 20.0);
    }

    #[test]
    fn remove_multiplier() {
        let mut speed = Speed::default();
        speed.add_multiplier(
            ModifierSource::Effect(EffectId::new("nat20_core", "Expeditious Retreat!")),
            2.0,
        );
        speed.remove_multiplier(&ModifierSource::Effect(EffectId::new(
            "nat20_core",
            "Expeditious Retreat!",
        )));
        assert_eq!(effective(&speed).total_speed().get::<meter>(), 10.0);
    }

    #[test]
    fn record_movement_and_remaining() {
        let mut speed = Speed::default();
        speed.record_movement(Length::new::<meter>(3.0));
        assert_eq!(speed.moved_this_turn().get::<meter>(), 3.0);
        assert_eq!(effective(&speed).remaining_movement().get::<meter>(), 7.0);
    }

    #[test]
    fn remaining_movement_never_goes_negative() {
        let mut speed = Speed::default();
        speed.record_movement(Length::new::<meter>(15.0));
        assert_eq!(effective(&speed).remaining_movement().get::<meter>(), 0.0);
    }

    #[test]
    fn reset() {
        let mut speed = Speed::default();
        speed.record_movement(Length::new::<meter>(5.0));
        speed.reset();
        assert_eq!(speed.moved_this_turn().get::<meter>(), 0.0);
    }

    #[test]
    fn can_move() {
        let mut speed = Speed::default();
        assert!(effective(&speed).can_move());
        speed.record_movement(Length::new::<meter>(10.0));
        assert!(!effective(&speed).can_move());
    }

    #[test]
    fn total_speed_with_zero_multiplier() {
        let mut speed = Speed::default();
        speed.add_multiplier(
            ModifierSource::Effect(EffectId::new("nat20_core", "Fear!")),
            0.0,
        );
        assert_eq!(effective(&speed).total_speed().get::<meter>(), 0.0);
    }

    #[test]
    fn free_movement_follows_the_current_total() {
        let mut speed = Speed::default();
        speed.add_free_movement_multiplier(
            ModifierSource::Effect(EffectId::new("nat20_core", "Tactical Shift!")),
            0.5,
        );
        assert_eq!(
            effective(&speed).free_movement_remaining().get::<meter>(),
            5.0
        );

        // A speed bump after the fact rescales the free movement too
        speed.add_flat_modifier(
            ModifierSource::Item(ItemId::new("nat20_core", "Boots of Speed!")),
            10.0,
        );
        assert_eq!(
            effective(&speed).free_movement_remaining().get::<meter>(),
            10.0
        );

        speed.record_movement(Length::new::<meter>(4.0));
        assert_eq!(
            effective(&speed).free_movement_remaining().get::<meter>(),
            6.0
        );
    }

    #[test]
    fn flat_and_multiplier_combination() {
        let mut speed = Speed::default();
        speed.add_flat_modifier(
            ModifierSource::Item(ItemId::new("nat20_core", "Boots of Speed!")),
            5.0,
        );
        speed.add_multiplier(
            ModifierSource::Effect(EffectId::new("nat20_core", "Expeditious Retreat!")),
            2.0,
        );
        assert_eq!(effective(&speed).total_speed().get::<meter>(), 30.0);
    }
}
