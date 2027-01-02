//! Grapples (SRD 5.2.1, Rules Glossary > Grappling and Conditions > Grappled): who
//! holds whom, the Disadvantage of a held creature's attacks, the escape DC, the
//! grappler's limit on how many it holds, and the ends a grapple comes to on its
//! own. A grapple is a Grappled effect instance whose applier is the grappler and
//! whose [`GrappleTemplate`] holds the rest.
//!
//! Left out: Movable (the grappler dragging the held) and the grappler's release
//! at will (no action required); no policy uses either.

use hecs::{Entity, World};
use uom::si::length::foot;

use crate::{
    components::{
        actions::action::{ActionContext, ActionPayloadComponent},
        d20::{AdvantageAware, AdvantageType, D20Check},
        effects::{
            effect::EffectInstanceId, effect_manager::EffectManager, grapple::GrappleTemplate,
        },
        health::life_state::LifeState,
        id::{ActionId, EffectId},
        modifier::ModifierSource,
    },
    engine::engine_state::EngineState,
    systems,
};

/// The Grappled condition's effect id
pub fn grappled() -> EffectId {
    EffectId::new("nat20_core", "effect.condition.grappled")
}

fn incapacitated() -> EffectId {
    EffectId::new("nat20_core", "effect.condition.incapacitated")
}

/// The creatures `grappler` holds through `source` (one claw pair, one action).
pub fn held_by(
    engine_state: &EngineState,
    grappler: Entity,
    source: &ModifierSource,
) -> Vec<Entity> {
    let world = &engine_state.world;
    let mut held = Vec::new();
    for (entity, manager) in world.query::<(Entity, &EffectManager)>().iter() {
        let holds = manager.values().any(|instance| {
            instance.grapple.is_some()
                && instance.source == *source
                && instance.applier(world) == Some(grappler)
        });
        if holds {
            held.push(entity);
        }
    }
    held
}

/// Who holds `entity`: the applier of each Grappled condition on it.
pub fn grapplers(engine_state: &EngineState, entity: Entity) -> Vec<Entity> {
    let world = &engine_state.world;
    let grappled = grappled();
    systems::effects::effects(world, entity)
        .values()
        .filter(|instance| instance.effect_id == grappled)
        .filter_map(|instance| instance.applier(world))
        .collect()
}

/// Grappled: "You have Disadvantage on attack rolls against any target other than
/// the grappler." Held by two, the attacker has it against either of them, since
/// the other's grapple still holds it. `target` is None for an attack on an
/// object (the web holding a creature), which is never the grappler.
pub fn apply_to_attack(
    engine_state: &EngineState,
    attacker: Entity,
    target: Option<Entity>,
    check: &mut D20Check,
) {
    if !systems::effects::has_effect(engine_state, attacker, &grappled()) {
        return;
    }
    let grapplers = grapplers(engine_state, attacker);
    if let Some(target) = target
        && !grapplers.is_empty()
        && grapplers.iter().all(|grappler| *grappler == target)
    {
        return;
    }
    check.add_advantage(
        AdvantageType::Disadvantage,
        ModifierSource::Effect(grappled()),
    );
}

/// The highest escape DC of the grapples on `entity`. None when no grapple on
/// it states one. The Escape action breaks one grappler's hold at a time
/// ([`escape_dc_from`]); this is what the hardest of them asks.
pub fn escape_dc(engine_state: &EngineState, entity: Entity) -> Option<u8> {
    systems::effects::effects(&engine_state.world, entity)
        .values()
        .filter_map(|instance| instance.grapple.as_ref())
        .map(|grapple| grapple.escape_dc)
        .max()
}

/// Whether `grappler` holds `held` in a grapple: a grapple on `held` that
/// `grappler` laid.
pub fn holds(world: &World, grappler: Entity, held: Entity) -> bool {
    world.get::<&EffectManager>(held).is_ok_and(|manager| {
        manager
            .values()
            .any(|instance| instance.grapple.is_some() && instance.applier(world) == Some(grappler))
    })
}

/// The grapples `grappler` laid on `entity`
fn grapples_from(
    engine_state: &EngineState,
    entity: Entity,
    grappler: Entity,
) -> Vec<GrappleTemplate> {
    let world = &engine_state.world;
    systems::effects::effects(world, entity)
        .values()
        .filter(|instance| instance.applier(world) == Some(grappler))
        .filter_map(|instance| instance.grapple.clone())
        .collect()
}

/// The escape DC the Escape action's check is made against when `entity`
/// breaks `grappler`'s hold: "against the grapple's escape DC" (SRD 5.2.1, Rules
/// Glossary > Grappling). Held by two, each grapple keeps its own DC, and the
/// Escape action targets one grappler. Should one grappler lay two grapples on
/// it, one success breaks both, so the higher DC counts. None when `grappler`
/// holds no grapple on `entity`.
pub fn escape_dc_from(engine_state: &EngineState, entity: Entity, grappler: Entity) -> Option<u8> {
    grapples_from(engine_state, entity, grappler)
        .iter()
        .map(|grapple| grapple.escape_dc)
        .max()
}

/// "Ability checks made to escape this grapple have Disadvantage" (the Mimic):
/// the Escape action's check on `grappler`'s hold has Disadvantage when that
/// grapple says so. Another grappler's grapple on `entity` has no say in it.
pub fn apply_to_escape_check(
    engine_state: &EngineState,
    entity: Entity,
    grappler: Entity,
    check: &mut D20Check,
) {
    let at_disadvantage = grapples_from(engine_state, entity, grappler)
        .iter()
        .any(|grapple| grapple.escape_disadvantage);
    if at_disadvantage {
        check.add_advantage(
            AdvantageType::Disadvantage,
            ModifierSource::Effect(grappled()),
        );
    }
}

/// Why `actor` can't target `target` with this action: a grapple source that
/// already holds as many creatures as its block says can target only a creature
/// it holds ("it can grapple only one creature at a time with that part, and the
/// grappler can't use that part to target another creature unless it ends the
/// grapple").
pub fn refused_target(
    engine_state: &EngineState,
    actor: Entity,
    action_id: &ActionId,
    context: &ActionContext,
    target: Entity,
) -> Option<String> {
    for (source, holds) in grapple_sources(engine_state, actor, action_id, context) {
        let held = held_by(engine_state, actor, &source);
        if held.len() >= usize::from(holds) && !held.contains(&target) {
            return Some(format!(
                "{source} already holds {} creature(s), its most",
                held.len()
            ));
        }
    }
    None
}

/// The grapple sources this action uses, with how many each holds: an attack
/// rider bound to the weapon in the context's slot, and the action's own effects.
fn grapple_sources(
    engine_state: &EngineState,
    actor: Entity,
    action_id: &ActionId,
    context: &ActionContext,
) -> Vec<(ModifierSource, u8)> {
    let world = &engine_state.world;
    let mut sources = Vec::new();

    let weapon = context.equipped_slot().copied().and_then(|slot| {
        systems::loadout::loadout(world, actor)
            .item_in_slot(&slot)
            .cloned()
    });
    if let Some(weapon) = weapon {
        for instance in systems::effects::effects(world, actor).values() {
            if let Some(rider) = &instance.effect().attack_rider
                && rider.weapon.as_ref() == Some(&weapon)
                && let Some(grapple) = &rider.grapple
            {
                sources.push((
                    ModifierSource::Effect(instance.effect_id.clone()),
                    grapple.holds,
                ));
            }
        }
    }

    if let Some(action) = systems::actions::get_action(action_id) {
        for phase in action.kind.phases(None) {
            for component in phase.payload.components() {
                if let ActionPayloadComponent::Effect(template) = component
                    && let Some(grapple) = &template.grapple
                {
                    sources.push((ModifierSource::Action(action_id.clone()), grapple.holds));
                }
            }
        }
    }

    sources
}

/// Ends every grapple whose grappler is gone, dead, at 0 Hit Points or
/// Incapacitated, or farther from the held creature than the grapple's range,
/// and every Adhesive grapple whose grappler left the form that laid it.
/// What the block tied to the grapple ends with it.
pub fn end_broken_grapples(engine_state: &mut EngineState) {
    let broken: Vec<(Entity, EffectInstanceId)> = {
        let world = &engine_state.world;
        let mut broken = Vec::new();
        for (entity, manager) in world.query::<(Entity, &EffectManager)>().iter() {
            for (id, instance) in manager.iter() {
                let Some(grapple) = &instance.grapple else {
                    continue;
                };
                if is_broken(engine_state, instance.applier(world), entity, grapple)
                    || outlived_its_form(engine_state, instance.applier(world), &instance.source)
                {
                    broken.push((entity, *id));
                }
            }
        }
        broken
    };

    for (entity, id) in broken {
        systems::effects::remove_effect(engine_state, entity, &id);
    }
}

/// Whether a grapple laid by a form's Adhesive outlived that form: "Adhesive
/// (Object Form Only)", so once the Mimic returns to its true form what stuck to
/// the object lets go. A grapple from another source (the Pseudopod) holds on.
fn outlived_its_form(
    engine_state: &EngineState,
    grappler: Option<Entity>,
    source: &ModifierSource,
) -> bool {
    let ModifierSource::Effect(form) = source else {
        return false;
    };
    let Some(grappler) = grappler else {
        return false;
    };
    let adhesive = crate::registry::registry::EffectsRegistry::get(form)
        .is_some_and(|effect| effect.adhesive.is_some());
    adhesive && !systems::effects::has_effect(engine_state, grappler, form)
}

fn is_broken(
    engine_state: &EngineState,
    grappler: Option<Entity>,
    held: Entity,
    grapple: &GrappleTemplate,
) -> bool {
    let world = &engine_state.world;
    let Some(grappler) = grappler else {
        return true;
    };
    let conscious = world
        .get::<&LifeState>(grappler)
        .is_ok_and(|state| *state == LifeState::Normal);
    if !conscious
        || systems::ethereal::apart(world, grappler, held)
        || systems::effects::has_effect(engine_state, grappler, &incapacitated())
    {
        return true;
    }
    // Shapes touching at 5 feet stand a hair apart in meters
    systems::geometry::distance_between_entities(world, grappler, held)
        .is_some_and(|distance| distance.get::<foot>() > f32::from(grapple.range_feet) + 0.5)
}
