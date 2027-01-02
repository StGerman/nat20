//! A creature that hurts whoever hits it in melee (the Black Pudding's Corrosive Form: "A creature
//! that hits the pudding with a melee attack roll takes 4 (1d8) Acid damage").
//!
//! Every melee attack roll counts, with a weapon, an Unarmed Strike or a spell, and at any reach.
//! Each hit rolls its own dice, whether or not it dealt damage.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::action::ActionResult,
        damage::{DamageRoll, DamageType},
        dice::DiceSet,
        id::EffectId,
        modifier::{ModifierKind, ModifierMap, ModifierSource},
    },
    engine::{action_prompt::ActionData, engine_state::EngineState},
    systems,
};

/// The damage a creature takes for hitting the effect's creature in melee
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContactDamage {
    /// The dice, e.g. `1d8`
    pub dice: DiceSet,
    /// Their damage type
    pub damage_type: DamageType,
}

/// After `action`'s result on its target: a melee hit on a creature with contact damage hurts
/// whoever made it
pub fn on_hit(engine_state: &mut EngineState, action: &ActionData, result: &ActionResult) {
    let resolution = result.resolution();
    let (attacker, target) = (action.actor.id(), result.target.id());
    let in_melee = || {
        systems::knock_out::is_melee_attack(
            &engine_state.world,
            attacker,
            &action.action_id,
            action.variant.as_ref(),
            &action.context,
        )
    };
    if attacker == target || !resolution.is_attack_roll() || !resolution.is_success() || !in_melee()
    {
        return;
    }
    let contacts: Vec<(EffectId, ContactDamage)> =
        systems::effects::effects(&engine_state.world, target)
            .values()
            .filter_map(|instance| {
                let contact = instance.effect().contact_damage?;
                Some((instance.effect_id.clone(), contact))
            })
            .collect();
    for (effect_id, contact) in contacts {
        let source = ModifierSource::Effect(effect_id);
        let dice = ModifierMap::from(source, ModifierKind::Dice(contact.dice));
        let mut roll = DamageRoll::new(dice, contact.damage_type).roll(false);
        let (taken, life_state) =
            systems::health::damage(engine_state, attacker, &mut roll, None, None);
        systems::health::announce_damage(engine_state, attacker, roll, taken, life_state);
    }
}
