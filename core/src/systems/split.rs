//! Oozes that split (SRD 5.2.1, Ochre Jelly and Black Pudding, Split: "Trigger: While the jelly
//! is Large or Medium and has 10+ Hit Points, it becomes Bloodied or is subjected to Lightning or
//! Slashing damage. Response: The jelly splits into two new Ochre Jellies. Each new jelly is one
//! size smaller than the original jelly and acts on its Initiative. The original jelly's Hit
//! Points are divided evenly between the new jellies (round down)").
//!
//! An effect names the stat block of the pieces and the damage that splits the creature
//! ([`SplitDefinition`]).
//!
//! - The damage that splits it does so whatever is left of it, Immunity included.
//! - It is a Reaction: a creature with none left, or Incapacitated, stays whole. Nobody is asked:
//!   an ooze never holds it back.
//! - The blow is played out first. The creature is divided between two updates, as it stands then
//!   ([`settle`]): one that is dead, or under 10 Hit Points, stays whole.
//! - One piece stands where the creature stood and the other on the nearest free spot; a creature
//!   with no such spot stays whole. Both act right after it in the order, which is then its place.
//! - The pieces are new creatures: no effect on the whole one is on them, and they have a Reaction
//!   of their own. What it carried over its stat block goes to the piece in its place.
//! - Nobody has defeated it. Each piece is worth half its Experience Points, rounded down.

use hecs::{Entity, World};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::{f32::Length, length::foot};

use crate::{
    components::{
        damage::{DamageMitigationResult, DamageType},
        health::{
            bloodied::{is_bloodied, was_bloodied_before_damage},
            hit_points::HitPoints,
        },
        id::{EntityIdentifier, MonsterId, ResourceId},
        items::inventory::Inventory,
        level::{ExperienceAwarded, StatedExperience},
        resource::{ResourceAmount, ResourceAmountMap, ResourceMap},
        species::CreatureSize,
    },
    engine::{
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    systems::{
        self,
        called::{CallError, Entrant},
    },
};

/// The Hit Points it takes to split
const LEAST_HIT_POINTS: u32 = 10;

/// How far from the creature its second piece may stand
const WITHIN_FEET: f32 = 30.0;

/// How a creature splits, as an effect on it says
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SplitDefinition {
    /// The stat block of the two pieces
    pub into: MonsterId,
    /// The damage that splits it, besides its becoming Bloodied
    pub on_damage: Vec<DamageType>,
}

/// The creature splits once the blow that did it is over
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Splitting;

/// The creature has been dealt damage
pub(crate) fn on_damage(
    engine_state: &mut EngineState,
    entity: Entity,
    damage: &DamageMitigationResult,
) {
    let Some(split) = definition(&engine_state.world, entity) else {
        return;
    };
    let was_bloodied = was_bloodied_before_damage(&engine_state.world, entity);
    let cut = damage.components.iter().any(|component| {
        split.on_damage.contains(&component.damage_type) && component.original.total() > 0
    });
    trigger(engine_state, entity, was_bloodied, cut);
}

/// The creature has lost Hit Points to something that is not damage
pub(crate) fn on_loss(engine_state: &mut EngineState, entity: Entity, was_bloodied: bool) {
    if definition(&engine_state.world, entity).is_some() {
        trigger(engine_state, entity, was_bloodied, false);
    }
}

fn trigger(engine_state: &mut EngineState, entity: Entity, was_bloodied: bool, cut: bool) {
    let became_bloodied = !was_bloodied && is_bloodied(&engine_state.world, entity);
    if (cut || became_bloodied) && can_split(engine_state, entity) {
        systems::helpers::set_component(&mut engine_state.world, entity, Splitting);
    }
}

/// How the creature splits, if it is one that does
fn definition(world: &World, entity: Entity) -> Option<SplitDefinition> {
    systems::effects::effects(world, entity)
        .values()
        .find_map(|instance| instance.effect().split.clone())
}

fn can_split(engine_state: &EngineState, entity: Entity) -> bool {
    let world = &engine_state.world;
    let large_enough = world
        .get::<&CreatureSize>(entity)
        .is_ok_and(|size| matches!(*size, CreatureSize::Medium | CreatureSize::Large));
    let whole_enough = world
        .get::<&HitPoints>(entity)
        .is_ok_and(|hit_points| hit_points.current() >= LEAST_HIT_POINTS);
    let reaction = ResourceAmountMap::from_iter([(
        ResourceId::new("nat20_core", "resource.reaction"),
        ResourceAmount::Flat(1),
    )]);
    large_enough
        && whole_enough
        && systems::health::is_alive(world, entity)
        && world
            .get::<&ResourceMap>(entity)
            .is_ok_and(|resources| resources.can_afford_all(&reaction).is_ok())
}

/// Divides every creature that is to split. Does nothing while an action is under way
pub(crate) fn settle(engine_state: &mut EngineState) {
    let world = &engine_state.world;
    let mut creatures: Vec<Entity> = world
        .query::<(Entity, &Splitting)>()
        .iter()
        .map(|(entity, _)| entity)
        .collect();
    if creatures.is_empty() || !systems::called::is_quiet(world) {
        return;
    }
    creatures.sort_by_key(|entity| EntityIdentifier::from_world(world, *entity).uid());
    for entity in creatures {
        if systems::called::waits(engine_state, entity) {
            continue;
        }
        let _ = engine_state.world.remove_one::<Splitting>(entity);
        if let Some(split) = definition(&engine_state.world, entity)
            && can_split(engine_state, entity)
        {
            // With no place for the second piece it stays whole
            let _ = divide(engine_state, entity, split.into);
        }
    }
}

fn divide(
    engine_state: &mut EngineState,
    entity: Entity,
    monster: MonsterId,
) -> Result<(), CallError> {
    let world = &engine_state.world;
    let size = systems::helpers::get_component_clone::<CreatureSize>(world, entity);
    let hit_points = systems::helpers::get_component::<HitPoints>(world, entity).current();
    let entrant = Entrant {
        monster,
        beside: entity,
        within: Length::new::<foot>(WITHIN_FEET),
        hit_points: Some(hit_points / 2),
        size: Some(systems::size::stepped(&size, -1)),
    };
    // The one that may find no place comes first, and last in the order of the two
    let second = systems::called::enter(engine_state, &entrant)?;
    let first = match systems::called::enter_in_place(engine_state, &entrant) {
        Ok(first) => first,
        Err(error) => {
            let _ = engine_state.despawn(second);
            return Err(error);
        }
    };

    for piece in [first, second] {
        hand_down(&mut engine_state.world, entity, piece);
    }
    pass_on(&mut engine_state.world, entity, first);

    let world = &engine_state.world;
    let event = Event::new(EventKind::CreatureSplit {
        entity: EntityIdentifier::from_world(world, entity),
        into: [first, second]
            .map(|piece| EntityIdentifier::from_world(world, piece))
            .to_vec(),
    });
    engine_state.process_event(event);
    let _ = engine_state.despawn(entity);
    Ok(())
}

/// What the piece has from the whole one: who decides for it, and half its Experience Points
fn hand_down(world: &mut World, entity: Entity, piece: Entity) {
    let owner = systems::control::owner(world, entity);
    let _ = systems::control::set_owner(world, piece, owner);
    let worth = systems::experience::worth(world, entity);
    systems::helpers::set_component(world, piece, StatedExperience(worth / 2));
    if world.get::<&ExperienceAwarded>(entity).is_ok() {
        systems::helpers::set_component(world, piece, ExperienceAwarded);
    }
}

/// Gives the piece whatever the whole one has that its stat block doesn't come with
fn pass_on(world: &mut World, entity: Entity, piece: Entity) {
    let mut own = systems::called::carried(world, piece);
    for item in systems::called::carried(world, entity) {
        match own.iter().position(|own| *own == item) {
            Some(index) => {
                own.swap_remove(index);
            }
            None => {
                systems::inventory::add_item(world, piece, item);
            }
        }
    }
    let money = world
        .get::<&mut Inventory>(entity)
        .map(|mut inventory| inventory.take_money());
    if let Ok(money) = money {
        systems::inventory::add_money(world, piece, money);
    }
}
