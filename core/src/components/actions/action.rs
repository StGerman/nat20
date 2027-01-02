use std::{
    collections::{BTreeMap, HashMap},
    fmt::Debug,
    sync::{Arc, LazyLock, Mutex},
};

use crate::components::actions::make::{ItemUses, Made, RollTable, TableResult};
use hecs::{Entity, World};
use kinded::Kinded;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::{
            execution::PhaseState,
            reaction::{ReactionBody, ReactionResult, ReactionTrigger},
            targeting::{AreaShape, TargetInstance, TargetingContext},
        },
        called::Summon,
        d20::{D20Check, D20CheckDC, D20CheckOutcome, D20CheckResult},
        damage::{AttackSource, DamageMitigationResult, DamageRoll, DamageRollResult},
        effects::effect::EffectInstanceTemplate,
        health::life_state::{LifeState, LifeStateChange},
        id::{
            ActionId, ActionVariantId, EffectId, EntityIdentifier, IdProvider, ItemId, ScriptId,
            SpellId,
        },
        items::equipment::slots::EquipmentSlot,
        modifier::{ModifierMap, ModifierResult},
        resource::{RechargeRule, ResourceAmountMap},
        saving_throw::SavingThrowKind,
        skill::Skill,
        spells::spellbook::SpellSource,
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    entities::projectile::ProjectileTrajectory,
    registry::{
        registry::{self, ActionVariantsRegistry, ActionsRegistry},
        serialize::action::ActionDefinition,
    },
    systems::{
        self,
        geometry::{Displacement, DisplacementTemplate},
    },
};

pub type DamageFunction = dyn Fn(&World, Entity, &ActionContext) -> DamageRoll + Send + Sync;
pub type AttackRollFunction =
    dyn Fn(&World, Entity, Entity, &ActionContext) -> (AttackSource, D20Check) + Send + Sync;
pub type SavingThrowFunction = dyn Fn(&World, Entity, &ActionContext) -> D20CheckDC + Send + Sync;
pub type HealingFunction = dyn Fn(&World, Entity, &ActionContext) -> ModifierMap + Send + Sync;
pub type TargetingFunction =
    dyn Fn(&World, Entity, &ActionContext) -> TargetingContext + Send + Sync;
pub type DisplacementFunction =
    dyn Fn(&World, Entity, &ActionContext) -> DisplacementTemplate + Send + Sync;
pub type AreaShapeFunction = dyn Fn(&World, Entity, &ActionContext) -> AreaShape + Send + Sync;
/// Return an optional string describing why the action is not usable, or None if the action is usable.
pub type ActionUsabilityFunction =
    dyn Fn(&EngineState, Entity, &ActionId, &ActionContext) -> Option<String> + Send + Sync;
/// Same, but for conditions that depend on who is being targeted, e.g. Brutal Strike
/// needs Advantage on the attack roll against *this* target.
pub type TargetUsabilityFunction =
    dyn Fn(&EngineState, Entity, Entity, &ActionId, &ActionContext) -> Option<String> + Send + Sync;

#[derive(Clone, Deserialize)]
#[serde(from = "ActionDefinition")]
pub struct Action {
    pub id: ActionId,
    pub description: String,
    /// One to three plain sentences on what the action does, for a player choosing it
    pub summary: Option<String>,
    pub kind: ActionKind,
    pub targeting: Arc<TargetingFunction>,
    /// e.g. Action, Bonus Action, Reaction
    pub resource_cost: ResourceAmountMap,
    /// Optional cooldown for the action
    pub cooldown: Option<RechargeRule>,
    /// The contexts in which this action can be performed. For example, a weapon
    /// attack can be performed with both the main-hand or the offhand. If left
    /// empty, the default context is used, which is appropriate for actions like
    /// `Dash` or `Action Surge`, which don't require a specific context
    pub contexts: Vec<ActionContext>,
    /// If the action is a reaction, this will describe what triggers the reaction.
    pub reaction_trigger: Option<ReactionTrigger>,
    /// Timeline describing the sequence of events that occur when performing the
    /// action, which can be used to synchronize animations and other visual effects.
    pub timeline: ActionTimeline,
    /// In case the action requires some custom logic to determine whether it can be
    /// performed, besides the regular resource cost and cooldown checks, this function
    /// can be used to provide that logic, e.g. Rage can only be used if the character
    /// is not wearing heavy armor
    pub usability: Option<Arc<ActionUsabilityFunction>>,
    /// Like `usability`, but checked per entity target once one has been chosen
    pub target_usability: Option<Arc<TargetUsabilityFunction>>,
    /// The charge the action moves its actor in, through the creatures on its
    /// line (the Centaur Trooper's Trampling Charge)
    pub charge: Option<super::charge::ChargeDefinition>,
    /// The charges the action spends from the item in its context (the Pipes of
    /// Haunting's one): it is offered only while that many are left
    /// (`systems::charges`)
    pub item_charges: Option<u32>,
    /// How many times the action can be taken with the item in its context, ever
    /// (`systems::charges`)
    pub item_uses: Option<ItemUses>,
    /// The action destroys the item in its context (the A5E Bubble Wand:
    /// "you can use your reaction to snap it (destroying the wand)"); see
    /// `systems::charges::destroy`
    pub destroys_item: bool,
}

impl Action {
    pub fn perform(
        &self,
        engine_state: &mut EngineState,
        action_data: &ActionData,
    ) -> Vec<PhaseState> {
        let hooks = systems::effects::effects(&engine_state.world, action_data.actor.id())
            .collect_hooks(|effect| effect.on_action.as_ref());
        for hook in hooks {
            hook(engine_state, action_data);
        }

        self.kind.perform(engine_state, action_data)
    }

    pub fn id(&self) -> &ActionId {
        &self.id
    }

    pub fn kind(&self) -> &ActionKind {
        &self.kind
    }

    pub fn targeting(
        &self,
    ) -> &Arc<dyn Fn(&World, Entity, &ActionContext) -> TargetingContext + Send + Sync> {
        &self.targeting
    }

    pub fn resource_cost(&self) -> &ResourceAmountMap {
        &self.resource_cost
    }

    pub fn is_reaction(&self) -> bool {
        // I can't think of any reactions that don't have a reaction trigger, so
        // this is probably a sufficient check?
        self.reaction_trigger.is_some()
    }
}

impl IdProvider for Action {
    type Id = ActionId;

    fn id(&self) -> &Self::Id {
        &self.id
    }
}

impl Debug for Action {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Action")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("resource_cost", &self.resource_cost)
            .field("cooldown", &self.cooldown)
            .finish()
    }
}

impl PartialEq for Action {
    fn eq(&self, other: &Self) -> bool {
        // TODO: For now we just assume actions are equal if their IDs are the same.
        self.id == other.id
    }
}

#[derive(Clone)]
pub enum ActionKind {
    Standard {
        phases: Vec<ActionPhaseSpec>,
    },
    Variant {
        /// Phase(s) that all the variants share
        phases: Vec<ActionPhaseSpec>,
        variants: Vec<ActionVariantId>,
    },
    Reaction {
        body: ReactionBody,
    },
}

impl ActionKind {
    pub fn perform(
        &self,
        engine_state: &mut EngineState,
        action_data: &ActionData,
    ) -> Vec<PhaseState> {
        let mut phases = Vec::new();

        match self {
            ActionKind::Standard { .. } | ActionKind::Variant { .. } => {
                let specs = self.phases(action_data.variant.as_ref());
                let outcomes = Arc::new(PhaseOutcomes::default());
                for (phase_index, spec) in specs.iter().enumerate() {
                    for (target_index, target) in action_data.targets.iter().enumerate() {
                        phases.push(PhaseState::new(
                            engine_state,
                            action_data,
                            spec,
                            target.clone(),
                            (phase_index, target_index),
                            Arc::clone(&outcomes),
                        ));
                    }
                }
            }

            ActionKind::Reaction { body } => {
                // TODO: Definitely feels like a hack to bypass the whole action
                // execution system like this, but if an entity wants to react to
                // their own event in the middle of an action, then the execution
                // pipeline will overwrite the current action with the new reaction

                let result = body.execute(engine_state, action_data);

                let entity_targets = action_data
                    .targets
                    .iter()
                    .filter_map(|target_instance| match target_instance {
                        TargetInstance::Entity { entity, .. } => Some(entity.clone()),
                        _ => None,
                    })
                    .collect::<Vec<_>>();

                let target = entity_targets.first().unwrap_or(&action_data.actor);
                engine_state.process_event(Event::new(EventKind::ActionResult {
                    result: ActionResult {
                        target: target.clone(),
                        components: vec![ActionResultComponent::Reaction(result)],
                    },
                    actor: Some(action_data.actor.clone()),
                    action: Some(action_data.action_id.clone()),
                }));

                let scope = engine_state.scope_id_for_entity(action_data.actor.id());

                if let Some(trigger_event) = &action_data.trigger_event {
                    engine_state
                        .prompts
                        .scope_mut(scope)
                        .clear_blocker(trigger_event, action_data.actor.id());
                }

                engine_state.resume_pending_events_if_ready(scope);
            }
        }

        phases
    }

    pub fn phases(&self, variant: Option<&ActionVariantId>) -> Vec<&ActionPhaseSpec> {
        match self {
            ActionKind::Standard { phases } | ActionKind::Variant { phases, .. } => {
                let variant_phases = variant
                    .and_then(|variant_id| self.variant(variant_id))
                    .map(|variant| variant.phases.as_slice())
                    .unwrap_or_default();

                phases.iter().chain(variant_phases).collect()
            }
            ActionKind::Reaction { .. } => Vec::new(),
        }
    }

    pub fn variant(&self, variant_id: &ActionVariantId) -> Option<&'static ActionVariant> {
        match self {
            ActionKind::Variant { variants, .. } if variants.contains(variant_id) => {
                ActionVariantsRegistry::get(variant_id)
            }
            _ => None,
        }
    }
}

impl Debug for ActionVariant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActionVariant")
            .field("id", &self.id)
            .finish()
    }
}

impl Debug for ActionKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ActionKind::Standard { .. } => write!(f, "Standard"),
            ActionKind::Variant { variants, .. } => write!(f, "Variants({:?})", variants),
            ActionKind::Reaction { .. } => write!(f, "Reaction"),
        }
    }
}

#[derive(Clone)]
pub struct ActionVariant {
    pub id: ActionVariantId,
    pub description: String,
    /// Phases in addition to the parent's
    pub phases: Vec<ActionPhaseSpec>,
    /// Like the parent action's `usability`, but only checked when this variant
    /// is chosen, e.g. Help can only assist with a skill you are proficient in
    pub usability: Option<Arc<ActionUsabilityFunction>>,
}

impl IdProvider for ActionVariant {
    type Id = ActionVariantId;

    fn id(&self) -> &Self::Id {
        &self.id
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActionAttackKind {
    MeleeWeapon,
    RangedWeapon,
    /// A melee weapon with the Thrown property, thrown: a ranged attack at the
    /// Thrown range (Disadvantage past its normal range) that keeps the
    /// weapon's ability, bonus and damage, e.g. the Bugbear Warrior's Light
    /// Hammer, "reach 10 ft. or range 20/60 ft."
    ThrownWeapon,
    Unarmed,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct ActionAttackContext {
    pub kind: ActionAttackKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct ActionSpellContext {
    pub id: SpellId,
    pub source: SpellSource,
    pub level: u8,
    /// Cast as a Ritual: at the spell's own level, out of a fight, spending no
    /// spell slot or use
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ritual: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionItemContext {
    Equipped(EquipmentSlot),
    /// Somewhere in the inventory. Items are immutable registry content, so any
    /// copy of the item will do
    Carried(ItemId),
    /// In one of the creature's equipment slots: the action of a magic item that
    /// works while worn (the Periapt of Health's Magic action)
    Worn(ItemId),
}

/// Represents the context in which an action is performed.
#[derive(Debug, Clone, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
pub struct ActionContext {
    #[serde(default)]
    pub attack: Option<ActionAttackContext>,
    #[serde(default)]
    pub spell: Option<ActionSpellContext>,
    #[serde(default)]
    pub item: Option<ActionItemContext>,
}

impl ActionContext {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn melee_weapon(slot: EquipmentSlot) -> Self {
        Self {
            attack: Some(ActionAttackContext {
                kind: ActionAttackKind::MeleeWeapon,
            }),
            item: Some(ActionItemContext::Equipped(slot)),
            ..Self::default()
        }
    }

    pub fn ranged_weapon(slot: EquipmentSlot) -> Self {
        Self {
            attack: Some(ActionAttackContext {
                kind: ActionAttackKind::RangedWeapon,
            }),
            item: Some(ActionItemContext::Equipped(slot)),
            ..Self::default()
        }
    }

    pub fn thrown_weapon(slot: EquipmentSlot) -> Self {
        Self {
            attack: Some(ActionAttackContext {
                kind: ActionAttackKind::ThrownWeapon,
            }),
            item: Some(ActionItemContext::Equipped(slot)),
            ..Self::default()
        }
    }

    pub fn unarmed_attack() -> Self {
        Self {
            attack: Some(ActionAttackContext {
                kind: ActionAttackKind::Unarmed,
            }),
            ..Self::default()
        }
    }

    pub fn spell(id: SpellId, source: SpellSource, level: u8) -> Self {
        Self {
            spell: Some(ActionSpellContext {
                id,
                source,
                level,
                ritual: false,
            }),
            ..Self::default()
        }
    }

    /// A spell with the Ritual tag cast as a Ritual, at its own level
    pub fn ritual(id: SpellId, source: SpellSource, level: u8) -> Self {
        Self {
            spell: Some(ActionSpellContext {
                id,
                source,
                level,
                ritual: true,
            }),
            ..Self::default()
        }
    }

    /// The carried item the action uses up, e.g. a potion
    pub fn item(id: ItemId) -> Self {
        Self {
            item: Some(ActionItemContext::Carried(id)),
            ..Self::default()
        }
    }

    /// The action of a worn item, e.g. the Periapt of Health's
    pub fn worn(id: ItemId) -> Self {
        Self {
            item: Some(ActionItemContext::Worn(id)),
            ..Self::default()
        }
    }

    /// The worn item whose action this is
    pub fn worn_item(&self) -> Option<&ItemId> {
        match &self.item {
            Some(ActionItemContext::Worn(id)) => Some(id),
            _ => None,
        }
    }

    pub fn carried_item(&self) -> Option<&ItemId> {
        match &self.item {
            Some(ActionItemContext::Carried(id)) => Some(id),
            _ => None,
        }
    }

    pub fn equipped_slot(&self) -> Option<&EquipmentSlot> {
        match &self.item {
            Some(ActionItemContext::Equipped(slot)) => Some(slot),
            _ => None,
        }
    }

    /// The same weapon attack, made without the spell that carried it (Cleave's second attack
    /// after True Strike)
    pub fn without_spell(&self) -> Self {
        Self {
            spell: None,
            ..self.clone()
        }
    }

    pub fn is_spell(&self) -> bool {
        self.spell.is_some()
    }

    pub fn is_item(&self) -> bool {
        self.item.is_some()
    }

    pub fn is_attack_action(&self) -> bool {
        self.attack.is_some()
    }

    pub fn is_weapon_attack(&self) -> bool {
        self.attack.as_ref().is_some_and(|attack| {
            matches!(
                attack.kind,
                ActionAttackKind::MeleeWeapon
                    | ActionAttackKind::RangedWeapon
                    | ActionAttackKind::ThrownWeapon
            )
        })
    }

    pub fn is_unarmed_attack(&self) -> bool {
        self.attack
            .as_ref()
            .is_some_and(|attack| matches!(attack.kind, ActionAttackKind::Unarmed))
    }

    pub fn is_melee_attack(&self) -> bool {
        self.attack.as_ref().is_some_and(|attack| {
            matches!(
                attack.kind,
                ActionAttackKind::MeleeWeapon | ActionAttackKind::Unarmed
            )
        })
    }

    /// An attack made with a Melee weapon, thrown or not, or an Unarmed Strike
    pub fn is_melee_weapon_or_unarmed_attack(&self) -> bool {
        self.attack.as_ref().is_some_and(|attack| {
            matches!(
                attack.kind,
                ActionAttackKind::MeleeWeapon
                    | ActionAttackKind::ThrownWeapon
                    | ActionAttackKind::Unarmed
            )
        })
    }

    pub fn is_ranged_attack(&self) -> bool {
        self.attack.as_ref().is_some_and(|attack| {
            matches!(
                attack.kind,
                ActionAttackKind::RangedWeapon | ActionAttackKind::ThrownWeapon
            )
        })
    }
}

pub trait AttackRollProvider {
    fn attack_roll(
        &self,
        world: &World,
        actor: Entity,
        target: Entity,
        context: &ActionContext,
    ) -> (AttackSource, D20Check);
}

// TODO: Since SavingThrowDC has been removed we can no longer guarantee that this
// returns a DC for a saving throw. Might not be an actual problem?
pub trait SavingThrowProvider {
    fn saving_throw(
        &self,
        world: &World,
        actor: Entity,
        context: &ActionContext,
        kind: SavingThrowKind,
    ) -> D20CheckDC;
}

#[derive(Clone)]
pub enum DamageOnFailure {
    Half,
    Custom(Arc<DamageFunction>),
}

impl Debug for DamageOnFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DamageOnFailure::Half => write!(f, "Half"),
            DamageOnFailure::Custom(_) => write!(f, "Custom"),
        }
    }
}

#[derive(Clone, Kinded)]
pub enum ActionCondition {
    None,
    AttackRoll(Arc<AttackRollFunction>),
    SavingThrow(Arc<SavingThrowFunction>),
    /// A skill check made by the actor against a fixed DC, e.g. the DC 10
    /// Wisdom (Medicine) check to stabilize a creature
    SkillCheck(D20CheckDC),
    /// The Escape action's check: made by the actor with this skill against the
    /// escape DC of the grapple that holds it (SRD 5.2.1, Grappling)
    EscapeCheck(Skill),
    /// A check with this skill, made by the actor, to break the vines that hold the
    /// target, against the spell save DC they were laid with (Ensnaring Strike;
    /// [`systems::smites::vines_dc`])
    BreakVines(Skill),
    /// A check with this skill, made by the actor, to see through the phantasm in the target's
    /// mind, against the spell save DC it was made with (Phantasmal Force;
    /// [`systems::phantasm::study_dc`])
    StudyPhantasm(Skill),
}

impl Debug for ActionCondition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ActionCondition::None => write!(f, "None"),
            ActionCondition::AttackRoll(_) => write!(f, "AttackRoll"),
            ActionCondition::SavingThrow(_) => write!(f, "SavingThrow"),
            ActionCondition::SkillCheck(dc) => write!(f, "SkillCheck({:?})", dc),
            ActionCondition::EscapeCheck(skill) => write!(f, "EscapeCheck({:?})", skill),
            ActionCondition::BreakVines(skill) => write!(f, "BreakVines({:?})", skill),
            ActionCondition::StudyPhantasm(skill) => write!(f, "StudyPhantasm({:?})", skill),
        }
    }
}

#[derive(Debug, Clone)]
pub enum PayloadDelivery {
    Immediate,
    Projectile { trajectory: ProjectileTrajectory },
}

#[derive(Clone, Kinded)]
pub enum ActionPayloadComponent {
    Damage {
        damage: Arc<DamageFunction>,
        damage_on_failure: Option<DamageOnFailure>,
        /// The target drops to 0 Hit Points instead of taking the damage when it
        /// has this many or fewer as the condition succeeds (the Sea Hag's Death
        /// Glare)
        drops_to_zero_at_most: Option<u32>,
    },
    Effect(EffectInstanceTemplate),
    /// An effect only a target that fails its save by this much or more has (the Pseudodragon's
    /// Sting: "Failure by 5 or More")
    EffectIfFailedBy {
        by: u32,
        effect: EffectInstanceTemplate,
    },
    Healing(Arc<HealingFunction>),
    Reaction(ReactionBody),
    Displacement(Arc<DisplacementFunction>),
    LifeState(LifeStateChange),
    /// Ends a condition on the target, together with the effect that imposed it
    EndCondition(EffectId),
    /// Ends a condition on the actor, only the instances the target laid on it,
    /// together with the effect that imposed each and its children (the Escape
    /// action breaks the targeted grappler's hold, and another grappler's stays)
    EndConditionFromTarget(EffectId),
    /// Makes items or coin in the target's pack
    Make(Made),
    /// Rolls on a table and puts what its row makes in the target's pack
    Table(Arc<RollTable>),
    /// Calls a creature to the actor's side
    Summon(Arc<Summon>),
    Script(ScriptId),
}

impl ActionPayloadComponent {
    /// The effect the target of an action that went this way has, if it has one
    pub fn effect_laid(
        &self,
        resolution: &ActionConditionResolution,
    ) -> Option<&EffectInstanceTemplate> {
        match self {
            ActionPayloadComponent::Effect(effect) => resolution.is_success().then_some(effect),
            ActionPayloadComponent::EffectIfFailedBy { by, effect } => {
                (resolution.save_failed_by() >= Some(*by)).then_some(effect)
            }
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct ActionPayload {
    components: Vec<ActionPayloadComponent>,
    delivery: PayloadDelivery,
    narrated: bool,
}

#[derive(Debug, PartialEq)]
pub enum ActionPayloadError {
    /// A payload with no components that isn't marked narrated, most likely a
    /// mistake in the definition
    EmptyPayload,
    /// A narrated payload has no mechanical effect, so it can't carry components
    NarratedWithComponents,
}

impl ActionPayload {
    pub fn new(
        components: Vec<ActionPayloadComponent>,
        delivery: PayloadDelivery,
    ) -> Result<Self, ActionPayloadError> {
        let payload = ActionPayload {
            components,
            delivery,
            narrated: false,
        };

        if payload.is_empty() {
            Err(ActionPayloadError::EmptyPayload)
        } else {
            Ok(payload)
        }
    }

    /// A payload whose effect the engine records but doesn't model: the phase
    /// still resolves its condition and reports a `Narrated` result with that
    /// resolution for each target, and whoever tells the story narrates what
    /// happened (e.g. Prestidigitation's harmless sensory effect). Takes the
    /// components like `new` does, so a definition that lists any is refused
    /// rather than silently dropped
    pub fn narrated(
        components: Vec<ActionPayloadComponent>,
        delivery: PayloadDelivery,
    ) -> Result<Self, ActionPayloadError> {
        if !components.is_empty() {
            return Err(ActionPayloadError::NarratedWithComponents);
        }

        Ok(ActionPayload {
            components,
            delivery,
            narrated: true,
        })
    }

    pub fn is_narrated(&self) -> bool {
        self.narrated
    }

    pub fn is_empty(&self) -> bool {
        self.components.is_empty()
    }

    pub fn components(&self) -> &Vec<ActionPayloadComponent> {
        &self.components
    }

    pub fn component(&self, kind: ActionPayloadComponentKind) -> Vec<&ActionPayloadComponent> {
        self.components
            .iter()
            .filter(|component| component.kind() == kind)
            .collect()
    }

    pub fn delivery(&self) -> &PayloadDelivery {
        &self.delivery
    }
}

/// In case of multiple phases, this describes the requirement for a phase to be
/// executed, e.g. only execute if the previous phase succeeded or failed.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PhaseRequirement {
    #[default]
    None,
    Success,
    Failure,
}

#[derive(Clone)]
pub enum PhaseTargets {
    /// Same targets as the action's initial targets
    Inherited,
    /// The entities inside a shape centered on each chosen target
    Shape(Arc<AreaShapeFunction>),
    /// The creature friendly to the actor that needs healing most inside a shape
    /// centered on each chosen target, the actor included (Land's Aid)
    MostWoundedFriend(Arc<AreaShapeFunction>),
    /// The actor of the action, e.g. to also apply an effect to the actor when
    /// performing an action on a target (see Reckless Attack)
    Actor,
}

#[derive(Clone)]
pub struct ActionPhaseSpec {
    pub requires: PhaseRequirement,
    pub condition: ActionCondition,
    /// Only an unwilling target takes the condition's saving throw: a friend of the actor is
    /// willing and the payload simply applies
    pub unwilling_only: bool,
    pub payload: ActionPayload,
    pub targets: PhaseTargets,
}

/// Condition outcomes of the phases of one action execution, keyed by
/// (phase index, target index), shared between the phases so later ones can be
/// gated on earlier results.
#[derive(Debug, Default)]
pub struct PhaseOutcomes(Mutex<HashMap<(usize, usize), bool>>);

impl PhaseOutcomes {
    pub fn record(&self, phase_index: usize, target_index: usize, success: bool) {
        self.0
            .lock()
            .unwrap()
            .insert((phase_index, target_index), success);
    }

    pub fn get(&self, phase_index: usize, target_index: usize) -> Option<bool> {
        self.0
            .lock()
            .unwrap()
            .get(&(phase_index, target_index))
            .copied()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionConditionResolution {
    Unconditional,
    Conditional {
        dc: D20CheckDC,
        result: D20CheckResult,
    },
}

impl ActionConditionResolution {
    pub fn is_success(&self) -> bool {
        match self {
            ActionConditionResolution::Unconditional => true,
            ActionConditionResolution::Conditional { dc, result } => match dc {
                // For saving throws, a successful save means the action's effect
                // is avoided or reduced, so we check for failure here.
                D20CheckDC::SavingThrow { .. } => !result.is_success(dc),
                _ => result.is_success(dc),
            },
        }
    }

    /// How much the target missed the DC of its saving throw by; none when it saved, or made none
    pub fn save_failed_by(&self) -> Option<u32> {
        let ActionConditionResolution::Conditional { dc, result } = self else {
            return None;
        };
        (matches!(dc, D20CheckDC::SavingThrow { .. }) && !result.is_success(dc))
            .then(|| dc.total().saturating_sub(result.total()).max(0) as u32)
    }

    pub fn is_attack_roll(&self) -> bool {
        matches!(
            self,
            ActionConditionResolution::Conditional {
                dc: D20CheckDC::AttackRoll { .. },
                ..
            }
        )
    }

    /// Whether the attack hit something else in its target's place (Mirror Image)
    pub fn is_diverted(&self) -> bool {
        matches!(self, ActionConditionResolution::Conditional { result, .. }
            if result.diverted.is_some())
    }

    pub fn is_saving_throw(&self) -> bool {
        matches!(
            self,
            ActionConditionResolution::Conditional {
                dc: D20CheckDC::SavingThrow { .. },
                ..
            }
        )
    }

    /// Only attack rolls can crit for damage purposes. A hit is a Critical Hit
    /// on a natural 20 (or a forced one), and also when something makes every
    /// hit one (Unconscious within 5 feet), unless something makes Critical Hits
    /// normal hits (Adamantine Armor)
    pub fn is_crit(&self) -> bool {
        match self {
            ActionConditionResolution::Conditional {
                dc: dc @ D20CheckDC::AttackRoll { .. },
                result,
            } => {
                matches!(result.outcome, Some(D20CheckOutcome::CriticalSuccess))
                    || (!result.check.critical_on_hit().is_empty()
                        && result.check.no_critical().is_empty()
                        && result.is_success(dc))
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DamageResult {
    pub resolution: ActionConditionResolution,
    pub damage_roll: Option<DamageRollResult>,
    pub damage_taken: Option<DamageMitigationResult>,
    pub new_life_state: Option<LifeState>,
}

impl DamageResult {
    pub fn empty(resolution: ActionConditionResolution) -> Self {
        DamageResult {
            resolution,
            damage_roll: None,
            damage_taken: None,
            new_life_state: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EffectResultKind {
    Applied,
    Removed,
    RefreshedDuration,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectResult {
    pub resolution: ActionConditionResolution,
    /// Root effect first, then any children if relevant
    pub effects: Vec<EffectId>,
    pub result: EffectResultKind,
}

impl EffectResult {
    pub fn root(&self) -> &EffectId {
        self.effects
            .first()
            .expect("EffectResult must reference at least one effect")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HealingResult {
    // TODO: Dedicated type for healing rolls?
    /// The healing as rolled, whether or not the target regained it
    pub healing: ModifierResult,
    pub new_life_state: Option<LifeState>,
    /// The target can't regain Hit Points (the Mummy's curse) and regained none
    /// of `healing`, which stays as rolled so a log can cite the roll
    #[serde(default)]
    pub prevented: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LifeStateResult {
    pub resolution: ActionConditionResolution,
    /// None if the condition failed or the target was unaffected
    pub new_life_state: Option<LifeState>,
}

/// The result of a narrated payload: nothing the engine models happened, only
/// whether the phase's condition (if any) succeeded, for the story to tell
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NarratedResult {
    pub resolution: ActionConditionResolution,
}

#[derive(Debug, Clone, PartialEq, Kinded, Serialize, Deserialize)]
pub enum ActionResultComponent {
    Damage(DamageResult),
    Effect(EffectResult),
    Healing(HealingResult),
    Reaction(ReactionResult),
    Displacement(Option<Displacement>),
    LifeState(LifeStateResult),
    Narrated(NarratedResult),
    /// What was made; nothing when the condition failed
    Made(Made),
    /// None: the condition failed, so the table was not rolled on
    Table(Option<TableResult>),
    /// Who came. None: the condition failed, or there was no room
    Summoned(Option<EntityIdentifier>),
    Script(bool),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionResult {
    pub target: EntityIdentifier,
    pub components: Vec<ActionResultComponent>,
}

impl ActionResult {
    pub fn is_empty(&self) -> bool {
        self.components.is_empty()
    }

    pub fn components(&self) -> &Vec<ActionResultComponent> {
        &self.components
    }

    pub fn components_kind(&self, kind: ActionResultComponentKind) -> Vec<&ActionResultComponent> {
        self.components
            .iter()
            .filter(|component| component.kind() == kind)
            .collect()
    }

    pub fn resolution(&self) -> &ActionConditionResolution {
        for component in &self.components {
            match component {
                ActionResultComponent::Damage(damage) => return &damage.resolution,
                ActionResultComponent::Effect(effect) => return &effect.resolution,
                ActionResultComponent::LifeState(life_state) => return &life_state.resolution,
                ActionResultComponent::Narrated(narrated) => return &narrated.resolution,
                _ => {}
            }
        }
        &ActionConditionResolution::Unconditional
    }

    pub fn new_life_states(&self) -> impl Iterator<Item = LifeState> {
        self.components
            .iter()
            .filter_map(|component| match component {
                ActionResultComponent::Damage(damage) => damage.new_life_state,
                ActionResultComponent::Healing(healing) => healing.new_life_state,
                _ => None,
            })
    }
}

/// Represents a provider of actions, which can be used to retrieve available actions
/// from a character or other entity that can perform actions.
pub trait ActionProvider {
    /// Returns a collection of ALL possible actions for the character, including
    /// actions that are not currently available (e.g. on cooldown, out of resources, etc.).
    /// Each action is paired with its context, which provides additional information
    /// about how the action can be performed (e.g. weapon type, spell level, etc.)
    /// as well as the resource cost of the action.
    fn actions(&self, world: &World, entity: Entity) -> ActionMap;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ActionTimeline {
    pub total_duration: f32,
    pub perform_time: f32,
    #[serde(default)]
    pub step_spacing: f32,
}

// TODO: Combine these two?
pub type ActionMap = BTreeMap<ActionId, Vec<(ActionContext, ResourceAmountMap)>>;

pub type ActionCooldownMap = HashMap<ActionId, RechargeRule>;

pub static DEFAULT_ACTIONS: LazyLock<ActionMap> = LazyLock::new(|| {
    let mut actions = ActionMap::new();

    for action in &registry::rules().default_actions {
        let Some(action) = ActionsRegistry::get(action) else {
            continue;
        };

        let mut contexts = action.contexts.clone();
        if contexts.is_empty() {
            contexts.push(ActionContext::default());
        }

        for context in contexts {
            actions
                .entry(action.id.clone())
                .or_default()
                .push((context, action.resource_cost.clone()));
        }
    }

    actions
});
