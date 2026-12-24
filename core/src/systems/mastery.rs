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
//! Graze, Push, Sap, Slow, Topple and Vex follow an attack's result here. A hit with Cleave
//! leaves a charge for `action.cleave`, once a turn, against a second creature within 5 feet
//! of the first. Nick takes the Bonus Action off the Light property's extra attack; that attack
//! is once a turn already.

use hecs::{Entity, World};
use uom::si::{f32::Length, length::foot};

use crate::{
    components::{
        ability::AbilityScoreMap,
        actions::action::{
            ActionConditionResolution, ActionContext, ActionResult, ActionResultComponent,
        },
        activity::ActivityState,
        d20::D20CheckDC,
        damage::DamageRoll,
        effects::effect::{EffectEntiyReference, EffectInstanceTemplate, EffectLifetimeTemplate},
        id::{ActionId, EffectId, ItemId, ResourceId},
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
        resource::{
            ResourceBudget, ResourceBudgetKind, ResourceMap, ResourceMergeOperation,
            ResourceMergePolicy,
        },
        saving_throw::SavingThrowKind,
        scratchpad::Scratchpad,
        species::CreatureSize,
        time::{TimeDuration, TurnBoundary},
    },
    engine::{action_prompt::ActionData, engine_state::EngineState},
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

/// The charge a hit with Cleave leaves for its attack, once a turn
pub fn cleave_charge() -> ResourceId {
    ResourceId::new("nat20_core", "resource.weapon_mastery.cleave")
}

pub fn bonus_action() -> ResourceId {
    ResourceId::new("nat20_core", "resource.bonus_action")
}

/// The scratchpad key of the creature the Cleave hit
const CLEAVE_FIRST: &str = "mastery.cleave.first";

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

/// Whether the creature uses `property` with the weapon in `slot`
fn uses_in(
    world: &World,
    entity: Entity,
    loadout: &Loadout,
    slot: &EquipmentSlot,
    property: WeaponMastery,
) -> bool {
    let Some(id) = loadout.item_in_slot(slot) else {
        return false;
    };
    base_weapon(id).and_then(|weapon| weapon.mastery()) == Some(property)
        && mastered(world, entity).contains(id)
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

/// Whether `action.cleave` is offered in `context`: a melee attack with a weapon whose Cleave
/// the creature uses
pub fn cleaves(world: &World, entity: Entity, loadout: &Loadout, context: &ActionContext) -> bool {
    if !context.is_weapon_attack() || !context.is_melee_attack() {
        return false;
    }
    context
        .equipped_slot()
        .is_some_and(|slot| uses_in(world, entity, loadout, slot, WeaponMastery::Cleave))
}

/// Why `target` can't take the Cleave attack: it is the creature the Cleave hit, or more than 5
/// feet from it. None for any other action.
pub fn refused_cleave_target(
    engine_state: &EngineState,
    actor: Entity,
    action_id: &ActionId,
    target: Entity,
) -> Option<String> {
    if *action_id != cleave() {
        return None;
    }
    let world = &engine_state.world;
    let first = systems::helpers::get_component::<Scratchpad>(world, actor)
        .get::<String>(CLEAVE_FIRST)
        .and_then(|bits| bits.parse::<u64>().ok())
        .and_then(Entity::from_bits);
    let Some(first) = first else {
        return Some("Cleave follows a hit with the weapon".to_string());
    };
    if first == target {
        return Some("Cleave strikes a second creature, not the one it hit".to_string());
    }
    let near = systems::geometry::distance_between_entities(world, first, target)
        .is_some_and(|distance| distance <= Length::new::<foot>(5.0 + 0.1));
    if !near {
        return Some("Cleave strikes a creature within 5 feet of the one it hit".to_string());
    }
    None
}

/// The Cleave attack's damage: the weapon's, without a positive ability modifier
pub fn cleave_damage_roll(world: &World, entity: Entity, context: &ActionContext) -> DamageRoll {
    let mut roll = systems::loadout::attack_damage_roll(world, entity, context);
    systems::light::drop_positive_ability_modifier(&mut roll);
    roll
}

/// The Cleave charge lapses at the start of the creature's turn
pub fn on_turn_start(world: &mut World, entity: Entity) {
    systems::helpers::get_component_mut::<ResourceMap>(world, entity).remove(&cleave_charge());
    if let Ok(mut scratchpad) = world.get::<&mut Scratchpad>(entity) {
        scratchpad.remove(CLEAVE_FIRST);
    }
}

/// "If you hit a creature with a melee attack roll using this weapon, you can make a melee
/// attack roll with the weapon against a second creature ... You can make this extra attack
/// only once per turn."
fn cleave_after_hit(engine_state: &mut EngineState, actor: Entity, target: Entity) {
    let resources =
        systems::helpers::get_component_mut::<ResourceMap>(&mut engine_state.world, actor);
    if resources.get(&cleave_charge()).is_some() {
        return;
    }
    let source = ModifierSource::Action(cleave());
    resources
        .add(
            cleave_charge(),
            ResourceBudgetKind::Flat(ResourceBudget::with_max_uses(1, source).unwrap()),
            &ResourceMergePolicy {
                current_uses: ResourceMergeOperation::Add,
                max_uses: ResourceMergeOperation::Add,
            },
        )
        .expect("the Cleave charge is a flat resource");
    systems::helpers::get_component_mut::<Scratchpad>(&mut engine_state.world, actor)
        .insert(CLEAVE_FIRST.to_string(), target.to_bits().get().to_string());
}

/// "you can push the creature up to 10 feet straight away from yourself if it is Large or
/// smaller": the full 10 feet
fn push(engine_state: &mut EngineState, target: Entity, action: &ActionData) {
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
            .set_displaced(trajectory);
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
        WeaponMastery::Push => push(engine_state, target, action),
        WeaponMastery::Cleave
            if action.context.is_melee_attack() && action.action_id != cleave() =>
        {
            cleave_after_hit(engine_state, actor, target)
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
    let (taken, new_life_state) =
        systems::health::damage(engine_state, target, &mut roll, None, None);
    systems::health::announce_damage(engine_state, target, roll, taken, new_life_state);
}
