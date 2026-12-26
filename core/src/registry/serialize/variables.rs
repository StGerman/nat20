use std::{
    collections::HashMap,
    sync::{Arc, LazyLock},
};

use hecs::{Entity, World};
use strum::IntoEnumIterator;

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::action::ActionContext,
        id::ClassId,
        level::CharacterLevels,
        spells::spellbook::Spellbook,
    },
    registry::registry::ClassesRegistry,
    systems,
};

pub type VariableFunction = dyn Fn(&World, Entity, &ActionContext) -> i32 + Send + Sync;

pub type VariableMap = HashMap<String, Arc<VariableFunction>>;

/// The modifier of the casting class's spellcasting ability; 0 outside a spell,
/// and for a spell cast from an item by a creature with no casting class
fn spellcasting_modifier(world: &World, entity: Entity, context: &ActionContext) -> i32 {
    context
        .spell
        .as_ref()
        .and_then(|spell| {
            systems::helpers::get_component::<Spellbook>(world, entity).casting_ability(
                world,
                entity,
                &spell.source,
            )
        })
        .map_or(0, |ability| {
            systems::helpers::get_component::<AbilityScoreMap>(world, entity)
                .ability_modifier(&ability)
                .total()
        })
}

/// The SRD 5.2.1 classes
const SRD_CLASSES: [&str; 12] = [
    "barbarian",
    "bard",
    "cleric",
    "druid",
    "fighter",
    "monk",
    "paladin",
    "ranger",
    "rogue",
    "sorcerer",
    "warlock",
    "wizard",
];

pub static PARSER_VARIABLES: LazyLock<VariableMap> = LazyLock::new(|| {
    let mut map = HashMap::from([
        (
            "spell_level".to_string(),
            Arc::new(|_world: &World, _entity: Entity, context: &ActionContext| {
                context.spell.as_ref().map_or(0, |spell| spell.level as i32)
            }) as Arc<VariableFunction>,
        ),
        (
            "caster_level".to_string(),
            Arc::new(|world: &World, entity: Entity, _context: &ActionContext| {
                systems::spells::spellcaster_levels(world, entity) as i32
            }) as Arc<VariableFunction>,
        ),
        (
            "spellcasting_modifier".to_string(),
            Arc::new(|world: &World, entity: Entity, context: &ActionContext| {
                spellcasting_modifier(world, entity, context)
            }) as Arc<VariableFunction>,
        ),
        (
            "character_level".to_string(),
            Arc::new(|world: &World, entity: Entity, _context: &ActionContext| {
                // A monster's cantrip grows with its Challenge Rating, as an item's does
                // (`systems::cantrips`)
                systems::helpers::level(world, entity).map_or(1, |level| level.total_level() as i32)
            }) as Arc<VariableFunction>,
        ),
        (
            "proficiency_bonus".to_string(),
            Arc::new(|world: &World, entity: Entity, _context: &ActionContext| {
                // A monster's comes from its Challenge Rating; an entity with neither
                // levels nor a Challenge Rating has no Proficiency Bonus
                systems::helpers::level(world, entity)
                    .map_or(0, |level| level.proficiency_bonus() as i32)
            }) as Arc<VariableFunction>,
        ),
    ]);

    let mut classes: Vec<ClassId> = ClassesRegistry::keys().cloned().collect();
    // Every SRD class has its level variable, the ones core has no class for yet
    // too (0 for every creature until it has), so a feature can be written before
    // its class lands, e.g. Wild Shape's `class.druid.level`
    for name in SRD_CLASSES {
        let class_id = ClassId::new("nat20_core", format!("class.{name}"));
        if !classes.contains(&class_id) {
            classes.push(class_id);
        }
    }

    for class_id in classes {
        // TODO: Consider if namespace should be included in variable name
        let variable_name = format!("{}.level", class_id.id);
        map.insert(
            variable_name,
            Arc::new(
                move |world: &World, entity: Entity, _context: &ActionContext| {
                    systems::class::class_level(world, entity, &class_id) as i32
                },
            ) as Arc<VariableFunction>,
        );
    }

    for ability in Ability::iter() {
        // e.g. `wisdom.modifier`, lowercase like the rest of the registry
        let variable_name = format!("{}.modifier", ability.to_string().to_lowercase());
        map.insert(
            variable_name,
            Arc::new(
                move |world: &World, entity: Entity, _context: &ActionContext| {
                    systems::helpers::get_component::<AbilityScoreMap>(world, entity)
                        .ability_modifier(&ability)
                        .total()
                },
            ) as Arc<VariableFunction>,
        );
        // "(minimum of one)", e.g. `charisma.modifier_min_1` for Careful Spell's creatures
        map.insert(
            format!("{}.modifier_min_1", ability.to_string().to_lowercase()),
            Arc::new(
                move |world: &World, entity: Entity, _context: &ActionContext| {
                    systems::helpers::get_component::<AbilityScoreMap>(world, entity)
                        .ability_modifier(&ability)
                        .total()
                        .max(1)
                },
            ) as Arc<VariableFunction>,
        );
    }

    map
});
