use std::{hash::Hash, sync::Arc};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::Display;

use crate::{
    components::{
        actions::{
            action::{
                Action, ActionContext, ActionKind, ActionTimeline, ActionUsabilityFunction,
                TargetUsabilityFunction, TargetingFunction,
            },
            reaction::ReactionTrigger,
        },
        id::{IdProvider, SpellId},
        resource::ResourceAmountMap,
        time::TimeDuration,
    },
    registry::serialize::spell::SpellDefinition,
};

#[derive(Debug, Clone, Copy, Display, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MagicSchool {
    Abjuration,
    Conjuration,
    Divination,
    Enchantment,
    Evocation,
    Illusion,
    Necromancy,
    Transmutation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpellFlag {
    Concentration,
    Verbal,
    Somatic,
    /// The Ritual tag: a caster who has the spell ready can also cast it as a
    /// Ritual out of a fight, spending no spell slot
    Ritual,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(from = "SpellDefinition")]
pub struct Spell {
    id: SpellId,
    base_level: u8,
    school: MagicSchool,
    flags: Vec<SpellFlag>,
    casting_time: Option<TimeDuration>,
    action: Action,
}

impl Spell {
    pub fn new(
        id: SpellId,
        description: String,
        summary: Option<String>,
        base_level: u8,
        school: MagicSchool,
        flags: Vec<SpellFlag>,
        kind: ActionKind,
        contexts: Vec<ActionContext>,
        resource_cost: ResourceAmountMap,
        targeting: Arc<TargetingFunction>,
        reaction_trigger: Option<ReactionTrigger>,
        timeline: ActionTimeline,
        usability: Option<Arc<ActionUsabilityFunction>>,
        target_usability: Option<Arc<TargetUsabilityFunction>>,
    ) -> Self {
        let action_id = id.clone().into();

        Self {
            id,
            school,
            base_level,
            flags,
            casting_time: None,
            action: Action {
                id: action_id,
                description,
                summary,
                kind,
                resource_cost,
                targeting,
                cooldown: None,
                contexts,
                reaction_trigger,
                timeline,
                usability,
                target_usability,
                charge: None,
                item_charges: None,
                item_uses: None,
                destroys_item: false,
            },
        }
    }

    pub fn id(&self) -> &SpellId {
        &self.id
    }

    pub fn base_level(&self) -> u8 {
        self.base_level
    }

    pub fn is_cantrip(&self) -> bool {
        self.base_level() == 0
    }

    /// Has the Ritual tag
    pub fn is_ritual(&self) -> bool {
        self.flags.contains(&SpellFlag::Ritual)
    }

    pub fn school(&self) -> MagicSchool {
        self.school
    }

    pub fn action(&self) -> &Action {
        &self.action
    }

    pub fn flags(&self) -> &Vec<SpellFlag> {
        &self.flags
    }

    /// A casting time far longer than a turn, an hour for Find Familiar: such a spell isn't cast
    /// in a fight. Its time passes as a rest's does, by whoever runs the engine
    pub fn with_casting_time(mut self, casting_time: Option<TimeDuration>) -> Self {
        self.casting_time = casting_time;
        self
    }

    pub fn casting_time(&self) -> Option<TimeDuration> {
        self.casting_time
    }

    pub fn has_flag(&self, flag: SpellFlag) -> bool {
        self.flags.contains(&flag)
    }
}

impl IdProvider for Spell {
    type Id = SpellId;

    fn id(&self) -> &Self::Id {
        &self.id
    }
}
