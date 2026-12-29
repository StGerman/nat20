//! A Paladin's Channel Divinity (SRD 5.2.1), where it needs more than a registry file.
//!
//! - Divine Sense: "For the next 10 minutes or until you have the Incapacitated condition, you
//!   know the location of any creature of those types within 60 feet of yourself". Its effect
//!   has no rule of its own; it ends here ([`end_sense`]).
//! - Sacred Weapon: "When you take the Attack action, you can expend one use of your Channel
//!   Divinity to imbue one Melee weapon that you are holding with positive energy. For 10
//!   minutes or until you use this feature again, you add your Charisma modifier to attack rolls
//!   you make with that weapon (minimum bonus of +1), and each time you hit with it, you cause
//!   it to deal its normal damage type or Radiant damage. ... This effect also ends if you
//!   aren't carrying the weapon."
//!
//! Sacred Weapon is part of the Attack action, so it takes no action of its own: in a fight the
//! creature's Action is owed to an attack once the weapon is imbued
//! ([`systems::weapon_change::owe_attack`]). The damage type is chosen for the Paladin, as Pact
//! of the Blade's is: the one the target minds most. The weapon is the main hand's first, and
//! one put away keeps the effect: "carrying" is not "holding".

use hecs::{Entity, World};

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::{action::ActionContext, targeting::TargetInstance},
        d20::D20Check,
        damage::{DamageRoll, DamageType},
        effects::{effect::EffectInstance, effect_manager::EffectManager},
        id::{ActionId, EffectId, ItemId},
        items::equipment::{loadout::Loadout, slots::EquipmentSlot},
        modifier::{Modifiable, ModifierSource},
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    systems,
};

fn divine_sense() -> EffectId {
    EffectId::new("nat20_core", "effect.paladin.divine_sense")
}

fn sacred_weapon() -> EffectId {
    EffectId::new("nat20_core", "effect.paladin.devotion.sacred_weapon")
}

fn imbue() -> ActionId {
    ActionId::new("nat20_core", "action.paladin.devotion.sacred_weapon")
}

// -- Sacred Weapon --

/// The Melee weapon in hand that `effect_id` imbues when it is Sacred Weapon, the main hand's
/// first; `None` for any other effect
pub fn imbued(loadout: &Loadout, effect_id: &EffectId) -> Option<ItemId> {
    if *effect_id != sacred_weapon() {
        return None;
    }
    [EquipmentSlot::MeleeMainHand, EquipmentSlot::MeleeOffHand]
        .iter()
        .find_map(|slot| loadout.weapon_in_hand(slot))
        .map(|weapon| weapon.item().id.clone())
}

/// Why the creature can't imbue a weapon now, if it can't: it holds no Melee weapon, or in a
/// fight it has no attack left to make with the Attack action
pub fn refusal(engine_state: &EngineState, entity: Entity) -> Option<&'static str> {
    let world = &engine_state.world;
    if imbued(&systems::loadout::loadout(world, entity), &sacred_weapon()).is_none() {
        return Some("You hold no Melee weapon");
    }
    (systems::combat::is_in_combat(engine_state, entity)
        && !systems::weapon_change::can_attack(world, entity))
    .then_some("Sacred Weapon comes with the Attack action, and you have no attack left to make")
}

/// The Action goes to the attack the weapon was imbued for
pub fn begin(engine_state: &mut EngineState, action: &ActionData) {
    let actor = action.actor.id();
    if action.action_id == imbue() && systems::combat::is_in_combat(engine_state, actor) {
        systems::weapon_change::owe_attack(&mut engine_state.world, actor);
    }
}

/// Whether an attack in `context` is made with the imbued weapon
fn with_imbued(world: &World, entity: Entity, context: &ActionContext) -> bool {
    context.is_weapon_attack()
        && context.equipped_slot().is_some_and(|slot| {
            systems::effects::effects(world, entity)
                .values()
                .filter(|instance| instance.effect_id == sacred_weapon())
                .filter_map(|instance| instance.item.as_ref())
                // One of a pair of maces is imbued, not both
                .any(|item| {
                    systems::enchanted_items::slot_of(world, entity, item).as_ref() == Some(slot)
                })
        })
}

/// Sacred Weapon's Charisma on the attack roll, +1 at the least
pub fn attack_roll(world: &World, entity: Entity, context: &ActionContext, roll: &mut D20Check) {
    if !with_imbued(world, entity, context) {
        return;
    }
    let charisma = systems::helpers::get_component::<AbilityScoreMap>(world, entity)
        .ability_modifier(&Ability::Charisma)
        .total();
    roll.add_modifier(ModifierSource::Effect(sacred_weapon()), charisma.max(1));
}

/// Before the damage is rolled: the weapon's own type or Radiant, whichever the target minds most
pub fn pre_damage_roll(engine_state: &EngineState, roll: &mut DamageRoll, action: &ActionData) {
    let world = &engine_state.world;
    if with_imbued(world, action.actor.id(), &action.context)
        && let Some(TargetInstance::Entity { entity: target, .. }) = action.targets.first()
        && let Some(component) = roll.components.first_mut()
    {
        component.damage_type = systems::damage::most_minded(
            world,
            target.id(),
            component.damage_type,
            &[DamageType::Radiant],
        );
    }
}

/// Whether the effect stays on a weapon put away: Sacred Weapon ends only when it isn't carried
pub fn outlasts_the_hand(effect_id: &EffectId) -> bool {
    *effect_id == sacred_weapon()
}

fn carries(world: &World, entity: Entity, item: &ItemId) -> bool {
    systems::enchanted_items::slot_of(world, entity, item).is_some()
        || systems::inventory::item_count(world, entity, item) > 0
}

// -- The ends --

fn end_where(
    engine_state: &mut EngineState,
    effect: &EffectId,
    over: impl Fn(&World, Entity, &EffectInstance) -> bool,
) {
    let world = &engine_state.world;
    let ended: Vec<_> = world
        .query::<(Entity, &EffectManager)>()
        .iter()
        .flat_map(|(entity, manager)| manager.iter().map(move |(id, laid)| (entity, *id, laid)))
        .filter(|(entity, _, laid)| laid.effect_id == *effect && over(world, *entity, laid))
        .map(|(entity, id, _)| (entity, id))
        .collect();
    for (entity, id) in ended {
        systems::effects::remove_effect(engine_state, entity, &id);
    }
}

/// Divine Sense ends on an Incapacitated creature
pub fn end_sense(engine_state: &mut EngineState) {
    let incapacitated = EffectId::new("nat20_core", "effect.condition.incapacitated");
    end_where(engine_state, &divine_sense(), |world, entity, _| {
        systems::effects::effects(world, entity)
            .values()
            .any(|effect| effect.effect_id == incapacitated)
    });
}

/// Sacred Weapon ends on a creature that no longer carries the weapon
pub fn end_uncarried(engine_state: &mut EngineState) {
    end_where(engine_state, &sacred_weapon(), |world, entity, laid| {
        laid.item
            .as_ref()
            .is_none_or(|item| !carries(world, entity, item))
    });
}

/// Before what is in `slot` leaves the creature (dropped or taken, not put away): the effect goes
/// with the weapon it lies on, also when the creature carries another of the kind. Core knows an
/// item by its kind alone, so of two in the pack the one drawn is the imbued one.
pub fn leaves_the_hand(engine_state: &mut EngineState, holder: Entity, slot: &EquipmentSlot) {
    end_where(engine_state, &sacred_weapon(), |world, entity, laid| {
        entity == holder
            && laid.item.as_ref().is_some_and(|item| {
                systems::enchanted_items::slot_of(world, entity, item).as_ref() == Some(slot)
            })
    });
}

/// After any event. An item that has just left its slot is on its way to the pack, so a change
/// of equipment doesn't yet say what is carried.
pub fn on_event(engine_state: &mut EngineState, event: &Event) {
    end_sense(engine_state);
    if !matches!(event.kind, EventKind::EquipmentChanged { .. }) {
        end_uncarried(engine_state);
    }
}
