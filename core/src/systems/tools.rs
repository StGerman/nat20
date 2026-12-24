//! Tool proficiency (SRD 5.2.1, Equipment, Tools): a creature is proficient
//! with a tool by the tool's item id, granted by a class, a background or a feat.

use hecs::{Entity, World};

use crate::components::{
    id::ItemId, items::tool::ToolProficiencyMap, modifier::ModifierSource, proficiency::Proficiency,
};

/// The creature's proficiency with the tool, if it has one
pub fn tool_proficiency(world: &World, entity: Entity, tool: &ItemId) -> Option<Proficiency> {
    world
        .get::<&ToolProficiencyMap>(entity)
        .ok()
        .and_then(|map| map.proficiency(tool))
}

/// Whether the creature is proficient with the tool
pub fn is_proficient(world: &World, entity: Entity, tool: &ItemId) -> bool {
    tool_proficiency(world, entity, tool).is_some()
}

/// Every tool the creature is proficient with
pub fn tool_proficiencies(world: &World, entity: Entity) -> Vec<ItemId> {
    world
        .get::<&ToolProficiencyMap>(entity)
        .map(|map| map.categories().cloned().collect())
        .unwrap_or_default()
}

/// Makes the creature proficient with the tool. A creature saved before tool
/// proficiency existed gets the component here
pub fn set_proficient(world: &mut World, entity: Entity, tool: ItemId, source: ModifierSource) {
    if world.get::<&ToolProficiencyMap>(entity).is_err() {
        let _ = world.insert_one(entity, ToolProficiencyMap::default());
    }
    if let Ok(mut map) = world.get::<&mut ToolProficiencyMap>(entity) {
        map.set_proficient(tool, source);
    }
}
