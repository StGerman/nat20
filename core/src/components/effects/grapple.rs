//! What a grapple keeps on the Grappled condition it lays (SRD 5.2.1, Rules
//! Glossary > Grappling): "A Grappled creature can use its action to make a
//! Strength (Athletics) or Dexterity (Acrobatics) check against the grapple's
//! escape DC, ending the condition on itself on a success. The condition also
//! ends if the grappler has the Incapacitated condition or if the distance
//! between the Grappled target and the grappler exceeds the grapple's range."
//!
//! The grappler is the Grappled instance's applier. A stat block states the rest:
//! the Giant Crab's Claw "has the Grappled condition (escape DC 11) from one of
//! two claws". Dragging the held (Movable) and release at will are not modelled.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::components::id::EffectId;

/// The facts of one grapple, carried by the Grappled effect instance it lays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GrappleTemplate {
    /// The escape DC the stat block states, e.g. 11 for the Giant Crab's Claw. Left out, it is the
    /// DC of the save the grapple was laid by (a hero's Grapple)
    #[serde(default)]
    pub escape_dc: u8,
    /// The grapple's range in feet: it ends once the grappler and the held
    /// creature are farther apart than this. 5 unless the block states a reach
    #[serde(default = "default_range_feet")]
    pub range_feet: u16,
    /// How many creatures this source holds at once, one unless the block says
    /// otherwise (the Giant Crab's two claws). At that number the source can
    /// target only a creature it already holds
    #[serde(default = "default_holds")]
    pub holds: u8,
    /// Effects the block ties to the grapple (the Crocodile's Restrained): they
    /// start with it and end with it
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tied: Vec<EffectId>,
    /// When true, ability checks made to escape this grapple have Disadvantage
    /// (the Mimic's Pseudopod and Adhesive: "Ability checks made to escape this
    /// grapple have Disadvantage")
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub escape_disadvantage: bool,
}

fn default_range_feet() -> u16 {
    5
}

fn default_holds() -> u8 {
    1
}
