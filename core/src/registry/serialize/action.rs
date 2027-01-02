use std::{fmt::Display, sync::Arc};

use crate::components::actions::make::{ItemUses, Made, RollTable};
use crate::components::called::Summon;
use hecs::{Entity, World};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::action::{
            Action, ActionCondition, ActionContext, ActionKind, ActionPayload,
            ActionPayloadComponent, ActionPhaseSpec, ActionSpellContext, ActionTimeline,
            ActionUsabilityFunction, ActionVariant, AreaShapeFunction, DamageOnFailure,
            PayloadDelivery, PhaseRequirement, PhaseTargets, TargetUsabilityFunction,
        },
        effects::effect::EffectInstanceTemplate,
        health::life_state::LifeStateChange,
        id::{ActionId, ActionVariantId, EffectId, FeatId, ItemId, ScriptId},
        items::equipment::slots::EquipmentSlot,
        proficiency::ProficiencyLevel,
        resource::{RechargeRule, ResourceAmountMap},
        skill::{Skill, SkillSet},
    },
    entities::projectile::ProjectileTrajectory,
    registry::{
        registry::Registry,
        serialize::{
            d20::{AttackRollDefinition, SavingThrowDefinition, SkillCheckDefinition},
            dice::{DamageEquation, HealEquation},
            parser::{Evaluable, EvaluationError},
            quantity::{LengthExpressionDefinition, VelocityExpressionDefinition},
            reaction::{ReactionBodyDefinition, ReactionTriggerDefinition},
            script,
            targeting::{AreaShapeDefinition, TargetingDefinition, TargetingKindDefinition},
            variables::{PARSER_VARIABLES, VariableMap},
        },
    },
    systems::{self, geometry::DisplacementTemplate},
};

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct ActionDefinition {
    pub id: ActionId,
    pub description: String,
    /// One to three plain sentences on what the action does, for a player choosing it. Optional;
    /// unlike `description` it never carries computed numbers or DCs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub kind: ActionKindDefinition,
    /// The contexts in which this action can be performed. For example, a weapon
    /// attack can be performed in the context of a melee or ranged attack. If left
    /// empty, the default context is used, which is appropriate for actions like
    /// `Dash` or `Action Surge`, which don't require a specific context
    #[serde(default)]
    pub contexts: Vec<ActionContextDefinition>,
    pub targeting: TargetingDefinition,
    /// e.g. Action, Bonus Action, Reaction
    pub resource_cost: ResourceAmountMap,
    /// Optional cooldown for the action
    #[serde(default)]
    pub cooldown: Option<RechargeRule>,
    #[serde(default)]
    pub reaction_trigger: Option<ReactionTriggerDefinition>,
    pub timeline: ActionTimeline,
    #[serde(default)]
    pub usability: Option<ActionUsabilityDefinition>,
    /// Checked once a target has been chosen, for conditions that depend on who is
    /// being targeted (e.g. Brutal Strike needs Advantage against *this* target)
    #[serde(default)]
    pub target_usability: Option<TargetUsabilityDefinition>,
    /// The action's teleport moves the actor in a straight line through the
    /// creatures of the listed sizes, each of which makes a save (the Centaur
    /// Trooper's Trampling Charge); see [`crate::components::actions::charge`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charge: Option<crate::components::actions::charge::ChargeDefinition>,
    /// The charges the action spends from the item in its context; it is
    /// offered only while that many are left
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_charges: Option<u32>,
    /// How many times the action can be taken with the item in its context, ever: a
    /// count (`{"count": 2}`), with dice added (`{"plus": "4d4"}`) or taken away
    /// (`{"count": 35, "minus": "1d20"}`), which are rolled at its first use
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_uses: Option<ItemUses>,
    /// The action destroys the item in its context, carried or worn (the A5E
    /// Bubble Wand's snap)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub destroys_item: bool,
}

impl ActionKindDefinition {
    /// A phase gate reads the previous phase's single outcome, which is
    /// ambiguous when that phase hit multiple entities from one chosen target.
    /// Per-entity riders belong in that phase's payload components instead,
    /// where they share its per-entity condition resolution.
    ///
    /// Runs once every registry is loaded, since a variant's phases live in the
    /// variant registry but only make sense appended to the parent's.
    pub fn validate_phase_requirements(
        &self,
        id: &dyn Display,
        targeting: &TargetingDefinition,
        variants: &Registry<ActionVariantId, ActionVariant, ActionVariantDefinition>,
    ) {
        match self {
            ActionKindDefinition::Standard { phases } => {
                validate_phase_sequence(id, targeting, phases.iter())
            }

            ActionKindDefinition::Variant {
                phases,
                variants: variant_ids,
            } => {
                assert!(
                    !variant_ids.is_empty(),
                    "{}: a variant action must offer at least one variant",
                    id
                );

                for (index, variant_id) in variant_ids.iter().enumerate() {
                    assert!(
                        !variant_ids[..index].contains(variant_id),
                        "{}: duplicate variant `{}`",
                        id,
                        variant_id
                    );

                    let variant = &variants
                        .entries
                        .get(variant_id)
                        .expect("variant references are validated before phase requirements")
                        .definition;
                    validate_phase_sequence(id, targeting, phases.iter().chain(&variant.phases));
                }
            }

            ActionKindDefinition::Reaction { .. } => {}
        }
    }
}

fn validate_phase_sequence<'a>(
    id: &dyn Display,
    targeting: &TargetingDefinition,
    phases: impl Iterator<Item = &'a ActionPhaseDefinition>,
) {
    let mut previous: Option<&ActionPhaseDefinition> = None;
    for (index, phase) in phases.enumerate() {
        if phase.requires != PhaseRequirement::None {
            let Some(previous) = previous else {
                panic!(
                    "{}: the first phase cannot have `requires` if there is no previous phase",
                    id
                );
            };
            let previous_is_area = match &previous.targets {
                PhaseTargetsDefinition::Shape { .. } => true,
                PhaseTargetsDefinition::Inherited => matches!(
                    targeting,
                    TargetingDefinition::Custom(custom)
                        if matches!(custom.kind, TargetingKindDefinition::Area { .. })
                ),
                PhaseTargetsDefinition::MostWoundedFriend(_) | PhaseTargetsDefinition::Actor => {
                    false
                }
            };
            assert!(
                !previous_is_area,
                "{}: phase {} has `requires` but phase {} targets an area; gate outcomes \
                 are per chosen target, not per entity. Put per-entity riders in the \
                 previous phase's payload components",
                id,
                index,
                index - 1
            );
        }
        previous = Some(phase);
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActionContextDefinition {
    MeleeMainHand,
    MeleeOffHand,
    RangedMainHand,
    RangedOffHand,
    /// A melee weapon with the Thrown property, thrown from the main hand
    ThrownMainHand,
    /// A melee weapon with the Thrown property, thrown from the off hand
    ThrownOffHand,
    Unarmed,
    Spell(ActionSpellContext),
    /// A carried item the action uses up, e.g. a potion
    Item(ItemId),
    /// A worn item's own action, offered while it is in one of the creature's
    /// slots (the Periapt of Health)
    Worn(ItemId),
}

impl From<ActionContextDefinition> for ActionContext {
    fn from(definition: ActionContextDefinition) -> Self {
        match definition {
            ActionContextDefinition::MeleeMainHand => {
                ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
            }
            ActionContextDefinition::MeleeOffHand => {
                ActionContext::melee_weapon(EquipmentSlot::MeleeOffHand)
            }
            ActionContextDefinition::RangedMainHand => {
                ActionContext::ranged_weapon(EquipmentSlot::RangedMainHand)
            }
            ActionContextDefinition::RangedOffHand => {
                ActionContext::ranged_weapon(EquipmentSlot::RangedOffHand)
            }
            ActionContextDefinition::ThrownMainHand => {
                ActionContext::thrown_weapon(EquipmentSlot::MeleeMainHand)
            }
            ActionContextDefinition::ThrownOffHand => {
                ActionContext::thrown_weapon(EquipmentSlot::MeleeOffHand)
            }
            ActionContextDefinition::Unarmed => ActionContext::unarmed_attack(),
            ActionContextDefinition::Item(id) => ActionContext::item(id),
            ActionContextDefinition::Worn(id) => ActionContext::worn(id),
            ActionContextDefinition::Spell(ActionSpellContext {
                id,
                source,
                level,
                ritual,
            }) => {
                if ritual {
                    ActionContext::ritual(id, source, level)
                } else {
                    ActionContext::spell(id, source, level)
                }
            }
        }
    }
}

impl From<ActionDefinition> for Action {
    fn from(value: ActionDefinition) -> Self {
        let contexts = if value.contexts.is_empty() {
            vec![ActionContext::default()]
        } else {
            value.contexts.into_iter().map(Into::into).collect()
        };

        if let Some(reaction_trigger) = &value.reaction_trigger {
            reaction_trigger.validate_targets(&value.id, &value.targeting);
        }

        Action {
            id: value.id,
            description: value.description,
            summary: value.summary,
            kind: value.kind.into(),
            resource_cost: value.resource_cost,
            targeting: value.targeting.function(),
            cooldown: value.cooldown,
            contexts,
            reaction_trigger: value.reaction_trigger.map(Into::into),
            timeline: value.timeline,
            usability: value.usability.map(|usability| usability.function()),
            target_usability: value
                .target_usability
                .map(|target_usability| target_usability.function()),
            charge: value.charge,
            item_charges: value.item_charges,
            item_uses: value.item_uses,
            destroys_item: value.destroys_item,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DamageOnFailureDefinition {
    Half,
    Custom(DamageEquation),
}

impl From<DamageOnFailureDefinition> for DamageOnFailure {
    fn from(value: DamageOnFailureDefinition) -> Self {
        match value {
            DamageOnFailureDefinition::Half => DamageOnFailure::Half,
            DamageOnFailureDefinition::Custom(damage_equation) => {
                DamageOnFailure::Custom(damage_equation.function)
            }
        }
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ActionConditionDefinition {
    AttackRoll {
        attack_roll: AttackRollDefinition,
    },
    SavingThrow {
        saving_throw: SavingThrowDefinition,
    },
    /// Made by the actor rather than the target, and succeeds when the check
    /// does (e.g. Help's DC 10 Wisdom (Medicine) check to stabilize a creature)
    SkillCheck {
        skill_check: SkillCheckDefinition,
    },
    /// The Escape action's check: the actor's check with this skill against the
    /// escape DC of the grapple that holds it
    EscapeCheck {
        escape_check: Skill,
    },
    /// The actor's check with this skill to break the vines of Ensnaring Strike that hold
    /// the target, against the spell save DC they were laid with
    BreakVines {
        break_vines: Skill,
    },
    /// The actor's check with this skill to see through the phantasm of Phantasmal Force in
    /// the target's mind, against the spell save DC it was made with
    StudyPhantasm {
        study_phantasm: Skill,
    },
}

impl From<ActionConditionDefinition> for ActionCondition {
    fn from(value: ActionConditionDefinition) -> Self {
        match value {
            ActionConditionDefinition::AttackRoll { attack_roll } => {
                ActionCondition::AttackRoll(attack_roll.function)
            }
            ActionConditionDefinition::SavingThrow { saving_throw } => {
                ActionCondition::SavingThrow(saving_throw.function)
            }
            ActionConditionDefinition::SkillCheck { skill_check } => {
                ActionCondition::SkillCheck(skill_check.into())
            }
            ActionConditionDefinition::EscapeCheck { escape_check } => {
                ActionCondition::EscapeCheck(escape_check)
            }
            ActionConditionDefinition::BreakVines { break_vines } => {
                ActionCondition::BreakVines(break_vines)
            }
            ActionConditionDefinition::StudyPhantasm { study_phantasm } => {
                ActionCondition::StudyPhantasm(study_phantasm)
            }
        }
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TrajectoryTemplateDefinition {
    Ray,
    Parabola,
}

#[derive(Clone, Serialize, Deserialize, Default, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PayloadDeliveryDefinition {
    #[default]
    Immediate,
    Projectile {
        trajectory: TrajectoryTemplateDefinition,
        velocity: VelocityExpressionDefinition,
    },
}

impl From<PayloadDeliveryDefinition> for PayloadDelivery {
    fn from(value: PayloadDeliveryDefinition) -> Self {
        match value {
            PayloadDeliveryDefinition::Immediate => PayloadDelivery::Immediate,
            PayloadDeliveryDefinition::Projectile {
                trajectory,
                velocity,
            } => PayloadDelivery::Projectile {
                trajectory: match trajectory {
                    TrajectoryTemplateDefinition::Ray => ProjectileTrajectory::Ray {
                        velocity: velocity.evaluate_without_variables().unwrap(),
                    },
                    TrajectoryTemplateDefinition::Parabola => ProjectileTrajectory::Parabola {
                        launch_velocity: velocity.evaluate_without_variables().unwrap(),
                    },
                },
            },
        }
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DisplacementTemplateDefinition {
    Teleport,
    Push {
        distance: LengthExpressionDefinition,
    },
    Pull {
        distance: LengthExpressionDefinition,
    },
}

impl Evaluable for DisplacementTemplateDefinition {
    type Output = DisplacementTemplate;

    fn evaluate(
        &self,
        world: &World,
        entity: Entity,
        action_context: &ActionContext,
        variables: &VariableMap,
    ) -> Result<Self::Output, EvaluationError> {
        match self {
            DisplacementTemplateDefinition::Teleport => Ok(DisplacementTemplate::Teleport),

            DisplacementTemplateDefinition::Push { distance } => Ok(DisplacementTemplate::Push {
                distance: distance.evaluate(world, entity, action_context, variables)?,
            }),

            DisplacementTemplateDefinition::Pull { distance } => Ok(DisplacementTemplate::Pull {
                distance: distance.evaluate(world, entity, action_context, variables)?,
            }),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EffectIfFailedBy {
    pub by: u32,
    pub effect: EffectInstanceTemplate,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ActionPayloadComponentDefinition {
    /// Damage, unless the target has `drops_to_zero_at_most` Hit Points or fewer
    /// when the condition succeeds: then it drops to 0 Hit Points instead, a loss
    /// of Hit Points rather than damage (the Sea Hag's Death Glare: "If the
    /// target has 20 Hit Points or fewer, it drops to 0 Hit Points. Otherwise,
    /// the target takes 13 (3d8) Psychic damage")
    DamageOrDrop {
        damage: DamageEquation,
        drops_to_zero_at_most: u32,
    },
    DamageFailure {
        damage: DamageEquation,
        damage_on_failure: Option<DamageOnFailureDefinition>,
    },
    Damage {
        damage: DamageEquation,
    },
    Effect {
        effect: EffectInstanceTemplate,
    },
    /// An effect only a target that fails its save by `by` or more has, besides what every
    /// failure does (the Pseudodragon's Sting: "Failure by 5 or More")
    EffectIfFailedBy {
        effect_if_failed_by: EffectIfFailedBy,
    },
    Healing {
        healing: HealEquation,
    },
    Reaction {
        reaction: ReactionBodyDefinition,
    },
    Displacement {
        displacement: DisplacementTemplateDefinition,
    },
    /// Changes the target's life state when the condition succeeds
    LifeState {
        life_state: LifeStateChange,
    },
    /// Ends a condition on the target when the condition succeeds, together with
    /// the effect that imposed it (e.g. Lesser Restoration ending Paralyzed ends
    /// Hold Person)
    EndCondition {
        end_condition: EffectId,
    },
    /// Ends a condition on the acting creature when the condition succeeds, only
    /// the instances the target laid on it, each with the effect that imposed it
    /// and its children (the Escape action: "nat20_core::effect.condition.grappled"
    /// from the targeted grappler; another grappler's hold stays)
    EndConditionFromTarget {
        end_condition_from_target: EffectId,
    },
    /// Makes items or coin in the target's pack when the condition succeeds
    Make {
        make: Made,
    },
    /// Rolls on a table when the condition succeeds: what the row makes goes into the
    /// target's pack, and the rest of it is told (the Robe of Useful Items)
    Table {
        table: RollTable,
    },
    /// Calls a creature to the actor's side when the condition succeeds
    Summon {
        summon: Summon,
    },
    Script {
        #[serde(deserialize_with = "script::action_payload")]
        script: ScriptId,
    },
}

impl From<ActionPayloadComponentDefinition> for ActionPayloadComponent {
    fn from(value: ActionPayloadComponentDefinition) -> Self {
        match value {
            ActionPayloadComponentDefinition::DamageOrDrop {
                damage,
                drops_to_zero_at_most,
            } => ActionPayloadComponent::Damage {
                damage: damage.function,
                damage_on_failure: None,
                drops_to_zero_at_most: Some(drops_to_zero_at_most),
            },
            ActionPayloadComponentDefinition::Damage { damage } => ActionPayloadComponent::Damage {
                damage: damage.function,
                damage_on_failure: None,
                drops_to_zero_at_most: None,
            },
            ActionPayloadComponentDefinition::DamageFailure {
                damage,
                damage_on_failure,
            } => ActionPayloadComponent::Damage {
                damage: damage.function,
                damage_on_failure: damage_on_failure.map(Into::into),
                drops_to_zero_at_most: None,
            },
            ActionPayloadComponentDefinition::Effect { effect } => {
                ActionPayloadComponent::Effect(effect)
            }
            ActionPayloadComponentDefinition::EffectIfFailedBy {
                effect_if_failed_by: EffectIfFailedBy { by, effect },
            } => ActionPayloadComponent::EffectIfFailedBy { by, effect },
            ActionPayloadComponentDefinition::Healing { healing } => {
                ActionPayloadComponent::Healing(healing.function)
            }
            ActionPayloadComponentDefinition::Reaction { reaction } => {
                ActionPayloadComponent::Reaction(reaction.into())
            }
            ActionPayloadComponentDefinition::Script { script } => {
                ActionPayloadComponent::Script(script)
            }
            ActionPayloadComponentDefinition::Displacement { displacement } => {
                ActionPayloadComponent::Displacement(Arc::new(
                    move |world, entity, action_context| {
                        displacement
                            .evaluate(world, entity, action_context, &PARSER_VARIABLES)
                            .unwrap()
                    },
                ))
            }
            ActionPayloadComponentDefinition::LifeState { life_state } => {
                ActionPayloadComponent::LifeState(life_state)
            }
            ActionPayloadComponentDefinition::EndCondition { end_condition } => {
                ActionPayloadComponent::EndCondition(end_condition)
            }
            ActionPayloadComponentDefinition::EndConditionFromTarget {
                end_condition_from_target,
            } => ActionPayloadComponent::EndConditionFromTarget(end_condition_from_target),
            ActionPayloadComponentDefinition::Make { make } => ActionPayloadComponent::Make(make),
            ActionPayloadComponentDefinition::Table { table } => {
                ActionPayloadComponent::Table(Arc::new(table))
            }
            ActionPayloadComponentDefinition::Summon { summon } => {
                ActionPayloadComponent::Summon(Arc::new(summon))
            }
        }
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct ActionPayloadDefinition {
    #[serde(default)]
    pub components: Vec<ActionPayloadComponentDefinition>,
    pub delivery: PayloadDeliveryDefinition,
    /// The engine records the action and resolves its condition, but its effect
    /// is told rather than modelled (e.g. Prestidigitation). A narrated payload
    /// has no components; any other payload needs at least one
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub narrated: bool,
}

/// How a phase derives its targets. Follow-up phases never re-select targets;
/// they either inherit the action's chosen targets or expand each of them into
/// the entities inside a shape centered on it (e.g. Ice Knife's 5 ft AoE damage).
#[derive(Clone, Serialize, Deserialize, Default, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PhaseTargetsDefinition {
    #[default]
    Inherited,
    Shape(AreaShapeDefinition),
    /// The one creature friendly to the actor, itself included, that needs healing
    /// most inside a shape centered on each chosen target (Land's Aid: "One creature
    /// of your choice in that area regains 2d6 Hit Points"). None if no one there has
    /// lost Hit Points. The action's own `allowed_targets` don't apply to it
    MostWoundedFriend(AreaShapeDefinition),
    Actor,
}

fn shape_function(shape: AreaShapeDefinition) -> Arc<AreaShapeFunction> {
    Arc::new(move |world, entity, action_context| {
        shape
            .evaluate(world, entity, action_context, &PARSER_VARIABLES)
            .unwrap()
    })
}

impl From<PhaseTargetsDefinition> for PhaseTargets {
    fn from(value: PhaseTargetsDefinition) -> Self {
        match value {
            PhaseTargetsDefinition::Inherited => PhaseTargets::Inherited,
            PhaseTargetsDefinition::Shape(shape) => PhaseTargets::Shape(shape_function(shape)),
            PhaseTargetsDefinition::MostWoundedFriend(shape) => {
                PhaseTargets::MostWoundedFriend(shape_function(shape))
            }
            PhaseTargetsDefinition::Actor => PhaseTargets::Actor,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct ActionPhaseDefinition {
    /// Gate on the previous phase's condition outcome (per target)
    #[serde(default)]
    pub requires: PhaseRequirement,
    #[serde(default)]
    pub condition: Option<ActionConditionDefinition>,
    /// Only an unwilling target takes the condition's saving throw (Enlarge/Reduce: "If the
    /// target is an unwilling creature, it can make a Constitution saving throw"). A target
    /// whose attitude to the actor is friendly, the actor included, is willing
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unwilling_only: bool,
    pub payload: ActionPayloadDefinition,
    #[serde(default)]
    pub targets: PhaseTargetsDefinition,
}

impl From<ActionPhaseDefinition> for ActionPhaseSpec {
    fn from(value: ActionPhaseDefinition) -> Self {
        let components = value
            .payload
            .components
            .into_iter()
            .map(Into::into)
            .collect();
        let delivery = value.payload.delivery.into();
        let payload = if value.payload.narrated {
            ActionPayload::narrated(components, delivery)
        } else {
            ActionPayload::new(components, delivery)
        };

        ActionPhaseSpec {
            requires: value.requires,
            condition: value.condition.map_or(ActionCondition::None, Into::into),
            unwilling_only: value.unwilling_only,
            payload: payload.unwrap(),
            targets: value.targets.into(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct ActionVariantDefinition {
    pub id: ActionVariantId,
    pub description: String,
    /// Appended to the parent's shared `phases`
    pub phases: Vec<ActionPhaseDefinition>,
    /// Checked when this variant is chosen, on top of the parent's `usability`
    /// (e.g. Help can only assist with a skill you are proficient in)
    #[serde(default)]
    pub usability: Option<ActionUsabilityDefinition>,
}

impl From<ActionVariantDefinition> for ActionVariant {
    fn from(value: ActionVariantDefinition) -> Self {
        Self {
            id: value.id,
            description: value.description,
            phases: value.phases.into_iter().map(Into::into).collect(),
            usability: value.usability.map(|usability| usability.function()),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActionKindDefinition {
    Standard {
        phases: Vec<ActionPhaseDefinition>,
    },
    Variant {
        /// The phases every variant shares, run before the chosen variant's own
        #[serde(default)]
        phases: Vec<ActionPhaseDefinition>,
        variants: Vec<ActionVariantId>,
    },
    Reaction {
        body: ReactionBodyDefinition,
    },
}

impl From<ActionKindDefinition> for ActionKind {
    fn from(spec: ActionKindDefinition) -> Self {
        match spec {
            ActionKindDefinition::Standard { phases } => ActionKind::Standard {
                phases: phases.into_iter().map(Into::into).collect(),
            },

            ActionKindDefinition::Variant { phases, variants } => ActionKind::Variant {
                phases: phases.into_iter().map(Into::into).collect(),
                variants,
            },

            ActionKindDefinition::Reaction { body } => ActionKind::Reaction { body: body.into() },
        }
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActionUsabilityDefinition {
    Script(#[serde(deserialize_with = "script::action_usability")] ScriptId),
    /// The actor must be proficient in this skill
    SkillProficiency(Skill),
    /// The actor must have this feat, e.g. a Beast form a Druid has learned
    Feat(FeatId),
}

impl ActionUsabilityDefinition {
    pub fn function(&self) -> Arc<ActionUsabilityFunction> {
        match self {
            ActionUsabilityDefinition::Script(script_id) => Arc::new({
                let script_id = script_id.clone();
                move |engine_state, entity, action_id, action_context| {
                    systems::scripts::evaluate_action_usability(
                        &script_id,
                        engine_state,
                        entity,
                        action_id,
                        action_context,
                    )
                }
            }),

            ActionUsabilityDefinition::SkillProficiency(skill) => Arc::new({
                let skill = *skill;
                move |engine_state, entity, _action_id, _action_context| {
                    let skills =
                        systems::helpers::get_component::<SkillSet>(&engine_state.world, entity);
                    match skills.get(&skill).proficiency().map(|p| p.level()) {
                        Some(ProficiencyLevel::Proficient | ProficiencyLevel::Expertise) => None,
                        _ => Some(format!("Requires proficiency in {}", skill)),
                    }
                }
            }),

            ActionUsabilityDefinition::Feat(feat) => Arc::new({
                let feat = feat.clone();
                move |engine_state, entity, _action_id, _action_context| {
                    (!systems::feats::feats(&engine_state.world, entity).contains(&feat))
                        .then(|| "You haven't learned this".to_string())
                }
            }),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TargetUsabilityDefinition {
    Script(#[serde(deserialize_with = "script::target_usability")] ScriptId),
}

impl TargetUsabilityDefinition {
    pub fn function(&self) -> Arc<TargetUsabilityFunction> {
        match self {
            TargetUsabilityDefinition::Script(script_id) => Arc::new({
                let script_id = script_id.clone();
                move |engine_state, entity, target, action_id, action_context| {
                    systems::scripts::evaluate_target_usability(
                        &script_id,
                        engine_state,
                        entity,
                        target,
                        action_id,
                        action_context,
                    )
                }
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Result<ActionContext, serde_json::Error> {
        serde_json::from_str::<ActionContextDefinition>(json).map(Into::into)
    }

    #[test]
    fn weapon_context() {
        assert_eq!(
            parse(r#""melee_main_hand""#).unwrap(),
            ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
        );
        assert_eq!(
            parse(r#""unarmed""#).unwrap(),
            ActionContext::unarmed_attack()
        );
    }

    #[rstest::rstest]
    #[case::non_hand_slot(r#""armor""#)]
    #[case::unarmed_with_slot(r#"{"unarmed": "melee_main_hand"}"#)]
    #[case::old_shape(r#"{"attack": {"kind": "melee_weapon", "slot": "melee_main_hand"}}"#)]
    #[case::kind_and_slot(r#"{"weapon": "melee_main_hand"}"#)]
    #[case::carried_item(r#"{"carried": "nat20_core::item.dagger"}"#)]
    fn malformed_context_doesnt_parse(#[case] json: &str) {
        assert!(parse(json).is_err());
    }
}
