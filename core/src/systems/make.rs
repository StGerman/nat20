//! Things an action makes, put into a creature's pack ([`Made`]).

use hecs::Entity;

use crate::{components::actions::make::Made, engine::engine_state::EngineState, systems};

/// Puts what was made into `entity`'s pack and purse
pub fn put(engine_state: &mut EngineState, entity: Entity, made: &Made) {
    for (item, count) in &made.items {
        for _ in 0..*count {
            systems::inventory::add_item(&mut engine_state.world, entity, item.clone());
        }
    }
    if let Some(money) = &made.money {
        systems::inventory::add_money(&mut engine_state.world, entity, money.clone());
    }
    systems::attunement::sync_carried(engine_state, entity);
}
