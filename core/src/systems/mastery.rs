//! Weapon Mastery (SRD 5.2.1, Weapons, Mastery Properties; the Barbarian's, Fighter's and
//! Paladin's level 1 feature): a hero uses the mastery property of a weapon whose kind it has
//! mastered.
//!
//! How many kinds a hero masters is a class resource: `resource.weapon_mastery` for any weapon,
//! `resource.weapon_mastery.melee` for melee weapons only (the Barbarian's "Simple or Martial
//! Melee weapons"). The kinds are the weapons the hero has equipped, then those it carries, in
//! that order, the melee-only count first; nobody is asked (New trades rule M2). They are fixed
//! at the end of each Long Rest ([`MasteredKinds`]); before the first, and for a count a new
//! level raises, they follow what the hero holds. A monster does only what its stat
//! block says and never uses a mastery property.
//!
//! Graze, Sap, Slow, Topple and Vex follow an attack's result here, unasked (New trades rule
//! M3). Cleave, once a turn, makes `action.cleave` at once against the hostile creature nearest
//! the hero within 5 feet of the first target and in reach, never an ally (M4). Nick takes the
//! Bonus Action off the Light property's extra attack, which is once a turn already (M6). Push
//! alone is chosen, before the swing: a Push weapon's attack has a second form,
//! `action.melee_push_attack` or `action.ranged_push_attack`, and only that one pushes (M3, M7).

use hecs::{Entity, World};
use parry3d::shape::Ball;
use uom::si::{f32::Length, length::foot};

use crate::{
    components::{
        ability::AbilityScoreMap,
        actions::{
            action::{
                ActionConditionResolution, ActionContext, ActionResult, ActionResultComponent,
            },
            targeting::{EntityFilter, TargetInstance},
        },
        activity::ActivityState,
        d20::D20CheckDC,
        damage::DamageRoll,
        effects::effect::{EffectEntiyReference, EffectInstanceTemplate, EffectLifetimeTemplate},
        faction::Attitude,
        id::{ActionId, EffectId, EntityIdentifier, ItemId, ResourceId},
        items::{
            equipment::{
                loadout::Loadout,
                slots::EquipmentSlot,
                weapon::{Weapon, WeaponKind, WeaponMastery},
            },
            inventory::{Inventory, ItemInstance},
        },
        level::{CharacterLevels, Level},
        modifier::{ModifierKind, ModifierMap, ModifierSource},
        resource::{ResourceAmountMap, ResourceBudgetKind, ResourceMap},
        saving_throw::SavingThrowKind,
        species::CreatureSize,
        time::{TimeDuration, TurnBoundary},
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventId, EventKind},
    },
    registry::registry::ItemsRegistry,
    systems::{
        self,
        geometry::{Displacement, DisplacementTemplate},
    },
};

/// How many kinds of weapon a hero masters, of any kind
pub fn any_kind() -> ResourceId {
    ResourceId::new("nat20_core", "resource.weapon_mastery")
}

/// How many kinds of melee weapon a hero masters (the Barbarian's)
pub fn melee_kind() -> ResourceId {
    ResourceId::new("nat20_core", "resource.weapon_mastery.melee")
}

/// The Cleave mastery property's attack
pub fn cleave() -> ActionId {
    ActionId::new("nat20_core", "action.cleave")
}

/// Whether `action_id` is the form of a Push weapon's attack that pushes
pub fn is_push_attack(action_id: &ActionId) -> bool {
    *action_id == ActionId::new("nat20_core", "action.melee_push_attack")
        || *action_id == ActionId::new("nat20_core", "action.ranged_push_attack")
}

pub fn bonus_action() -> ResourceId {
    ResourceId::new("nat20_core", "resource.bonus_action")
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

/// The kinds of weapon the hero fixed at the end of its last Long Rest
#[derive(Debug, Clone, Default)]
pub struct MasteredKinds(pub Vec<ItemId>);

/// At the end of a Long Rest the hero's kinds are fixed anew: its equipped weapons, then the
/// ones it carries
pub fn on_long_rest(world: &mut World, entity: Entity) {
    let _ = world.remove_one::<MasteredKinds>(entity);
    let kinds = mastered(world, entity);
    if !kinds.is_empty() {
        let _ = world.insert_one(entity, MasteredKinds(kinds));
    }
}

/// The kinds of weapon the hero masters: those fixed at its last Long Rest, then its equipped
/// weapons, then the ones it carries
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

    let mut candidates: Vec<ItemId> = world
        .get::<&MasteredKinds>(entity)
        .map(|kinds| kinds.0.clone())
        .unwrap_or_default();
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
        // A worn Longsword is a Longsword still
        let id = systems::wear::unworn(&id);
        if kinds.contains(&id) {
            continue;
        }
        // "Kinds of weapons of your choice with which you have proficiency"
        let Some(weapon) = base_weapon(&id)
            .filter(|weapon| systems::loadout::weapon_proficiency(world, entity, weapon).is_some())
        else {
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
        .item_in_slot(slot)
        .map(systems::wear::unworn)?;
    let mastery = base_weapon(&id)?.mastery();
    if mastered(world, entity).contains(&id) {
        mastery
    } else {
        None
    }
}

/// Whether the creature uses `property` with the weapon in `slot`
fn uses_in(
    world: &World,
    entity: Entity,
    loadout: &Loadout,
    slot: &EquipmentSlot,
    property: WeaponMastery,
) -> bool {
    let Some(id) = loadout.item_in_slot(slot).map(systems::wear::unworn) else {
        return false;
    };
    base_weapon(&id).and_then(|weapon| weapon.mastery()) == Some(property)
        && mastered(world, entity).contains(&id)
}

/// Nick: the Light property's extra attack from `context` costs no Bonus Action when either
/// hand's Light weapon is one whose Nick the creature uses
pub fn nick(world: &World, entity: Entity, loadout: &Loadout, context: &ActionContext) -> bool {
    let Some(slot) = context.equipped_slot() else {
        return false;
    };
    uses_in(world, entity, loadout, slot, WeaponMastery::Nick)
        || slot
            .other_hand()
            .is_some_and(|other| uses_in(world, entity, loadout, &other, WeaponMastery::Nick))
}

/// Whether the pushing form of the attack is offered in `context`: a weapon attack with a
/// weapon whose Push the creature uses
pub fn pushes(world: &World, entity: Entity, loadout: &Loadout, context: &ActionContext) -> bool {
    context.is_weapon_attack()
        && context
            .equipped_slot()
            .is_some_and(|slot| uses_in(world, entity, loadout, slot, WeaponMastery::Push))
}

/// The Cleave attack's damage: the weapon's, without a positive ability modifier
pub fn cleave_damage_roll(world: &World, entity: Entity, context: &ActionContext) -> DamageRoll {
    let mut roll = systems::loadout::attack_damage_roll(world, entity, context);
    systems::light::drop_positive_ability_modifier(&mut roll);
    roll
}

/// "If you hit a creature with a melee attack roll using this weapon, you can make a melee
/// attack roll with the weapon against a second creature within 5 feet of the first that is
/// also within your reach ... You can make this extra attack only once per turn": made at once
/// against the hostile creature nearest the hero
fn cleave_after_hit(
    engine_state: &mut EngineState,
    action: &ActionData,
    first: Entity,
    event: &EventId,
) {
    let actor = action.actor.id();
    let world = &engine_state.world;
    let Some(shape) = systems::geometry::get_shape(world, first) else {
        return;
    };
    let mut near: Vec<(Length, Entity)> = systems::geometry::entities_in_shape(
        world,
        &Ball { radius: 6.0 },
        &shape.transform,
        &[EntityFilter::Creatures, EntityFilter::not_dead()],
        Some(actor),
    )
    .into_iter()
    .filter(|other| *other != first && *other != actor)
    // At war: either side hostile to the other; never an ally or a creature that has
    // surrendered
    .filter(|other| systems::factions::mutual_attitude(world, actor, *other) == Attitude::Hostile)
    .filter(|other| {
        systems::geometry::distance_between_entities(world, first, *other)
            .is_some_and(|distance| distance <= Length::new::<foot>(5.0 + 0.1))
    })
    .filter_map(|other| {
        systems::geometry::distance_between_entities(world, actor, other)
            .map(|distance| (distance, other))
    })
    .collect();
    near.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    for (_, second) in near {
        let cleave = ActionData::new(
            action.actor.clone(),
            cleave(),
            action.context.without_spell(),
            ResourceAmountMap::new(),
            vec![TargetInstance::entity(EntityIdentifier::from_world(
                &engine_state.world,
                second,
            ))],
        );
        // Out of reach, or a creature it can't attack: the next nearest
        if engine_state.validate_follow_up(&cleave).is_err() {
            continue;
        }
        if !engine_state.use_once_per_turn(actor, "mastery.cleave") {
            return;
        }
        // Made once the hit's own action is over: one action runs at a time
        let _ = engine_state
            .world
            .insert_one(actor, PendingCleave(cleave, *event));
        return;
    }
}

/// The Cleave attack the engine makes once the creature's current action is over, and the
/// event of the hit it follows
pub struct PendingCleave(ActionData, EventId);

/// After the creature's action is over, the Cleave attack its hit readied, if it still stands
pub fn after_action(engine_state: &mut EngineState, entity: Entity) {
    let Ok(PendingCleave(cleave, hit)) = engine_state.world.remove_one::<PendingCleave>(entity)
    else {
        return;
    };
    if engine_state.validate_follow_up(&cleave).is_err() {
        return;
    }
    let scope = engine_state.scope_id_for_entity(entity);
    engine_state.process_event_scoped(
        scope,
        Event::new(EventKind::ActionRequested { action: cleave }).with_parent(Some(&hit)),
    );
}

/// "you can push the creature up to 10 feet straight away from yourself if it is Large or
/// smaller": the full 10 feet
pub fn push(engine_state: &mut EngineState, target: Entity, action: &ActionData) {
    let too_big = engine_state
        .world
        .get::<&CreatureSize>(target)
        .is_ok_and(|size| *size > CreatureSize::Large);
    if too_big {
        return;
    }
    let template = DisplacementTemplate::Push {
        distance: Length::new::<foot>(10.0),
    };
    if let Some(Displacement::Push { trajectory }) =
        template.instantiate(engine_state, action, target)
    {
        systems::helpers::get_component_mut::<ActivityState>(&mut engine_state.world, target)
            .set_displaced(trajectory, false);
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
    event: &EventId,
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
        // A hit on one of Mirror Image's duplicates is no miss of the target
        if mastery == WeaponMastery::Graze && !resolution.is_diverted() {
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
        WeaponMastery::Push if is_push_attack(&action.action_id) => {
            push(engine_state, target, action)
        }
        WeaponMastery::Cleave
            if action.context.is_melee_attack() && action.action_id != cleave() =>
        {
            cleave_after_hit(engine_state, action, target, event)
        }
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
    // Part of a melee attack, so whoever means to spare the target does
    let (taken, new_life_state) =
        systems::health::damage_of_blow(engine_state, target, &mut roll, None, None, Some(actor));
    systems::health::announce_damage(engine_state, target, roll, taken, new_life_state);
}
