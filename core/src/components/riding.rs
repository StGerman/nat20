//! What a rider and a mount carry while one rides the other. The rules are in
//! [`crate::systems::riding`].

use serde::{Deserialize, Serialize};

use crate::components::id::EntityIdentifier;

/// A creature on the back of another. A component of the rider
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Riding {
    pub mount: EntityIdentifier,
    /// Something has just shaken the rider, who owes the save that keeps them in the saddle
    pub(crate) shaken: bool,
}

/// A mount that had its turn of this round with the rider's. A component of the mount, until its
/// own place in the order has passed
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HadTurnWith {
    pub rider: EntityIdentifier,
}

/// A creature trained to accept a rider. A component of it, from its stat block
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainedMount;

/// Why a rider is off the mount
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DismountReason {
    /// They got off
    Dismounted,
    /// They failed the save, or died in the saddle
    Fell,
    /// Something took them elsewhere: a push, a teleport, a Gelatinous Cube
    TakenAway,
    /// The mount is dead or gone
    MountGone,
}
