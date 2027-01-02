//! Seeing by the light (SRD 5.2.1, "Vision and Light", "Blinded" and "Unseen Attackers
//! and Targets"). A creature's light is the engine's ambient light raised by any light a
//! creature carries near it; Darkvision sees one step brighter within its range. A creature
//! trying to see something in Darkness is Blinded: its attack rolls against what it
//! can't see have Disadvantage, and attacks against it by what it can't see have
//! Advantage, so when neither side sees the other the two cancel. A creature with
//! the Invisible condition is seen only by one that sees the invisible (See
//! Invisibility), and its attacks and those against it count as unseen the same
//! way, under Invisible's own sources.

use hecs::{Entity, World};
use uom::si::length::foot;

use crate::{
    components::{
        d20::{AdvantageType, D20Check, D20CheckKind},
        effects::effect_manager::EffectManager,
        id::EffectId,
        modifier::ModifierSource,
        skill::Skill,
        vision::{Darkvision, LightLevel, LightSources},
    },
    engine::engine_state::EngineState,
    systems,
};

/// The Blinded condition: its own Disadvantage and, under a source of its own, the
/// Advantage of attacks against it (as Restrained and Prone keep theirs apart)
pub const BLINDED: &str = "nat20_core::effect.condition.blinded";
pub const BLINDED_TARGET: &str = "nat20_core::effect.condition.blinded.target";
/// The Disadvantage of a Wisdom (Perception) check made where the creature sees only
/// Dim Light or Darkness
pub const OBSCURED: &str = "nat20_core::effect.vision.obscured";
/// The Invisible condition: the Advantage of its creature's attacks on what can't
/// see it, and, under a source of its own, the Disadvantage of attacks against it
pub const INVISIBLE: &str = "nat20_core::effect.condition.invisible";
pub const INVISIBLE_TARGET: &str = "nat20_core::effect.condition.invisible.target";

fn source(id: &str) -> ModifierSource {
    ModifierSource::Effect(EffectId::from(id))
}

/// The light on `target`: the ambient light, or the brightest light a creature casts on
/// it, measured between the two creatures' spaces (as Darkvision's range is), one
/// step brighter within a source that raises it (the A5E Luminescent Gum)
pub fn light_on(engine_state: &EngineState, target: Entity) -> LightLevel {
    let mut light = engine_state.ambient_light;
    let mut raised = false;
    for (carrier, sources) in engine_state.world.query::<(Entity, &LightSources)>().iter() {
        if sources.is_empty() {
            continue;
        }
        let feet = if carrier == target {
            0.0
        } else {
            let Some(distance) =
                systems::geometry::distance_between_entities(&engine_state.world, carrier, target)
            else {
                continue;
            };
            distance.get::<foot>()
        };
        if let Some(cast) = sources.light_at(feet) {
            light = light.max(cast);
        }
        raised |= sources.raises_at(feet);
    }
    if let Some(cast) = systems::things::light_on(&engine_state.world, target) {
        light = light.max(cast);
    }
    if raised {
        light.one_step_brighter()
    } else {
        light
    }
}

/// The creature's Darkvision range in feet, 0 with none
pub fn darkvision_feet(engine_state: &EngineState, entity: Entity) -> u32 {
    engine_state
        .world
        .get::<&Darkvision>(entity)
        .map_or(0, |darkvision| darkvision.range_feet())
}

/// How far the creature sees normally in Dim Light and Darkness (Devil's Sight), 0 with no
/// such sight
pub fn sees_in_darkness_feet(engine_state: &EngineState, entity: Entity) -> u32 {
    engine_state
        .world
        .get::<&EffectManager>(entity)
        .map_or(0, |manager| {
            manager
                .values()
                .map(|instance| instance.effect().sees_in_darkness_feet)
                .max()
                .unwrap_or(0)
        })
}

/// Whether `target` is within `feet` of `viewer` (the viewer itself always is)
fn within(engine_state: &EngineState, viewer: Entity, target: Entity, feet: u32) -> bool {
    viewer == target
        || systems::geometry::distance_between_entities(&engine_state.world, viewer, target)
            .is_some_and(|distance| distance.get::<foot>() <= feet as f32)
}

/// The light at `target` as `viewer` sees it, Darkvision and Devil's Sight included
pub fn light_seen(engine_state: &EngineState, viewer: Entity, target: Entity) -> LightLevel {
    let light = light_on(engine_state, target);
    // "You can see normally in Dim Light and Darkness ... within 120 feet of yourself"
    let devils_sight = sees_in_darkness_feet(engine_state, viewer);
    if light < LightLevel::Bright
        && devils_sight > 0
        && within(engine_state, viewer, target, devils_sight)
    {
        return LightLevel::Bright;
    }
    let darkvision = darkvision_feet(engine_state, viewer);
    if light < LightLevel::Bright
        && darkvision > 0
        && within(engine_state, viewer, target, darkvision)
    {
        return light.one_step_brighter();
    }
    light
}

/// Whether `viewer` can see `target`: not Blinded, the target is not in Darkness as
/// the viewer sees it, and it is not Invisible to the viewer
pub fn can_see(engine_state: &EngineState, viewer: Entity, target: Entity) -> bool {
    sees_by_light(engine_state, viewer, target)
        && !invisible_to(engine_state, viewer, target)
        && sees_across_planes(engine_state, viewer, target)
}

/// Whether the two are on one plane, or `viewer` sees as far into the other as `target` is
fn sees_across_planes(engine_state: &EngineState, viewer: Entity, target: Entity) -> bool {
    let world = &engine_state.world;
    let feet = systems::ethereal::sees_across_feet(world, viewer);
    !systems::ethereal::apart(world, viewer, target)
        || feet > 0 && within(engine_state, viewer, target, feet)
}

/// Whether `viewer` can see `target` by the light alone: not Blinded, and the target
/// is not in Darkness as the viewer sees it
fn sees_by_light(engine_state: &EngineState, viewer: Entity, target: Entity) -> bool {
    !systems::effects::has_effect(engine_state, viewer, &EffectId::from(BLINDED))
        && light_seen(engine_state, viewer, target) > LightLevel::Darkness
}

/// Whether `target` has the Invisible condition and `viewer` can't see the
/// invisible. A creature always sees itself.
pub fn invisible_to(engine_state: &EngineState, viewer: Entity, target: Entity) -> bool {
    viewer != target
        && systems::effects::has_effect(engine_state, target, &EffectId::from(INVISIBLE))
        && !sees_invisible(engine_state, viewer)
        && !invisible_without_benefit(&engine_state.world, target)
        && !known_to(&engine_state.world, viewer, target)
}

/// Whether `viewer` always knows where `entity` is, by an effect it laid (Mind Spike: "if it
/// has the Invisible condition, it gains no benefit from that condition against you")
fn known_to(world: &World, viewer: Entity, entity: Entity) -> bool {
    world.get::<&EffectManager>(entity).is_ok_and(|manager| {
        manager.values().any(|instance| {
            instance.effect().known_to_applier && instance.applier(world) == Some(viewer)
        })
    })
}

/// Whether an effect on the creature keeps it from any benefit of the Invisible condition
/// (Starry Wisp, Faerie Fire)
pub fn invisible_without_benefit(world: &World, entity: Entity) -> bool {
    world.get::<&EffectManager>(entity).is_ok_and(|manager| {
        manager
            .values()
            .any(|instance| instance.effect().bars_invisible_benefit)
    })
}

/// Whether an effect on the creature lets it see the invisible (See Invisibility)
pub fn sees_invisible(engine_state: &EngineState, entity: Entity) -> bool {
    engine_state
        .world
        .get::<&EffectManager>(entity)
        .is_ok_and(|manager| {
            manager
                .values()
                .any(|instance| instance.effect().sees_invisible)
        })
}

/// Unseen Attackers and Targets: Disadvantage on an attack against a target the
/// attacker can't see, Advantage when the target can't see the attacker
pub fn apply_to_attack(
    engine_state: &EngineState,
    attacker: Entity,
    target: Entity,
    check: &mut D20Check,
) {
    // Invisible: "Attack rolls against you have Disadvantage, and your attack rolls
    // have Advantage", against a creature that can't see you
    if !sees_by_light(engine_state, attacker, target) {
        check
            .advantage_tracker_mut()
            .add(AdvantageType::Disadvantage, source(BLINDED));
    } else if invisible_to(engine_state, attacker, target) {
        check
            .advantage_tracker_mut()
            .add(AdvantageType::Disadvantage, source(INVISIBLE_TARGET));
    }
    if !sees_by_light(engine_state, target, attacker) {
        check
            .advantage_tracker_mut()
            .add(AdvantageType::Advantage, source(BLINDED_TARGET));
    } else if invisible_to(engine_state, target, attacker) {
        check
            .advantage_tracker_mut()
            .add(AdvantageType::Advantage, source(INVISIBLE));
    }
}

/// An attack on an object at `target`'s place (the web holding it): Disadvantage
/// when the attacker can't see the place. An object sees nothing, so no Advantage
/// for an attacker it can't see.
pub fn apply_to_attack_on_object(
    engine_state: &EngineState,
    attacker: Entity,
    target: Entity,
    check: &mut D20Check,
) {
    if !can_see(engine_state, attacker, target) {
        check
            .advantage_tracker_mut()
            .add(AdvantageType::Disadvantage, source(BLINDED));
    }
}

/// Lightly Obscured: Disadvantage on a Wisdom (Perception) check made where the creature
/// sees only Dim Light or Darkness, and while it is Blinded. A check names no target, so
/// the light is judged where the creature stands; what it looks at in the dark is the
/// narrator's call
pub fn apply_to_check(engine_state: &EngineState, entity: Entity, check: &mut D20Check) {
    if !matches!(check.kind(), D20CheckKind::Skill(Skill::Perception)) {
        return;
    }
    if systems::effects::has_effect(engine_state, entity, &EffectId::from(BLINDED)) {
        check
            .advantage_tracker_mut()
            .add(AdvantageType::Disadvantage, source(BLINDED));
    } else if light_seen(engine_state, entity, entity) < LightLevel::Bright {
        check
            .advantage_tracker_mut()
            .add(AdvantageType::Disadvantage, source(OBSCURED));
    }
}
