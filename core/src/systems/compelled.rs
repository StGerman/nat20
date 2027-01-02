//! A compelled creature (nat20-table decision 0157): an effect with a
//! [`CompelledDefinition`] hands the creature's decisions on its own turn to the side of whoever
//! laid the effect.
//!
//! The turn stays a turn: whoever drives it sends the same moves and actions an owner would, and
//! ends it. What the effect doesn't allow is refused. Nothing here plays the turn, except that
//! the AI of a driver with no player ([`decide`]) follows the order as far as it can.
//!
//! # The kinds that last
//!
//! A `resisted` effect holds from turn to turn: a possession, the lycanthropes' curse, Suggestion
//! and Dominate Person. It differs from the SRD in what decision 0157 asks for:
//!
//! - Each of the creature's turns opens with a save against it, the one it was laid with
//!   ([`resist`]). Until it is made the creature can do nothing else, and the decision is its
//!   own. A success ends the effect and the whole turn is its own; a failure leaves the turn to
//!   the driver. The SRD gives the ones above no save on a turn.
//! - Damage calls for the save at once ([`on_damage`]). The SRD gives that to Dominate Person.
//! - It ends when its creature drops to 0 Hit Points, and when the fight ends
//!   ([`on_combat_end`]). An ending of its source's own comes besides: a possession's when the
//!   possessor is dead or gone ([`end_orphaned`]), a spell's with its Concentration, and
//!   Suggestion's when the caster's side damages the creature ([`systems::charmed::on_damage`])
//!   or the course is run, for which whoever knows calls [`release`].
//! - The driver uses the creature's own sheet: it walks, attacks with weapon or fist and does
//!   what is free to do every turn ([`OwnSheet`]). A Possession's ghost has its own statistics in
//!   the SRD, and a lycanthrope its stat block.
//! - The curse keeps the creature its own sheet as it stands it up at 10 Hit Points, once a
//!   fight ([`rise`]).
//!
//! # Command
//!
//! Command (SRD 5.2.1) holds for one turn, and the save at the word is the only one. Its five
//! words are five effects, and the caster's own word is a sixth:
//!
//! - Approach: "The target moves toward you by the shortest and most direct route, ending its
//!   turn if it moves within 5 feet of you". A walk that leaves that route is refused, one that
//!   follows it is cut at 5 feet, and from there no walk is left.
//! - Drop: "The target drops whatever it is holding and then ends its turn". Every weapon in its
//!   hands falls at its feet, of the melee and the ranged set alike, since the engine keeps both
//!   at hand. A Shield is strapped on and stays, and so does a part of its body.
//! - Flee: "The target spends its turn moving away from you by the fastest available means". A
//!   walk that comes nearer at any point is refused; Dash is open to it, as an action or as the
//!   Bonus Action a feature makes of it. A Dash that spends a limited use is not.
//! - Grovel: "The target has the Prone condition and then ends its turn".
//! - Halt: "On its turn, the target doesn't move and takes no action or Bonus Action".
//!
//! - A word of the caster's own (nat20-table decision 0188), which the SRD doesn't offer. It is
//!   said with the cast ([`may_say`]) and kept on the effect. On its turn the creature walks where
//!   its driver takes it and does what is free to do every turn, but for what harms: whoever reads
//!   the word is the judge of what it asks. One that can't be followed is let go ([`release`]),
//!   and what is left of the turn is the creature's own. An AI, which doesn't read it, has the
//!   creature stand still.
//!
//! The five words' "ends its turn" leaves the driver nothing but ending it. A creature that is Prone
//! under a word that doesn't move it stays down at the start of its turn.
//!
//! Out of a fight there are no turns to drive.

use std::ops::RangeInclusive;

use hecs::{Entity, World};
use parry3d::na::{Point3, Vector3};
use tracing::error;
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

use crate::{
    components::{
        actions::{
            action::{Action, ActionCondition, ActionContext, ActionKind, ActionPayloadComponent},
            action_builder::ActionBuilder,
        },
        activity::Activity,
        effects::{
            compelled::{
                CompelledDefinition, CompelledKind, CompelledMovement, CompulsionEnd, OwnSheet,
            },
            effect::{
                EffectInstance, EffectInstanceId, EffectInstanceTemplate, EffectLifetime,
                EffectLifetimeTemplate,
            },
            effect_manager::EffectManager,
        },
        health::{hit_points::HitPoints, life_state::LifeState},
        id::{ActionId, ActionVariantId, EffectId, EntityIdentifier, ResourceId},
        items::equipment::{loadout::Loadout, slots::EquipmentSlot},
        resource::{RechargeRule, ResourceAmountMap},
        scratchpad::Scratchpad,
    },
    engine::{
        engine_state::EngineState,
        event::{Event, EventKind},
        geometry::WorldPath,
    },
    registry::registry::{EffectsRegistry, ResourcesRegistry},
    systems::{
        self, frightened,
        movement::{MovementError, PathResult},
    },
};

/// How near the creature comes to whoever told it to approach
const APPROACH_FEET: f32 = 5.0;

/// How far off the shortest route a walk may stray: what a stop on a free spot beside it takes
const ROUTE_WIDTH: f32 = 0.5; // [m]

/// The shortest walk worth making, or counted as going away
const LEAST_STEP: f32 = 0.1; // [m]

/// How many directions the AI looks in for the way to flee
const FLIGHT_DIRECTIONS: usize = 16;

/// A Suggestion is "described in no more than 25 words"
pub(crate) const MOST_WORDS: usize = 25;

/// The effect that has a hold on a creature, and who laid it
#[derive(Debug, Clone, PartialEq)]
pub struct Compelled {
    pub instance: EffectInstanceId,
    pub effect: EffectId,
    pub definition: CompelledDefinition,
    /// Who laid it, if they are still in the world
    pub by: Option<Entity>,
    /// The course it was told to follow, if it was told one ([`set_words`])
    pub words: Option<String>,
}

impl Compelled {
    fn of(world: &World, instance: &EffectInstance) -> Option<Self> {
        Some(Self {
            definition: instance.effect().compelled.clone()?,
            instance: instance.instance_id,
            effect: instance.effect_id.clone(),
            by: instance.applier(world),
            words: instance.words.clone(),
        })
    }

    /// The mark, in the turn it is made, of the save against this effect
    fn resist_mark(&self) -> String {
        format!("compelled.resist.{}", self.instance)
    }
}

/// What compels the creature, on its turn or not. Of two, the one laid last holds it
pub fn compelled(world: &World, entity: Entity) -> Option<Compelled> {
    systems::effects::effects(world, entity)
        .values()
        .filter_map(|instance| Compelled::of(world, instance))
        .last()
}

/// What compels the creature, if this is its turn in a fight
fn on_its_turn(engine_state: &EngineState, entity: Entity) -> Option<Compelled> {
    let encounter = engine_state.encounter_for_entity(entity)?;
    (encounter.current_entity() == entity)
        .then(|| compelled(&engine_state.world, entity))
        .flatten()
}

/// What the creature has still to resist before anything else on this turn
pub fn owes_resist(engine_state: &EngineState, entity: Entity) -> Option<Compelled> {
    on_its_turn(engine_state, entity).filter(|compelled| {
        compelled.definition.resisted
            && !engine_state.used_this_turn(entity, &compelled.resist_mark())
    })
}

/// What drives the creature now: it is compelled, this is its turn, and it has not resisted
pub fn driven(engine_state: &EngineState, entity: Entity) -> Option<Compelled> {
    if owes_resist(engine_state, entity).is_some() {
        return None;
    }
    on_its_turn(engine_state, entity)
}

/// Whether the turn is not the creature's own, or not yet
pub fn holds(engine_state: &EngineState, entity: Entity) -> bool {
    on_its_turn(engine_state, entity).is_some()
}

/// Whose decisions the creature follows now: whoever compels it on a turn it is driven, itself
/// otherwise, and also when they are gone
pub fn decided_by(engine_state: &EngineState, entity: Entity) -> Entity {
    driven(engine_state, entity)
        .and_then(|compelled| compelled.by)
        .unwrap_or(entity)
}

/// Whether the creature is driven under an effect that doesn't let it move at all
pub fn held_in_place(engine_state: &EngineState, entity: Entity) -> bool {
    driven(engine_state, entity)
        .is_some_and(|compelled| compelled.definition.movement == CompelledMovement::None)
}

// -- Holding on and letting go --

/// The save that opens a compelled creature's turn. With no save to repeat the effect holds
pub fn resist(engine_state: &mut EngineState, entity: Entity) {
    let Some(owed) = owes_resist(engine_state, entity) else {
        return;
    };
    let mark = owed.resist_mark();
    let Some(dc) = systems::effects::save_laid_with(&engine_state.world, entity, &owed.instance)
    else {
        engine_state.use_once_per_turn(entity, &mark);
        return;
    };
    systems::effects::save_to_end_then(
        engine_state,
        entity,
        &owed.instance,
        &dc,
        EffectLifetime::Permanent,
        None,
        // Marked once it is settled: a reaction to the roll is still the creature's own
        move |engine_state| {
            engine_state.use_once_per_turn(entity, &mark);
        },
    );
}

/// The effects on the creature `matching`, oldest first
fn instances(
    world: &World,
    entity: Entity,
    matching: impl Fn(&EffectInstance) -> bool,
) -> Vec<EffectInstanceId> {
    systems::effects::effects(world, entity)
        .iter()
        .filter(|(_, instance)| matching(instance))
        .map(|(id, _)| *id)
        .collect()
}

fn is_resisted(instance: &EffectInstance) -> bool {
    let compelled = &instance.effect().compelled;
    compelled
        .as_ref()
        .is_some_and(|compelled| compelled.resisted)
}

/// Ends the creature's effects `ids` and says why in the log, if they compel it
pub(crate) fn end(
    engine_state: &mut EngineState,
    entity: Entity,
    ids: &[EffectInstanceId],
    reason: CompulsionEnd,
) {
    if ids.is_empty() {
        return;
    }
    {
        let effects = systems::effects::effects_mut(&mut engine_state.world, entity);
        for id in ids {
            if let Some(instance) = effects.get_mut(id) {
                instance.compulsion_end = Some(reason);
            }
        }
    }
    systems::effects::remove_effects(engine_state, entity, ids);
}

/// Logs the end of an effect just removed from the creature, if it compelled it
pub(crate) fn log_end(engine_state: &mut EngineState, entity: Entity, ended: &EffectInstance) {
    if ended.effect().compelled.is_none() {
        return;
    }
    let world = &engine_state.world;
    let by = ended
        .applier(world)
        .map(|by| EntityIdentifier::from_world(world, by));
    let event = Event::new(EventKind::CompulsionEnded {
        entity: EntityIdentifier::from_world(world, entity),
        effect: ended.effect_id.clone(),
        by,
        reason: ended.compulsion_end.unwrap_or(CompulsionEnd::RanOut),
    });
    engine_state.process_event(event);
}

/// Lets go of the creature: ends every effect that holds it from turn to turn, and a word of the
/// caster's own. For an ending core doesn't see, such as a suggested course that has been run, or
/// a word that can't be followed, too
pub fn release(engine_state: &mut EngineState, entity: Entity, reason: CompulsionEnd) {
    let held = instances(&engine_state.world, entity, |instance| {
        let compelled = &instance.effect().compelled;
        compelled
            .as_ref()
            .is_some_and(|compelled| compelled.resisted || is_own_word(compelled))
    });
    end(engine_state, entity, &held, reason);
}

/// Damage the creature has just taken: another save against each effect that holds it, or the
/// end of them all at 0 Hit Points
pub fn on_damage(engine_state: &mut EngineState, entity: Entity) {
    let down = engine_state
        .world
        .get::<&HitPoints>(entity)
        .is_ok_and(|hit_points| hit_points.current() == 0);
    if down {
        release(engine_state, entity, CompulsionEnd::ZeroHitPoints);
        return;
    }
    for id in instances(&engine_state.world, entity, is_resisted) {
        systems::effects::repeat_save(engine_state, entity, &id, EffectLifetime::Permanent, None);
    }
}

/// Ends every possession whose possessor is dead or gone: there is nothing left in the body
pub fn end_orphaned(engine_state: &mut EngineState) {
    let world = &engine_state.world;
    let is_gone = |possessor: Option<Entity>| {
        possessor.is_none_or(|possessor| {
            world
                .get::<&LifeState>(possessor)
                .is_ok_and(|state| *state == LifeState::Dead)
        })
    };
    let orphaned: Vec<(Entity, Vec<EffectInstanceId>)> = world
        .query::<(Entity, &EffectManager)>()
        .iter()
        .map(|(entity, _)| {
            let orphaned = instances(world, entity, |instance| {
                let compelled = &instance.effect().compelled;
                compelled
                    .as_ref()
                    .is_some_and(|compelled| compelled.kind == CompelledKind::Possession)
                    && is_gone(instance.applier(world))
            });
            (entity, orphaned)
        })
        .collect();
    for (entity, ids) in orphaned {
        end(engine_state, entity, &ids, CompulsionEnd::SourceGone);
    }
}

/// The fight is over for the creature: nothing that holds it, and no curse, outlasts it
pub fn on_combat_end(engine_state: &mut EngineState, entity: Entity) {
    if !engine_state.world.contains(entity) {
        return;
    }
    let ended = instances(&engine_state.world, entity, |instance| {
        is_resisted(instance) || instance.effect().curse.is_some()
    });
    end(engine_state, entity, &ended, CompulsionEnd::FightOver);
}

/// A cursed creature damage has just left at 0 Hit Points in a fight stands up under its curse's
/// effect, once a fight. Whether it did
pub fn rise(engine_state: &mut EngineState, entity: Entity) -> bool {
    let world = &engine_state.world;
    let Some(encounter) = engine_state.encounter_for_entity(entity) else {
        return false;
    };
    let fight = encounter.id().to_string();
    let rose = world
        .get::<&Scratchpad>(entity)
        .is_ok_and(|scratchpad| scratchpad.get::<String>(ROSE) == Some(&fight));
    let down = world
        .get::<&HitPoints>(entity)
        .is_ok_and(|hit_points| hit_points.current() == 0);
    if rose || !down {
        return false;
    }
    let cursed = systems::effects::effects(world, entity)
        .values()
        .find_map(|instance| {
            let curse = instance.effect().curse.clone()?;
            Some((curse, instance.applier(world)?, instance.clone()))
        });
    let Some((curse, by, instance)) = cursed else {
        return false;
    };

    if let Ok(mut scratchpad) = engine_state.world.get::<&mut Scratchpad>(entity) {
        scratchpad.insert(ROSE.to_string(), fight);
    }
    if let Ok(mut hit_points) = engine_state.world.get::<&mut HitPoints>(entity) {
        hit_points.restore(curse.hit_points);
    }
    systems::effects::add_effect_template(
        engine_state,
        by,
        entity,
        instance.source,
        &EffectInstanceTemplate {
            effect_id: curse.rises_under,
            lifetime: EffectLifetimeTemplate::Permanent,
            end_condition: None,
            grapple: None,
        },
        None,
        instance.action_resolution,
    );
    true
}

/// The fight the creature's curse last stood it up in
const ROSE: &str = "compelled.rose";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WordsError {
    /// Nothing it was told holds the creature from turn to turn
    NotTold,
    /// "described in no more than 25 words"
    TooManyWords(usize),
    /// "a one-word command". How many these are
    NotOneWord(usize),
}

/// One turn under a word that is the caster's own, and not one of Command's five
fn is_own_word(compelled: &CompelledDefinition) -> bool {
    compelled.kind == CompelledKind::Word && !compelled.resisted && compelled.own_sheet.is_some()
}

/// How many words hold a creature under the effect, if any do
fn takes_words(compelled: &CompelledDefinition) -> Option<RangeInclusive<usize>> {
    if is_own_word(compelled) {
        return Some(1..=1);
    }
    (compelled.kind == CompelledKind::Word && compelled.resisted).then_some(0..=MOST_WORDS)
}

/// Whether these `words` hold a creature under the effect
fn fit(compelled: Option<&CompelledDefinition>, words: &str) -> Result<(), WordsError> {
    let takes = compelled.and_then(takes_words).ok_or(WordsError::NotTold)?;
    let count = words.split_whitespace().count();
    if takes.contains(&count) {
        Ok(())
    } else if *takes.end() == 1 {
        Err(WordsError::NotOneWord(count))
    } else {
        Err(WordsError::TooManyWords(count))
    }
}

/// Whether the action can be taken with these words, or with none. A word of the caster's own is
/// said with the cast; the course of a Suggestion can also come after it ([`set_words`])
pub fn may_say(
    action: &ActionId,
    variant: Option<&ActionVariantId>,
    words: Option<&str>,
) -> Result<(), WordsError> {
    let lays = systems::actions::get_action(action).and_then(|action| {
        let phases = action.kind.phases(variant);
        let mut components = phases.iter().flat_map(|phase| phase.payload.components());
        components.find_map(|component| match component {
            ActionPayloadComponent::Effect(template) => EffectsRegistry::get(&template.effect_id)?
                .compelled
                .as_ref(),
            _ => None,
        })
    });
    match words {
        Some(words) => fit(lays, words),
        None if lays.is_some_and(is_own_word) => Err(WordsError::NotOneWord(0)),
        None => Ok(()),
    }
}

/// Keeps the course the creature was told to follow on the effect that holds it to it
pub fn set_words(world: &mut World, entity: Entity, words: &str) -> Result<(), WordsError> {
    let told = compelled(world, entity);
    fit(told.as_ref().map(|told| &told.definition), words)?;
    if let Some(told) = told {
        keep_words(world, entity, &told.instance, words);
    }
    Ok(())
}

/// Keeps what was said with the action on the effect it has just laid
pub(crate) fn keep_words(
    world: &mut World,
    entity: Entity,
    instance: &EffectInstanceId,
    words: &str,
) {
    if let Some(instance) = systems::effects::effects_mut(world, entity).get_mut(instance) {
        instance.words = Some(words.trim().to_string());
    }
}

// -- Actions --

/// The save that opens a turn under an effect that lasts
pub fn resist_action() -> ActionId {
    ActionId::new("nat20_core", "action.compelled.resist")
}

/// Command's Drop
pub fn drop_action() -> ActionId {
    ActionId::new("nat20_core", "action.compelled.drop")
}

/// Command's Grovel
pub fn grovel_action() -> ActionId {
    ActionId::new("nat20_core", "action.compelled.grovel")
}

/// Whether `action` is how a creature answers what compels it: a save or an obedience, and no
/// action it takes
pub fn is_answer(action: &ActionId) -> bool {
    [resist_action(), drop_action(), grovel_action()].contains(action)
}

fn prone() -> EffectId {
    EffectId::new("nat20_core", "effect.condition.prone")
}

/// Why a compelled creature can't take the action now, if it can't
pub fn refuses_action(
    engine_state: &EngineState,
    entity: Entity,
    action: &ActionId,
    context: &ActionContext,
    cost: &ResourceAmountMap,
) -> Option<String> {
    let reaction = cost.contains_key(&resource("reaction"));
    if owes_resist(engine_state, entity).is_some() {
        return (*action != resist_action() && !reaction)
            .then(|| "a compelled creature resists before anything else".to_string());
    }
    if *action == resist_action() {
        return Some("there is nothing to resist now".to_string());
    }
    if *action == drop_action() && held_weapons(&engine_state.world, entity).is_empty() {
        return Some("there is nothing in its hands".to_string());
    }
    if *action == grovel_action()
        && (systems::effects::has_effect(engine_state, entity, &prone())
            || systems::effects::is_immune(&engine_state.world, entity, &prone()))
    {
        return Some("it is as low as it goes".to_string());
    }
    let definition = driven(engine_state, entity)?.definition;
    let allowed = definition.actions.contains(action)
        || match definition.own_sheet {
            None => reaction,
            Some(own) => {
                is_free_every_turn(action, context, cost) && !is_barred(own, action, context)
            }
        };
    (!allowed).then(|| "a compelled creature does only what it is compelled to".to_string())
}

/// Why a compelled creature can't spend its action on a check of its own choice
/// ([`systems::d20::check_as_action`]), if it can't
pub fn refuses_check(engine_state: &EngineState, entity: Entity) -> Option<String> {
    if owes_resist(engine_state, entity).is_some() {
        return Some("a compelled creature resists before anything else".to_string());
    }
    driven(engine_state, entity)
        .map(|_| "a compelled creature does only what it is compelled to".to_string())
}

fn resource(name: &str) -> ResourceId {
    ResourceId::new("nat20_core", format!("resource.{name}"))
}

/// Uses that come and go within a turn, though nothing recharges them
const OF_THE_TURN: [&str; 3] = [
    "resource.extra_attack",
    "resource.light_attack.",
    "resource.weapon_mastery",
];

/// Whether the action leaves the creature with all it had before the turn: it spends no spell
/// slot, limited use, charge or cooldown, and nothing it carries, and takes nothing up
fn is_free_every_turn(
    action: &ActionId,
    context: &ActionContext,
    cost: &ResourceAmountMap,
) -> bool {
    let spends_nothing = systems::actions::get_action(action).is_some_and(|action| {
        action.cooldown.is_none() && action.item_charges.is_none() && action.item_uses.is_none()
    });
    spends_nothing
        && context.carried_item().is_none()
        && cost.keys().all(|spent| {
            let of_the_turn = OF_THE_TURN
                .iter()
                .any(|prefix| spent.id().starts_with(prefix));
            of_the_turn
                || *spent != resource("object_interaction")
                    && ResourcesRegistry::get(spent)
                        .is_some_and(|resource| resource.recharge == RechargeRule::Turn)
        })
}

/// Whether the action harms, under an effect that leaves the creature none that does
fn is_barred(own: OwnSheet, action: &ActionId, context: &ActionContext) -> bool {
    own == OwnSheet::NoAttacks && can_harm(action, context)
}

/// Whether the action harms in any of its variants
pub(crate) fn can_harm(action: &ActionId, context: &ActionContext) -> bool {
    in_some_variant(action, |action, variant| {
        systems::charmed::harms(action, variant, context)
    })
}

/// Whether the action has somebody make a saving throw in any of its variants, a stat block's web
/// or glare that deals no damage included
pub(crate) fn forces_a_save(action: &ActionId) -> bool {
    in_some_variant(action, |action, variant| {
        action
            .kind
            .phases(variant)
            .iter()
            .any(|phase| matches!(phase.condition, ActionCondition::SavingThrow(_)))
    })
}

fn in_some_variant(
    action: &ActionId,
    is_so: impl Fn(&Action, Option<&ActionVariantId>) -> bool,
) -> bool {
    systems::actions::get_action(action).is_some_and(|action| {
        let variants: &[_] = match &action.kind {
            ActionKind::Variant { variants, .. } => variants,
            ActionKind::Standard { .. } | ActionKind::Reaction { .. } => &[],
        };
        is_so(action, None) || variants.iter().any(|variant| is_so(action, Some(variant)))
    })
}

/// The weapons in the creature's hands, by the slot each is in
fn held_weapons(world: &World, entity: Entity) -> Vec<EquipmentSlot> {
    let Ok(loadout) = world.get::<&Loadout>(entity) else {
        return Vec::new();
    };
    EquipmentSlot::weapon_slots()
        .iter()
        .filter(|slot| {
            loadout
                .weapon_in_hand(slot)
                .is_some_and(|weapon| weapon.is_held())
        })
        .copied()
        .collect()
}

/// Lets go of every weapon in the creature's hands, which fall at its feet
pub fn drop_held(engine_state: &mut EngineState, entity: Entity) {
    for slot in held_weapons(&engine_state.world, entity) {
        let _ = systems::inventory::drop_item(engine_state, entity, &slot.into());
    }
}

// -- Movement --

/// The walk a driven creature makes of `path`: one toward whoever compels it stops as soon as it
/// is within 5 feet of them
pub fn cut_path(engine_state: &EngineState, entity: Entity, path: PathResult) -> PathResult {
    let Some(source) = approached(engine_state, entity) else {
        return path;
    };
    let mut walked = Vec::new();
    for point in frightened::path_points(&path.taken_path) {
        walked.push(point);
        if is_near(engine_state, entity, &point, source) {
            return PathResult {
                full_path: path.full_path,
                taken_path: WorldPath::new(walked),
            };
        }
    }
    path
}

/// Whether a walk along `path` is refused to a driven creature
pub fn refuses_path(engine_state: &EngineState, entity: Entity, path: &WorldPath) -> bool {
    if owes_resist(engine_state, entity).is_some() {
        return true;
    }
    let Some(compelled) = driven(engine_state, entity) else {
        return false;
    };
    if compelled.definition.movement == CompelledMovement::Free {
        return false;
    }
    let world = &engine_state.world;
    let ends = (
        systems::geometry::get_foot_position(world, entity),
        compelled
            .by
            .and_then(|source| systems::geometry::get_foot_position(world, source)),
    );
    let (Some(start), Some(source)) = ends else {
        return true;
    };
    match compelled.definition.movement {
        CompelledMovement::Free => false,
        CompelledMovement::None => true,
        CompelledMovement::TowardSource => {
            path.length.get::<meter>() < LEAST_STEP
                || !follows_route(engine_state, entity, path, &source)
        }
        CompelledMovement::AwayFromSource => !goes_away(path, &start, &source),
    }
}

/// Who a driven creature walks toward, if that is its order
fn approached(engine_state: &EngineState, entity: Entity) -> Option<Entity> {
    let compelled = driven(engine_state, entity)?;
    (compelled.definition.movement == CompelledMovement::TowardSource)
        .then_some(compelled.by)
        .flatten()
}

/// Whether the creature, standing at `point`, would be within 5 feet of `source`
fn is_near(
    engine_state: &EngineState,
    entity: Entity,
    point: &Point3<f32>,
    source: Entity,
) -> bool {
    let world = &engine_state.world;
    let shapes = (
        systems::geometry::get_shape_at_point(world, &engine_state.geometry, entity, point),
        systems::geometry::get_shape(world, source),
    );
    let (Some(shape), Some(other)) = shapes else {
        return false;
    };
    parry3d::query::distance(
        &shape.transform,
        shape.shape.as_ref(),
        &other.transform,
        other.shape.as_ref(),
    )
    .is_ok_and(|distance| distance <= Length::new::<foot>(APPROACH_FEET).get::<meter>())
}

/// Whether every point of `path` lies on the shortest route to `source`
fn follows_route(
    engine_state: &EngineState,
    entity: Entity,
    path: &WorldPath,
    source: &Point3<f32>,
) -> bool {
    let Some(route) =
        systems::geometry::path(&engine_state.world, &engine_state.geometry, entity, *source)
    else {
        return false;
    };
    frightened::path_points(path).all(|point| {
        frightened::path_points(&route).any(|on_route| (on_route - point).norm() <= ROUTE_WIDTH)
    })
}

/// Whether `path` ends farther from `source` than it starts and never comes nearer on the way
fn goes_away(path: &WorldPath, start: &Point3<f32>, source: &Point3<f32>) -> bool {
    let from = |point: &Point3<f32>| frightened::flat_distance(point, source);
    path.end()
        .is_some_and(|end| from(end) > from(start) + LEAST_STEP)
        && !frightened::comes_closer(path, start, source)
}

/// Where a driven creature told to approach is to walk to now
pub fn approach_goal(engine_state: &EngineState, entity: Entity) -> Option<Point3<f32>> {
    let source = approached(engine_state, entity)?;
    let goal = systems::geometry::get_foot_position(&engine_state.world, source)?;
    walk_to(engine_state, entity, &goal, systems::movement::walk).map(|_| goal)
}

/// Where a driven creature told to flee gets farthest with the movement it has left
pub fn flight_goal(engine_state: &EngineState, entity: Entity) -> Option<Point3<f32>> {
    let compelled = driven(engine_state, entity)?;
    if compelled.definition.movement != CompelledMovement::AwayFromSource {
        return None;
    }
    farthest_walk(engine_state, entity, compelled.by?, systems::movement::walk)
}

/// Where a `walk` gets the creature farthest from `source` with the movement it has left, of
/// those it isn't refused; `None` when none takes it farther than it stands
pub(crate) fn farthest_walk(
    engine_state: &EngineState,
    entity: Entity,
    source: Entity,
    walk: Walk,
) -> Option<Point3<f32>> {
    let world = &engine_state.world;
    let start = systems::geometry::get_foot_position(world, entity)?;
    let source = systems::geometry::get_foot_position(world, source)?;
    let from = |point: &Point3<f32>| frightened::flat_distance(point, &source);
    let reach = systems::movement::speed(engine_state, entity)
        .remaining_movement()
        .get::<meter>();
    (0..FLIGHT_DIRECTIONS)
        .map(|step| std::f32::consts::TAU * step as f32 / FLIGHT_DIRECTIONS as f32)
        .map(|angle| start + Vector3::new(angle.cos(), 0.0, angle.sin()) * reach)
        .filter_map(|goal| walk_to(engine_state, entity, &goal, walk))
        .filter(|end| from(end) > from(&start) + LEAST_STEP)
        .max_by(|a, b| from(a).total_cmp(&from(b)))
}

/// The walk a creature makes to a point: [`systems::movement::walk`] or
/// [`systems::movement::forced_walk`]
type Walk = fn(&EngineState, Entity, &Point3<f32>) -> Result<PathResult, MovementError>;

/// Where a walk to `goal` would take the creature, if it isn't refused
fn walk_to(
    engine_state: &EngineState,
    entity: Entity,
    goal: &Point3<f32>,
    walk: Walk,
) -> Option<Point3<f32>> {
    let path = walk(engine_state, entity, goal).ok()?;
    let length = path.taken_path.length.get::<meter>();
    (length >= LEAST_STEP).then(|| path.taken_path.end().copied())?
}

// -- The AI's turn --

/// Whether an AI has only [`decide`] to go by: the creature has to resist, or follows an order.
/// One under a word of the caster's own stands still, since an AI doesn't read it
pub fn leaves_no_choice(engine_state: &EngineState, entity: Entity) -> bool {
    owes_resist(engine_state, entity).is_some()
        || driven(engine_state, entity).is_some_and(|compelled| {
            compelled.definition.own_sheet.is_none() || is_own_word(&compelled.definition)
        })
}

/// What an AI has the creature do next to resist, or to follow its order; `None` to end its turn
pub fn decide(engine_state: &EngineState, entity: Entity) -> Option<Activity> {
    if owes_resist(engine_state, entity).is_some() {
        return act(engine_state, entity, &resist_action());
    }
    let goal = approach_goal(engine_state, entity).or_else(|| flight_goal(engine_state, entity));
    if let Some(goal) = goal {
        return Some(Activity::Move { entity, goal });
    }
    let open = systems::actions::available_actions(engine_state, entity);
    let action = driven(engine_state, entity)?
        .definition
        .actions
        .into_iter()
        .find(|action| open.contains_key(action))?;
    act(engine_state, entity, &action)
}

/// The creature's action on itself
fn act(engine_state: &EngineState, entity: Entity, action: &ActionId) -> Option<Activity> {
    let mut builder = ActionBuilder::available(engine_state, entity);
    builder.action(engine_state, action);
    match builder.build(engine_state) {
        Ok(activity) => Some(activity),
        Err(error) => {
            error!("AI can't have {entity:?} follow its order with {action}: {error:?}");
            None
        }
    }
}
