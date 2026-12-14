//! Swarms (SRD 5.2.1, the Swarm trait of the Swarm of Rats): "The swarm can
//! occupy another creature's space and vice versa, and the swarm can move through
//! any opening large enough for a Tiny rat. The swarm can't regain Hit Points or
//! gain Temporary Hit Points."
//!
//! A creature is a swarm while an effect on it says `swarm` ([`is_swarm`]). It
//! may end its move in another creature's space, and another creature in its
//! space ([`systems::movement::is_free_spot`]); healing leaves its Hit Points as
//! they are ([`systems::health::heal`], a Long Rest included) and Temporary Hit
//! Points don't take. Its weaker attack while Bloodied ("2 (1d4) Piercing damage
//! if the swarm is Bloodied") is an attack rider whose dice stand in for the
//! weapon's own `while` the attacker is Bloodied. Not modelled: moving through
//! an opening large enough for one of its Tiny creatures, which waits for walls
//! and cover.
//!
//! [`systems::movement::is_free_spot`]: crate::systems::movement::is_free_spot
//! [`systems::health::heal`]: crate::systems::health::heal

use hecs::{Entity, World};

use crate::components::effects::effect_manager::EffectManager;

/// Whether `entity` is a swarm: an effect on it says so. A creature without
/// effects, or no longer in the world, is not.
pub fn is_swarm(world: &World, entity: Entity) -> bool {
    world
        .get::<&EffectManager>(entity)
        .is_ok_and(|effects| effects.values().any(|instance| instance.effect().swarm))
}
