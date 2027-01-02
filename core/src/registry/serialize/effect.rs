use crate::components::effects::swallow::{BarsDefinition, SwallowDefinition};
use hecs::{Entity, World};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{collections::HashMap, hash::Hash, sync::Arc};
use strum::IntoEnumIterator;

use crate::{
    components::{
        ability::AbilityScoreMap,
        actions::action::{
            ActionAttackKind, ActionConditionResolution, ActionContext, ActionResult,
        },
        class::ClassAndSubclass,
        d20::{D20Check, D20CheckKey, D20CheckMap},
        damage::{
            AttackSource, DamageMitigationEffect, DamageMitigationResult, DamageResistances,
            DamageRoll, DamageRollResult, DamageType, MitigationOperation,
        },
        dice::DiceSet,
        effects::{
            action_rider::ActionRiderDefinition,
            attack_rider::AttackRiderDefinition,
            effect::{
                Effect, EffectEndCondition, EffectEntiyReference, EffectGrantedAction,
                EffectInstance, EffectKind, EffectLifetime, EffectStackingPolicy,
            },
            hooks::{
                ActionHook, ActionResultHook, ActionUsabilityHook, ArmorClassHook, AttackedHook,
                D20CheckHooks, DamageOnFailureHook, DamageRollHook, DamageRollResultHook,
                DeathHook, EffectLifetimeHook, HealingHook, PostDamageMitigationHook,
                PreDamageMitigationHook, PreDeathHook, ResourceCostHook, RestHook, SpeedHook,
                TurnStartHook,
            },
            multiattack::MultiattackDefinition,
            rampage::RampageDefinition,
        },
        health::{
            bloodied::CreatureState,
            hit_point_dice::HitPointDice,
            hit_points::{HitPoints, TemporaryHitPoints},
            undead_fortitude::UndeadFortitudeDefinition,
        },
        id::{ActionId, ClassId, EffectId, ItemId, ResourceId, ScriptId, SpellId},
        items::equipment::{armor::ArmorClass, loadout::Loadout, weapon::WeaponItemProficiencyMap},
        modifier::{FlatModifiable, KeyedFlatModifiable, ModifierMap, ModifierSource},
        resource::{
            ResourceAmount, ResourceAmountMap, ResourceBudgetKind, ResourceMap, ResourceMergePolicy,
        },
        saving_throw::{SaveAgainst, SavingThrowKind, SavingThrowSet},
        skill::{Skill, SkillSet},
        speed::Speed,
        spells::spellbook::Spellbook,
        time::TimeDuration,
        vision::{Darkvision, LightRadius, LightSources},
    },
    engine::{action_prompt::ActionData, engine_state::EngineState},
    registry::{
        registry::ScriptsRegistry,
        serialize::{
            dice::HealEquation,
            modifier::{
                AbilityModifierProvider, ArmorClassModifierProvider, AttackSourceDefinition,
                D20CheckModifierProvider, D20Modifier, DamageResistanceProvider,
                SavingThrowModifierProvider, SkillModifierProvider, SpeedModifier,
                SpeedModifierProvider,
            },
            quantity::{LengthExpressionDefinition, TimeExpressionDefinition},
            script,
        },
    },
    scripts::script::ScriptFunction,
    systems::{self, time::RestKind},
};

// TODO: Should this be it's own time module?
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum TimeDurationDefinition {
    RealTime {
        time: TimeExpressionDefinition,
    },
    Turns {
        turns: u32,
    },
    /// TODO: Bit of a hack to allow deserializing a `TimeDuration` which was serialized
    /// directly rather than through a `TimeDurationDefinition`
    Seconds {
        seconds: f32,
    },
}

impl From<TimeDurationDefinition> for TimeDuration {
    fn from(definition: TimeDurationDefinition) -> Self {
        match definition {
            TimeDurationDefinition::RealTime { time } => {
                TimeDuration::from_seconds(time.evaluate_without_variables().unwrap().value)
            }
            TimeDurationDefinition::Turns { turns } => TimeDuration::from_turns(turns),
            TimeDurationDefinition::Seconds { seconds } => TimeDuration::from_seconds(seconds),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EffectDefinition {
    pub id: EffectId,
    pub kind: EffectKind,
    pub description: String,

    /// If present, this effect replaces another effect with the given id
    #[serde(default)]
    pub replaces: Option<EffectId>,

    #[serde(default)]
    pub children: Vec<EffectId>,

    #[serde(default)]
    pub stacking_policy: EffectStackingPolicy,

    #[serde(default)]
    pub actions: Vec<EffectGrantedAction>,

    /// End conditions intrinsic to the effect, instantiated for every
    /// application (per-cast conditions live on the applying action's
    /// effect instance instead).
    #[serde(default)]
    pub end_conditions: Vec<EffectEndCondition>,

    /// Simple effect modifiers like:
    /// - Ability score changes
    /// - Skill modifiers
    /// - Saving throw modifiers
    /// - Damage resistances
    /// - Resource changes
    #[serde(default)]
    pub modifiers: Vec<EffectModifier>,

    /// Scripted d20 check hooks (`check_hook` pre-roll, `result_hook`
    /// post-roll), one field per check kind just like the runtime maps
    #[serde(default)]
    pub on_attack_roll: Vec<AttackRollHookDefinition>,
    #[serde(default)]
    pub on_saving_throw: Vec<SavingThrowHookDefinition>,
    #[serde(default)]
    pub on_skill_check: Vec<SkillCheckHookDefinition>,
    #[serde(default)]
    pub on_attacked: Vec<AttackedHookDefinition>,
    #[serde(default)]
    pub on_armor_class: Vec<ArmorClassHookDefinition>,
    #[serde(default)]
    pub pre_damage_roll: Vec<DamageRollHookDefinition>,
    #[serde(default)]
    pub post_damage_roll: Vec<DamageRollResultHookDefinition>,
    /// Hit Points this creature's actions restore, before they are rolled
    #[serde(default)]
    pub on_healing: Vec<HealingHookDefinition>,
    /// Whether this creature's damaging actions still deal half their damage when the
    /// attack roll misses or the saving throw succeeds
    #[serde(default)]
    pub on_damage_on_failure: Vec<DamageOnFailureHookDefinition>,
    #[serde(default)]
    pub pre_damage_mitigation: Vec<PreDamageMitigationHookDefinition>,
    #[serde(default)]
    pub post_damage_mitigation: Vec<PostDamageMitigationHookDefinition>,
    #[serde(default)]
    pub on_action: Vec<ActionHookDefinition>,
    #[serde(default)]
    pub on_action_result: Vec<ActionResultHookDefinition>,
    #[serde(default)]
    pub on_resource_cost: Vec<ResourceCostHookDefinition>,
    #[serde(default)]
    pub on_action_usability: Vec<ActionUsabilityHookDefinition>,
    #[serde(default)]
    pub pre_death: Vec<PreDeathHookDefinition>,
    #[serde(default)]
    pub on_death: Vec<DeathHookDefinition>,
    #[serde(default)]
    pub on_rest: Vec<RestHookDefinition>,
    #[serde(default)]
    pub on_turn_start: Vec<TurnStartHookDefinition>,
    #[serde(default)]
    pub on_speed: Vec<SpeedHookDefinition>,
    #[serde(default)]
    pub on_effect_lifetime: Vec<EffectLifetimeHookDefinition>,

    /// A Multiattack made of named attacks, e.g. one Bite and one Claw: after the
    /// first attack with a listed weapon, the creature may make the rest, each
    /// weapon only as many times as listed
    #[serde(default)]
    pub multiattack: Option<MultiattackDefinition>,

    /// A rider bound to one of the creature's attacks, e.g. the Ghoul's Claw: on a
    /// hit with the named weapon the target makes a saving throw against the stated
    /// DC, and on a failure it gets the effect for its lifetime
    #[serde(default)]
    pub attack_rider: Option<AttackRiderDefinition>,

    /// A rider bound to one of the creature's save actions, e.g. the Wight's Life
    /// Drain: on a failed save against the named action the target's Hit Point
    /// maximum decreases by the damage the action dealt it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_rider: Option<ActionRiderDefinition>,

    /// A Rampage (the Giant Hyena's: "Immediately after dealing damage to a creature
    /// that was already Bloodied, the hyena can move up to half its Speed, and it
    /// makes one Bite attack"): the Bonus Action is usable only right after such
    /// damage, and grants one attack with the named weapon
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rampage: Option<RampageDefinition>,

    /// Undead Fortitude (the Zombie's: "If damage reduces the zombie to 0 Hit
    /// Points, it makes a Constitution saving throw (DC 5 plus the damage taken)
    /// unless the damage is Radiant or from a Critical Hit. On a successful save,
    /// the zombie drops to 1 Hit Point instead.")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undead_fortitude: Option<UndeadFortitudeDefinition>,

    /// The creature is a swarm (the Swarm of Rats' Swarm trait: "The swarm can
    /// occupy another creature's space and vice versa [...] The swarm can't regain
    /// Hit Points or gain Temporary Hit Points"). Moving through an opening large
    /// enough for one of its Tiny creatures is not modelled
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub swarm: bool,
    /// While the effect lasts the creature can't regain Hit Points (the Mummy's
    /// curse: "While cursed, the target can't regain Hit Points"; the Bearded
    /// Devil's Beard: "Until this poison ends, the target can't regain Hit
    /// Points"): healing restores nothing and is logged as 0
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cant_regain_hit_points: bool,
    /// While the effect lasts a Long Rest doesn't return the creature's decreased
    /// Hit Point maximum to normal (the Mummy's curse: "its Hit Point maximum
    /// doesn't return to normal when finishing a Long Rest")
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub holds_hit_point_maximum: bool,
    /// A spell that restores Hit Points to the creature ends the effect (the
    /// Bearded Devil's infernal wound: "The wound closes [...] after a spell
    /// restores Hit Points to the target")
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ends_on_spell_healing: bool,
    /// The effect is an injury that lasts as long as the hurt does: it ends once the
    /// creature is back at its Hit Point maximum, whatever healed it (a broken leg
    /// mended by a spell, Lay On Hands or a potion). Only a creature below its
    /// maximum can have it
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ends_at_full_hit_points: bool,
    /// The effect holds only with its children: a creature immune to one of them
    /// (by its condition immunities) gets none of it, and the end of a child
    /// ends the effect (the Bearded Devil's Beard: "Until this poison ends, the
    /// target can't regain Hit Points", so no poison, no hold on healing)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub requires_children: bool,
    /// The children the effect holds only with, when not all of them: a creature
    /// immune to one of these gets none of the effect, and the end of one ends it,
    /// while a child left out of this list is only left out (the Chuul's
    /// Paralyzing Tentacles: "While Poisoned, the target has the Paralyzed
    /// condition", so no Poisoned, no Paralyzed, but a creature immune to
    /// Paralyzed is still Poisoned). Each must be one of `children`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<EffectId>,
    /// The creature loses this many Hit Points at the start of each of its turns
    /// while the effect lasts (the infernal wound: "the target loses 5 (1d10) Hit
    /// Points at the start of each of its turns"). Hit Point loss, not damage:
    /// no resistance, Temporary Hit Points or concentration save meets it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_point_loss_at_turn_start: Option<DiceSet>,
    /// The creature takes this damage at the start of each of its turns while the
    /// effect lasts (Burning: "A burning creature or object takes 1d4 Fire damage
    /// at the start of each of its turns"). Damage, so resistance and immunity
    /// meet it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage_at_turn_start: Option<TurnStartDamage>,
    /// The save action the creature's death sets off, with the dead creature as
    /// its actor (the Magmin's Death Burst: "The magmin explodes when it dies.
    /// Dexterity Saving Throw: DC 11, each creature in a 10-foot Emanation
    /// originating from the magmin"); see
    /// [`crate::components::effects::death_action`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub death_action: Option<ActionId>,
    /// The effect has no duration but ends when an action ends it by name, even
    /// when laid permanent (Burning: "As an action, you can extinguish fire on
    /// yourself"); a permanent effect otherwise stays
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lasts_until_ended: bool,
    /// The effect ends on its creature immediately after it makes an attack
    /// roll, deals damage or casts a spell (Invisibility); see
    /// [`crate::systems::invisible`]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ends_on_attack_damage_or_spell: bool,
    /// The creature sees creatures and objects that have the Invisible condition
    /// as if they were visible (See Invisibility); see
    /// [`crate::systems::vision::can_see`]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sees_invisible: bool,
    /// The creature can't breathe (the Gelatinous Cube's Engulf, the Animated Rug of
    /// Smothering's Smother: "is suffocating"): it gains 1 Exhaustion level at the end of
    /// each of its turns, and all of those go when the effect ends; see
    /// [`crate::systems::exhaustion::suffocate`]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suffocating: bool,
    /// The creature is on the Ethereal Plane (the Phase Spider's Ethereal Jaunt):
    /// nothing on the Material Plane can target, catch or block it, nor it them; see
    /// [`crate::systems::ethereal`]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ethereal: bool,
    /// The creature sees this many feet into the Ethereal Plane while on the Material
    /// Plane, and vice versa (the Phase Spider's Ethereal Sight)
    #[serde(default, skip_serializing_if = "is_zero_feet")]
    pub sees_ethereal_feet: u32,
    /// The creature can't benefit from the Invisible condition (Starry Wisp, Faerie
    /// Fire); see [`crate::systems::vision::invisible_to`]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bars_invisible_benefit: bool,
    /// The effect's applier always knows where the creature is, and the creature can't
    /// benefit from the Invisible condition against it (Mind Spike); see
    /// [`crate::systems::vision::invisible_to`]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub known_to_applier: bool,
    /// The effect compels the creature: on its own turn its decisions are made by the side of
    /// whoever laid the effect, within what this allows (Command); see
    /// [`crate::systems::compelled`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compelled: Option<crate::components::effects::compelled::CompelledDefinition>,
    /// When the creature drops to 0 Hit Points in a fight it stands up compelled instead, once
    /// a fight (the lycanthropes' curse); see [`crate::systems::compelled::rise`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curse: Option<crate::components::effects::compelled::CurseDefinition>,
    /// The creature's Armor Class is at least this (Barkskin: "the target has an Armor
    /// Class of 17 if its AC is lower than that")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub armor_class_at_least: Option<i32>,
    /// The spell that lays the effect "ends early if you cast it again": an earlier
    /// cast's, by the same caster, ends on whatever creature it is (Magic Weapon)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ends_when_cast_again: bool,
    /// Within this many feet of itself the creature sees normally in Dim Light and
    /// Darkness, magical or not (the Warlock's Devil's Sight); see
    /// [`crate::systems::vision::light_seen`]
    #[serde(default, skip_serializing_if = "is_zero_feet")]
    pub sees_in_darkness_feet: u32,
    /// How far from its caster a told spell's sound or image can be put (Minor
    /// Illusion: "You create a sound or an image of an object within range"; 30
    /// feet, Silent Image 60). The engine keeps no place for it; whoever tells
    /// where it is holds the place to this
    #[serde(default, skip_serializing_if = "is_zero_feet")]
    pub illusion_within_feet: u32,
    /// A die the creature holds, given by another, to add to one failed D20 Test of
    /// its own (Bardic Inspiration: "Once within the next hour when the creature
    /// fails a D20 Test, the creature can roll the Bardic Inspiration die and add
    /// the number rolled"); the effect ends when the die is rolled. See
    /// [`crate::systems::held_die`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_die: Option<DiceSet>,
    /// The creature is swallowed by the effect's applier (the Giant Toad's
    /// Swallow): Total Cover from everything outside it, damage at the end of
    /// each of the swallower's turns, and how it leaves a dead swallower; see
    /// [`crate::components::effects::swallow`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swallow: Option<SwallowDefinition>,
    /// What the effect's applier can't use while it lasts (the Giant Toad's Bite
    /// while it has a swallowed target, the rug's Smother while it smothers)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bars_applier: Option<BarsDefinition>,
    /// What the creature itself can't use while the effect lasts: the attacks and
    /// actions a form it shape-shifted into doesn't have (the Werewolf's "Bite
    /// (Wolf or Hybrid Form Only)", barred in its humanoid form)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bars: Option<BarsDefinition>,
    /// While the effect lasts its applier takes half the damage dealt to it
    /// (round down) and this creature takes the same amount (the Animated Rug of
    /// Smothering: "the rug halves the damage it takes (round down), and the
    /// target takes the same amount of damage")
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shares_applier_damage: bool,
    /// The web the effect holds its creature with until the web is destroyed
    /// (the Giant Spider's Web: "until the web is destroyed (AC 10; HP 5;
    /// Vulnerability to Fire damage; Immunity to Poison and Psychic damage)");
    /// any creature can attack it with `action.attack_web`; see
    /// [`crate::components::effects::web`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<crate::components::effects::web::WebDefinition>,
    /// The save action the creature forces on another creature as that one
    /// starts its turn, with this creature as its actor and that one as its
    /// target; the action's range, line of sight and target filters say whom it
    /// reaches (the Sea Hag's Vile Appearance: "any Beast or Humanoid that starts
    /// its turn within 30 feet of the hag and can see the hag's true form"); see
    /// [`crate::components::effects::aura`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_start_aura: Option<ActionId>,
    /// What the creature and its allies within `range_feet` have on their
    /// Initiative rolls while the creature is awake (the Weapon of Warning:
    /// `{"range_feet": 30, "modifier": "advantage"}`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initiative_aura: Option<crate::components::effects::aura::InitiativeAura>,
    /// The size the creature has while the effect lasts, a form it shape-shifts
    /// into (the Doppelganger's Shape-Shift: "Its game statistics, other than its
    /// size, are the same in each form"); its true size returns when the effect
    /// ends. See [`crate::components::effects::form`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<crate::components::species::CreatureSize>,
    /// The Fly Speed, in feet, the creature has while the effect lasts, 0 for none: a form it
    /// shape-shifts into that flies faster or not at all (the Imp's raven and rat)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fly_speed_feet: Option<f32>,
    /// The categories up, or down when negative, the creature's size is stepped while the
    /// effect lasts, on top of any form's size (Enlarge/Reduce: "The target's size increases
    /// by one category—from Medium to Large, for example"). An action whose effect steps a
    /// creature up is refused when the creature has no room to grow. See
    /// [`crate::systems::size`]
    #[serde(default, skip_serializing_if = "is_zero")]
    pub size_step: i32,
    /// The Beast stat block whose form the creature takes while the effect lasts
    /// (Wild Shape: "Your game statistics are replaced by the Beast's stat block,
    /// but you retain your creature type; Hit Points; Hit Point Dice;
    /// Intelligence, Wisdom, and Charisma scores; class features; languages; and
    /// feats"); the creature is itself again when the effect ends, and it ends
    /// when the creature is Incapacitated or dies. See
    /// [`crate::components::effects::form`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<crate::components::id::MonsterId>,
    /// A creature no larger than `max_size` that hits this creature with a melee
    /// attack has the Grappled condition, this creature its grappler, by
    /// `grapple` (the Mimic's Adhesive, Object Form Only: "The mimic adheres to
    /// anything that touches it. A Huge or smaller creature adhered to the mimic
    /// has the Grappled condition (escape DC 13). Ability checks made to escape
    /// this grapple have Disadvantage"). See
    /// [`crate::components::effects::adhesive`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adhesive: Option<crate::components::effects::adhesive::AdhesiveDefinition>,
    /// When true a nonmagical weapon that damages this creature by touching it, in
    /// melee or thrown, wears down a step (the Gray Ooze's Corrosive Form: "Any
    /// nonmagical weapon takes a cumulative −1 penalty to attack rolls immediately
    /// after dealing damage to the ooze and coming into contact with it. The weapon
    /// is destroyed if the penalty reaches −5"). See [`crate::systems::wear`]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub corrosive_form: bool,
    /// The damage a creature takes each time it hits this one with a melee attack
    /// roll (the Black Pudding's Corrosive Form: "A creature that hits the pudding
    /// with a melee attack roll takes 4 (1d8) Acid damage"): `{"dice": "1d8",
    /// "damage_type": "acid"}`. See [`crate::components::effects::contact_damage`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_damage: Option<crate::components::effects::contact_damage::ContactDamage>,
    /// An effect that damage of one of these types lays on the creature (the Troll Limb's
    /// Regeneration: "If the limb takes Acid or Fire damage, this trait doesn't function
    /// on the limb's next turn"): `{"types": ["acid", "fire"], "effect":
    /// "effect.monster.troll_limb_seared"}`. See
    /// [`crate::components::effects::damage_lays`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage_lays: Option<crate::components::effects::damage_lays::DamageLays>,
    /// The effect one of the creature's attacks leaves on whoever it slays, of some
    /// creature types (the Wight's Life Drain: "A Humanoid slain by this attack rises 24
    /// hours later as a Zombie"): `{"action": "action.monster.wight_life_drain",
    /// "creature_types": ["humanoid"], "effect": "effect.monster.rises_as_zombie"}`. See
    /// [`crate::components::effects::rises`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slain_rise: Option<crate::components::effects::rises::SlainRise>,
    /// What the end of the creature's turn does to each other creature near it, with no
    /// save (the Fire Elemental's Fire Aura): `{"within_feet": 10, "damage": {"dice":
    /// "1d10", "damage_type": "fire"}, "effect": "effect.burning"}`. See
    /// [`crate::components::effects::turn_damage`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emanation_at_turn_end: Option<crate::components::effects::turn_damage::Emanation>,
    /// Damage the creature takes at the start of each turn of whoever laid the effect
    /// (the Water Elemental's Whelm: "takes 9 (2d8) Bludgeoning damage at the start of
    /// each of the elemental's turns"): `{"dice": "2d8", "damage_type": "bludgeoning"}`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage_at_applier_turn_start: Option<TurnStartDamage>,
    /// The creature splits in two, as its Reaction, when it becomes Bloodied or is
    /// dealt damage of one of these types, while it is Large or Medium and has 10 or
    /// more Hit Points (the Ochre Jelly's Split): `{"into": "monster.ochre_jelly",
    /// "on_damage": ["lightning", "slashing"]}`. See [`crate::systems::split`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<crate::systems::split::SplitDefinition>,
    /// Things the effect puts into its creature's pack, which are gone, wherever they
    /// are, when it ends (Goodberry: "Uneaten berries disappear when the spell
    /// ends"): `{"one_of": ["item.goodberry_1", "item.goodberry_2"], "count": 10}`.
    /// One effect makes one of the kinds. See [`crate::systems::made_items`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brings: Option<crate::systems::made_items::BringsDefinition>,
    /// Creatures of one kind that come near the effect's creature save or obey it while the
    /// effect lasts (the Pipes of the Sewers' swarms of rats). See
    /// [`crate::systems::called::music`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sways: Option<crate::systems::called::music::SwaysDefinition>,
    /// When true the creature has eaten all it needs that day (Goodberry: "the berry
    /// provides enough nourishment to sustain a creature for one day"); the effect
    /// ends with the day. See [`crate::systems::exhaustion`]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub nourishes: bool,
    /// Conditions the creature is immune to while the effect lasts, by word as a
    /// stat block lists them (Petrified: "You have Immunity to the Poisoned
    /// condition"): `["poisoned"]`. A condition it already has stays
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub condition_immunities: Vec<String>,
    /// The effect a second failed save against this one turns it into, laid
    /// permanent in its place (the Basilisk's Petrifying Gaze: "First Failure:
    /// The target has the Restrained condition and repeats the save at the end
    /// of its next turn [...]. Second Failure: The target has the Petrified
    /// condition instead of the Restrained condition"). The second failure is a
    /// failed repeat save (`repeat_apply_condition`) or a new failure while the
    /// creature has the effect
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_failure: Option<EffectId>,
    /// The effect is a thing with a place on the map, which its creature moves (Spiritual
    /// Weapon's force, Flaming Sphere); see [`crate::systems::things`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thing: Option<crate::components::effects::thing::ThingDefinition>,
}

fn is_zero_feet(value: &u32) -> bool {
    *value == 0
}

fn is_zero(value: &i32) -> bool {
    *value == 0
}

/// Damage an effect deals its creature at the start of each of its turns (or,
/// in a swallow, at the end of each of the swallower's).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TurnStartDamage {
    /// The dice, e.g. `1d4`
    pub dice: DiceSet,
    /// A flat amount added to the dice, e.g. 3 for the rug's `2d6 + 3`
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bonus: i32,
    /// Their damage type, e.g. Fire
    pub damage_type: DamageType,
}

impl From<EffectDefinition> for Effect {
    fn from(definition: EffectDefinition) -> Self {
        let mut effect = Effect::new(
            definition.id.clone(),
            definition.kind.clone(),
            definition.description.clone(),
        );
        definition.build_modifiers(&mut effect);
        definition.build_size_and_form(&mut effect);
        definition.build_attack_roll_hooks(&mut effect);
        definition.build_saving_throw_hooks(&mut effect);
        definition.build_skill_check_hooks(&mut effect);
        definition.build_damage_hooks(&mut effect);
        definition.build_action_hooks(&mut effect);
        definition.build_turn_start_hooks(&mut effect);
        definition.build_death_and_rest_hooks(&mut effect);
        definition.build_speed_and_lifetime_hooks(&mut effect);

        effect.replaces = definition.replaces;
        effect.children = definition.children;
        effect.stacking_policy = definition.stacking_policy;
        effect.actions = definition.actions;
        effect.end_conditions = definition.end_conditions;
        effect.size = definition.size;
        effect.fly_speed_feet = definition.fly_speed_feet;
        effect.size_step = definition.size_step;
        effect.form = definition.form;
        effect.adhesive = definition.adhesive;
        effect.corrosive_form = definition.corrosive_form;
        effect.contact_damage = definition.contact_damage;
        effect.damage_lays = definition.damage_lays.clone();
        effect.slain_rise = definition.slain_rise.clone();
        effect.emanation_at_turn_end = definition.emanation_at_turn_end.clone();
        effect.damage_at_applier_turn_start = definition.damage_at_applier_turn_start.clone();
        effect.split = definition.split.clone();
        effect.brings = definition.brings.clone();
        effect.sways = definition.sways.clone();
        effect.nourishes = definition.nourishes;
        effect.turn_start_aura = definition.turn_start_aura;
        effect.initiative_aura = definition.initiative_aura;
        effect.attack_rider = definition.attack_rider;
        effect.undead_fortitude = definition.undead_fortitude;
        effect.swarm = definition.swarm;
        effect.cant_regain_hit_points = definition.cant_regain_hit_points;
        effect.holds_hit_point_maximum = definition.holds_hit_point_maximum;
        effect.ends_on_spell_healing = definition.ends_on_spell_healing;
        effect.ends_at_full_hit_points = definition.ends_at_full_hit_points;
        effect.requires_children = definition.requires_children;
        effect.requires = definition.requires;
        effect.death_action = definition.death_action;
        effect.lasts_until_ended = definition.lasts_until_ended;
        effect.ends_on_attack_damage_or_spell = definition.ends_on_attack_damage_or_spell;
        effect.sees_invisible = definition.sees_invisible;
        effect.ethereal = definition.ethereal;
        effect.suffocating = definition.suffocating;
        effect.sees_ethereal_feet = definition.sees_ethereal_feet;
        effect.bars_invisible_benefit = definition.bars_invisible_benefit;
        effect.known_to_applier = definition.known_to_applier;
        effect.compelled = definition.compelled;
        effect.curse = definition.curse;
        effect.armor_class_at_least = definition.armor_class_at_least;
        effect.ends_when_cast_again = definition.ends_when_cast_again;
        effect.sees_in_darkness_feet = definition.sees_in_darkness_feet;
        effect.illusion_within_feet = definition.illusion_within_feet;
        effect.held_die = definition.held_die;
        effect.swallow = definition.swallow;
        effect.bars_applier = definition.bars_applier;
        effect.bars = definition.bars;
        effect.shares_applier_damage = definition.shares_applier_damage;
        effect.web = definition.web;
        effect.condition_immunities = definition.condition_immunities;
        effect.second_failure = definition.second_failure;
        effect.thing = definition.thing;

        effect
    }
}

/// The scripted and built-in hooks of an effect, one kind at a time
impl EffectDefinition {
    /// The persistent modifiers, evaluated on apply and taken back on unapply
    fn build_modifiers(&self, effect: &mut Effect) {
        if self.modifiers.is_empty() {
            return;
        }
        let effect_id = self.id.clone();
        let modifiers = self.modifiers.clone();
        effect.on_apply = Some(Arc::new(
            move |engine_state: &mut EngineState,
                  entity: Entity,
                  context: Option<&ActionContext>| {
                for modifier in &modifiers {
                    modifier.evaluate(
                        engine_state,
                        entity,
                        &effect_id,
                        EffectPhase::Apply,
                        context,
                    );
                }
            },
        ));
        let effect_id = self.id.clone();
        let modifiers = self.modifiers.clone();
        effect.on_unapply = Some(Arc::new(
            move |engine_state: &mut EngineState, entity: Entity| {
                for modifier in &modifiers {
                    modifier.evaluate(engine_state, entity, &effect_id, EffectPhase::Unapply, None);
                }
            },
        ));
    }

    /// The form's size and the beast's form, both given back on unapply
    fn build_size_and_form(&self, effect: &mut Effect) {
        // A form's size: set on apply, the true size given back on unapply
        if let Some(size) = self.size.clone() {
            let inner = effect.on_apply.take();
            effect.on_apply = Some(Arc::new(
                move |engine_state: &mut EngineState,
                      entity: Entity,
                      context: Option<&ActionContext>| {
                    if let Some(inner) = &inner {
                        inner(engine_state, entity, context);
                    }
                    systems::size::take_form_size(engine_state, entity, size.clone());
                },
            ));
            let inner = effect.on_unapply.take();
            effect.on_unapply = Some(Arc::new(
                move |engine_state: &mut EngineState, entity: Entity| {
                    if let Some(inner) = &inner {
                        inner(engine_state, entity);
                    }
                    systems::size::leave_form_size(engine_state, entity);
                },
            ));
        }

        // A step of the size: taken on apply, taken back on unapply
        if self.size_step != 0 {
            let steps = self.size_step;
            let inner = effect.on_apply.take();
            effect.on_apply = Some(Arc::new(
                move |engine_state: &mut EngineState,
                      entity: Entity,
                      context: Option<&ActionContext>| {
                    if let Some(inner) = &inner {
                        inner(engine_state, entity, context);
                    }
                    systems::size::step(engine_state, entity, steps);
                },
            ));
            let inner = effect.on_unapply.take();
            effect.on_unapply = Some(Arc::new(
                move |engine_state: &mut EngineState, entity: Entity| {
                    if let Some(inner) = &inner {
                        inner(engine_state, entity);
                    }
                    systems::size::step(engine_state, entity, -steps);
                },
            ));
        }

        // A beast's form: taken on apply, the creature itself again on unapply
        if let Some(beast) = self.form.clone() {
            let form_effect = self.id.clone();
            let inner = effect.on_apply.take();
            effect.on_apply = Some(Arc::new(
                move |engine_state: &mut EngineState,
                      entity: Entity,
                      context: Option<&ActionContext>| {
                    if let Some(inner) = &inner {
                        inner(engine_state, entity, context);
                    }
                    crate::components::effects::form::take_beast_form(
                        engine_state,
                        entity,
                        &form_effect,
                        &beast,
                    );
                },
            ));
            let form_effect = self.id.clone();
            let inner = effect.on_unapply.take();
            effect.on_unapply = Some(Arc::new(
                move |engine_state: &mut EngineState, entity: Entity| {
                    if let Some(inner) = &inner {
                        inner(engine_state, entity);
                    }
                    crate::components::effects::form::leave_beast_form(
                        engine_state,
                        entity,
                        &form_effect,
                    );
                },
            ));
        }
    }

    /// The attack roll hooks, on every source when none is given
    fn build_attack_roll_hooks(&self, effect: &mut Effect) {
        for def in &self.on_attack_roll {
            let (sources, hooks): (Vec<AttackSource>, _) = match def {
                AttackRollHookDefinition::Script { script, source } => (
                    source.iter().map(|source| source.source).collect(),
                    build_d20_check_hooks(script),
                ),
                AttackRollHookDefinition::Modifier {
                    modifier,
                    sources,
                    while_state,
                } => (
                    sources.iter().map(|source| source.source).collect(),
                    build_d20_modifier_hooks(modifier, *while_state, None, &self.id),
                ),
            };
            let sources = if sources.is_empty() {
                AttackSource::all().to_vec()
            } else {
                sources
            };
            for source in sources {
                insert_d20_check_hooks(&mut effect.on_attack_roll, source, hooks.clone());
            }
        }
    }

    /// The saving throw hooks, on every kind when none is given
    fn build_saving_throw_hooks(&self, effect: &mut Effect) {
        for def in &self.on_saving_throw {
            let (kind, hooks) = match def {
                SavingThrowHookDefinition::Script { script, kind } => {
                    (kind, build_d20_check_hooks(script))
                }
                SavingThrowHookDefinition::Modifier {
                    modifier,
                    kind,
                    while_state,
                    against,
                } => (
                    kind,
                    build_d20_modifier_hooks(modifier, *while_state, *against, &self.id),
                ),
                SavingThrowHookDefinition::MinimumRoll { minimum_roll, kind } => {
                    let face = *minimum_roll;
                    (
                        kind,
                        D20CheckHooks {
                            ability_hook: Arc::new(|_, _, _| None),
                            check_hook: Arc::new(|_, _, _| {}),
                            result_hook: Arc::new(move |_, _, result| {
                                result.raise_roll_to(face);
                            }),
                        },
                    )
                }
            };
            let kinds = match kind {
                Some(kind) => vec![*kind],
                None => SavingThrowKind::iter().collect(),
            };
            for kind in kinds {
                insert_d20_check_hooks(&mut effect.on_saving_throw, kind, hooks.clone());
            }
        }
    }

    /// The ability check hooks, on every skill when none is given
    fn build_skill_check_hooks(&self, effect: &mut Effect) {
        for def in &self.on_skill_check {
            let skills = match &def.skill {
                Some(skill) => vec![*skill],
                None => Skill::iter().collect(),
            };
            let hooks = build_d20_check_hooks(&def.script);
            for skill in skills {
                insert_d20_check_hooks(&mut effect.on_skill_check, skill, hooks.clone());
            }
        }
    }

    /// The hooks around a hit: being attacked, damage dealt, healed and taken, Armor Class
    fn build_damage_hooks(&self, effect: &mut Effect) {
        // Build on_attacked hooks
        {
            if !self.on_attacked.is_empty() {
                let hooks = collect_effect_hooks(&self.on_attacked, &self.id);
                effect.on_attacked = Some(AttackedHookDefinition::combine_hooks(hooks));
            }
        }

        // Build pre_damage_roll hooks
        {
            let mut hooks = collect_effect_hooks(&self.pre_damage_roll, &self.id);
            // An attack rider's damage (the Elk's charge: "an extra 3 (1d6)
            // Bludgeoning damage")
            hooks.extend(
                self.attack_rider
                    .as_ref()
                    .and_then(|rider| rider.pre_damage_roll(&self.id)),
            );
            if !hooks.is_empty() {
                effect.pre_damage_roll = Some(DamageRollHookDefinition::combine_hooks(hooks));
            }
        }

        // Build post_damage_roll hooks
        {
            if !self.post_damage_roll.is_empty() {
                let hooks = collect_effect_hooks(&self.post_damage_roll, &self.id);
                effect.post_damage_roll =
                    Some(DamageRollResultHookDefinition::combine_hooks(hooks));
            }
        }

        // Build on_damage_on_failure hooks
        {
            if !self.on_damage_on_failure.is_empty() {
                let hooks = collect_effect_hooks(&self.on_damage_on_failure, &self.id);
                effect.on_damage_on_failure =
                    Some(DamageOnFailureHookDefinition::combine_hooks(hooks));
            }
        }

        // Build on_healing hooks
        {
            if !self.on_healing.is_empty() {
                let hooks = collect_effect_hooks(&self.on_healing, &self.id);
                effect.on_healing = Some(HealingHookDefinition::combine_hooks(hooks));
            }
        }

        // Build pre_damage_taken hooks
        {
            if !self.pre_damage_mitigation.is_empty() {
                let hooks = collect_effect_hooks(&self.pre_damage_mitigation, &self.id);
                effect.pre_damage_mitigation =
                    Some(PreDamageMitigationHookDefinition::combine_hooks(hooks));
            }
        }
        // Build post_damage_mitigation hooks
        {
            if !self.post_damage_mitigation.is_empty() {
                let hooks = collect_effect_hooks(&self.post_damage_mitigation, &self.id);
                effect.post_damage_mitigation =
                    Some(PostDamageMitigationHookDefinition::combine_hooks(hooks));
            }
        }

        // Build armor class hooks
        {
            if !self.on_armor_class.is_empty() {
                let hooks = collect_effect_hooks(&self.on_armor_class, &self.id);
                effect.on_armor_class = Some(ArmorClassHookDefinition::combine_hooks(hooks));
            }
        }
    }

    /// The hooks around an action: its cost, whether it can be used, itself and its result
    fn build_action_hooks(&self, effect: &mut Effect) {
        // A Multiattack over named attacks runs after the scripted hooks of the same kind
        let multiattack = self
            .multiattack
            .as_ref()
            .map(|multiattack| multiattack.hooks(&self.id));
        let rampage = self.rampage.as_ref().map(|rampage| rampage.hooks(&self.id));
        let follow_up = self
            .attack_rider
            .as_ref()
            .and_then(|rider| rider.follow_up_hooks(&self.id));

        // Build resource cost hooks
        {
            let mut hooks = collect_effect_hooks(&self.on_resource_cost, &self.id);
            hooks.extend(multiattack.as_ref().map(|m| m.on_resource_cost.clone()));
            hooks.extend(rampage.as_ref().map(|r| r.on_resource_cost.clone()));
            hooks.extend(follow_up.as_ref().map(|f| f.on_resource_cost.clone()));
            if !hooks.is_empty() {
                effect.on_resource_cost = Some(ResourceCostHookDefinition::combine_hooks(hooks));
            }
        }

        // Build action usability hooks
        {
            let mut hooks = collect_effect_hooks(&self.on_action_usability, &self.id);
            hooks.extend(rampage.as_ref().map(|r| r.on_action_usability.clone()));
            if !hooks.is_empty() {
                effect.on_action_usability =
                    Some(ActionUsabilityHookDefinition::combine_hooks(hooks));
            }
        }

        // Build on_action hooks
        {
            let mut hooks = collect_effect_hooks(&self.on_action, &self.id);
            hooks.extend(multiattack.as_ref().map(|m| m.on_action.clone()));
            hooks.extend(rampage.as_ref().map(|r| r.on_action.clone()));
            hooks.extend(follow_up.as_ref().map(|f| f.on_action.clone()));
            if !hooks.is_empty() {
                effect.on_action = Some(ActionHookDefinition::combine_hooks(hooks));
            }
        }

        // Build on_action_result hooks
        {
            let mut hooks = collect_effect_hooks(&self.on_action_result, &self.id);
            hooks.extend(
                self.attack_rider
                    .as_ref()
                    .map(|rider| rider.on_action_result(&self.id)),
            );
            hooks.extend(
                self.action_rider
                    .as_ref()
                    .map(|rider| rider.on_action_result(&self.id)),
            );
            hooks.extend(rampage.as_ref().map(|r| r.on_action_result.clone()));
            if !hooks.is_empty() {
                effect.on_action_result = Some(ActionResultHookDefinition::combine_hooks(hooks));
            }
        }
    }

    fn build_turn_start_hooks(&self, effect: &mut Effect) {
        // A Multiattack over named attacks runs after the scripted hooks of the same kind
        let multiattack = self
            .multiattack
            .as_ref()
            .map(|multiattack| multiattack.hooks(&self.id));
        let rampage = self.rampage.as_ref().map(|rampage| rampage.hooks(&self.id));
        let follow_up = self
            .attack_rider
            .as_ref()
            .and_then(|rider| rider.follow_up_hooks(&self.id));

        // Build on_turn_start hooks
        {
            let mut hooks = collect_effect_hooks(&self.on_turn_start, &self.id);
            hooks.extend(multiattack.as_ref().map(|m| m.on_turn_start.clone()));
            hooks.extend(rampage.as_ref().map(|r| r.on_turn_start.clone()));
            hooks.extend(follow_up.as_ref().map(|f| f.on_turn_start.clone()));
            if let Some(dice) = self.hit_point_loss_at_turn_start {
                let hook: TurnStartHook = Arc::new(move |engine_state, entity| {
                    systems::health::lose_rolled_hit_points(engine_state, entity, &dice);
                });
                hooks.push(hook);
            }
            if let Some(damage) = self.damage_at_turn_start {
                let source = ModifierSource::Effect(self.id.clone());
                let hook: TurnStartHook = Arc::new(move |engine_state, entity| {
                    systems::health::take_rolled_damage(
                        engine_state,
                        entity,
                        &damage.dice,
                        damage.bonus,
                        damage.damage_type,
                        &source,
                    );
                });
                hooks.push(hook);
            }
            if !hooks.is_empty() {
                effect.on_turn_start = Some(TurnStartHookDefinition::combine_hooks(hooks));
            }
        }
    }

    fn build_death_and_rest_hooks(&self, effect: &mut Effect) {
        // Build pre_death hooks
        {
            if !self.pre_death.is_empty() {
                let hooks = collect_effect_hooks(&self.pre_death, &self.id);
                effect.pre_death = Some(PreDeathHookDefinition::combine_hooks(hooks));
            }
        }

        // Build on_death hooks
        {
            let mut hooks = collect_effect_hooks(&self.on_death, &self.id);
            hooks.extend(
                self.death_action
                    .clone()
                    .map(crate::components::effects::death_action::on_death),
            );
            if !hooks.is_empty() {
                effect.on_death = Some(DeathHookDefinition::combine_hooks(hooks));
            }
        }

        // Build on_rest hooks
        {
            if !self.on_rest.is_empty() {
                let hooks = collect_effect_hooks(&self.on_rest, &self.id);
                effect.on_rest = Some(RestHookDefinition::combine_hooks(hooks));
            }
        }
    }

    fn build_speed_and_lifetime_hooks(&self, effect: &mut Effect) {
        // Build speed hooks
        {
            if !self.on_speed.is_empty() {
                let hooks = collect_effect_hooks(&self.on_speed, &self.id);
                effect.on_speed = Some(SpeedHookDefinition::combine_hooks(hooks));
            }
        }

        // Build effect lifetime hooks
        {
            if !self.on_effect_lifetime.is_empty() {
                let hooks = collect_effect_hooks(&self.on_effect_lifetime, &self.id);
                effect.on_effect_lifetime =
                    Some(EffectLifetimeHookDefinition::combine_hooks(hooks));
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum EffectModifier {
    Ability {
        ability: AbilityModifierProvider,
    },
    Skill {
        skill: SkillModifierProvider,
    },
    SavingThrow {
        saving_throw: SavingThrowModifierProvider,
    },
    AttackRoll {
        #[serde(default)]
        attack_roll_source: Option<AttackSourceDefinition>,
        attack_roll_modifier: D20Modifier,
    },
    DamageResistance {
        resistance: DamageResistanceProvider,
    },
    /// Raises the creature's spell save DC by the amount while the effect lasts, for
    /// every spell it casts (Innate Sorcery: "the spell save DC of your Sorcerer spells
    /// increases by 1")
    SpellSaveDc {
        spell_save_dc: i32,
    },
    /// Spells of `always_prepared_for` the creature always has prepared while the
    /// effect lasts, on that class's list or not (Circle of the Land Spells)
    AlwaysPrepared {
        always_prepared: Vec<SpellId>,
        always_prepared_for: ClassId,
    },
    Resource {
        resource: ResourceId,
        #[serde(default)]
        amount: Option<ResourceAmount>,
        #[serde(default)]
        disable: bool,
    },
    Speed {
        speed: SpeedModifierProvider,
    },
    FreeMovement {
        free_movement: f32,
    },
    /// Extra movement this turn, as a share of the creature's Speed, while the
    /// effect lasts (Rampage: "the hyena can move up to half its Speed" is 0.5)
    ExtraMovement {
        extra_movement: f32,
    },
    TemporaryHitPoints {
        temporary_hit_points: HealEquation,
    },
    /// Raises the Hit Point maximum and current Hit Points by the amount while the
    /// effect lasts (e.g. Aid); the current Hit Points above the maximum are lost
    /// when it ends
    HitPointMaximum {
        hit_point_maximum: HealEquation,
    },
    /// Raises the Hit Point maximum by the amount at every character level while
    /// the effect lasts, levels gained later included (e.g. Dwarven Toughness).
    /// Characters only: a monster's maximum does not come from levels
    HitPointsPerLevel {
        hit_points_per_level: u32,
    },
    /// Light the creature casts around itself while the effect lasts (a lit Torch,
    /// Lamp or Lantern)
    Light {
        light: LightRadius,
    },
    /// Darkvision to this range in feet while the effect lasts; the longest range counts
    Darkvision {
        darkvision_feet: u32,
    },
    /// A spent Hit Point Die restores twice the Hit Points while the effect lasts
    /// (the Periapt of Wound Closure: "Whenever you roll a Hit Point Die to regain
    /// Hit Points, double the number of Hit Points it restores"). Only a creature
    /// with Hit Point Dice: a monster has none
    DoubleHitPointDiceHealing {
        double_hit_point_dice_healing: bool,
    },
    /// Proficiency with these weapons while the effect lasts, a magic weapon made
    /// from one included (Bracers of Archery: "proficiency with the Longbow and
    /// Shortbow")
    WeaponProficiency {
        weapon_proficiency: Vec<ItemId>,
    },
    Concentration {
        #[serde(default)]
        break_concentration: bool,
        #[serde(default)]
        block_concentration: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectPhase {
    Apply,
    Unapply,
}

/// What an effect modifier is evaluated for: the creature, the effect that brings it, and
/// whether it is put on or taken off
struct ModifierChange {
    entity: Entity,
    source: ModifierSource,
    phase: EffectPhase,
}

impl EffectModifier {
    pub fn evaluate(
        &self,
        engine_state: &mut EngineState,
        entity: Entity,
        effect_id: &EffectId,
        phase: EffectPhase,
        context: Option<&ActionContext>,
    ) {
        let change = ModifierChange {
            entity,
            source: ModifierSource::Effect(effect_id.clone()),
            phase,
        };
        let world = &mut engine_state.world;
        match self {
            EffectModifier::Ability { ability: modifier } => {
                Self::evaluate_ability(modifier, world, change);
            }

            EffectModifier::Skill { skill: modifier } => {
                Self::evaluate_skill(modifier, world, change);
            }

            EffectModifier::SavingThrow {
                saving_throw: modifier,
            } => {
                Self::evaluate_saving_throw(modifier, world, change);
            }

            EffectModifier::AttackRoll {
                attack_roll_source: attack_source,
                attack_roll_modifier: modifier,
            } => {
                Self::evaluate_attack_roll(attack_source, modifier, world, change);
            }

            EffectModifier::DamageResistance {
                resistance: modifier,
            } => {
                Self::evaluate_damage_resistance(modifier, world, change);
            }

            EffectModifier::AlwaysPrepared {
                always_prepared,
                always_prepared_for,
            } => {
                Self::evaluate_always_prepared(always_prepared, always_prepared_for, world, change);
            }

            EffectModifier::SpellSaveDc { spell_save_dc } => {
                Self::evaluate_spell_save_dc(spell_save_dc, world, change);
            }

            EffectModifier::Resource {
                resource,
                amount,
                disable,
            } => {
                Self::evaluate_resource(resource, amount, disable, world, change);
            }

            EffectModifier::Speed { speed: modifier } => {
                Self::evaluate_speed(modifier, world, change);
            }

            EffectModifier::FreeMovement { free_movement } => {
                Self::evaluate_free_movement(free_movement, world, change);
            }

            EffectModifier::ExtraMovement { extra_movement } => {
                Self::evaluate_extra_movement(extra_movement, world, change);
            }

            EffectModifier::TemporaryHitPoints {
                temporary_hit_points,
            } => {
                Self::evaluate_temporary_hit_points(temporary_hit_points, context, world, change);
            }

            EffectModifier::HitPointMaximum { hit_point_maximum } => {
                Self::evaluate_hit_point_maximum(hit_point_maximum, context, world, change);
            }

            EffectModifier::Light { light } => {
                Self::evaluate_light(light, world, change);
            }

            EffectModifier::Darkvision { darkvision_feet } => {
                Self::evaluate_darkvision(darkvision_feet, world, change);
            }

            EffectModifier::DoubleHitPointDiceHealing {
                double_hit_point_dice_healing,
            } => {
                Self::evaluate_double_healing(double_hit_point_dice_healing, world, change);
            }

            EffectModifier::WeaponProficiency { weapon_proficiency } => {
                Self::evaluate_weapon_proficiency(weapon_proficiency, world, change);
            }

            EffectModifier::HitPointsPerLevel {
                hit_points_per_level,
            } => {
                Self::evaluate_hit_points_per_level(hit_points_per_level, world, change);
            }

            EffectModifier::Concentration {
                break_concentration,
                block_concentration,
            } => {
                Self::evaluate_concentration(
                    break_concentration,
                    block_concentration,
                    engine_state,
                    change,
                );
            }
        }
    }

    fn evaluate_damage_resistance(
        modifier: &DamageResistanceProvider,
        world: &mut World,
        change: ModifierChange,
    ) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        let res = systems::helpers::get_component_mut::<DamageResistances>(world, entity);
        let mitigation_effect = DamageMitigationEffect {
            source: source.clone(),
            operation: modifier.operation.clone(),
        };
        match phase {
            EffectPhase::Apply => {
                res.add_effect(modifier.damage_type, mitigation_effect);
            }
            EffectPhase::Unapply => {
                res.remove_effect(modifier.damage_type, &mitigation_effect);
            }
        }
    }

    fn evaluate_spell_save_dc(spell_save_dc: &i32, world: &mut World, change: ModifierChange) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        let spellbook = systems::helpers::get_component_mut::<Spellbook>(world, entity);
        let modifiers = spellbook.saving_throw_modifiers_mut();
        match phase {
            EffectPhase::Apply => modifiers.add_modifier(source, *spell_save_dc),
            EffectPhase::Unapply => {
                modifiers.remove_modifier(&source);
            }
        }
    }

    fn evaluate_free_movement(free_movement: &f32, world: &mut World, change: ModifierChange) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        let speed = systems::helpers::get_component_mut::<Speed>(world, entity);
        match phase {
            EffectPhase::Apply => {
                speed.add_free_movement_multiplier(source, *free_movement);
            }
            EffectPhase::Unapply => {
                speed.remove_free_movement_multiplier(&source);
            }
        }
    }

    fn evaluate_extra_movement(extra_movement: &f32, world: &mut World, change: ModifierChange) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        let speed = systems::helpers::get_component_mut::<Speed>(world, entity);
        match phase {
            EffectPhase::Apply => speed.add_extra_movement(source, *extra_movement),
            EffectPhase::Unapply => speed.remove_extra_movement(&source),
        }
    }

    fn evaluate_skill(modifier: &SkillModifierProvider, world: &mut World, change: ModifierChange) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        let skills = systems::helpers::get_component_mut::<SkillSet>(world, entity);
        Self::apply_d20_check_modifier(&mut *skills, modifier, source, phase);
    }

    fn evaluate_saving_throw(
        modifier: &SavingThrowModifierProvider,
        world: &mut World,
        change: ModifierChange,
    ) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        let saves = systems::helpers::get_component_mut::<SavingThrowSet>(world, entity);
        Self::apply_d20_check_modifier(&mut *saves, modifier, source, phase);
    }

    fn evaluate_ability(
        modifier: &AbilityModifierProvider,
        world: &mut World,
        change: ModifierChange,
    ) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        let abilities = systems::helpers::get_component_mut::<AbilityScoreMap>(world, entity);
        match (phase, modifier.floor) {
            (EffectPhase::Apply, Some(score)) => {
                abilities.add_floor(&modifier.ability, source, score);
            }
            (EffectPhase::Apply, None) => {
                abilities.add_modifier(&modifier.ability, source, modifier.delta);
            }
            (EffectPhase::Unapply, Some(_)) => {
                abilities.remove_floor(&modifier.ability, &source);
            }
            (EffectPhase::Unapply, None) => {
                abilities.remove_modifier(&modifier.ability, &source);
            }
        }
    }

    fn evaluate_attack_roll(
        attack_source: &Option<AttackSourceDefinition>,
        modifier: &D20Modifier,
        world: &mut World,
        change: ModifierChange,
    ) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        let sources = match attack_source {
            // Specific source means only apply to that source's attack rolls
            Some(attack_source) => vec![attack_source.source],
            // No source means all attack rolls
            None => AttackSource::all().to_vec(),
        };

        for attack_source in sources {
            match attack_source {
                AttackSource::Weapon(weapon_kind) => {
                    let loadout = systems::helpers::get_component_mut::<Loadout>(world, entity);
                    Self::apply_attack_roll_modifier(
                        loadout.attack_roll_template_mut(&weapon_kind),
                        modifier,
                        &source,
                        phase,
                    );
                }

                AttackSource::Spell => {
                    let spellbook = systems::helpers::get_component_mut::<Spellbook>(world, entity);
                    Self::apply_attack_roll_modifier(
                        spellbook.attack_roll_template_mut(),
                        modifier,
                        &source,
                        phase,
                    );
                }
            }
        }
    }

    fn evaluate_always_prepared(
        always_prepared: &[SpellId],
        always_prepared_for: &ClassId,
        world: &mut World,
        change: ModifierChange,
    ) {
        let ModifierChange { entity, phase, .. } = change;
        let class = ClassAndSubclass {
            class: always_prepared_for.clone(),
            subclass: None,
        };
        if let Some(state) =
            systems::helpers::get_component_mut::<Spellbook>(world, entity).class_state_mut(&class)
        {
            let prepared = &mut state.selections.always_prepared;
            for spell in always_prepared {
                match phase {
                    EffectPhase::Apply => prepared.insert(spell.clone()),
                    EffectPhase::Unapply => prepared.remove(spell),
                };
            }
        }
    }

    fn evaluate_resource(
        resource: &ResourceId,
        amount: &Option<ResourceAmount>,
        disable: &bool,
        world: &mut World,
        change: ModifierChange,
    ) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        let resources = systems::helpers::get_component_mut::<ResourceMap>(world, entity);
        match phase {
            EffectPhase::Apply => {
                if let Some(amount) = amount {
                    resources
                        .add(
                            resource.clone(),
                            ResourceBudgetKind::from_amount(amount, source.clone()),
                            &ResourceMergePolicy::add_all(),
                        )
                        .expect(&format!(
                            "Failed to add resource {} to entity {:?} from source {}",
                            resource, entity, source
                        ));
                }
                if *disable {
                    resources.disable_resource(resource, source.clone());
                }
            }
            EffectPhase::Unapply => {
                resources.remove_uses(resource, &source).expect(&format!(
                    "Failed to remove uses of resource {} from entity {:?} from source {}",
                    resource, entity, source
                ));
                if *disable {
                    resources.enable_resource(resource, &source);
                }
            }
        }
    }

    fn evaluate_speed(modifier: &SpeedModifierProvider, world: &mut World, change: ModifierChange) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        let speed = systems::helpers::get_component_mut::<Speed>(world, entity);
        match phase {
            EffectPhase::Apply => match &modifier.modifier {
                SpeedModifier::Flat(bonus) => {
                    speed.add_flat_modifier(
                        source,
                        bonus.evaluate_without_variables().unwrap().value,
                    );
                }
                SpeedModifier::Multiplier(multiplier) => {
                    speed.add_multiplier(source, *multiplier);
                }
            },
            EffectPhase::Unapply => match modifier.modifier {
                SpeedModifier::Flat(_) => {
                    speed.remove_flat_modifier(&source);
                }
                SpeedModifier::Multiplier(_) => {
                    speed.remove_multiplier(&source);
                }
            },
        }
    }

    fn evaluate_temporary_hit_points(
        temporary_hit_points: &HealEquation,
        context: Option<&ActionContext>,
        world: &mut World,
        change: ModifierChange,
    ) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        if let Some(context) = context {
            let amount = (temporary_hit_points.function)(world, entity, context)
                .evaluate()
                .total() as u32;
            match phase {
                // A swarm gains no Temporary Hit Points
                EffectPhase::Apply if !systems::swarm::is_swarm(world, entity) => {
                    let hit_points =
                        systems::helpers::get_component_mut::<HitPoints>(world, entity);
                    hit_points.set_temp(TemporaryHitPoints::new(amount, &source));
                }
                EffectPhase::Apply => {}
                EffectPhase::Unapply => {
                    let hit_points =
                        systems::helpers::get_component_mut::<HitPoints>(world, entity);
                    hit_points.clear_temp(&source);
                }
            }
        }
    }

    fn evaluate_double_healing(
        double_hit_point_dice_healing: &bool,
        world: &mut World,
        change: ModifierChange,
    ) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        if *double_hit_point_dice_healing
            && let Ok(mut dice) = world.get::<&mut HitPointDice>(entity)
        {
            match phase {
                EffectPhase::Apply => dice.add_doubling(source.clone()),
                EffectPhase::Unapply => dice.remove_doubling(&source),
            }
        }
    }

    fn evaluate_light(light: &LightRadius, world: &mut World, change: ModifierChange) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        if world.get::<&LightSources>(entity).is_err() {
            let _ = world.insert_one(entity, LightSources::default());
        }
        let sources = systems::helpers::get_component_mut::<LightSources>(world, entity);
        match phase {
            EffectPhase::Apply => sources.add(source.clone(), *light),
            EffectPhase::Unapply => sources.remove(&source),
        }
    }

    fn evaluate_darkvision(darkvision_feet: &u32, world: &mut World, change: ModifierChange) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        if world.get::<&Darkvision>(entity).is_err() {
            let _ = world.insert_one(entity, Darkvision::default());
        }
        let darkvision = systems::helpers::get_component_mut::<Darkvision>(world, entity);
        match phase {
            EffectPhase::Apply => darkvision.add(source.clone(), *darkvision_feet),
            EffectPhase::Unapply => darkvision.remove(&source),
        }
    }

    fn evaluate_weapon_proficiency(
        weapon_proficiency: &[ItemId],
        world: &mut World,
        change: ModifierChange,
    ) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        if world.get::<&WeaponItemProficiencyMap>(entity).is_err() {
            let _ = world.insert_one(entity, WeaponItemProficiencyMap::default());
        }
        let proficiencies =
            systems::helpers::get_component_mut::<WeaponItemProficiencyMap>(world, entity);
        for weapon in weapon_proficiency {
            match phase {
                EffectPhase::Apply => proficiencies.set_proficient(weapon.clone(), source.clone()),
                EffectPhase::Unapply => proficiencies.remove_proficient(weapon, &source),
            }
        }
    }

    fn evaluate_hit_points_per_level(
        hit_points_per_level: &u32,
        world: &mut World,
        change: ModifierChange,
    ) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        let max_before = systems::helpers::get_component::<HitPoints>(world, entity).max();
        {
            let mut hit_points = systems::helpers::get_component_mut::<HitPoints>(world, entity);
            match phase {
                EffectPhase::Apply => {
                    hit_points.add_per_level_bonus(&source, *hit_points_per_level)
                }
                EffectPhase::Unapply => hit_points.remove_per_level_bonus(&source),
            }
        }
        systems::health::update_hit_points(world, entity);
        let max_after = systems::helpers::get_component::<HitPoints>(world, entity).max();
        if max_after > max_before {
            systems::health::heal(world, entity, max_after - max_before);
        }
    }

    fn evaluate_concentration(
        break_concentration: &bool,
        block_concentration: &bool,
        engine_state: &mut EngineState,
        change: ModifierChange,
    ) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        if *break_concentration && phase == EffectPhase::Apply {
            systems::spells::break_concentration(engine_state, entity);
        }
        if *block_concentration {
            let spellbook =
                systems::helpers::get_component_mut::<Spellbook>(&mut engine_state.world, entity);
            match phase {
                EffectPhase::Apply => {
                    spellbook
                        .concentration_tracker_mut()
                        .block_concentration(source);
                }
                EffectPhase::Unapply => {
                    spellbook
                        .concentration_tracker_mut()
                        .unblock_concentration(&source);
                }
            }
        }
    }

    fn evaluate_hit_point_maximum(
        hit_point_maximum: &HealEquation,
        context: Option<&ActionContext>,
        world: &mut World,
        change: ModifierChange,
    ) {
        let ModifierChange {
            entity,
            source,
            phase,
        } = change;
        match phase {
            EffectPhase::Apply => {
                if let Some(context) = context {
                    let amount = (hit_point_maximum.function)(world, entity, context)
                        .evaluate()
                        .total()
                        .max(0) as u32;
                    systems::helpers::get_component_mut::<HitPoints>(world, entity)
                        .add_max_bonus(&source, amount);
                    systems::health::heal(world, entity, amount);
                }
            }
            EffectPhase::Unapply => {
                systems::helpers::get_component_mut::<HitPoints>(world, entity)
                    .remove_max_bonus(&source);
            }
        }
    }

    fn apply_d20_check_modifier<K>(
        modifiable: &mut D20CheckMap<K>,
        modifier: &D20CheckModifierProvider<K>,
        source: ModifierSource,
        phase: EffectPhase,
    ) where
        K: D20CheckKey + DeserializeOwned,
    {
        for kind in &modifier.kind {
            match phase {
                EffectPhase::Apply => {
                    modifier
                        .modifier
                        .apply(modifiable.get_mut(kind), source.clone());
                }
                EffectPhase::Unapply => {
                    modifier.modifier.remove(modifiable.get_mut(kind), &source);
                }
            }
        }
    }

    fn apply_attack_roll_modifier(
        check: &mut D20Check,
        modifier: &D20Modifier,
        source: &ModifierSource,
        phase: EffectPhase,
    ) {
        match phase {
            EffectPhase::Apply => modifier.apply(check, source.clone()),
            EffectPhase::Unapply => modifier.remove(check, source),
        }
    }
}

/// Trait for effects that rely on hooks rather than simple modifiers
pub trait HookEffect<HookFn> {
    fn build_hook(&self, effect_id: &EffectId) -> HookFn;

    fn combine_hooks(hooks: Vec<HookFn>) -> HookFn;
}

fn collect_effect_hooks<HookFn, HookDefinition>(
    definitions: &Vec<HookDefinition>,
    effect_id: &EffectId,
) -> Vec<HookFn>
where
    HookDefinition: HookEffect<HookFn>,
{
    definitions
        .iter()
        .map(|def| def.build_hook(effect_id))
        .collect::<Vec<HookFn>>()
}

/// A scripted d20 check hook: the script defines `check_hook` (pre-roll)
/// and/or `result_hook` (post-roll). Registry validation requires at least
/// one of the two.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum AttackRollHookDefinition {
    /// A script's d20 hooks
    Script {
        #[serde(deserialize_with = "script::d20_hook")]
        script: ScriptId,
        /// Restrict to attacks from one source; all attacks when omitted
        #[serde(default)]
        source: Option<AttackSourceDefinition>,
    },
    /// A modifier on the creature's own attack rolls while it is in a state (the
    /// Boar's Bloodied Fury: "While Bloodied, the boar has Advantage on attack
    /// rolls")
    Modifier {
        modifier: D20Modifier,
        /// Restrict to attacks from these sources ("melee attack rolls"); all
        /// attacks when empty
        #[serde(default)]
        sources: Vec<AttackSourceDefinition>,
        /// The state the creature must be in when it rolls; always when omitted
        #[serde(default, rename = "while", skip_serializing_if = "Option::is_none")]
        while_state: Option<CreatureState>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SavingThrowHookDefinition {
    /// A script's d20 hooks
    Script {
        #[serde(deserialize_with = "script::d20_hook")]
        script: ScriptId,
        /// Restrict to one saving throw kind; all of them when omitted
        #[serde(default)]
        kind: Option<SavingThrowKind>,
    },
    /// A modifier on the creature's own saving throws while it is in a state (the
    /// Berserker's Bloodied Frenzy: "While Bloodied, the berserker has Advantage on
    /// attack rolls and saving throws")
    Modifier {
        modifier: D20Modifier,
        /// Restrict to one saving throw kind; all of them when omitted
        #[serde(default)]
        kind: Option<SavingThrowKind>,
        /// The state the creature must be in when it rolls; always when omitted
        #[serde(default, rename = "while", skip_serializing_if = "Option::is_none")]
        while_state: Option<CreatureState>,
        /// Restrict to saves against this (Magic Resistance: "against spells and
        /// other magical effects"); every save when omitted
        #[serde(default, skip_serializing_if = "Option::is_none")]
        against: Option<SaveAgainst>,
    },
    /// The kept die of the creature's own saving throw counts as at least this
    /// face (the Periapt of Wound Closure: "Whenever you make a Death Saving
    /// Throw, you can change a roll of 9 or lower to a 10"), the outcome decided
    /// from it. A face that helps is always taken
    MinimumRoll {
        minimum_roll: u8,
        /// Restrict to one saving throw kind; all of them when omitted
        #[serde(default)]
        kind: Option<SavingThrowKind>,
    },
}

/// d20 hooks that add `modifier` to the creature's own check, only while it is in
/// `while_state` and, for a saving throw, only against `against`, when given.
fn build_d20_modifier_hooks(
    modifier: &D20Modifier,
    while_state: Option<CreatureState>,
    against: Option<SaveAgainst>,
    effect: &EffectId,
) -> D20CheckHooks {
    let modifier = modifier.clone();
    let source = ModifierSource::Effect(effect.clone());
    D20CheckHooks {
        ability_hook: Arc::new(|_, _, _| None),
        check_hook: Arc::new(move |engine_state, entity, check| {
            if while_state.is_none_or(|state| state.holds(engine_state, entity))
                && against.is_none_or(|against| against.matches(check))
            {
                modifier.apply(check, source.clone());
            }
        }),
        result_hook: Arc::new(|_, _, _| {}),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SkillCheckHookDefinition {
    #[serde(deserialize_with = "script::d20_hook")]
    pub script: ScriptId,
    /// Restrict to one skill; all skills when omitted
    #[serde(default)]
    pub skill: Option<Skill>,
}

/// Wires a script into a `D20CheckHooks` pair. Each side only fires if the
/// script actually defines the corresponding function.
fn build_d20_check_hooks(script: &ScriptId) -> D20CheckHooks {
    D20CheckHooks {
        ability_hook: Arc::new({
            let script = script.clone();
            move |engine_state, entity, check| {
                if script_defines(&script, ScriptFunction::D20AbilityHook) {
                    systems::scripts::evaluate_d20_ability_hook(
                        &script,
                        engine_state,
                        entity,
                        check,
                    )
                } else {
                    None
                }
            }
        }),
        check_hook: Arc::new({
            let script = script.clone();
            move |engine_state, entity, check| {
                if script_defines(&script, ScriptFunction::D20CheckHook) {
                    systems::scripts::evaluate_d20_check_hook(&script, engine_state, entity, check);
                }
            }
        }),
        result_hook: Arc::new({
            let script = script.clone();
            move |engine_state, entity, result| {
                if script_defines(&script, ScriptFunction::D20CheckResultHook) {
                    systems::scripts::evaluate_d20_result_hook(
                        &script,
                        engine_state,
                        entity,
                        result,
                    );
                }
            }
        }),
    }
}

fn script_defines(script: &ScriptId, function: ScriptFunction) -> bool {
    ScriptsRegistry::get(script).is_some_and(|s| function.defined_in_script(s))
}

fn insert_d20_check_hooks<K>(map: &mut HashMap<K, D20CheckHooks>, key: K, hooks: D20CheckHooks)
where
    K: Eq + Hash + Clone,
{
    match map.remove(&key) {
        Some(existing) => {
            map.insert(key, D20CheckHooks::combined(vec![existing, hooks]));
        }
        None => {
            map.insert(key, hooks);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum AttackedHookDefinition {
    Script {
        #[serde(deserialize_with = "script::attacked_hook")]
        script: ScriptId,
    },
    Modifier {
        modifier: D20Modifier,
        #[serde(default)]
        attacked_by: Option<EffectEntiyReference>,
        #[serde(default)]
        distance: Option<LengthExpressionDefinition>,
    },
}

impl HookEffect<AttackedHook> for AttackedHookDefinition {
    fn build_hook(&self, effect: &EffectId) -> AttackedHook {
        match self {
            AttackedHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &EngineState,
                          effect: &EffectInstance,
                          victim: Entity,
                          attacker: Entity,
                          check: &mut D20Check| {
                        systems::scripts::evaluate_attacked_hook(
                            &script_id,
                            engine_state,
                            effect,
                            victim,
                            attacker,
                            check,
                        );
                    },
                )
            }

            AttackedHookDefinition::Modifier {
                modifier,
                attacked_by,
                distance,
            } => {
                let modifier_source = ModifierSource::Effect(effect.clone());
                Arc::new({
                    let modifier = modifier.clone();
                    let attacked_by = *attacked_by;
                    let distance = distance.clone();

                    move |engine_state: &EngineState,
                          effect: &EffectInstance,
                          victim: Entity,
                          attacker: Entity,
                          check: &mut D20Check| {
                        if let Some(distance_expression) = &distance {
                            let distance_between = systems::geometry::distance_between_entities(
                                &engine_state.world,
                                victim,
                                attacker,
                            )
                            .unwrap();

                            let max_distance =
                                distance_expression.evaluate_without_variables().unwrap();

                            if distance_between > max_distance {
                                return;
                            }
                        }

                        if let Some(attacked_by) = attacked_by {
                            // Only apply if the attacker matches the reference
                            let attacker_matches = match attacked_by {
                                EffectEntiyReference::Applier => {
                                    effect.applier(&engine_state.world) == Some(attacker)
                                }
                                // Target reference doesn't make sense here?
                                EffectEntiyReference::Target => false,
                            };
                            if !attacker_matches {
                                return;
                            }
                        }

                        modifier.apply(check, modifier_source.clone());
                    }
                })
            }
        }
    }

    fn combine_hooks(hooks: Vec<AttackedHook>) -> AttackedHook {
        Arc::new(move |world, victim, attacker, effect, attack_roll| {
            for hook in &hooks {
                hook(world, victim, attacker, effect, attack_roll);
            }
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum DamageRollHookDefinition {
    Script {
        #[serde(deserialize_with = "script::damage_roll_hook")]
        script: ScriptId,
    },
    /// A bonus to the damage of attacks made with these weapons, a magic weapon
    /// made from one included (Bracers of Archery: "a +2 bonus to damage rolls
    /// made with such weapons"). It goes on the weapon's own damage
    WithWeapons {
        weapons: Vec<ItemId>,
        damage_bonus: i32,
    },
}

impl HookEffect<DamageRollHook> for DamageRollHookDefinition {
    fn build_hook(&self, effect: &EffectId) -> DamageRollHook {
        match self {
            DamageRollHookDefinition::WithWeapons {
                weapons,
                damage_bonus,
            } => {
                let weapons = weapons.clone();
                let bonus = *damage_bonus;
                let source = ModifierSource::Effect(effect.clone());
                Arc::new(
                    move |engine_state: &EngineState,
                          entity: Entity,
                          damage_roll: &mut DamageRoll,
                          action: &ActionData,
                          _resolution: &ActionConditionResolution| {
                        let context = &action.context;
                        let weapon_attack = context.attack.as_ref().is_some_and(|attack| {
                            matches!(
                                attack.kind,
                                ActionAttackKind::MeleeWeapon
                                    | ActionAttackKind::RangedWeapon
                                    | ActionAttackKind::ThrownWeapon
                            )
                        });
                        let Some(slot) = context.equipped_slot() else {
                            return;
                        };
                        if !weapon_attack {
                            return;
                        }
                        let loadout = systems::loadout::loadout(&engine_state.world, entity);
                        let with_named = loadout
                            .weapon_in_hand(slot)
                            .is_some_and(|weapon| weapons.iter().any(|named| weapon.is_a(named)));
                        if with_named && let Some(component) = damage_roll.components.first_mut() {
                            crate::components::modifier::Modifiable::add_modifier(
                                component,
                                source.clone(),
                                bonus,
                            );
                        }
                    },
                )
            }
            DamageRollHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &EngineState,
                          entity: Entity,
                          damage_roll: &mut DamageRoll,
                          action: &ActionData,
                          resolution: &ActionConditionResolution| {
                        systems::scripts::evaluate_damage_roll_hook(
                            &script_id,
                            engine_state,
                            entity,
                            damage_roll,
                            action,
                            resolution,
                        );
                    },
                )
            }
        }
    }

    fn combine_hooks(hooks: Vec<DamageRollHook>) -> DamageRollHook {
        Arc::new(
            move |engine_state: &EngineState,
                  entity: Entity,
                  damage_roll: &mut DamageRoll,
                  action,
                  resolution| {
                for hook in &hooks {
                    hook(engine_state, entity, damage_roll, action, resolution);
                }
            },
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum DamageRollResultHookDefinition {
    Script {
        #[serde(deserialize_with = "script::damage_roll_result_hook")]
        script: ScriptId,
    },
}

impl HookEffect<DamageRollResultHook> for DamageRollResultHookDefinition {
    fn build_hook(&self, _effect: &EffectId) -> DamageRollResultHook {
        match self {
            DamageRollResultHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &EngineState,
                          entity: Entity,
                          damage_roll_result: &mut DamageRollResult,
                          action: &ActionData,
                          resolution: &ActionConditionResolution| {
                        systems::scripts::evaluate_damage_roll_result_hook(
                            &script_id,
                            engine_state,
                            entity,
                            damage_roll_result,
                            action,
                            resolution,
                        );
                    },
                )
            }
        }
    }

    fn combine_hooks(hooks: Vec<DamageRollResultHook>) -> DamageRollResultHook {
        Arc::new(
            move |engine_state: &EngineState,
                  entity: Entity,
                  damage_roll_result: &mut DamageRollResult,
                  action: &ActionData,
                  resolution: &ActionConditionResolution| {
                for hook in &hooks {
                    hook(engine_state, entity, damage_roll_result, action, resolution);
                }
            },
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum DamageOnFailureHookDefinition {
    Script {
        #[serde(deserialize_with = "script::damage_on_failure_hook")]
        script: ScriptId,
    },
}

impl HookEffect<DamageOnFailureHook> for DamageOnFailureHookDefinition {
    fn build_hook(&self, _effect: &EffectId) -> DamageOnFailureHook {
        match self {
            DamageOnFailureHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &EngineState, actor: Entity, action: &ActionData| {
                        systems::scripts::evaluate_damage_on_failure_hook(
                            &script_id,
                            engine_state,
                            actor,
                            action,
                        )
                    },
                )
            }
        }
    }

    /// Any hook that says yes wins
    fn combine_hooks(hooks: Vec<DamageOnFailureHook>) -> DamageOnFailureHook {
        Arc::new(
            move |engine_state: &EngineState, actor: Entity, action: &ActionData| {
                hooks.iter().any(|hook| hook(engine_state, actor, action))
            },
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum HealingHookDefinition {
    Script {
        #[serde(deserialize_with = "script::healing_hook")]
        script: ScriptId,
    },
}

impl HookEffect<HealingHook> for HealingHookDefinition {
    fn build_hook(&self, _effect: &EffectId) -> HealingHook {
        match self {
            HealingHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &EngineState,
                          healer: Entity,
                          target: Entity,
                          action: &ActionData,
                          healing: &mut ModifierMap| {
                        systems::scripts::evaluate_healing_hook(
                            &script_id,
                            engine_state,
                            healer,
                            target,
                            action,
                            healing,
                        );
                    },
                )
            }
        }
    }

    fn combine_hooks(hooks: Vec<HealingHook>) -> HealingHook {
        Arc::new(
            move |engine_state: &EngineState,
                  healer: Entity,
                  target: Entity,
                  action: &ActionData,
                  healing: &mut ModifierMap| {
                for hook in &hooks {
                    hook(engine_state, healer, target, action, healing);
                }
            },
        )
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ArmorClassHookDefinition {
    Modifier {
        modifier: ArmorClassModifierProvider,
    },
    Script {
        #[serde(deserialize_with = "script::armor_class_hook")]
        script: ScriptId,
    },
}

impl HookEffect<ArmorClassHook> for ArmorClassHookDefinition {
    fn build_hook(&self, effect: &EffectId) -> ArmorClassHook {
        match self {
            ArmorClassHookDefinition::Modifier { modifier } => Arc::new({
                let modifier = modifier.clone();
                let effect = effect.clone();
                move |_engine_state, _entity, armor_class| {
                    armor_class
                        .add_modifier(ModifierSource::Effect(effect.clone()), modifier.delta);
                }
            }),

            ArmorClassHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &EngineState,
                          entity: Entity,
                          armor_class: &mut ArmorClass| {
                        systems::scripts::evaluate_armor_class_hook(
                            &script_id,
                            engine_state,
                            entity,
                            armor_class,
                        );
                    },
                )
            }
        }
    }

    fn combine_hooks(hooks: Vec<ArmorClassHook>) -> ArmorClassHook {
        Arc::new(move |engine_state, entity, armor_class| {
            for hook in &hooks {
                hook(engine_state, entity, armor_class);
            }
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ActionHookDefinition {
    Script {
        #[serde(deserialize_with = "script::action_hook")]
        script: ScriptId,
    },
}

impl HookEffect<ActionHook> for ActionHookDefinition {
    fn build_hook(&self, _effect: &EffectId) -> ActionHook {
        match self {
            ActionHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &mut EngineState, action_data: &ActionData| {
                        systems::scripts::evaluate_action_hook(
                            &script_id,
                            engine_state,
                            action_data,
                        );
                    },
                )
            }
        }
    }

    fn combine_hooks(hooks: Vec<ActionHook>) -> ActionHook {
        Arc::new(
            move |engine_state: &mut EngineState, action_data: &ActionData| {
                for hook in &hooks {
                    hook(engine_state, action_data);
                }
            },
        )
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ActionResultHookDefinition {
    Script {
        #[serde(deserialize_with = "script::action_result_hook")]
        script: ScriptId,
    },
}

impl std::fmt::Debug for ActionResultHookDefinition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ActionResultHookDefinition::Script { script } => {
                f.debug_struct("Script").field("script", script).finish()
            }
        }
    }
}

impl HookEffect<ActionResultHook> for ActionResultHookDefinition {
    fn build_hook(&self, _effect: &EffectId) -> ActionResultHook {
        match self {
            ActionResultHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &mut EngineState,
                          action_data: &ActionData,
                          results: &ActionResult| {
                        systems::scripts::evaluate_action_result_hook(
                            &script_id,
                            engine_state,
                            action_data,
                            results,
                        );
                    },
                )
            }
        }
    }

    fn combine_hooks(hooks: Vec<ActionResultHook>) -> ActionResultHook {
        Arc::new(
            move |engine_state: &mut EngineState,
                  action_data: &ActionData,
                  results: &ActionResult| {
                for hook in &hooks {
                    hook(engine_state, action_data, results);
                }
            },
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ResourceCostHookDefinition {
    Script {
        #[serde(deserialize_with = "script::resource_cost_hook")]
        script: ScriptId,
    },
}

impl HookEffect<ResourceCostHook> for ResourceCostHookDefinition {
    fn build_hook(&self, _effect: &EffectId) -> ResourceCostHook {
        match self {
            ResourceCostHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &EngineState,
                          entity: Entity,
                          action: &ActionId,
                          context: &ActionContext,
                          resource_costs: &mut ResourceAmountMap| {
                        systems::scripts::evaluate_resource_cost_hook(
                            &script_id,
                            engine_state,
                            entity,
                            action,
                            context,
                            resource_costs,
                        );
                    },
                )
            }
        }
    }

    fn combine_hooks(hooks: Vec<ResourceCostHook>) -> ResourceCostHook {
        Arc::new(
            move |engine_state: &EngineState,
                  entity: Entity,
                  action: &ActionId,
                  context: &ActionContext,
                  resource_costs: &mut ResourceAmountMap| {
                for hook in &hooks {
                    hook(engine_state, entity, action, context, resource_costs);
                }
            },
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ActionUsabilityHookDefinition {
    Script {
        #[serde(deserialize_with = "script::action_usability_hook")]
        script: ScriptId,
    },
}

impl HookEffect<ActionUsabilityHook> for ActionUsabilityHookDefinition {
    fn build_hook(&self, _effect: &EffectId) -> ActionUsabilityHook {
        match self {
            ActionUsabilityHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &EngineState,
                          entity: Entity,
                          action: &ActionId,
                          context: &ActionContext| {
                        systems::scripts::evaluate_action_usability_hook(
                            &script_id,
                            engine_state,
                            entity,
                            action,
                            context,
                        )
                    },
                )
            }
        }
    }

    /// The first hook to object wins
    fn combine_hooks(hooks: Vec<ActionUsabilityHook>) -> ActionUsabilityHook {
        Arc::new(
            move |engine_state: &EngineState,
                  entity: Entity,
                  action: &ActionId,
                  context: &ActionContext| {
                hooks
                    .iter()
                    .find_map(|hook| hook(engine_state, entity, action, context))
            },
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PreDamageMitigationHookDefinition {
    Script {
        #[serde(deserialize_with = "script::pre_damage_mitigation_hook")]
        script: ScriptId,
    },
}

impl HookEffect<PreDamageMitigationHook> for PreDamageMitigationHookDefinition {
    fn build_hook(&self, _effect: &EffectId) -> PreDamageMitigationHook {
        match self {
            PreDamageMitigationHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &EngineState,
                          effect: &EffectInstance,
                          entity: Entity,
                          damage_roll_result: &mut DamageRollResult,
                          action: Option<&ActionData>,
                          resolution: Option<&ActionConditionResolution>| {
                        systems::scripts::evaluate_pre_damage_mitigation_hook(
                            &script_id,
                            engine_state,
                            entity,
                            effect,
                            damage_roll_result,
                            action,
                            resolution,
                        );
                    },
                )
            }
        }
    }

    fn combine_hooks(hooks: Vec<PreDamageMitigationHook>) -> PreDamageMitigationHook {
        Arc::new(
            move |engine_state: &EngineState,
                  effect: &EffectInstance,
                  entity: Entity,
                  damage_roll_result: &mut DamageRollResult,
                  action: Option<&ActionData>,
                  resolution: Option<&ActionConditionResolution>| {
                for hook in &hooks {
                    hook(
                        engine_state,
                        effect,
                        entity,
                        damage_roll_result,
                        action,
                        resolution,
                    );
                }
            },
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PostDamageMitigationHookDefinition {
    Script {
        #[serde(deserialize_with = "script::post_damage_mitigation_hook")]
        script: ScriptId,
    },
    /// Immunity to the damage of one spell: "you have Immunity to damage from the
    /// Magic Missile spell" (Brooch of Shielding). Every component of damage
    /// dealt by a cast of the spell comes to 0, with the effect's Immunity
    /// named on it
    ImmuneToSpell { immune_to_spell: SpellId },
}

impl HookEffect<PostDamageMitigationHook> for PostDamageMitigationHookDefinition {
    fn build_hook(&self, effect: &EffectId) -> PostDamageMitigationHook {
        match self {
            PostDamageMitigationHookDefinition::ImmuneToSpell { immune_to_spell } => {
                let spell = immune_to_spell.clone();
                let immunity = DamageMitigationEffect {
                    source: ModifierSource::Effect(effect.clone()),
                    operation: MitigationOperation::Immunity,
                };
                Arc::new(
                    move |_engine_state: &EngineState,
                          _entity: Entity,
                          result: &mut DamageMitigationResult,
                          action: Option<&ActionData>,
                          _resolution: Option<&ActionConditionResolution>| {
                        let cast = action
                            .and_then(|action| action.context.spell.as_ref())
                            .is_some_and(|cast| cast.id == spell);
                        if !cast {
                            return;
                        }
                        for component in &mut result.components {
                            component.after_mods = 0;
                            component.modifiers.push(immunity.clone());
                        }
                        result.total = 0;
                    },
                )
            }
            PostDamageMitigationHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &EngineState,
                          entity: Entity,
                          damage_mitigation_result: &mut DamageMitigationResult,
                          action: Option<&ActionData>,
                          resolution: Option<&ActionConditionResolution>| {
                        systems::scripts::evaluate_post_damage_mitigation_hook(
                            &script_id,
                            engine_state,
                            entity,
                            damage_mitigation_result,
                            action,
                            resolution,
                        );
                    },
                )
            }
        }
    }

    fn combine_hooks(hooks: Vec<PostDamageMitigationHook>) -> PostDamageMitigationHook {
        Arc::new(
            move |engine_state: &EngineState,
                  entity: Entity,
                  damage_mitigation_result: &mut DamageMitigationResult,
                  action: Option<&ActionData>,
                  resolution: Option<&ActionConditionResolution>| {
                for hook in &hooks {
                    hook(
                        engine_state,
                        entity,
                        damage_mitigation_result,
                        action,
                        resolution,
                    );
                }
            },
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum DeathHookDefinition {
    Script {
        #[serde(deserialize_with = "script::death_hook")]
        script: ScriptId,
    },
}

impl HookEffect<DeathHook> for DeathHookDefinition {
    fn build_hook(&self, _effect: &EffectId) -> DeathHook {
        match self {
            DeathHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &mut EngineState,
                          victim: Entity,
                          killer: Option<Entity>,
                          applier: Option<Entity>| {
                        systems::scripts::evaluate_death_hook(
                            &script_id,
                            engine_state,
                            victim,
                            killer,
                            applier,
                        );
                    },
                )
            }
        }
    }

    fn combine_hooks(hooks: Vec<DeathHook>) -> DeathHook {
        Arc::new(
            move |engine_state: &mut EngineState,
                  victim: Entity,
                  killer: Option<Entity>,
                  applier: Option<Entity>| {
                for hook in &hooks {
                    hook(engine_state, victim, killer, applier);
                }
            },
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PreDeathHookDefinition {
    Script {
        #[serde(deserialize_with = "script::pre_death_hook")]
        script: ScriptId,
    },
}

impl HookEffect<PreDeathHook> for PreDeathHookDefinition {
    fn build_hook(&self, _effect: &EffectId) -> PreDeathHook {
        match self {
            PreDeathHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &mut EngineState,
                          victim: Entity,
                          killer: Option<Entity>,
                          applier: Option<Entity>| {
                        systems::scripts::evaluate_pre_death_hook(
                            &script_id,
                            engine_state,
                            victim,
                            killer,
                            applier,
                        );
                    },
                )
            }
        }
    }

    fn combine_hooks(hooks: Vec<PreDeathHook>) -> PreDeathHook {
        Arc::new(
            move |engine_state: &mut EngineState,
                  victim: Entity,
                  killer: Option<Entity>,
                  applier: Option<Entity>| {
                for hook in &hooks {
                    hook(engine_state, victim, killer, applier);
                }
            },
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum RestHookDefinition {
    Script {
        #[serde(deserialize_with = "script::rest_hook")]
        script: ScriptId,
    },
}

impl HookEffect<RestHook> for RestHookDefinition {
    fn build_hook(&self, _effect: &EffectId) -> RestHook {
        match self {
            RestHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &mut EngineState, entity: Entity, kind: &RestKind| {
                        systems::scripts::evaluate_rest_hook(
                            &script_id,
                            engine_state,
                            entity,
                            kind,
                        );
                    },
                )
            }
        }
    }

    fn combine_hooks(hooks: Vec<RestHook>) -> RestHook {
        Arc::new(
            move |engine_state: &mut EngineState, entity: Entity, kind: &RestKind| {
                for hook in &hooks {
                    hook(engine_state, entity, kind);
                }
            },
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum TurnStartHookDefinition {
    Script {
        #[serde(deserialize_with = "script::turn_start_hook")]
        script: ScriptId,
    },
}

impl HookEffect<TurnStartHook> for TurnStartHookDefinition {
    fn build_hook(&self, _effect: &EffectId) -> TurnStartHook {
        match self {
            TurnStartHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(move |engine_state: &mut EngineState, entity: Entity| {
                    systems::scripts::evaluate_turn_start_hook(&script_id, engine_state, entity);
                })
            }
        }
    }

    fn combine_hooks(hooks: Vec<TurnStartHook>) -> TurnStartHook {
        Arc::new(move |engine_state, entity| {
            for hook in &hooks {
                hook(engine_state, entity);
            }
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SpeedHookDefinition {
    Script {
        #[serde(deserialize_with = "script::speed_hook")]
        script: ScriptId,
    },
}

impl HookEffect<SpeedHook> for SpeedHookDefinition {
    fn build_hook(&self, _effect: &EffectId) -> SpeedHook {
        match self {
            SpeedHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &EngineState, entity: Entity, speed: &mut Speed| {
                        systems::scripts::evaluate_speed_hook(
                            &script_id,
                            engine_state,
                            entity,
                            speed,
                        );
                    },
                )
            }
        }
    }

    fn combine_hooks(hooks: Vec<SpeedHook>) -> SpeedHook {
        Arc::new(move |engine_state, entity, speed| {
            for hook in &hooks {
                hook(engine_state, entity, speed);
            }
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum EffectLifetimeHookDefinition {
    Script {
        #[serde(deserialize_with = "script::effect_lifetime_hook")]
        script: ScriptId,
    },
}

impl HookEffect<EffectLifetimeHook> for EffectLifetimeHookDefinition {
    fn build_hook(&self, _effect: &EffectId) -> EffectLifetimeHook {
        match self {
            EffectLifetimeHookDefinition::Script { script } => {
                let script_id = script.clone();
                Arc::new(
                    move |engine_state: &EngineState,
                          applier: Entity,
                          target: Entity,
                          effect_id: &EffectId,
                          lifetime: &mut EffectLifetime| {
                        systems::scripts::evaluate_effect_lifetime_hook(
                            &script_id,
                            engine_state,
                            applier,
                            target,
                            effect_id,
                            lifetime,
                        );
                    },
                )
            }
        }
    }

    fn combine_hooks(hooks: Vec<EffectLifetimeHook>) -> EffectLifetimeHook {
        Arc::new(move |engine_state, applier, target, effect_id, lifetime| {
            for hook in &hooks {
                hook(engine_state, applier, target, effect_id, lifetime);
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Berserker's Bloodied Frenzy: "While Bloodied, the berserker has
    /// Advantage on attack rolls and saving throws."
    #[test]
    fn a_while_bloodied_modifier_reads_on_attack_rolls_and_saving_throws() {
        let definition: EffectDefinition = serde_json::from_value(serde_json::json!({
            "id": "nat20_core::effect.test.bloodied_frenzy",
            "kind": "buff",
            "description": "While Bloodied, Advantage on attack rolls and saving throws.",
            "on_attack_roll": [{ "modifier": "advantage", "while": "bloodied" }],
            "on_saving_throw": [{ "modifier": "advantage", "while": "bloodied" }]
        }))
        .unwrap();
        assert!(matches!(
            definition.on_attack_roll[..],
            [AttackRollHookDefinition::Modifier {
                while_state: Some(CreatureState::Bloodied),
                ..
            }]
        ));
        assert!(matches!(
            definition.on_saving_throw[..],
            [SavingThrowHookDefinition::Modifier {
                kind: None,
                while_state: Some(CreatureState::Bloodied),
                ..
            }]
        ));
        let effect = Effect::from(definition);
        assert_eq!(effect.on_attack_roll.len(), AttackSource::all().len());
        assert_eq!(
            effect.on_saving_throw.len(),
            SavingThrowKind::iter().count()
        );
    }
}
