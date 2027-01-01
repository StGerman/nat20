//! The spells of level 1 of DAT-8 (SRD 5.2.1, Spells): what each one's rules do at the table.
//! Their levels, schools, ranges and dice are checked against the seed in `srd_trades_seed.rs`.

use hecs::Entity;
use nat20_core::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::action::ActionConditionResolution,
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome, D20CheckResult},
        damage::{AttackSource, DamageRollResult, DamageType},
        dice::{DiceSet, DieSize},
        effects::effect::{EffectEntiyReference, EffectInstanceTemplate, EffectLifetimeTemplate},
        health::hit_points::HitPoints,
        id::{EffectId, SpeciesId, SpellId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::{ModifierKindResult, ModifierSource},
        saving_throw::SavingThrowKind,
        skill::Skill,
        spells::spellbook::{GrantedSpellSource, SpellSource},
        time::{TimeDuration, TimeMode, TurnBoundary},
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;

const MAIN: EquipmentSlot = EquipmentSlot::MeleeMainHand;
const SPELL_ATTACK: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Spell);
const MELEE_ATTACK: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

const CONCENTRATION: D20CheckKind = D20CheckKind::SavingThrow(SavingThrowKind::Concentration);

fn save(ability: Ability) -> D20CheckKind {
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(ability))
}

fn effect(spell: &str) -> EffectId {
    EffectId::new("nat20_core", format!("effect.spell.{spell}"))
}

/// `handle` casts `spell` at `level` for nothing, as a creature its species gave it to
fn know(scenario: &mut Scenario, handle: &str, spell: &str, level: u8) {
    let entity = scenario.entity(handle);
    systems::spells::add_spell(
        &mut scenario.engine_state,
        entity,
        &SpellId::new("nat20_core", format!("spell.{spell}")),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species(
                "nat20_core::species.human".parse::<SpeciesId>().unwrap(),
            ),
            level,
        },
    )
    .unwrap();
}

/// A hero on `faction`'s side who acts only when told to; a paladin is built to level 3 at most
fn stand(scenario: &mut Scenario, handle: &str, hero: &str, faction: &str, at: [f32; 3]) {
    scenario
        .spawn_hero(handle, hero)
        .level(if hero == "hero.paladin" { 2 } else { 4 })
        .faction(faction)
        .position(at, false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
}

const PLAYERS: &str = "faction.players";
const GOBLINS: &str = "faction.goblins";

/// A wizard who knows `spell` at `level`, a foe `metres` away, and no fight between them yet
fn meet(spell: &str, level: u8, metres: f32) -> Scenario {
    let mut scenario = Scenario::new();
    stand(
        &mut scenario,
        "caster",
        "hero.wizard",
        PLAYERS,
        [0.0, 0.0, 0.0],
    );
    let there = [metres, 0.0, 0.0];
    stand(&mut scenario, "foe", "hero.fighter", GOBLINS, there);
    know(&mut scenario, "caster", spell, level);
    scenario
}

fn begin(scenario: &mut Scenario, order: &[&str]) {
    scenario
        .encounter()
        .initiative_order(order.to_vec())
        .build();
}

/// [`meet`] in a fight, on the caster's turn
fn fight(spell: &str, level: u8, metres: f32) -> Scenario {
    let mut scenario = meet(spell, level, metres);
    begin(&mut scenario, &["caster", "foe"]);
    scenario
}

/// From the foe's turn to the caster's next
fn round(scenario: &mut Scenario) {
    scenario.probe("foe").end_turn();
}

fn act(scenario: &mut Scenario, spell: &str, target: &str) {
    scenario
        .probe("caster")
        .act(format!("action.{spell}").as_str())
        .target_entity(target)
        .perform();
}

/// Casts `spell` at a foe whose save ends as `outcome`
fn cast_against(
    scenario: &mut Scenario,
    spell: &str,
    ability: Ability,
    outcome: D20CheckOutcome,
    target: &str,
) {
    scenario
        .probe(target)
        .d20_force_outcome(save(ability), outcome);
    act(scenario, spell, target);
}

fn strike(scenario: &mut Scenario, attacker: &str, target: &str, outcome: D20CheckOutcome) {
    scenario
        .probe(attacker)
        .d20_force_outcome(MELEE_ATTACK, outcome)
        .act("action.melee_attack")
        .context_filter(|context, _| context.equipped_slot() == Some(&MAIN))
        .target_entity(target)
        .perform();
}

/// The checks of a kind `handle` made, the newest first
fn checks(scenario: &Scenario, handle: &str, kind: &D20CheckKind) -> Vec<D20CheckResult> {
    scenario
        .event_filter()
        .actor(handle)
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::D20CheckResolved { result, .. } if result.check.kind() == kind => {
                Some(result.clone())
            }
            _ => None,
        })
        .collect()
}

/// The rolled damage `handle` dealt last
fn damage(scenario: &Scenario, handle: &str) -> DamageRollResult {
    scenario
        .event_filter()
        .actor(handle)
        .filter()
        .into_iter()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollResolved { result, .. } => Some(result.clone()),
            _ => None,
        })
        .expect("a damage roll")
}

fn dice_from(roll: &DamageRollResult, source: &ModifierSource) -> Vec<(DiceSet, DamageType)> {
    roll.components
        .iter()
        .flat_map(|component| {
            component
                .result
                .iter()
                .filter(|(from, _)| *from == source)
                .filter_map(|(_, kind)| match kind {
                    ModifierKindResult::Dice(dice) => Some((dice.dice(), component.damage_type)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// What the dice of a damage roll of one type show
fn faces(roll: &DamageRollResult) -> Vec<u32> {
    roll.components[0]
        .result
        .iter()
        .filter_map(|(_, kind)| match kind {
            ModifierKindResult::Dice(dice) => Some(dice.rolls().to_vec()),
            _ => None,
        })
        .flatten()
        .collect()
}

fn d(count: u32, size: DieSize, damage_type: DamageType) -> Vec<(DiceSet, DamageType)> {
    vec![(DiceSet::new(count, size), damage_type)]
}

fn modifier(scenario: &Scenario, handle: &str, ability: Ability) -> i32 {
    systems::helpers::get_component::<AbilityScoreMap>(
        &scenario.engine_state.world,
        scenario.entity(handle),
    )
    .ability_modifier(&ability)
    .total()
}

/// The best of the abilities a granted spell may be cast with
fn casting_modifier(scenario: &Scenario) -> i32 {
    [Ability::Intelligence, Ability::Wisdom, Ability::Charisma]
        .into_iter()
        .map(|ability| modifier(scenario, "caster", ability))
        .max()
        .unwrap()
}

fn temp_hp(scenario: &Scenario, handle: &str) -> u32 {
    systems::helpers::get_component::<HitPoints>(
        &scenario.engine_state.world,
        scenario.entity(handle),
    )
    .temp()
    .map_or(0, |temp| temp.amount())
}

/// `applier` lays the condition on `target` for a minute
fn lay(scenario: &mut Scenario, applier: Entity, target: Entity, condition: &EffectId) {
    systems::effects::add_effect_template(
        &mut scenario.engine_state,
        applier,
        target,
        ModifierSource::Custom("Test condition".to_string()),
        &EffectInstanceTemplate {
            effect_id: condition.clone(),
            lifetime: EffectLifetimeTemplate::TurnBoundary {
                entity: EffectEntiyReference::Applier,
                boundary: TurnBoundary::Start,
                duration: TimeDuration::from_turns(10),
            },
            end_condition: None,
            grapple: None,
        },
        None,
        ActionConditionResolution::Unconditional,
    );
}

// -- Charm Person, Animal Friendship --

/// Charm Monster (level 4) is Charm Person for any creature
#[rstest]
#[case("charm_person", 1)]
#[case("charm_monster", 4)]
fn charm_person_has_a_save_with_advantage_only_in_a_fight(#[case] charm: &str, #[case] level: u8) {
    for fighting in [false, true] {
        let mut scenario = if fighting {
            fight(charm, level, 3.0)
        } else {
            meet(charm, level, 3.0)
        };
        let failed = D20CheckOutcome::Failure;
        cast_against(&mut scenario, charm, Ability::Wisdom, failed, "foe");
        scenario
            .probe("foe")
            .assert_effect("effect.condition.charmed");
        scenario
            .event_filter()
            .actor("foe")
            .d20_advantage(
                save(Ability::Wisdom),
                ModifierSource::Action(format!("action.{charm}").as_str().into()),
                AdvantageType::Advantage,
            )
            .assert_event_count(usize::from(fighting));
    }
}

#[rstest]
#[case("charm_person", 1)]
#[case("charm_monster", 4)]
fn charm_person_ends_when_the_casters_side_hurts_the_charmed(
    #[case] charm: &str,
    #[case] level: u8,
) {
    let cast = |scenario: &mut Scenario| {
        let failed = D20CheckOutcome::Failure;
        cast_against(scenario, charm, Ability::Wisdom, failed, "foe");
    };
    let three = |scenario: &mut Scenario| {
        let beside = [1.5, 0.0, 1.5];
        stand(scenario, "friend", "hero.fighter", PLAYERS, beside);
        let behind = [1.5, 0.0, -1.5];
        stand(scenario, "enemy", "hero.fighter", GOBLINS, behind);
        begin(scenario, &["caster", "friend", "enemy", "foe"]);
    };
    let hit = D20CheckOutcome::Success;

    let mut scenario = meet(charm, level, 1.5);
    three(&mut scenario);
    cast(&mut scenario);
    scenario.probe("caster").end_turn();
    strike(&mut scenario, "friend", "foe", hit);
    scenario
        .probe("foe")
        .assert_no_effect(effect(charm))
        .assert_no_effect("effect.condition.charmed");

    // Neither a miss nor a wound from anywhere else ends it
    let mut scenario = meet(charm, level, 1.5);
    three(&mut scenario);
    cast(&mut scenario);
    scenario.probe("caster").end_turn();
    strike(&mut scenario, "friend", "foe", D20CheckOutcome::Failure);
    scenario
        .probe("foe")
        .damage(1, DamageType::Slashing)
        .assert_effect("effect.condition.charmed");
}

#[test]
fn charm_person_is_for_humanoids_animal_friendship_for_beasts_and_charm_monster_for_both() {
    let mut scenario = meet("charm_person", 1, 3.0);
    know(&mut scenario, "caster", "animal_friendship", 1);
    know(&mut scenario, "caster", "charm_monster", 4);
    scenario
        .spawn_monster("wolf", "monster.wolf")
        .faction(GOBLINS)
        .position([0.0, 0.0, 3.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    let mut usable = |spell: &str, target: &str| {
        let target = scenario.target(target);
        let action = format!("action.{spell}");
        scenario
            .probe("caster")
            .usable_on(action.as_str(), target)
            .is_ok()
    };
    assert!(usable("charm_person", "foe"));
    assert!(!usable("charm_person", "wolf"));
    assert!(usable("charm_monster", "foe") && usable("charm_monster", "wolf"));
    assert!(usable("animal_friendship", "wolf"));
    assert!(!usable("animal_friendship", "foe"));
    let failed = D20CheckOutcome::Failure;
    let spell = "animal_friendship";
    cast_against(&mut scenario, spell, Ability::Wisdom, failed, "wolf");
    scenario
        .probe("wolf")
        .assert_effect("effect.condition.charmed");
}

/// Ray of Sickness is an attack roll: a miss does nothing at all, and a hit's Poisoned lasts
/// "until the end of your next turn"
#[test]
fn ray_of_sickness_poisons_until_the_end_of_the_casters_next_turn_and_misses_for_nothing() {
    for (level, outcome, least) in [
        (1, D20CheckOutcome::Failure, 0),
        (1, D20CheckOutcome::Success, 2),
        (3, D20CheckOutcome::Success, 4),
    ] {
        let mut scenario = fight("ray_of_sickness", level, 6.0);
        scenario
            .probe("caster")
            .d20_force_outcome(SPELL_ATTACK, outcome);
        act(&mut scenario, "ray_of_sickness", "foe");
        let probe = scenario.probe("foe");
        let lost = probe.max_hp() - probe.hp();
        let poisoned = probe.has_effect("effect.condition.poisoned");
        if outcome == D20CheckOutcome::Failure {
            assert!(lost == 0 && !poisoned, "a miss took {lost}");
            continue;
        }
        assert!(lost >= least && poisoned);
        scenario.probe("caster").end_turn();
        round(&mut scenario);
        scenario
            .probe("foe")
            .assert_effect("effect.condition.poisoned");
        scenario.probe("caster").end_turn();
        scenario
            .probe("foe")
            .assert_no_effect("effect.condition.poisoned");
    }
}

// -- Bane, Color Spray, Inflict Wounds, Burning Hands --

#[test]
fn bane_takes_a_die_off_attack_rolls_and_saves() {
    let mut scenario = fight("bane", 1, 1.5);
    let failed = D20CheckOutcome::Failure;
    cast_against(&mut scenario, "bane", Ability::Charisma, failed, "foe");
    scenario
        .probe("caster")
        .assert_concentration(effect("bane"));
    // The foe's weapon grazes on a miss
    scenario
        .probe("caster")
        .d20_force_outcome(CONCENTRATION, D20CheckOutcome::Success)
        .end_turn();
    strike(&mut scenario, "foe", "caster", D20CheckOutcome::Failure);
    know(&mut scenario, "caster", "color_spray", 1);
    round(&mut scenario);
    let constitution = Ability::Constitution;
    scenario
        .probe("foe")
        .d20_force_outcome(save(constitution), D20CheckOutcome::Success);
    scenario
        .probe("caster")
        .act("action.color_spray")
        .target_point([1.5, 0.0, 0.0])
        .perform();
    for kind in [MELEE_ATTACK, save(constitution)] {
        let check = &checks(&scenario, "foe", &kind)[0];
        let taken = check
            .modifiers()
            .iter()
            .find(|(source, _)| **source == ModifierSource::Effect(effect("bane")))
            .map(|(_, taken)| taken.total());
        assert!(taken.is_some_and(|taken| (-4..=-1).contains(&taken)));
    }
}

#[test]
fn color_spray_blinds_until_the_end_of_the_casters_next_turn() {
    let mut scenario = fight("color_spray", 1, 2.0);
    scenario
        .probe("foe")
        .d20_force_outcome(save(Ability::Constitution), D20CheckOutcome::Failure);
    scenario
        .probe("caster")
        .act("action.color_spray")
        .target_point([2.0, 0.0, 0.0])
        .perform();
    let blinded = "effect.condition.blinded";
    scenario.probe("foe").assert_effect(blinded);
    scenario.probe("caster").end_turn();
    scenario.probe("foe").end_turn().assert_effect(blinded);
    scenario.probe("caster").end_turn();
    scenario.probe("foe").assert_no_effect(blinded);
}

#[rstest]
#[case("inflict_wounds", 1, 2, DieSize::D10, DamageType::Necrotic)]
#[case("inflict_wounds", 3, 4, DieSize::D10, DamageType::Necrotic)]
#[case("burning_hands", 1, 3, DieSize::D6, DamageType::Fire)]
#[case("burning_hands", 2, 4, DieSize::D6, DamageType::Fire)]
fn a_spell_of_damage_deals_all_of_it_on_a_failed_save_and_half_on_a_success(
    #[case] spell: &str,
    #[case] level: u8,
    #[case] count: u32,
    #[case] size: DieSize,
    #[case] damage_type: DamageType,
) {
    for outcome in [D20CheckOutcome::Failure, D20CheckOutcome::Success] {
        let mut scenario = fight(spell, level, 1.5);
        let ability = if spell == "burning_hands" {
            Ability::Dexterity
        } else {
            Ability::Constitution
        };
        scenario
            .probe("foe")
            .d20_force_outcome(save(ability), outcome);
        let before = scenario.probe("foe").hp();
        let action = format!("action.{spell}");
        // A wizard may have prepared it too
        let cast = scenario
            .act("caster", action.as_str())
            .context_filter(|context, _| {
                context
                    .spell
                    .as_ref()
                    .is_some_and(|spell| matches!(spell.source, SpellSource::Granted { .. }))
            });
        if spell == "burning_hands" {
            cast.target_point([1.5, 0.0, 0.0]).perform();
        } else {
            cast.target_entity("foe").perform();
        }
        let roll = damage(&scenario, "caster");
        assert_eq!(
            dice_from(&roll, &ModifierSource::Base),
            d(count, size, damage_type)
        );
        let rolled: u32 = faces(&roll).into_iter().sum();
        let taken = if outcome == D20CheckOutcome::Failure {
            rolled
        } else {
            rolled / 2
        };
        let left = before.saturating_sub(taken);
        scenario.probe("foe").assert_hp(Operator::Equal(left));
    }
}

// -- Chromatic Orb --

/// The caster, three foes 3 m apart in a row, a friend among them and a foe far off
fn row(level: u8) -> Scenario {
    let mut scenario = meet("chromatic_orb", level, 3.0);
    for (handle, faction, metres) in [
        ("second", GOBLINS, 6.0),
        ("third", GOBLINS, 9.0),
        ("friend", PLAYERS, 4.5),
        ("far", GOBLINS, 25.0),
    ] {
        let at = [metres, 0.0, if handle == "friend" { 2.0 } else { 0.0 }];
        stand(&mut scenario, handle, "hero.fighter", faction, at);
    }
    begin(
        &mut scenario,
        &["caster", "foe", "second", "third", "friend", "far"],
    );
    scenario
}

fn hurl(scenario: &mut Scenario) {
    scenario
        .probe("caster")
        .d20_force_outcome(SPELL_ATTACK, D20CheckOutcome::Success)
        .act("action.chromatic_orb")
        .variant("variant.chromatic_orb.cold")
        .target_entity("foe")
        .perform();
}

/// The orb's damage rolls, in the order they were made
fn orbs(scenario: &Scenario) -> Vec<DamageRollResult> {
    let mut rolls: Vec<_> = scenario
        .event_filter()
        .actor("caster")
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::DamageRollResolved { result, .. } => Some(result.clone()),
            _ => None,
        })
        .collect();
    rolls.reverse();
    rolls
}

fn has_a_pair(roll: &DamageRollResult) -> bool {
    let mut faces = faces(roll);
    faces.sort_unstable();
    faces.windows(2).any(|pair| pair[0] == pair[1])
}

fn hurt(scenario: &mut Scenario, handle: &str) -> bool {
    let probe = scenario.probe(handle);
    probe.hp() < probe.max_hp()
}

#[test]
fn a_chromatic_orb_of_level_1_leaps_once_when_two_of_its_dice_match() {
    let (mut leapt, mut stayed) = (0, 0);
    while leapt < 3 || stayed < 3 {
        let mut scenario = row(1);
        hurl(&mut scenario);
        let rolls = orbs(&scenario);
        assert_eq!(
            dice_from(&rolls[0], &ModifierSource::Base),
            d(3, DieSize::D8, DamageType::Cold)
        );
        let pair = has_a_pair(&rolls[0]);
        assert_eq!(rolls.len(), if pair { 2 } else { 1 });
        assert!(hurt(&mut scenario, "foe"));
        assert_eq!(hurt(&mut scenario, "second"), pair, "the nearest foe");
        for spared in ["third", "friend", "far", "caster"] {
            assert!(!hurt(&mut scenario, spared), "{spared}");
        }
        if pair {
            // The leap is of the same cast: the same damage, and no more of the action
            assert_eq!(
                dice_from(&rolls[1], &ModifierSource::Base),
                d(3, DieSize::D8, DamageType::Cold)
            );
            leapt += 1;
        } else {
            stayed += 1;
        }
    }
}

#[test]
fn a_chromatic_orb_leaps_a_time_for_each_slot_level_and_never_twice_at_one() {
    // 10d8 always holds a pair: it leaps while a foe is left within 30 feet
    let mut scenario = row(8);
    hurl(&mut scenario);
    assert_eq!(orbs(&scenario).len(), 3);
    for (handle, expected) in [
        ("foe", true),
        ("second", true),
        ("third", true),
        ("friend", false),
        ("far", false),
    ] {
        assert_eq!(hurt(&mut scenario, handle), expected, "{handle}");
    }
}

#[test]
fn a_chromatic_orb_that_misses_never_leaps() {
    let mut scenario = row(8);
    scenario
        .probe("caster")
        .d20_force_outcome(SPELL_ATTACK, D20CheckOutcome::Failure)
        .act("action.chromatic_orb")
        .variant("variant.chromatic_orb.fire")
        .target_entity("foe")
        .perform();
    assert_eq!(checks(&scenario, "caster", &SPELL_ATTACK).len(), 1);
    assert!(orbs(&scenario).is_empty());
}

// -- Divine Favor and the smites --

/// A paladin who knows `spell` at `level` beside a foe, on the paladin's turn
fn paladin(spell: &str, level: u8, foe: &str) -> Scenario {
    let mut scenario = Scenario::new();
    stand(
        &mut scenario,
        "caster",
        "hero.paladin",
        PLAYERS,
        [0.0, 0.0, 0.0],
    );
    scenario.probe("caster").equip("item.longsword");
    let there = [1.5, 0.0, 0.0];
    if foe.starts_with("hero.") {
        stand(&mut scenario, "foe", foe, GOBLINS, there);
    } else {
        scenario
            .spawn_monster("foe", foe)
            .faction(GOBLINS)
            .position(there, false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    know(&mut scenario, "caster", spell, level);
    begin(&mut scenario, &["caster", "foe"]);
    scenario
}

/// Its Hit Points back at their maximum, so that no roll of the dice fells it
fn healed(scenario: &mut Scenario, handle: &str) -> u32 {
    let (entity, max) = (scenario.entity(handle), scenario.probe(handle).max_hp());
    systems::health::heal(&mut scenario.engine_state.world, entity, max);
    max
}

/// The paladin's reaction to the last hit
fn answer(scenario: &mut Scenario, spell: &str) {
    scenario
        .react("caster")
        .option_id(format!("action.{spell}").as_str())
        .perform();
}

#[test]
fn divine_favor_adds_a_die_to_weapon_attacks() {
    let mut scenario = paladin("divine_favor", 1, "hero.fighter");
    scenario
        .probe("caster")
        .act("action.divine_favor")
        .perform();
    strike(&mut scenario, "caster", "foe", D20CheckOutcome::Success);
    let favor = ModifierSource::Effect(effect("divine_favor"));
    // Resolved once every reaction to the hit is answered: the slots' Divine Smite is not taken
    // as the Bonus Action is spent
    assert_eq!(
        dice_from(&damage(&scenario, "caster"), &favor),
        d(1, DieSize::D4, DamageType::Radiant)
    );
}

#[rstest]
#[case(1)]
#[case(3)]
fn searing_smite_burns_until_the_save_is_made(#[case] level: u8) {
    let mut scenario = paladin("searing_smite", level, "hero.fighter");
    let constitution = save(Ability::Constitution);
    strike(&mut scenario, "caster", "foe", D20CheckOutcome::Success);
    answer(&mut scenario, "searing_smite");
    let smite = ModifierSource::Action("action.searing_smite".into());
    assert_eq!(
        dice_from(&damage(&scenario, "caster"), &smite),
        d(u32::from(level), DieSize::D6, DamageType::Fire)
    );
    let burning = effect("searing_smite");
    scenario.probe("foe").assert_effect(burning.clone());

    let hp = healed(&mut scenario, "foe");
    scenario
        .probe("foe")
        .d20_force_outcome(constitution.clone(), D20CheckOutcome::Failure);
    scenario.probe("caster").end_turn();
    let burnt = hp - scenario.probe("foe").hp();
    assert!((u32::from(level)..=6 * u32::from(level)).contains(&burnt));
    scenario.probe("foe").assert_effect(burning.clone());
    assert_eq!(checks(&scenario, "foe", &constitution).len(), 1);

    scenario
        .probe("foe")
        .end_turn()
        .d20_force_outcome(constitution, D20CheckOutcome::Success);
    let hp = healed(&mut scenario, "foe");
    scenario.probe("caster").end_turn();
    // The fire hurts before the save that puts it out
    scenario
        .probe("foe")
        .assert_hp(Operator::Less(hp))
        .assert_no_effect(burning);
}

#[test]
fn ensnaring_strike_holds_and_hurts_until_the_vines_are_broken() {
    let mut scenario = paladin("ensnaring_strike", 1, "hero.fighter");
    let strength = save(Ability::Strength);
    scenario
        .probe("foe")
        .d20_force_outcome(strength.clone(), D20CheckOutcome::Failure);
    strike(&mut scenario, "caster", "foe", D20CheckOutcome::Success);
    answer(&mut scenario, "ensnaring_strike");
    let vines = effect("ensnaring_strike");
    scenario
        .probe("foe")
        .assert_effect(vines.clone())
        .assert_effect("effect.condition.restrained");
    scenario.probe("caster").assert_concentration(vines.clone());
    let hp = scenario.probe("foe").hp();
    scenario.probe("caster").end_turn();
    assert!((1..=6).contains(&(hp - scenario.probe("foe").hp())));

    let athletics = D20CheckKind::Skill(Skill::Athletics);
    scenario
        .probe("foe")
        .d20_force_outcome(athletics.clone(), D20CheckOutcome::Success)
        .act("action.break_ensnaring_vines")
        .target_entity("foe")
        .perform();
    assert_eq!(checks(&scenario, "foe", &athletics).len(), 1);
    scenario
        .probe("foe")
        .assert_no_effect(vines)
        .assert_no_effect("effect.condition.restrained");
    scenario.probe("caster").assert_no_concentration();
}

#[rstest]
#[case("hero.fighter", false)]
#[case("monster.ogre", true)]
fn a_large_creature_saves_against_the_vines_with_advantage(
    #[case] foe: &str,
    #[case] advantage: bool,
) {
    let mut scenario = paladin("ensnaring_strike", 1, foe);
    let strength = save(Ability::Strength);
    scenario
        .probe("foe")
        .d20_force_outcome(strength.clone(), D20CheckOutcome::Success);
    strike(&mut scenario, "caster", "foe", D20CheckOutcome::Success);
    answer(&mut scenario, "ensnaring_strike");
    let check = &checks(&scenario, "foe", &strength)[0];
    let vines = ModifierSource::Effect(effect("ensnaring_strike"));
    assert_eq!(
        check.advantage_tracker().summary().get(&vines),
        advantage.then_some(&AdvantageType::Advantage)
    );
    scenario
        .probe("foe")
        .assert_no_effect(effect("ensnaring_strike"));
    scenario.probe("caster").assert_no_concentration();
}

// -- Feather Fall, Heroism, Hideous Laughter --

#[test]
fn feather_fall_costs_the_reaction_and_marks_who_floats() {
    let mut scenario = fight("feather_fall", 1, 3.0);
    act(&mut scenario, "feather_fall", "caster");
    scenario
        .probe("caster")
        .assert_effect(effect("feather_fall"))
        .assert_resource("resource.reaction", Operator::Equal(0));
}

#[test]
fn heroism_gives_temporary_hit_points_each_turn_and_keeps_fear_off() {
    let mut scenario = fight("heroism", 1, 1.5);
    let frightened = EffectId::from("effect.condition.frightened");
    let (caster, foe) = (scenario.entity("caster"), scenario.entity("foe"));
    lay(&mut scenario, foe, caster, &frightened);
    scenario.probe("caster").assert_effect(frightened.clone());
    act(&mut scenario, "heroism", "caster");
    let amount = casting_modifier(&scenario) as u32;
    assert!(amount > 0);
    scenario
        .probe("caster")
        .assert_no_effect(frightened.clone());
    lay(&mut scenario, foe, caster, &frightened);
    scenario.probe("caster").assert_no_effect(frightened);
    assert_eq!(
        temp_hp(&scenario, "caster"),
        0,
        "not before her turn starts"
    );
    for _ in 0..2 {
        scenario.probe("caster").end_turn();
        round(&mut scenario);
        assert_eq!(temp_hp(&scenario, "caster"), amount);
        // The spell goes on once the Temporary Hit Points are gone
        scenario
            .probe("caster")
            .d20_force_outcome(CONCENTRATION, D20CheckOutcome::Success)
            .damage(amount, DamageType::Slashing)
            .assert_effect(effect("heroism"));
        assert_eq!(temp_hp(&scenario, "caster"), 0);
    }
}

#[test]
fn hideous_laughter_holds_its_target_down_until_a_save() {
    let mut scenario = fight("hideous_laughter", 1, 3.0);
    let laughter = effect("hideous_laughter");
    let wisdom = Ability::Wisdom;
    let failed = D20CheckOutcome::Failure;
    cast_against(&mut scenario, "hideous_laughter", wisdom, failed, "foe");
    scenario
        .probe("foe")
        .assert_effect("effect.condition.prone")
        .assert_effect("effect.condition.incapacitated");
    // A Prone creature stands up as its turn starts: this one can't. It may crawl, and saves
    // again as its turn ends
    scenario.probe("caster").end_turn();
    scenario.probe("foe").end_turn();
    scenario
        .probe("foe")
        .assert_effect("effect.condition.prone")
        .assert_effect(laughter.clone());
    assert_eq!(checks(&scenario, "foe", &save(wisdom)).len(), 2);

    // Hurt, she saves again, with Advantage
    let source = ModifierSource::Effect(laughter.clone());
    let had_advantage = |scenario: &Scenario| {
        checks(scenario, "foe", &save(wisdom))[0]
            .advantage_tracker()
            .summary()
            .contains_key(&source)
    };
    assert!(!had_advantage(&scenario));
    scenario.probe("foe").damage(1, DamageType::Slashing);
    assert_eq!(checks(&scenario, "foe", &save(wisdom)).len(), 3);
    assert!(had_advantage(&scenario));
    scenario
        .probe("foe")
        .assert_effect(laughter.clone())
        .d20_force_outcome(save(wisdom), D20CheckOutcome::Success)
        .damage(1, DamageType::Slashing)
        .assert_no_effect(laughter)
        .assert_no_effect("effect.condition.incapacitated");
    scenario.probe("caster").assert_no_concentration();
}

// -- Mage Armor, Armor of Shadows --

fn dexterity_and(scenario: &Scenario, handle: &str, base: i32) -> i32 {
    base + modifier(scenario, handle, Ability::Dexterity)
}

#[test]
fn mage_armor_makes_the_base_ac_13_until_armor_is_donned() {
    let mut scenario = meet("mage_armor", 1, 1.5);
    let mage_armor = effect("mage_armor");
    let plain = scenario.probe("caster").armor_class();
    assert_eq!(plain, dexterity_and(&scenario, "caster", 10));
    act(&mut scenario, "mage_armor", "caster");
    assert_eq!(scenario.probe("caster").armor_class(), plain + 3);
    scenario
        .probe("caster")
        .equip("item.leather_armor")
        .assert_no_effect(mage_armor);

    let armored = scenario.target("caster");
    assert!(
        scenario
            .probe("caster")
            .usable_on("action.mage_armor", armored)
            .is_err(),
        "a creature in armor is no target"
    );
}

#[rstest]
#[case("hero.barbarian", Ability::Constitution)]
#[case("hero.monk", Ability::Wisdom)]
fn mage_armor_and_unarmored_defense_never_add_up(#[case] hero: &str, #[case] ability: Ability) {
    let mut scenario = meet("mage_armor", 1, 1.5);
    let beside = [0.0, 0.0, 1.5];
    stand(&mut scenario, "friend", hero, PLAYERS, beside);
    let own = dexterity_and(&scenario, "friend", 10) + modifier(&scenario, "friend", ability);
    assert_eq!(scenario.probe("friend").armor_class(), own);
    act(&mut scenario, "mage_armor", "friend");
    let best = own.max(dexterity_and(&scenario, "friend", 13));
    assert_eq!(scenario.probe("friend").armor_class(), best);
}

#[test]
fn armor_of_shadows_casts_mage_armor_on_the_warlock_for_nothing() {
    let mut scenario = Scenario::new();
    let here = [0.0, 0.0, 0.0];
    stand(&mut scenario, "caster", "hero.warlock", PLAYERS, here);
    let entity = scenario.entity("caster");
    systems::feats::add_feat(
        &mut scenario.engine_state,
        entity,
        &"nat20_core::feat.warlock.invocation.armor_of_shadows"
            .parse()
            .unwrap(),
    )
    .unwrap();
    let slots = scenario
        .probe("caster")
        .resource_tiered("resource.warlock.pact_magic_spell_slot", 2);
    let plain = scenario.probe("caster").armor_class();
    scenario
        .probe("caster")
        .act("action.armor_of_shadows")
        .perform();
    scenario.probe("caster").assert_effect(effect("mage_armor"));
    assert_eq!(scenario.probe("caster").armor_class(), plain + 3);
    assert_eq!(
        scenario
            .probe("caster")
            .resource_tiered("resource.warlock.pact_magic_spell_slot", 2),
        slots
    );
}

// -- Protection from Evil and Good --

#[rstest]
#[case("monster.skeleton", true)]
#[case("monster.bandit", false)]
fn protection_from_evil_and_good_wards_off_the_undead_and_not_a_bandit(
    #[case] monster: &str,
    #[case] warded: bool,
) {
    let mut scenario = Scenario::new();
    let here = [0.0, 0.0, 0.0];
    stand(&mut scenario, "caster", "hero.wizard", PLAYERS, here);
    let spell = "protection_from_evil_and_good";
    know(&mut scenario, "caster", spell, 1);
    scenario
        .spawn_monster("foe", monster)
        .faction(GOBLINS)
        .position([1.5, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    act(&mut scenario, spell, "caster");
    let attack = scenario
        .probe("foe")
        .preview_attack_roll("caster", "action.melee_attack", MAIN);
    let protection = ModifierSource::Effect(effect(spell));
    assert_eq!(
        attack.advantage_tracker().summary().get(&protection),
        warded.then_some(&AdvantageType::Disadvantage)
    );
    let (caster, foe) = (scenario.entity("caster"), scenario.entity("foe"));
    for condition in ["charmed", "frightened"] {
        let id = EffectId::new("nat20_core", format!("effect.condition.{condition}"));
        lay(&mut scenario, foe, caster, &id);
        assert_eq!(
            scenario.probe("caster").has_effect(id.clone()),
            !warded,
            "{condition}"
        );
        // From itself, neither is kept off
        lay(&mut scenario, caster, caster, &id);
        scenario.probe("caster").assert_effect(id);
    }
}
