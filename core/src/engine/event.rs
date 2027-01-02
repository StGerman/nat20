use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use hecs::Entity;
use parry3d::na::Point3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::EnumDiscriminants;
use uuid::Uuid;

use crate::{
    components::{
        ability::Ability,
        actions::action::{ActionResult, ActionResultComponent},
        called::{CalledEnd, Order, OrderEnd},
        d20::{D20CheckDC, D20CheckResult},
        damage::DamageRollResult,
        dice::DiceSetResult,
        effects::{compelled::CompulsionEnd, effect::EffectInstanceId},
        health::life_state::LifeState,
        id::{ActionId, EffectId, EntityIdentifier, ItemId},
        items::attunement::AttunementEnd,
        modifier::ModifierSource,
        riding::DismountReason,
        spells::concentration::ConcentrationInstance,
        time::TurnBoundary,
    },
    engine::{
        action_prompt::{ActionData, ActionExecutionInstanceId},
        encounter::EncounterId,
        engine_state::EngineState,
    },
    systems::time::RestKind,
};

pub type EventId = Uuid;

/// The next `Event::seq` to hand out. Process-wide, like the registries, so that events pushed
/// to an encounter's log and to the global log share one order.
static NEXT_EVENT_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub id: EventId,
    /// When the event was pushed to a log, counted across every log in the process: sorting the
    /// events of several logs by `seq` gives the order they happened in. 0 until it is pushed.
    pub seq: u64,
    pub kind: EventKind,
    /// Where the event happened (e.g. global or within a specific encounter)
    pub scope: EventScope,
    pub response_to: Option<EventId>,
    pub parent: Option<EventId>,
    pub children: Vec<EventId>,
}

impl Event {
    pub fn new(kind: EventKind) -> Self {
        Self {
            id: Uuid::new_v4(),
            seq: 0,
            kind,
            scope: EventScope::default(),
            response_to: None,
            parent: None,
            children: Vec::new(),
        }
    }

    pub fn as_response_to(mut self, event_id: EventId) -> Self {
        self.response_to = Some(event_id);
        self
    }

    pub fn with_parent(mut self, parent_id: Option<&EventId>) -> Self {
        self.parent = parent_id.copied();
        self
    }

    pub fn with_scope(mut self, scope: EventScope) -> Self {
        self.scope = scope;
        self
    }

    pub fn encounter_event(encounter_event: EncounterEvent) -> Self {
        Self::new(EventKind::Encounter(encounter_event))
    }

    pub fn actor(&self) -> Option<Entity> {
        match &self.kind {
            EventKind::ActionRequested { action } => Some(action.actor.id()),
            EventKind::ActionResult { actor, result, .. } => {
                if let Some(actor) = actor {
                    Some(actor.id())
                } else {
                    Some(result.target.id())
                }
            }
            EventKind::LifeStateChanged { entity, actor, .. } => {
                if let Some(actor) = actor {
                    Some(actor.id())
                } else {
                    Some(entity.id())
                }
            }
            EventKind::AbilityScoreDecreased { entity, actor, .. }
            | EventKind::HitPointMaximumDecreased { entity, actor, .. } => {
                Some(actor.as_ref().unwrap_or(entity).id())
            }
            EventKind::ExperienceGained { entity, .. } => Some(entity.id()),
            EventKind::RechargeRolled { entity, .. } => Some(entity.id()),
            EventKind::HitPointsLost { entity, .. } => Some(entity.id()),
            EventKind::CompulsionEnded { entity, .. } => Some(entity.id()),
            EventKind::CreatureCalled { entity, .. } => Some(entity.id()),
            EventKind::OrderGiven { entity, .. } => Some(entity.id()),
            EventKind::OrderOver { entity, .. } => Some(entity.id()),
            EventKind::CalledGone { entity, .. } => Some(entity.id()),
            EventKind::CreatureSplit { entity, .. } => Some(entity.id()),
            EventKind::Mounted { rider, .. } | EventKind::Dismounted { rider, .. } => {
                Some(rider.id())
            }
            EventKind::ThingMoved { owner, .. } => Some(owner.id()),
            EventKind::ThingGone { owner, .. } => Some(owner.id()),
            EventKind::ConditionImmune { by, .. } => Some(by.id()),
            EventKind::D20CheckPerformed { actor, .. } => Some(actor.id()),
            EventKind::D20CheckResolved { actor, .. } => Some(actor.id()),
            EventKind::DamageRollPerformed { actor, .. } => Some(actor.id()),
            EventKind::DamageRollResolved { actor, .. } => Some(actor.id()),
            EventKind::Encounter(_) => None,
            EventKind::TurnBoundary { entity, .. } => Some(entity.id()),
            // TODO: Same problem as ReactionTriggered
            EventKind::RestStarted { participants, .. } => Some(participants.first()?.id()),
            EventKind::RestFinished { participants, .. } => Some(participants.first()?.id()),
            EventKind::LostConcentration { entity, .. } => Some(entity.id()),
            EventKind::MovingOutOfReach { mover, .. } => Some(mover.id()),
            EventKind::EquipmentChanged { entity, .. } => Some(entity.id()),
            EventKind::ItemPickedUp { entity, .. } => Some(entity.id()),
            EventKind::AttunementChanged { entity, .. } => Some(entity.id()),
            EventKind::ChargesSpent { entity, .. } => Some(entity.id()),
            EventKind::ChargesRegained { .. } => None,
            EventKind::LastChargeRolled { entity, .. }
            | EventKind::ItemUsesRolled { entity, .. }
            | EventKind::ItemWorn { entity, .. }
            | EventKind::ItemMended { entity, .. } => Some(entity.id()),
        }
    }

    pub fn action_result_event(target: EntityIdentifier, result: ActionResultComponent) -> Event {
        Event::new(EventKind::ActionResult {
            result: ActionResult {
                target,
                components: vec![result],
            },
            actor: None,
            action: None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, EnumDiscriminants)]
#[strum_discriminants(
    name(EventKindTag),
    derive(Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema),
    serde(rename_all = "snake_case")
)]
pub enum EventKind {
    /// An entity has declared they want to take an action. The engine can then
    /// validate that the entity can perform the action and either approve or
    /// deny it. Other entities might also react to the request, e.g. if someone
    /// is casting a spell, another entity might use their reaction to Counterspell
    /// the action.
    ActionRequested {
        action: ActionData,
    },
    /// The result of performing an action.
    /// Despite the name it can also be used outside of actions.
    /// TODO: Maybe a better name then?
    ActionResult {
        result: ActionResult,
        actor: Option<EntityIdentifier>,
        action: Option<ActionId>,
    },
    Encounter(EncounterEvent),

    LifeStateChanged {
        entity: EntityIdentifier,
        new_state: LifeState,
        /// The entity that caused the change, if any
        actor: Option<EntityIdentifier>,
    },
    /// A rider decreased a creature's ability score by a roll (the Shadow's
    /// Draining Swipe: "the target's Strength score decreases by 1d4").
    AbilityScoreDecreased {
        entity: EntityIdentifier,
        ability: Ability,
        /// The roll; the score drops by its total, but not below 0
        roll: DiceSetResult,
        /// The score after the decrease
        score: i32,
        /// The entity whose attack caused the decrease
        actor: Option<EntityIdentifier>,
    },
    /// A rider decreased a creature's Hit Point maximum (the Specter's Life Drain:
    /// "its Hit Point maximum decreases by an amount equal to the damage taken").
    HitPointMaximumDecreased {
        entity: EntityIdentifier,
        amount: u32,
        /// The maximum after the decrease
        max: u32,
        /// The entity whose attack caused the decrease
        actor: Option<EntityIdentifier>,
        /// The roll the decrease came from, so a log can cite it (the Death Dog's
        /// 1d10); `None` when it follows an amount already logged (the Specter's
        /// Life Drain decreases it by the damage taken)
        roll: Option<DiceSetResult>,
    },
    /// A creature lost Hit Points, not to damage (the infernal wound: "the target
    /// loses 5 (1d10) Hit Points at the start of each of its turns"): no
    /// resistance or Temporary Hit Points met it.
    HitPointsLost {
        entity: EntityIdentifier,
        /// The Hit Points lost, never more than it had
        amount: u32,
        /// Its Hit Points after the loss
        current: u32,
        /// The roll the loss came from (the wound's 1d10), so a log can cite it;
        /// `None` for a loss no die set (the Sea Hag's Death Glare drops a creature
        /// to 0)
        roll: Option<DiceSetResult>,
    },
    /// An effect that compelled the creature is over
    /// ([`crate::systems::compelled`]).
    CompulsionEnded {
        entity: EntityIdentifier,
        effect: EffectId,
        /// Who laid it, if they are still in the world
        by: Option<EntityIdentifier>,
        reason: CompulsionEnd,
    },
    /// Somebody called the creature, or swayed it to answer to them
    /// ([`crate::systems::called`]).
    CreatureCalled {
        entity: EntityIdentifier,
        caller: EntityIdentifier,
        /// The spell, feature or item that did it
        source: ModifierSource,
    },
    /// A caller told a creature that answers to them what to do
    OrderGiven {
        entity: EntityIdentifier,
        caller: EntityIdentifier,
        order: Order,
    },
    /// What a called creature was told stands no longer, and it was not done. An order that is
    /// carried out, or that another takes the place of, ends without a word
    OrderOver {
        entity: EntityIdentifier,
        caller: EntityIdentifier,
        order: Order,
        reason: OrderEnd,
    },
    /// A creature answers to its caller no longer. Logged once, while it is still in the world
    CalledGone {
        entity: EntityIdentifier,
        caller: EntityIdentifier,
        source: ModifierSource,
        reason: CalledEnd,
    },
    /// The rider is on the mount's back ([`crate::systems::riding`])
    Mounted {
        rider: EntityIdentifier,
        mount: EntityIdentifier,
    },
    /// The rider is off it. The mount can be gone from the world
    Dismounted {
        rider: EntityIdentifier,
        mount: EntityIdentifier,
        reason: DismountReason,
    },
    /// The creature splits into new ones ([`crate::systems::split`]). Logged while it is still in
    /// the world, and the last of it: nobody has defeated it
    CreatureSplit {
        entity: EntityIdentifier,
        /// The one that stands where it stood first
        into: Vec<EntityIdentifier>,
    },
    /// A thing with a place came into the world, or went to another
    /// ([`crate::systems::things`]).
    ThingMoved {
        /// Whose it is
        owner: EntityIdentifier,
        /// The effect on its owner that is the thing
        thing: EffectId,
        instance: EffectInstanceId,
        /// Where it was; `None` as it appears
        from: Option<Point3<f32>>,
        to: Point3<f32>,
    },
    /// A thing with a place is gone
    ThingGone {
        owner: EntityIdentifier,
        thing: EffectId,
        instance: EffectInstanceId,
        /// Where it was
        at: Point3<f32>,
        reason: CalledEnd,
    },
    /// An immunity kept a condition off a creature that somebody else tried to lay on it: the
    /// creature's own, or one an effect on it gives
    ConditionImmune {
        entity: EntityIdentifier,
        /// The condition that did not take hold
        condition: EffectId,
        /// Who tried
        by: EntityIdentifier,
    },
    /// The 1d6 a Recharge X–Y action rolls at the start of its owner's turn while it
    /// is spent (SRD 5.2.1, Parts of a Stat Block, Recharge X–Y). On `min` or more the
    /// action is back (`recharged`); below it, it stays spent until the next turn.
    RechargeRolled {
        entity: EntityIdentifier,
        action: ActionId,
        roll: DiceSetResult,
        /// X: the lowest roll that recharges the action
        min: u8,
        recharged: bool,
    },
    /// Emitted as a child of whatever granted the experience (for now always the
    /// `LifeStateChanged` of a defeated creature).
    // TODO: Experience can come from more than defeating creatures, so this probably
    // needs a more general `ExperienceSource`.
    ExperienceGained {
        entity: EntityIdentifier,
        amount: u32,
    },
    /// The initial D20 roll which can be reacted to, e.g. with the Lucky feat.
    D20CheckPerformed {
        actor: EntityIdentifier,
        result: D20CheckResult,
        dc: D20CheckDC,
    },
    /// The final result of a D20 check after reactions have been applied.
    D20CheckResolved {
        actor: EntityIdentifier,
        result: D20CheckResult,
        dc: D20CheckDC,
    },
    DamageRollPerformed {
        actor: EntityIdentifier,
        result: DamageRollResult,
    },
    DamageRollResolved {
        actor: EntityIdentifier,
        result: DamageRollResult,
    },

    TurnBoundary {
        entity: EntityIdentifier,
        boundary: TurnBoundary,
    },

    RestStarted {
        kind: RestKind,
        participants: Vec<EntityIdentifier>,
    },
    RestFinished {
        kind: RestKind,
        participants: Vec<EntityIdentifier>,
    },

    LostConcentration {
        entity: EntityIdentifier,
        instances: Vec<ConcentrationInstance>,
    },

    MovingOutOfReach {
        mover: EntityIdentifier,
        entity: EntityIdentifier,
    },

    EquipmentChanged {
        entity: EntityIdentifier,
        item: ItemId,
        equipped: bool,
    },

    ItemPickedUp {
        entity: EntityIdentifier,
        item: ItemId,
    },

    /// A creature attuned to an item, or its attunement ended
    AttunementChanged {
        entity: EntityIdentifier,
        item: ItemId,
        attuned: bool,
        /// Why it ended, when it did
        ended: Option<AttunementEnd>,
    },

    /// An item's action spent its charges
    ChargesSpent {
        entity: EntityIdentifier,
        item: ItemId,
        spent: u32,
        /// How many are left of the item's
        left: u32,
    },

    /// At dawn an item regained charges, by its roll if it has one
    ChargesRegained {
        item: ItemId,
        roll: Option<DiceSetResult>,
        regained: u32,
        left: u32,
    },

    /// Its last charge spent, the item rolled 1d20: on `destroyed_on` or less it
    /// is destroyed and leaves its holder
    LastChargeRolled {
        entity: EntityIdentifier,
        item: ItemId,
        roll: DiceSetResult,
        destroyed_on: u32,
        destroyed: bool,
    },

    /// At its first use, an item's action rolled how many uses it has ("the robe has 4d4
    /// other patches")
    ItemUsesRolled {
        entity: EntityIdentifier,
        item: ItemId,
        action: ActionId,
        rolls: Vec<DiceSetResult>,
        /// How many it has, this one included
        uses: u32,
    },
    /// Corrosion wore a weapon or a suit of armor down a step
    /// ([`crate::systems::wear`])
    ItemWorn {
        entity: EntityIdentifier,
        /// The item as it was before the step
        item: ItemId,
        /// The item it is now; `None` when the step destroyed it
        becomes: Option<ItemId>,
    },

    /// A worn weapon or suit of armor is whole again
    ItemMended {
        entity: EntityIdentifier,
        /// The item as it was, worn
        item: ItemId,
        /// The item it is now, whole
        becomes: ItemId,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EncounterEvent {
    EncounterStarted(EncounterId),
    EncounterEnded(EncounterId),
    NewRound(EncounterId, usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
/// Must be representable as a string to use as a key when serializing
#[serde(try_from = "String", into = "String")]
pub enum EventScope {
    #[default]
    Global,
    Encounter(EncounterId),
}

impl From<EventScope> for String {
    fn from(value: EventScope) -> Self {
        match value {
            EventScope::Global => "global".to_string(),
            EventScope::Encounter(id) => id.to_string(),
        }
    }
}

impl TryFrom<String> for EventScope {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value == "global" {
            Ok(EventScope::Global)
        } else {
            match value.parse::<EncounterId>() {
                Ok(id) => Ok(EventScope::Encounter(id)),
                Err(error) => Err(error.to_string()),
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct EventLog {
    pub events: Vec<Event>,
    pub indices: HashMap<EventId, usize>,
    /// Track which entities have reacted to which events in this log. This is
    /// used to prevent an entity from reacting to the same event multiple times.
    /// TODO: Not sure if this is the best solution.
    pub reactors: HashMap<EventId, HashSet<Entity>>,
    pub action_events: HashMap<ActionExecutionInstanceId, EventId>,
    /// The actions that went on at other targets than they were requested at, by their request:
    /// what Sanctuary turned aside
    #[serde(default)]
    turned_aside: HashMap<EventId, ActionData>,
}

impl EventLog {
    pub fn new() -> Self {
        Self {
            events: Vec::new(),
            indices: HashMap::new(),
            reactors: HashMap::new(),
            action_events: HashMap::new(),
            turned_aside: HashMap::new(),
        }
    }

    pub fn push(&mut self, mut event: Event) {
        event.seq = NEXT_EVENT_SEQ.fetch_add(1, Ordering::Relaxed);
        self.push_keeping_seq(event);
    }

    /// For an event that was already pushed to another log, e.g. a replica's copy of the
    /// server's, so it keeps the order it happened in there
    pub(crate) fn push_keeping_seq(&mut self, event: Event) {
        match &event.kind {
            // EventKind::ActionRequested { action } | EventKind::ActionPerformed { action, .. } => {
            EventKind::ActionRequested { action } => {
                self.action_events.insert(action.instance_id, event.id);
            }
            _ => {}
        }
        if let Some(parent_id) = event.parent
            && let Some(parent_index) = self.indices.get(&parent_id)
            && let Some(parent_event) = self.events.get_mut(*parent_index)
        {
            parent_event.children.push(event.id);
        }
        self.indices.insert(event.id, self.events.len());
        self.events.push(event);
    }

    pub fn get(&self, event_id: &EventId) -> Option<&Event> {
        if let Some(index) = self.indices.get(event_id) {
            return self.events.get(*index);
        }
        None
    }

    pub fn filter_events(&self, filter: &EventFilter) -> Vec<&Event> {
        self.events.iter().filter(|e| filter.matches(e)).collect()
    }

    pub fn record_reaction(&mut self, event_id: EventId, reactor: Entity) {
        self.reactors.entry(event_id).or_default().insert(reactor);
    }

    pub fn has_reacted(&self, event_id: &EventId, reactor: &Entity) -> bool {
        if let Some(reactors) = self.reactors.get(event_id) {
            return reactors.contains(reactor);
        }
        false
    }

    pub fn triggered_reactions(&self, event_id: &EventId) -> bool {
        self.reactors
            .get(event_id)
            .is_some_and(|reactors| !reactors.is_empty())
    }

    pub fn child_events(&self, event_id: &EventId) -> Vec<&Event> {
        if let Some(index) = self.indices.get(event_id)
            && let Some(event) = self.events.get(*index)
        {
            return event
                .children
                .iter()
                .filter_map(|child_id| {
                    if let Some(child_index) = self.indices.get(child_id) {
                        return self.events.get(*child_index);
                    }
                    None
                })
                .collect();
        }
        Vec::new()
    }

    pub fn action_event_id(
        &self,
        action_instance_id: &ActionExecutionInstanceId,
    ) -> Option<&EventId> {
        self.action_events.get(action_instance_id)
    }

    /// Records that a requested action goes on as `action`, aimed elsewhere. The request stays
    /// in the log as it was made
    pub(crate) fn turn_aside(&mut self, action: &ActionData) {
        if let Some(request) = self.action_events.get(&action.instance_id) {
            self.turned_aside.insert(*request, action.clone());
        }
    }

    /// The action `event` came from, at the targets it was performed on
    pub fn action_behind(&self, event: &Event) -> Option<&ActionData> {
        let request = event.parent.as_ref()?;
        if let Some(action) = self.turned_aside.get(request) {
            return Some(action);
        }
        match &self.get(request)?.kind {
            EventKind::ActionRequested { action } => Some(action),
            _ => None,
        }
    }
}

pub type EventQueue = VecDeque<Event>;

#[derive(Clone)]
pub struct EventFilter(Arc<dyn Fn(&Event) -> bool + Send + Sync>);

impl EventFilter {
    pub fn new<F>(filter: F) -> Self
    where
        F: Fn(&Event) -> bool + Send + Sync + 'static,
    {
        Self(Arc::new(filter))
    }

    pub fn response_to_event_id(event_id: EventId) -> Self {
        Self::new(move |event| event.response_to == Some(event_id))
    }

    pub fn matches(&self, event: &Event) -> bool {
        (self.0)(event)
    }
}

#[derive(Clone)]
pub struct EventCallback(
    Arc<
        dyn Fn(&mut EngineState, &Event, &ListenerSource) -> CallbackResult + Send + Sync + 'static,
    >,
);

impl EventCallback {
    pub fn new<F>(callback: F) -> Self
    where
        F: Fn(&mut EngineState, &Event, &ListenerSource) -> CallbackResult + Send + Sync + 'static,
    {
        Self(Arc::new(callback))
    }

    pub fn run(&self, engine_state: &mut EngineState, event: &Event, source: &ListenerSource) {
        let result = (self.0)(engine_state, event, source);
        match result {
            CallbackResult::Event(event) => {
                engine_state.process_event(event);
            }
            CallbackResult::EventWithCallback(event, callback) => {
                engine_state.process_event_with_response_callback(event, callback);
            }
            CallbackResult::None => {}
        }
    }
}

pub enum CallbackResult {
    Event(Event),
    EventWithCallback(Event, EventCallback),
    None,
}

pub type EventListenerId = Uuid;

// TODO: No idea what to call this
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ListenerSource {
    EffectInstance {
        id: EffectInstanceId,
        entity: Entity,
    },
    EventResponse {
        trigger_id: EventId,
    },
    Other,
}

#[derive(Clone)]
pub struct EventListener {
    pub id: EventListenerId,
    pub source: ListenerSource,
    /// Event kinds the filter can match.
    /// None means the filter can match any event kind
    pub kinds: Option<Vec<EventKindTag>>,
    pub filter: EventFilter,
    pub callback: EventCallback,
    pub one_shot: bool,
}

impl EventListener {
    pub fn new(
        filter: EventFilter,
        callback: EventCallback,
        source: ListenerSource,
        one_shot: bool,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            source,
            kinds: None,
            filter,
            callback,
            one_shot,
        }
    }

    pub fn with_kinds(mut self, kinds: Vec<EventKindTag>) -> Self {
        self.kinds = Some(kinds);
        self
    }
}

pub struct EventDispatcher {
    listeners: HashMap<EventListenerId, EventListener>,
    by_source: HashMap<ListenerSource, HashSet<EventListenerId>>,
    /// Listeners with declared kinds, keyed by event kind
    by_kind: HashMap<EventKindTag, HashSet<EventListenerId>>,
    /// One-shot response callbacks, keyed by the event they respond to
    by_response_to: HashMap<EventId, HashSet<EventListenerId>>,
    /// Checked for every event
    wildcard: HashSet<EventListenerId>,
}

impl Default for EventDispatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl EventDispatcher {
    pub fn new() -> Self {
        Self {
            listeners: HashMap::new(),
            by_source: HashMap::new(),
            by_kind: HashMap::new(),
            by_response_to: HashMap::new(),
            wildcard: HashSet::new(),
        }
    }

    pub fn register_listener(&mut self, listener: EventListener) {
        let id = listener.id;
        self.by_source
            .entry(listener.source.clone())
            .or_default()
            .insert(id);

        match (&listener.source, &listener.kinds) {
            (ListenerSource::EventResponse { trigger_id }, _) => {
                self.by_response_to
                    .entry(*trigger_id)
                    .or_default()
                    .insert(id);
            }

            (_, Some(kinds)) => {
                for kind in kinds {
                    self.by_kind.entry(*kind).or_default().insert(id);
                }
            }

            (_, None) => {
                self.wildcard.insert(id);
            }
        }

        self.listeners.insert(id, listener);
    }

    pub fn get_listener(&self, listener_id: &EventListenerId) -> Option<&EventListener> {
        self.listeners.get(listener_id)
    }

    pub fn dispatch(&self, event: &Event) -> Vec<EventListenerId> {
        let mut listeners: Vec<EventListenerId> = Vec::new();

        listeners.extend(&self.wildcard);

        if let Some(kind_listeners) = self.by_kind.get(&EventKindTag::from(&event.kind)) {
            listeners.extend(kind_listeners);
        }

        if let Some(response_to) = event.response_to
            && let Some(response_listeners) = self.by_response_to.get(&response_to)
        {
            listeners.extend(response_listeners);
        }

        // The indexes only narrow down the candidates, the filters still
        // decide whether a listener actually matches
        listeners.retain(|id| {
            self.listeners
                .get(id)
                .is_some_and(|listener| listener.filter.matches(event))
        });

        listeners
    }

    pub fn remove_listener_by_id(&mut self, listener_id: &EventListenerId) {
        let Some(listener) = self.listeners.remove(listener_id) else {
            return;
        };

        if let Some(listeners) = self.by_source.get_mut(&listener.source) {
            listeners.remove(listener_id);
        }

        match (&listener.source, &listener.kinds) {
            (ListenerSource::EventResponse { trigger_id }, _) => {
                if let Some(listeners) = self.by_response_to.get_mut(trigger_id) {
                    listeners.remove(listener_id);
                }
            }

            (_, Some(kinds)) => {
                for kind in kinds {
                    if let Some(listeners) = self.by_kind.get_mut(kind) {
                        listeners.remove(listener_id);
                    }
                }
            }

            (_, None) => {
                self.wildcard.remove(listener_id);
            }
        }
    }

    pub fn remove_listeners_by_source(&mut self, source: &ListenerSource) {
        if let Some(listener_ids) = self.by_source.remove(source) {
            for listener_id in listener_ids {
                self.remove_listener_by_id(&listener_id);
            }
        }
    }

    pub fn listeners(&self) -> impl Iterator<Item = (&EventListenerId, &EventListener)> {
        self.listeners.iter()
    }
}
