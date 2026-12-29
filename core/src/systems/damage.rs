use hecs::{Entity, World};

use crate::{
    components::{
        actions::{
            action::{ActionConditionResolution, DamageFunction},
            targeting::TargetInstance,
        },
        damage::{
            DamageResistances, DamageRoll, DamageRollResult, DamageType, MitigationOperation,
        },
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
    systems::cantrips::pre_damage_roll(engine_state, &mut damage_roll, action);
    systems::channel_divinity::pre_damage_roll(engine_state, &mut damage_roll, action);

    let mut result = damage_roll.roll(resolution.is_crit());

    systems::effects::effects(&engine_state.world, entity).post_damage_roll(
        engine_state,
        entity,
        &mut result,
        action,
        resolution,
    );
    systems::metamagic::post_damage_roll(engine_state, &mut result, action);
    systems::cantrips::post_damage_roll(engine_state, &mut result, action);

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

/// How much a creature minds a damage type, lower is worse for it
fn minded(world: &World, target: Entity, damage_type: DamageType) -> u8 {
    let Ok(resistances) = world.get::<&DamageResistances>(target) else {
        return 1;
    };
    match resistances
        .effective_resistance(damage_type)
        .map(|effect| effect.operation)
    {
        Some(MitigationOperation::Vulnerability) => 0,
        None => 1,
        Some(MitigationOperation::FlatReduction(_) | MitigationOperation::DiceReduction(_)) => 2,
        Some(MitigationOperation::Resistance) => 3,
        Some(MitigationOperation::Immunity) => 4,
    }
}

/// The damage type a target minds most of the attack's `own` and the `offered` ones it may be
/// instead: Vulnerability first, then none, then a reduction, then Resistance; its own on a tie
pub fn most_minded(
    world: &World,
    target: Entity,
    own: DamageType,
    offered: &[DamageType],
) -> DamageType {
    std::iter::once(own)
        .chain(offered.iter().copied())
        .min_by_key(|damage_type| minded(world, target, *damage_type))
        .unwrap_or(own)
}
