//! Casting a spell from an item (SRD 5.2.1, Magic Items, Spells and Spell Scroll;
//! nat20-table's Things design, rules Cs1 and Sc1).
//!
//! - An item's spell is an action of the creature that carries the item, or
//!   wears it when the item has a slot (a circlet), for a creature attuned to it
//!   if it needs that. It is the spell's own action, in a context whose spell
//!   source is the item ([`GrantedSpellSource::Item`]) and whose item is the
//!   carried or worn item.
//! - The spell is cast at the level the item states, spends no spell slot and
//!   needs no components, and spends the item's charges the item states (Cs1).
//! - A spell the item casts once a day ([`ItemSpell::once_a_day`]) is not offered
//!   again until the next dawn (`systems::charges::regain_at_dawn`); the count
//!   goes with the item id, as charges do (Ch1).
//! - Its save DC and attack bonus are the item's when the item states them, else
//!   the user's: the spellcasting ability modifier of the user's best casting
//!   class, or +0 without one, plus the Proficiency Bonus (Cs1).
//! - A Spell Scroll's spell is offered only to a creature with the spell on a
//!   class's spell list, and the scroll is gone once the spell is cast (Sc1).
//!   A spell of a higher level than the reader can normally cast first takes
//!   the reading check ([`reading_check`]); on a failure the scroll is gone and
//!   the spell is not cast.
//! - A spell the item says ends when it is taken off (the Hat of Disguise) ends
//!   as it leaves its slot ([`end_with_item`]).

use hecs::{Entity, World};
use strum::IntoEnumIterator;

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::action::{ActionContext, ActionItemContext, ActionMap},
        d20::D20CheckDC,
        id::{ItemId, SpellId},
        items::{
            equipment::{equipment::EquipmentKind, slots::EquipmentSlot},
            inventory::{ItemContainer as _, ItemInstance},
            item_spell::ItemSpell,
        },
        level::CharacterLevels,
        modifier::{ModifierMap, ModifierSource},
        resource::ResourceMap,
        spells::spellbook::{GrantedSpellSource, SpellSource, Spellbook},
    },
    engine::engine_state::EngineState,
    registry::registry::{ClassesRegistry, ItemsRegistry, SpellsRegistry},
    systems,
};

/// The spells the item casts
pub fn spells(item: &ItemId) -> Vec<ItemSpell> {
    ItemsRegistry::get(item)
        .map(|instance| instance.item().spells.clone())
        .unwrap_or_default()
}

/// The item a spell is cast from, if it is cast from one
pub fn item_of(source: &SpellSource) -> Option<&ItemId> {
    match source {
        SpellSource::Granted {
            source: GrantedSpellSource::Item(item),
            ..
        } => Some(item),
        _ => None,
    }
}

/// The item and the item's way of casting a spell an action context casts from
/// an item
pub fn cast_of(context: &ActionContext) -> Option<(ItemId, ItemSpell)> {
    let spell = context.spell.as_ref()?;
    let item = item_of(&spell.source)?;
    spells(item)
        .into_iter()
        .find(|entry| entry.spell == spell.id && entry.level == spell.level)
        .map(|entry| (item.clone(), entry))
}

/// The item an action spends charges from, and how many: an item's spell's, or
/// the action's own of its carried item (`Action::item_charges`)
pub fn charges_spent(
    context: &ActionContext,
    action_charges: Option<u32>,
) -> Option<(ItemId, u32)> {
    match cast_of(context) {
        Some((item, entry)) => (entry.charges > 0).then_some((item, entry.charges)),
        None => action_charges.and_then(|charges| {
            context
                .carried_item()
                .or(context.worn_item())
                .map(|item| (item.clone(), charges))
        }),
    }
}

/// The item and the spell of an action's cast that the item casts once a day
/// (the Helm of Telepathy)
pub fn cast_once_a_day(context: &ActionContext) -> Option<(ItemId, SpellId)> {
    cast_of(context)
        .filter(|(_, entry)| entry.once_a_day)
        .map(|(item, entry)| (item, entry.spell))
}

/// The item an action's cast uses up (a Spell Scroll)
pub fn used_up(context: &ActionContext) -> Option<ItemId> {
    cast_of(context)
        .filter(|(_, entry)| entry.used_up)
        .map(|(item, _)| item)
}

/// Ends the spells `entity` cast on itself from `item` that end when the item is
/// removed (the Hat of Disguise)
pub fn end_with_item(engine_state: &mut EngineState, entity: Entity, item: &ItemId) {
    let ending: Vec<SpellId> = spells(item)
        .into_iter()
        .filter(|entry| entry.ends_when_removed)
        .map(|entry| entry.spell)
        .collect();
    if ending.is_empty() {
        return;
    }
    systems::effects::remove_effects_by_filter(engine_state, entity, |instance| {
        instance
            .spell
            .as_ref()
            .is_some_and(|spell| item_of(&spell.source) == Some(item) && ending.contains(&spell.id))
    });
}

/// The check a creature makes to read a spell from the item, if it must: a Spell
/// Scroll's spell of a higher level than the reader can normally cast takes an
/// ability check with the reader's spellcasting ability against DC 10 plus the
/// spell's level, and on a failure the spell is gone with no other effect (SRD
/// 5.2.1, Magic Items, Spell Scroll)
pub fn reading_check(world: &World, entity: Entity, context: &ActionContext) -> Option<D20CheckDC> {
    let (item, entry) = cast_of(context)?;
    if !entry.spell_list_only || entry.level == 0 {
        return None;
    }
    let highest = {
        let spellbook = world.get::<&Spellbook>(entity).ok()?;
        let resources = systems::helpers::get_component::<ResourceMap>(world, entity);
        spellbook.highest_slot_level(&resources)
    };
    if entry.level <= highest {
        return None;
    }
    let ability = casting_ability(world, entity)?;
    Some(D20CheckDC::Ability {
        ability,
        dc: ModifierMap::from(ModifierSource::Item(item), 10 + i32::from(entry.level)).evaluate(),
    })
}

/// Whether the spell is on the spell list of one of the creature's classes
pub fn on_spell_list(world: &World, entity: Entity, spell: &SpellId) -> bool {
    world.get::<&CharacterLevels>(entity).is_ok_and(|levels| {
        levels.all_classes().iter().any(|(class_id, progression)| {
            ClassesRegistry::get(class_id).is_some_and(|class| {
                class
                    .spellcasting_rules(&progression.subclass().cloned())
                    .is_some_and(|rules| rules.spell_list.contains(spell))
            })
        })
    })
}

/// The spellcasting ability of the creature's casting class with the best
/// modifier; none for a creature without a casting class
pub fn casting_ability(world: &World, entity: Entity) -> Option<Ability> {
    let levels = world.get::<&CharacterLevels>(entity).ok()?;
    let scores = systems::helpers::get_component::<AbilityScoreMap>(world, entity);
    levels
        .all_classes()
        .iter()
        .filter_map(|(class_id, progression)| {
            ClassesRegistry::get(class_id)?
                .spellcasting_rules(&progression.subclass().cloned())
                .map(|rules| rules.spellcasting_ability)
        })
        .max_by_key(|ability| scores.ability_modifier(ability).total())
}

/// Whether the creature may cast this way of the item's
pub fn can_cast(world: &World, entity: Entity, entry: &ItemSpell) -> bool {
    SpellsRegistry::get(&entry.spell).is_some()
        && (!entry.spell_list_only || on_spell_list(world, entity, &entry.spell))
}

/// Whether an item works from the pack: anything but a thing that is worn, which
/// works only in its slot
fn works_carried(item: &ItemId) -> bool {
    !matches!(
        ItemsRegistry::get(item),
        Some(ItemInstance::Armor(_) | ItemInstance::Shield(_))
    ) && !matches!(
        ItemsRegistry::get(item),
        Some(ItemInstance::Equipment(equipment)) if equipment.kind != EquipmentKind::Carried
    )
}

/// Adds the casts of `item`'s spells, from where the creature has it, to
/// `actions`
fn add_casts(
    world: &World,
    entity: Entity,
    item: &ItemId,
    where_it_is: ActionItemContext,
    actions: &mut ActionMap,
) {
    if !systems::attunement::works_for(world, entity, item) {
        return;
    }
    for entry in spells(item) {
        if !can_cast(world, entity, &entry) {
            continue;
        }
        let spell = SpellsRegistry::get(&entry.spell).expect("checked by can_cast");
        let mut context = ActionContext::spell(
            entry.spell.clone(),
            SpellSource::Granted {
                source: GrantedSpellSource::Item(item.clone()),
                level: entry.level,
            },
            entry.level,
        );
        // Cast with a weapon in hand, the context's item is the weapon; the source names this one
        let contexts = if spell.action().contexts.iter().any(|c| c.is_weapon_attack()) {
            systems::cantrips::casts_with_weapons(world, entity, spell.action(), &context)
        } else {
            context.item = Some(where_it_is.clone());
            vec![context]
        };
        for context in contexts {
            systems::actions::add_action_to_map(
                actions,
                spell.action().id(),
                &context,
                spell.action().resource_cost(),
            );
        }
    }
}

/// The casts of the spells of the items the creature carries, once per distinct
/// item
pub fn add_carried_casts(world: &World, entity: Entity, items: &[ItemId], actions: &mut ActionMap) {
    for (index, item) in items.iter().enumerate() {
        if items[..index].contains(item) || !works_carried(item) {
            continue;
        }
        add_casts(
            world,
            entity,
            item,
            ActionItemContext::Carried(item.clone()),
            actions,
        );
    }
}

/// The casts of the spells of the items the creature wears or wields
pub fn add_worn_casts(
    world: &World,
    entity: Entity,
    item_in: impl Fn(&EquipmentSlot) -> Option<ItemId>,
    actions: &mut ActionMap,
) {
    let mut seen: Vec<ItemId> = Vec::new();
    for slot in EquipmentSlot::iter() {
        // A thing in two slots (a weapon in both hands) casts from the first
        let Some(item) = item_in(&slot).filter(|item| !seen.contains(item)) else {
            continue;
        };
        seen.push(item.clone());
        add_casts(
            world,
            entity,
            &item,
            ActionItemContext::Equipped(slot),
            actions,
        );
    }
}
