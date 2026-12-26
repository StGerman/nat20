extern crate nat20_core;

use std::collections::BTreeSet;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{AdvantageType, D20CheckDC, D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        dice::{DiceSet, DieSize},
        health::life_state::LifeState,
        id::{ClassId, FeatId},
        items::equipment::{armor::ArmorTrainingMap, armor::ArmorType, weapon::WeaponCategory},
        level_up::{ChoiceItem, LevelUpPrompt},
        modifier::{FlatModifiable, ModifierMap, ModifierSource},
        proficiency::ProficiencyLevel,
        saving_throw::SavingThrowKind,
        skill::Skill,
    },
    registry::registry::{ClassesRegistry, FeatsRegistry, SpellsRegistry},
    systems::{self, time::RestKind},
    test_utils::scenario::{Operator, Scenario},
};

const CHANNEL_DIVINITY: &str = "resource.cleric.channel_divinity";
/// The fixture Cleric's Wisdom is 17 (15 plus the default +2)
const WISDOM_MODIFIER: u32 = 3;

/// A level 2 Cleric with a Fighter ally and a Goblin Warrior next to her.
fn chapel() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .level(2)
        .spawn();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(2)
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([-1.0, 0.0, 0.0], false)
        .spawn();
    scenario
}

fn life_state(scenario: &Scenario, handle: &str) -> LifeState {
    *systems::helpers::get_component::<LifeState>(
        &scenario.engine_state.world,
        scenario.entity(handle),
    )
}

#[test]
fn a_level_2_cleric_has_the_srd_numbers() {
    let mut scenario = chapel();
    // d8 + 1, then 5 + 1 (Constitution 13 plus nothing from the default +1 to Charisma)
    assert_eq!(scenario.probe("cleric").max_hp(), 15);
    scenario
        .probe("cleric")
        .assert_resource(CHANNEL_DIVINITY, Operator::Equal(2))
        .assert_resource_tiered("resource.spell_slot", 1, Operator::Equal(3));
    for action in [
        "action.guidance",
        "action.sacred_flame",
        "action.spare_the_dying",
        "action.bless",
        "action.cure_wounds",
        "action.guiding_bolt",
        "action.healing_word",
        "action.shield_of_faith",
        "action.cleric.divine_spark",
    ] {
        scenario.probe("cleric").assert_action_available(action);
    }
}

#[test]
fn a_level_1_cleric_has_no_channel_divinity_yet() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .level(1)
        .spawn();
    scenario
        .probe("cleric")
        .assert_no_resource(CHANNEL_DIVINITY)
        .assert_no_action("action.cleric.divine_spark");
}

#[test]
fn protector_trains_heavy_armor_and_martial_weapons() {
    let scenario = chapel();
    let world = &scenario.engine_state.world;
    let cleric = scenario.entity("cleric");
    let armor = systems::helpers::get_component::<ArmorTrainingMap>(world, cleric);
    assert!(armor.is_proficient(&ArmorType::Heavy), "{armor:?}");
    let weapons = systems::helpers::get_component::<
        nat20_core::components::items::equipment::weapon::WeaponProficiencyMap,
    >(world, cleric);
    assert!(weapons.is_proficient(&WeaponCategory::Martial));
}

#[test]
fn channel_divinity_regains_one_use_on_a_short_rest() {
    let mut scenario = chapel();
    for _ in 0..2 {
        scenario
            .act("cleric", "action.cleric.divine_spark")
            .variant("variant.divine_spark.heal")
            .target_entity("fighter")
            .perform();
        scenario.probe("cleric").rest(RestKind::Short);
        scenario.probe("cleric").rest(RestKind::Short);
    }
    scenario
        .probe("cleric")
        .assert_resource(CHANNEL_DIVINITY, Operator::Equal(2));
}

#[test]
fn divine_spark_heals_1d8_plus_wisdom() {
    let mut scenario = chapel();
    scenario.probe("fighter").damage(15, DamageType::Slashing);
    let before = scenario.probe("fighter").hp();
    scenario
        .act("cleric", "action.cleric.divine_spark")
        .variant("variant.divine_spark.heal")
        .target_entity("fighter")
        .perform();
    let healed = scenario.probe("fighter").hp() - before;
    assert!(
        (1 + WISDOM_MODIFIER..=8 + WISDOM_MODIFIER).contains(&healed),
        "{healed}"
    );
    scenario
        .probe("cleric")
        .assert_resource(CHANNEL_DIVINITY, Operator::Equal(1));
}

fn divine_spark_damage(outcome: D20CheckOutcome) -> u32 {
    let mut scenario = chapel();
    scenario.probe("goblin").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution)),
        outcome,
    );
    let before = scenario.probe("goblin").hp();
    scenario
        .act("cleric", "action.cleric.divine_spark")
        .variant("variant.divine_spark.radiant")
        .target_entity("goblin")
        .perform();
    // Spell save DC 13: 8 + Wisdom 3 + proficiency 2
    scenario
        .event_filter()
        .actor("goblin")
        .d20_dc(
            D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution)),
            13,
        )
        .assert_event_count(1);
    before - scenario.probe("goblin").hp()
}

#[test]
fn divine_spark_damage_is_halved_on_a_successful_save() {
    for _ in 0..10 {
        let full = divine_spark_damage(D20CheckOutcome::Failure);
        assert!((4..=10).contains(&full), "{full}");
        let half = divine_spark_damage(D20CheckOutcome::Success);
        assert!((2..=5).contains(&half), "{half}");
    }
}

#[test]
fn cure_wounds_and_healing_word_heal_2_dice_plus_wisdom() {
    for (spell, die, cost) in [
        ("action.cure_wounds", 8, "resource.action"),
        ("action.healing_word", 4, "resource.bonus_action"),
    ] {
        let mut scenario = chapel();
        scenario.probe("fighter").damage(19, DamageType::Slashing);
        let before = scenario.probe("fighter").hp();
        scenario
            .act("cleric", spell)
            .context_spell_level(1)
            .target_entity("fighter")
            .perform();
        let healed = scenario.probe("fighter").hp() - before;
        assert!(
            (2 + WISDOM_MODIFIER..=2 * die + WISDOM_MODIFIER).contains(&healed),
            "{spell}: {healed}"
        );
        scenario
            .probe("cleric")
            .assert_resource(cost, Operator::Equal(0))
            .assert_resource_tiered("resource.spell_slot", 1, Operator::Equal(2));
    }
}

#[test]
fn healing_caps_at_max_revives_from_0_and_skips_the_dead() {
    // ENG-3: healing through the action pipeline
    let mut scenario = chapel();
    let max_hp = scenario.probe("fighter").max_hp();
    scenario.probe("fighter").damage(1, DamageType::Slashing);
    scenario
        .act("cleric", "action.healing_word")
        .context_spell_level(1)
        .target_entity("fighter")
        .perform();
    assert_eq!(scenario.probe("fighter").hp(), max_hp);

    scenario
        .probe("fighter")
        .damage(max_hp, DamageType::Slashing);
    scenario.probe("cleric").rest(RestKind::Short);
    scenario
        .act("cleric", "action.healing_word")
        .context_spell_level(1)
        .target_entity("fighter")
        .perform();
    assert!(scenario.probe("fighter").hp() > 0);
    assert_eq!(life_state(&scenario, "fighter"), LifeState::Normal);

    scenario.probe("goblin").kill();
    scenario.probe("cleric").rest(RestKind::Short);
    scenario
        .act("cleric", "action.healing_word")
        .context_spell_level(1)
        .target_entity("goblin")
        .assert_perform_fails();
}

#[test]
fn sacred_flame_deals_no_damage_on_a_successful_save() {
    for (outcome, damage) in [
        (D20CheckOutcome::Failure, 1..=8),
        (D20CheckOutcome::Success, 0..=0),
    ] {
        let mut scenario = chapel();
        scenario.probe("goblin").d20_force_outcome(
            D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity)),
            outcome,
        );
        let before = scenario.probe("goblin").hp();
        scenario
            .act("cleric", "action.sacred_flame")
            .target_entity("goblin")
            .perform();
        let dealt = before - scenario.probe("goblin").hp();
        assert!(damage.contains(&dealt), "{outcome:?}: {dealt}");
    }
}

#[test]
fn spare_the_dying_stabilizes_a_creature_at_0_hit_points() {
    let mut scenario = chapel();
    let max_hp = scenario.probe("fighter").max_hp();
    scenario
        .probe("fighter")
        .damage(max_hp, DamageType::Slashing);
    assert!(matches!(
        life_state(&scenario, "fighter"),
        LifeState::Unconscious(_)
    ));
    scenario
        .act("cleric", "action.spare_the_dying")
        .target_entity("fighter")
        .perform();
    assert_eq!(life_state(&scenario, "fighter"), LifeState::Stable);
}

#[test]
fn bless_adds_a_d4_to_attack_rolls_and_saves() {
    let mut scenario = chapel();
    scenario
        .act("cleric", "action.bless")
        .context_spell_level(1)
        .target_entities(vec!["cleric", "fighter"])
        .perform();
    scenario
        .probe("cleric")
        .assert_concentration("effect.spell.bless");

    let bless = ModifierSource::Effect("effect.spell.bless".into());
    let d4 = DiceSet::new(1, DieSize::D4);
    scenario
        .probe("fighter")
        .assert_effect("effect.spell.bless")
        .d20_check(&D20CheckDC::SavingThrow {
            saving_throw: SavingThrowKind::Ability(Ability::Wisdom),
            dc: ModifierMap::from(ModifierSource::Custom("Test save".to_string()), 10).evaluate(),
        });
    scenario
        .event_filter()
        .actor("fighter")
        .d20_modifier(
            D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom)),
            bless.clone(),
            d4,
        )
        .assert_event_count(1);

    scenario
        .act("fighter", "action.melee_attack")
        .target_entity("goblin")
        .perform();
    scenario
        .event_filter()
        .actor("fighter")
        .d20_modifier(
            D20CheckKind::AttackRoll(AttackSource::Weapon(
                nat20_core::components::items::equipment::weapon::WeaponKind::Melee,
            )),
            bless,
            d4,
        )
        .assert_event_count(1);
}

#[test]
fn guidance_adds_a_d4_to_checks_with_the_chosen_skill() {
    let mut scenario = chapel();
    scenario
        .act("cleric", "action.guidance")
        .variant("variant.guidance.athletics")
        .target_entity("fighter")
        .perform();

    // DC 1 so the check always succeeds: a failed check opens the Fighter's Tactical Mind
    // reaction window, and the check's resolved event waits on it.
    let check = |skill| D20CheckDC::Skill {
        skill,
        dc: ModifierMap::from(ModifierSource::Custom("Test check".to_string()), 1).evaluate(),
    };
    scenario
        .probe("fighter")
        .d20_check(&check(Skill::Athletics))
        .d20_check(&check(Skill::Acrobatics));
    let guidance = ModifierSource::Effect("effect.spell.guidance.athletics".into());
    let d4 = DiceSet::new(1, DieSize::D4);
    for (skill, count) in [(Skill::Athletics, 1), (Skill::Acrobatics, 0)] {
        scenario
            .event_filter()
            .actor("fighter")
            .d20_modifier(D20CheckKind::Skill(skill), guidance.clone(), d4)
            .assert_event_count(count);
    }
}

#[test]
fn guiding_bolt_gives_the_next_attack_against_the_target_advantage() {
    // A sturdy target, so the bolt doesn't drop it
    let mut scenario = chapel();
    scenario
        .spawn_hero("brute", "hero.barbarian")
        .level(10)
        // Off the line from the Cleric to the Fighter, within the Fighter's reach
        .position([1.0, 0.0, 1.2], false)
        .spawn();
    scenario.probe("cleric").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Spell),
        D20CheckOutcome::Success,
    );
    let before = scenario.probe("brute").hp();
    scenario
        .act("cleric", "action.guiding_bolt")
        .context_spell_level(1)
        .target_entity("brute")
        .perform();
    let dealt = before - scenario.probe("brute").hp();
    assert!((4..=24).contains(&dealt), "{dealt}");
    scenario
        .probe("brute")
        .assert_effect("effect.spell.guiding_bolt");

    // The first attack against the target, by anyone, has Advantage and spends it
    let melee = D20CheckKind::AttackRoll(AttackSource::Weapon(
        nat20_core::components::items::equipment::weapon::WeaponKind::Melee,
    ));
    let guiding_bolt = ModifierSource::Effect("effect.spell.guiding_bolt".into());
    for _ in 0..2 {
        scenario
            .act("fighter", "action.melee_attack")
            .target_entity("brute")
            .perform();
        scenario.probe("fighter").rest(RestKind::Short);
    }
    scenario
        .event_filter()
        .actor("fighter")
        .d20_advantage(melee, guiding_bolt, AdvantageType::Advantage)
        .assert_event_count(1);
    scenario
        .probe("brute")
        .assert_no_effect("effect.spell.guiding_bolt");
}

#[test]
fn guiding_bolt_lasts_until_the_end_of_the_casters_next_turn() {
    let mut scenario = chapel();
    scenario
        .spawn_hero("brute", "hero.barbarian")
        .level(10)
        .position([1.0, 0.0, 1.2], false)
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["cleric", "brute", "fighter", "goblin"])
        .build();
    let current = |scenario: &Scenario| {
        scenario
            .engine_state
            .encounter_for_entity(scenario.entity("cleric"))
            .unwrap()
            .current_entity()
    };
    let end_current_turn = |scenario: &mut Scenario| {
        let entity = current(scenario);
        nat20_core::systems::combat::end_turn(&mut scenario.engine_state, entity);
        scenario.engine_state.update(0.0);
    };
    scenario.probe("cleric").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Spell),
        D20CheckOutcome::Success,
    );
    scenario
        .act("cleric", "action.guiding_bolt")
        .context_spell_level(1)
        .target_entity("brute")
        .perform();
    // The caster's turn and the three after it: the effect holds.
    for _ in 0..4 {
        end_current_turn(&mut scenario);
        scenario
            .probe("brute")
            .assert_effect("effect.spell.guiding_bolt");
    }
    // The end of the caster's next turn: it is gone.
    assert_eq!(current(&scenario), scenario.entity("cleric"));
    end_current_turn(&mut scenario);
    scenario
        .probe("brute")
        .assert_no_effect("effect.spell.guiding_bolt");
}

#[test]
fn shield_of_faith_adds_2_to_armor_class() {
    let mut scenario = chapel();
    let ac = |scenario: &Scenario, handle: &str| {
        systems::loadout::armor_class(&scenario.engine_state, scenario.entity(handle)).total()
    };
    let before = ac(&scenario, "fighter");
    scenario
        .act("cleric", "action.shield_of_faith")
        .context_spell_level(1)
        .target_entity("fighter")
        .perform();
    assert_eq!(ac(&scenario, "fighter"), before + 2);
    scenario
        .probe("cleric")
        .assert_concentration("effect.spell.shield_of_faith");
}

const TURNED: &str = "effect.cleric.turned";
const FRIGHTENED: &str = "effect.condition.frightened";
const INCAPACITATED: &str = "effect.condition.incapacitated";

/// The chapel, with a zombie 3 metres (about 10 feet) from the Cleric
fn crypt(save: D20CheckOutcome) -> Scenario {
    let mut scenario = chapel();
    a_zombie(&mut scenario, save);
    scenario
}

/// The Cleric alone with the zombie, in a fight whose first turn is hers
fn duel_in_the_crypt() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .level(2)
        .spawn();
    a_zombie(&mut scenario, D20CheckOutcome::Failure);
    scenario
        .encounter()
        .initiative_order(vec!["cleric", "zombie"])
        .build();
    scenario
}

fn a_zombie(scenario: &mut Scenario, save: D20CheckOutcome) {
    scenario
        .spawn_monster("zombie", "monster.zombie")
        .position([0.0, 0.0, 3.0], false)
        .spawn();
    scenario.probe("zombie").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom)),
        save,
    );
}

fn turn_undead(scenario: &mut Scenario) {
    let cleric = scenario.probe("cleric").position();
    scenario
        .act("cleric", "action.cleric.turn_undead")
        .target_point(cleric)
        .perform();
    scenario.update(5.0);
}

#[test]
fn turn_undead_frightens_and_incapacitates_an_undead_that_fails_its_save() {
    let mut scenario = crypt(D20CheckOutcome::Failure);
    turn_undead(&mut scenario);
    scenario
        .probe("zombie")
        .assert_effect(TURNED)
        .assert_effect(FRIGHTENED)
        .assert_effect(INCAPACITATED);
    // Spell save DC 13: 8 + Wisdom 3 + proficiency 2
    scenario
        .event_filter()
        .actor("zombie")
        .d20_dc(
            D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom)),
            13,
        )
        .assert_event_count(1);
    // Only Undead: the goblin beside her makes no save
    assert!(!scenario.probe("goblin").has_effect(TURNED));
    scenario
        .probe("cleric")
        .assert_resource(CHANNEL_DIVINITY, Operator::Equal(1));
}

#[test]
fn turn_undead_does_nothing_to_an_undead_that_saves() {
    let mut scenario = crypt(D20CheckOutcome::Success);
    turn_undead(&mut scenario);
    assert!(!scenario.probe("zombie").has_effect(TURNED));
    assert!(!scenario.probe("zombie").has_effect(FRIGHTENED));
}

#[test]
fn damage_ends_the_turning_on_the_undead_that_takes_it() {
    let mut scenario = crypt(D20CheckOutcome::Failure);
    turn_undead(&mut scenario);
    scenario.probe("zombie").damage(1, DamageType::Radiant);
    scenario.update(1.0);
    assert!(!scenario.probe("zombie").has_effect(TURNED));
    assert!(!scenario.probe("zombie").has_effect(FRIGHTENED));
    assert!(!scenario.probe("zombie").has_effect(INCAPACITATED));
}

#[test]
fn the_clerics_death_ends_the_turning() {
    let mut scenario = crypt(D20CheckOutcome::Failure);
    turn_undead(&mut scenario);
    let cleric = scenario.entity("cleric");
    systems::health::die(&mut scenario.engine_state, cleric, None);
    scenario.update(1.0);
    assert_eq!(life_state(&scenario, "cleric"), LifeState::Dead);
    assert!(!scenario.probe("zombie").has_effect(TURNED));
    assert!(!scenario.probe("zombie").has_effect(FRIGHTENED));
}

/// "it tries to move as far from you as it can on its turns": its turn isn't skipped, the AI
/// takes the walk and nothing else, and the fight goes on.
#[test]
fn a_turned_undead_flees_from_the_cleric_on_its_turns() {
    let mut scenario = duel_in_the_crypt();
    turn_undead(&mut scenario);
    let apart =
        |scenario: &Scenario| (scenario.position("cleric") - scenario.position("zombie")).norm();
    let zombie = scenario.entity("zombie");
    let its_turn = |scenario: &Scenario| {
        let encounter = scenario.engine_state.encounter_for_entity(zombie);
        encounter.expect("the fight goes on").current_entity() == zombie
    };
    for turn in 0..2 {
        let before = apart(&scenario);
        scenario.probe("cleric").end_turn();
        assert!(its_turn(&scenario), "turn {turn} is skipped");
        for _ in 0..400 {
            if !its_turn(&scenario) {
                break;
            }
            scenario.update(0.05);
        }
        assert!(!its_turn(&scenario), "turn {turn} never ends");
        // A Zombie's Speed is 20 feet
        let gone = apart(&scenario) - before;
        assert!((5.5..6.5).contains(&gone), "turn {turn}: {gone} m farther");
    }
    scenario
        .event_filter()
        .actor("zombie")
        .action_performed("action.melee_attack")
        .assert_event_count(0);
    scenario.probe("zombie").assert_effect(TURNED);
}

/// With nowhere farther to go, its turn is skipped as any Incapacitated creature's is.
#[test]
fn a_turned_undead_that_cannot_walk_has_its_turn_skipped() {
    let mut scenario = duel_in_the_crypt();
    turn_undead(&mut scenario);
    scenario
        .probe("zombie")
        .apply_effect("effect.condition.restrained");
    let before = scenario.probe("zombie").position();
    scenario.probe("cleric").end_turn();
    scenario.update(5.0);
    assert_eq!(scenario.probe("zombie").position(), before);
    let encounter = scenario
        .engine_state
        .encounter_for_entity(scenario.entity("cleric"))
        .expect("the fight goes on");
    assert_eq!(encounter.current_entity(), scenario.entity("cleric"));
}

const THAUMATURGE: &str = "feat.divine_order.thaumaturge";

#[test]
fn thaumaturge_adds_wisdom_to_intelligence_arcana_and_religion_checks() {
    let mut scenario = chapel();
    scenario
        .probe("cleric")
        .apply_effect("effect.cleric.thaumaturge");
    let check = |skill| D20CheckDC::Skill {
        skill,
        dc: ModifierMap::from(ModifierSource::Custom("Test check".to_string()), 1).evaluate(),
    };
    scenario
        .probe("cleric")
        .d20_check(&check(Skill::Arcana))
        .d20_check(&check(Skill::Religion))
        .d20_check(&check(Skill::History));
    let source = ModifierSource::Effect("effect.cleric.thaumaturge".into());
    for (skill, count) in [
        (Skill::Arcana, 1),
        (Skill::Religion, 1),
        (Skill::History, 0),
    ] {
        scenario
            .event_filter()
            .actor("cleric")
            .d20_modifier(
                D20CheckKind::Skill(skill),
                source.clone(),
                WISDOM_MODIFIER as i32,
            )
            .assert_event_count(count);
    }
}

#[test]
fn thaumaturge_offers_every_cleric_cantrip() {
    let feat = FeatsRegistry::get(&FeatId::from(THAUMATURGE)).expect("the feat");
    let offered: BTreeSet<String> = feat
        .prompts()
        .iter()
        .flat_map(|prompt| match prompt {
            LevelUpPrompt::Choice(spec) => spec.options.clone(),
            _ => Vec::new(),
        })
        .filter_map(|item| match item {
            ChoiceItem::Spell(spell, _) => Some(spell.to_string()),
            _ => None,
        })
        .collect();
    let cleric = ClassesRegistry::get(&ClassId::from("class.cleric")).expect("the Cleric");
    let cantrips: BTreeSet<String> = cleric
        .spellcasting_rules(&None)
        .expect("a caster")
        .spell_list
        .iter()
        .filter(|spell| SpellsRegistry::get(spell).is_some_and(|spell| spell.is_cantrip()))
        .map(|spell| spell.to_string())
        .collect();
    assert_eq!(offered, cantrips);
}
