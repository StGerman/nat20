use std::{
    collections::{HashMap, HashSet},
    fmt::Debug,
    hash::Hash,
};

use hecs::{Entity, World};
use indexmap::IndexMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tracing::debug;
use uuid::Uuid;

use crate::{
    components::{
        actions::action::{ActionConditionResolution, ActionSpellContext},
        d20::{D20CheckDC, D20CheckKind, D20CheckKindTag},
        damage::AttackSource,
        dice::DiceSet,
        effects::attack_rider::AttackRiderDefinition,
        effects::grapple::GrappleTemplate,
        effects::hooks::{
            ActionHook, ActionResultHook, ActionUsabilityHook, ApplyEffectHook, ArmorClassHook,
            AttackedHook, D20CheckHooks, DamageOnFailureHook, DamageRollHook, DamageRollResultHook,
            DeathHook, EffectLifetimeHook, HealingHook, PostDamageMitigationHook,
            PreDamageMitigationHook, PreDeathHook, ResourceCostHook, RestHook, SpeedHook,
            TurnStartHook, UnapplyEffectHook,
        },
        health::undead_fortitude::UndeadFortitudeDefinition,
        id::{
            ActionId, EffectId, EntityIdentifier, IdProvider, ItemId, ResourceId, ScriptId, SpellId,
        },
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
        skill::Skill,
        time::{TimeDuration, TimeStep, TurnBoundary},
    },
    engine::event::{
        CallbackResult, EventCallback, EventFilter, EventKind, EventKindTag, ListenerSource,
    },
    registry::{
        registry::EffectsRegistry,
        serialize::{effect::EffectDefinition, script},
    },
    systems,
};

pub type EffectsMap = IndexMap<EffectInstanceId, EffectInstance>;

#[derive(Clone, Deserialize)]
#[serde(from = "EffectDefinition")]
pub struct Effect {
    pub id: EffectId,
    pub kind: EffectKind,
    pub description: String,
    pub replaces: Option<EffectId>,
    pub children: Vec<EffectId>,
    pub stacking_policy: EffectStackingPolicy,

    pub actions: Vec<EffectGrantedAction>,

    /// End conditions intrinsic to the effect (e.g. Rage ends when donning
    /// Heavy armor), instantiated for every application. Per-cast conditions
    /// (e.g. Hold Person's repeat save against the caster's DC) live on the
    /// `EffectInstanceTemplate` instead.
    pub end_conditions: Vec<EffectEndCondition>,

    // TODO: Do we need to differentiate between when an effect explicitly expires and when
    // the effect is removed from the character?
    // pub on_expire: EffectHook,
    pub on_apply: Option<ApplyEffectHook>,
    pub on_unapply: Option<UnapplyEffectHook>,
    pub on_effect_lifetime: Option<EffectLifetimeHook>,
    pub on_turn_start: Option<TurnStartHook>,
    pub on_skill_check: HashMap<Skill, D20CheckHooks>,
    pub on_saving_throw: HashMap<SavingThrowKind, D20CheckHooks>,
    pub on_attack_roll: HashMap<AttackSource, D20CheckHooks>,
    pub on_attacked: Option<AttackedHook>,
    pub on_armor_class: Option<ArmorClassHook>,
    pub on_speed: Option<SpeedHook>,
    pub pre_damage_roll: Option<DamageRollHook>,
    pub post_damage_roll: Option<DamageRollResultHook>,
    pub on_healing: Option<HealingHook>,
    pub on_damage_on_failure: Option<DamageOnFailureHook>,
    pub on_action: Option<ActionHook>,
    pub on_action_result: Option<ActionResultHook>,
    pub on_resource_cost: Option<ResourceCostHook>,
    pub on_action_usability: Option<ActionUsabilityHook>,
    pub pre_damage_mitigation: Option<PreDamageMitigationHook>,
    pub post_damage_mitigation: Option<PostDamageMitigationHook>,
    pub pre_death: Option<PreDeathHook>,
    pub on_death: Option<DeathHook>,
    pub on_rest: Option<RestHook>,

    /// The rider bound to one of the creature's attacks, kept so a stat block's
    /// stated save DC can be read back
    pub attack_rider: Option<AttackRiderDefinition>,

    /// A save that leaves the creature at 1 Hit Point when damage reduces it to 0
    /// (the Zombie's Undead Fortitude)
    pub undead_fortitude: Option<UndeadFortitudeDefinition>,

    /// The creature is a swarm (the Swarm of Rats' Swarm trait): it may share
    /// another creature's space, and it regains no Hit Points and gains no
    /// Temporary Hit Points ([`crate::systems::swarm`])
    pub swarm: bool,

    /// While the effect lasts the creature can't regain Hit Points (the Mummy's
    /// curse, the Bearded Devil's Beard poison): healing leaves its Hit Points
    /// as they are ([`crate::systems::health::heal`])
    pub cant_regain_hit_points: bool,

    /// While the effect lasts a Long Rest doesn't return the creature's decreased
    /// Hit Point maximum to normal (the Mummy's curse)
    pub holds_hit_point_maximum: bool,

    /// A spell that restores Hit Points to the creature ends the effect (the
    /// Bearded Devil's infernal wound: "The wound closes [...] after a spell
    /// restores Hit Points to the target")
    pub ends_on_spell_healing: bool,

    /// The effect is an injury: it ends once the creature is back at its Hit Point
    /// maximum ([`crate::systems::injury`])
    pub ends_at_full_hit_points: bool,

    /// The effect holds only with its children: a creature immune to one of them
    /// gets none of it, and the end of a child ends it (the Bearded Devil's Beard
    /// poison: no Poisoned, no hold on healing)
    pub requires_children: bool,

    /// The children the effect holds only with when not all of them
    /// (`requires_children`): the Chuul's tentacles hold with their Poisoned,
    /// not with their Paralyzed
    pub requires: Vec<EffectId>,

    /// The save action the creature's death sets off (the Magmin's Death Burst:
    /// "The magmin explodes when it dies"), kept so a stat block's stated save
    /// can be read back ([`crate::components::effects::death_action`])
    pub death_action: Option<ActionId>,

    /// The effect has no duration but ends when an action ends it by name
    /// ([`crate::systems::effects::end_condition`]), even when laid permanent
    /// (Burning: "As an action, you can extinguish fire on yourself")
    pub lasts_until_ended: bool,

    /// The effect ends on its creature immediately after it makes an attack
    /// roll, deals damage or casts a spell ([`crate::systems::invisible`])
    pub ends_on_attack_damage_or_spell: bool,

    /// The creature sees what has the Invisible condition as if it were visible
    /// ([`crate::systems::vision::can_see`])
    pub sees_invisible: bool,
    /// The creature is on the Ethereal Plane ([`crate::systems::ethereal`])
    pub ethereal: bool,
    /// How far the creature sees into the Ethereal Plane from the Material Plane, and back,
    /// in feet, 0 for no such sight ([`crate::systems::ethereal`])
    pub sees_ethereal_feet: u32,
    /// The creature can't benefit from the Invisible condition
    /// ([`crate::systems::vision::invisible_to`])
    pub bars_invisible_benefit: bool,
    /// The effect's applier always knows where the creature is, and the creature can't
    /// benefit from the Invisible condition against it (Mind Spike;
    /// [`crate::systems::vision::invisible_to`])
    pub known_to_applier: bool,
    /// The creature's Armor Class is at least this (Barkskin)
    pub armor_class_at_least: Option<i32>,
    /// The spell that lays the effect "ends early if you cast it again": an earlier cast's,
    /// by the same caster, ends on whatever creature it is (Magic Weapon)
    pub ends_when_cast_again: bool,
    /// The creature sees normally in Dim Light and Darkness within this many feet of
    /// itself, 0 for no such sight (Devil's Sight; [`crate::systems::vision::light_seen`])
    pub sees_in_darkness_feet: u32,
    /// The effect is a told spell's whose sound or image is put within this many feet of
    /// its caster, 0 for none (Minor Illusion, Silent Image). No rule here reads it: whoever
    /// says where the illusion is holds the place to it
    pub illusion_within_feet: u32,

    /// A die the creature holds, given by another, to add to one failed D20 Test of
    /// its own; the effect ends when it is rolled ([`crate::systems::held_die`])
    pub held_die: Option<DiceSet>,

    /// The creature is swallowed by the effect's applier
    /// ([`crate::components::effects::swallow`])
    pub swallow: Option<crate::components::effects::swallow::SwallowDefinition>,

    /// The creature can't breathe ([`crate::systems::exhaustion::suffocate`])
    pub suffocating: bool,

    /// What the effect's applier can't use while it lasts
    /// ([`crate::components::effects::swallow`])
    pub bars_applier: Option<crate::components::effects::swallow::BarsDefinition>,

    /// What the effect's own creature can't use while it lasts, a form's bars
    /// ([`crate::components::effects::swallow`])
    pub bars: Option<crate::components::effects::swallow::BarsDefinition>,

    /// The applier takes half the damage dealt to it and this creature the same
    /// ([`crate::components::effects::swallow`])
    pub shares_applier_damage: bool,

    /// The web the effect holds its creature with, until the web is destroyed
    /// ([`crate::components::effects::web`])
    pub web: Option<crate::components::effects::web::WebDefinition>,

    /// The save action the creature forces on another creature that starts its
    /// turn near it, with this creature as its actor
    /// ([`crate::components::effects::aura`])
    pub turn_start_aura: Option<ActionId>,

    /// What the creature and its allies near it have on Initiative rolls
    /// ([`crate::components::effects::aura::initiative_check`])
    pub initiative_aura: Option<crate::components::effects::aura::InitiativeAura>,

    /// The size the creature has while the effect lasts, a form it shape-shifts
    /// into ([`crate::components::effects::form`])
    pub size: Option<crate::components::species::CreatureSize>,

    /// The Fly Speed, in feet, the creature has while the effect lasts, 0 for none: a form it
    /// shape-shifts into ([`crate::systems::movement::speed`])
    pub fly_speed_feet: Option<f32>,

    /// The categories up, or down when negative, the creature's size is stepped while the
    /// effect lasts ([`crate::systems::size`])
    pub size_step: i32,

    /// The Beast stat block whose form the creature takes while the effect lasts
    /// (Wild Shape; [`crate::components::effects::form`])
    pub form: Option<crate::components::id::MonsterId>,

    /// A creature that hits the effect's creature in melee sticks to it, Grappled
    /// ([`crate::components::effects::adhesive`])
    pub adhesive: Option<crate::components::effects::adhesive::AdhesiveDefinition>,

    /// A nonmagical weapon that damages the effect's creature by touching it wears
    /// down ([`crate::systems::wear`])
    pub corrosive_form: bool,

    /// A creature that hits the effect's creature in melee takes this
    /// ([`crate::components::effects::contact_damage`])
    pub contact_damage: Option<crate::components::effects::contact_damage::ContactDamage>,

    /// Damage of these types lays an effect on the creature
    /// ([`crate::components::effects::damage_lays`])
    pub damage_lays: Option<crate::components::effects::damage_lays::DamageLays>,
    /// What the creature leaves on a corpse it made ([`crate::components::effects::rises`])
    pub slain_rise: Option<crate::components::effects::rises::SlainRise>,
    /// What the end of the creature's turn does to everybody near it
    /// ([`crate::components::effects::turn_damage`])
    pub emanation_at_turn_end: Option<crate::components::effects::turn_damage::Emanation>,
    /// What the creature takes at the start of each turn of whoever laid this
    /// ([`crate::components::effects::turn_damage`])
    pub damage_at_applier_turn_start: Option<crate::registry::serialize::effect::TurnStartDamage>,

    /// The creature splits in two when it is cut or Bloodied ([`crate::systems::split`])
    pub split: Option<crate::systems::split::SplitDefinition>,
    /// Things the effect makes, which are gone when it ends ([`crate::systems::made_items`])
    pub brings: Option<crate::systems::made_items::BringsDefinition>,
    /// Creatures of one kind that come near obey the effect's creature ([`crate::systems::called::music`])
    pub sways: Option<crate::systems::called::music::SwaysDefinition>,

    /// While the effect lasts its creature has eaten for the day ([`crate::systems::exhaustion`])
    pub nourishes: bool,

    /// The effect compels the creature: whoever laid it makes its decisions on its turn
    /// ([`crate::systems::compelled`])
    pub compelled: Option<crate::components::effects::compelled::CompelledDefinition>,
    /// The creature stands up compelled when it would fall in a fight
    /// ([`crate::systems::compelled::rise`])
    pub curse: Option<crate::components::effects::compelled::CurseDefinition>,

    /// Conditions the creature is immune to while the effect lasts, by word
    /// (Petrified: "You have Immunity to the Poisoned condition")
    pub condition_immunities: Vec<String>,

    /// The effect a second failed save against this one turns it into: the
    /// failed repeat save, or a new failure while the creature has it (the
    /// Basilisk's Petrifying Gaze: "Second Failure: The target has the Petrified
    /// condition instead of the Restrained condition")
    pub second_failure: Option<EffectId>,
    /// The effect is a thing with a place on the map
    pub thing: Option<crate::components::effects::thing::ThingDefinition>,
}

impl Effect {
    pub fn new(id: EffectId, kind: EffectKind, description: String) -> Self {
        Self {
            id,
            kind,
            description,
            replaces: None,
            children: Vec::new(),
            stacking_policy: EffectStackingPolicy::default(),

            actions: Vec::new(),
            end_conditions: Vec::new(),

            on_apply: None,
            on_unapply: None,
            on_effect_lifetime: None,
            on_turn_start: None,
            on_skill_check: HashMap::new(),
            on_saving_throw: HashMap::new(),
            on_attack_roll: HashMap::new(),
            on_attacked: None,
            on_armor_class: None,
            on_speed: None,
            pre_damage_roll: None,
            post_damage_roll: None,
            on_healing: None,
            on_damage_on_failure: None,
            on_action: None,
            on_action_result: None,
            on_resource_cost: None,
            on_action_usability: None,
            pre_damage_mitigation: None,
            post_damage_mitigation: None,
            pre_death: None,
            on_death: None,
            on_rest: None,
            attack_rider: None,
            undead_fortitude: None,
            swarm: false,
            cant_regain_hit_points: false,
            holds_hit_point_maximum: false,
            ends_on_spell_healing: false,
            ends_at_full_hit_points: false,
            requires_children: false,
            requires: Vec::new(),
            death_action: None,
            lasts_until_ended: false,
            ends_on_attack_damage_or_spell: false,
            sees_invisible: false,
            ethereal: false,
            suffocating: false,
            sees_ethereal_feet: 0,
            bars_invisible_benefit: false,
            known_to_applier: false,
            armor_class_at_least: None,
            ends_when_cast_again: false,
            sees_in_darkness_feet: 0,
            illusion_within_feet: 0,
            held_die: None,
            swallow: None,
            bars_applier: None,
            bars: None,
            shares_applier_damage: false,
            web: None,
            turn_start_aura: None,
            initiative_aura: None,
            size: None,
            fly_speed_feet: None,
            size_step: 0,
            form: None,
            adhesive: None,
            corrosive_form: false,
            contact_damage: None,
            damage_lays: None,
            slain_rise: None,
            emanation_at_turn_end: None,
            damage_at_applier_turn_start: None,
            split: None,
            brings: None,
            sways: None,
            nourishes: false,
            compelled: None,
            curse: None,
            condition_immunities: Vec::new(),
            second_failure: None,
            thing: None,
        }
    }

    pub fn id(&self) -> &EffectId {
        &self.id
    }

    /// Whether the effect holds only with its child `child`: every child with
    /// `requires_children`, those it names in `requires` otherwise
    pub fn requires_child(&self, child: &EffectId) -> bool {
        self.requires_children || self.requires.contains(child)
    }
}

impl IdProvider for Effect {
    type Id = EffectId;

    fn id(&self) -> &Self::Id {
        &self.id
    }
}

/// How to handle multiple instances of an effect with the same ID applied to
/// the same entity
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EffectStackingPolicy {
    #[default]
    Stack,
    Replace,
    RefreshDuration,
}

pub type EffectInstanceId = Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EffectInstance {
    pub instance_id: EffectInstanceId,
    pub effect_id: EffectId,
    pub source: ModifierSource,
    applier: Option<EntityIdentifier>,
    pub action_resolution: ActionConditionResolution,
    pub lifetime: EffectLifetime,
    pub parent: Option<EffectInstanceId>,
    pub children: HashSet<EffectInstanceId>,
    pub end_condition: Option<EffectEndCondition>,
    /// The grapple this instance holds its creature by (a Grappled condition
    /// laid by a block's attack or action), with the applier as the grappler
    #[serde(default)]
    pub grapple: Option<GrappleTemplate>,
    /// The damage the web of this instance has taken, for an effect with a web
    /// ([`crate::components::effects::web`])
    #[serde(default)]
    pub web_damage: u32,
    /// The ends of its swallower's turns this instance has seen, for a swallow
    /// whose damage comes once, at the end of the swallower's next turn
    /// ([`crate::components::effects::swallow`])
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub swallower_turn_ends: u32,
    /// The spell that laid this instance, with the level it was cast at and how its
    /// applier knows it: what its later rolls scale with (Searing Smite's burning,
    /// Heroism's Temporary Hit Points)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell: Option<ActionSpellContext>,
    /// The item of the creature's that the spell was laid on (Magic Weapon's weapon, the
    /// metal of Heat Metal); see [`crate::systems::enchanted_items`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemId>,
    /// Where a thing the effect makes stands, for a thing that stays where it was made; see
    /// [`crate::systems::phantasm`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<parry3d::na::Point3<f32>>,
    /// The course the creature was told to follow (Suggestion);
    /// see [`crate::systems::compelled::set_words`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// The save its caster's spell asks of whoever strikes the creature it wards, as it stood at
    /// the casting; see [`crate::systems::sanctuary`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ward: Option<D20CheckDC>,
    /// Why it is about to end, for an effect that compels
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compulsion_end: Option<crate::components::effects::compelled::CompulsionEnd>,
    /// Where the thing is that the effect put in the world
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thing: Option<crate::components::effects::thing::Thing>,
}

fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

impl EffectInstance {
    fn new(
        effect_id: EffectId,
        source: ModifierSource,
        lifetime: EffectLifetime,
        applier: Option<EntityIdentifier>,
        action_resolution: ActionConditionResolution,
        end_condition: Option<EffectEndCondition>,
    ) -> Self {
        Self {
            instance_id: Uuid::new_v4(),
            effect_id,
            source,
            lifetime,
            applier,
            action_resolution,
            parent: None,
            children: HashSet::new(),
            end_condition,
            grapple: None,
            web_damage: 0,
            swallower_turn_ends: 0,
            spell: None,
            item: None,
            place: None,
            words: None,
            ward: None,
            compulsion_end: None,
            thing: None,
        }
    }

    pub fn applier(&self, world: &World) -> Option<Entity> {
        self.applier?.live_entity(world)
    }

    /// Whether a creature laid this instance, alive or gone since
    pub fn has_applier(&self) -> bool {
        self.applier.is_some()
    }

    /// Whether this instance ends on one of its applier's turns (the Lion's Roar:
    /// "until the start of the lion's next turn"), alive or gone since. An
    /// instance timed by its target's own turns (the Quasit's Scare, a minute
    /// with a save at the end of each of the target's turns) is not.
    pub fn timed_by_applier(&self) -> bool {
        match (&self.applier, &self.lifetime) {
            (Some(applier), EffectLifetime::TurnBoundary { entity, .. }) => *entity == applier.id(),
            _ => false,
        }
    }

    pub fn effect(&self) -> &Effect {
        EffectsRegistry::get(&self.effect_id)
            .unwrap_or_else(|| panic!("Effect definition not found for ID `{}`", self.effect_id))
    }

    pub fn advance_time(&mut self, time_step: TimeStep) {
        match self.lifetime {
            EffectLifetime::Permanent => { /* Do nothing */ }

            EffectLifetime::TurnBoundary {
                entity: life_time_entity,
                boundary: lifetime_boundary,
                ref mut remaining,
                ..
            } => {
                match time_step {
                    TimeStep::TurnBoundary {
                        entity: time_step_entity,
                        boundary: time_step_boundary,
                    } => {
                        if !(time_step_entity == life_time_entity
                            && time_step_boundary == lifetime_boundary)
                        {
                            return;
                        }
                    }
                    _ => { /* Do nothing */ }
                }
                remaining.decrement(&time_step);
            }
        }
    }

    pub fn handover_lifetime(&mut self, from: Entity, boundary: TurnBoundary, to: Entity) {
        if let EffectLifetime::TurnBoundary {
            entity,
            boundary: lifetime_boundary,
            ..
        } = &mut self.lifetime
            && *entity == from
            && *lifetime_boundary == boundary
        {
            *entity = to;
            *lifetime_boundary = TurnBoundary::Start;
        }
    }

    pub fn is_expired(&self) -> bool {
        match self.lifetime {
            EffectLifetime::Permanent => false,

            EffectLifetime::TurnBoundary { ref remaining, .. } => remaining.as_turns() == 0,
        }
    }

    pub fn is_permanent(&self) -> bool {
        matches!(self.lifetime, EffectLifetime::Permanent)
    }

    pub fn is_parent(&self) -> bool {
        self.parent.is_none()
    }

    pub fn extend_remaing_duration(&mut self, additional_duration: &TimeDuration) {
        match self.lifetime {
            EffectLifetime::Permanent => { /* Do nothing */ }

            EffectLifetime::TurnBoundary {
                duration,
                ref mut remaining,
                ..
            } => {
                let new_remaining = TimeDuration::from_turns(
                    (remaining.as_turns() + additional_duration.as_turns())
                        .min(duration.as_turns()),
                );
                *remaining = new_remaining;
            }
        }
    }

    pub fn refresh_remaining_duration(&mut self) {
        match self.lifetime {
            EffectLifetime::Permanent => { /* Do nothing */ }

            EffectLifetime::TurnBoundary {
                ref mut remaining,
                duration,
                ..
            } => {
                *remaining = duration;
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EffectInstanceTemplate {
    pub effect_id: EffectId,
    pub lifetime: EffectLifetimeTemplate,
    #[serde(default)]
    pub end_condition: Option<EffectEndCondition>,
    /// The grapple the effect holds its target by, for a Grappled condition laid
    /// by a stat block (its escape DC, range, how many the source holds and what
    /// is tied to it); none for every other effect
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grapple: Option<GrappleTemplate>,
}

impl EffectInstanceTemplate {
    /// Return multiple instantiated effects in case the effect spawns child effects.
    pub fn instantiate(
        &self,
        applier: EntityIdentifier,
        target: Entity,
        source: ModifierSource,
        action_resolution: ActionConditionResolution,
    ) -> (EffectInstanceId, EffectsMap) {
        let parent_lifetime = self.lifetime.instantiate(applier.id(), target);
        let mut parent_instance = EffectInstance::new(
            self.effect_id.clone(),
            source.clone(),
            parent_lifetime,
            Some(applier),
            action_resolution.clone(),
            self.end_condition.clone(),
        );
        parent_instance.grapple = self.grapple.clone();
        let parent_id = parent_instance.instance_id;

        let mut instances = EffectsMap::new();

        // Instantiate child effects, and what a block ties to its grapple (the
        // Crocodile's Restrained), so they start and end with the parent
        let effect_definition = self.effect();
        let tied = self.grapple.iter().flat_map(|grapple| grapple.tied.iter());
        for child_effect_id in effect_definition.children.iter().chain(tied) {
            let child_template = EffectInstanceTemplate {
                effect_id: child_effect_id.clone(),
                lifetime: self.lifetime, // Child effects inherit the same lifetime template
                end_condition: self.end_condition.clone(),
                grapple: None,
            };

            let (child_root_id, child_instances) = child_template.instantiate(
                applier,
                target,
                source.clone(),
                action_resolution.clone(),
            );

            // Register only the *root* child as a direct child of the parent
            parent_instance.children.insert(child_root_id);

            // Merge the subtree into `instances`, preserving IDs and parent links.
            // Only override the root child’s parent to point at `parent_id`.
            for (instance_id, mut instance) in child_instances {
                if instance_id == child_root_id {
                    instance.parent = Some(parent_id);
                }
                instances.insert(instance_id, instance);
            }
        }

        instances.insert(parent_id, parent_instance);
        (parent_id, instances)
    }

    pub fn effect(&self) -> &Effect {
        EffectsRegistry::get(&self.effect_id)
            .unwrap_or_else(|| panic!("Effect definition not found for ID `{}`", self.effect_id))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EffectKind {
    Buff,
    Debuff,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectLifetime {
    Permanent,

    /// Expire at Start/End of `entity`'s turn, after `remaining` boundaries.
    /// - remaining = 1 => expire at the next matching boundary
    TurnBoundary {
        entity: Entity,
        boundary: TurnBoundary,
        duration: TimeDuration,
        remaining: TimeDuration,
    },
}

impl EffectLifetime {
    pub fn duration(&self) -> TimeDuration {
        match self {
            EffectLifetime::Permanent => TimeDuration::permanent(),
            EffectLifetime::TurnBoundary { duration, .. } => *duration,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EffectEntiyReference {
    Applier,
    Target,
}

impl EffectEntiyReference {
    pub fn resolve(&self, applier: Entity, target: Entity) -> Entity {
        match self {
            EffectEntiyReference::Applier => applier,
            EffectEntiyReference::Target => target,
        }
    }
}

/// Effect lifetimes are unique in the sense that they can refer to different entities,
/// but those entities are only known at runtime. Therefore, we need a template
/// that can be instantiated into a concrete `EffectLifetime` when the effect is applied.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EffectLifetimeTemplate {
    Permanent,
    TurnBoundary {
        entity: EffectEntiyReference,
        boundary: TurnBoundary,
        duration: TimeDuration,
    },
}

impl EffectLifetimeTemplate {
    pub fn instantiate(&self, applier: Entity, target: Entity) -> EffectLifetime {
        match self {
            EffectLifetimeTemplate::Permanent => EffectLifetime::Permanent,

            EffectLifetimeTemplate::TurnBoundary {
                entity,
                boundary,
                duration,
            } => {
                let entity = match entity {
                    EffectEntiyReference::Applier => applier,
                    EffectEntiyReference::Target => target,
                };
                EffectLifetime::TurnBoundary {
                    entity,
                    boundary: *boundary,
                    duration: *duration,
                    remaining: *duration,
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EffectEndCondition {
    /// The filter that determines when this end condition is triggered.
    pub event_filter: EffectEventFilter,
    /// The action to perform when this end condition is triggered.
    pub on_trigger: EffectEndVerb,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EffectEventFilter {
    TurnBoundary {
        entity: EffectEntiyReference,
        boundary: TurnBoundary,
    },
    /// A d20 roll of a given flavor was made, optionally by and/or against a
    /// specific entity. The bread and butter of "until the next roll" effects
    /// (Studied Attacks, Vex/Sap, Sundering Blow).
    D20Check {
        kind: D20CheckKindTag,
        /// Who makes the roll. `None` matches any roller.
        #[serde(default)]
        roller: Option<EffectEntiyReference>,
        /// Who the roll is made against. Only attack rolls have a target, so a
        /// filter with `against` never matches saving throws or skill checks,
        /// nor an attack on the web holding the creature, made against the web.
        #[serde(default)]
        against: Option<EffectEntiyReference>,
        /// Only checks made with this skill. `None` matches any skill.
        skill: Option<Skill>,
    },
    Script {
        /// Event kinds this filter can match
        events: Vec<EventKindTag>,
        #[serde(deserialize_with = "script::event_filter")]
        script: ScriptId,
    },
}

impl EffectEventFilter {
    pub fn kinds(&self) -> Vec<EventKindTag> {
        match self {
            EffectEventFilter::TurnBoundary { .. } => vec![EventKindTag::TurnBoundary],
            EffectEventFilter::D20Check { .. } => vec![EventKindTag::D20CheckPerformed],
            EffectEventFilter::Script { events, .. } => events.clone(),
        }
    }

    pub fn instantiate(&self, applier: Entity, target: Entity) -> EventFilter {
        match self {
            EffectEventFilter::TurnBoundary { entity, boundary } => {
                let entity = entity.resolve(applier, target);
                EventFilter::new({
                    let entity = entity;
                    let boundary = *boundary;
                    move |event| {
                        if let EventKind::TurnBoundary {
                            entity: e,
                            boundary: b,
                        } = &event.kind
                        {
                            e.id() == entity && *b == boundary
                        } else {
                            false
                        }
                    }
                })
            }

            EffectEventFilter::D20Check {
                kind,
                roller,
                against,
                skill,
            } => {
                let kind = *kind;
                let skill = *skill;
                let roller = roller.map(|entity| entity.resolve(applier, target));
                let against = against.map(|entity| entity.resolve(applier, target));
                EventFilter::new(move |event| {
                    let EventKind::D20CheckPerformed { actor, dc, result } = &event.kind else {
                        return false;
                    };

                    if D20CheckKindTag::from(dc.kind()) != kind {
                        return false;
                    }

                    if roller.is_some_and(|roller| roller != actor.id()) {
                        return false;
                    }

                    if skill.is_some_and(|skill| dc.kind() != D20CheckKind::Skill(skill)) {
                        return false;
                    }

                    match (against, dc) {
                        (None, _) => true,
                        // An attack on the web holding the target is made against
                        // the web, not the creature (`web::attacks_web`)
                        (Some(against), D20CheckDC::AttackRoll { target, .. }) => {
                            against == target.id()
                                && !result
                                    .check
                                    .action()
                                    .is_some_and(crate::components::effects::web::attacks_web)
                        }
                        (Some(_), _) => false,
                    }
                })
            }

            EffectEventFilter::Script { events, script } => {
                let events = events.clone();
                let script = script.clone();
                EventFilter::new(move |event| {
                    events.contains(&EventKindTag::from(&event.kind))
                        && systems::scripts::evaluate_event_filter(&script, event, applier, target)
                })
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EffectEndVerb {
    /// Remove the effect instance when the event fires
    Remove,
    /// Re-roll the applying action's condition and remove the effect on a
    /// success (e.g. Hold Person's repeat save)
    RepeatApplyCondition,
    /// Remove the effect instance and lay this effect in its place, permanent and by
    /// the same applier; nothing is laid on the dead (the oil that catches: Oiled
    /// becomes Burning)
    Become(EffectId),
}

impl EffectEndVerb {
    pub fn callback(&self) -> EventCallback {
        match self {
            EffectEndVerb::Remove => remove_effect_callback(),
            EffectEndVerb::RepeatApplyCondition => repeat_apply_condition_callback(),
            EffectEndVerb::Become(effect) => become_effect_callback(effect.clone()),
        }
    }
}

fn remove_effect_callback() -> EventCallback {
    EventCallback::new(|engine_state, _event, source| {
        let ListenerSource::EffectInstance { id, entity } = source else {
            return CallbackResult::None;
        };
        systems::effects::remove_effect(engine_state, *entity, id);
        CallbackResult::None
    })
}

fn become_effect_callback(effect: EffectId) -> EventCallback {
    EventCallback::new(move |engine_state, _event, source| {
        if let ListenerSource::EffectInstance { id, entity } = source {
            systems::effects::replace_with(engine_state, *entity, id, &effect);
        }
        CallbackResult::None
    })
}

fn repeat_apply_condition_callback() -> EventCallback {
    EventCallback::new(move |engine_state, event, source| {
        let ListenerSource::EffectInstance { id, entity } = source.clone() else {
            return CallbackResult::None;
        };

        debug!(
            "Checking end condition for effect instance {:?} on entity {:?} in response to event {:?}",
            id, entity, event
        );

        let instance = systems::effects::effects(&engine_state.world, entity)
            .get(&id)
            .unwrap()
            .clone();

        // What would be left of the effect after this boundary: what the effect a second
        // failure lays lasts, whenever the save settles
        let mut after = instance;
        if let EventKind::TurnBoundary { entity, boundary } = &event.kind {
            after.advance_time(TimeStep::TurnBoundary {
                entity: entity.id(),
                boundary: *boundary,
            });
        }
        systems::effects::repeat_save(engine_state, entity, &id, after.lifetime, None);

        CallbackResult::None
    })
}

/// Represents an action that is granted by an effect, such as a spell or a special action.
/// A spell comes first: an untagged action entry would also match a spell's `id`
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum EffectGrantedAction {
    Spell {
        id: SpellId,
        level: u8,
        /// A resource the spell spends one of when cast this way, e.g. a species'
        /// "once without a spell slot, regained on a Long Rest"
        #[serde(default, skip_serializing_if = "Option::is_none")]
        uses: Option<ResourceId>,
        /// Whether the spell is cast at the level of the one that laid the effect, when
        /// that is higher than `level` (Flame Blade: "The damage increases by 1d6 for each
        /// spell slot level above 2")
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        at_cast_level: bool,
    },
    Action {
        id: ActionId,
    },
}
