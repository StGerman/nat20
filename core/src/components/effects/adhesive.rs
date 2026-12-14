//! A creature that sticks to what touches it (the Mimic's Adhesive, Object Form
//! Only: "The mimic adheres to anything that touches it. A Huge or smaller
//! creature adhered to the mimic has the Grappled condition (escape DC 13).
//! Ability checks made to escape this grapple have Disadvantage.").
//!
//! The touch modelled is a hit: a creature no larger than the stated size that
//! hits the effect's creature with a melee attack (a melee weapon or an Unarmed
//! Strike) has the Grappled condition, the effect's creature its grappler, with
//! the stated grapple. A creature it already holds is left as it is. Other
//! touches (a miss, stepping onto it, a hand laid on the object out of combat)
//! and objects adhering are not modelled.

use hecs::Entity;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::action::{
            ActionAttackKind, ActionConditionResolution, ActionResult, ActionResultComponent,
            EffectResult, EffectResultKind,
        },
        effects::{
            effect::{EffectInstanceTemplate, EffectLifetimeTemplate},
            grapple::GrappleTemplate,
        },
        id::{EffectId, EntityIdentifier},
        modifier::ModifierSource,
        species::CreatureSize,
    },
    engine::{action_prompt::ActionData, engine_state::EngineState, event::Event},
    systems::{self, effects::EffectApplicationResult},
};

/// What sticks to the creature and how it is held.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AdhesiveDefinition {
    /// The largest creature that sticks ("A Huge or smaller creature")
    pub max_size: CreatureSize,
    /// The grapple it is held by: its escape DC and whether escape checks have
    /// Disadvantage
    pub grapple: GrappleTemplate,
}

/// After `action`'s result on its target: when the target has an adhesive
/// effect and the action is a melee attack that hit it, the attacker sticks.
pub fn on_hit(engine_state: &mut EngineState, action: &ActionData, result: &ActionResult) {
    let resolution = result.resolution();
    if !resolution.is_attack_roll() || !resolution.is_success() {
        return;
    }
    let melee = action.context.attack.as_ref().is_some_and(|attack| {
        matches!(
            attack.kind,
            ActionAttackKind::MeleeWeapon | ActionAttackKind::Unarmed
        )
    });
    if !melee {
        return;
    }
    let target = result.target.id();
    let attacker = action.actor.id();
    if target == attacker {
        return;
    }
    let adhesives: Vec<(EffectId, AdhesiveDefinition)> =
        systems::effects::effects(&engine_state.world, target)
            .values()
            .filter_map(|instance| {
                let adhesive = instance.effect().adhesive.clone()?;
                Some((instance.effect_id.clone(), adhesive))
            })
            .collect();
    for (effect_id, adhesive) in adhesives {
        stick(engine_state, target, attacker, &effect_id, &adhesive);
    }
}

fn stick(
    engine_state: &mut EngineState,
    holder: Entity,
    creature: Entity,
    effect_id: &EffectId,
    adhesive: &AdhesiveDefinition,
) {
    let too_big =
        systems::helpers::get_component_clone::<CreatureSize>(&engine_state.world, creature)
            > adhesive.max_size;
    if too_big || systems::grapple::grapplers(engine_state, creature).contains(&holder) {
        return;
    }
    let grappled = systems::grapple::grappled();
    let applied = systems::effects::add_effect_template(
        engine_state,
        holder,
        creature,
        ModifierSource::Effect(effect_id.clone()),
        &EffectInstanceTemplate {
            effect_id: grappled.clone(),
            lifetime: EffectLifetimeTemplate::Permanent,
            end_condition: None,
            grapple: Some(adhesive.grapple.clone()),
        },
        None,
        ActionConditionResolution::Unconditional,
    );
    if let EffectApplicationResult::Added(_) = applied {
        engine_state.process_event(Event::action_result_event(
            EntityIdentifier::from_world(&engine_state.world, creature),
            ActionResultComponent::Effect(EffectResult {
                resolution: ActionConditionResolution::Unconditional,
                effects: systems::effects::effect_id_and_children(&grappled),
                result: EffectResultKind::Applied,
            }),
        ));
    }
}
