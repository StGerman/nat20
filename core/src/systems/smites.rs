//! The spells of levels 1 and 2 cast "immediately after hitting" that leave something on the target
//! (SRD 5.2.1). Each is a reaction to the hit's damage roll, as Divine Smite is, whose script
//! calls [`searing_smite`], [`ensnaring_strike`] or [`shining_smite`] here.
//!
//! - Searing Smite: "At the start of each of its turns until the spell ends, the target takes
//!   1d6 Fire damage and then makes a Constitution saving throw. On a failed save, the spell
//!   continues. On a successful save, the spell ends."
//! - Ensnaring Strike: "it makes a Strength saving throw. A Large or larger creature has
//!   Advantage on this save. On a failed save, the target has the Restrained condition until the
//!   spell ends. ... While Restrained, the target takes 1d6 Piercing damage at the start of each
//!   of its turns." A way out is `action.break_ensnaring_vines`, against the spell save DC the
//!   vines were laid with ([`vines_dc`]).
//!
//! Both deal 1d6 more for each slot level above 1.
//!
//! - Shining Smite: "Until the spell ends, the target sheds Bright Light in a 5-foot radius,
//!   attack rolls against it have Advantage, and it can't benefit from the Invisible condition":
//!   all of it the effect's own, laid here under the caster's concentration.

use hecs::Entity;

use crate::{
    components::{
        ability::Ability,
        actions::action::{ActionConditionResolution, ActionContext, SavingThrowProvider},
        d20::D20CheckDC,
        damage::DamageType,
        dice::{DiceSet, DieSize},
        effects::effect::{
            EffectEntiyReference, EffectInstance, EffectInstanceTemplate, EffectLifetimeTemplate,
        },
        id::EffectId,
        modifier::{ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        skill::Skill,
        species::CreatureSize,
        spells::{concentration::ConcentrationInstance, spellbook::Spellbook},
        time::{TimeDuration, TurnBoundary},
    },
    engine::{action_prompt::ActionData, engine_state::EngineState},
    systems::{self, effects::EffectApplicationResult},
};

fn searing() -> EffectId {
    EffectId::new("nat20_core", "effect.spell.searing_smite")
}

/// The vines Ensnaring Strike leaves on a creature
pub fn vines() -> EffectId {
    EffectId::new("nat20_core", "effect.spell.ensnaring_strike")
}

pub fn spell_save_dc(
    engine_state: &EngineState,
    caster: Entity,
    context: &ActionContext,
    ability: Ability,
) -> D20CheckDC {
    let world = &engine_state.world;
    systems::helpers::get_component::<Spellbook>(world, caster).saving_throw(
        world,
        caster,
        context,
        SavingThrowKind::Ability(ability),
    )
}

/// Lays the spell's effect on `target` for a minute
fn lay(
    engine_state: &mut EngineState,
    cast: &ActionData,
    target: Entity,
    effect_id: EffectId,
    resolution: ActionConditionResolution,
) -> EffectApplicationResult {
    systems::effects::add_effect_template(
        engine_state,
        cast.actor.id(),
        target,
        ModifierSource::Action(cast.action_id.clone()),
        &EffectInstanceTemplate {
            effect_id,
            lifetime: EffectLifetimeTemplate::TurnBoundary {
                entity: EffectEntiyReference::Applier,
                boundary: TurnBoundary::Start,
                duration: TimeDuration::from_seconds(60.0),
            },
            end_condition: None,
            grapple: None,
        },
        Some(&cast.context),
        resolution,
    )
}

/// [`lay`], under the caster's concentration
fn lay_concentrating(
    engine_state: &mut EngineState,
    cast: &ActionData,
    target: Entity,
    effect: EffectId,
    resolution: ActionConditionResolution,
) {
    let laid = lay(engine_state, cast, target, effect.clone(), resolution);
    if let EffectApplicationResult::Added(instance) = laid {
        systems::spells::add_concentration_instance(
            engine_state,
            cast.actor.id(),
            ConcentrationInstance::Effect {
                entity: target,
                effect,
                instance,
            },
            &cast.instance_id,
        );
    }
}

/// Searing Smite's fire on a creature the caster has hit; its script adds the hit's own dice
pub fn searing_smite(engine_state: &mut EngineState, cast: &ActionData, target: Entity) {
    let unconditional = ActionConditionResolution::Unconditional;
    lay(engine_state, cast, target, searing(), unconditional);
}

/// Ensnaring Strike's vines on a creature the caster has hit, unless it makes its save
pub fn ensnaring_strike(engine_state: &mut EngineState, cast: &ActionData, target: Entity) {
    let dc = spell_save_dc(
        engine_state,
        cast.actor.id(),
        &cast.context,
        Ability::Strength,
    );
    let large = engine_state
        .world
        .get::<&CreatureSize>(target)
        .is_ok_and(|size| *size >= CreatureSize::Large);
    let vines = vines();
    let check = systems::d20::check_on(
        engine_state,
        target,
        &dc,
        Some(&cast.action_id),
        systems::d20::CheckTerms {
            guards: std::slice::from_ref(&vines),
            advantage: large.then(|| ModifierSource::Effect(vines.clone())),
            ..Default::default()
        },
    );
    let cast = cast.clone();
    systems::d20::settle(engine_state, check, move |engine_state, result, dc| {
        if result.is_success(dc) {
            return;
        }
        let resolution = ActionConditionResolution::Conditional {
            result: result.clone(),
            dc: dc.clone(),
        };
        lay_concentrating(engine_state, &cast, target, vines.clone(), resolution);
    });
}

/// Shining Smite's light on a creature the caster has hit; its script adds the hit's own dice
pub fn shining_smite(engine_state: &mut EngineState, cast: &ActionData, target: Entity) {
    let light = EffectId::new("nat20_core", "effect.spell.shining_smite");
    let unconditional = ActionConditionResolution::Unconditional;
    lay_concentrating(engine_state, cast, target, light, unconditional);
}

/// The save that ends the fire, "Constitution", against its caster's spell save DC
fn save_against_fire(engine_state: &mut EngineState, entity: Entity, fire: &EffectInstance) {
    let Some(caster) = fire.applier(&engine_state.world) else {
        return;
    };
    let context = ActionContext {
        spell: fire.spell.clone(),
        ..ActionContext::empty()
    };
    let dc = spell_save_dc(engine_state, caster, &context, Ability::Constitution);
    let (id, lifetime) = (fire.instance_id, fire.lifetime);
    systems::effects::save_to_end(engine_state, entity, &id, &dc, lifetime, None);
}

/// The fire's and the vines' damage at the start of the creature's turn, and the fire's save
pub fn on_turn_start(engine_state: &mut EngineState, entity: Entity) {
    let (searing, vines) = (searing(), vines());
    let laid: Vec<EffectInstance> = systems::effects::effects(&engine_state.world, entity)
        .values()
        .filter(|instance| instance.effect_id == searing || instance.effect_id == vines)
        .cloned()
        .collect();
    for instance in laid {
        let burns = instance.effect_id == searing;
        let level = instance.spell.as_ref().map_or(1, |spell| spell.level);
        let damage_type = if burns {
            DamageType::Fire
        } else {
            DamageType::Piercing
        };
        systems::health::take_rolled_damage(
            engine_state,
            entity,
            &DiceSet::new(u32::from(level.max(1)), DieSize::D6),
            0,
            damage_type,
            &ModifierSource::Effect(instance.effect_id.clone()),
        );
        if burns && systems::health::is_alive(&engine_state.world, entity) {
            save_against_fire(engine_state, entity, &instance);
        }
    }
}

/// The check to break the vines that hold `entity`: "a Strength (Athletics) check against your
/// spell save DC". The action is offered only on a creature they hold; vines gone since give
/// way to anyone
pub fn vines_dc(engine_state: &EngineState, entity: Entity, skill: Skill) -> D20CheckDC {
    laid_dc(engine_state, entity, &vines(), skill)
}

/// A check with `skill` against the spell save DC that laid `effect_id` on `entity`; 0 when it
/// is there no more
pub(crate) fn laid_dc(
    engine_state: &EngineState,
    entity: Entity,
    effect_id: &EffectId,
    skill: Skill,
) -> D20CheckDC {
    let dc = systems::effects::effects(&engine_state.world, entity)
        .values()
        .filter(|instance| instance.effect_id == *effect_id)
        .find_map(|instance| match &instance.action_resolution {
            ActionConditionResolution::Conditional {
                dc: D20CheckDC::SavingThrow { dc, .. },
                ..
            } => Some(dc.total()),
            _ => None,
        })
        .unwrap_or(0);
    D20CheckDC::Skill {
        skill,
        dc: ModifierMap::from(ModifierSource::Effect(effect_id.clone()), dc).evaluate(),
    }
}
