//! Tool proficiency (SRD 5.2.1, Equipment, Tools): a creature is proficient
//! with a tool by the tool's item id, granted by a class, a background or a feat.

use hecs::{Entity, World};

use crate::{
    components::{
        d20::{AdvantageAware as _, AdvantageType, D20CheckDC, D20CheckResult},
        id::{ActionId, EntityIdentifier, ItemId},
        items::{
            inventory::ItemInstance,
            tool::{ToolItem, ToolProficiencyMap},
        },
        modifier::{Modifiable as _, ModifierSource},
        proficiency::{Proficiency, ProficiencyLevel},
    },
    engine::{
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    registry::registry::ItemsRegistry,
    systems,
};

/// Why a check with a tool cannot be made
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolCheckError {
    /// The item is not a tool
    NotATool(ItemId),
    /// The creature does not carry the tool
    NotCarried(ItemId),
    /// A tool is used for an ability check, never a saving throw or an attack roll
    NotAnAbilityCheck,
}

/// The creature's proficiency with the tool, if it has one. A tool made from
/// another (`item.base`: the A5E Cunning Tools are Thieves' Tools) takes the
/// proficiency the creature has with that one, and a tool that makes its user
/// proficient (`proficient`) gives at least that
pub fn tool_proficiency(world: &World, entity: Entity, tool: &ItemId) -> Option<Proficiency> {
    let own = |id: &ItemId| {
        world
            .get::<&ToolProficiencyMap>(entity)
            .ok()
            .and_then(|map| map.proficiency(id))
    };
    if let Some(proficiency) = own(tool) {
        return Some(proficiency);
    }
    let made_from = self::tool(tool);
    made_from
        .as_ref()
        .and_then(|made_from| made_from.item.base.as_ref())
        .and_then(own)
        .or_else(|| {
            made_from.filter(|tool| tool.proficient).map(|_| {
                Proficiency::new(
                    ProficiencyLevel::Proficient,
                    ModifierSource::Item(tool.clone()),
                )
            })
        })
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

/// The tool `tool` names, if it is one
pub fn tool(tool: &ItemId) -> Option<ToolItem> {
    match ItemsRegistry::get(tool) {
        Some(ItemInstance::Tool(tool)) => Some(tool.clone()),
        _ => None,
    }
}

/// An ability check made with a tool (SRD 5.2.1, Equipment, Tools): `dc` names
/// the skill the check uses, and the check uses the tool's ability. A creature
/// proficient with the tool adds its Proficiency Bonus, and has Advantage when it
/// is also proficient in that skill; the bonus is never added twice, and an
/// Expertise in the skill still counts as its own. The creature must carry the tool
pub fn check_no_event(
    engine_state: &EngineState,
    entity: Entity,
    tool_id: &ItemId,
    dc: &D20CheckDC,
    action: Option<&ActionId>,
) -> Result<D20CheckResult, ToolCheckError> {
    roll(engine_state, entity, tool_id, dc, action, None)
}

fn roll(
    engine_state: &EngineState,
    entity: Entity,
    tool_id: &ItemId,
    dc: &D20CheckDC,
    action: Option<&ActionId>,
    advantage: Option<ModifierSource>,
) -> Result<D20CheckResult, ToolCheckError> {
    let D20CheckDC::Skill { .. } = dc else {
        return Err(ToolCheckError::NotAnAbilityCheck);
    };
    let tool = tool(tool_id).ok_or_else(|| ToolCheckError::NotATool(tool_id.clone()))?;
    if systems::inventory::item_count(&engine_state.world, entity, tool_id) == 0 {
        return Err(ToolCheckError::NotCarried(tool_id.clone()));
    }

    let mut check = systems::d20::template(&engine_state.world, entity, dc.kind());
    if let Some(action) = action {
        check.set_action(action.clone());
    }
    check.set_ability(Some(tool.ability));
    if let Some(proficiency) = tool_proficiency(&engine_state.world, entity, tool_id) {
        // Half a Proficiency Bonus (Jack of All Trades) is for a skill the creature lacks
        if check
            .proficiency()
            .is_some_and(|skill| *skill.level() != ProficiencyLevel::Half)
        {
            check.add_advantage(
                AdvantageType::Advantage,
                ModifierSource::Item(tool_id.clone()),
            );
        }
        check.add_granted_proficiency(Proficiency::new(
            *proficiency.level(),
            ModifierSource::Item(tool_id.clone()),
        ));
    }
    if let Some(bonus) = tool.check_bonus {
        check.add_modifier(ModifierSource::Item(tool_id.clone()), bonus);
    }
    systems::vision::apply_to_check(engine_state, entity, &mut check);
    systems::frightened::apply_to_check(engine_state, entity, &mut check);
    if let Some(source) = advantage {
        check.add_advantage(AdvantageType::Advantage, source);
    }

    Ok(check
        .roll_dc(engine_state, entity, dc)
        .expect("the check is the DC's own skill check"))
}

/// [`check_no_event`], as the event the engine logs and processes. `advantage` gives the check
/// Advantage this once, as [`systems::d20::CheckTerms::advantage`] does
pub fn check(
    engine_state: &mut EngineState,
    entity: Entity,
    tool: &ItemId,
    dc: &D20CheckDC,
    action: Option<&ActionId>,
    advantage: Option<ModifierSource>,
) -> Result<Event, ToolCheckError> {
    Ok(Event::new(EventKind::D20CheckPerformed {
        actor: EntityIdentifier::from_world(&engine_state.world, entity),
        result: roll(engine_state, entity, tool, dc, action, advantage)?,
        dc: dc.clone(),
    }))
}
