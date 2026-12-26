//! A form a creature shape-shifts into (the Doppelganger's Shape-Shift: "The
//! doppelganger shape-shifts into a Medium or Small Humanoid, or it returns to
//! its true form. Its game statistics, other than its size, are the same in
//! each form").
//!
//! The form is an effect that lasts until an action ends it. One with a `size`
//! sets the creature's size while it lasts: applying it keeps the true size
//! ([`TrueSize`]), removing it gives that size back.
//!
//! A Beast's form (SRD 5.2.1, Druid, Wild Shape: "Your game statistics are
//! replaced by the Beast's stat block, but you retain your creature type; Hit
//! Points; Hit Point Dice; Intelligence, Wisdom, and Charisma scores; class
//! features; languages; and feats. You also retain your skill and saving throw
//! proficiencies [...] in addition to gaining the proficiencies of the
//! creature") is an effect with a `form`. Applying it sets the creature's own
//! numbers aside ([`BeastForm`]) and gives it the block's Strength, Dexterity,
//! Constitution, Speed, size, gear (its attacks), traits and senses (its
//! effects) and its skill and saving throw proficiencies; what the creature wore
//! and carried merges into the form and does nothing until it is itself again.
//! Removing the effect gives all of it back. The block's Hit Points, Hit Point
//! Dice, Challenge Rating and XP are never read. The form ends when its
//! creature is Incapacitated or dies, and taking another form ends the one
//! before ([`settle`]).
//!
//! The creature's coins stay at hand in the form. What it is given or picks up
//! in the form is its own when it is itself again, and what merged is still its
//! gear for an attunement and for whoever saves it ([`BeastForm::set_aside`]).

use hecs::{Entity, World};
use strum::IntoEnumIterator;

use crate::{
    components::{
        ability::{Ability, AbilityScore, AbilityScoreMap},
        id::{EffectId, ItemId, MonsterId},
        items::{
            equipment::{
                armor::ArmorTrainingMap, slots::EquipmentSlot, weapon::WeaponProficiencyMap,
            },
            inventory::Inventory,
        },
        modifier::ModifierSource,
        proficiency::Proficiency,
        saving_throw::{SavingThrowKind, SavingThrowSet},
        skill::SkillSet,
        species::CreatureSize,
        speed::Speed,
    },
    engine::engine_state::EngineState,
    registry::registry::MonstersRegistry,
    systems,
};

const INCAPACITATED: &str = "nat20_core::effect.condition.incapacitated";

/// The physical abilities a Beast's form replaces; the mental ones stay
const FORM_ABILITIES: [Ability; 3] = [Ability::Strength, Ability::Dexterity, Ability::Constitution];

/// The size a creature had before a form changed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrueSize(pub CreatureSize);

/// Sets `entity`'s size to `size`, keeping its true size.
pub fn take_size(engine_state: &mut EngineState, entity: Entity, size: CreatureSize) {
    let Ok(current) = engine_state
        .world
        .get::<&CreatureSize>(entity)
        .map(|size| (*size).clone())
    else {
        return;
    };
    if engine_state.world.get::<&TrueSize>(entity).is_err() {
        let _ = engine_state.world.insert_one(entity, TrueSize(current));
    }
    systems::helpers::set_component::<CreatureSize>(&mut engine_state.world, entity, size);
}

/// Gives `entity` back its true size.
pub fn return_to_true_size(engine_state: &mut EngineState, entity: Entity) {
    if let Ok(TrueSize(size)) = engine_state.world.remove_one::<TrueSize>(entity) {
        systems::helpers::set_component::<CreatureSize>(&mut engine_state.world, entity, size);
    }
}

/// What a creature set aside to take a Beast's form, given back when the form
/// ends.
#[derive(Debug, Clone)]
pub struct BeastForm {
    /// The effect that is the form
    pub effect: EffectId,
    /// The stat block of the form
    pub beast: MonsterId,
    abilities: Vec<(Ability, AbilityScore)>,
    base_speed: Option<f32>,
    inventory: Inventory,
    equipped: Vec<(EquipmentSlot, ItemId)>,
    weapon_proficiencies: WeaponProficiencyMap,
    armor_training: ArmorTrainingMap,
}

impl BeastForm {
    /// What merged into the form: the items carried, and each one worn or
    /// wielded with its slot
    pub fn set_aside(&self) -> (&[ItemId], &[(EquipmentSlot, ItemId)]) {
        (self.inventory.items(), &self.equipped)
    }
}

/// Whether `item` merged into the form `entity` is in
pub fn is_set_aside(world: &World, entity: Entity, item: &ItemId) -> bool {
    world.get::<&BeastForm>(entity).is_ok_and(|form| {
        let (carried, equipped) = form.set_aside();
        carried.contains(item) || equipped.iter().any(|(_, worn)| worn == item)
    })
}

fn form_source(effect: &EffectId) -> ModifierSource {
    ModifierSource::Effect(effect.clone())
}

/// `entity` takes the form of the Beast `beast`, the effect `effect` being the
/// form. A form it is in already is left first.
pub fn take_beast_form(
    engine_state: &mut EngineState,
    entity: Entity,
    effect: &EffectId,
    beast: &MonsterId,
) {
    let Some(block) = MonstersRegistry::get(beast).cloned() else {
        return;
    };
    let Ok(speed) = block.speed.evaluate_without_variables() else {
        return;
    };
    if let Some(earlier) = beast_form(engine_state, entity) {
        leave_beast_form(engine_state, entity, &earlier.effect);
    }
    let source = form_source(effect);

    // What it wore and carried merges into the form
    let mut equipped = Vec::new();
    for slot in EquipmentSlot::iter() {
        if let Some(item) = systems::loadout::unequip(engine_state, entity, &slot) {
            equipped.push((slot, item));
        }
    }
    let world = &mut engine_state.world;
    let mut inventory = world.remove_one::<Inventory>(entity).unwrap_or_default();
    let mut at_hand = Inventory::default();
    at_hand.add_money(inventory.take_money());
    let _ = world.insert_one(entity, at_hand);

    let block_scores: AbilityScoreMap = (&block.abilities).into();
    let scores = systems::helpers::get_component_mut::<AbilityScoreMap>(world, entity);
    let abilities = FORM_ABILITIES
        .iter()
        .map(|ability| (*ability, scores.get(ability).clone()))
        .collect();
    for ability in FORM_ABILITIES {
        scores.set(ability, block_scores.get(&ability).clone());
    }

    let own_speed = systems::helpers::get_component_mut::<Speed>(world, entity);
    let base_speed = own_speed.flat_bonuses().get(&ModifierSource::Base).copied();
    own_speed.add_flat_modifier(ModifierSource::Base, speed.get::<uom::si::length::meter>());

    {
        let skills = systems::helpers::get_component_mut::<SkillSet>(world, entity);
        for (skill, level) in &block.skills {
            skills
                .get_mut(skill)
                .add_granted_proficiency(Proficiency::new(*level, source.clone()));
        }
    }
    {
        let saves = systems::helpers::get_component_mut::<SavingThrowSet>(world, entity);
        for (ability, level) in &block.saving_throws {
            saves
                .get_mut(&SavingThrowKind::Ability(*ability))
                .add_granted_proficiency(Proficiency::new(*level, source.clone()));
        }
    }

    let form = BeastForm {
        effect: effect.clone(),
        beast: beast.clone(),
        abilities,
        base_speed,
        inventory,
        equipped,
        weapon_proficiencies: (*systems::helpers::get_component::<WeaponProficiencyMap>(
            world, entity,
        ))
        .clone(),
        armor_training: (*systems::helpers::get_component::<ArmorTrainingMap>(world, entity))
            .clone(),
    };
    let _ = world.insert_one(entity, form);

    take_size(engine_state, entity, block.size.clone());
    // What it carried does nothing now
    systems::attunement::sync_carried(engine_state, entity);
    // Its attacks, then its traits and senses
    let _ = systems::monsters::equip_gear(engine_state, entity, &block.gear, &source);
    for action in &block.actions {
        systems::actions::add_action(&mut engine_state.world, entity, action);
    }
    systems::effects::add_permanent_effects(engine_state, entity, &block.effects, &source, None);
}

/// `entity` is itself again after the form the effect `effect` gave it. A form
/// another effect gave is left alone.
pub fn leave_beast_form(engine_state: &mut EngineState, entity: Entity, effect: &EffectId) {
    if beast_form(engine_state, entity).is_none_or(|form| form.effect != *effect) {
        return;
    }
    let Ok(mut form) = engine_state.world.remove_one::<BeastForm>(entity) else {
        return;
    };
    let source = form_source(effect);
    let block = MonstersRegistry::get(&form.beast).cloned();

    systems::effects::remove_effects_by_source(engine_state, entity, &source);
    let mut held: Vec<ItemId> = EquipmentSlot::iter()
        .filter_map(|slot| systems::loadout::unequip(engine_state, entity, &slot))
        .collect();
    // Its coins, and what it came by in the form: all but the Beast's own gear
    if let Ok(mut at_hand) = engine_state.world.get::<&mut Inventory>(entity) {
        form.inventory.add_money(at_hand.take_money());
        held.extend(at_hand.items().iter().cloned());
    }
    for item in held {
        if !block
            .as_ref()
            .is_some_and(|block| block.gear.contains(&item))
        {
            form.inventory.add_item(item);
        }
    }
    if let Some(block) = &block {
        for action in &block.actions {
            systems::actions::remove_action(&mut engine_state.world, entity, action);
        }
    }

    let world = &mut engine_state.world;
    systems::helpers::set_component(world, entity, form.inventory);
    systems::helpers::set_component(world, entity, form.weapon_proficiencies);
    systems::helpers::set_component(world, entity, form.armor_training);
    {
        let scores = systems::helpers::get_component_mut::<AbilityScoreMap>(world, entity);
        for (ability, score) in form.abilities {
            scores.set(ability, score);
        }
    }
    {
        let speed = systems::helpers::get_component_mut::<Speed>(world, entity);
        match form.base_speed {
            Some(base) => speed.add_flat_modifier(ModifierSource::Base, base),
            None => speed.remove_flat_modifier(&ModifierSource::Base),
        }
    }
    if let Some(block) = &block {
        let skills = systems::helpers::get_component_mut::<SkillSet>(world, entity);
        for skill in block.skills.keys() {
            skills.get_mut(skill).clear_proficiency_from(&source);
        }
        let saves = systems::helpers::get_component_mut::<SavingThrowSet>(world, entity);
        for ability in block.saving_throws.keys() {
            saves
                .get_mut(&SavingThrowKind::Ability(*ability))
                .clear_proficiency_from(&source);
        }
    }
    return_to_true_size(engine_state, entity);

    for (slot, item) in form.equipped {
        let _ = systems::loadout::equip_in_slot(engine_state, entity, &slot, &item);
    }
    systems::attunement::sync_carried(engine_state, entity);
}

/// The form `entity` is in, if any
pub fn beast_form(engine_state: &EngineState, entity: Entity) -> Option<BeastForm> {
    engine_state
        .world
        .get::<&BeastForm>(entity)
        .ok()
        .map(|form| (*form).clone())
}

/// Ends the forms that no longer hold, after any event: the form of a creature
/// that is Incapacitated or dead, and the effect of a form another one took the
/// place of
pub fn settle(engine_state: &mut EngineState) {
    let forms: Vec<(Entity, EffectId)> = engine_state
        .world
        .query::<(Entity, &BeastForm)>()
        .iter()
        .map(|(entity, form)| (entity, form.effect.clone()))
        .collect();
    let incapacitated = EffectId::from(INCAPACITATED);
    for (entity, effect) in forms {
        if !systems::health::is_alive(&engine_state.world, entity)
            || systems::effects::has_effect(engine_state, entity, &incapacitated)
        {
            systems::effects::remove_effects_by_id(engine_state, entity, &effect);
        }
        // A form taken over another: the earlier one's effect goes
        let earlier: Vec<_> = systems::effects::effects(&engine_state.world, entity)
            .iter()
            .filter(|(_, instance)| {
                instance.effect().form.is_some() && instance.effect_id != effect
            })
            .map(|(id, _)| *id)
            .collect();
        systems::effects::remove_effects(engine_state, entity, &earlier);
    }
}
