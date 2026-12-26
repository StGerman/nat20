//! Alter Self (SRD 5.2.1): "You alter your physical form. Choose one of the following options.
//! Its effects last for the duration, during which you can take a Magic action to replace the
//! option you chose with a different one."
//!
//! Each option is an effect of its own. Its Magic action is `spell.alter_self_change`, whose
//! effect takes the place of the one before it: the time left, the spell it came from and the
//! caster's Concentration are the first one's ([`on_added`]).
//!
//! - Natural Weapons: "When you use your Unarmed Strike to deal damage with that new growth, it
//!   deals 1d6 damage of the type in parentheses instead of dealing the normal damage for your
//!   Unarmed Strike, and you use your spellcasting ability modifier for the attack and damage
//!   rolls rather than using Strength."
//!
//! A hook or a claw a creature wears ([`CLAWS`]) deals its 1d6 the same way, with Strength.

use hecs::{Entity, World};

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::action::{ActionAttackKind, ActionContext},
        d20::D20Check,
        damage::{DamageRoll, DamageType},
        dice::{DiceSet, DieSize},
        effects::effect::{EffectInstance, EffectInstanceId},
        id::{EffectId, SpellId},
        modifier::{Modifiable, ModifierMap, ModifierSource},
        spells::spellbook::Spellbook,
    },
    engine::engine_state::EngineState,
    systems,
};

const FORM: &str = "effect.spell.alter_self.";

fn is_form(effect: &EffectId) -> bool {
    effect.id().starts_with(FORM)
}

/// The worn items whose Unarmed Strike deals "1d6 piercing damage" (A5E System Reference
/// Document, see NOTICE.md), with the creature's own Strength
const CLAWS: [&str; 2] = [
    "effect.item.barbed_devils_bracelet",
    "effect.item.hook_hand",
];

/// The damage type of a form's natural weapons, if it has any
fn growth(effect: &EffectId) -> Option<DamageType> {
    match effect.id().strip_prefix(FORM)? {
        "claws" => Some(DamageType::Slashing),
        "fangs" | "horns" => Some(DamageType::Piercing),
        "hooves" => Some(DamageType::Bludgeoning),
        _ => None,
    }
}

/// The form `added` that the Magic action has just given takes over from the one before it
pub fn on_added(
    engine_state: &mut EngineState,
    target: Entity,
    effect: &EffectId,
    added: &EffectInstanceId,
) {
    if !is_form(effect) {
        return;
    }
    let change = SpellId::new("nat20_core", "spell.alter_self_change");
    let forms: Vec<EffectInstance> = systems::effects::effects(&engine_state.world, target)
        .values()
        .filter(|instance| is_form(&instance.effect_id))
        .cloned()
        .collect();
    let changed = forms.iter().any(|form| {
        form.instance_id == *added && form.spell.as_ref().is_some_and(|spell| spell.id == change)
    });
    if !changed {
        return;
    }
    for before in forms.iter().filter(|form| form.instance_id != *added) {
        if let Some(form) =
            systems::effects::effects_mut(&mut engine_state.world, target).get_mut(added)
        {
            form.lifetime = before.lifetime;
            form.spell = before.spell.clone();
        }
        if let Ok(spellbook) = engine_state.world.query_one_mut::<&mut Spellbook>(target) {
            spellbook
                .concentration_tracker_mut()
                .replace_effect_instance(target, &before.instance_id, effect.clone(), *added);
        }
        systems::effects::remove_effect(engine_state, target, &before.instance_id);
    }
}

/// The damage type of Alter Self's natural weapons and the modifier they strike with, for an
/// Unarmed Strike
fn natural_weapons(
    world: &World,
    entity: Entity,
    context: &ActionContext,
) -> Option<(DamageType, Ability, i32)> {
    if !context.is_unarmed_attack() {
        return None;
    }
    let effects = systems::effects::effects(world, entity);
    let (damage_type, spell) = effects.values().find_map(|instance| {
        Some((
            growth(&instance.effect_id)?,
            instance.spell.as_ref()?.clone(),
        ))
    })?;
    let ability = systems::helpers::get_component::<Spellbook>(world, entity).casting_ability(
        world,
        entity,
        &spell.source,
    )?;
    let modifier = systems::helpers::get_component::<AbilityScoreMap>(world, entity)
        .ability_modifier(&ability)
        .total();
    Some((damage_type, ability, modifier))
}

/// Whether an Unarmed Strike is made with a hook or a claw the creature wears
fn has_claw(world: &World, entity: Entity, context: &ActionContext) -> bool {
    context.is_unarmed_attack()
        && systems::effects::effects(world, entity)
            .values()
            .any(|instance| CLAWS.contains(&instance.effect_id.id()))
}

/// Strength gives way to the spellcasting ability in a roll
fn cast_with(modifiers: &mut ModifierMap, ability: Ability, modifier: i32) {
    modifiers.remove_modifier(&ModifierSource::Ability(Ability::Strength));
    modifiers.add_modifier(ModifierSource::Ability(ability), modifier);
}

/// The spellcasting ability on an Unarmed Strike's attack roll
pub fn attack_roll(world: &World, entity: Entity, context: &ActionContext, roll: &mut D20Check) {
    if let Some((_, ability, modifier)) = natural_weapons(world, entity, context) {
        cast_with(roll.modifiers_mut(), ability, modifier);
    }
}

/// The die, the damage type and the spellcasting ability of an Unarmed Strike's damage roll
pub fn damage_roll(world: &World, entity: Entity, context: &ActionContext, roll: &mut DamageRoll) {
    let grown = natural_weapons(world, entity, context);
    let damage_type = match grown {
        Some((damage_type, ..)) => damage_type,
        None if has_claw(world, entity, context) => DamageType::Piercing,
        None => return,
    };
    if let Some(component) = roll.components.first_mut() {
        component.damage_type = damage_type;
        let modifiers = component.modifiers_mut();
        modifiers.remove_modifier(&ModifierSource::Base);
        modifiers.add_modifier(ModifierSource::Base, DiceSet::new(1, DieSize::D6));
        if let Some((_, ability, modifier)) = grown {
            cast_with(modifiers, ability, modifier);
        }
    }
}
