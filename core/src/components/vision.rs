//! Light and sight (SRD 5.2.1, "Vision and Light"): how bright a place is, the light a
//! creature carries, and how far its Darkvision reaches.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::Display;

use crate::components::modifier::ModifierSource;

/// How brightly lit a place is, darkest first
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Display,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum LightLevel {
    /// Heavily Obscured: a creature trying to see something there has the Blinded condition
    Darkness,
    /// Lightly Obscured: Disadvantage on Wisdom (Perception) checks to see something there
    Dim,
    /// Normal illumination
    #[default]
    Bright,
}

impl LightLevel {
    /// One step brighter, as Darkvision sees: Darkness as Dim, Dim as Bright
    pub fn one_step_brighter(self) -> Self {
        match self {
            LightLevel::Darkness => LightLevel::Dim,
            LightLevel::Dim | LightLevel::Bright => LightLevel::Bright,
        }
    }
}

/// The light a source casts: Bright Light within `bright_feet`, and Dim Light for
/// `dim_feet` beyond that (a Torch is 20 and 20)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LightRadius {
    pub bright_feet: u32,
    pub dim_feet: u32,
    /// Within this many feet the light is one step brighter than it would be
    /// without this source, Darkness as Dim and Dim as Bright (the A5E
    /// Luminescent Gum: "Any darkness within a range of 120 feet becomes dim
    /// light, and any dim light within the same range becomes bright light")
    #[serde(default, skip_serializing_if = "is_zero")]
    pub raise_feet: u32,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

impl LightRadius {
    /// The light this source casts at `feet` from it, if any
    pub fn light_at(&self, feet: f32) -> Option<LightLevel> {
        if self.bright_feet == 0 && self.dim_feet == 0 {
            None
        } else if feet <= self.bright_feet as f32 {
            Some(LightLevel::Bright)
        } else if feet <= (self.bright_feet + self.dim_feet) as f32 {
            Some(LightLevel::Dim)
        } else {
            None
        }
    }
}

/// Light a creature casts around itself, one entry per effect (a lit Torch or Lamp)
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LightSources {
    sources: Vec<(ModifierSource, LightRadius)>,
}

impl LightSources {
    pub fn add(&mut self, source: ModifierSource, radius: LightRadius) {
        self.sources.push((source, radius));
    }

    /// Drops one entry from `source` (one effect instance ends, the others stay)
    pub fn remove(&mut self, source: &ModifierSource) {
        if let Some(index) = self.sources.iter().position(|(s, _)| s == source) {
            self.sources.remove(index);
        }
    }

    /// The brightest light any source casts at `feet` from the creature
    pub fn light_at(&self, feet: f32) -> Option<LightLevel> {
        self.sources
            .iter()
            .filter_map(|(_, radius)| radius.light_at(feet))
            .max()
    }

    /// Whether a source raises the light one step at `feet` from the creature
    pub fn raises_at(&self, feet: f32) -> bool {
        self.sources
            .iter()
            .any(|(_, radius)| feet <= radius.raise_feet as f32)
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    /// Whether `source` casts any light here
    pub fn contains(&self, source: &ModifierSource) -> bool {
        self.sources.iter().any(|(s, _)| s == source)
    }
}

/// Darkvision ranges, one entry per effect instance; the longest counts
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Darkvision {
    ranges: Vec<(ModifierSource, u32)>,
}

impl Darkvision {
    pub fn add(&mut self, source: ModifierSource, feet: u32) {
        self.ranges.push((source, feet));
    }

    /// Drops one entry from `source` (one effect instance ends, the others stay)
    pub fn remove(&mut self, source: &ModifierSource) {
        if let Some(index) = self.ranges.iter().position(|(s, _)| s == source) {
            self.ranges.remove(index);
        }
    }

    /// The longest range in feet, 0 with none
    pub fn range_feet(&self) -> u32 {
        self.ranges.iter().map(|(_, feet)| *feet).max().unwrap_or(0)
    }
}
