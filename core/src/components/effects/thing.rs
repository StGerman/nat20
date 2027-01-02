//! An effect that is a thing with a place on the map: Spiritual Weapon's floating force, a
//! Flaming Sphere, a quill hurled at somebody. It is no creature: it has no Hit Points and no
//! turn, and nothing targets it. Its rules are in [`crate::systems::things`].

use parry3d::na::Point3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::components::{
    id::{ActionId, EntityIdentifier, ItemId},
    vision::LightRadius,
};

/// What a thing with a place does. Every distance to it is measured from its side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ThingDefinition {
    /// How wide it is ("a 5-foot-diameter sphere of fire"); 0 for what takes no room
    #[serde(default)]
    pub diameter_feet: u32,
    /// The action its owner moves it with
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_by: Option<ThingMove>,
    /// What it does to a creature that ends its turn near it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_turn_end: Option<ThingTurnEnd>,
    /// It goes after the creature it was set on, by itself
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hunts: Option<ThingHunt>,
    /// The light it sheds
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<LightRadius>,
}

/// An action that moves the thing first, and does the rest only if the thing gets there
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ThingMove {
    pub action: ActionId,
    /// How far it goes at a time
    pub feet: u32,
    /// It stops this near the creature it is sent at: 5 for a weapon that strikes from there,
    /// 0 for a sphere that rolls into its space
    pub stops_within_feet: u32,
}

/// A save a creature makes as it ends its turn near the thing ("Any creature that ends its turn
/// within 5 feet of the sphere makes a Dexterity saving throw")
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ThingTurnEnd {
    pub within_feet: u32,
    /// Made by the thing's owner, for nothing, at the level the spell was cast
    pub action: ActionId,
}

/// An attack the thing makes by itself at the end of each of its owner's turns
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ThingHunt {
    pub action: ActionId,
    /// Its magic is lost when it attacks with a natural 1
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost_on_1: Option<ThingLost>,
}

/// An item that is another once its magic is gone
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ThingLost {
    pub item: ItemId,
    /// What is left of it
    pub becomes: ItemId,
}

/// Where a thing is, kept on the effect that put it there
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Thing {
    pub at: Point3<f32>,
    /// The creature it was aimed at as it appeared
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_on: Option<EntityIdentifier>,
}
