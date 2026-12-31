//! The cantrips of DAT-7 (SRD 5.2.1, Spells): what each one's rules do at the table. Their
//! levels, schools, ranges and dice are checked against the seed in `srd_trades_seed.rs`.

use nat20_core::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::action::ActionContext,
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageRoll, DamageRollResult, DamageType},
        dice::{DiceSet, DieSize},
        id::{ActionId, EffectId, SpeciesId, SpellId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        level::CharacterLevels,
        modifier::{Modifiable, ModifierKindResult, ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        spells::spellbook::{GrantedSpellSource, SpellSource},
        time::TimeMode,
        vision::LightLevel,
    },
    engine::{action_prompt::ActionPromptKind, event::EventKind},
    systems::{self, vision},
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;

const MAIN: EquipmentSlot = EquipmentSlot::MeleeMainHand;
const SPELL_ATTACK: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Spell);
const MELEE_ATTACK: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

fn know(scenario: &mut Scenario, handle: &str, spell: &str) {
    let entity = scenario.entity(handle);
    systems::spells::add_spell(
        &mut scenario.engine_state,
        entity,
        &SpellId::new("nat20_core", format!("spell.{spell}")),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species(
                "nat20_core::species.human".parse::<SpeciesId>().unwrap(),
            ),
            level: 0,
        },
    )
    .unwrap();
}

/// A `hero` of a level who knows `spell`, a foe `metres` away that acts only when told to, and the fight between them
/// with the hero's turn first
fn cast(hero: &str, level: u8, spell: &str, metres: f32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("caster", hero)
        .level(level)
        .faction("faction.players")
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_hero("foe", "hero.fighter")
        .level(8)
        .faction("faction.goblins")
        .position([metres, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    know(&mut scenario, "caster", spell);
    scenario
        .encounter()
        .initiative_order(vec!["caster", "foe"])
        .build();
    scenario
}

/// To the caster's next turn
fn round(scenario: &mut Scenario) {
    scenario.probe("caster").end_turn();
    scenario.probe("foe").end_turn();
}

/// The caster at a level no test hero is built for: only the character level changes
fn raise(scenario: &mut Scenario, level: u8) {
    let entity = scenario.entity("caster");
    let levels = systems::helpers::get_component_mut::<CharacterLevels>(
        &mut scenario.engine_state.world,
        entity,
    );
    let class = levels.first_class().expect("a class").clone();
    while levels.total_level() < level {
        levels.level_up(&class).unwrap();
    }
}

fn modifier(scenario: &Scenario, ability: Ability) -> i32 {
    systems::helpers::get_component::<AbilityScoreMap>(
        &scenario.engine_state.world,
        scenario.entity("caster"),
    )
    .ability_modifier(&ability)
    .total()
}

/// The best of the abilities a granted spell may be cast with
fn casting_modifier(scenario: &Scenario) -> i32 {
    [Ability::Intelligence, Ability::Wisdom, Ability::Charisma]
        .into_iter()
        .map(|ability| modifier(scenario, ability))
        .max()
        .unwrap()
}

/// The caster's last damage roll
fn damage(scenario: &Scenario) -> DamageRollResult {
    scenario
        .event_filter()
        .actor("caster")
        .filter()
        .into_iter()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollResolved { result, .. } => Some(result.clone()),
            _ => None,
        })
        .expect("a damage roll")
}

/// The dice of a damage roll with their type
fn dice(roll: &DamageRollResult) -> Vec<(DiceSet, DamageType)> {
    roll.components
        .iter()
        .flat_map(|component| {
            component
                .result
                .iter()
                .filter_map(|(_, kind)| match kind {
                    ModifierKindResult::Dice(dice) => {
                        Some((dice.dice().clone(), component.damage_type))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn ability_of(roll: &DamageRollResult) -> Vec<Ability> {
    roll.components[0]
        .result
        .iter()
        .filter_map(|(source, _)| match source {
            ModifierSource::Ability(ability) => Some(*ability),
            _ => None,
        })
        .collect()
}

fn hit(scenario: &mut Scenario, kind: D20CheckKind, action: &str) {
    scenario
        .probe("caster")
        .d20_force_outcome(kind, D20CheckOutcome::Success)
        .act(action)
        .context_filter(|context, _| context.equipped_slot().is_none_or(|slot| *slot == MAIN))
        .target_entity("foe")
        .perform();
}

fn contexts(scenario: &Scenario, action: &str) -> Vec<ActionContext> {
    systems::actions::available_actions(&scenario.engine_state, scenario.entity("caster"))
        .get(&ActionId::new("nat20_core", action))
        .map(|uses| uses.iter().map(|(context, _)| context.clone()).collect())
        .unwrap_or_default()
}

// -- Shocking Grasp, Starry Wisp, Vicious Mockery --

#[rstest]
#[case("shocking_grasp", 1.5, DamageType::Lightning)]
#[case("starry_wisp", 9.0, DamageType::Radiant)]
fn an_attack_cantrip_deals_its_damage_and_leaves_its_mark(
    #[case] spell: &str,
    #[case] metres: f32,
    #[case] damage_type: DamageType,
) {
    for (level, count) in [(1, 1), (5, 2)] {
        let mut scenario = cast("hero.wizard", level, spell, metres);
        hit(&mut scenario, SPELL_ATTACK, &format!("action.{spell}"));
        assert_eq!(
            dice(&damage(&scenario)),
            vec![(DiceSet::new(count, DieSize::D8), damage_type)]
        );
        scenario
            .probe("foe")
            .assert_effect(format!("effect.spell.{spell}").as_str());
    }
}

#[test]
fn shocking_grasp_stops_opportunity_attacks_until_the_targets_next_turn() {
    let answers = |shocked: bool| {
        let mut scenario = cast("hero.wizard", 1, "shocking_grasp", 1.5);
        if shocked {
            hit(&mut scenario, SPELL_ATTACK, "action.shocking_grasp");
        }
        scenario.movement("caster", [-6.0, 0.0, 0.0]);
        let foe = scenario.entity("foe");
        scenario
            .engine_state
            .next_prompt_entity(foe)
            .is_some_and(|prompt| matches!(prompt.kind, ActionPromptKind::Reactions { .. }))
    };
    assert!(answers(false), "a foe left alone may strike at the leaver");
    assert!(!answers(true));

    let mut scenario = cast("hero.wizard", 1, "shocking_grasp", 1.5);
    hit(&mut scenario, SPELL_ATTACK, "action.shocking_grasp");
    scenario.probe("caster").end_turn();
    scenario
        .probe("foe")
        .assert_no_effect("effect.spell.shocking_grasp");
}

#[test]
fn starry_wisp_lights_its_target_and_takes_the_good_of_being_invisible() {
    let mut scenario = cast("hero.wizard", 1, "starry_wisp", 9.0);
    scenario
        .probe("foe")
        .apply_effect("effect.condition.invisible");
    let (caster, foe) = (scenario.entity("caster"), scenario.entity("foe"));
    assert!(vision::invisible_to(&scenario.engine_state, caster, foe));
    scenario
        .probe("foe")
        .apply_effect("effect.spell.starry_wisp");
    assert!(!vision::invisible_to(&scenario.engine_state, caster, foe));

    // To the end of the caster's next turn: this turn's end is not it
    let mut scenario = cast("hero.wizard", 1, "starry_wisp", 9.0);
    hit(&mut scenario, SPELL_ATTACK, "action.starry_wisp");
    round(&mut scenario);
    scenario
        .probe("foe")
        .assert_effect("effect.spell.starry_wisp");
    scenario.probe("caster").end_turn();
    scenario
        .probe("foe")
        .assert_no_effect("effect.spell.starry_wisp");
}

#[test]
fn faerie_fire_takes_the_good_of_being_invisible_too() {
    let mut scenario = cast("hero.wizard", 1, "starry_wisp", 9.0);
    scenario
        .probe("foe")
        .apply_effect("effect.condition.invisible")
        .apply_effect("effect.spell.faerie_fire");
    let (caster, foe) = (scenario.entity("caster"), scenario.entity("foe"));
    assert!(!vision::invisible_to(&scenario.engine_state, caster, foe));
}

#[test]
fn chill_touch_keeps_its_target_from_healing() {
    let mut scenario = cast("hero.wizard", 1, "chill_touch", 1.5);
    hit(&mut scenario, SPELL_ATTACK, "action.chill_touch");
    let foe = scenario.entity("foe");
    let hurt = scenario.probe("foe").hp();
    systems::health::heal(&mut scenario.engine_state.world, foe, 3);
    scenario.probe("foe").assert_hp(Operator::Equal(hurt));
    round(&mut scenario);
    scenario.probe("caster").end_turn();
    systems::health::heal(&mut scenario.engine_state.world, foe, 3);
    scenario.probe("foe").assert_hp(Operator::Greater(hurt));
}

#[test]
fn vicious_mockery_spoils_the_next_attack_only() {
    let mut scenario = cast("hero.wizard", 1, "vicious_mockery", 1.5);
    let save = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));
    let mocked = EffectId::new("nat20_core", "effect.spell.vicious_mockery");
    let mock = |scenario: &mut Scenario, outcome| {
        scenario
            .probe("foe")
            .d20_force_outcome(save.clone(), outcome);
        scenario
            .probe("caster")
            .act("action.vicious_mockery")
            .target_entity("foe")
            .perform();
    };
    mock(&mut scenario, D20CheckOutcome::Success);
    scenario.probe("foe").assert_no_effect(mocked.clone());
    round(&mut scenario);
    mock(&mut scenario, D20CheckOutcome::Failure);
    assert_eq!(
        dice(&damage(&scenario)),
        vec![(DiceSet::new(1, DieSize::D6), DamageType::Psychic)]
    );
    scenario.probe("foe").assert_effect(mocked.clone());
    scenario.probe("caster").end_turn();
    scenario
        .probe("foe")
        .d20_force_outcome(MELEE_ATTACK, D20CheckOutcome::Failure)
        .act("action.melee_attack")
        .context_filter(|context, _| context.equipped_slot() == Some(&MAIN))
        .target_entity("caster")
        .perform();
    scenario
        .event_filter()
        .actor("foe")
        .d20_advantage(
            MELEE_ATTACK,
            ModifierSource::Effect(mocked.clone()),
            AdvantageType::Disadvantage,
        )
        .assert_event_count(1);
    scenario.probe("foe").assert_no_effect(mocked);
}

// -- Light and flame --

#[test]
fn light_shines_from_the_caster_and_a_second_cast_replaces_it() {
    let mut scenario = cast("hero.wizard", 1, "light", 9.0);
    for _ in 0..2 {
        scenario.probe("caster").act("action.light").perform();
        scenario
            .probe("caster")
            .assert_effect_instances("effect.spell.light", 1);
        round(&mut scenario);
    }
    scenario.engine_state.ambient_light = LightLevel::Darkness;
    let foe = scenario.entity("foe");
    // 5 m is about 16 feet, inside the Bright Light; 9 m is about 30 feet, in the Dim
    assert_eq!(
        vision::light_on(&scenario.engine_state, foe),
        LightLevel::Dim
    );
    scenario.probe("foe").teleport([5.0, 0.0, 0.0]);
    assert_eq!(
        vision::light_on(&scenario.engine_state, foe),
        LightLevel::Bright
    );
}

#[test]
fn produce_flame_lights_the_caster_and_offers_the_hurl_while_it_burns() {
    let mut scenario = cast("hero.wizard", 5, "produce_flame", 9.0);
    scenario
        .probe("caster")
        .assert_no_action("action.produce_flame_hurl")
        .act("action.produce_flame")
        .perform();
    scenario
        .probe("caster")
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_effect("effect.spell.produce_flame");
    hit(&mut scenario, SPELL_ATTACK, "action.produce_flame_hurl");
    assert_eq!(
        dice(&damage(&scenario)),
        vec![(DiceSet::new(2, DieSize::D8), DamageType::Fire)]
    );
    scenario
        .probe("caster")
        .assert_effect("effect.spell.produce_flame")
        .assert_action_unavailable("action.produce_flame_hurl");
    round(&mut scenario);
    scenario
        .probe("caster")
        .assert_action_available("action.produce_flame_hurl");
}

// -- Resistance --

#[test]
fn resistance_takes_a_d4_off_the_chosen_damage_once_a_turn() {
    let mut scenario = cast("hero.wizard", 4, "resistance", 9.0);
    let caster = scenario.target("caster");
    scenario
        .probe("caster")
        .act("action.resistance")
        .variant("variant.resistance.acid")
        .target(caster)
        .perform();
    scenario
        .probe("caster")
        .assert_effect("effect.spell.resistance.acid")
        .assert_concentration("effect.spell.resistance.acid");
    // The hits must not break the spell
    scenario.probe("caster").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Concentration),
        D20CheckOutcome::Success,
    );
    let mut lost = |damage_type| {
        let before = scenario.probe("caster").hp();
        scenario.probe("caster").damage(6, damage_type);
        before - scenario.probe("caster").hp()
    };
    assert_eq!(lost(DamageType::Cold), 6);
    let acid = lost(DamageType::Acid);
    assert!((2..=5).contains(&acid), "{acid}");
    assert_eq!(lost(DamageType::Acid), 6, "once a turn");
}

/// The d4 can be read off the damage roll afterwards, so a log can show it
#[test]
fn resistance_leaves_its_d4_on_the_damage_roll() {
    let mut scenario = cast("hero.wizard", 4, "resistance", 9.0);
    let caster = scenario.target("caster");
    scenario
        .probe("caster")
        .act("action.resistance")
        .variant("variant.resistance.acid")
        .target(caster)
        .perform();
    // The splashes must not break the spell
    scenario.probe("caster").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Concentration),
        D20CheckOutcome::Success,
    );
    let target = scenario.entity("caster");
    let mut splash = |damage_type| {
        let mut roll =
            DamageRoll::new(ModifierMap::from(ModifierSource::Base, 2), damage_type).roll(false);
        let _ = systems::health::damage(&mut scenario.engine_state, target, &mut roll, None, None);
        roll
    };
    assert!(splash(DamageType::Cold).reductions.is_empty());
    let acid = splash(DamageType::Acid);
    let [resistance] = &acid.reductions[..] else {
        panic!("{:?}", acid.reductions);
    };
    assert_eq!(
        resistance.source,
        ModifierSource::Effect(EffectId::from("effect.spell.resistance.acid"))
    );
    assert_eq!(resistance.roll.dice().to_string(), "1d4");
    assert_eq!(resistance.bonus, 0);
    let rolled = resistance.roll.total() as i32;
    assert_eq!(resistance.taken, rolled.min(2), "only 2 to take");
    assert_eq!(acid.total, 2 - resistance.taken);
}

/// "Whenever you take damage, you must succeed on a Constitution saving throw": a blow
/// that dealt none asks for none
#[test]
fn a_blow_that_deals_no_damage_asks_for_no_concentration_save() {
    let mut scenario = cast("hero.wizard", 4, "resistance", 9.0);
    let caster = scenario.target("caster");
    scenario
        .probe("caster")
        .act("action.resistance")
        .variant("variant.resistance.acid")
        .target(caster)
        .perform();
    scenario
        .probe("caster")
        .d20_force_outcome(
            D20CheckKind::SavingThrow(SavingThrowKind::Concentration),
            D20CheckOutcome::Failure,
        )
        .damage(1, DamageType::Acid)
        .assert_effect("effect.spell.resistance.acid")
        .damage(1, DamageType::Cold)
        .assert_no_effect("effect.spell.resistance.acid");
}

// -- Sorcerous Burst --

#[test]
fn sorcerous_burst_adds_a_d8_for_each_8_up_to_the_ability_modifier() {
    let mut scenario = cast("hero.wizard", 1, "sorcerous_burst", 9.0);
    let most = casting_modifier(&scenario) as usize;
    assert!(most > 0);
    let mut burst = 0;
    for _ in 0..150 {
        let foe = scenario.entity("foe");
        systems::health::heal_full(&mut scenario.engine_state.world, foe);
        scenario
            .probe("caster")
            .d20_force_outcome(SPELL_ATTACK, D20CheckOutcome::Success)
            .act("action.sorcerous_burst")
            .variant("variant.sorcerous_burst.cold")
            .target_entity("foe")
            .perform();
        let roll = damage(&scenario);
        assert_eq!(roll.components[0].damage_type, DamageType::Cold);
        let rolls = roll.components[0]
            .result
            .iter()
            .find_map(|(_, kind)| match kind {
                ModifierKindResult::Dice(dice) => Some(dice.rolls().to_vec()),
                _ => None,
            })
            .expect("dice");
        let eights = rolls.iter().filter(|die| **die == 8).count();
        assert_eq!(rolls.len(), 1 + eights.min(most), "{rolls:?}");
        assert_eq!(roll.total as u32, rolls.iter().sum::<u32>());
        burst += usize::from(rolls.len() > 1);
        round(&mut scenario);
    }
    // Not one 8 in 150 casts: 1 in 500 million
    assert!(burst > 0);
}

// -- Shillelagh --

/// A Druid with a Quarterstaff imbued by Shillelagh, a foe beside her
fn staff(level: u8) -> Scenario {
    let mut scenario = cast("hero.druid", level, "shillelagh", 1.5);
    scenario
        .probe("caster")
        .unequip(&MAIN)
        .equip("item.quarterstaff");
    scenario.probe("caster").act("action.shillelagh").perform();
    scenario
}

#[rstest]
#[case(1, DiceSet::new(1, DieSize::D8))]
#[case(5, DiceSet::new(1, DieSize::D10))]
#[case(11, DiceSet::new(1, DieSize::D12))]
#[case(17, DiceSet::new(2, DieSize::D6))]
fn shillelagh_gives_the_staff_the_casters_ability_and_a_bigger_die(
    #[case] level: u8,
    #[case] die: DiceSet,
) {
    let mut scenario = staff(1);
    raise(&mut scenario, level);
    hit(&mut scenario, MELEE_ATTACK, "action.melee_attack");
    let roll = damage(&scenario);
    assert_eq!(dice(&roll), vec![(die, DamageType::Bludgeoning)]);
    assert_eq!(ability_of(&roll), vec![Ability::Wisdom]);
    let check = scenario
        .probe("caster")
        .preview_attack_roll("foe", "action.melee_attack", MAIN);
    assert!(
        check
            .modifiers()
            .get(&ModifierSource::Ability(Ability::Wisdom))
            .is_some()
    );
}

#[test]
fn shillelagh_deals_force_to_a_target_that_minds_it_more() {
    let mut scenario = staff(1);
    // Resistance to Bludgeoning, Piercing and Slashing damage
    scenario.probe("foe").apply_effect("effect.barbarian.rage");
    hit(&mut scenario, MELEE_ATTACK, "action.melee_attack");
    assert_eq!(
        damage(&scenario).components[0].damage_type,
        DamageType::Force
    );
}

#[test]
fn shillelagh_needs_a_club_or_staff_in_hand_and_ends_when_it_is_let_go() {
    let mut scenario = staff(1);
    scenario
        .probe("caster")
        .assert_effect("effect.spell.shillelagh")
        .unequip(&MAIN);
    scenario.engine_state.update(0.0);
    scenario
        .probe("caster")
        .assert_no_effect("effect.spell.shillelagh");
    round(&mut scenario);
    scenario
        .probe("caster")
        .assert_action_unavailable("action.shillelagh")
        .equip("item.dagger")
        .assert_action_unavailable("action.shillelagh")
        .unequip(&MAIN)
        .equip("item.club")
        .assert_action_available("action.shillelagh");
}

// -- True Strike --

fn armed(level: u8, weapon: &str) -> Scenario {
    let mut scenario = cast("hero.wizard", level, "true_strike", 1.5);
    scenario.probe("caster").unequip(&MAIN).equip(weapon);
    scenario
}

#[rstest]
#[case(1, 0)]
#[case(5, 1)]
#[case(11, 2)]
#[case(17, 3)]
fn true_strike_attacks_with_the_weapon_and_the_casters_ability(
    #[case] level: u8,
    #[case] extra: u32,
) {
    let mut scenario = armed(1, "item.quarterstaff");
    raise(&mut scenario, level);
    hit(&mut scenario, MELEE_ATTACK, "action.true_strike");
    let roll = damage(&scenario);
    assert_eq!(ability_of(&roll), vec![Ability::Intelligence]);
    let dice = dice(&roll);
    assert_eq!(dice[0].1, DamageType::Bludgeoning);
    let radiant: Vec<_> = dice[1..].to_vec();
    match extra {
        0 => assert!(radiant.is_empty(), "{radiant:?}"),
        _ => assert_eq!(
            radiant,
            vec![(DiceSet::new(extra, DieSize::D6), DamageType::Radiant)]
        ),
    }
    scenario
        .probe("caster")
        .assert_resource("resource.action", Operator::Equal(0));
}

#[test]
fn true_strike_deals_radiant_to_a_target_that_minds_it_more() {
    let mut scenario = armed(1, "item.quarterstaff");
    scenario.probe("foe").apply_effect("effect.barbarian.rage");
    hit(&mut scenario, MELEE_ATTACK, "action.true_strike");
    assert_eq!(
        damage(&scenario).components[0].damage_type,
        DamageType::Radiant
    );
}

#[test]
fn true_strike_is_offered_only_with_a_weapon_the_caster_is_proficient_with() {
    let hands = |weapon: &str| {
        contexts(&armed(1, weapon), "action.true_strike")
            .iter()
            .map(|context| context.equipped_slot().copied())
            .collect::<Vec<_>>()
    };
    assert_eq!(hands("item.quarterstaff"), vec![Some(MAIN)]);
    // A Martial weapon, which a Wizard has no training with
    assert!(hands("item.longsword").is_empty());
    let mut scenario = armed(1, "item.quarterstaff");
    scenario.probe("caster").unequip(&MAIN);
    assert!(contexts(&scenario, "action.true_strike").is_empty());
}

#[test]
fn true_strike_is_the_magic_action_and_opens_no_extra_attack() {
    let mut scenario = cast("hero.fighter", 5, "true_strike", 1.5);
    scenario
        .probe("caster")
        .unequip(&MAIN)
        .unequip(&EquipmentSlot::MeleeOffHand)
        .equip("item.shortsword")
        .equip("item.shortsword");
    hit(&mut scenario, MELEE_ATTACK, "action.true_strike");
    scenario
        .probe("caster")
        .assert_action_unavailable("action.melee_attack");
    assert!(contexts(&scenario, "action.light_extra_attack").is_empty());
}

#[test]
fn agonizing_blast_joins_true_strike() {
    let mut scenario = cast("hero.warlock", 2, "true_strike", 1.5);
    let blast = "effect.warlock.invocation.agonizing_blast.true_strike";
    scenario
        .probe("caster")
        .unequip(&MAIN)
        .equip("item.dagger")
        .apply_effect(blast);
    hit(&mut scenario, MELEE_ATTACK, "action.true_strike");
    let charisma = modifier(&scenario, Ability::Charisma);
    let roll = damage(&scenario);
    let sources: Vec<_> = roll
        .components
        .iter()
        .flat_map(|component| component.result.iter())
        .filter(|(_, kind)| **kind == ModifierKindResult::Flat(charisma))
        .map(|(source, _)| source.clone())
        .collect();
    assert!(
        sources.contains(&ModifierSource::Ability(Ability::Charisma)),
        "{sources:?}"
    );
    assert!(
        sources.contains(&ModifierSource::Effect(blast.into())),
        "{sources:?}"
    );
}

#[test]
fn a_wand_of_true_strike_attacks_with_the_weapon_in_hand() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("caster", "hero.wizard")
        .level(1)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("foe", "monster.ogre")
        .position([1.5, 0.0, 0.0], false)
        .spawn();
    scenario
        .probe("caster")
        .unequip(&MAIN)
        .equip("item.quarterstaff")
        .give_item("item.cantrip_wand_true_strike");
    hit(&mut scenario, MELEE_ATTACK, "action.true_strike");
    assert_eq!(ability_of(&damage(&scenario)), vec![Ability::Intelligence]);
}

// -- Narrated --

#[test]
fn the_narrated_cantrips_leave_their_mark_and_nothing_else() {
    let mut scenario = cast("hero.wizard", 1, "mage_hand", 9.0);
    know(&mut scenario, "caster", "message");
    know(&mut scenario, "caster", "elementalism");
    scenario.probe("caster").act("action.mage_hand").perform();
    scenario
        .probe("caster")
        .assert_effect("effect.spell.mage_hand");
    round(&mut scenario);
    scenario
        .probe("caster")
        .act("action.message")
        .target_entity("foe")
        .perform();
    scenario.probe("foe").assert_effect("effect.spell.message");
    // One round: to the start of the caster's next turn
    round(&mut scenario);
    scenario
        .probe("foe")
        .assert_no_effect("effect.spell.message");
    scenario
        .probe("caster")
        .act("action.elementalism")
        .perform();
    scenario
        .event_filter()
        .action_performed("action.elementalism")
        .assert_event_count(1);
}
