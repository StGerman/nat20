//! What a creature called to somebody's side carries: who called it, with what, on which terms,
//! and what it was told last. The rules are in [`crate::systems::called`].

use parry3d::na::Point3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::components::{
    health::hit_points::HitPoints,
    id::{ActionId, EffectId, EntityIdentifier, ItemId, MonsterId},
    modifier::ModifierSource,
    resource::ResourceAmountMap,
    time::TimeDuration,
};

/// A creature somebody called, or swayed to answer to them
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Called {
    /// Whoever it answers to. They can be gone from the world
    pub caller: EntityIdentifier,
    /// The spell, feature or item that called it
    pub source: ModifierSource,
    pub terms: CallTerms,
    /// Whether it was in the world before, so that the end of the call lets it go and doesn't
    /// take it out of the world
    pub swayed: bool,
    /// The stat block it came by; `None` for one that was there before
    pub monster: Option<MonsterId>,
    /// The time it has left, when its terms count any
    pub(crate) left: Option<TimeDuration>,
    /// What it was told last, while that stands
    pub(crate) order: Option<Order>,
    /// Whether what it does now is on its caller's order
    pub(crate) on_order: bool,
    /// Who attacked it since the end of its last turn, the first one first
    pub(crate) attacked_by: Vec<EntityIdentifier>,
    /// Who attacked its caller in that time, when it protects them
    #[serde(default)]
    pub(crate) caller_attacked_by: Vec<EntityIdentifier>,
    /// The gear of its stat block, which goes with it
    pub(crate) came_with: Vec<ItemId>,
    /// Why it is over, when it is and the creature is still there
    pub(crate) ending: Option<CalledEnd>,
}

impl Called {
    pub fn order(&self) -> Option<&Order> {
        self.order.as_ref()
    }

    pub fn time_left(&self) -> Option<TimeDuration> {
        self.left
    }
}

/// A familiar sent away for a while: "you can temporarily dismiss the familiar to a pocket
/// dimension". A component of its caller
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pocketed {
    pub monster: MonsterId,
    pub source: ModifierSource,
    pub terms: CallTerms,
    pub hit_points: HitPoints,
}

/// What an action's payload calls: a creature to the side of the action's maker. It appears where
/// the action is aimed, by the corpse the action is aimed at, or else by its maker
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Summon {
    /// The stat block it comes by. Left out: the familiar its maker has in its pocket
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monster: Option<MonsterId>,
    /// How far from its maker it may appear
    pub within_feet: u32,
    /// A familiar out of its pocket keeps the terms it came on
    #[serde(default)]
    pub terms: CallTerms,
    /// It comes against its maker and answers to nobody: of the side its stat block says, with
    /// an Initiative of its own (the A5E Seeds of Necessity's "hostile awakened tree")
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hostile: bool,
    /// Its Hit Points, when they aren't its stat block's
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_points: Option<SummonHitPoints>,
    /// An effect of the spell on the creature, for as long as it is there: the numbers it has
    /// from its caller and from the level of the spell, and what it can do by them
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lays: Option<EffectId>,
}

/// "HP 5 + 10 per spell level"
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SummonHitPoints {
    pub base: u32,
    pub per_spell_level: u32,
}

/// What the spell, feature or item that calls a creature says of it
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct CallTerms {
    pub initiative: CalledInitiative,
    pub lasts: CallDuration,
    /// What it does on a turn with no order
    pub idle: IdleConduct,
    /// How far off its caller can tell it what to do, in feet. `None`: at any distance
    pub order_within_feet: Option<f32>,
    /// What telling it costs the caller in a fight. Empty: nothing
    pub order_cost: ResourceAmountMap,
    /// Whether an order is for its next turn only
    pub order_for_one_turn: bool,
    /// Whether it can attack at all. A familiar can't
    pub attacks: bool,
    /// How its caller sends it away. `None`: they can't
    pub dismissal: Option<Dismissal>,
    /// Whether it goes when its caller dies
    pub ends_with_caller: bool,
    /// Whether another call of the same kind by the same caller sends it away
    pub one_at_a_time: bool,
    /// Whether it stays when its time is up, and turns on everybody ("At the end of this
    /// duration, the zombie becomes hostile to all living creatures")
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub turns_hostile: bool,
    /// Whether it takes the part of its caller while they are Incapacitated, and strikes at whoever
    /// attacked them ("acts independently, focusing on protecting you")
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub protects_caller: bool,
    /// How near its caller it has to be to regain the Hit Points they regain from a spell, in
    /// feet. `None`: it never does
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shares_healing_within_feet: Option<f32>,
    /// The action it takes when its caller has it use its power
    #[serde(skip_serializing_if = "Option::is_none")]
    pub power: Option<ActionId>,
    /// Whether it is a familiar ([`crate::systems::called::familiar`]): its caller has one, which
    /// another call gives a new form, and sending it away puts it in its pocket
    pub familiar: bool,
    /// Whether it is the item that called it, in another shape
    /// ([`crate::systems::called::item_form`])
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemForm>,
}

/// An item that becomes the creature it calls and is an item again when that is over ("At the
/// end of the duration, the creature reverts to its figurine form")
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ItemForm {
    /// The effect on its caller while it is a creature: what else they can do with it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meanwhile: Option<EffectId>,
    /// The effect on its caller once it is an item again. While anybody has it, the item can't
    /// become the creature
    pub rests: EffectId,
    /// How long that is
    pub rests_for: TimeDuration,
    /// "If the snake is reduced to 0 Hit Points ... the staff then shatters and is destroyed"
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shatters: bool,
}

impl Default for CallTerms {
    /// It acts right after its caller, guards them, heeds every order for free, and stays until
    /// it is dismissed for nothing
    fn default() -> Self {
        Self {
            initiative: CalledInitiative::AfterCaller,
            lasts: CallDuration::UntilDismissed,
            idle: IdleConduct::Guard,
            order_within_feet: None,
            order_cost: ResourceAmountMap::new(),
            order_for_one_turn: false,
            attacks: true,
            dismissal: Some(Dismissal::default()),
            ends_with_caller: false,
            one_at_a_time: false,
            turns_hostile: false,
            protects_caller: false,
            shares_healing_within_feet: None,
            power: None,
            familiar: false,
            item: None,
        }
    }
}

/// When a called creature takes its turn
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CalledInitiative {
    /// "It shares your Initiative count, but it takes its turn immediately after yours"
    AfterCaller,
    /// "It rolls its own Initiative"
    Own,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CallDuration {
    UntilDismissed,
    For(TimeDuration),
    UntilDawn,
    /// Until its caller finishes a Long Rest
    UntilLongRest,
}

/// What a called creature does on a turn nobody told it anything for
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum IdleConduct {
    /// "It acts in accordance with its nature": it fights its caller's enemies as it would its
    /// own
    Nature,
    /// It goes to its caller's side and defends itself there: it strikes back at whoever
    /// attacked it, if they are in reach, and otherwise takes the Dodge action
    Guard,
}

/// What sending a called creature away asks of its caller
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Dismissal {
    /// In a fight. Empty: nothing
    pub cost: ResourceAmountMap,
    /// How near the creature has to be, in feet. `None`: at any distance
    pub within_feet: Option<f32>,
}

/// What a called creature was told to do. It stands until another is given, until what it is
/// about is down or gone, or until its caller is Incapacitated or dead
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    /// Attack that enemy, or with none named any it likes
    Attack { target: Option<EntityIdentifier> },
    /// Take the Help action against that enemy, and come back if nobody can make it pay for
    /// leaving
    Help { against: EntityIdentifier },
    /// Go there, and wait
    Go { to: Destination },
    /// Come to its caller's side and guard them
    Heel,
    /// Use the power it has of its own on that creature or that spot, once
    Power { at: Destination },
    /// Spend its next turn on this, in the caller's own words. Nothing here reads them: whoever
    /// plays that turn does ([`crate::systems::called::words`])
    Words { words: String },
}

/// Why an order is over, when it is neither done nor replaced by another
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderEnd {
    /// It could not be done: whoever played the creature's turn let it go, or the fight was over
    /// before that turn came
    Undone,
    /// Whoever it was about is down or gone
    ObjectGone,
    /// Its caller is Incapacitated or dead
    CallerDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Destination {
    Creature(EntityIdentifier),
    Spot(Point3<f32>),
}

/// Why a called creature answers to its caller no longer
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalledEnd {
    /// It dropped to 0 Hit Points
    Killed,
    /// Its caller sent it away, a familiar into its pocket
    Dismissed,
    /// Its time was up
    RanOut,
    /// Its caller called another in its stead
    Replaced,
    /// Its caller gave it another form, which is a creature of its own
    NewForm,
    /// Its caller died, and it goes with them
    CallerDied,
    /// Its caller finished a Long Rest
    Rest,
    /// It was there before, and goes its own way
    LetGo,
    /// Its caller's Concentration on it ended
    Concentration,
    /// Its time was up and it stays, hostile to everybody
    TurnedHostile,
}
