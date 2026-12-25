//! What two enchantments of level 1 do after they are cast (SRD 5.2.1).
//!
//! - Heroism: "Until the spell ends, the creature ... gains Temporary Hit Points equal to your
//!   spellcasting ability modifier at the start of each of its turns" ([`on_turn_start`]).
//! - Hideous Laughter: "At the end of each of its turns and each time it takes damage, it makes
//!   another Wisdom saving throw. The target has Advantage on the save if the save is triggered
//!   by damage" ([`on_damage`]; the end of a turn is the effect's own end condition).

use hecs::Entity;

use crate::{
    components::{
        ability::AbilityScoreMap,
        effects::effect::{EffectInstance, EffectInstanceId},
        health::hit_points::{HitPoints, TemporaryHitPoints},
        id::EffectId,
        modifier::ModifierSource,
        spells::spellbook::Spellbook,
    },
    engine::engine_state::EngineState,
    systems,
};

fn heroism() -> EffectId {
    EffectId::new("nat20_core", "effect.spell.heroism")
}

fn hideous_laughter() -> EffectId {
    EffectId::new("nat20_core", "effect.spell.hideous_laughter")
}

/// The spellcasting ability modifier `instance` was cast with, 0 when its caster is gone
fn casting_modifier(engine_state: &EngineState, instance: &EffectInstance) -> i32 {
    let world = &engine_state.world;
    let (Some(caster), Some(spell)) = (instance.applier(world), &instance.spell) else {
        return 0;
    };
    systems::helpers::get_component::<Spellbook>(world, caster)
        .casting_ability(world, caster, &spell.source)
        .map_or(0, |ability| {
            systems::helpers::get_component::<AbilityScoreMap>(world, caster)
                .ability_modifier(&ability)
                .total()
        })
}

/// Heroism's Temporary Hit Points
pub fn on_turn_start(engine_state: &mut EngineState, entity: Entity) {
    let heroism = heroism();
    let amount = systems::effects::effects(&engine_state.world, entity)
        .values()
        .filter(|instance| instance.effect_id == heroism)
        .map(|instance| casting_modifier(engine_state, instance))
        .max()
        .unwrap_or(0);
    if amount <= 0 || !systems::health::is_alive(&engine_state.world, entity) {
        return;
    }
    // From the spell and not its effect: core ends an effect when the Temporary Hit Points
    // it gave are gone, and Heroism goes on
    let source = ModifierSource::Custom("Heroism".to_string());
    systems::helpers::get_component_mut::<HitPoints>(&mut engine_state.world, entity)
        .set_temp(TemporaryHitPoints::new(amount as u32, &source));
}

/// Hideous Laughter's save "each time it takes damage"
pub fn on_damage(engine_state: &mut EngineState, entity: Entity) {
    if !systems::health::is_alive(&engine_state.world, entity) {
        return;
    }
    let laughter = hideous_laughter();
    let laughing: Vec<(EffectInstanceId, _)> =
        systems::effects::effects(&engine_state.world, entity)
            .iter()
            .filter(|(_, instance)| instance.effect_id == laughter)
            .map(|(id, instance)| (*id, instance.lifetime))
            .collect();
    for (id, lifetime) in laughing {
        let advantage = Some(ModifierSource::Effect(laughter.clone()));
        systems::effects::repeat_save(engine_state, entity, &id, lifetime, advantage);
    }
}
