//! The Fiend Patron's Dark One's Blessing (SRD 5.2.1, Warlock level 3): "When you reduce an
//! enemy to 0 Hit Points, you gain Temporary Hit Points equal to your Charisma modifier plus
//! your Warlock level (minimum of 1 Temporary Hit Point). You also gain this benefit if
//! someone else reduces an enemy within 10 feet of you to 0 Hit Points."
//!
//! Damage calls [`on_reduced_to_zero`] once a creature it drops to 0 Hit Points stays there
//! (Undead Fortitude and the pre-death hooks have had their turn). Every other creature with
//! the effect `effect.warlock.fiend.dark_ones_blessing` that is hostile to it gains the
//! Temporary Hit Points if it made the damage, or if it stands within 10 feet of the
//! creature. Temporary Hit Points don't add up, so a smaller grant leaves a larger one.

use hecs::{Entity, World};
use uom::si::length::foot;

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        effects::effect_manager::EffectManager,
        faction::Attitude,
        health::hit_points::{HitPoints, TemporaryHitPoints},
        id::{ClassId, EffectId, SubclassId},
        level::CharacterLevels,
        modifier::ModifierSource,
    },
    engine::engine_state::EngineState,
    systems,
};

/// The effect the Fiend Patron gives at Warlock level 3
pub fn dark_ones_blessing() -> EffectId {
    EffectId::new("nat20_core", "effect.warlock.fiend.dark_ones_blessing")
}

/// What the Temporary Hit Points come from. Not the effect itself: losing Temporary Hit
/// Points removes the effect that gave them, and the blessing stays
fn source() -> ModifierSource {
    ModifierSource::Subclass(SubclassId::new(
        "nat20_core",
        "subclass.warlock.fiend_patron",
    ))
}

/// How far from the creature someone else's kill still blesses the Warlock
const NEAR_FEET: f32 = 10.0;

/// "your Charisma modifier plus your Warlock level (minimum of 1 Temporary Hit Point)"
fn amount(world: &World, warlock: Entity) -> u32 {
    let charisma = systems::helpers::get_component::<AbilityScoreMap>(world, warlock)
        .ability_modifier(&Ability::Charisma)
        .total();
    let level = world
        .get::<&CharacterLevels>(warlock)
        .ok()
        .and_then(|levels| {
            levels
                .class_level(&ClassId::new("nat20_core", "class.warlock"))
                .map(|level| level.level())
        })
        .unwrap_or(0) as i32;
    (charisma + level).max(1) as u32
}

/// A creature damage has just dropped to 0 Hit Points, by `killer` if an action did it
pub fn on_reduced_to_zero(engine_state: &mut EngineState, target: Entity, killer: Option<Entity>) {
    let blessing = dark_ones_blessing();
    let world = &engine_state.world;
    let blessed: Vec<Entity> = world
        .query::<(Entity, &EffectManager)>()
        .iter()
        .filter(|(warlock, effects)| {
            *warlock != target
                && effects
                    .iter()
                    .any(|(_, instance)| instance.effect_id == blessing)
        })
        .map(|(warlock, _)| warlock)
        .filter(|warlock| systems::health::is_alive(world, *warlock))
        .filter(|warlock| {
            systems::factions::mutual_attitude(world, *warlock, target) == Attitude::Hostile
        })
        .filter(|warlock| {
            killer == Some(*warlock)
                || systems::geometry::distance_between_entities(world, *warlock, target)
                    .is_some_and(|distance| distance.get::<foot>() <= NEAR_FEET)
        })
        .collect();

    for warlock in blessed {
        let amount = amount(&engine_state.world, warlock);
        systems::helpers::get_component_mut::<HitPoints>(&mut engine_state.world, warlock)
            .set_temp(TemporaryHitPoints::new(amount, &source()));
    }
}
