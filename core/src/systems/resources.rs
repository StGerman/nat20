use hecs::{Entity, World};

use crate::{
    components::{
        ability::AbilityScoreMap,
        actions::action::ActionCooldownMap,
        id::ResourceId,
        resource::{
            RechargeRule, ResourceAmountMap, ResourceBudgetKind, ResourceError, ResourceMap,
        },
    },
    registry::registry::{ResourcesRegistry, rules},
    systems,
};

// TODO: No idea where to put this
pub fn recharge_rule(resource: &ResourceId) -> RechargeRule {
    ResourcesRegistry::get(resource)
        .map(|res_def| res_def.recharge)
        .unwrap_or_else(|| panic!("Missing resource definition for resource ID `{}`", resource))
}

/// Counts again the uses of each resource of `entity` whose uses are an ability's
/// modifier, at least one ([`crate::components::resource::Resource::uses_by_ability`]);
/// with `rest_type`, only the ones that rest recharges
pub fn recount_by_ability(world: &mut World, entity: Entity, rest_type: Option<&RechargeRule>) {
    let Ok(scores) = world
        .get::<&AbilityScoreMap>(entity)
        .map(|scores| scores.clone())
    else {
        return;
    };
    let Ok(mut resources) = world.get::<&mut ResourceMap>(entity) else {
        return;
    };
    for (resource_id, resource) in resources.iter_mut() {
        let Some(definition) = ResourcesRegistry::get(resource_id) else {
            continue;
        };
        let Some(ability) = definition.uses_by_ability else {
            continue;
        };
        if rest_type.is_some_and(|rest_type| !definition.recharge.is_recharged_by(rest_type)) {
            continue;
        }
        if let ResourceBudgetKind::Flat(budget) = resource {
            let uses = scores
                .ability_modifier(&ability)
                .total()
                .clamp(1, u8::MAX as i32);
            budget.set_max_uses_total(uses as u8);
        }
    }
}

pub fn recharge(world: &mut World, entity: Entity, rest_type: &RechargeRule) {
    recount_by_ability(world, entity, Some(rest_type));
    for (resource_id, resource) in
        systems::helpers::get_component_mut::<ResourceMap>(world, entity).iter_mut()
    {
        let Some(resource_definition) = ResourcesRegistry::get(resource_id) else {
            continue;
        };
        if resource_definition.recharge.is_recharged_by(rest_type) {
            resource.recharge_full();
        } else if let ResourceBudgetKind::Flat(budget) = resource
            && let Some(uses) = resource_definition
                .partial_recharge
                .iter()
                .filter(|partial| partial.on.is_recharged_by(rest_type))
                .map(|partial| partial.uses)
                .max()
        {
            // Restoring caps at the maximum, so it can't fail
            let _ = budget.restore(uses);
        }
    }

    systems::helpers::get_component_mut::<ActionCooldownMap>(world, entity)
        .retain(|_, recharge_rule| !recharge_rule.is_recharged_by(rest_type));
}

pub fn can_afford(
    world: &World,
    entity: Entity,
    cost: &ResourceAmountMap,
) -> Result<(), Vec<ResourceId>> {
    systems::helpers::get_component::<ResourceMap>(world, entity).can_afford_all(cost)
}

pub fn spend(
    world: &mut World,
    entity: Entity,
    cost: &ResourceAmountMap,
) -> Result<(), Vec<ResourceError>> {
    systems::helpers::get_component_mut::<ResourceMap>(world, entity).spend_all(cost)
}

pub fn restore(
    world: &mut World,
    entity: Entity,
    restoration: &ResourceAmountMap,
) -> Result<(), ResourceError> {
    systems::helpers::get_component_mut::<ResourceMap>(world, entity).restore_all(restoration)
}

pub fn can_act(world: &World, entity: Entity) -> Result<(), Vec<ResourceId>> {
    // Presumably the entity can't act if they don't have any of the default resources left
    can_afford(world, entity, &rules().default_resources)
}
