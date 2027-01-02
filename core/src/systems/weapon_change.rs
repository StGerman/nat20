//! The weapon the Attack action lets a creature draw or stow (SRD 5.2.1, Attack): "You can
//! either equip or unequip one weapon when you make an attack as part of this action. You do so
//! either before or after the attack." It is one change per attack, beside the turn's one free
//! interaction with an object.
//!
//! An attack of the Attack action leaves a change to make after it. A change made before the
//! attack is owed to it: until that attack is made, the creature's Action goes to nothing else.
//! Both lapse at the start of its next turn and when the fight ends. Like the Light property's
//! extra attack, this is a hero's rule: a monster does what its stat block says.

use hecs::{Entity, World};

use crate::{
    components::{
        actions::action::ActionContext,
        id::ResourceId,
        level::CharacterLevels,
        modifier::ModifierSource,
        resource::{
            ResourceAmount, ResourceAmountMap, ResourceBudget, ResourceBudgetKind, ResourceMap,
            ResourceMergeOperation, ResourceMergePolicy,
        },
    },
    engine::{action_prompt::ActionData, engine_state::EngineState},
    systems,
};

/// A change left by an attack already made
fn earned() -> ResourceId {
    ResourceId::new("nat20_core", "resource.weapon_change.earned")
}

/// A change already made for an attack still to come
fn owed() -> ResourceId {
    ResourceId::new("nat20_core", "resource.weapon_change.owed")
}

/// An attack still to come that something else done as part of the Attack action is owed to: a
/// Paladin's Sacred Weapon
fn owed_attack() -> ResourceId {
    ResourceId::new("nat20_core", "resource.attack_action.owed")
}

fn action_resource() -> ResourceId {
    ResourceId::new("nat20_core", "resource.action")
}

fn extra_attack_resource() -> ResourceId {
    ResourceId::new("nat20_core", "resource.extra_attack")
}

fn has(world: &World, entity: Entity, resource: &ResourceId) -> bool {
    world
        .get::<&ResourceMap>(entity)
        .is_ok_and(|resources| resources.can_afford(resource, &ResourceAmount::Flat(1)))
}

fn is_hero(world: &World, entity: Entity) -> bool {
    world.get::<&CharacterLevels>(entity).is_ok()
}

/// An attack made as part of the Attack action: paid with the Action or one of Extra Attack's
/// attacks
fn is_attack_of_the_attack_action(context: &ActionContext, cost: &ResourceAmountMap) -> bool {
    (context.is_weapon_attack() || context.is_unarmed_attack())
        && !systems::cantrips::is_spell_with_weapon(context)
        && (cost.contains_key(&action_resource()) || cost.contains_key(&extra_attack_resource()))
}

/// Whether the creature may draw or stow one weapon with an attack now: one it has made this
/// turn, or one it can still make
pub fn available(world: &World, entity: Entity) -> bool {
    is_hero(world, entity)
        && (has(world, entity, &earned()) || !is_owed(world, entity) && can_attack(world, entity))
}

/// Whether the creature has an attack of the Attack action left: its Action, or one of Extra
/// Attack's
pub fn can_attack(world: &World, entity: Entity) -> bool {
    has(world, entity, &action_resource()) || has(world, entity, &extra_attack_resource())
}

/// The creature did something else that comes with the Attack action before its attack: until the
/// attack is made, the Action goes to nothing else
pub fn owe_attack(world: &mut World, entity: Entity) {
    if !has(world, entity, &owed_attack()) {
        add(world, entity, owed_attack());
    }
}

/// Whether an attack already made has left a change, so that making one owes nothing
pub fn is_earned(world: &World, entity: Entity) -> bool {
    is_hero(world, entity) && has(world, entity, &earned())
}

/// Whether a change made before an attack still waits for it, so that the Action is not free for
/// anything else
pub fn is_owed(world: &World, entity: Entity) -> bool {
    has(world, entity, &owed())
}

/// Takes the change: the one an attack has left, else one owed to the attack to come. Returns
/// whether there was one to take.
pub fn take(world: &mut World, entity: Entity) -> bool {
    if !available(world, entity) {
        return false;
    }
    if has(world, entity, &earned()) {
        let one = ResourceAmountMap::from_iter([(earned(), ResourceAmount::Flat(1))]);
        return systems::resources::spend(world, entity, &one).is_ok();
    }
    add(world, entity, owed());
    true
}

/// Whether `cost` spends the Action on something other than the attack it is owed to
pub fn action_is_owed(
    world: &World,
    entity: Entity,
    context: &ActionContext,
    cost: &ResourceAmountMap,
) -> bool {
    cost.contains_key(&action_resource())
        && !is_attack_of_the_attack_action(context, cost)
        && is_promised(world, entity)
}

/// Whether the Action is taken by an attack still to come: the one a weapon was drawn, stowed or
/// imbued for
pub fn is_promised(world: &World, entity: Entity) -> bool {
    is_owed(world, entity) || has(world, entity, &owed_attack())
}

/// After a hero's attack of the Attack action: the change owed to it is paid, or it leaves one
pub fn after_attack(engine_state: &mut EngineState, action: &ActionData) {
    let actor = action.actor.id();
    let world = &mut engine_state.world;
    if !is_hero(world, actor)
        || !is_attack_of_the_attack_action(&action.context, &action.resource_cost)
    {
        return;
    }
    systems::helpers::get_component_mut::<ResourceMap>(world, actor).remove(&owed_attack());
    if is_owed(world, actor) {
        systems::helpers::get_component_mut::<ResourceMap>(world, actor).remove(&owed());
    } else {
        add(world, actor, earned());
    }
}

/// What was left or owed ends at the start of the creature's next turn, and with the fight
pub fn lapse(world: &mut World, entity: Entity) {
    let resources = systems::helpers::get_component_mut::<ResourceMap>(world, entity);
    resources.remove(&earned());
    resources.remove(&owed());
    resources.remove(&owed_attack());
}

fn add(world: &mut World, entity: Entity, resource: ResourceId) {
    systems::helpers::get_component_mut::<ResourceMap>(world, entity)
        .add(
            resource,
            ResourceBudgetKind::Flat(
                ResourceBudget::with_max_uses(1, ModifierSource::Base).unwrap(),
            ),
            &ResourceMergePolicy {
                current_uses: ResourceMergeOperation::Add,
                max_uses: ResourceMergeOperation::Add,
            },
        )
        .expect("a weapon change is a flat resource");
}
