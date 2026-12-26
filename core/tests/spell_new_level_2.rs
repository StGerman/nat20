//! The spells of level 2 of DAT-9 (SRD 5.2.1, Spells), and what the engine keeps of the told ones
//! of DAT-10 and DAT-11: what each one's rules do at the table.
//! Their levels, schools, ranges and dice are checked against the seed in `srd_trades_seed.rs`.

use hecs::Entity;
use nat20_core::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::action::{ActionConditionResolution, ActionContext},
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome, D20CheckResult, RollMode},
        damage::{AttackSource, DamageRollResult, DamageType},
        dice::{DiceSet, DiceSetResult, DieSize},
        effects::effect::{EffectEntiyReference, EffectInstanceTemplate, EffectLifetimeTemplate},
        id::{EffectId, SpeciesId, SpellId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::{Modifiable, ModifierKind, ModifierKindResult, ModifierSource},
        saving_throw::SavingThrowKind,
        skill::Skill,
        spells::spellbook::{GrantedSpellSource, SpellSource},
        time::{TimeDuration, TimeMode, TurnBoundary},
        vision::LightLevel,
    },
    engine::event::EventKind,
    systems::{self, time::RestKind},
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;

const MAIN: EquipmentSlot = EquipmentSlot::MeleeMainHand;
const SPELL_ATTACK: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Spell);
const MELEE_ATTACK: D20CheckKind =
    D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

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

/// The dice in one source's part of a roll, a flat part beside them or not
fn dice_sets(kind: &ModifierKindResult) -> Vec<&DiceSetResult> {
    match kind {
        ModifierKindResult::Dice(dice) => vec![dice],
        ModifierKindResult::Composite(parts) => parts.iter().flat_map(dice_sets).collect(),
        _ => Vec::new(),
    }
}

fn dice_from(roll: &DamageRollResult, source: &ModifierSource) -> Vec<(DiceSet, DamageType)> {
    let mut found = Vec::new();
    for component in &roll.components {
        for (from, kind) in component.result.iter() {
            if from == source {
                let sets = dice_sets(kind).into_iter();
                found.extend(sets.map(|dice| (dice.dice(), component.damage_type)));
            }
        }
    }
    found
}

/// What the dice of a damage roll of one type show
fn faces(roll: &DamageRollResult) -> Vec<u32> {
    let parts = roll.components[0].result.iter();
    parts
        .flat_map(|(_, kind)| dice_sets(kind))
        .flat_map(|dice| dice.rolls().to_vec())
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

/// Casts a spell that is laid on its caster alone
fn cast(scenario: &mut Scenario, spell: &str) {
    scenario
        .probe("caster")
        .act(format!("action.{spell}").as_str())
        .perform();
}

fn cast_variant(scenario: &mut Scenario, spell: &str, variant: &str, target: &str) {
    scenario
        .probe("caster")
        .act(format!("action.{spell}").as_str())
        .variant(format!("variant.{spell}.{variant}").as_str())
        .target_entity(target)
        .perform();
}

/// A friend of the caster's, a fighter, beside them
fn befriend(scenario: &mut Scenario, metres: f32) {
    let at = [0.0, 0.0, metres];
    stand(scenario, "friend", "hero.fighter", PLAYERS, at);
}

/// The caster, a friend beside them and a foe, in a fight
fn three(spell: &str, level: u8) -> Scenario {
    let mut scenario = meet(spell, level, 1.5);
    befriend(&mut scenario, 1.5);
    begin(&mut scenario, &["caster", "friend", "foe"]);
    scenario
}

/// Whether the caster can use the action on `target`
fn usable(scenario: &mut Scenario, action: &str, target: &str) -> bool {
    let target = scenario.target(target);
    scenario.probe("caster").usable_on(action, target).is_ok()
}

fn melee_mode(scenario: &mut Scenario, attacker: &str, target: &str) -> RollMode {
    scenario
        .probe(attacker)
        .preview_attack_roll(target, "action.melee_attack", MAIN)
        .advantage_tracker()
        .roll_mode()
}

fn dice(scenario: &Scenario, handle: &str) -> Vec<(DiceSet, DamageType)> {
    dice_from(&damage(scenario, handle), &ModifierSource::Base)
}

/// How many instances of a spell's effect the creature has
fn instances(scenario: &Scenario, handle: &str, id: &EffectId) -> usize {
    systems::effects::effects(&scenario.engine_state.world, scenario.entity(handle))
        .values()
        .filter(|instance| instance.effect_id == *id)
        .count()
}

// -- Acid Arrow --

#[rstest]
#[case(2, 4, 2)]
#[case(3, 5, 3)]
fn acid_arrow_burns_again_at_the_end_of_the_targets_next_turn(
    #[case] level: u8,
    #[case] first: u32,
    #[case] later: u32,
) {
    let mut scenario = fight("acid_arrow", level, 10.0);
    scenario
        .probe("caster")
        .d20_force_outcome(SPELL_ATTACK, D20CheckOutcome::Success);
    act(&mut scenario, "acid_arrow", "foe");
    assert_eq!(
        dice(&scenario, "caster"),
        d(first, DieSize::D4, DamageType::Acid)
    );
    let full = healed(&mut scenario, "foe");
    scenario.probe("caster").end_turn();
    scenario.probe("foe").assert_hp(Operator::Equal(full));
    round(&mut scenario);
    let taken = full - scenario.probe("foe").hp();
    assert!((later..=later * 4).contains(&taken), "{later}d4: {taken}");
    scenario.probe("foe").assert_no_effect(effect("acid_arrow"));
}

#[test]
fn acid_arrow_splashes_a_target_it_misses_for_half_of_the_first_damage_only() {
    let mut scenario = fight("acid_arrow", 2, 10.0);
    let full = scenario.probe("foe").hp();
    scenario
        .probe("caster")
        .d20_force_outcome(SPELL_ATTACK, D20CheckOutcome::Failure);
    act(&mut scenario, "acid_arrow", "foe");
    let rolled: u32 = faces(&damage(&scenario, "caster")).into_iter().sum();
    scenario
        .probe("foe")
        .assert_hp(Operator::Equal(full - rolled / 2))
        .assert_no_effect(effect("acid_arrow"));
}

// -- Barkskin, Darkvision, Enhance Ability, Protection from Poison --

#[test]
fn barkskin_lifts_a_lower_armor_class_to_17_and_leaves_a_higher_one() {
    let mut scenario = three("barkskin", 2);
    assert!(scenario.probe("caster").armor_class() < 17);
    act(&mut scenario, "barkskin", "caster");
    assert_eq!(scenario.probe("caster").armor_class(), 17);

    // Chain mail's 16, then with a shield 18
    let mut scenario = three("barkskin", 2);
    assert_eq!(scenario.probe("friend").armor_class(), 16);
    act(&mut scenario, "barkskin", "friend");
    assert_eq!(scenario.probe("friend").armor_class(), 17);
    scenario
        .probe("friend")
        .equip("item.longsword")
        .equip("item.shield");
    assert_eq!(scenario.probe("friend").armor_class(), 18);
}

#[test]
fn darkvision_reaches_150_feet() {
    let mut scenario = three("darkvision", 2);
    let friend = scenario.entity("friend");
    act(&mut scenario, "darkvision", "friend");
    assert_eq!(
        systems::vision::darkvision_feet(&scenario.engine_state, friend),
        150
    );
}

#[test]
fn enhance_ability_gives_advantage_on_the_checks_of_one_ability() {
    let mut scenario = three("enhance_ability", 2);
    cast_variant(&mut scenario, "enhance_ability", "dexterity", "friend");
    let source = ModifierSource::Effect(effect("enhance_ability.dexterity"));
    let mut probe = scenario.probe("friend");
    for skill in [Skill::Acrobatics, Skill::Stealth, Skill::Initiative] {
        probe.assert_d20_advantage(
            &D20CheckKind::Skill(skill),
            &source,
            AdvantageType::Advantage,
        );
    }
    probe.assert_d20_no_advantage(
        &D20CheckKind::Skill(Skill::Athletics),
        &source,
        AdvantageType::Advantage,
    );
}

#[test]
fn enhance_ability_touches_one_more_creature_with_a_slot_of_level_3() {
    let mut scenario = three("enhance_ability", 3);
    scenario
        .probe("caster")
        .act("action.enhance_ability")
        .variant("variant.enhance_ability.strength")
        .target_entities(vec!["caster", "friend"])
        .perform();
    for handle in ["caster", "friend"] {
        scenario
            .probe(handle)
            .assert_effect(effect("enhance_ability.strength"));
    }
}

#[test]
fn protection_from_poison_ends_the_condition_and_resists_the_damage() {
    let mut scenario = three("protection_from_poison", 2);
    let poisoned = EffectId::from("effect.condition.poisoned");
    let (foe, friend) = (scenario.entity("foe"), scenario.entity("friend"));
    lay(&mut scenario, foe, friend, &poisoned);
    scenario.probe("friend").assert_effect(poisoned.clone());
    act(&mut scenario, "protection_from_poison", "friend");
    scenario
        .probe("friend")
        .assert_no_effect(poisoned)
        .assert_effect(effect("protection_from_poison"))
        .assert_damage_resistance(DamageType::Poison);
}

// -- Blur, Mirror Image --

#[test]
fn attacks_against_a_blurred_creature_have_disadvantage() {
    let mut scenario = fight("blur", 2, 1.5);
    assert_eq!(melee_mode(&mut scenario, "foe", "caster"), RollMode::Normal);
    cast(&mut scenario, "blur");
    assert_eq!(
        melee_mode(&mut scenario, "foe", "caster"),
        RollMode::Disadvantage
    );
    assert_eq!(melee_mode(&mut scenario, "caster", "foe"), RollMode::Normal);
    scenario
        .probe("caster")
        .assert_concentration(effect("blur"));
}

/// A fighter, who has no Shield to raise, behind their images, and the foe's turn to strike
fn imaged() -> Scenario {
    let mut scenario = Scenario::new();
    let (here, there) = ([0.0, 0.0, 0.0], [1.5, 0.0, 0.0]);
    stand(&mut scenario, "caster", "hero.fighter", PLAYERS, here);
    stand(&mut scenario, "foe", "hero.fighter", GOBLINS, there);
    know(&mut scenario, "caster", "mirror_image", 2);
    begin(&mut scenario, &["caster", "foe"]);
    cast(&mut scenario, "mirror_image");
    scenario.probe("caster").end_turn();
    scenario
}

/// The foe's attack hits the caster behind their images; the images left, the d6s that sent it
/// into one and the d6s that let it through
fn strike_an_image(scenario: &mut Scenario) -> (usize, Option<Vec<u8>>, Option<Vec<u8>>) {
    strike(scenario, "foe", "caster", D20CheckOutcome::Success);
    let left = instances(scenario, "caster", &effect("mirror_image"));
    let attack = checks(scenario, "foe", &MELEE_ATTACK)[0].clone();
    (left, attack.diverted, attack.not_diverted)
}

#[test]
fn a_hit_strikes_an_image_when_one_of_its_d6s_shows_3_or_more() {
    let (mut struck, mut through) = (0, 0);
    while struck < 4 || through < 1 {
        let mut scenario = imaged();
        let mut left = instances(&scenario, "caster", &effect("mirror_image"));
        assert_eq!(left, 3);
        while left > 0 {
            let full = healed(&mut scenario, "caster");
            let (now, rolls, passed) = strike_an_image(&mut scenario);
            if let Some(rolls) = rolls {
                assert_eq!(rolls.len(), left, "a d6 for each image");
                assert!(rolls.iter().any(|die| *die >= 3));
                assert_eq!((now, passed), (left - 1, None));
                scenario.probe("caster").assert_hp(Operator::Equal(full));
                struck += 1;
            } else {
                let passed = passed.expect("the dice that let it through");
                assert_eq!((now, passed.len()), (left, left));
                assert!(passed.iter().all(|die| *die < 3));
                scenario.probe("caster").assert_hp(Operator::Less(full));
                through += 1;
            }
            left = now;
            scenario.probe("foe").end_turn();
            scenario.probe("caster").end_turn();
        }
    }
}

#[test]
fn a_blinded_attacker_is_not_fooled_and_a_miss_destroys_no_image() {
    let mut scenario = imaged();
    strike(&mut scenario, "foe", "caster", D20CheckOutcome::Failure);
    let images = effect("mirror_image");
    assert_eq!(instances(&scenario, "caster", &images), 3);

    let (foe, caster) = (scenario.entity("foe"), scenario.entity("caster"));
    lay(
        &mut scenario,
        caster,
        foe,
        &EffectId::from("effect.condition.blinded"),
    );
    scenario.probe("foe").end_turn();
    scenario.probe("caster").end_turn();
    assert_eq!(strike_an_image(&mut scenario), (3, None, None));
}

#[test]
fn mirror_image_cast_again_has_three_images_and_no_more() {
    let mut scenario = imaged();
    round(&mut scenario);
    cast(&mut scenario, "mirror_image");
    assert_eq!(instances(&scenario, "caster", &effect("mirror_image")), 3);
}

// -- Calm Emotions --

/// The sphere takes in the caster, their friend and the foe
fn calm(scenario: &mut Scenario, choice: &str) {
    scenario
        .probe("caster")
        .act("action.calm_emotions")
        .variant(format!("variant.calm_emotions.{choice}").as_str())
        .target_point([1.5, 0.0, 1.5])
        .perform();
}

#[test]
fn calm_emotions_ends_charm_and_fear_and_keeps_them_off() {
    let mut scenario = three("calm_emotions", 2);
    let (foe, friend) = (scenario.entity("foe"), scenario.entity("friend"));
    let conditions = ["charmed", "frightened"]
        .map(|name| EffectId::new("nat20_core", format!("effect.condition.{name}")));
    for condition in &conditions {
        lay(&mut scenario, foe, friend, condition);
        scenario.probe("friend").assert_effect(condition.clone());
    }
    scenario
        .probe("friend")
        .d20_force_outcome(save(Ability::Charisma), D20CheckOutcome::Failure);
    calm(&mut scenario, "immunity");
    for condition in &conditions {
        scenario.probe("friend").assert_no_effect(condition.clone());
        lay(&mut scenario, foe, friend, condition);
        scenario.probe("friend").assert_no_effect(condition.clone());
    }
}

#[test]
fn an_indifferent_creature_minds_again_once_it_or_an_ally_is_hurt() {
    let indifferent = effect("calm_emotions.indifferent");
    for hurt in ["foe", "ally", "friend"] {
        let mut scenario = three("calm_emotions", 2);
        stand(
            &mut scenario,
            "ally",
            "hero.fighter",
            GOBLINS,
            [30.0, 0.0, 0.0],
        );
        for (handle, outcome) in [
            ("foe", D20CheckOutcome::Failure),
            ("friend", D20CheckOutcome::Success),
        ] {
            scenario
                .probe(handle)
                .d20_force_outcome(save(Ability::Charisma), outcome);
        }
        calm(&mut scenario, "indifference");
        scenario
            .probe("friend")
            .assert_no_effect(indifferent.clone());
        scenario.probe("foe").assert_effect(indifferent.clone());
        scenario.probe(hurt).damage(1, DamageType::Slashing);
        let minds = hurt != "friend";
        assert_eq!(
            scenario.probe("foe").has_effect(indifferent.clone()),
            !minds,
            "{hurt} is hurt"
        );
    }
}

// -- Dragon's Breath, Flame Blade --

#[rstest]
#[case(2, 3)]
#[case(4, 5)]
fn dragons_breath_is_breathed_at_the_level_of_the_spell_and_saved_against_the_casters_dc(
    #[case] level: u8,
    #[case] count: u32,
) {
    let mut scenario = three("dragons_breath", level);
    cast_variant(&mut scenario, "dragons_breath", "cold", "friend");
    scenario
        .probe("caster")
        .assert_no_action("action.dragons_breath_cold")
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .end_turn();
    scenario
        .probe("foe")
        .d20_force_outcome(save(Ability::Dexterity), D20CheckOutcome::Success);
    scenario
        .probe("friend")
        .act("action.dragons_breath_cold")
        .target_point([1.5, 0.0, 0.0])
        .perform();
    assert_eq!(
        dice(&scenario, "friend"),
        d(count, DieSize::D6, DamageType::Cold)
    );
    // Eight, the caster's Proficiency Bonus and the ability they cast it with
    let dc = 8 + 2 + casting_modifier(&scenario);
    scenario
        .event_filter()
        .actor("foe")
        .d20_dc(save(Ability::Dexterity), dc)
        .assert_event_count(1);
    scenario
        .probe("friend")
        .assert_resource("resource.action", Operator::Equal(0));
}

#[rstest]
#[case(2, 3)]
#[case(3, 4)]
fn flame_blade_gives_light_and_a_melee_spell_attack(#[case] level: u8, #[case] count: u32) {
    let mut scenario = fight("flame_blade", level, 1.5);
    scenario
        .probe("caster")
        .assert_no_action("action.flame_blade_strike");
    cast(&mut scenario, "flame_blade");
    scenario
        .probe("caster")
        .d20_force_outcome(SPELL_ATTACK, D20CheckOutcome::Success)
        .assert_concentration(effect("flame_blade"));
    act(&mut scenario, "flame_blade_strike", "foe");
    let roll = damage(&scenario, "caster");
    assert_eq!(
        dice_from(&roll, &ModifierSource::Base),
        d(count, DieSize::D6, DamageType::Fire)
    );
    let rolled: u32 = faces(&roll).into_iter().sum();
    assert_eq!(roll.total, rolled as i32 + casting_modifier(&scenario));

    scenario.engine_state.ambient_light = LightLevel::Darkness;
    let caster = scenario.entity("caster");
    assert_eq!(
        systems::vision::light_on(&scenario.engine_state, caster),
        LightLevel::Bright
    );
}

// -- Heat Metal --

#[test]
fn heat_metal_burns_and_the_weapon_is_dropped_on_a_failed_save() {
    let mut scenario = fight("heat_metal", 2, 5.0);
    scenario
        .probe("foe")
        .assert_equipped(&MAIN, Some("item.greatsword"))
        .d20_force_outcome(save(Ability::Constitution), D20CheckOutcome::Failure);
    cast_variant(&mut scenario, "heat_metal", "weapon", "foe");
    assert_eq!(
        dice(&scenario, "caster"),
        d(2, DieSize::D8, DamageType::Fire)
    );
    scenario
        .probe("foe")
        .assert_equipped(&MAIN, None)
        // What it let go of burns it no more
        .assert_no_effect(effect("heat_metal.weapon"))
        .assert_no_effect(effect("heat_metal.scorched"));
}

#[rstest]
#[case("weapon", D20CheckOutcome::Success)]
#[case("armor", D20CheckOutcome::Failure)]
#[case("armor", D20CheckOutcome::Success)]
fn metal_that_is_not_dropped_gives_disadvantage_and_burns_again(
    #[case] object: &str,
    #[case] outcome: D20CheckOutcome,
) {
    let mut scenario = fight("heat_metal", 3, 5.0);
    scenario
        .probe("foe")
        .d20_force_outcome(save(Ability::Constitution), outcome);
    cast_variant(&mut scenario, "heat_metal", object, "foe");
    let scorched = ModifierSource::Effect(effect("heat_metal.scorched"));
    let disadvantage = AdvantageType::Disadvantage;
    scenario
        .probe("foe")
        .assert_equipped(&MAIN, Some("item.greatsword"))
        .assert_d20_advantage(
            &D20CheckKind::Skill(Skill::Athletics),
            &scorched,
            disadvantage,
        );
    assert_eq!(
        scenario
            .probe("foe")
            .preview_attack_roll("caster", "action.melee_attack", MAIN)
            .advantage_tracker()
            .summary()
            .get(&scorched),
        Some(&disadvantage)
    );
    // "on each of your later turns"
    scenario
        .probe("caster")
        .assert_action_unavailable("action.heat_metal_again")
        .end_turn();
    round(&mut scenario);
    scenario
        .probe("foe")
        .assert_no_effect(effect("heat_metal.scorched"));
    healed(&mut scenario, "foe");
    act(&mut scenario, "heat_metal_again", "foe");
    assert_eq!(
        dice(&scenario, "caster"),
        d(3, DieSize::D8, DamageType::Fire)
    );
    scenario
        .probe("foe")
        .assert_effect(effect("heat_metal.scorched"));
    scenario
        .probe("caster")
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource("resource.action", Operator::Equal(1));
}

#[test]
fn heat_metal_needs_metal() {
    let mut scenario = fight("heat_metal", 2, 5.0);
    let there = [5.0, 0.0, 5.0];
    scenario
        .spawn_monster("wolf", "monster.wolf")
        .faction(GOBLINS)
        .position(there, false)
        .spawn();
    for target in ["wolf", "caster"] {
        scenario
            .probe("caster")
            .act("action.heat_metal")
            .variant("variant.heat_metal.weapon")
            .target_entity(target)
            .assert_perform_fails();
    }
}

// -- Magic Weapon --

#[rstest]
#[case(2, 1)]
#[case(3, 2)]
#[case(6, 3)]
fn magic_weapon_gives_its_bonus_to_attack_and_damage_rolls(#[case] level: u8, #[case] bonus: i32) {
    let mut scenario = three("magic_weapon", level);
    cast_variant(&mut scenario, "magic_weapon", "melee", "friend");
    scenario.probe("caster").end_turn();
    strike(&mut scenario, "friend", "foe", D20CheckOutcome::Success);
    let source = ModifierSource::Effect(effect("magic_weapon.melee"));
    scenario
        .event_filter()
        .actor("friend")
        .d20_modifier(MELEE_ATTACK, source.clone(), bonus)
        .assert_event_count(1);
    let given: i32 = damage(&scenario, "friend")
        .components
        .iter()
        .flat_map(|component| component.result.iter())
        .filter(|(from, _)| **from == source)
        .map(|(_, kind)| match kind {
            ModifierKindResult::Flat(flat) => *flat,
            _ => 0,
        })
        .sum();
    assert_eq!(given, bonus);
}

#[test]
fn magic_weapon_ends_when_the_weapon_is_let_go_or_the_spell_is_cast_again() {
    let enchanted = effect("magic_weapon.melee");
    let mut scenario = three("magic_weapon", 2);
    cast_variant(&mut scenario, "magic_weapon", "melee", "friend");
    scenario
        .probe("friend")
        .assert_effect(enchanted.clone())
        .unequip_to_inventory(&MAIN)
        .assert_no_effect(enchanted.clone());

    let mut scenario = three("magic_weapon", 2);
    cast_variant(&mut scenario, "magic_weapon", "melee", "friend");
    scenario.probe("caster").end_turn();
    scenario.probe("friend").end_turn();
    round(&mut scenario);
    scenario.probe("caster").equip("item.quarterstaff");
    cast_variant(&mut scenario, "magic_weapon", "melee", "caster");
    scenario.probe("caster").assert_effect(enchanted.clone());
    scenario.probe("friend").assert_no_effect(enchanted);
}

// -- Mind Spike, Shatter --

#[test]
fn mind_spike_strips_the_invisible_of_their_benefit_against_the_caster_alone() {
    let mut scenario = three("mind_spike", 2);
    cast_against(
        &mut scenario,
        "mind_spike",
        Ability::Wisdom,
        D20CheckOutcome::Failure,
        "foe",
    );
    assert_eq!(
        dice(&scenario, "caster"),
        d(3, DieSize::D8, DamageType::Psychic)
    );
    healed(&mut scenario, "foe");
    let foe = scenario.entity("foe");
    lay(
        &mut scenario,
        foe,
        foe,
        &EffectId::from("effect.condition.invisible"),
    );
    let state = &scenario.engine_state;
    let unseen_by =
        |handle: &str| systems::vision::invisible_to(state, scenario.entity(handle), foe);
    assert!(!unseen_by("caster"));
    assert!(unseen_by("friend"));
}

#[test]
fn mind_spike_does_half_and_no_more_on_a_success() {
    let mut scenario = fight("mind_spike", 2, 5.0);
    let full = scenario.probe("foe").hp();
    cast_against(
        &mut scenario,
        "mind_spike",
        Ability::Wisdom,
        D20CheckOutcome::Success,
        "foe",
    );
    let rolled: u32 = faces(&damage(&scenario, "caster")).into_iter().sum();
    scenario
        .probe("foe")
        .assert_hp(Operator::Equal(full - rolled / 2))
        .assert_no_effect(effect("mind_spike"));
}

#[rstest]
#[case("monster.animated_armor", RollMode::Disadvantage)]
#[case("monster.wolf", RollMode::Normal)]
fn a_construct_saves_against_shatter_with_disadvantage(
    #[case] monster: &str,
    #[case] mode: RollMode,
) {
    let mut scenario = meet("shatter", 2, 10.0);
    scenario
        .spawn_monster("creature", monster)
        .faction(GOBLINS)
        .position([10.0, 0.0, 2.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("caster")
        .act("action.shatter")
        .target_point([10.0, 0.0, 1.0])
        .perform();
    assert_eq!(
        dice(&scenario, "caster"),
        d(3, DieSize::D8, DamageType::Thunder)
    );
    let constitution = save(Ability::Constitution);
    for (handle, expected) in [("creature", mode), ("foe", RollMode::Normal)] {
        scenario
            .event_filter()
            .actor(handle)
            .d20_roll_mode(constitution.clone(), expected)
            .assert_event_count(1);
    }
}

// -- Prayer of Healing --

#[test]
fn prayer_of_healing_heals_and_gives_what_a_short_rest_does_once_a_day() {
    let mut scenario = meet("prayer_of_healing", 2, 30.0);
    befriend(&mut scenario, 1.5);
    let winds = "resource.fighter.second_wind";
    let full = scenario.probe("friend").resource(winds);
    scenario
        .probe("friend")
        .damage(20, DamageType::Slashing)
        .act("action.fighter.second_wind")
        .perform();
    scenario
        .probe("friend")
        .damage(12, DamageType::Slashing)
        .assert_resource(winds, Operator::Equal(full - 1));
    let before = scenario.probe("friend").hp();
    act(&mut scenario, "prayer_of_healing", "friend");
    let healed = scenario.probe("friend").hp() - before;
    assert!((2..=16).contains(&healed), "2d8: {healed}");
    scenario
        .probe("friend")
        .assert_resource(winds, Operator::Equal(full));
    // Rested, the caster has their action back
    let can = |scenario: &mut Scenario| {
        scenario.probe("caster").rest(RestKind::Short);
        usable(scenario, "action.prayer_of_healing", "friend")
    };
    assert!(!can(&mut scenario), "until its Long Rest");
    scenario.probe("friend").rest(RestKind::Short);
    assert!(!can(&mut scenario));
    scenario.probe("friend").rest(RestKind::Long);
    assert!(can(&mut scenario));
}

#[test]
fn prayer_of_healing_takes_too_long_for_a_fight() {
    let mut scenario = three("prayer_of_healing", 2);
    scenario
        .probe("caster")
        .assert_action_unavailable("action.prayer_of_healing");
}

// -- Shining Smite --

#[test]
fn shining_smite_adds_radiant_dice_and_lights_the_target_up() {
    let mut scenario = paladin("shining_smite", 2, "hero.fighter");
    strike(&mut scenario, "caster", "foe", D20CheckOutcome::Success);
    answer(&mut scenario, "shining_smite");
    let smite = ModifierSource::Action("action.shining_smite".into());
    assert_eq!(
        dice_from(&damage(&scenario, "caster"), &smite),
        d(2, DieSize::D6, DamageType::Radiant)
    );
    scenario.probe("foe").assert_effect(effect("shining_smite"));
    scenario
        .probe("caster")
        .assert_concentration(effect("shining_smite"));
    assert_eq!(
        melee_mode(&mut scenario, "caster", "foe"),
        RollMode::Advantage
    );

    let foe = scenario.entity("foe");
    scenario.engine_state.ambient_light = LightLevel::Darkness;
    assert_eq!(
        systems::vision::light_on(&scenario.engine_state, foe),
        LightLevel::Bright
    );
    lay(
        &mut scenario,
        foe,
        foe,
        &EffectId::from("effect.condition.invisible"),
    );
    let caster = scenario.entity("caster");
    assert!(!systems::vision::invisible_to(
        &scenario.engine_state,
        caster,
        foe
    ));
}

// -- Warding Bond --

/// The caster has warded their friend
fn warded() -> Scenario {
    let mut scenario = three("warding_bond", 2);
    act(&mut scenario, "warding_bond", "friend");
    scenario
        .probe("friend")
        .assert_effect(effect("warding_bond"));
    scenario
}

#[test]
fn warding_bond_guards_its_target_and_hurts_its_caster() {
    let mut scenario = three("warding_bond", 2);
    let before = scenario.probe("friend").armor_class();
    act(&mut scenario, "warding_bond", "friend");
    assert_eq!(scenario.probe("friend").armor_class(), before + 1);
    let (caster, friend) = (scenario.probe("caster").hp(), scenario.probe("friend").hp());
    scenario
        .probe("friend")
        .assert_damage_resistance(DamageType::Slashing)
        .damage(10, DamageType::Slashing)
        .assert_hp(Operator::Equal(friend - 5));
    scenario
        .probe("caster")
        .assert_hp(Operator::Equal(caster - 5));
    // 8, halved for the friend, and halved again for a red dragonborn
    scenario.probe("friend").damage(8, DamageType::Fire);
    scenario
        .probe("caster")
        .assert_hp(Operator::Equal(caster - 7));
}

#[test]
fn warding_bond_ends_when_its_caster_falls_or_is_too_far() {
    let bond = effect("warding_bond");
    let mut scenario = warded();
    scenario.probe("caster").damage(200, DamageType::Slashing);
    scenario.probe("caster").end_turn();
    scenario.probe("friend").assert_no_effect(bond.clone());

    let mut scenario = warded();
    scenario.probe("friend").teleport([17.0, 0.0, 0.0]);
    scenario.probe("caster").end_turn();
    scenario.probe("friend").assert_effect(bond.clone());
    scenario.probe("friend").teleport([20.0, 0.0, 0.0]);
    scenario.probe("friend").end_turn();
    scenario.probe("friend").assert_no_effect(bond);
}

#[test]
fn warding_bond_is_for_another_creature() {
    let mut scenario = three("warding_bond", 2);
    for (target, expected) in [("friend", true), ("caster", false)] {
        assert_eq!(
            usable(&mut scenario, "action.warding_bond", target),
            expected,
            "{target}"
        );
    }
}

// -- The rules of the told spells: Alter Self --

const UNARMED: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Unarmed));

/// The caster takes a form, by the spell or by its Magic action
fn change(scenario: &mut Scenario, spell: &str, form: &str) {
    scenario
        .probe("caster")
        .act(format!("action.{spell}").as_str())
        .variant(format!("variant.alter_self.{form}").as_str())
        .perform();
}

#[rstest]
#[case("claws", DamageType::Slashing)]
#[case("fangs", DamageType::Piercing)]
#[case("hooves", DamageType::Bludgeoning)]
#[case("horns", DamageType::Piercing)]
fn natural_weapons_strike_with_a_d6_and_the_casting_ability(
    #[case] form: &str,
    #[case] damage_type: DamageType,
) {
    let mut scenario = fight("alter_self", 2, 1.5);
    change(&mut scenario, "alter_self", form);
    scenario
        .probe("caster")
        .assert_concentration(effect(&format!("alter_self.{form}")))
        .end_turn();
    round(&mut scenario);
    scenario
        .probe("caster")
        .d20_force_outcome(UNARMED, D20CheckOutcome::Success)
        .act("action.unarmed_attack")
        .target_entity("foe")
        .perform();
    let intelligence = modifier(&scenario, "caster", Ability::Intelligence);
    assert_ne!(
        intelligence,
        modifier(&scenario, "caster", Ability::Strength)
    );
    let roll = damage(&scenario, "caster");
    assert_eq!(
        dice_from(&roll, &ModifierSource::Base),
        d(1, DieSize::D6, damage_type)
    );
    assert_eq!(roll.total, faces(&roll)[0] as i32 + intelligence);

    let attack = checks(&scenario, "caster", &UNARMED).remove(0);
    let modifiers = attack.check.modifiers();
    assert!(
        modifiers
            .get(&ModifierSource::Ability(Ability::Intelligence))
            .is_some()
    );
    assert!(
        modifiers
            .get(&ModifierSource::Ability(Ability::Strength))
            .is_none()
    );
}

#[test]
fn a_new_look_gives_no_weapons() {
    let mut scenario = fight("alter_self", 2, 1.5);
    change(&mut scenario, "alter_self", "change_appearance");
    let roll = systems::loadout::attack_damage_roll(
        &scenario.engine_state.world,
        scenario.entity("caster"),
        &ActionContext::unarmed_attack(),
    );
    assert_eq!(roll.components[0].damage_type, DamageType::Bludgeoning);
    let base = roll.components[0].modifiers().get(&ModifierSource::Base);
    assert_eq!(base, Some(&ModifierKind::Flat(1)));
}

#[test]
fn a_changed_form_keeps_the_time_left_and_the_concentration() {
    let mut scenario = fight("alter_self", 2, 1.5);
    let (claws, water) = (
        effect("alter_self.claws"),
        effect("alter_self.aquatic_adaptation"),
    );
    change(&mut scenario, "alter_self", "claws");
    let whole = scenario
        .probe("caster")
        .effect_remaining_turns(claws.clone());
    scenario.probe("caster").end_turn();
    round(&mut scenario);
    let left = scenario
        .probe("caster")
        .effect_remaining_turns(claws.clone());
    assert!(left < whole, "{left:?} of {whole:?}");

    change(&mut scenario, "alter_self_change", "aquatic_adaptation");
    scenario
        .probe("caster")
        .assert_no_effect(claws.clone())
        .assert_effect_instances(water.clone(), 1)
        .assert_concentration(water.clone());
    assert_eq!(
        scenario
            .probe("caster")
            .effect_remaining_turns(water.clone()),
        left
    );
    // The new form offers the change too, and losing Concentration ends it
    scenario.probe("caster").end_turn();
    round(&mut scenario);
    change(&mut scenario, "alter_self_change", "horns");
    scenario.probe("caster").assert_no_effect(water.clone());
    let caster = scenario.entity("caster");
    systems::spells::break_concentration(&mut scenario.engine_state, caster);
    scenario
        .probe("caster")
        .assert_no_effect(effect("alter_self.horns"))
        .assert_no_action("action.alter_self_change");
}

// -- Enthrall --

fn perception(scenario: &Scenario, handle: &str) -> i32 {
    let entity = scenario.entity(handle);
    systems::d20::passive_score(&scenario.engine_state, entity, Skill::Perception)
}

#[rstest]
#[case(D20CheckOutcome::Failure, -10)]
#[case(D20CheckOutcome::Success, 0)]
fn an_enthralled_creature_notices_less(#[case] outcome: D20CheckOutcome, #[case] change: i32) {
    let mut scenario = meet("enthrall", 2, 3.0);
    let before = perception(&scenario, "foe");
    cast_against(&mut scenario, "enthrall", Ability::Wisdom, outcome, "foe");
    assert_eq!(perception(&scenario, "foe"), before + change);
}

#[test]
fn a_creature_the_caster_fights_is_never_enthralled() {
    let mut scenario = fight("enthrall", 2, 3.0);
    let before = perception(&scenario, "foe");
    act(&mut scenario, "enthrall", "foe");
    scenario.probe("foe").assert_no_effect(effect("enthrall"));
    assert_eq!(perception(&scenario, "foe"), before);
    let saved = checks(&scenario, "foe", &save(Ability::Wisdom)).remove(0);
    assert_eq!(saved.outcome, Some(D20CheckOutcome::Success));
}

// -- Zone of Truth, Detect Thoughts --

#[rstest]
#[case(D20CheckOutcome::Failure, true)]
#[case(D20CheckOutcome::Success, false)]
fn a_zone_of_truth_binds_those_who_fail_the_save(
    #[case] outcome: D20CheckOutcome,
    #[case] bound: bool,
) {
    let mut scenario = meet("zone_of_truth", 2, 9.0);
    scenario
        .probe("foe")
        .d20_force_outcome(save(Ability::Charisma), outcome);
    scenario
        .probe("caster")
        .act("action.zone_of_truth")
        .target_point([9.0, 0.0, 1.5])
        .perform();
    let zone = effect("zone_of_truth");
    scenario
        .probe("caster")
        .assert_effect_instances(zone.clone(), 1);
    scenario.probe("foe").assert_no_effect(zone.clone());
    let held = scenario
        .probe("foe")
        .has_effect("effect.spell.zone_of_truth.bound");
    assert_eq!(held, bound);
}

#[rstest]
#[case(D20CheckOutcome::Failure, true)]
#[case(D20CheckOutcome::Success, false)]
fn a_save_against_the_probe_ends_detect_thoughts(
    #[case] outcome: D20CheckOutcome,
    #[case] lasts: bool,
) {
    let mut scenario = fight("detect_thoughts", 2, 3.0);
    scenario
        .probe("caster")
        .assert_no_action("action.detect_thoughts_probe");
    cast(&mut scenario, "detect_thoughts");
    scenario
        .probe("caster")
        .assert_concentration(effect("detect_thoughts"))
        .end_turn();
    round(&mut scenario);
    let probe = "detect_thoughts_probe";
    cast_against(&mut scenario, probe, Ability::Wisdom, outcome, "foe");
    let sensing = scenario
        .probe("caster")
        .has_effect(effect("detect_thoughts"));
    assert_eq!(sensing, lasts);
    if !lasts {
        scenario
            .probe("caster")
            .assert_no_concentration()
            .assert_no_action("action.detect_thoughts_probe");
    }
}

// -- Continual Flame --

#[test]
fn a_continual_flame_burns_past_a_rest_and_can_be_covered() {
    let mut scenario = meet("continual_flame", 2, 5.0);
    act(&mut scenario, "continual_flame", "caster");
    scenario.engine_state.ambient_light = LightLevel::Darkness;
    let foe = scenario.entity("foe");
    let light = |scenario: &Scenario| systems::vision::light_on(&scenario.engine_state, foe);
    // 5 m is about 16 feet, inside the Bright Light
    assert_eq!(light(&scenario), LightLevel::Bright);
    scenario.probe("caster").rest(RestKind::Long);
    assert_eq!(light(&scenario), LightLevel::Bright);

    let flame = |scenario: &mut Scenario, action: &str| {
        let action = format!("action.{action}_continual_flame");
        scenario.probe("caster").act(action.as_str()).perform();
        scenario.probe("caster").rest(RestKind::Short);
    };
    flame(&mut scenario, "cover");
    assert_eq!(light(&scenario), LightLevel::Darkness);
    flame(&mut scenario, "uncover");
    assert_eq!(light(&scenario), LightLevel::Bright);
    scenario
        .probe("caster")
        .assert_no_action("action.uncover_continual_flame");
}

// -- Casting Time: 1 minute --

#[rstest]
#[case("identify", 1)]
#[case("illusory_script", 1)]
#[case("augury", 2)]
#[case("magic_mouth", 2)]
fn a_fight_has_no_minute_to_cast_in(#[case] spell: &str, #[case] level: u8) {
    let action = format!("action.{spell}");
    let mut scenario = meet(spell, level, 3.0);
    scenario
        .probe("caster")
        .assert_action_available(action.as_str());
    begin(&mut scenario, &["caster", "foe"]);
    scenario
        .probe("caster")
        .assert_action_unavailable(action.as_str());
}
