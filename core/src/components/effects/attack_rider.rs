//! A rider bound to one of a creature's attacks (SRD 5.2.1 monster stat blocks), e.g.
//! the Ghoul's Claw: "Hit: 4 (1d4 + 2) Slashing damage. If the target is a creature
//! that isn't an Undead or Elf, it is subjected to the following effect.
//! Constitution Saving Throw: DC 10. Failure: The target has the Paralyzed condition
//! until the end of its next turn."
//!
//! Or the Brown Bear's Claw, with no saving throw: "Hit: 5 (1d4 + 3) Slashing
//! damage. If the target is a Large or smaller creature, it has the Prone
//! condition."
//!
//! On a hit with the named weapon, a target that is not exempt and not too big
//! makes the saving throw against the DC the stat block states, if it states one;
//! on a failure, or on every hit when there is no save, the effect is applied
//! with its lifetime. A target that already has the effect is left as it is. A
//! condition immunity holds as for every other effect.
//!
//! A grappling rider also states the grapple (the Giant Crab's Claw: "If the
//! target is a Medium or smaller creature, it has the Grappled condition (escape
//! DC 11) from one of two claws"): its escape DC, and how many the claws hold. At
//! that number a hit grapples no one new.

use std::sync::Arc;

use hecs::Entity;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::action::{
            ActionConditionResolution, ActionResult, ActionResultComponent, EffectResult,
            EffectResultKind,
        },
        d20::D20CheckDC,
        effects::{
            effect::{EffectInstanceTemplate, EffectLifetimeTemplate},
            grapple::GrappleTemplate,
            hooks::ActionResultHook,
        },
        id::{EffectId, EntityIdentifier, ItemId, SpeciesId},
        modifier::{ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        species::{CreatureSize, CreatureType},
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    systems::{self, effects::EffectApplicationResult},
};

/// What a hit with one weapon does besides its damage: an effect, either on every
/// hit or on a failed saving throw against a fixed DC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AttackRiderDefinition {
    /// The weapon item whose hits carry the rider, e.g. the Ghoul's Claw
    pub weapon: ItemId,
    /// Targets of these creature types are not subjected to the rider (Undead)
    #[serde(default)]
    pub unless_creature_types: Vec<CreatureType>,
    /// Targets of these species are not subjected to the rider (Elf)
    #[serde(default)]
    pub unless_species: Vec<SpeciesId>,
    /// Targets larger than this are not subjected to the rider (the Brown Bear's
    /// Claw: "a Large or smaller creature"); no limit when absent
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_size: Option<CreatureSize>,
    /// The saving throw the target makes; with none, every hit applies the effect
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saving_throw: Option<SavingThrowKind>,
    /// The DC the stat block states; given exactly when `saving_throw` is
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dc: Option<i32>,
    /// The effect the rider applies, e.g. `effect.condition.paralyzed`
    pub effect: EffectId,
    /// How long that effect lasts, e.g. until the end of the target's next turn
    pub lifetime: EffectLifetimeTemplate,
    /// The grapple the effect holds its target by, for a rider that lays Grappled:
    /// its escape DC, range, how many it holds and what is tied to it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grapple: Option<GrappleTemplate>,
}

impl AttackRiderDefinition {
    /// The hook that applies the rider, built when the registry loads.
    ///
    /// # Panics
    ///
    /// When only one of `saving_throw` and `dc` is given, so a malformed entry
    /// fails at load and not in the middle of a fight.
    pub fn on_action_result(&self, effect_id: &EffectId) -> ActionResultHook {
        self.save();
        let rider = self.clone();
        let source = ModifierSource::Effect(effect_id.clone());
        Arc::new(move |engine_state, data, result| {
            rider.apply(engine_state, data, result, &source);
        })
    }

    fn apply(
        &self,
        engine_state: &mut EngineState,
        data: &ActionData,
        result: &ActionResult,
        source: &ModifierSource,
    ) {
        let resolution = result.resolution();
        if !resolution.is_attack_roll() || !resolution.is_success() {
            return;
        }
        let context = &data.context;
        if !context.is_weapon_attack() {
            return;
        }
        let actor = data.actor.id();
        let Some(slot) = context.attack.as_ref().and_then(|attack| attack.slot) else {
            return;
        };
        let is_weapon = systems::loadout::loadout(&engine_state.world, actor)
            .item_in_slot(&slot)
            .is_some_and(|weapon| weapon == &self.weapon);
        if !is_weapon {
            return;
        }
        let target = result.target.id();
        if self.is_exempt(engine_state, target) {
            return;
        }

        if systems::effects::has_effect(engine_state, target, &self.effect) {
            return;
        }

        if let Some(grapple) = &self.grapple
            && systems::grapple::held_by(engine_state, actor, source).len()
                >= usize::from(grapple.holds)
        {
            return;
        }

        let resolution = match self.save() {
            Some((saving_throw, dc_value)) => {
                let mut dc = ModifierMap::default();
                dc.add_modifier(source.clone(), dc_value);
                let dc = D20CheckDC::SavingThrow {
                    saving_throw,
                    dc: dc.evaluate(),
                };
                let event = systems::d20::check(engine_state, target, &dc);
                let EventKind::D20CheckPerformed { result: save, .. } = &event.kind else {
                    unreachable!("systems::d20::check always produces a D20CheckPerformed");
                };
                let save = save.clone();
                // Logged first so the event log reads save-then-consequences
                engine_state.process_event(event);
                if save.is_success(&dc) {
                    return;
                }
                ActionConditionResolution::Conditional { dc, result: save }
            }
            None => ActionConditionResolution::Unconditional,
        };

        let applied = systems::effects::add_effect_template(
            engine_state,
            actor,
            target,
            source.clone(),
            &EffectInstanceTemplate {
                effect_id: self.effect.clone(),
                lifetime: self.lifetime,
                end_condition: None,
                grapple: self.grapple.clone(),
            },
            Some(context),
            resolution.clone(),
        );
        if let EffectApplicationResult::Added(_) = applied {
            let mut effects = systems::effects::effect_id_and_children(&self.effect);
            if let Some(grapple) = &self.grapple {
                effects.extend(grapple.tied.iter().cloned());
            }
            engine_state.process_event(Event::action_result_event(
                EntityIdentifier::from_world(&engine_state.world, target),
                ActionResultComponent::Effect(EffectResult {
                    resolution,
                    effects,
                    result: EffectResultKind::Applied,
                }),
            ));
        }
    }

    /// The saving throw and its DC, when the rider has one. Panics when only one
    /// of the two is given (checked at load by [`Self::on_action_result`]).
    fn save(&self) -> Option<(SavingThrowKind, i32)> {
        match (self.saving_throw, self.dc) {
            (Some(saving_throw), Some(dc)) => Some((saving_throw, dc)),
            (None, None) => None,
            _ => panic!(
                "{}: an attack rider needs both saving_throw and dc, or neither",
                self.weapon
            ),
        }
    }

    /// Whether the target is not a creature the rider can reach, is too big for
    /// it, or is one it names as exempt.
    fn is_exempt(&self, engine_state: &EngineState, target: Entity) -> bool {
        let world = &engine_state.world;
        let Ok(creature_type) = world.get::<&CreatureType>(target) else {
            // Not a creature
            return true;
        };
        if self.unless_creature_types.contains(&creature_type) {
            return true;
        }
        if let Some(max_size) = &self.max_size
            && world
                .get::<&CreatureSize>(target)
                .is_ok_and(|size| *size > *max_size)
        {
            return true;
        }
        world
            .get::<&SpeciesId>(target)
            .is_ok_and(|species| self.unless_species.contains(&species))
    }
}
