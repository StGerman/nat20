use std::collections::HashSet;

use hecs::{Entity, World};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::components::{actions::targeting::EntityFilter, d20::D20CheckResult};

pub type EncounterId = Uuid;

/// Represents a turn-based combat encounter. Primarily responsible for tracking
/// the turn order and round number
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Encounter {
    id: EncounterId,
    participants: HashSet<Entity>,
    round: usize,
    turn_index: usize,
    initiative_order: Vec<(Entity, D20CheckResult)>,
    /// Who has ended a turn in this fight
    #[serde(default)]
    acted: HashSet<Entity>,
    /// Who has ended its turn while a reaction to what that set off is still to be answered
    #[serde(default)]
    ending: Option<Entity>,
}

impl Encounter {
    pub fn new(
        id: EncounterId,
        participants: HashSet<Entity>,
        initiative_order: Vec<(Entity, D20CheckResult)>,
    ) -> Self {
        Self {
            id,
            participants,
            round: 1,
            turn_index: 0,
            initiative_order,
            acted: HashSet::new(),
            ending: None,
        }
    }

    pub fn id(&self) -> &EncounterId {
        &self.id
    }

    pub fn initiative_order(&self) -> &Vec<(Entity, D20CheckResult)> {
        &self.initiative_order
    }

    pub fn current_entity(&self) -> Entity {
        let (idx, _) = self.initiative_order[self.turn_index];
        idx
    }

    pub fn participants(&self, world: &World, filters: &[EntityFilter]) -> Vec<Entity> {
        self.participants
            .iter()
            .filter(|entity| {
                filters
                    .iter()
                    .all(|filter| filter.matches(world, **entity, None))
            })
            .cloned()
            .collect()
    }

    pub fn next_in_initiative(&self, entity: Entity) -> Option<Entity> {
        let index = self
            .initiative_order
            .iter()
            .position(|(e, _)| *e == entity)?;
        let (next, _) = self.initiative_order[(index + 1) % self.initiative_order.len()];
        (next != entity).then_some(next)
    }

    pub fn is_empty(&self) -> bool {
        self.participants.is_empty()
    }

    pub fn round(&self) -> usize {
        self.round
    }

    /// Whether `entity` is taking its first turn since it rolled Initiative for this fight
    pub fn is_first_turn_of(&self, entity: Entity) -> bool {
        self.current_entity() == entity && !self.acted.contains(&entity)
    }

    /// Whether the turn is over but for the reactions to its end
    pub fn is_turn_ending(&self) -> bool {
        self.ending == Some(self.current_entity())
    }

    pub(crate) fn mark_turn_ending(&mut self) {
        self.ending = Some(self.current_entity());
    }

    /// Returns true if this was the last turn of the round
    pub(crate) fn advance_turn(&mut self) -> bool {
        self.acted.insert(self.current_entity());
        self.ending = None;
        self.turn_index = (self.turn_index + 1) % self.participants.len();
        let new_round = self.turn_index == 0;
        if new_round {
            self.round += 1;
        }
        new_round
    }

    /// Adds a creature that joins the fight after it started, with its Initiative `roll`. It
    /// takes its turn at its place in the order: later this round if its count hasn't come up
    /// yet, otherwise from the next round. On a tie it goes after the creatures already in the
    /// order.
    pub(crate) fn add_participant(&mut self, entity: Entity, roll: D20CheckResult) {
        if !self.participants.insert(entity) {
            return;
        }
        let index = self
            .initiative_order
            .iter()
            .position(|(_, other)| other.total() < roll.total())
            .unwrap_or(self.initiative_order.len());
        if index <= self.turn_index {
            self.turn_index += 1;
        }
        self.initiative_order.insert(index, (entity, roll));
    }

    /// Adds a creature that takes its turn right after `leader`, on the leader's Initiative and
    /// with no roll of its own. Nothing happens if `leader` isn't in the order
    pub(crate) fn add_participant_after(&mut self, entity: Entity, leader: Entity) {
        if self.participants.contains(&entity) {
            return;
        }
        let Some(index) = put_after(&mut self.initiative_order, entity, leader) else {
            return;
        };
        self.participants.insert(entity);
        if index <= self.turn_index {
            self.turn_index += 1;
        }
    }

    /// The turn stays with whoever has it, so if that's the entity being
    /// removed, move the turn on first
    pub(crate) fn remove_participant(&mut self, entity: Entity) {
        let current_entity = self.current_entity();
        self.participants.remove(&entity);
        self.acted.remove(&entity);
        self.initiative_order.retain(|(e, _)| *e != entity);
        self.turn_index = self
            .initiative_order
            .iter()
            .position(|(e, _)| *e == current_entity)
            .unwrap_or(0);
    }
}

/// Puts `entity` in the order right after `leader`, with the leader's roll, and says where. `None`
/// if `leader` isn't in it
pub(crate) fn put_after(
    order: &mut Vec<(Entity, D20CheckResult)>,
    entity: Entity,
    leader: Entity,
) -> Option<usize> {
    let place = order.iter().position(|(other, _)| *other == leader)?;
    let roll = order[place].1.clone();
    order.insert(place + 1, (entity, roll));
    Some(place + 1)
}
