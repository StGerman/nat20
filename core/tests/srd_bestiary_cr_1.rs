//! The SRD bestiary's CR 1 blocks (MON-18): Animated Armor, Dire Wolf, Spy and
//! Tiger, the Lion (ENG-59), whose Roar's Frightened has its rule tests in
//! `frightened.rs`, and the Pirate (ENG-60), whose Enthralling Panache's Charmed
//! has its rule tests in `charmed.rs`, and the Bugbear Warrior (ENG-68 parts 3
//! and 4), whose thrown Light Hammer and its Advantage against a creature it
//! grapples have their rule tests in `thrown_and_grapple_advantage.rs`, and the
//! Death Dog (ENG-68 part 14), whose Bite's poison is tested in
//! `death_and_poison.rs`, and the Giant Toad (ENG-68 part 15), whose Bite's grapple
//! and Swallow are tested in `swallow_and_smother.rs`, and the Giant Spider
//! (ENG-68 part 17), whose Web is tested in `web_and_trample.rs`. The Brown Bear and the Giant Hyena landed earlier and keep their
//! tests where they are. `stat_blocks_match_the_srd` already compares their
//! numbers; this file compares each attack's bonus, damage dice and damage
//! type, as the engine derives them from the block, with the seed's `attacks`
//! (B5), and tests each trait or action that lays a condition or uses a rule
//! (B6).

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionContext,
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageResistances, DamageType, MitigationOperation},
        id::EffectId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
        species::CreatureSize,
        time::TimeMode,
    },
    systems,
    test_utils::{fixtures, scenario::Scenario},
};
use uom::si::length::foot;

/// Block id -> seed row.
const CR_1: &[(&str, &str)] = &[
    ("animated_armor", "animated-armor"),
    ("bugbear_warrior", "bugbear-warrior"),
    ("death_dog", "death-dog"),
    ("dire_wolf", "dire-wolf"),
    ("giant_spider", "giant-spider"),
    ("giant_toad", "giant-toad"),
    ("lion", "lion"),
    ("pirate", "pirate"),
    ("spy", "spy"),
    ("tiger", "tiger"),
];

const PACK_TACTICS: &str = "effect.monster.pack_tactics";
const PRONE: &str = "effect.condition.prone";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

#[test]
fn cr_1_attacks_match_the_srd() {
    common::attacks_match_the_srd(CR_1);
}

/// A level 5 fighter at the origin and `monster` beside it; with `packmate`, a
/// second one there.
fn fighter_and(monster: &str, packmate: Option<[f32; 3]>) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", monster)
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    if let Some(position) = packmate {
        scenario
            .spawn_monster("packmate", monster)
            .position(position, false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    scenario
}

/// A melee attack by the attacker on the fighter, the roll forced.
fn melee(scenario: &mut Scenario, outcome: D20CheckOutcome) {
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, outcome)
        .act("action.melee_attack")
        .target_entity("fighter")
        .perform();
}

#[test]
fn the_animated_armor_makes_two_slam_attacks() {
    // SRD 5.2.1, Animated Armor: "The armor makes two Slam attacks."
    let mut scenario = fighter_and("monster.animated_armor", None);
    melee(&mut scenario, D20CheckOutcome::Failure);
    assert_eq!(scenario.probe("attacker").resource("resource.action"), 0);
    assert_eq!(
        scenario.probe("attacker").resource("resource.extra_attack"),
        1
    );
    melee(&mut scenario, D20CheckOutcome::Failure);
    scenario
        .event_filter()
        .actor("attacker")
        .action_performed("action.melee_attack")
        .assert_event_count(2);
    scenario
        .probe("attacker")
        .assert_action_unavailable("action.melee_attack");
}

fn operation(block: &str, damage_type: DamageType) -> Option<MitigationOperation> {
    let mut engine_state = fixtures::engine::engine_state();
    let entity = common::spawn(&mut engine_state, block);
    systems::helpers::get_component::<DamageResistances>(&engine_state.world, entity)
        .effective_resistance(damage_type)
        .map(|effect| effect.operation)
}

#[test]
fn the_animated_armor_is_immune_to_poison_and_psychic_damage() {
    for damage_type in [DamageType::Poison, DamageType::Psychic] {
        assert_eq!(
            operation("animated_armor", damage_type),
            Some(MitigationOperation::Immunity),
            "{damage_type:?}"
        );
    }
    assert_eq!(operation("animated_armor", DamageType::Bludgeoning), None);
}

#[test]
fn the_animated_armor_refuses_the_conditions_it_is_immune_to() {
    for condition in [
        "charmed",
        "deafened",
        "frightened",
        "paralyzed",
        "petrified",
        "poisoned",
    ] {
        let effect = format!("effect.condition.{condition}");
        let mut scenario = fighter_and("monster.animated_armor", None);
        scenario
            .probe("attacker")
            .apply_effect(effect.as_str())
            .assert_no_effect(effect.as_str());
    }
}

fn pack_tactics(scenario: &mut Scenario) -> (Option<AdvantageType>, RollMode) {
    let preview = scenario.probe("attacker").preview_attack_roll(
        "fighter",
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
    );
    let tracker = preview.advantage_tracker();
    (
        tracker
            .summary()
            .get(&ModifierSource::Effect(EffectId::from(PACK_TACTICS)))
            .cloned(),
        tracker.roll_mode(),
    )
}

#[test]
fn the_dire_wolf_has_advantage_beside_an_ally() {
    // SRD 5.2.1, Dire Wolf, Pack Tactics: "The wolf has Advantage on an attack
    // roll against a creature if at least one of the wolf's allies is within 5
    // feet of the creature and the ally doesn't have the Incapacitated
    // condition."
    let mut scenario = fighter_and("monster.dire_wolf", Some([-1.0, 0.0, 0.0]));
    assert_eq!(
        pack_tactics(&mut scenario),
        (Some(AdvantageType::Advantage), RollMode::Advantage)
    );

    let mut scenario = fighter_and("monster.dire_wolf", Some([10.0, 0.0, 0.0]));
    assert_eq!(pack_tactics(&mut scenario).0, None);

    let mut scenario = fighter_and("monster.dire_wolf", None);
    assert_eq!(pack_tactics(&mut scenario).0, None);
}

/// `monster` next to a fighter of `size`. A Huge fighter makes the monster Huge
/// too: core measures reach between body centres, and a Huge body's centre is
/// out of a Large creature's 5 ft reach. The monster's own size is not part of
/// the rule.
fn sized_fighter_and(monster: &str, size: CreatureSize) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", monster)
        .position([2.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let fighter = scenario.entity("fighter");
    let attacker = scenario.entity("attacker");
    let attacker_size = size.clone().max(CreatureSize::Large);
    systems::helpers::set_component(&mut scenario.engine_state.world, fighter, size);
    systems::helpers::set_component(&mut scenario.engine_state.world, attacker, attacker_size);
    scenario
}

#[test]
fn the_dire_wolf_s_bite_and_the_tiger_s_rend_knock_a_large_creature_prone() {
    // SRD 5.2.1, Dire Wolf, Bite, and Tiger, Rend: "If the target is a Large or
    // smaller creature, it has the Prone condition." No saving throw.
    for monster in ["monster.dire_wolf", "monster.tiger"] {
        let mut scenario = sized_fighter_and(monster, CreatureSize::Large);
        melee(&mut scenario, D20CheckOutcome::Success);
        scenario.probe("fighter").assert_effect(PRONE);

        let mut scenario = sized_fighter_and(monster, CreatureSize::Huge);
        let hp = scenario.probe("fighter").hp();
        melee(&mut scenario, D20CheckOutcome::Success);
        // The attack hit; only the size kept the target standing
        assert!(scenario.probe("fighter").hp() < hp, "{monster}");
        scenario.probe("fighter").assert_no_effect(PRONE);

        let mut scenario = sized_fighter_and(monster, CreatureSize::Medium);
        melee(&mut scenario, D20CheckOutcome::Failure);
        scenario.probe("fighter").assert_no_effect(PRONE);
    }
}

#[test]
fn the_tiger_disengages_as_a_bonus_action() {
    // SRD 5.2.1, Tiger, Nimble Escape: "The tiger takes the Disengage or Hide
    // action." Only the Disengage half is modelled; Hide is out of scope.
    let mut scenario = fighter_and("monster.tiger", None);
    scenario
        .probe("attacker")
        .assert_action_available("action.monster.nimble_escape")
        .act("action.monster.nimble_escape")
        .perform();
    scenario.probe("attacker").assert_effect("effect.disengage");
    scenario
        .probe("attacker")
        .assert_action_unavailable("action.monster.nimble_escape");
}

#[test]
fn the_spy_dashes_as_a_bonus_action() {
    // SRD 5.2.1, Spy, Cunning Action: "The spy takes the Dash, Disengage, or
    // Hide action." The Dash half doubles its Speed this turn and spends the
    // Bonus Action, so the Disengage half is gone with it.
    let mut scenario = fighter_and("monster.spy", None);
    let before = scenario.probe("attacker").movement_speed().get::<foot>();
    scenario
        .probe("attacker")
        .assert_action_available("action.monster.cunning_action_dash")
        .assert_action_available("action.monster.nimble_escape")
        .act("action.monster.cunning_action_dash")
        .perform();
    let after = scenario.probe("attacker").movement_speed().get::<foot>();
    assert!((before - 30.0).abs() < 0.5, "{before}");
    assert!((after - 60.0).abs() < 0.5, "{after}");
    assert_eq!(scenario.probe("attacker").resource("resource.action"), 1);
    scenario
        .probe("attacker")
        .assert_action_unavailable("action.monster.cunning_action_dash")
        .assert_action_unavailable("action.monster.nimble_escape");
}

#[test]
fn the_spy_disengages_as_a_bonus_action() {
    let mut scenario = fighter_and("monster.spy", None);
    scenario
        .probe("attacker")
        .act("action.monster.nimble_escape")
        .perform();
    scenario.probe("attacker").assert_effect("effect.disengage");
    scenario
        .probe("attacker")
        .assert_action_unavailable("action.monster.cunning_action_dash");
}

#[test]
fn the_cr_1_blocks_see_in_the_dark_as_far_as_the_srd_says() {
    for (block, feet) in [
        ("animated_armor", 0),
        ("bugbear_warrior", 60),
        ("dire_wolf", 60),
        ("lion", 60),
        ("pirate", 0),
        ("spy", 0),
        ("tiger", 60),
    ] {
        let mut engine_state = fixtures::engine::engine_state();
        let entity = common::spawn(&mut engine_state, block);
        assert_eq!(
            systems::vision::darkvision_feet(&engine_state, entity),
            feet,
            "{block}"
        );
    }
}

#[test]
fn the_lion_makes_two_rend_attacks() {
    // SRD 5.2.1, Lion, Multiattack: "The lion makes two Rend attacks."
    let mut scenario = fighter_and("monster.lion", None);
    melee(&mut scenario, D20CheckOutcome::Failure);
    assert_eq!(
        scenario.probe("attacker").resource("resource.extra_attack"),
        1
    );
    melee(&mut scenario, D20CheckOutcome::Failure);
    scenario
        .event_filter()
        .actor("attacker")
        .action_performed("action.melee_attack")
        .assert_event_count(2);
    scenario
        .probe("attacker")
        .assert_action_unavailable("action.melee_attack");
}

#[test]
fn the_lion_has_advantage_beside_an_ally() {
    // SRD 5.2.1, Lion, Pack Tactics: "The lion has Advantage on an attack roll
    // against a creature if at least one of the lion's allies is within 5 feet
    // of the creature and the ally doesn't have the Incapacitated condition."
    let mut scenario = fighter_and("monster.lion", Some([-1.0, 0.0, 0.0]));
    assert_eq!(
        pack_tactics(&mut scenario),
        (Some(AdvantageType::Advantage), RollMode::Advantage)
    );

    let mut scenario = fighter_and("monster.lion", None);
    assert_eq!(pack_tactics(&mut scenario).0, None);
}

#[test]
fn the_lion_s_roar_frightens_on_a_failed_dc_11_wisdom_save() {
    // SRD 5.2.1, Lion, Roar: "Wisdom Saving Throw: DC 11, one creature within
    // 15 feet. Failure: The target has the Frightened condition until the start
    // of the lion's next turn."
    let mut scenario = fighter_and("monster.lion", None);
    let wisdom = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));
    scenario
        .probe("fighter")
        .d20_force_outcome(wisdom.clone(), D20CheckOutcome::Failure);
    scenario
        .probe("attacker")
        .act("action.monster.lion_roar")
        .target_entity("fighter")
        .perform();
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(wisdom, 11)
        .assert_event();
    scenario
        .probe("fighter")
        .assert_effect("effect.condition.frightened");
    // Its end at the lion's next turn is frightened.rs's Fr3, in a fight
}

#[test]
fn the_pirate_makes_two_dagger_attacks() {
    // SRD 5.2.1, Pirate, Multiattack: "The pirate makes two Dagger attacks."
    let mut scenario = fighter_and("monster.pirate", None);
    let stab = |scenario: &mut Scenario| {
        scenario
            .probe("attacker")
            .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure)
            .act("action.melee_attack")
            .context_filter(|context, _| {
                context == &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
            })
            .target_entity("fighter")
            .perform();
    };
    stab(&mut scenario);
    assert_eq!(
        scenario.probe("attacker").resource("resource.extra_attack"),
        1
    );
    stab(&mut scenario);
    scenario
        .event_filter()
        .actor("attacker")
        .action_performed("action.melee_attack")
        .assert_event_count(2);
    scenario
        .probe("attacker")
        .assert_action_unavailable("action.melee_attack");
}

#[test]
fn the_pirate_s_enthralling_panache_charms_on_a_failed_dc_12_wisdom_save() {
    // SRD 5.2.1, Pirate, Enthralling Panache: "Wisdom Saving Throw: DC 12, one
    // creature the pirate can see within 30 feet. Failure: The target has the
    // Charmed condition until the start of the pirate's next turn."
    let wisdom = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));
    for (save, charmed) in [
        (D20CheckOutcome::Failure, true),
        (D20CheckOutcome::Success, false),
    ] {
        let mut scenario = fighter_and("monster.pirate", None);
        scenario
            .probe("fighter")
            .d20_force_outcome(wisdom.clone(), save);
        scenario
            .probe("attacker")
            .act("action.monster.pirate_enthralling_panache")
            .target_entity("fighter")
            .perform();
        scenario
            .event_filter()
            .actor("fighter")
            .d20_dc(wisdom.clone(), 12)
            .assert_event();
        if charmed {
            scenario
                .probe("fighter")
                .assert_effect("effect.condition.charmed");
        } else {
            scenario
                .probe("fighter")
                .assert_no_effect("effect.condition.charmed");
        }
    }
    // Its end at the pirate's next turn is charmed.rs's Fr3, in a fight
}
