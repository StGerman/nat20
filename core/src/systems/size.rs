//! What sets a creature's size ([`CreatureSize`]): its own, the form it is in
//! ([`crate::components::effects::form`]) and, on top of both, the steps of Enlarge/Reduce
//! (SRD 5.2.1: "The target's size increases by one category—from Medium to Large, for
//! example"). Every rule with a limit by size reads [`CreatureSize`] and so the size of the
//! moment.
//!
//! To grow a creature needs free room for its new size around its spot ([`has_room_for`]). The SRD
//! names no such limit; without it two creatures would share a space.

use hecs::{Entity, World};
use parry3d::{
    na::{Isometry3, Point3, Vector3},
    query::Ray,
    shape::Capsule,
};
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        actions::action::{Action, ActionPayloadComponent},
        id::ActionVariantId,
        species::CreatureSize,
    },
    engine::engine_state::EngineState,
    registry::registry::EffectsRegistry,
    systems::{
        self,
        geometry::{CREATURE_HEIGHTS, RaycastFilter},
    },
};

const SIZES: [CreatureSize; 6] = [
    CreatureSize::Tiny,
    CreatureSize::Small,
    CreatureSize::Medium,
    CreatureSize::Large,
    CreatureSize::Huge,
    CreatureSize::Gargantuan,
];

/// What `size` becomes `steps` categories up, or down when negative
pub fn stepped(size: &CreatureSize, steps: i32) -> CreatureSize {
    let index = SIZES.iter().position(|other| other == size).unwrap_or(0) as i32;
    SIZES[(index + steps).clamp(0, SIZES.len() as i32 - 1) as usize].clone()
}

/// Why a creature's size is not its own. It has none of these while it is
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedSize {
    own: CreatureSize,
    form: Option<CreatureSize>,
    steps: i32,
}

/// Sets `entity`'s size from its own and what `change` leaves of the changes
fn change(engine_state: &mut EngineState, entity: Entity, change: impl FnOnce(&mut ChangedSize)) {
    let world = &mut engine_state.world;
    let Ok(current) = world
        .get::<&CreatureSize>(entity)
        .map(|size| CreatureSize::clone(&size))
    else {
        return;
    };
    let mut changed = world
        .remove_one::<ChangedSize>(entity)
        .unwrap_or(ChangedSize {
            own: current,
            form: None,
            steps: 0,
        });
    change(&mut changed);
    let base = changed.form.as_ref().unwrap_or(&changed.own);
    let size = stepped(base, changed.steps);
    if changed.form.is_some() || changed.steps != 0 {
        let _ = world.insert_one(entity, changed);
    }
    systems::helpers::set_component::<CreatureSize>(world, entity, size);
}

/// `entity` takes the size of a form
pub fn take_form_size(engine_state: &mut EngineState, entity: Entity, size: CreatureSize) {
    change(engine_state, entity, |changed| changed.form = Some(size));
}

/// `entity` leaves the form whose size it had
pub fn leave_form_size(engine_state: &mut EngineState, entity: Entity) {
    change(engine_state, entity, |changed| changed.form = None);
}

/// Steps `entity`'s size by `steps` categories; the opposite number takes it back
pub fn step(engine_state: &mut EngineState, entity: Entity, steps: i32) {
    change(engine_state, entity, |changed| changed.steps += steps);
}

/// The steps up or down the action's effects take `entity`'s size. An effect it has already is
/// laid anew and is no second step
fn steps_of(
    world: &World,
    entity: Entity,
    action: &Action,
    variant: Option<&ActionVariantId>,
) -> i32 {
    action
        .kind()
        .phases(variant)
        .iter()
        .flat_map(|phase| phase.payload.components())
        .filter_map(|component| match component {
            ActionPayloadComponent::Effect(template) => EffectsRegistry::get(&template.effect_id),
            _ => None,
        })
        .filter(|effect| {
            effect.size_step != 0
                && !systems::effects::effects(world, entity)
                    .values()
                    .any(|instance| instance.effect_id == effect.id)
        })
        .map(|effect| effect.size_step)
        .sum()
}

/// Whether `entity`, a target of the action, has the room for what the action does to its size
pub fn has_room_for(
    engine_state: &EngineState,
    entity: Entity,
    action: &Action,
    variant: Option<&ActionVariantId>,
) -> bool {
    let steps = steps_of(&engine_state.world, entity, action, variant);
    steps <= 0 || has_room(engine_state, entity, steps)
}

/// Whether `entity` has the room, where it stands, to be `steps` categories larger: no other
/// creature that is not dead, no wall and no ceiling in the space it would fill
fn has_room(engine_state: &EngineState, entity: Entity, steps: i32) -> bool {
    let world = &engine_state.world;
    let (Ok(size), Some(foot)) = (
        world.get::<&CreatureSize>(entity),
        systems::geometry::get_foot_position(world, entity),
    ) else {
        return true;
    };
    let grown = stepped(&size, steps);
    if grown <= *size {
        return true;
    }
    let height = CREATURE_HEIGHTS[&grown];
    let radius = height / 4.0;
    let middle = foot + Vector3::y() * (height / 2.0);
    systems::movement::shares_no_space(
        world,
        entity,
        &Capsule::new_y(height / 4.0, radius),
        &Isometry3::translation(middle.x, middle.y, middle.z),
    ) && clear_of_walls(engine_state, height, radius, &middle)
}

/// Looked for with rays from the middle of the creature: to eight sides, and up
fn clear_of_walls(
    engine_state: &EngineState,
    height: f32,
    radius: f32,
    middle: &Point3<f32>,
) -> bool {
    let blocked = |direction: Vector3<f32>, reach: f32| {
        systems::geometry::raycast_with_toi(
            &engine_state.world,
            &engine_state.geometry,
            &Ray::new(*middle, direction),
            reach,
            &RaycastFilter::World,
        )
        .is_some()
    };
    let sides = (0..8).map(|side| side as f32 * std::f32::consts::FRAC_PI_4);
    !blocked(Vector3::y(), height / 2.0)
        && sides
            .into_iter()
            .all(|angle| !blocked(Vector3::new(angle.cos(), 0.0, angle.sin()), radius))
}
