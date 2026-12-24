//! Weapon Mastery (SRD 5.2.1, Weapons, Mastery Properties; the Barbarian's, Fighter's and
//! Paladin's level 1 feature): a hero uses the mastery property of a weapon whose kind it has
//! mastered.
//!
//! How many kinds a hero masters is a class resource: `resource.weapon_mastery` for any weapon,
//! `resource.weapon_mastery.melee` for melee weapons only (the Barbarian's "Simple or Martial
//! Melee weapons"). The kinds are the weapons the hero has equipped, then those it carries, in
//! that order, the melee-only count first; nobody is asked. A monster does only what its stat
//! block says and never uses a mastery property.
//!
//! Sap, Slow, Topple, Vex and Graze follow an attack's result here; Cleave, Nick and Push have
//! actions of their own.

use hecs::{Entity, World};

use crate::{
    components::{
        ability::AbilityScoreMap,
        actions::action::{ActionConditionResolution, ActionResult, ActionResultComponent},
        d20::D20CheckDC,
        damage::DamageRoll,
        effects::effect::{EffectEntiyReference, EffectInstanceTemplate, EffectLifetimeTemplate},
        id::{EffectId, ItemId, ResourceId},
        items::{
            equipment::{
                slots::EquipmentSlot,
                weapon::{Weapon, WeaponKind, WeaponMastery},
            },
            inventory::{Inventory, ItemInstance},
        },
        level::{CharacterLevels, Level},
        modifier::{ModifierKind, ModifierMap, ModifierSource},
        resource::{ResourceBudgetKind, ResourceMap},
        saving_throw::SavingThrowKind,
        time::{TimeDuration, TurnBoundary},
    },
    engine::{action_prompt::ActionData, engine_state::EngineState},
    registry::registry::ItemsRegistry,
    systems,
};

/// How many kinds of weapon a hero masters, of any kind
pub fn any_kind() -> ResourceId {
    ResourceId::new("nat20_core", "resource.weapon_mastery")
}

/// How many kinds of melee weapon a hero masters (the Barbarian's)
pub fn melee_kind() -> ResourceId {
    ResourceId::new("nat20_core", "resource.weapon_mastery.melee")
}

fn effect(property: &str) -> EffectId {
    EffectId::new("nat20_core", format!("effect.mastery.{property}"))
}

fn prone() -> EffectId {
    EffectId::new("nat20_core", "effect.condition.prone")
}

fn count(world: &World, entity: Entity, id: &ResourceId) -> usize {
    match systems::helpers::get_component::<ResourceMap>(world, entity).get(id) {
        Some(ResourceBudgetKind::Flat(budget)) => budget.max_uses_total() as usize,
        _ => 0,
    }
}

fn base_weapon(id: &ItemId) -> Option<&'static Weapon> {
    match ItemsRegistry::get(id)? {
        ItemInstance::Weapon(weapon) if weapon.mastery().is_some() => Some(weapon),
        _ => None,
    }
}

/// The kinds of weapon the hero masters: its equipped weapons, then the ones it carries
pub fn mastered(world: &World, entity: Entity) -> Vec<ItemId> {
    if world.get::<&CharacterLevels>(entity).is_err() {
        return Vec::new();
    }
    let (mut melee, mut any) = (
        count(world, entity, &melee_kind()),
        count(world, entity, &any_kind()),
    );
    if melee + any == 0 {
        return Vec::new();
    }

    let mut candidates: Vec<ItemId> = Vec::new();
    {
        let loadout = systems::loadout::loadout(world, entity);
        for slot in EquipmentSlot::weapon_slots() {
            if let Some(id) = loadout.item_in_slot(slot) {
                candidates.push(id.clone());
            }
        }
    }
    if let Ok(inventory) = world.get::<&Inventory>(entity) {
        candidates.extend(inventory.items().iter().cloned());
    }

    let mut kinds: Vec<ItemId> = Vec::new();
    for id in candidates {
        if kinds.contains(&id) {
            continue;
        }
        let Some(weapon) = base_weapon(&id) else {
            continue;
        };
        if melee > 0 && *weapon.kind() == WeaponKind::Melee {
            melee -= 1;
            kinds.push(id);
        } else if any > 0 {
            any -= 1;
            kinds.push(id);
        }
    }
    kinds
}

/// The mastery property the hero uses with the weapon of its attack, if it has mastered it
pub fn property(world: &World, entity: Entity, action: &ActionData) -> Option<WeaponMastery> {
    if !action.context.is_weapon_attack() {
        return None;
    }
    let slot = action.context.equipped_slot()?;
    let id = systems::loadout::loadout(world, entity)
        .item_in_slot(slot)?
        .clone();
    let mastery = base_weapon(&id)?.mastery();
    if mastered(world, entity).contains(&id) {
        mastery
    } else {
        None
    }
}

fn dealt_damage(result: &ActionResult) -> bool {
    result.components.iter().any(|component| {
        matches!(component, ActionResultComponent::Damage(damage)
            if damage.damage_taken.as_ref().is_some_and(|taken| taken.total > 0))
    })
}

/// The ability modifier the attack used
fn ability_modifier(world: &World, entity: Entity, action: &ActionData) -> i32 {
    let Some(slot) = action.context.equipped_slot() else {
        return 0;
    };
    let loadout = systems::loadout::loadout(world, entity);
    let Some(weapon) = loadout.weapon_in_hand(slot) else {
        return 0;
    };
    let scores = systems::helpers::get_component::<AbilityScoreMap>(world, entity);
    let ability = weapon.determine_ability(&scores);
    scores.ability_modifier(&ability).total()
}

fn lay(
    engine_state: &mut EngineState,
    actor: Entity,
    target: Entity,
    property: &str,
    boundary: TurnBoundary,
    turns: u32,
    action: &ActionData,
) {
    let source = ModifierSource::Effect(effect(property));
    systems::effects::add_effect_template(
        engine_state,
        actor,
        target,
        source,
        &EffectInstanceTemplate {
            effect_id: effect(property),
            lifetime: EffectLifetimeTemplate::TurnBoundary {
                entity: EffectEntiyReference::Applier,
                boundary,
                duration: TimeDuration::from_turns(turns),
            },
            end_condition: None,
            grapple: None,
        },
        Some(&action.context),
        ActionConditionResolution::Unconditional,
    );
}

/// What the hero's mastery property does after one of its weapon attacks
pub fn on_action_result(
    engine_state: &mut EngineState,
    action: &ActionData,
    result: &ActionResult,
) {
    let actor = action.actor.id();
    let Some(mastery) = property(&engine_state.world, actor, action) else {
        return;
    };
    let resolution = result.resolution();
    if !resolution.is_attack_roll() {
        return;
    }
    let target = result.target.id();
    if !resolution.is_success() {
        if mastery == WeaponMastery::Graze {
            graze(engine_state, actor, target, action);
        }
        return;
    }

    match mastery {
        // "Disadvantage on its next attack roll before the start of your next turn"
        WeaponMastery::Sap => lay(
            engine_state,
            actor,
            target,
            "sap",
            TurnBoundary::Start,
            1,
            action,
        ),
        // "its Speed is reduced by 10 feet until the start of your next turn": once, whatever
        // the number of hits
        WeaponMastery::Slow
            if dealt_damage(result)
                && !systems::effects::has_effect(engine_state, target, &effect("slow")) =>
        {
            lay(
                engine_state,
                actor,
                target,
                "slow",
                TurnBoundary::Start,
                1,
                action,
            )
        }
        // "Advantage on your next attack roll against that creature before the end of your next
        // turn"
        WeaponMastery::Vex if dealt_damage(result) => lay(
            engine_state,
            actor,
            target,
            "vex",
            TurnBoundary::End,
            2,
            action,
        ),
        WeaponMastery::Topple => topple(engine_state, actor, target, action),
        _ => {}
    }
}

/// "you can force the creature to make a Constitution saving throw (DC 8 plus the ability
/// modifier used to make the attack roll and your Proficiency Bonus). On a failed save, the
/// creature has the Prone condition"
fn topple(engine_state: &mut EngineState, actor: Entity, target: Entity, action: &ActionData) {
    let world = &engine_state.world;
    let proficiency =
        systems::helpers::get_component::<CharacterLevels>(world, actor).proficiency_bonus();
    let source = ModifierSource::Effect(effect("topple"));
    let mut dc = ModifierMap::default();
    dc.add_modifier(source.clone(), 8);
    dc.add_modifier(
        ModifierSource::Custom("Ability modifier".to_string()),
        ability_modifier(world, actor, action),
    );
    dc.add_modifier(
        ModifierSource::Custom("Proficiency Bonus".to_string()),
        proficiency as i32,
    );
    let dc = D20CheckDC::SavingThrow {
        saving_throw: SavingThrowKind::Ability(crate::components::ability::Ability::Constitution),
        dc: dc.evaluate(),
    };
    let context = action.context.clone();
    systems::d20::check_then(
        engine_state,
        target,
        &dc,
        None,
        move |engine_state, save, dc| {
            if save.is_success(dc) {
                return;
            }
            systems::effects::add_effect_template(
                engine_state,
                actor,
                target,
                source.clone(),
                &EffectInstanceTemplate {
                    effect_id: prone(),
                    lifetime: EffectLifetimeTemplate::Permanent,
                    end_condition: None,
                    grapple: None,
                },
                Some(&context),
                ActionConditionResolution::Unconditional,
            );
        },
    );
}

/// "If your attack roll with this weapon misses a creature, you can deal damage to that
/// creature equal to the ability modifier you used to make the attack roll. This damage is the
/// same type dealt by the weapon, and the damage can be increased only by increasing the
/// ability modifier."
fn graze(engine_state: &mut EngineState, actor: Entity, target: Entity, action: &ActionData) {
    let world = &engine_state.world;
    let modifier = ability_modifier(world, actor, action);
    if modifier <= 0 {
        return;
    }
    let damage_type = systems::loadout::attack_damage_roll(world, actor, &action.context)
        .components[0]
        .damage_type;
    let mut roll = DamageRoll::new(
        ModifierMap::from(
            ModifierSource::Effect(effect("graze")),
            ModifierKind::Flat(modifier),
        ),
        damage_type,
    )
    .roll(false);
    let (taken, new_life_state) =
        systems::health::damage(engine_state, target, &mut roll, None, None);
    systems::health::announce_damage(engine_state, target, roll, taken, new_life_state);
}
