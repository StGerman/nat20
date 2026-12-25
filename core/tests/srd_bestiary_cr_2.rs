//! The SRD bestiary's CR 2 blocks (MON-19): Awakened Tree, Berserker, Giant
//! Boar, Giant Elk, Minotaur Skeleton, Ogre, Plesiosaurus, Polar Bear,
//! Rhinoceros and Saber-Toothed Tiger, and the Giant Constrictor Snake (ENG-68
//! part 5, whose Multiattack uses Constrict; its rule tests are in
//! `multiattack_actions.rs`), and the Ankheg (ENG-68 part 6, whose Acid Spray
//! in a Line and grappling Bite are tested in `recharge_attacks_and_line.rs`).
//! The Allosaurus (ENG-68 part 7, whose Claws after a charge grant a Bite;
//! tested in `follow_up_and_mark.rs`) lands too, and the Animated Rug of
//! Smothering (ENG-68 part 16, whose Smother is tested in
//! `swallow_and_smother.rs`), the Ettercap and the Centaur Trooper (ENG-68
//! parts 17 and 18, whose Web Strand, Reel and Trampling Charge are tested in
//! `web_and_trample.rs`), and the Sea Hag (ENG-68 part 19, whose Vile
//! Appearance and Death Glare are tested in `aura_and_shape_shift.rs`), and the
//! Mimic (ENG-68 part 21, whose Bite, Pseudopod, Shape-Shift and Adhesive are
//! tested in `adhesive_and_object_form.rs`), and the Cultist Fanatic (ENG-64,
//! whose spells are tested in `monster_spellcasting.rs`). The Ogre
//! Zombie landed
//! earlier and keeps its tests where they are. `stat_blocks_match_the_srd`
//! already compares their numbers; this file compares each attack's bonus,
//! damage dice and damage type, as the engine derives them from the block, with
//! the seed's `attacks` (B5), and tests each trait or action that lays a
//! condition or uses a rule (B6).

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionContext,
        d20::{AdvantageType, D20CheckDC, D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageResistances, DamageType, MitigationOperation},
        id::EffectId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::{ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    engine::event::EventKind,
    systems,
    test_utils::{fixtures, scenario::Scenario},
};

/// Block id -> seed row.
const CR_2: &[(&str, &str)] = &[
    ("allosaurus", "allosaurus"),
    ("animated_rug_of_smothering", "animated-rug-of-smothering"),
    ("ankheg", "ankheg"),
    ("awakened_tree", "awakened-tree"),
    ("berserker", "berserker"),
    ("centaur_trooper", "centaur-trooper"),
    ("cultist_fanatic", "cultist-fanatic"),
    ("ettercap", "ettercap"),
    ("giant_boar", "giant-boar"),
    ("giant_constrictor_snake", "giant-constrictor-snake"),
    ("giant_elk", "giant-elk"),
    ("mimic", "mimic"),
    ("minotaur_skeleton", "minotaur-skeleton"),
    ("ogre", "ogre"),
    ("plesiosaurus", "plesiosaurus"),
    ("polar_bear", "polar-bear"),
    ("rhinoceros", "rhinoceros"),
    ("saber_toothed_tiger", "saber-toothed-tiger"),
    ("sea_hag", "sea-hag"),
];

const PRONE: &str = "effect.condition.prone";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

#[test]
fn cr_2_attacks_match_the_srd() {
    common::attacks_match_the_srd(CR_2);
}

/// A level 5 fighter at the origin and `monster` beside it.
fn fighter_and(monster: &str) -> Scenario {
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
    scenario
}

/// A melee attack by the attacker on the fighter, the roll forced.
fn melee(scenario: &mut Scenario, outcome: D20CheckOutcome) {
    scenario
        .probe("attacker")
        .d20_force_outcome(MELEE_ATTACK_ROLL, outcome)
        .act("action.melee_attack")
        .context_filter(|context, _| {
            context == &ActionContext::melee_weapon(EquipmentSlot::MeleeMainHand)
        })
        .target_entity("fighter")
        .perform();
}

#[test]
fn the_polar_bear_and_the_saber_toothed_tiger_make_two_rend_attacks() {
    // SRD 5.2.1, Polar Bear: "The bear makes two Rend attacks." Saber-Toothed
    // Tiger: "The tiger makes two Rend attacks."
    for monster in ["monster.polar_bear", "monster.saber_toothed_tiger"] {
        let mut scenario = fighter_and(monster);
        melee(&mut scenario, D20CheckOutcome::Failure);
        assert_eq!(
            scenario.probe("attacker").resource("resource.action"),
            0,
            "{monster}"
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
}

#[test]
fn the_ogre_holds_its_greatclub_and_a_javelin_and_attacks_once() {
    // SRD 5.2.1, Ogre: a Greatclub and a Javelin action, no Multiattack. Core
    // holds a Javelin in the other hand; the two others are carried.
    let mut scenario = fighter_and("monster.ogre");
    let ogre = scenario.entity("attacker");
    let names = {
        let loadout = systems::loadout::loadout(&scenario.engine_state.world, ogre);
        [EquipmentSlot::MeleeMainHand, EquipmentSlot::MeleeOffHand].map(|slot| {
            loadout
                .weapon_in_hand(&slot)
                .map(|weapon| weapon.item().name.clone())
        })
    };
    assert_eq!(
        names,
        [Some("Greatclub".to_string()), Some("Javelin".to_string())]
    );
    melee(&mut scenario, D20CheckOutcome::Failure);
    scenario
        .probe("attacker")
        .assert_action_unavailable("action.melee_attack");
}

/// A level 5 fighter at x = 12 meters and `monster` at `x`, each on its own
/// turn clock.
fn charger_and_fighter(monster: &str, x: f32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([12.0, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("attacker", monster)
        .position([x, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// The radius of a spawned creature's space, as the engine shapes it.
fn radius(scenario: &Scenario, handle: &str) -> f32 {
    let shape = systems::geometry::get_shape(&scenario.engine_state.world, scenario.entity(handle))
        .unwrap();
    shape.shape.as_capsule().unwrap().radius
}

/// Hits the fighter once after a 20+ foot charge and once standing still, and
/// checks the damage against each range and Prone against the charge.
fn charge(monster: &str, still: (u32, u32), charged: (u32, u32)) {
    let probe = charger_and_fighter(monster, 0.0);
    let reach = radius(&probe, "attacker") + radius(&probe, "fighter") + 0.5;
    let end = 12.0 - reach;
    for walk in [true, false] {
        let mut scenario = charger_and_fighter(monster, if walk { end - 8.0 } else { end });
        if walk {
            scenario.movement("attacker", [end, 0.0, 0.0]);
        }
        let before = scenario.probe("fighter").hp();
        melee(&mut scenario, D20CheckOutcome::Success);
        let lost = before - scenario.probe("fighter").hp();
        let (low, high) = if walk { charged } else { still };
        assert!(
            (low..=high).contains(&lost),
            "{monster} charged: {walk}, lost {lost}"
        );
        assert_eq!(
            scenario.probe("fighter").has_effect(PRONE),
            walk,
            "{monster} charged: {walk}"
        );
    }
}

#[test]
fn the_giant_boar_s_charge_deals_2d6_more_and_knocks_its_target_prone() {
    // SRD 5.2.1, Giant Boar, Gore: "If the target is a Large or smaller
    // creature and the boar moved 20+ feet straight toward it immediately
    // before the hit, the target takes an extra 7 (2d6) Piercing damage and has
    // the Prone condition."
    charge("monster.giant_boar", (5, 15), (7, 27));
}

#[test]
fn the_giant_elk_s_charge_deals_2d4_more_and_knocks_its_target_prone() {
    // SRD 5.2.1, Giant Elk, Ram: "Hit: 11 (2d6 + 4) Bludgeoning damage plus 5
    // (2d4) Radiant damage. If the target is a Huge or smaller creature and the
    // elk moved 20+ feet straight toward it immediately before the hit, the
    // target takes an extra 5 (2d4) Bludgeoning damage and has the Prone
    // condition."
    charge("monster.giant_elk", (8, 24), (10, 32));
}

#[test]
fn the_minotaur_skeleton_s_charge_deals_2d8_more_and_knocks_its_target_prone() {
    // SRD 5.2.1, Minotaur Skeleton, Gore: "If the target is a Large or smaller
    // creature and the skeleton moved 20+ feet straight toward it immediately
    // before the hit, the target takes an extra 9 (2d8) Piercing damage and has
    // the Prone condition."
    charge("monster.minotaur_skeleton", (6, 16), (8, 32));
}

#[test]
fn the_rhinoceros_s_charge_deals_2d8_more_and_knocks_its_target_prone() {
    // SRD 5.2.1, Rhinoceros, Gore: "If target is a Large or smaller creature and
    // the rhinoceros moved 20+ feet straight toward it immediately before the
    // hit, the target takes an extra 9 (2d8) Piercing damage and has the Prone
    // condition."
    charge("monster.rhinoceros", (7, 21), (9, 37));
}

/// The advantage `effect` gives the attacker's melee attack on the fighter.
fn melee_advantage(scenario: &mut Scenario, effect: &str) -> Option<AdvantageType> {
    let preview = scenario.probe("attacker").preview_attack_roll(
        "fighter",
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
    );
    preview
        .advantage_tracker()
        .summary()
        .get(&ModifierSource::Effect(EffectId::from(effect)))
        .cloned()
}

#[test]
fn the_giant_boar_has_advantage_on_melee_attack_rolls_only_while_bloodied() {
    // SRD 5.2.1, Giant Boar, Bloodied Fury: "The boar has Advantage on melee
    // attack rolls while it is Bloodied." 42 Hit Points: 22 is above half.
    const FURY: &str = "effect.monster.giant_boar_bloodied_fury";
    let mut scenario = fighter_and("monster.giant_boar");
    assert_eq!(melee_advantage(&mut scenario, FURY), None, "unhurt");
    scenario
        .probe("attacker")
        .damage(20, DamageType::Bludgeoning);
    assert_eq!(melee_advantage(&mut scenario, FURY), None, "22 of 42");
    scenario
        .probe("attacker")
        .damage(1, DamageType::Bludgeoning);
    assert_eq!(
        melee_advantage(&mut scenario, FURY),
        Some(AdvantageType::Advantage),
        "Bloodied"
    );
}

/// The roll mode of the berserker's next Dexterity saving throw.
fn berserker_save_mode(scenario: &mut Scenario) -> RollMode {
    let saving_throw = SavingThrowKind::Ability(Ability::Dexterity);
    scenario
        .probe("attacker")
        .d20_check(&D20CheckDC::SavingThrow {
            saving_throw,
            dc: ModifierMap::from(ModifierSource::Custom("Test DC".to_string()), 15).evaluate(),
        });
    scenario
        .event_filter()
        .actor("attacker")
        .filter()
        .iter()
        .find_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { result, .. }
                if result.check.kind() == &D20CheckKind::SavingThrow(saving_throw) =>
            {
                Some(result.advantage_tracker().roll_mode())
            }
            _ => None,
        })
        .expect("a saving throw was made")
}

#[test]
fn the_berserker_has_advantage_on_attacks_and_saves_only_while_bloodied() {
    // SRD 5.2.1, Berserker, Bloodied Frenzy: "While Bloodied, the berserker has
    // Advantage on attack rolls and saving throws." 67 Hit Points: 34 is above
    // half.
    const FRENZY: &str = "effect.monster.bloodied_frenzy";
    let mut scenario = fighter_and("monster.berserker");
    scenario
        .probe("attacker")
        .damage(33, DamageType::Bludgeoning);
    assert_eq!(melee_advantage(&mut scenario, FRENZY), None, "34 of 67");
    assert_eq!(berserker_save_mode(&mut scenario), RollMode::Normal);

    let mut scenario = fighter_and("monster.berserker");
    scenario
        .probe("attacker")
        .damage(34, DamageType::Bludgeoning);
    assert_eq!(
        melee_advantage(&mut scenario, FRENZY),
        Some(AdvantageType::Advantage),
        "Bloodied"
    );
    assert_eq!(berserker_save_mode(&mut scenario), RollMode::Advantage);
}

#[test]
fn the_saber_toothed_tiger_disengages_as_a_bonus_action() {
    // SRD 5.2.1, Saber-Toothed Tiger, Nimble Escape: "The tiger takes the
    // Disengage or Hide action." Only the Disengage half is modelled; Hide is
    // out of scope.
    let mut scenario = fighter_and("monster.saber_toothed_tiger");
    scenario
        .probe("attacker")
        .assert_action_available("action.monster.nimble_escape")
        .act("action.monster.nimble_escape")
        .perform();
    scenario.probe("attacker").assert_effect("effect.disengage");
}

fn operation(block: &str, damage_type: DamageType) -> Option<MitigationOperation> {
    let mut engine_state = fixtures::engine::engine_state();
    let entity = common::spawn(&mut engine_state, block);
    systems::helpers::get_component::<DamageResistances>(&engine_state.world, entity)
        .effective_resistance(damage_type)
        .map(|effect| effect.operation)
}

#[test]
fn the_cr_2_blocks_resist_and_are_vulnerable_as_the_srd_says() {
    use MitigationOperation::{Immunity, Resistance, Vulnerability};
    for (block, damage_type, expected) in [
        ("awakened_tree", DamageType::Fire, Some(Vulnerability)),
        ("awakened_tree", DamageType::Bludgeoning, Some(Resistance)),
        ("awakened_tree", DamageType::Piercing, Some(Resistance)),
        ("awakened_tree", DamageType::Slashing, None),
        ("giant_elk", DamageType::Necrotic, Some(Resistance)),
        ("giant_elk", DamageType::Radiant, Some(Resistance)),
        ("giant_elk", DamageType::Fire, None),
        ("minotaur_skeleton", DamageType::Poison, Some(Immunity)),
        (
            "minotaur_skeleton",
            DamageType::Bludgeoning,
            Some(Vulnerability),
        ),
        ("polar_bear", DamageType::Cold, Some(Resistance)),
        ("polar_bear", DamageType::Fire, None),
    ] {
        assert_eq!(
            operation(block, damage_type),
            expected,
            "{block} {damage_type:?}"
        );
    }
}

#[test]
fn the_minotaur_skeleton_refuses_the_poisoned_condition() {
    let mut scenario = fighter_and("monster.minotaur_skeleton");
    scenario
        .probe("attacker")
        .apply_effect("effect.condition.poisoned")
        .assert_no_effect("effect.condition.poisoned");
}

#[test]
fn the_cr_2_blocks_see_in_the_dark_as_far_as_the_srd_says() {
    for (block, feet) in [
        ("awakened_tree", 0),
        ("berserker", 0),
        ("giant_boar", 0),
        ("giant_elk", 90),
        ("minotaur_skeleton", 60),
        ("ogre", 60),
        ("plesiosaurus", 0),
        ("polar_bear", 60),
        ("rhinoceros", 0),
        ("saber_toothed_tiger", 60),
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
