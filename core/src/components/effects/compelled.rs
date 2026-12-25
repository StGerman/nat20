//! An effect that compels its creature: on the creature's own turn its decisions are made by
//! the side of whoever laid the effect, within what the effect lets it do. The turn is played
//! by [`crate::systems::compelled`].

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::components::id::ActionId;

/// What holds the creature
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CompelledKind {
    /// An order spoken to it, which it follows (Command)
    Word,
}

/// Which way the creature may walk on a turn it is driven
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CompelledMovement {
    /// It doesn't move, not even to stand up
    None,
    /// Toward whoever laid the effect, by the shortest route, no nearer than 5 feet
    TowardSource,
    /// Away from whoever laid the effect
    AwayFromSource,
}

/// What the creature may do on a turn it is driven. It can always end the turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CompelledDefinition {
    pub kind: CompelledKind,
    pub movement: CompelledMovement,
    /// The only actions it may take; the ones made for the order are granted by the effect's
    /// `actions`. Reactions are not of the turn and stay its own.
    #[serde(default)]
    pub actions: Vec<ActionId>,
}
