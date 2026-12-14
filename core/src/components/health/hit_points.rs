use serde::{Deserialize, Serialize};

use crate::components::modifier::ModifierSource;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemporaryHitPoints {
    amount: u32,
    source: ModifierSource,
}

impl TemporaryHitPoints {
    pub fn new(amount: u32, source: &ModifierSource) -> Self {
        Self {
            amount,
            source: source.clone(),
        }
    }

    pub fn amount(&self) -> u32 {
        self.amount
    }

    pub fn source(&self) -> &ModifierSource {
        &self.source
    }
}

impl Default for TemporaryHitPoints {
    fn default() -> Self {
        Self {
            amount: 0,
            source: ModifierSource::Base,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HitPoints {
    current: u32,
    /// The maximum before any bonus to it
    max: u32,
    temp: Option<TemporaryHitPoints>,
    /// Bonuses to the maximum from effects, e.g. the Aid spell
    max_bonuses: Vec<(ModifierSource, u32)>,
    /// Hit Points gained at every character level from effects, e.g. Dwarven
    /// Toughness; counted into `max` when it is worked out from the levels
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    per_level_bonuses: Vec<(ModifierSource, u32)>,
    /// How far the maximum has been decreased, e.g. by the Specter's Life Drain;
    /// a Long Rest returns it to normal (SRD 5.2.1)
    #[serde(default, skip_serializing_if = "is_zero")]
    max_reduction: u32,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

impl HitPoints {
    pub fn new(max: u32) -> Self {
        Self {
            current: max,
            max,
            temp: None,
            max_bonuses: Vec::new(),
            per_level_bonuses: Vec::new(),
            max_reduction: 0,
        }
    }

    pub fn with_current(current: u32, max: u32) -> Self {
        Self {
            current,
            max,
            temp: None,
            max_bonuses: Vec::new(),
            per_level_bonuses: Vec::new(),
            max_reduction: 0,
        }
    }

    pub fn with_temp(current: u32, max: u32, temp: TemporaryHitPoints) -> Self {
        Self {
            current,
            max,
            temp: Some(temp),
            max_bonuses: Vec::new(),
            per_level_bonuses: Vec::new(),
            max_reduction: 0,
        }
    }

    pub fn current(&self) -> u32 {
        self.current
    }

    /// The Hit Point maximum, bonuses and decreases included
    pub fn max(&self) -> u32 {
        (self.max + self.max_bonuses.iter().map(|(_, bonus)| bonus).sum::<u32>())
            .saturating_sub(self.max_reduction)
    }

    /// How far the maximum is decreased now
    pub fn max_reduction(&self) -> u32 {
        self.max_reduction
    }

    /// Decreases the maximum by `amount` (the Specter's Life Drain: "its Hit Point
    /// maximum decreases by an amount equal to the damage taken"); current Hit
    /// Points above the new maximum are lost.
    pub fn reduce_max(&mut self, amount: u32) {
        self.max_reduction = self.max_reduction.saturating_add(amount);
        self.current = self.current.min(self.max());
    }

    /// Returns a decreased maximum to normal, as a Long Rest does ("If your Hit
    /// Point maximum was reduced, it returns to normal"). Current Hit Points are
    /// left as they are.
    pub fn restore_max(&mut self) {
        self.max_reduction = 0;
    }

    pub fn temp(&self) -> Option<&TemporaryHitPoints> {
        self.temp.as_ref()
    }

    /// Sets the maximum before bonuses, e.g. after a level up
    pub fn update_max(&mut self, new_max: u32) {
        self.max = new_max;
        self.current = self.current.min(self.max());
    }

    /// Raises the maximum by `amount` from `source`, replacing an earlier bonus from the
    /// same source. Current Hit Points are left as they are.
    pub fn add_max_bonus(&mut self, source: &ModifierSource, amount: u32) {
        self.remove_max_bonus(source);
        self.max_bonuses.push((source.clone(), amount));
    }

    /// Hit Points gained at every character level, summed over every source
    pub fn per_level_bonus(&self) -> u32 {
        self.per_level_bonuses.iter().map(|(_, bonus)| bonus).sum()
    }

    /// Adds `amount` Hit Points per character level from `source`, replacing an earlier
    /// one from the same source. The maximum changes at the next `update_hit_points`.
    pub fn add_per_level_bonus(&mut self, source: &ModifierSource, amount: u32) {
        self.remove_per_level_bonus(source);
        self.per_level_bonuses.push((source.clone(), amount));
    }

    /// Drops the per-level bonus from `source`
    pub fn remove_per_level_bonus(&mut self, source: &ModifierSource) {
        self.per_level_bonuses
            .retain(|(bonus_source, _)| bonus_source != source);
    }

    /// Drops the bonus from `source`; current Hit Points above the new maximum are lost.
    pub fn remove_max_bonus(&mut self, source: &ModifierSource) {
        self.max_bonuses
            .retain(|(bonus_source, _)| bonus_source != source);
        self.current = self.current.min(self.max());
    }

    /// Applies damage to the hit points. If the entity has temporary hit points,
    /// damage is applied to them first. If the temporary hit points are depleted,
    /// the remaining damage is applied to the current hit points.
    /// Returns the source of any removed temporary hit points.
    pub(crate) fn damage(&mut self, amount: u32) -> Option<ModifierSource> {
        // Damage is applied to temp HP first, then to current HP
        let (remaining, removed_temp_hp_source) = if let Some(temp) = &mut self.temp {
            let temp_damage = amount.min(temp.amount);
            temp.amount -= temp_damage;
            let removed_temp_hp_source = if temp.amount == 0 {
                Some(self.temp.take().unwrap().source)
            } else {
                None
            };
            (amount - temp_damage, removed_temp_hp_source)
        } else {
            (amount, None)
        };

        if remaining >= self.current {
            self.current = 0;
        } else {
            self.current -= remaining;
        }

        removed_temp_hp_source
    }

    /// Loses `amount` Hit Points, not to damage: Temporary Hit Points are left
    /// as they are. Never below 0.
    pub(crate) fn lose(&mut self, amount: u32) {
        self.current = self.current.saturating_sub(amount);
    }

    pub(crate) fn heal(&mut self, amount: u32) {
        self.current = (self.current + amount).min(self.max());
    }

    /// Sets the current hit points to a saved value, between 1 and the maximum (0 when the
    /// maximum itself is 0, so the current never exceeds the maximum).
    pub(crate) fn restore(&mut self, current: u32) {
        let max = self.max();
        self.current = current.clamp(1.min(max), max);
    }

    pub(crate) fn heal_full(&mut self) {
        self.current = self.max();
    }

    pub fn is_full(&self) -> bool {
        self.current == self.max()
    }

    pub fn is_alive(&self) -> bool {
        self.current > 0
    }

    /// Bloodied (SRD 5.2.1 Rules Glossary): "A creature is Bloodied while it has
    /// half its Hit Points or fewer remaining." Half of the maximum, bonuses
    /// included; Temporary Hit Points don't count, and an odd maximum's half is
    /// not rounded (7 of 15 is Bloodied, 8 of 15 is not).
    pub fn is_bloodied(&self) -> bool {
        self.current * 2 <= self.max()
    }

    /// Sets temporary hit points. If the new value is higher than the current
    /// temp HP, replaces it. If lower or equal, does nothing (DND 5e rules).
    pub fn set_temp(&mut self, temp: TemporaryHitPoints) {
        match &self.temp {
            Some(current_temp) => {
                if temp.amount > current_temp.amount {
                    self.temp = Some(temp);
                }
            }
            None => {
                self.temp = Some(temp);
            }
        }
    }

    /// Drops the Temporary Hit Points, whatever their source, e.g. at the end of a Long Rest
    pub fn clear_all_temp(&mut self) {
        self.temp = None;
    }

    pub fn clear_temp(&mut self, source: &ModifierSource) {
        if let Some(temp) = &self.temp
            && &temp.source == source
        {
            self.temp = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::components::id::ActionId;

    use super::*;

    fn temp_hp(amount: u32) -> TemporaryHitPoints {
        TemporaryHitPoints::new(
            amount,
            &ModifierSource::Action(ActionId::new("nat20_core", "temp_hp_test")),
        )
    }

    #[test]
    fn new_initializes_current_and_max() {
        let hp = HitPoints::new(10);
        assert_eq!(hp.current(), 10);
        assert_eq!(hp.max(), 10);
        assert!(hp.temp().is_none());
    }

    #[test]
    fn with_current_initializes_current_and_max() {
        let hp = HitPoints::with_current(5, 10);
        assert_eq!(hp.current(), 5);
        assert_eq!(hp.max(), 10);
        assert!(hp.temp().is_none());
    }

    #[test]
    fn with_temp_initializes_all_fields() {
        let hp = HitPoints::with_temp(5, 10, temp_hp(7));
        assert_eq!(hp.current(), 5);
        assert_eq!(hp.max(), 10);
        assert_eq!(hp.temp().unwrap().amount(), 7);
    }

    #[test]
    fn damage_reduces_temp_first_then_current() {
        let mut hp = HitPoints::with_temp(10, 10, temp_hp(5));
        hp.damage(3);
        assert_eq!(hp.temp().unwrap().amount(), 2);
        assert_eq!(hp.current(), 10);

        hp.damage(4); // 2 temp left, so 2 temp gone, 2 to current
        assert!(hp.temp().is_none());
        assert_eq!(hp.current(), 8);
    }

    #[test]
    fn damage_does_not_go_below_zero() {
        let mut hp = HitPoints::with_temp(5, 5, temp_hp(3));
        hp.damage(10);
        assert!(hp.temp().is_none());
        assert_eq!(hp.current(), 0);
    }

    #[test]
    fn heal_increases_current_but_not_above_max() {
        let mut hp = HitPoints::new(10);
        hp.damage(5);
        hp.heal(3);
        assert_eq!(hp.current(), 8);

        hp.heal(10);
        assert_eq!(hp.current(), 10);
    }

    #[test]
    fn heal_when_at_max_does_nothing() {
        let mut hp = HitPoints::new(7);
        hp.heal(5);
        assert_eq!(hp.current(), 7);
    }

    #[test]
    fn damage_exact_to_zero_with_temp() {
        let mut hp = HitPoints::with_temp(4, 4, temp_hp(2));
        hp.damage(6);
        assert!(hp.temp().is_none());
        assert_eq!(hp.current(), 0);
    }

    #[test]
    fn set_temp_only_increases_temp() {
        let mut hp = HitPoints::new(10);
        hp.set_temp(temp_hp(5));
        assert_eq!(hp.temp().unwrap().amount(), 5);
        hp.set_temp(temp_hp(3));
        assert_eq!(hp.temp().unwrap().amount(), 5);
        hp.set_temp(temp_hp(8));
        assert_eq!(hp.temp().unwrap().amount(), 8);
    }

    #[test]
    fn clear_temp_sets_temp_to_zero() {
        let mut hp = HitPoints::with_temp(10, 10, temp_hp(7));
        hp.clear_temp(&ModifierSource::Action(ActionId::new(
            "nat20_core",
            "temp_hp_test",
        )));
        assert!(hp.temp().is_none());
    }

    #[test]
    fn clear_temp_with_different_source_does_nothing() {
        let mut hp = HitPoints::with_temp(10, 10, temp_hp(7));
        hp.clear_temp(&ModifierSource::Action(ActionId::new(
            "nat20_core",
            "different_source",
        )));
        assert!(hp.temp().is_some());
    }
}
