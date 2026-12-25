//! The Invisible condition, with Invisibility and See Invisibility (ENG-80): the
//! new trades design's §5 rule V1.
//!
//! SRD 5.2.1, Conditions > Invisible: "Surprise. If you're Invisible when you roll
//! Initiative, you have Advantage on the roll. Concealed. You aren't affected by
//! any effect that requires its target to be seen unless the effect's creator can
//! somehow see you. [...] Attacks Affected. Attack rolls against you have
//! Disadvantage, and your attack rolls have Advantage. If a creature can somehow
//! see you, you don't gain this benefit against that creature."

extern crate nat20_core;

use nat20_core::{
    components::{
        actions::targeting::{EntityFilter, TargetingError},
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageType},
        id::{EffectId, SpeciesId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        skill::Skill,
        spells::spellbook::{GrantedSpellSource, SpellSource},
        time::TimeMode,
    },
    systems::{self, actions::ActionUsabilityError},
    test_utils::scenario::Scenario,
};

const INVISIBLE: &str = "effect.condition.invisible";
const INVISIBILITY: &str = "effect.spell.invisibility";
const SEE_INVISIBILITY: &str = "effect.spell.see_invisibility";
const MELEE_ATTACK_ROLL: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

fn grant(scenario: &mut Scenario, handle: &str, spell: &str, level: u8) {
    let entity = scenario.entity(handle);
    systems::spells::add_spell(
        &mut scenario.engine_state,
        entity,
        &spell.parse().unwrap(),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species(
                "nat20_core::species.human".parse::<SpeciesId>().unwrap(),
            ),
            level,
        },
    )
    .unwrap();
}

/// A Fighter at the origin with a goblin beside it, and a Wizard behind the
/// Fighter.
fn yard() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(1)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(3)
        .position([-1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    grant(&mut scenario, "wizard", "nat20_core::spell.invisibility", 2);
    grant(
        &mut scenario,
        "wizard",
        "nat20_core::spell.see_invisibility",
        2,
    );
    scenario
}

fn melee(scenario: &mut Scenario, attacker: &str, target: &str) -> RollMode {
    scenario
        .probe(attacker)
        .preview_attack_roll(target, "action.melee_attack", EquipmentSlot::MeleeMainHand)
        .advantage_tracker()
        .roll_mode()
}

fn source(id: &str) -> ModifierSource {
    ModifierSource::Effect(EffectId::from(id))
}

/// The wizard makes the fighter Invisible.
fn invisible_fighter() -> Scenario {
    let mut scenario = yard();
    scenario
        .probe("wizard")
        .act("action.invisibility")
        .context_spell_level(2)
        .target_entity("fighter")
        .perform();
    scenario
        .probe("fighter")
        .assert_effect(INVISIBILITY)
        .assert_effect(INVISIBLE);
    scenario
}

#[test]
fn attack_rolls_against_an_invisible_creature_have_disadvantage() {
    let mut scenario = invisible_fighter();
    let preview = scenario.probe("goblin").preview_attack_roll(
        "fighter",
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
    );
    assert_eq!(
        preview
            .advantage_tracker()
            .summary()
            .get(&source("effect.condition.invisible.target")),
        Some(&AdvantageType::Disadvantage)
    );
    assert_eq!(
        preview.advantage_tracker().roll_mode(),
        RollMode::Disadvantage
    );
}

#[test]
fn an_invisible_creatures_attack_rolls_have_advantage() {
    let mut scenario = invisible_fighter();
    let preview = scenario.probe("fighter").preview_attack_roll(
        "goblin",
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
    );
    assert_eq!(
        preview
            .advantage_tracker()
            .summary()
            .get(&source("effect.condition.invisible")),
        Some(&AdvantageType::Advantage)
    );
    assert_eq!(preview.advantage_tracker().roll_mode(), RollMode::Advantage);
}

#[test]
fn an_invisible_creature_has_advantage_on_initiative() {
    let mut scenario = invisible_fighter();
    scenario.probe("fighter").assert_d20_advantage(
        &D20CheckKind::Skill(Skill::Initiative),
        &source("effect.condition.invisible"),
        AdvantageType::Advantage,
    );
}

#[test]
fn none_of_it_holds_against_a_creature_that_sees_the_invisible() {
    let mut scenario = invisible_fighter();
    scenario.probe("goblin").apply_effect(SEE_INVISIBILITY);
    assert_eq!(melee(&mut scenario, "goblin", "fighter"), RollMode::Normal);
    assert_eq!(melee(&mut scenario, "fighter", "goblin"), RollMode::Normal);
}

#[test]
fn see_invisibility_is_cast_on_oneself() {
    let mut scenario = yard();
    scenario
        .probe("wizard")
        .act("action.see_invisibility")
        .context_spell_level(2)
        .perform();
    scenario.probe("wizard").assert_effect(SEE_INVISIBILITY);
    let (wizard, fighter) = (scenario.entity("wizard"), scenario.entity("fighter"));
    scenario.probe("fighter").apply_effect(INVISIBLE);
    assert!(systems::vision::can_see(
        &scenario.engine_state,
        wizard,
        fighter
    ));
    let goblin = scenario.entity("goblin");
    assert!(!systems::vision::can_see(
        &scenario.engine_state,
        goblin,
        fighter
    ));
}

#[test]
fn an_invisible_creature_is_no_target_for_what_needs_it_seen() {
    // Hold Person: "Choose a Humanoid that you can see within range"
    let mut scenario = yard();
    scenario.probe("goblin").apply_effect(INVISIBLE);
    grant(&mut scenario, "wizard", "nat20_core::spell.hold_person", 2);
    let goblin = scenario.target("goblin");
    match scenario
        .probe("wizard")
        .usable_on("action.hold_person", goblin)
    {
        Err(ActionUsabilityError::TargetingError(TargetingError::InvalidTarget {
            violated_filters,
            ..
        })) => assert!(violated_filters.contains(&EntityFilter::SeenByActor.into())),
        other => panic!("expected the invisible goblin refused, got {other:?}"),
    }
}

#[test]
fn invisibility_is_held_by_the_casters_concentration() {
    let mut scenario = invisible_fighter();
    scenario.probe("wizard").assert_concentration(INVISIBILITY);
}

#[test]
fn invisibility_ends_after_its_creature_makes_an_attack_roll() {
    let mut scenario = invisible_fighter();
    scenario
        .probe("fighter")
        .d20_force_outcome(MELEE_ATTACK_ROLL, D20CheckOutcome::Failure);
    scenario
        .probe("fighter")
        .act("action.melee_attack")
        .target_entity("goblin")
        .perform();
    scenario
        .probe("fighter")
        .assert_no_effect(INVISIBILITY)
        .assert_no_effect(INVISIBLE);
}

#[test]
fn invisibility_ends_after_its_creature_casts_a_spell() {
    let mut scenario = yard();
    scenario
        .probe("wizard")
        .act("action.invisibility")
        .context_spell_level(2)
        .target_entity("wizard")
        .perform();
    // Casting Invisibility on oneself doesn't end it
    scenario.probe("wizard").assert_effect(INVISIBLE);
    scenario.probe("wizard").end_turn();
    scenario.probe("wizard").assert_effect(INVISIBLE);
    scenario
        .probe("wizard")
        .act("action.see_invisibility")
        .context_spell_level(2)
        .perform();
    scenario.probe("wizard").assert_no_effect(INVISIBLE);
}

#[test]
fn invisibility_lasts_while_its_creature_takes_damage() {
    let mut scenario = invisible_fighter();
    scenario.probe("fighter").damage(1, DamageType::Slashing);
    scenario.probe("fighter").assert_effect(INVISIBLE);
}
