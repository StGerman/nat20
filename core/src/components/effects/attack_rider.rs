//! A rider bound to one of a creature's attacks (SRD 5.2.1 monster stat blocks), e.g.
//! the Ghoul's Claw: "Hit: 4 (1d4 + 2) Slashing damage. If the target is a creature
//! that isn't an Undead or Elf, it is subjected to the following effect.
//! Constitution Saving Throw: DC 10. Failure: The target has the Paralyzed condition
//! until the end of its next turn."
//!
//! On a hit with the named weapon, a target that is not exempt makes the saving
//! throw against the DC the stat block states; on a failure the effect is applied
//! with its lifetime. A condition immunity holds as for every other effect.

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
            hooks::ActionResultHook,
        },
        id::{EffectId, EntityIdentifier, ItemId, SpeciesId},
        modifier::{ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        species::CreatureType,
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    systems::{self, effects::EffectApplicationResult},
};

/// What a hit with one weapon does besides its damage: a saving throw against a
/// fixed DC, and an effect on a failure.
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
    /// The saving throw the target makes
    pub saving_throw: SavingThrowKind,
    /// The DC the stat block states
    pub dc: i32,
    /// The effect a failed save applies, e.g. `effect.condition.paralyzed`
    pub effect: EffectId,
    /// How long that effect lasts, e.g. until the end of the target's next turn
    pub lifetime: EffectLifetimeTemplate,
}

impl AttackRiderDefinition {
    pub fn on_action_result(&self, effect_id: &EffectId) -> ActionResultHook {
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

        let mut dc = ModifierMap::default();
        dc.add_modifier(source.clone(), self.dc);
        let dc = D20CheckDC::SavingThrow {
            saving_throw: self.saving_throw,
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

        let resolution = ActionConditionResolution::Conditional { dc, result: save };
        let applied = systems::effects::add_effect_template(
            engine_state,
            actor,
            target,
            source.clone(),
            &EffectInstanceTemplate {
                effect_id: self.effect.clone(),
                lifetime: self.lifetime,
                end_condition: None,
            },
            Some(context),
            resolution.clone(),
        );
        if let EffectApplicationResult::Added(_) = applied {
            engine_state.process_event(Event::action_result_event(
                EntityIdentifier::from_world(&engine_state.world, target),
                ActionResultComponent::Effect(EffectResult {
                    resolution,
                    effects: systems::effects::effect_id_and_children(&self.effect),
                    result: EffectResultKind::Applied,
                }),
            ));
        }
    }

    /// Whether the target is not a creature the rider can reach, or is one it
    /// names as exempt.
    fn is_exempt(&self, engine_state: &EngineState, target: Entity) -> bool {
        let world = &engine_state.world;
        let Ok(creature_type) = world.get::<&CreatureType>(target) else {
            // Not a creature
            return true;
        };
        if self.unless_creature_types.contains(&creature_type) {
            return true;
        }
        world
            .get::<&SpeciesId>(target)
            .is_ok_and(|species| self.unless_species.contains(&species))
    }
}
