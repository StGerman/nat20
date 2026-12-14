//! The SRD bestiary's fear and swarms (MON-23): Mummy (CR 3), Quasit (CR 1),
//! Swarm of Crawling Claws (CR 3) and Swarm of Venomous Snakes (CR 2).
//! `stat_blocks_match_the_srd` already compares their numbers; this file
//! compares each attack and save action with the seed (B5), and tests each
//! action or trait that lays a condition or uses a rule of the box (B6).

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionContext,
        d20::{D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageType},
        health::bloodied,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::{ModifierKindResult, ModifierSource},
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    engine::event::EventKind,
    systems::{self, time::RestKind},
    test_utils::{fixtures, scenario::Scenario},
};

/// Block id -> seed row.
const BLOCKS: &[(&str, &str)] = &[
    ("mummy", "mummy"),
    ("quasit", "quasit"),
    ("swarm_of_crawling_claws", "swarm-of-crawling-claws"),
    ("swarm_of_venomous_snakes", "swarm-of-venomous-snakes"),
];

const FRIGHTENED: &str = "effect.condition.frightened";
const POISONED: &str = "effect.condition.poisoned";
const PRONE: &str = "effect.condition.prone";
const GLARE: &str = "action.monster.mummy_dreadful_glare";
const SCARE: &str = "action.monster.quasit_scare";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const WIS_SAVE: D20CheckKind = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));
const MAIN: EquipmentSlot = EquipmentSlot::MeleeMainHand;

#[test]
fn mon_23_attacks_and_save_actions_match_the_srd() {
    common::attacks_match_the_srd(BLOCKS);
}

#[test]
fn the_swarms_lower_dice_are_the_seed_s_alternative_damage() {
    // The rider's replacing dice are the seed's "alternative_damage" without its
    // ability modifier, which the weapon keeps
    let seed = common::seed();
    let mut engine_state = fixtures::engine::engine_state();
    for (block, row) in [
        ("swarm_of_crawling_claws", "swarm-of-crawling-claws"),
        ("swarm_of_venomous_snakes", "swarm-of-venomous-snakes"),
    ] {
        let swarm = common::spawn(&mut engine_state, block);
        let riders: Vec<(String, serde_json::Value)> =
            systems::effects::effects(&engine_state.world, swarm)
                .values()
                .filter_map(|instance| instance.effect().attack_rider.clone())
                .filter_map(|rider| rider.damage)
                .filter(|damage| damage.replaces)
                .map(|damage| {
                    (
                        damage.dice.to_string(),
                        serde_json::to_value(damage.damage_type).unwrap(),
                    )
                })
                .collect();
        let stated: Vec<(String, serde_json::Value)> =
            seed[row]["attacks"][0]["alternative_damage"]
                .as_array()
                .unwrap()
                .iter()
                .map(|part| {
                    let dice = part["dice"].as_str().unwrap();
                    let dice = dice.split(" + ").next().unwrap().to_string();
                    (dice, part["type"].clone())
                })
                .collect();
        assert_eq!(riders, stated, "{block}");
    }
}

/// A level 5 Fighter at the origin and `monster` beside it.
fn fighter_and(monster: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", monster)
        .position([1.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// A hit by the attacker on `target` with its main-hand weapon.
fn hit(scenario: &mut Scenario, target: &str) {
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(MAIN))
        .target_entity(target)
        .perform();
}

/// Like [`hit`], for an attack the attacker can't make.
fn hit_fails(scenario: &mut Scenario, target: &str) {
    scenario
        .probe("attacker")
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(MAIN))
        .target_entity(target)
        .assert_perform_fails();
}

/// The attacker's save action at the fighter, whose Wisdom save has `outcome`.
fn wisdom_action(scenario: &mut Scenario, action: &str, outcome: D20CheckOutcome) {
    scenario
        .probe("fighter")
        .d20_force_outcome(WIS_SAVE, outcome);
    scenario
        .probe("attacker")
        .act(action)
        .target_entity("fighter")
        .perform();
}

/// Puts the attacker and the fighter in an encounter, the attacker first.
fn fight(scenario: &mut Scenario) {
    scenario
        .encounter()
        .initiative_order(vec!["attacker", "fighter"])
        .build();
    while current(scenario) != scenario.entity("attacker") {
        end_current_turn(scenario);
    }
}

/// Whose turn it is in the encounter.
fn current(scenario: &Scenario) -> hecs::Entity {
    let attacker = scenario.entity("attacker");
    scenario
        .engine_state
        .encounter_for_entity(attacker)
        .unwrap()
        .current_entity()
}

/// Ends the turn of whoever's turn it is in the encounter.
fn end_current_turn(scenario: &mut Scenario) {
    let entity = current(scenario);
    systems::combat::end_turn(&mut scenario.engine_state, entity);
    scenario.update(0.0);
}

#[test]
fn the_mummy_makes_two_rotting_fist_attacks() {
    // SRD 5.2.1, Mummy, Multiattack: "The mummy makes two Rotting Fist attacks
    // and uses Dreadful Glare." The glare in the same action is not modelled
    let mut scenario = fighter_and("monster.mummy");
    hit(&mut scenario, "fighter");
    assert_eq!(scenario.probe("attacker").resource("resource.action"), 0);
    hit(&mut scenario, "fighter");
    scenario
        .event_filter()
        .actor("attacker")
        .action_performed("action.melee_attack")
        .assert_event_count(2);
    hit_fails(&mut scenario, "fighter");
}

#[test]
fn the_mummy_s_dreadful_glare_frightens_on_a_failed_dc_11_wisdom_save() {
    // SRD 5.2.1, Mummy, Dreadful Glare: "Wisdom Saving Throw: DC 11, one
    // creature the mummy can see within 60 feet. Failure: The target has the
    // Frightened condition until the end of the mummy's next turn."
    let mut scenario = fighter_and("monster.mummy");
    fight(&mut scenario);
    wisdom_action(&mut scenario, GLARE, D20CheckOutcome::Failure);
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(WIS_SAVE, 11)
        .assert_event();
    scenario.probe("fighter").assert_effect(FRIGHTENED);
    // Not at the end of the turn it glared in, nor at the start of its next
    let mummy = scenario.entity("attacker");
    if current(&scenario) == mummy {
        end_current_turn(&mut scenario);
    }
    while current(&scenario) != mummy {
        scenario.probe("fighter").assert_effect(FRIGHTENED);
        end_current_turn(&mut scenario);
    }
    scenario.probe("fighter").assert_effect(FRIGHTENED);
    // At the end of its next turn
    end_current_turn(&mut scenario);
    scenario.probe("fighter").assert_no_effect(FRIGHTENED);
}

#[test]
fn the_mummy_s_dreadful_glare_does_nothing_on_a_success() {
    // The 24-hour immunity a success brings is not modelled (design T1)
    let mut scenario = fighter_and("monster.mummy");
    wisdom_action(&mut scenario, GLARE, D20CheckOutcome::Success);
    scenario.probe("fighter").assert_no_effect(FRIGHTENED);
}

#[test]
fn the_quasit_s_rend_poisons_until_the_start_of_its_next_turn() {
    // SRD 5.2.1, Quasit, Rend: "Hit: 5 (1d4 + 3) Slashing damage, and the target
    // has the Poisoned condition until the start of the quasit's next turn."
    let mut scenario = fighter_and("monster.quasit");
    fight(&mut scenario);
    hit(&mut scenario, "fighter");
    scenario.probe("fighter").assert_effect(POISONED);
    // Not at the end of the quasit's turn, nor through the fighter's
    let quasit = scenario.entity("attacker");
    if current(&scenario) == quasit {
        end_current_turn(&mut scenario);
    }
    while current(&scenario) != quasit {
        scenario.probe("fighter").assert_effect(POISONED);
        end_current_turn(&mut scenario);
    }
    // At the start of the quasit's next turn
    scenario.probe("fighter").assert_no_effect(POISONED);
}

#[test]
fn the_quasit_s_scare_frightens_until_a_repeated_dc_10_wisdom_save() {
    // SRD 5.2.1, Quasit, Scare: "Wisdom Saving Throw: DC 10, one creature within
    // 20 feet. Failure: The target has the Frightened condition. At the end of
    // each of its turns, the target repeats the save, ending the effect on
    // itself on a success."
    let mut scenario = fighter_and("monster.quasit");
    wisdom_action(&mut scenario, SCARE, D20CheckOutcome::Failure);
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(WIS_SAVE, 10)
        .assert_event();
    scenario.probe("fighter").assert_effect(FRIGHTENED);

    // A failed repeat at the end of its turn keeps it
    scenario.probe("fighter").end_turn();
    scenario.probe("fighter").assert_effect(FRIGHTENED);

    // A success ends it
    scenario
        .probe("fighter")
        .d20_force_outcome(WIS_SAVE, D20CheckOutcome::Success);
    scenario.probe("fighter").end_turn();
    scenario.probe("fighter").assert_no_effect(FRIGHTENED);
}

#[test]
fn the_quasit_s_scare_is_once_a_day_and_returns_on_a_long_rest() {
    // SRD 5.2.1, Quasit, Scare (1/Day)
    let mut scenario = fighter_and("monster.quasit");
    wisdom_action(&mut scenario, SCARE, D20CheckOutcome::Success);
    scenario.probe("attacker").assert_on_cooldown(SCARE);
    scenario.probe("attacker").end_turn();
    scenario
        .probe("attacker")
        .act(SCARE)
        .target_entity("fighter")
        .assert_perform_fails();
    scenario.probe("attacker").rest(RestKind::Short);
    scenario.probe("attacker").end_turn();
    scenario
        .probe("attacker")
        .act(SCARE)
        .target_entity("fighter")
        .assert_perform_fails();
    scenario.probe("attacker").rest(RestKind::Long);
    scenario.probe("attacker").end_turn();
    wisdom_action(&mut scenario, SCARE, D20CheckOutcome::Failure);
    scenario.probe("fighter").assert_effect(FRIGHTENED);
}

#[test]
fn the_quasit_s_magic_resistance_gives_advantage_on_a_save_against_a_spell() {
    // SRD 5.2.1, Quasit, Magic Resistance: "The quasit has Advantage on saving
    // throws against spells and other magical effects." Thunderwave: a
    // Constitution save
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(7)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("quasit", "monster.quasit")
        .position([1.5, 0.0, 0.0], true)
        .spawn();
    scenario
        .act("wizard", "action.thunderwave")
        .context_spell_level(1)
        .target_point([1.5, 0.0, 0.0])
        .perform();
    let constitution = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));
    let mode = scenario
        .event_filter()
        .actor("quasit")
        .filter()
        .iter()
        .find_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { result, .. } if result.check.kind() == &constitution => {
                Some(result.advantage_tracker().roll_mode())
            }
            _ => None,
        })
        .expect("a saving throw was made");
    assert_eq!(mode, RollMode::Advantage);
}

#[test]
fn the_grasping_hands_knock_a_medium_creature_prone_but_not_a_large_one() {
    // SRD 5.2.1, Swarm of Crawling Claws, Swarm of Grasping Hands: "If the
    // target is a Medium or smaller creature, it has the Prone condition."
    let mut scenario = fighter_and("monster.swarm_of_crawling_claws");
    hit(&mut scenario, "fighter");
    scenario.probe("fighter").assert_effect(PRONE);

    let mut scenario = fighter_and("monster.swarm_of_crawling_claws");
    scenario
        .spawn_monster("ogre", "monster.ogre")
        .position([1.0, 2.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    hit(&mut scenario, "ogre");
    scenario.probe("ogre").assert_no_effect(PRONE);
}

/// The swarm hits the fighter: the dice of the weapon's first damage component.
fn first_dice(scenario: &mut Scenario) -> String {
    hit(scenario, "fighter");
    let swarm = scenario.entity("attacker");
    let rolled = scenario
        .engine_state
        .event_log
        .events
        .iter()
        .rev()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollPerformed { actor, result } if actor.id() == swarm => {
                Some(result.clone())
            }
            _ => None,
        })
        .expect("the swarm hit");
    match rolled.components[0].result.get(&ModifierSource::Base) {
        Some(ModifierKindResult::Dice(dice)) => dice.dice().to_string(),
        other => panic!("unexpected damage {other:?} in {rolled:?}"),
    }
}

#[test]
fn each_swarm_deals_its_lower_dice_while_bloodied() {
    // SRD 5.2.1: the claws' "20 (4d8 + 2) Necrotic damage, or 11 (2d8 + 2)
    // Necrotic damage if the swarm is Bloodied"; the snakes' "8 (1d8 + 4)
    // Piercing damage—or 6 (1d4 + 4) Piercing damage if the swarm is
    // Bloodied—plus 10 (3d6) Poison damage"
    for (block, hit_points, whole, lower, components) in [
        ("monster.swarm_of_crawling_claws", 49, "4d8", "2d8", 1),
        ("monster.swarm_of_venomous_snakes", 36, "1d8", "1d4", 2),
    ] {
        let mut scenario = fighter_and(block);
        let swarm = scenario.entity("attacker");
        assert_eq!(first_dice(&mut scenario), whole, "{block} unhurt");
        scenario
            .probe("attacker")
            .damage(hit_points - hit_points / 2, DamageType::Fire);
        assert!(bloodied::is_bloodied(&scenario.engine_state.world, swarm));
        scenario.probe("attacker").end_turn();
        assert_eq!(first_dice(&mut scenario), lower, "{block} Bloodied");
        let rolled = scenario
            .engine_state
            .event_log
            .events
            .iter()
            .rev()
            .find_map(|event| match &event.kind {
                EventKind::DamageRollPerformed { actor, result } if actor.id() == swarm => {
                    Some(result.components.len())
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(rolled, components, "{block}: the Poison damage stays");
    }
}

#[test]
fn the_blocks_refuse_the_conditions_they_are_immune_to() {
    for (block, conditions) in [
        (
            "monster.mummy",
            &["frightened", "paralyzed", "poisoned", "charmed"][..],
        ),
        (
            "monster.swarm_of_crawling_claws",
            &[
                "charmed",
                "frightened",
                "grappled",
                "incapacitated",
                "paralyzed",
                "poisoned",
                "prone",
                "restrained",
            ][..],
        ),
        (
            "monster.swarm_of_venomous_snakes",
            &[
                "charmed",
                "frightened",
                "grappled",
                "paralyzed",
                "prone",
                "restrained",
            ][..],
        ),
        ("monster.quasit", &["poisoned"][..]),
    ] {
        let mut scenario = fighter_and(block);
        for condition in conditions {
            let effect = format!("effect.condition.{condition}");
            scenario.probe("attacker").apply_effect(effect.as_str());
            scenario.probe("attacker").assert_no_effect(effect.as_str());
        }
    }
}

#[test]
fn the_mummy_s_glare_does_not_frighten_a_creature_immune_to_frightened() {
    // A creature immune to Frightened (another mummy) is not frightened by it
    let mut scenario = fighter_and("monster.mummy");
    scenario
        .spawn_monster("other", "monster.mummy")
        .position([2.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("other")
        .d20_force_outcome(WIS_SAVE, D20CheckOutcome::Failure);
    scenario
        .probe("attacker")
        .act(GLARE)
        .target_entity("other")
        .perform();
    scenario.probe("other").assert_no_effect(FRIGHTENED);
}
