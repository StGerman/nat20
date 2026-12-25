//! What some spells of levels 1 and 2 do after they are cast, or ask of a save (SRD 5.2.1).
//!
//! - Heroism: "Until the spell ends, the creature ... gains Temporary Hit Points equal to your
//!   spellcasting ability modifier at the start of each of its turns" ([`on_turn_start`]).
//! - Hideous Laughter: "At the end of each of its turns and each time it takes damage, it makes
//!   another Wisdom saving throw. The target has Advantage on the save if the save is triggered
//!   by damage" ([`on_damage`]; the end of a turn is the effect's own end condition).
//! - Acid Arrow: "2d4 Acid damage at the end of its next turn" ([`on_turn_end`]).
//! - Calm Emotions: "This indifference ends if the target takes damage or witnesses its allies
//!   taking damage" ([`on_damage`]).
//! - Shatter: "A Construct has Disadvantage on the save" ([`hinders_save`]).

use hecs::{Entity, World};

use crate::{
    components::{
        ability::AbilityScoreMap,
        damage::DamageType,
        dice::{DiceSet, DieSize},
        effects::{
            effect::{EffectInstance, EffectInstanceId},
            effect_manager::EffectManager,
        },
        faction::Attitude,
        health::hit_points::{HitPoints, TemporaryHitPoints},
        id::{ActionId, EffectId},
        modifier::ModifierSource,
        species::CreatureType,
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

fn acid_arrow() -> EffectId {
    EffectId::new("nat20_core", "effect.spell.acid_arrow")
}

/// Acid Arrow's later damage: a d4 for each level of the slot
pub fn on_turn_end(engine_state: &mut EngineState, entity: Entity) {
    let acid_arrow = acid_arrow();
    let levels: Vec<u8> = systems::effects::effects(&engine_state.world, entity)
        .values()
        .filter(|instance| instance.effect_id == acid_arrow)
        .map(|instance| instance.spell.as_ref().map_or(2, |spell| spell.level))
        .collect();
    for level in levels {
        systems::health::take_rolled_damage(
            engine_state,
            entity,
            &DiceSet::new(u32::from(level), DieSize::D4),
            0,
            DamageType::Acid,
            &ModifierSource::Effect(acid_arrow.clone()),
        );
    }
}

/// What gives `target` Disadvantage on its save against `action`
pub fn hinders_save(world: &World, target: Entity, action: &ActionId) -> Option<ModifierSource> {
    (*action == ActionId::new("nat20_core", "action.shatter")
        && world
            .get::<&CreatureType>(target)
            .is_ok_and(|creature_type| *creature_type == CreatureType::Construct))
    .then(|| ModifierSource::Action(action.clone()))
}

/// The indifference of Calm Emotions ends on the creature hurt, and on each that sees an ally
/// of its own hurt
fn end_indifference(engine_state: &mut EngineState, hurt: Entity) {
    let indifferent = EffectId::new("nat20_core", "effect.spell.calm_emotions.indifferent");
    let world = &engine_state.world;
    let stirred: Vec<Entity> = world
        .query::<(Entity, &EffectManager)>()
        .iter()
        .filter(|(_, manager)| {
            manager
                .values()
                .any(|instance| instance.effect_id == indifferent)
        })
        .map(|(entity, _)| entity)
        .filter(|entity| {
            *entity == hurt
                || systems::factions::mutual_attitude(world, *entity, hurt) == Attitude::Friendly
                    && systems::vision::can_see(engine_state, *entity, hurt)
        })
        .collect();
    for entity in stirred {
        systems::effects::remove_effects_by_id(engine_state, entity, &indifferent);
    }
}

/// Hideous Laughter's save "each time it takes damage", and the end of an indifference
pub fn on_damage(engine_state: &mut EngineState, entity: Entity) {
    end_indifference(engine_state, entity);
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
