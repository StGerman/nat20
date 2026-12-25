//! An effect that compels its creature: on the creature's own turn its decisions are made by
//! the side of whoever laid the effect, within what the effect lets it do. The turn is played
//! by [`crate::systems::compelled`].

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::components::id::{ActionId, EffectId};

/// What holds the creature
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CompelledKind {
    /// Something said to it, which it follows (Command, Suggestion, Dominate Person)
    Word,
    /// Something in its body (the Ghost's Possession)
    Possession,
    /// What a bite has made of it (the lycanthropes' curse)
    Curse,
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
    /// Wherever its driver takes it
    Free,
}

/// What of its own sheet the creature's driver may use, besides walking: weapon and unarmed
/// attacks and whatever else costs nothing it would miss after the turn. Never a spell slot, a
/// limited use, a charge or a thing it carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OwnSheet {
    All,
    /// None that attacks or harms
    NoAttacks,
}

/// What the creature may do on a turn it is driven. It can always end the turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CompelledDefinition {
    pub kind: CompelledKind,
    pub movement: CompelledMovement,
    /// Actions it may take; the ones made for the order are granted by the effect's `actions`.
    /// With no `own_sheet` they are the only ones, and Reactions, which are not of the turn,
    /// stay its own.
    #[serde(default)]
    pub actions: Vec<ActionId>,
    /// What it may do besides, by its own sheet
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_sheet: Option<OwnSheet>,
    /// The hold lasts from turn to turn and is resisted: each of the creature's turns opens
    /// with the save it was laid with, made again, and so does damage it takes. A success ends
    /// the effect. It ends at 0 Hit Points and with the fight too. The effect grants
    /// `action.compelled.resist`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resisted: bool,
}

/// What ended an effect that compels
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompulsionEnd {
    /// The creature made its save against it
    Resisted,
    /// The creature dropped to 0 Hit Points
    ZeroHitPoints,
    /// The fight ended, or the creature left it
    FightOver,
    /// Whoever possessed the creature is dead or gone
    SourceGone,
    /// The side of whoever laid it damaged the creature (Suggestion)
    HurtBySource,
    /// The course the creature was told to follow is run (Suggestion)
    Completed,
    /// Let go for a reason of the caller's
    Released,
    /// Its time or the Concentration on it ran out
    RanOut,
}

/// A curse that shows when its creature would fall in a fight: "If the cursed target drops to 0
/// Hit Points, it instead becomes a Werewolf under the GM's control and has 10 Hit Points". Here
/// it stands up as itself, compelled, once a fight, and the curse ends with the fight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CurseDefinition {
    /// The effect it stands up under, laid by whoever laid the curse, with the curse's save
    pub rises_under: EffectId,
    /// "has 10 Hit Points"
    pub hit_points: u32,
}
