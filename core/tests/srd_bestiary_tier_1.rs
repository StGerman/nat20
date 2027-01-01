//! The stat blocks of tier 1 in the world (nat20-table, DAT-15): Druid, Dryad, Green Hag, Lamia,
//! Priest and Priest Acolyte. `stat_blocks_match_the_srd` compares their numbers; this file
//! compares their attacks and DCs with the seed (B5) and tests what each block does (B6). The
//! terms a block sets for a spell have their own tests in `stat_block_spell_terms.rs`.

mod common;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::AttackSource,
        id::MonsterId,
        items::equipment::weapon::WeaponKind,
        resource::RechargeRule,
        saving_throw::SavingThrowKind,
        time::TimeMode,
    },
    registry::registry::MonstersRegistry,
    systems,
    test_utils::{
        fixtures,
        scenario::{Operator, Scenario},
    },
};
use rstest::rstest;

/// Block id -> seed row.
const BLOCKS: &[(&str, &str)] = &[
    ("druid", "druid"),
    ("dryad", "dryad"),
    ("green_hag", "green-hag"),
    ("lamia", "lamia"),
    ("priest", "priest"),
    ("priest_acolyte", "priest-acolyte"),
];

const MELEE: &str = "action.melee_attack";
const RANGED: &str = "action.ranged_attack";
const TOUCH: &str = "action.monster.lamia_corrupting_touch";
const CURSE: &str = "effect.monster.lamia_corrupting_touch";
const CHARMED: &str = "effect.condition.charmed";
const POISONED: &str = "effect.condition.poisoned";
const CHARM_MONSTER: &str = "action.charm_monster";
const AID: &str = "resource.monster.divine_aid";
const WISDOM_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));

/// `block` at the origin with a fighter and a cleric in its reach, each turn-based and out of a
/// fight; what it attacks it misses, and who saves against it fails
fn block_and_heroes(block: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("monster", &format!("monster.{block}"))
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    for (hero, at) in [("fighter", [1.0, 0.0, 0.0]), ("cleric", [0.0, 0.0, 1.0])] {
        scenario
            .spawn_hero(hero, &format!("hero.{hero}"))
            .level(4)
            .position(at, false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
        scenario
            .probe(hero)
            .d20_force_outcome(WISDOM_SAVE, D20CheckOutcome::Failure);
    }
    for kind in [WeaponKind::Melee, WeaponKind::Ranged] {
        scenario.probe("monster").d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(kind)),
            D20CheckOutcome::Failure,
        );
    }
    scenario
}

fn act(scenario: &mut Scenario, action: &str, target: &str) {
    scenario
        .probe("monster")
        .act(action)
        .target_entity(target)
        .perform();
}

fn next_turn(scenario: &mut Scenario) {
    let monster = scenario.entity("monster");
    systems::resources::recharge(
        &mut scenario.engine_state.world,
        monster,
        &RechargeRule::Turn,
    );
}

#[test]
fn tier_1_attacks_match_the_srd() {
    common::attacks_match_the_srd(BLOCKS);
}

#[test]
fn the_tier_1_blocks_see_in_the_dark_as_far_as_the_srd_says() {
    for (block, feet) in [
        ("druid", 0),
        ("dryad", 60),
        ("green_hag", 60),
        ("lamia", 60),
        ("priest", 0),
        ("priest_acolyte", 0),
    ] {
        let mut engine_state = fixtures::engine::engine_state();
        let entity = common::spawn(&mut engine_state, block);
        let sees = systems::vision::darkvision_feet(&engine_state, entity);
        assert_eq!(sees, feet, "{block}");
    }
}

/// Each block's spells core has, as the SRD lists them: the level where it names one, and "X/Day"
#[rstest]
#[case(
    "druid",
    "druidcraft, speak_with_animals, thunderwave 2/Day, animal_messenger 1/Day, longstrider 1/Day"
)]
#[case(
    "dryad",
    "animal_friendship, charm_monster, druidcraft, pass_without_trace 1/Day"
)]
#[case(
    "green_hag",
    "dancing_lights, disguise_self, invisibility, minor_illusion, ray_of_sickness at 3"
)]
#[case("lamia", "disguise_self, minor_illusion")]
#[case(
    "priest",
    "light, thaumaturgy, bless 3/Day, healing_word 3/Day, lesser_restoration 3/Day"
)]
#[case(
    "priest_acolyte",
    "light, thaumaturgy, bless 1/Day, healing_word 1/Day, sanctuary 1/Day"
)]
fn the_blocks_list_their_spells(#[case] block: &str, #[case] spells: &str) {
    let id = MonsterId::new("nat20_core", format!("monster.{block}"));
    let definition = MonstersRegistry::get(&id).unwrap();
    let listed: Vec<String> = definition
        .spellcasting
        .as_ref()
        .unwrap()
        .spells
        .iter()
        .map(|spell| {
            let name = spell.id.id().trim_start_matches("spell.");
            let level = spell.level.map(|level| format!(" at {level}"));
            let uses = spell
                .uses
                .as_ref()
                .map(|uses| format!(" {}/Day", uses.per_day));
            format!(
                "{name}{}{}",
                level.unwrap_or_default(),
                uses.unwrap_or_default()
            )
        })
        .collect();
    assert_eq!(listed.join(", "), spells);
}

/// "The druid makes two attacks, using Vine Staff or Verdant Wisp in any combination", and the
/// priest with Mace or Radiant Flame; the hag's are two Claws, and the acolyte makes one attack
#[rstest]
#[case("druid", &[MELEE, RANGED])]
#[case("druid", &[RANGED, RANGED])]
#[case("priest", &[RANGED, MELEE])]
#[case("priest", &[MELEE, MELEE])]
#[case("green_hag", &[MELEE, MELEE])]
#[case("priest_acolyte", &[RANGED])]
fn the_attacks_of_one_action(#[case] block: &str, #[case] attacks: &[&str]) {
    let mut scenario = block_and_heroes(block);
    for attack in attacks {
        act(&mut scenario, attack, "fighter");
    }
    scenario.probe("monster").assert_action_unavailable(MELEE);
}

/// "The dryad makes one Vine Lash or Thorn Burst attack, and it can use Spellcasting to cast
/// Charm Monster"
#[rstest]
#[case(&[MELEE, CHARM_MONSTER])]
#[case(&[RANGED, CHARM_MONSTER])]
#[case(&[CHARM_MONSTER, MELEE])]
fn the_dryad_makes_one_attack_and_charms(#[case] parts: &[&str]) {
    let mut scenario = block_and_heroes("dryad");
    for part in parts {
        let target = match *part {
            CHARM_MONSTER => "cleric",
            _ => "fighter",
        };
        act(&mut scenario, part, target);
    }
    scenario.probe("cleric").assert_effect(CHARMED);
    for part in [MELEE, RANGED, CHARM_MONSTER, "action.animal_friendship"] {
        scenario.probe("monster").assert_action_unavailable(part);
    }
}

/// "(lasts 24 hours; ends early if the dryad casts the spell again)"
#[test]
fn the_dryad_s_charm_lasts_a_day_and_ends_with_the_next() {
    let mut scenario = block_and_heroes("dryad");
    act(&mut scenario, CHARM_MONSTER, "cleric");
    let left = scenario
        .probe("cleric")
        .effect_remaining_turns("effect.spell.charm_monster");
    assert_eq!(left, Some(14_400));
    next_turn(&mut scenario);
    act(&mut scenario, CHARM_MONSTER, "fighter");
    scenario.probe("fighter").assert_effect(CHARMED);
    scenario.probe("cleric").assert_no_effect(CHARMED);
}

/// "Failure: 13 (3d8) Psychic damage, and the target is cursed for 1 hour. Until the curse ends,
/// the target has the Charmed and Poisoned conditions."
#[test]
fn the_lamia_s_touch_curses_whoever_fails_the_save() {
    let mut scenario = block_and_heroes("lamia");
    act(&mut scenario, TOUCH, "fighter");
    let fighter = scenario.probe("fighter");
    let damage = fighter.max_hp() - fighter.hp();
    assert!((3..=24).contains(&damage), "3d8, not {damage}");
    assert_eq!(fighter.effect_remaining_turns(CURSE), Some(600));
    scenario
        .probe("fighter")
        .assert_effect(CHARMED)
        .assert_effect(POISONED);
    // The lamia is the charmer: the fighter can't attack it
    let lamia = scenario.target("monster");
    assert!(scenario.probe("fighter").usable_on(MELEE, lamia).is_err());
    // The curse outlasts the lamia, and the conditions go with the curse
    scenario.probe("monster").kill();
    scenario
        .probe("fighter")
        .assert_effect(CHARMED)
        .assert_effect(POISONED);
    let fighter = scenario.entity("fighter");
    systems::effects::remove_effects_by_id(&mut scenario.engine_state, fighter, &CURSE.into());
    scenario
        .probe("fighter")
        .assert_no_effect(CHARMED)
        .assert_no_effect(POISONED);

    let mut scenario = block_and_heroes("lamia");
    scenario
        .probe("fighter")
        .d20_force_outcome(WISDOM_SAVE, D20CheckOutcome::Success);
    act(&mut scenario, TOUCH, "fighter");
    let fighter = scenario.probe("fighter");
    assert_eq!(fighter.hp(), fighter.max_hp());
    assert!(!fighter.has_effect(CURSE));
}

/// "The lamia makes two Claw attacks. It can replace one attack with a use of Corrupting Touch."
#[rstest]
#[case(&[MELEE, TOUCH])]
#[case(&[TOUCH, MELEE])]
#[case(&[MELEE, MELEE])]
fn the_lamia_s_touch_replaces_one_claw(#[case] parts: &[&str]) {
    let mut scenario = block_and_heroes("lamia");
    for part in parts {
        act(&mut scenario, part, "fighter");
    }
    scenario
        .probe("monster")
        .assert_action_unavailable(MELEE)
        .assert_action_unavailable(TOUCH);
}

/// "Invisibility (self only)", "Disguise Self (24-hour duration)", "Ray of Sickness (level 3
/// version)"
#[test]
fn the_green_hag_casts_on_its_own_terms() {
    let mut scenario = block_and_heroes("green_hag");
    let fighter = scenario.target("fighter");
    let on_another = scenario
        .probe("monster")
        .usable_on("action.invisibility", fighter);
    assert!(on_another.is_err());
    scenario
        .probe("monster")
        .act("action.invisibility")
        .perform();
    scenario
        .probe("monster")
        .assert_effect("effect.condition.invisible");

    next_turn(&mut scenario);
    scenario
        .probe("monster")
        .act("action.disguise_self")
        .perform();
    let left = scenario
        .probe("monster")
        .effect_remaining_turns("effect.spell.disguise_self");
    assert_eq!(left, Some(14_400));

    next_turn(&mut scenario);
    scenario.probe("monster").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Spell),
        D20CheckOutcome::Success,
    );
    scenario
        .probe("monster")
        .act("action.ray_of_sickness")
        .target_entity("fighter")
        .perform();
    // 2d8, and 1d8 more for each level above 1
    let fighter = scenario.probe("fighter");
    let damage = fighter.max_hp() - fighter.hp();
    assert!((4..=32).contains(&damage), "4d8, not {damage}");
    assert!(fighter.has_effect(POISONED));
}

/// "Divine Aid (3/Day)" and "(1/Day)": a Bonus Action, its uses shared by the spells it names
#[rstest]
#[case("priest", "action.lesser_restoration", 3)]
#[case("priest_acolyte", "action.sanctuary", 1)]
fn divine_aid_is_a_bonus_action_with_uses_for_all_its_spells(
    #[case] block: &str,
    #[case] own: &str,
    #[case] per_day: u8,
) {
    let mut scenario = block_and_heroes(block);
    scenario
        .probe("monster")
        .assert_resource(AID, Operator::Equal(per_day));
    for (cast, spell) in ["action.bless", own, "action.healing_word"]
        .into_iter()
        .take(per_day.into())
        .enumerate()
    {
        scenario.probe("fighter").apply_effect(POISONED);
        if spell == "action.lesser_restoration" {
            scenario
                .probe("monster")
                .act(spell)
                .variant("variant.lesser_restoration.poisoned")
                .target_entity("fighter")
                .perform();
        } else {
            act(&mut scenario, spell, "fighter");
        }
        scenario
            .probe("monster")
            .assert_resource("resource.action", Operator::Equal(1))
            .assert_resource("resource.bonus_action", Operator::Equal(0))
            .assert_resource(AID, Operator::Equal(per_day - 1 - cast as u8));
        next_turn(&mut scenario);
    }
    for spell in ["action.bless", "action.healing_word", own] {
        scenario.probe("monster").assert_action_unavailable(spell);
    }
}
