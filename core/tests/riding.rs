//! Riding (nat20-table decision 0183, rules R1 to R4): a paladin, the steed of Find Steed and a
//! goblin nobody plays. Then what the steed is and does when nobody rides it.

extern crate nat20_core;

use hecs::Entity;
use nat20_core::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::targeting::LineOfSightTrajectory,
        called::{CalledEnd, Destination, Order},
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        health::life_state::LifeState,
        id::{ItemId, SpellId},
        items::equipment::{loadout::TryEquipError, slots::EquipmentSlot, weapon::WeaponKind},
        modifier::{Modifiable, ModifierSource},
        riding::DismountReason,
        saving_throw::SavingThrowKind,
        spells::spellbook::{GrantedSpellSource, SpellSource},
    },
    engine::{action_prompt::ActionPromptKind, command::PlayerId, event::EventKind},
    persistence::{engine::SaveFileTarget, registry::LoadPolicy},
    systems::{
        self, called,
        called::orders::{self, OrderError},
        riding::{self, MountAction, RideError},
        time::RestKind,
    },
    test_utils::scenario::Scenario,
};
use parry3d::{
    na::{Point3, Vector3},
    shape::TriMesh,
};
use rstest::rstest;
use uom::si::{f32::Length, length::foot};
use uuid::Uuid;

const PRONE: &str = "effect.condition.prone";

fn player() -> Option<PlayerId> {
    Some(PlayerId(Uuid::from_u128(1)))
}

/// A paladin who can cast Find Steed at that level, and a goblin 50 feet off
fn field(level: u8) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("rider", "hero.paladin")
        .level(4)
        .position([0.0, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([15.0, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    let rider = scenario.entity("rider");
    systems::spells::add_spell(
        &mut scenario.engine_state,
        rider,
        &SpellId::from("spell.find_steed"),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species("species.human".into()),
            level,
        },
    )
    .unwrap();
    scenario
}

/// Casts the spell: the steed of that kind appears 5 feet from the paladin
fn steed(scenario: &mut Scenario, kind: &str) -> Entity {
    scenario
        .act("rider", "action.find_steed")
        .variant(format!("variant.find_steed.{kind}").as_str())
        .target_point([-2.5, 0.0, 0.0])
        .perform();
    let rider = scenario.entity("rider");
    let steed = *called::called_by(&scenario.engine_state.world, rider)
        .last()
        .expect("a steed came");
    scenario.add_handle("steed".to_string(), steed);
    steed
}

fn with_steed(kind: &str) -> Scenario {
    with_steed_at(kind, 2)
}

fn with_steed_at(kind: &str, level: u8) -> Scenario {
    let mut scenario = field(level);
    steed(&mut scenario, kind);
    scenario
}

fn begin(scenario: &mut Scenario) {
    scenario
        .encounter()
        .initiative_order(vec!["rider", "goblin"])
        .build();
}

/// The fight has begun on the paladin's turn, who is in the saddle with half their Speed gone
fn mounted(kind: &str) -> Scenario {
    let mut scenario = with_steed(kind);
    begin(&mut scenario);
    mount(&mut scenario).unwrap();
    scenario
}

fn mount(scenario: &mut Scenario) -> Result<(), RideError> {
    let (rider, steed) = (scenario.entity("rider"), scenario.entity("steed"));
    riding::mount(&mut scenario.engine_state, rider, steed)
}

fn dismount(scenario: &mut Scenario) -> Result<(), RideError> {
    let rider = scenario.entity("rider");
    riding::dismount(&mut scenario.engine_state, rider, None)
}

fn direct(scenario: &mut Scenario, action: MountAction) -> Result<(), RideError> {
    let rider = scenario.entity("rider");
    riding::direct(&mut scenario.engine_state, rider, action)?;
    wait(scenario, 2.0);
    Ok(())
}

fn wait(scenario: &mut Scenario, seconds: f32) {
    for _ in 0..(seconds * 10.0) as u32 {
        scenario.update(0.1);
    }
}

fn is_mounted(scenario: &Scenario) -> bool {
    riding::mount_of(&scenario.engine_state.world, scenario.entity("rider")).is_some()
}

fn left(scenario: &Scenario, handle: &str) -> f32 {
    systems::movement::speed(&scenario.engine_state, scenario.entity(handle))
        .remaining_movement()
        .get::<foot>()
        .round()
}

fn current(scenario: &Scenario) -> Entity {
    scenario
        .engine_state
        .encounter(&scenario.encounter_id.unwrap())
        .unwrap()
        .current_entity()
}

fn end_turn(scenario: &mut Scenario, handle: &str) {
    let entity = scenario.entity(handle);
    assert_eq!(current(scenario), entity, "not {handle}'s turn");
    systems::combat::end_turn(&mut scenario.engine_state, entity).unwrap();
}

/// Lets the AI play the steed until its turn is over
fn play_steed(scenario: &mut Scenario) {
    let steed = scenario.entity("steed");
    assert_eq!(current(scenario), steed, "not the steed's turn");
    for _ in 0..400 {
        if current(scenario) != steed {
            return;
        }
        decline(scenario);
        scenario.update(0.1);
    }
    panic!("the steed's turn doesn't end");
}

fn decline(scenario: &mut Scenario) {
    for handle in ["rider", "goblin"] {
        if asks(scenario, handle) {
            scenario.react(handle).option_none().perform();
        }
    }
}

fn asks(scenario: &Scenario, handle: &str) -> bool {
    let entity = scenario.entity(handle);
    scenario
        .engine_state
        .next_prompt_entity(entity)
        .is_some_and(|prompt| {
            matches!(prompt.kind, ActionPromptKind::Reactions { .. })
                && prompt.actors().contains(&entity)
        })
}

/// The save that keeps the paladin in the saddle will go that way
fn will(scenario: &mut Scenario, outcome: D20CheckOutcome) {
    scenario.probe("rider").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity)),
        outcome,
    );
}

fn rides(scenario: &Scenario) -> Vec<Option<DismountReason>> {
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter_map(|event| match event.kind {
            EventKind::Mounted { .. } => Some(None),
            EventKind::Dismounted { reason, .. } => Some(Some(reason)),
            _ => None,
        })
        .collect()
}

fn saves(scenario: &Scenario) -> usize {
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter(|event| {
            matches!(
                &event.kind,
                EventKind::D20CheckResolved { result, .. }
                    if result.check.kind() == &D20CheckKind::SavingThrow(
                        SavingThrowKind::Ability(Ability::Dexterity)
                    )
            )
        })
        .count()
}

// -- Mounting and dismounting --

#[test]
fn mounting_and_dismounting_cost_half_the_riders_speed_each() {
    let mut scenario = with_steed("fey");
    begin(&mut scenario);
    let speed = left(&scenario, "rider");
    mount(&mut scenario).unwrap();
    assert_eq!(left(&scenario, "rider"), speed - (speed / 2.0).floor());
    assert!((scenario.position("rider") - scenario.position("steed")).norm() < 0.01);

    dismount(&mut scenario).unwrap();
    assert_eq!(left(&scenario, "rider"), speed % 2.0);
    let apart = (scenario.position("rider") - scenario.position("steed")).norm();
    assert!(apart > 1.0 && apart < 4.0, "{apart} m from the steed");
    assert_eq!(mount(&mut scenario), Err(RideError::NotEnoughMovement));
    assert_eq!(
        rides(&scenario),
        vec![None, Some(DismountReason::Dismounted)]
    );
}

#[test]
fn nobody_mounts_what_is_far_small_untrained_or_somebody_elses() {
    let mut scenario = with_steed("fey");
    for (handle, monster) in [("horse", "monster.riding_horse"), ("rat", "monster.rat")] {
        scenario
            .spawn_monster(handle, monster)
            .position([0.0, 0.0, if handle == "horse" { 3.0 } else { -1.5 }], true)
            .spawn();
    }
    let state = &scenario.engine_state;
    let (rider, goblin, steed) = (
        scenario.entity("rider"),
        scenario.entity("goblin"),
        scenario.entity("steed"),
    );
    for other in ["horse", "rat", "goblin"] {
        assert_eq!(
            riding::may_mount(state, rider, scenario.entity(other)),
            Err(RideError::NotAMount),
            "{other}"
        );
    }
    assert_eq!(
        riding::may_mount(state, goblin, steed),
        Err(RideError::NotWilling)
    );
    scenario.probe("steed").teleport([-9.0, 0.0, 0.0]);
    assert_eq!(mount(&mut scenario), Err(RideError::TooFar));
    assert_eq!(dismount(&mut scenario), Err(RideError::NotMounted));
}

#[test]
fn in_a_fight_it_is_done_on_the_riders_turn() {
    let mut scenario = with_steed("fey");
    begin(&mut scenario);
    end_turn(&mut scenario, "rider");
    assert!(matches!(
        mount(&mut scenario),
        Err(RideError::NotRidersTurn { .. })
    ));
}

#[test]
fn out_of_a_fight_a_ride_costs_nothing_and_goes_where_the_rider_goes() {
    let mut scenario = with_steed("fey");
    mount(&mut scenario).unwrap();
    scenario.movement("rider", [-10.0, 0.0, 0.0]);
    for handle in ["rider", "steed"] {
        let off = (scenario.position(handle) - Point3::new(-10.0, 0.0, 0.0)).norm();
        assert!(off < 1.0, "{handle} is {off} m off");
    }
    dismount(&mut scenario).unwrap();
    assert!(!is_mounted(&scenario));
}

// -- On the steed --

#[test]
fn a_rider_goes_on_the_mount_and_spends_its_movement() {
    let mut scenario = mounted("fey");
    let half = left(&scenario, "rider");
    assert_eq!(left(&scenario, "steed"), 60.0);
    scenario.movement("rider", [-2.5, 0.0, 9.0]);
    assert!(is_mounted(&scenario));
    assert_eq!(left(&scenario, "rider"), half);
    assert!(left(&scenario, "steed") < 35.0);
    assert!((scenario.position("rider") - scenario.position("steed")).norm() < 0.01);
}

#[test]
fn only_the_mount_leaves_an_enemys_reach() {
    let mut scenario = mounted("fey");
    scenario.probe("goblin").teleport([-1.2, 0.0, 0.0]);
    scenario.movement("rider", [-10.0, 0.0, 0.0]);
    wait(&mut scenario, 6.0);
    assert!(asks(&scenario, "goblin"));
    let steed = scenario.entity("steed");
    let prompt = scenario
        .engine_state
        .next_prompt_entity(scenario.entity("goblin"))
        .unwrap();
    let ActionPromptKind::Reactions { event, .. } = &prompt.kind else {
        panic!("no Reaction");
    };
    assert_eq!(event.actor(), Some(steed));
    decline(&mut scenario);
    for _ in 0..60 {
        assert!(!asks(&scenario, "goblin"), "the rider provokes too");
        scenario.update(0.1);
    }
}

#[test]
fn disengaging_on_the_mount_costs_the_rider_nothing() {
    let mut scenario = mounted("fey");
    scenario.probe("goblin").teleport([-1.2, 0.0, 0.0]);
    direct(&mut scenario, MountAction::Disengage).unwrap();
    assert_eq!(scenario.probe("rider").resource("resource.action"), 1);
    assert_eq!(
        direct(&mut scenario, MountAction::Dash),
        Err(RideError::NoActionLeft)
    );
    scenario.movement("rider", [-10.0, 0.0, 0.0]);
    assert!(!asks(&scenario, "goblin"));
}

#[test]
fn a_dash_doubles_how_far_the_two_go() {
    let mut scenario = mounted("fey");
    direct(&mut scenario, MountAction::Dash).unwrap();
    assert_eq!(left(&scenario, "steed"), 120.0);
}

#[rstest]
fn the_mount_has_one_turn_a_round_with_its_riders(#[values("fey", "fiend")] kind: &str) {
    let mut scenario = mounted(kind);
    scenario.movement("rider", [-2.5, 0.0, 9.0]);
    end_turn(&mut scenario, "rider");
    // Its own place in the order is passed over
    assert_eq!(current(&scenario), scenario.entity("goblin"));
    end_turn(&mut scenario, "goblin");
    assert_eq!(current(&scenario), scenario.entity("rider"));
    assert_eq!(left(&scenario, "steed"), 60.0);
    direct(&mut scenario, MountAction::Dodge).unwrap();
    end_turn(&mut scenario, "rider");
    scenario.probe("steed").assert_effect("effect.dodge");
    end_turn(&mut scenario, "goblin");
    scenario.update(0.1);
    scenario.probe("steed").assert_no_effect("effect.dodge");
    // Dismounted, it has had its turn of this round, and has its own in the next
    dismount(&mut scenario).unwrap();
    end_turn(&mut scenario, "rider");
    assert_eq!(current(&scenario), scenario.entity("goblin"));
    end_turn(&mut scenario, "goblin");
    end_turn(&mut scenario, "rider");
    assert_eq!(current(&scenario), scenario.entity("steed"));
}

#[test]
fn a_fight_that_ends_on_the_riders_turn_leaves_the_mount_its_first_turn_of_the_next() {
    let mut scenario = mounted("fey");
    direct(&mut scenario, MountAction::Dash).unwrap();
    assert!(direct(&mut scenario, MountAction::Dodge).is_err());
    let encounter = scenario.encounter_id.unwrap();
    systems::combat::end_encounter(&mut scenario.engine_state, &encounter);
    begin(&mut scenario);
    direct(&mut scenario, MountAction::Dodge).unwrap();
}

#[test]
fn a_ridden_steed_takes_no_orders() {
    let mut scenario = mounted("fey");
    let (rider, steed) = (scenario.entity("rider"), scenario.entity("steed"));
    assert_eq!(
        orders::give(&mut scenario.engine_state, rider, steed, Order::Heel),
        Err(OrderError::Ridden)
    );
}

#[test]
fn a_rider_held_fast_holds_the_mount() {
    let mut scenario = mounted("fey");
    scenario
        .probe("rider")
        .apply_effect("effect.condition.restrained");
    let rider = scenario.entity("rider");
    let goal = Point3::new(-2.5, 0.0, 6.0);
    assert!(systems::movement::walk(&scenario.engine_state, rider, &goal).is_err());
}

// -- Falling off --

#[rstest]
#[case("rider", D20CheckOutcome::Failure)]
#[case("rider", D20CheckOutcome::Success)]
#[case("steed", D20CheckOutcome::Failure)]
#[case("steed", D20CheckOutcome::Success)]
fn whoever_of_the_two_is_knocked_prone_shakes_the_rider(
    #[case] knocked: &str,
    #[case] outcome: D20CheckOutcome,
) {
    let mut scenario = mounted("fey");
    will(&mut scenario, outcome);
    scenario.probe(knocked).apply_effect(PRONE);
    scenario.update(0.1);
    assert_eq!(saves(&scenario), 1);
    let stays = outcome == D20CheckOutcome::Success;
    assert_eq!(is_mounted(&scenario), stays);
    assert_eq!(scenario.probe("rider").has_effect(PRONE), !stays);
    if !stays {
        assert_eq!(rides(&scenario).last(), Some(&Some(DismountReason::Fell)));
        let apart = (scenario.position("rider") - scenario.position("steed")).norm();
        assert!(apart > 1.0 && apart < 4.0, "{apart} m from the steed");
    }
}

#[test]
fn a_mount_pushed_shakes_the_rider_before_it_goes() {
    let mut scenario = with_steed("fey");
    scenario
        .spawn_hero("shover", "hero.fighter")
        .position([-2.5, 0.0, 2.0], true)
        .faction("faction.monsters")
        .owner(player())
        .spawn();
    mount(&mut scenario).unwrap();
    will(&mut scenario, D20CheckOutcome::Failure);
    let before = scenario.position("steed");
    for ability in [Ability::Strength, Ability::Dexterity] {
        scenario.probe("steed").d20_force_outcome(
            D20CheckKind::SavingThrow(SavingThrowKind::Ability(ability)),
            D20CheckOutcome::Failure,
        );
    }
    scenario
        .probe("shover")
        .unequip(&EquipmentSlot::MeleeOffHand)
        .act("action.shove")
        .variant("variant.shove.push")
        .target_entity("steed")
        .perform();
    wait(&mut scenario, 2.0);
    assert!((scenario.position("steed") - before).norm() > 1.0);
    assert!(!is_mounted(&scenario));
    scenario.probe("rider").assert_effect(PRONE);
    assert!((scenario.position("rider") - before).norm() < 3.0);
}

#[test]
fn a_saddle_helps_the_rider_stay_on() {
    let mut scenario = mounted("fey");
    scenario.probe("steed").give_item("item.saddle");
    scenario.probe("rider").apply_effect(PRONE);
    scenario.update(0.1);
    let saddle = ModifierSource::Item(ItemId::from("item.saddle"));
    let helped = scenario
        .engine_state
        .event_log
        .events
        .iter()
        .any(|event| match &event.kind {
            EventKind::D20CheckResolved { result, .. } => result.modifiers().get(&saddle).is_some(),
            _ => false,
        });
    assert!(helped, "no die from the saddle");
}

#[test]
fn a_rider_taken_elsewhere_is_off_and_on_their_feet() {
    let mut scenario = mounted("fey");
    scenario.probe("rider").teleport([0.0, 0.0, 6.0]);
    scenario.update(0.1);
    assert_eq!(
        rides(&scenario).last(),
        Some(&Some(DismountReason::TakenAway))
    );
    scenario.probe("rider").assert_no_effect(PRONE);
    assert_eq!(saves(&scenario), 0);
}

#[test]
fn a_steed_that_falls_leaves_its_rider_standing() {
    let mut scenario = mounted("fey");
    scenario.probe("steed").damage(200, DamageType::Fire);
    scenario.update(0.1);
    assert_eq!(
        rides(&scenario).last(),
        Some(&Some(DismountReason::MountGone))
    );
    let gone = scenario.engine_state.event_log.events.iter().any(|event| {
        matches!(
            event.kind,
            EventKind::CalledGone {
                reason: CalledEnd::Killed,
                ..
            }
        )
    });
    assert!(gone);
    scenario.probe("rider").assert_no_effect(PRONE);
}

#[test]
fn a_ride_is_saved_and_loaded() {
    let mut scenario = mounted("fey");
    end_turn(&mut scenario, "rider");
    let saved = scenario.save_to_target(SaveFileTarget::String).unwrap();
    scenario
        .load_from_source(saved, LoadPolicy::Strict, false)
        .unwrap();
    assert!(is_mounted(&scenario));
    end_turn(&mut scenario, "goblin");
    scenario.movement("rider", [-2.5, 0.0, 6.0]);
    assert!((scenario.position("rider") - scenario.position("steed")).norm() < 0.01);
    end_turn(&mut scenario, "rider");
    assert_eq!(current(&scenario), scenario.entity("goblin"));
}

// -- The Otherworldly Steed --

#[rstest]
#[case(2, 12, 25)]
#[case(3, 13, 35)]
fn the_spells_level_makes_the_steed(
    #[case] level: u8,
    #[case] armor_class: i32,
    #[case] hit_points: u32,
) {
    let mut scenario = with_steed_at("celestial", level);
    let steed = scenario.probe("steed");
    assert_eq!(steed.armor_class(), armor_class);
    assert_eq!((steed.hp(), steed.max_hp()), (hit_points, hit_points));
    let slam = "action.melee_attack";
    let check = steed.preview_attack_roll("goblin", slam, EquipmentSlot::MeleeMainHand);
    // The paladin's spell attack: +2 for the level 4 proficiency, and their Charisma
    let rider = scenario.entity("rider");
    let charisma = scenario
        .engine_state
        .world
        .get::<&AbilityScoreMap>(rider)
        .unwrap()
        .ability_modifier(&Ability::Charisma)
        .total();
    assert_eq!(check.modifiers().evaluate().total(), 2 + charisma);
}

/// In barding its Armor Class is the armor's, whatever the spell's level
#[test]
fn a_steed_wears_barding_and_nobody_elses_armor() {
    let mut scenario = with_steed("fey");
    scenario.probe("steed").equip("item.barding_plate_armor");
    assert_eq!(scenario.probe("steed").armor_class(), 18);
    for (handle, item) in [
        ("steed", "item.plate_armor"),
        ("rider", "item.barding_plate_armor"),
    ] {
        let (entity, item) = (scenario.entity(handle), ItemId::from(item));
        scenario.probe(handle).unequip(&EquipmentSlot::Armor);
        assert!(!systems::loadout::can_equip(
            &scenario.engine_state.world,
            entity,
            &item
        ));
        assert_eq!(
            systems::loadout::equip(&mut scenario.engine_state, entity, &item),
            Err(TryEquipError::DoesNotFit { item })
        );
    }
}

/// "When it disappears, it leaves behind anything it was wearing or carrying"
#[test]
fn a_steed_that_is_gone_leaves_its_saddle() {
    let mut scenario = with_steed("fey");
    scenario.probe("steed").give_item("item.saddle");
    scenario.probe("steed").damage(200, DamageType::Fire);
    scenario.update(0.1);
    scenario.assert_world_items(&["item.saddle"]);
}

#[test]
fn another_steed_takes_the_place_of_the_first() {
    let mut scenario = with_steed("fey");
    let first = scenario.entity("steed");
    wait(&mut scenario, 7.0);
    scenario.probe("rider").rest(RestKind::Short);
    scenario
        .act("rider", "action.find_steed")
        .variant("variant.find_steed.fiend")
        .target_point([-2.5, 0.0, 3.0])
        .perform();
    wait(&mut scenario, 0.2);
    let second = called::called_by(&scenario.engine_state.world, scenario.entity("rider"));
    assert_eq!(second.len(), 1);
    assert_ne!(second[0], first);
}

#[test]
fn a_steed_goes_with_its_dead_rider() {
    let mut scenario = mounted("fey");
    let (rider, steed) = (scenario.entity("rider"), scenario.entity("steed"));
    *scenario
        .engine_state
        .world
        .get::<&mut LifeState>(rider)
        .unwrap() = LifeState::Dead;
    scenario.update(0.1);
    assert!(!scenario.engine_state.world.contains(steed));
}

#[test]
fn a_steed_on_its_own_strikes_as_it_is_told() {
    let mut scenario = with_steed("fiend");
    scenario.probe("goblin").teleport([4.0, 0.0, 0.0]);
    begin(&mut scenario);
    let (rider, steed) = (scenario.entity("rider"), scenario.entity("steed"));
    let target = Some(scenario.entity_identifier("goblin"));
    orders::give(
        &mut scenario.engine_state,
        rider,
        steed,
        Order::Attack { target },
    )
    .unwrap();
    scenario.probe("steed").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
        D20CheckOutcome::Success,
    );
    let before = scenario.probe("goblin").hp();
    end_turn(&mut scenario, "rider");
    play_steed(&mut scenario);
    let harm = before - scenario.probe("goblin").hp();
    assert!((3..=10).contains(&harm), "1d8 + 2, not {harm}");
}

/// The Incapacitated rider's steed acts for itself, on a turn of its own, and protects them
#[test]
fn a_steed_strikes_whoever_attacks_its_fallen_rider() {
    let mut scenario = mounted("fiend");
    scenario.probe("goblin").teleport([-1.0, 0.0, 0.0]);
    scenario
        .probe("rider")
        .apply_effect("effect.condition.incapacitated");
    // It has had its turn of this round with the rider's
    end_turn(&mut scenario, "rider");
    scenario
        .probe("goblin")
        .act("action.melee_attack")
        .target_entity("rider")
        .perform();
    wait(&mut scenario, 2.0);
    end_turn(&mut scenario, "goblin");
    if current(&scenario) == scenario.entity("rider") {
        end_turn(&mut scenario, "rider");
    }
    play_steed(&mut scenario);
    let steed = scenario.entity("steed");
    let struck = scenario.engine_state.event_log.events.iter().any(|event| {
        matches!(
            &event.kind,
            EventKind::D20CheckResolved { actor, result, .. }
                if actor.id() == steed && matches!(result.check.kind(), D20CheckKind::AttackRoll(_))
        )
    });
    assert!(struck, "the steed left its rider's assailant be");
}

// -- Its power --

fn power(scenario: &mut Scenario, at: Destination) -> Result<(), OrderError> {
    let (rider, steed) = (scenario.entity("rider"), scenario.entity("steed"));
    orders::give(
        &mut scenario.engine_state,
        rider,
        steed,
        Order::Power { at },
    )?;
    wait(scenario, 2.0);
    Ok(())
}

#[test]
fn a_fey_step_takes_the_rider_along() {
    let mut scenario = mounted("fey");
    let there = Destination::Spot(Point3::new(-2.5, 0.0, 15.0));
    power(&mut scenario, there).unwrap();
    for handle in ["rider", "steed"] {
        let off = (scenario.position(handle) - Point3::new(-2.5, 0.0, 15.0)).norm();
        assert!(off < 0.5, "{handle} is {off} m off");
    }
    assert!(is_mounted(&scenario));
    assert_eq!(saves(&scenario), 0);
    // It had its action, and the rider theirs
    assert_eq!(scenario.probe("steed").resource("resource.action"), 1);
    assert_eq!(scenario.probe("rider").resource("resource.bonus_action"), 1);
    // Once a day
    assert_eq!(power(&mut scenario, there), Err(OrderError::NoPower));
}

#[test]
fn a_fey_step_goes_where_nobody_sees() {
    let mut scenario = mounted("fey");
    // The floor, and a wall 10 feet high between the steed and where it goes
    let corners = [
        [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0]],
        [[-19.0, 0.0, 10.0], [19.0, 3.0, 10.0]],
    ];
    let points: Vec<Point3<f32>> = corners
        .iter()
        .flat_map(|[a, b]| {
            let other = if a[1] == b[1] {
                [a[0], a[1], b[2]]
            } else {
                [a[0], b[1], a[2]]
            };
            let fourth = [b[0], a[1], a[2]];
            [*a, other, fourth, *b].map(Point3::from)
        })
        .collect();
    let triangles = [0, 4]
        .iter()
        .flat_map(|i| [[*i, i + 1, i + 2], [i + 1, i + 3, i + 2]])
        .collect();
    scenario.engine_state.geometry.trimesh = TriMesh::new(points, triangles).unwrap();
    let there = Point3::new(-2.5, 0.0, 15.0);
    let steed = scenario.entity("steed");
    let sees = systems::geometry::line_of_sight_entity_point(
        &scenario.engine_state.world,
        &scenario.engine_state.geometry,
        steed,
        &(there + Vector3::y()),
        &LineOfSightTrajectory::Ray,
    );
    assert!(!sees.has_line_of_sight);
    power(&mut scenario, Destination::Spot(there)).unwrap();
    assert!((scenario.position("rider") - there).norm() < 0.5);
}

#[test]
fn a_healing_touch_mends_the_rider_and_not_the_steed() {
    let mut scenario = with_steed("celestial");
    scenario.probe("rider").damage(20, DamageType::Fire);
    scenario.probe("steed").damage(5, DamageType::Fire);
    let (rider, steed) = (scenario.probe("rider").hp(), scenario.probe("steed").hp());
    let whom = Destination::Creature(scenario.entity_identifier("rider"));
    power(&mut scenario, whom).unwrap();
    let healed = scenario.probe("rider").hp() - rider;
    assert!((4..=18).contains(&healed), "2d8 + 2, not {healed}");
    assert_eq!(scenario.probe("steed").hp(), steed);
}

#[test]
fn a_glare_from_under_the_rider_frightens_to_the_end_of_their_next_turn() {
    let mut scenario = mounted("fiend");
    scenario.probe("goblin").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom)),
        D20CheckOutcome::Failure,
    );
    let whom = Destination::Creature(scenario.entity_identifier("goblin"));
    power(&mut scenario, whom).unwrap();
    let frightened = "effect.condition.frightened";
    for handle in ["rider", "goblin"] {
        scenario.probe("goblin").assert_effect(frightened);
        end_turn(&mut scenario, handle);
        scenario.update(0.1);
    }
    scenario.probe("goblin").assert_effect(frightened);
    end_turn(&mut scenario, "rider");
    scenario.update(0.1);
    scenario.probe("goblin").assert_no_effect(frightened);
}

#[test]
fn unridden_it_uses_its_power_on_its_own_turn() {
    let mut scenario = with_steed("fiend");
    begin(&mut scenario);
    scenario.probe("goblin").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom)),
        D20CheckOutcome::Failure,
    );
    let whom = Destination::Creature(scenario.entity_identifier("goblin"));
    power(&mut scenario, whom).unwrap();
    let frightened = "effect.condition.frightened";
    scenario.probe("goblin").assert_no_effect(frightened);
    end_turn(&mut scenario, "rider");
    play_steed(&mut scenario);
    scenario.probe("goblin").assert_effect(frightened);

    // To the end of the caster's next turn, and not of the steed's after it
    for handle in ["goblin", "rider"] {
        scenario.probe("goblin").assert_effect(frightened);
        end_turn(&mut scenario, handle);
        scenario.update(0.01);
    }
    assert_eq!(current(&scenario), scenario.entity("steed"));
    scenario.probe("goblin").assert_no_effect(frightened);
}

#[rstest]
#[case(5.0, true)]
#[case(-20.0, false)]
fn a_spell_that_heals_the_rider_heals_a_steed_beside_them(#[case] x: f32, #[case] heals: bool) {
    let mut scenario = with_steed("fey");
    if !heals {
        scenario.probe("steed").teleport([x, 0.0, 0.0]);
    }
    scenario.probe("rider").damage(25, DamageType::Fire);
    scenario.probe("steed").damage(20, DamageType::Fire);
    let (rider, steed) = (scenario.probe("rider").hp(), scenario.probe("steed").hp());
    scenario
        .spawn_hero("healer", "hero.cleric")
        .level(1)
        .position([1.5, 0.0, 0.0], true)
        .owner(player())
        .spawn();
    scenario
        .act("healer", "action.healing_word")
        .target_entity("rider")
        .perform();
    wait(&mut scenario, 1.0);
    let healed = scenario.probe("rider").hp() - rider;
    assert!(healed > 0);
    let shared = scenario.probe("steed").hp() - steed;
    assert_eq!(shared, if heals { healed } else { 0 });
}
