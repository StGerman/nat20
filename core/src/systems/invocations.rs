//! The Warlock's Eldritch Invocations that change a cantrip (SRD 5.2.1): Agonizing Blast,
//! Eldritch Spear and Repelling Blast. Each is chosen for one cantrip, and taken again for
//! another, so each is a feat for each eligible cantrip on the Warlock list that lays the
//! effect `effect.warlock.invocation.<invocation>.<cantrip>`; the rules here read it.
//!
//! - Agonizing Blast: "You can add your Charisma modifier to that spell's damage rolls",
//!   one more damage of the spell's first type in each of its damage rolls.
//! - Eldritch Spear: "When you cast that spell, its range increases by a number of feet equal
//!   to 30 times your Warlock level."
//! - Repelling Blast: "When you hit a Large or smaller creature with that cantrip, you can
//!   push the creature up to 10 feet straight away from you": the full 10 feet, on every
//!   hit, as the Push mastery's.

use hecs::{Entity, World};

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::{
            action::{ActionContext, ActionResult},
            targeting::TargetingContext,
        },
        damage::{DamageComponent, DamageModifiable, DamageRoll},
        id::{ClassId, EffectId, SpellId},
        level::CharacterLevels,
        modifier::{ModifierMap, ModifierSource},
    },
    engine::{action_prompt::ActionData, engine_state::EngineState},
    systems,
};

const AGONIZING_BLAST: &str = "agonizing_blast";
const ELDRITCH_SPEAR: &str = "eldritch_spear";
const REPELLING_BLAST: &str = "repelling_blast";

/// The effect of `invocation` chosen for `cantrip`
pub fn effect(invocation: &str, cantrip: &SpellId) -> EffectId {
    let name = cantrip.id().strip_prefix("spell.").unwrap_or(cantrip.id());
    EffectId::new(
        "nat20_core",
        format!("effect.warlock.invocation.{invocation}.{name}"),
    )
}

fn has(world: &World, entity: Entity, invocation: &str, cantrip: &SpellId) -> bool {
    let id = effect(invocation, cantrip);
    world
        .get::<&crate::components::effects::effect_manager::EffectManager>(entity)
        .is_ok_and(|effects| effects.iter().any(|(_, instance)| instance.effect_id == id))
}

/// The cantrip an action casts, if it casts one
fn cantrip(context: &ActionContext) -> Option<&SpellId> {
    context
        .spell
        .as_ref()
        .filter(|spell| spell.level == 0)
        .map(|spell| &spell.id)
}

/// Agonizing Blast, before the damage is rolled
pub fn pre_damage_roll(engine_state: &EngineState, roll: &mut DamageRoll, action: &ActionData) {
    let actor = action.actor.id();
    let Some(spell) = cantrip(&action.context) else {
        return;
    };
    if !has(&engine_state.world, actor, AGONIZING_BLAST, spell) {
        return;
    }
    let Some(damage_type) = roll.components.first().map(|c| c.damage_type) else {
        return;
    };
    let charisma = systems::helpers::get_component::<AbilityScoreMap>(&engine_state.world, actor)
        .ability_modifier(&Ability::Charisma)
        .total();
    if charisma == 0 {
        return;
    }
    roll.add_damage_component(DamageComponent::new(
        ModifierMap::from(
            ModifierSource::Effect(effect(AGONIZING_BLAST, spell)),
            charisma,
        ),
        damage_type,
    ));
}

/// Eldritch Spear, when the spell's targets are chosen
pub fn targeting(
    world: &World,
    entity: Entity,
    context: &ActionContext,
    targeting: &mut TargetingContext,
) {
    let Some(spell) = cantrip(context) else {
        return;
    };
    if !has(world, entity, ELDRITCH_SPEAR, spell) {
        return;
    }
    let level = world
        .get::<&CharacterLevels>(entity)
        .ok()
        .and_then(|levels| {
            levels
                .class_level(&ClassId::new("nat20_core", "class.warlock"))
                .map(|level| level.level())
        });
    if let Some(level) = level {
        targeting.range = targeting.range.plus_feet(30.0 * level as f32);
    }
}

/// Repelling Blast, once the spell's attack has hit
pub fn on_action_result(
    engine_state: &mut EngineState,
    action: &ActionData,
    result: &ActionResult,
) {
    let resolution = result.resolution();
    if !resolution.is_attack_roll() || !resolution.is_success() {
        return;
    }
    let Some(spell) = cantrip(&action.context) else {
        return;
    };
    if !has(
        &engine_state.world,
        action.actor.id(),
        REPELLING_BLAST,
        spell,
    ) {
        return;
    }
    systems::mastery::push(engine_state, result.target.id(), action);
}
