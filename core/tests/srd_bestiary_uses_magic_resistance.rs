//! X/Day uses and Magic Resistance (ENG-63 part 4), with the blocks that waited on
//! them: the Giant Hyena (CR 1) and the Gnoll Warrior (CR 1/2), whose Rampage is
//! 1/Day, and the Satyr (CR 1/2), with Magic Resistance, Mockery and the push of
//! its Hooves. `stat_blocks_match_the_srd` already compares their numbers; this
//! file compares their attacks, save action and stated uses with the seed (B5),
//! and tests each clause (B6).

extern crate nat20_core;

mod common;

use std::{ops::Deref, str::FromStr};

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionCooldownMap,
        d20::{D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageType},
        effects::effect::EffectGrantedAction,
        health::hit_points::HitPoints,
        id::{ActionId, EffectId},
        items::equipment::weapon::WeaponKind,
        resource::RechargeRule,
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    engine::event::EventKind,
    registry::registry::{ActionsRegistry, EffectsRegistry},
    systems::{self, time::RestKind},
    test_utils::scenario::Scenario,
};
use parry3d::na::Vector3;
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

/// Block id -> seed row.
const BLOCKS: &[(&str, &str)] = &[
    ("giant_hyena", "giant-hyena"),
    ("gnoll_warrior", "gnoll-warrior"),
    ("satyr", "satyr"),
];

const RAMPAGE: &str = "action.monster.rampage";
const MOCKERY: &str = "action.monster.satyr_mockery";
const FETID_CLOUD: &str = "action.monster.dretch_fetid_cloud";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const CON_SAVE: SavingThrowKind = SavingThrowKind::Ability(Ability::Constitution);
const WIS_SAVE: D20CheckKind = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));
const HIT: D20CheckOutcome = D20CheckOutcome::Success;

#[test]
fn uses_blocks_attacks_and_save_actions_match_the_srd() {
    common::attacks_match_the_srd(BLOCKS);
}

/// The action an account entry names, or the actions the effect it names grants.
fn entry_actions(id: &str) -> Vec<ActionId> {
    if let Ok(action) = ActionId::from_str(id)
        && ActionsRegistry::get(&action).is_some()
    {
        return vec![action];
    }
    let effect = EffectId::from_str(id).unwrap();
    let effect =
        EffectsRegistry::get(&effect).unwrap_or_else(|| panic!("no action or effect {id}"));
    effect
        .actions
        .iter()
        .filter_map(|granted| match granted {
            EffectGrantedAction::Action { id } => Some(id.clone()),
            EffectGrantedAction::Spell { .. } => None,
        })
        .collect()
}

#[test]
fn each_stated_use_per_day_is_a_long_rest_cooldown() {
    // SRD 5.2.1, Rules Glossary, Per Day: "you must finish a Long Rest to use it
    // again after you run out of uses." Every block in the rows states 1/Day; an
    // X/Day with X > 1 fails here until core has a count for it.
    let seed = common::seed();
    for (block, row) in BLOCKS {
        let entries = common::account_entries(block);
        let uses = seed[*row]["uses"].as_object().unwrap();
        for (entry, stated) in uses {
            assert_eq!(stated, "1/Day", "{block} {entry}: only 1/Day is carried");
            let id = &entries[entry];
            let actions = entry_actions(id);
            assert!(
                !actions.is_empty(),
                "{block} {entry}: {id} grants no action"
            );
            for action in actions {
                let cooldown = ActionsRegistry::get(&action).unwrap().cooldown;
                assert_eq!(
                    cooldown,
                    Some(RechargeRule::Rest(RestKind::Long)),
                    "{block} {entry}: {action} is not once per Long Rest"
                );
            }
        }
    }
}

/// A level 5 fighter at the origin, Bloodied, and two `block`s beside it.
fn bloodied_fighter_and(block: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    for (handle, y) in [("first", 1.0), ("second", -1.0)] {
        scenario
            .spawn_monster(handle, &format!("monster.{block}"))
            .position([1.0, y, 0.0], true)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    let hit_points = fighter_hit_points(&scenario);
    let to_bloodied = hit_points.current() - hit_points.max() / 2;
    scenario
        .probe("fighter")
        .damage(to_bloodied, DamageType::Slashing);
    assert!(fighter_hit_points(&scenario).is_bloodied());
    scenario
}

fn fighter_hit_points(scenario: &Scenario) -> HitPoints {
    systems::helpers::get_component::<HitPoints>(
        &scenario.engine_state.world,
        scenario.entity("fighter"),
    )
    .deref()
    .clone()
}

/// A hit with the melee weapon on the (Bloodied) fighter.
fn hit_fighter(scenario: &mut Scenario, handle: &str) {
    scenario
        .probe(handle)
        .d20_force_outcome(MELEE_ATTACK_ROLL, HIT)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
}

/// The creature's next turn: its Action and Bonus Action are back.
fn next_turn(scenario: &mut Scenario, handle: &str) {
    let entity = scenario.entity(handle);
    systems::resources::recharge(
        &mut scenario.engine_state.world,
        entity,
        &RechargeRule::Turn,
    );
}

#[test]
fn rampage_is_once_a_day_and_returns_on_a_long_rest() {
    // SRD 5.2.1, Giant Hyena, Rampage (1/Day)
    let mut scenario = bloodied_fighter_and("giant_hyena");
    hit_fighter(&mut scenario, "first");
    scenario.probe("first").act(RAMPAGE).perform();
    scenario.probe("first").assert_on_cooldown(RAMPAGE);

    // The next turn, the same damage to a Bloodied creature: no second Rampage
    next_turn(&mut scenario, "first");
    hit_fighter(&mut scenario, "first");
    scenario.probe("first").act(RAMPAGE).assert_perform_fails();

    // Not after a Short Rest either; after a Long Rest it is back
    scenario.probe("first").rest(RestKind::Short);
    next_turn(&mut scenario, "first");
    hit_fighter(&mut scenario, "first");
    scenario.probe("first").act(RAMPAGE).assert_perform_fails();
    scenario.probe("first").rest(RestKind::Long);
    next_turn(&mut scenario, "first");
    hit_fighter(&mut scenario, "first");
    scenario.probe("first").act(RAMPAGE).perform();
}

#[test]
fn each_creature_has_its_own_rampage() {
    // Both hyenas grant the same action.monster.rampage; the use is each one's
    let mut scenario = bloodied_fighter_and("giant_hyena");
    hit_fighter(&mut scenario, "first");
    scenario.probe("first").act(RAMPAGE).perform();
    let second = scenario.entity("second");
    assert!(
        systems::helpers::get_component::<ActionCooldownMap>(&scenario.engine_state.world, second)
            .is_empty(),
        "the second hyena's Rampage is not spent"
    );
    hit_fighter(&mut scenario, "second");
    scenario.probe("second").act(RAMPAGE).perform();
}

#[test]
fn the_gnoll_s_rampage_makes_one_rend_attack() {
    // SRD 5.2.1, Gnoll Warrior, Rampage (1/Day): "the gnoll moves up to half its
    // Speed, and it makes one Rend attack."
    let mut scenario = bloodied_fighter_and("gnoll_warrior");
    hit_fighter(&mut scenario, "first");
    scenario.probe("first").act(RAMPAGE).perform();
    let gnoll = scenario.entity("first");
    let speed = systems::movement::speed(&scenario.engine_state, gnoll).total_speed();
    assert!((speed.get::<foot>() - 45.0).abs() < 0.5, "{speed:?}");
    hit_fighter(&mut scenario, "first");
    scenario
        .probe("first")
        .act("action.melee_attack")
        .target_entity("fighter")
        .assert_perform_fails();
}

/// The roll mode of the last saving throw of `kind` that `handle` made.
fn last_save_mode(scenario: &Scenario, handle: &str, kind: SavingThrowKind) -> RollMode {
    scenario
        .event_filter()
        .actor(handle)
        .filter()
        .iter()
        .find_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { result, .. }
                if result.check.kind() == &D20CheckKind::SavingThrow(kind) =>
            {
                Some(result.advantage_tracker().roll_mode())
            }
            _ => None,
        })
        .expect("a saving throw was made")
}

#[test]
fn magic_resistance_gives_advantage_on_a_save_against_a_spell() {
    // SRD 5.2.1, Satyr, Magic Resistance: "The satyr has Advantage on saving throws
    // against spells and other magical effects." Thunderwave: a Constitution save
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(7)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("satyr", "monster.satyr")
        .position([1.5, 0.0, 0.0], true)
        .spawn();
    scenario
        .act("wizard", "action.thunderwave")
        .context_spell_level(1)
        .target_point([1.5, 0.0, 0.0])
        .perform();
    assert_eq!(
        last_save_mode(&scenario, "satyr", CON_SAVE),
        RollMode::Advantage
    );
}

#[test]
fn magic_resistance_gives_nothing_on_a_save_against_no_magic() {
    // The Dretch's Fetid Cloud is a monster's action, not a spell: a plain
    // Constitution save
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("dretch", "monster.dretch")
        .position([0.0, 0.0, 0.0], false)
        .spawn();
    scenario
        .spawn_monster("satyr", "monster.satyr")
        .position([1.5, 0.0, 0.0], false)
        .spawn();
    scenario
        .act("dretch", FETID_CLOUD)
        .target_point([0.0, 0.0, 0.0])
        .perform();
    assert_eq!(
        last_save_mode(&scenario, "satyr", CON_SAVE),
        RollMode::Normal
    );
}

/// A level 5 fighter at the origin and a satyr 1.5 m from it.
fn satyr_and_fighter() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("satyr", "monster.satyr")
        .position([1.5, 0.0, 0.0], true)
        .spawn();
    scenario
}

#[test]
fn mockery_deals_psychic_damage_on_a_failed_wisdom_save_only() {
    // SRD 5.2.1, Satyr, Mockery: "Wisdom Saving Throw: DC 12, one creature the
    // satyr can see within 90 feet. Failure: 5 (1d6 + 2) Psychic damage."
    for (outcome, hurt) in [
        (D20CheckOutcome::Failure, true),
        (D20CheckOutcome::Success, false),
    ] {
        let mut scenario = satyr_and_fighter();
        let before = fighter_hit_points(&scenario).current();
        scenario
            .probe("fighter")
            .d20_force_outcome(WIS_SAVE, outcome);
        scenario
            .act("satyr", MOCKERY)
            .target_entity("fighter")
            .perform();
        let lost = before - fighter_hit_points(&scenario).current();
        if hurt {
            assert!((3..=8).contains(&lost), "{lost}");
        } else {
            assert_eq!(lost, 0);
        }
    }
}

#[test]
fn the_hooves_push_a_medium_target_10_feet_away() {
    // SRD 5.2.1, Satyr, Hooves: "If the target is a Medium or smaller creature, the
    // satyr pushes the target up to 10 feet straight away from itself."
    let mut scenario = satyr_and_fighter();
    let start = scenario.probe("fighter").position();
    let end = start - Vector3::x() * Length::new::<foot>(10.0).get::<meter>();
    hit_fighter(&mut scenario, "satyr");
    scenario
        .probe("fighter")
        .assert_position(end, Length::new::<foot>(0.1));
}

#[test]
fn the_hooves_push_no_large_target() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("hyena", "monster.giant_hyena")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("satyr", "monster.satyr")
        .position([2.0, 0.0, 0.0], true)
        .spawn();
    let start = scenario.probe("hyena").position();
    scenario
        .probe("satyr")
        .d20_force_outcome(MELEE_ATTACK_ROLL, HIT)
        .act("action.melee_attack")
        .target_entity("hyena")
        .perform();
    scenario
        .probe("hyena")
        .assert_position(start, Length::new::<foot>(0.1));
}

#[test]
fn a_repeat_save_against_a_spell_keeps_the_spell_and_magic_resistance() {
    // Review findings 10 and 11 on core #126 and table #773: Hold Person's repeat
    // save at the end of each of the target's turns is still a save against the
    // spell, so it carries the spell's action and Magic Resistance gives it
    // Advantage, as it gave the first one
    let hold_person = ActionId::from_str("nat20_core::action.hold_person").unwrap();
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_hero("warlock", "hero.warlock")
        .level(4)
        .position([3.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("fighter")
        .apply_effect("effect.monster.magic_resistance")
        .d20_force_outcome(WIS_SAVE, D20CheckOutcome::Failure);
    scenario
        .probe("warlock")
        .act("action.hold_person")
        .target_entity("fighter")
        .perform();
    scenario
        .probe("fighter")
        .assert_effect("effect.spell.hold_person");
    scenario.probe("fighter").end_turn();
    scenario
        .probe("fighter")
        .assert_effect("effect.spell.hold_person");

    let saves: Vec<(Option<ActionId>, RollMode)> = scenario
        .event_filter()
        .actor("fighter")
        .filter()
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { result, .. } if result.check.kind() == &WIS_SAVE => {
                Some((
                    result.check.action().cloned(),
                    result.advantage_tracker().roll_mode(),
                ))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        saves,
        vec![
            (Some(hold_person.clone()), RollMode::Advantage),
            (Some(hold_person), RollMode::Advantage),
        ],
        "the first save and its repeat"
    );
}
