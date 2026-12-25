use crate::{
    components::{
        actions::{
            action::{ActionConditionResolution, DamageFunction},
            targeting::TargetInstance,
        },
        damage::{DamageRoll, DamageRollResult},
        effects::attack_rider,
        modifier::ModifierSource,
    },
    engine::{action_prompt::ActionData, engine_state::EngineState},
    systems,
};

pub fn damage_roll(
    mut damage_roll: DamageRoll,
    engine_state: &EngineState,
    action: &ActionData,
    resolution: &ActionConditionResolution,
) -> DamageRollResult {
    let entity = action.actor.id();

    weapon_against_damage(engine_state, &mut damage_roll, action, resolution);

    systems::effects::effects(&engine_state.world, entity).pre_damage_roll(
        engine_state,
        entity,
        &mut damage_roll,
        action,
        resolution,
    );
    systems::metamagic::pre_damage_roll(engine_state, &mut damage_roll, action);
    systems::invocations::pre_damage_roll(engine_state, &mut damage_roll, action);

    let mut result = damage_roll.roll(resolution.is_crit());

    systems::effects::effects(&engine_state.world, entity).post_damage_roll(
        engine_state,
        entity,
        &mut result,
        action,
        resolution,
    );
    systems::metamagic::post_damage_roll(engine_state, &mut result, action);

    result
}

/// The damage of a weapon's `against` clause whose filter takes the hit's one
/// target, checked with the attacker as its actor (the Mimic's Bite: "or 12
/// (2d8 + 3) Piercing damage if the target is Grappled by the mimic").
fn weapon_against_damage(
    engine_state: &EngineState,
    roll: &mut DamageRoll,
    action: &ActionData,
    resolution: &ActionConditionResolution,
) {
    if !resolution.is_attack_roll() || !resolution.is_success() {
        return;
    }
    let Some(slot) = action
        .context
        .equipped_slot()
        .copied()
        .filter(|_| action.context.is_weapon_attack())
    else {
        return;
    };
    let [TargetInstance::Entity { entity: target, .. }] = action.targets.as_slice() else {
        return;
    };
    let world = &engine_state.world;
    let actor = action.actor.id();
    let loadout = systems::loadout::loadout(world, actor);
    let Some(weapon) = loadout.weapon_in_hand(&slot) else {
        return;
    };
    let source = ModifierSource::Item(weapon.item().id.clone());
    for clause in weapon.against() {
        if let Some(damage) = &clause.damage
            && clause.target.matches(world, target.id(), Some(actor))
        {
            attack_rider::add_damage(roll, damage, &source);
        }
    }
}

pub fn damage_roll_fn(
    damage_roll_fn: &DamageFunction,
    engine_state: &EngineState,
    action: &ActionData,
    resolution: &ActionConditionResolution,
) -> DamageRollResult {
    let roll = damage_roll_fn(&engine_state.world, action.actor.id(), &action.context);
    damage_roll(roll, engine_state, action, resolution)
}
