extern crate nat20_core;

use nat20_core::{
    components::{
        ability::{Ability, AbilityScore, AbilityScoreMap},
        actions::action::ActionConditionResolution,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageRollResult, DamageType},
        dice::{DiceSet, DieSize},
        effects::effect::{EffectEntiyReference, EffectInstanceTemplate, EffectLifetimeTemplate},
        id::{ItemId, SpellId},
        items::{
            equipment::{slots::EquipmentSlot, weapon::WeaponKind},
            inventory::{InventoryItemIdentifier, ItemIdFilter},
        },
        modifier::{Modifiable, ModifierKind, ModifierKindResult, ModifierSource},
        spells::spellbook::{GrantedSpellSource, SpellSource},
        time::{TimeDuration, TurnBoundary},
        vision::LightSources,
    },
    engine::{action_prompt::ActionPromptKind, event::EventKind},
    systems::{self, inventory::ItemLocation, time::RestKind},
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;

const LAY_ON_HANDS: &str = "resource.paladin.lay_on_hands";
const PALADINS_SMITE: &str = "resource.paladin.paladins_smite";
const CHANNEL_DIVINITY: &str = "resource.paladin.channel_divinity";
const DIVINE_SENSE: &str = "effect.paladin.divine_sense";
const SACRED_WEAPON: &str = "effect.paladin.devotion.sacred_weapon";
const IMBUE: &str = "action.paladin.devotion.sacred_weapon";
const MAIN: EquipmentSlot = EquipmentSlot::MeleeMainHand;
const SLOT: &str = "resource.spell_slot";

fn spawn_paladin(scenario: &mut Scenario, level: u8) {
    scenario
        .spawn_hero("paladin", "hero.paladin")
        .level(level)
        .faction("faction.players")
        .spawn();
    scenario
        .probe("paladin")
        .equip("item.chain_mail")
        .equip("item.shield")
        .equip("item.longsword");
}

/// A Paladin, a level 3 Fighter ally and `monster`, in reach of each other, on the
/// Paladin's turn.
fn fight(level: u8, monster: &str) -> Scenario {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, level);
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(3)
        .position([0.0, 0.0, 1.0], false)
        .spawn();
    scenario
        .spawn_monster("monster", monster)
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["paladin", "fighter", "monster"])
        .build();
    scenario
}

fn attack(scenario: &mut Scenario, outcome: D20CheckOutcome) {
    scenario
        .probe("paladin")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
            outcome,
        )
        .act("action.melee_attack")
        .target_entity("monster")
        .perform();
}

/// The slot levels Divine Smite is offered at, 0 for the free cast
fn smites_offered(scenario: &Scenario) -> Vec<u8> {
    let paladin = scenario.entity("paladin");
    let Some(prompt) = scenario.engine_state.next_prompt_entity(paladin) else {
        return Vec::new();
    };
    let ActionPromptKind::Reactions { options, .. } = &prompt.kind else {
        return Vec::new();
    };
    let mut levels: Vec<u8> = options
        .get(&paladin)
        .into_iter()
        .flatten()
        .filter(|option| option.action_id == "action.divine_smite".into())
        .map(|option| {
            if option.resource_cost.contains_key(&PALADINS_SMITE.into()) {
                0
            } else {
                option.context.spell.as_ref().unwrap().level
            }
        })
        .collect();
    levels.sort();
    levels
}

fn smite(scenario: &mut Scenario, free: bool) {
    scenario
        .react("paladin")
        .option_filter(move |option| {
            option.action_id == "action.divine_smite".into()
                && option.resource_cost.contains_key(&PALADINS_SMITE.into()) == free
        })
        .perform();
}

/// The Paladin's last damage roll, with every reaction to it applied
fn last_damage_roll(scenario: &Scenario) -> DamageRollResult {
    scenario
        .event_filter()
        .actor("paladin")
        .filter()
        .into_iter()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollResolved { result, .. } => Some(result.clone()),
            _ => None,
        })
        .expect("the paladin rolled damage")
}

/// The dice Divine Smite added to a roll; it must be Radiant and in the total
fn smite_dice(roll: &DamageRollResult) -> Option<DiceSet> {
    assert_eq!(
        roll.total,
        roll.components
            .iter()
            .map(|component| component.result.total())
            .sum::<i32>()
    );
    let source = ModifierSource::Action("action.divine_smite".into());
    roll.components.iter().find_map(|component| {
        component.result.iter().find_map(|(from, value)| {
            if *from != source {
                return None;
            }
            assert_eq!(component.damage_type, DamageType::Radiant);
            let ModifierKindResult::Dice(dice) = value else {
                panic!("Divine Smite rolls dice, not {value:?}");
            };
            Some(dice.dice())
        })
    })
}

fn damaged_fighter(scenario: &mut Scenario, missing: u32) -> u32 {
    scenario
        .probe("fighter")
        .damage(missing, DamageType::Slashing);
    scenario.probe("fighter").hp()
}

fn lay_on_hands(scenario: &mut Scenario, variant: &str, target: &str) {
    scenario
        .act("paladin", "action.paladin.lay_on_hands")
        .variant(format!("variant.lay_on_hands.{variant}").as_str())
        .target_entity(target)
        .perform();
}

fn poison_for_a_minute(scenario: &mut Scenario, handle: &str) {
    let entity = scenario.entity(handle);
    systems::effects::add_effect_template(
        &mut scenario.engine_state,
        entity,
        entity,
        ModifierSource::Custom("Test poison".to_string()),
        &EffectInstanceTemplate {
            effect_id: "effect.condition.poisoned".into(),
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
    scenario
        .probe(handle)
        .assert_effect("effect.condition.poisoned");
}

#[test]
fn a_level_1_paladin_has_the_srd_numbers() {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 1);
    // 10 + 1 (Constitution 13)
    assert_eq!(scenario.probe("paladin").max_hp(), 11);
    // Chain mail 16 + shield 2
    assert_eq!(scenario.probe("paladin").armor_class(), 18);
    scenario
        .probe("paladin")
        .assert_resource(LAY_ON_HANDS, Operator::Equal(5))
        // Half a caster's level, rounded up
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2))
        .assert_no_resource(PALADINS_SMITE)
        .assert_no_action("action.divine_smite");
    for action in [
        "action.bless",
        "action.command",
        "action.paladin.lay_on_hands",
    ] {
        scenario.probe("paladin").assert_action_available(action);
    }
}

#[test]
fn a_level_2_paladin_has_the_srd_numbers() {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 2);
    // d10 + 1, then 6 + 1
    assert_eq!(scenario.probe("paladin").max_hp(), 18);
    // Chain mail 16 + shield 2 + the Defense style 1
    assert_eq!(scenario.probe("paladin").armor_class(), 19);
    scenario
        .probe("paladin")
        .assert_resource(LAY_ON_HANDS, Operator::Equal(10))
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2))
        .assert_resource(PALADINS_SMITE, Operator::Equal(1))
        // Always prepared, beside the three spells he chose
        .assert_has_action("action.divine_smite");
    for action in ["action.bless", "action.command", "action.cure_wounds"] {
        scenario.probe("paladin").assert_action_available(action);
    }
}

#[rstest]
// Never more than the target is missing, the pool holds or was asked for
#[case("full", 4, 4)]
#[case("full", 14, 10)]
#[case("five", 14, 5)]
#[case("five", 3, 3)]
#[case("one", 14, 1)]
#[case("full", 0, 0)]
fn lay_on_hands_draws_from_the_pool_what_it_restores(
    #[case] variant: &str,
    #[case] missing: u32,
    #[case] restored: u32,
) {
    let mut scenario = fight(2, "monster.goblin_warrior");
    let hurt = damaged_fighter(&mut scenario, missing);
    lay_on_hands(&mut scenario, variant, "fighter");
    scenario
        .probe("fighter")
        .assert_hp(Operator::Equal(hurt + restored));
    scenario
        .probe("paladin")
        .assert_resource(LAY_ON_HANDS, Operator::Equal(10 - restored as u8))
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource("resource.action", Operator::Equal(1));
}

#[test]
fn an_empty_pool_heals_nobody_until_a_long_rest() {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 2);
    scenario
        .probe("paladin")
        .damage(12, DamageType::Slashing)
        .assert_hp(Operator::Equal(6));
    // "a creature (which could be yourself)"
    lay_on_hands(&mut scenario, "full", "paladin");
    scenario
        .probe("paladin")
        .assert_hp(Operator::Equal(16))
        .assert_resource(LAY_ON_HANDS, Operator::Equal(0))
        .assert_action_unavailable("action.paladin.lay_on_hands");
    scenario
        .probe("paladin")
        .rest(RestKind::Short)
        .assert_resource(LAY_ON_HANDS, Operator::Equal(0));
    scenario
        .probe("paladin")
        .rest(RestKind::Long)
        .assert_resource(LAY_ON_HANDS, Operator::Equal(10));
}

#[test]
fn lay_on_hands_ends_poisoned_for_5_points() {
    let mut scenario = fight(2, "monster.goblin_warrior");
    let hurt = damaged_fighter(&mut scenario, 8);
    poison_for_a_minute(&mut scenario, "fighter");
    lay_on_hands(&mut scenario, "poisoned", "fighter");
    scenario
        .probe("fighter")
        .assert_no_effect("effect.condition.poisoned")
        // "those points don't also restore Hit Points"
        .assert_hp(Operator::Equal(hurt));
    scenario
        .probe("paladin")
        .assert_resource(LAY_ON_HANDS, Operator::Equal(5));
}

#[test]
fn ending_poisoned_takes_5_points_in_the_pool() {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 1);
    scenario.probe("paladin").damage(1, DamageType::Slashing);
    poison_for_a_minute(&mut scenario, "paladin");
    lay_on_hands(&mut scenario, "one", "paladin");
    scenario.probe("paladin").end_turn();
    scenario
        .act("paladin", "action.paladin.lay_on_hands")
        .variant("variant.lay_on_hands.poisoned")
        .target_entity("paladin")
        .assert_perform_fails();
    scenario
        .probe("paladin")
        .assert_resource(LAY_ON_HANDS, Operator::Equal(4))
        .assert_effect("effect.condition.poisoned");
}

#[test]
fn divine_smite_is_free_once_then_takes_a_slot() {
    let mut scenario = fight(2, "monster.knight");

    attack(&mut scenario, D20CheckOutcome::Success);
    assert_eq!(smites_offered(&scenario), [0, 1]);
    smite(&mut scenario, true);
    assert_eq!(
        smite_dice(&last_damage_roll(&scenario)),
        Some(DiceSet::new(2, DieSize::D8))
    );
    scenario
        .probe("paladin")
        .assert_resource(PALADINS_SMITE, Operator::Equal(0))
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2))
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource("resource.reaction", Operator::Equal(1));

    for creature in ["paladin", "fighter", "monster"] {
        scenario.probe(creature).end_turn();
    }
    attack(&mut scenario, D20CheckOutcome::Success);
    assert_eq!(smites_offered(&scenario), [1]);
    smite(&mut scenario, false);
    assert_eq!(
        smite_dice(&last_damage_roll(&scenario)),
        Some(DiceSet::new(2, DieSize::D8))
    );
    scenario
        .probe("paladin")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(1));
}

#[test]
fn the_free_smite_returns_on_a_long_rest() {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 2);
    scenario
        .spawn_monster("monster", "monster.knight")
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    attack(&mut scenario, D20CheckOutcome::Success);
    smite(&mut scenario, true);
    scenario
        .probe("paladin")
        .assert_resource(PALADINS_SMITE, Operator::Equal(0))
        .rest(RestKind::Short)
        .assert_resource(PALADINS_SMITE, Operator::Equal(0))
        .rest(RestKind::Long)
        .assert_resource(PALADINS_SMITE, Operator::Equal(1));
}

#[test]
fn a_smite_joins_the_damage_the_target_takes() {
    let mut scenario = fight(2, "monster.knight");
    let before = scenario.probe("monster").hp();
    attack(&mut scenario, D20CheckOutcome::Success);
    smite(&mut scenario, true);
    let roll = last_damage_roll(&scenario);
    scenario
        .probe("monster")
        .assert_hp(Operator::Equal(before - roll.total as u32));
}

#[test]
fn a_declined_smite_spends_nothing() {
    let mut scenario = fight(2, "monster.knight");
    attack(&mut scenario, D20CheckOutcome::Success);
    scenario.react("paladin").option_none().perform();
    assert_eq!(smite_dice(&last_damage_roll(&scenario)), None);
    scenario
        .probe("paladin")
        .assert_resource(PALADINS_SMITE, Operator::Equal(1))
        .assert_resource("resource.bonus_action", Operator::Equal(1));
}

#[rstest]
#[case("monster.knight", D20CheckOutcome::CriticalSuccess, 4)]
#[case("monster.ogre_zombie", D20CheckOutcome::Success, 3)]
#[case("monster.bearded_devil", D20CheckOutcome::Success, 3)]
#[case("monster.ogre_zombie", D20CheckOutcome::CriticalSuccess, 6)]
fn a_smite_grows_on_fiends_undead_and_critical_hits(
    #[case] monster: &str,
    #[case] outcome: D20CheckOutcome,
    #[case] dice: u32,
) {
    let mut scenario = fight(2, monster);
    attack(&mut scenario, outcome);
    smite(&mut scenario, true);
    assert_eq!(
        smite_dice(&last_damage_roll(&scenario)),
        Some(DiceSet::new(dice, DieSize::D8))
    );
}

#[test]
fn a_miss_offers_no_smite() {
    let mut scenario = fight(2, "monster.knight");
    attack(&mut scenario, D20CheckOutcome::Failure);
    assert!(smites_offered(&scenario).is_empty());
}

#[test]
fn a_spent_bonus_action_offers_no_smite() {
    let mut scenario = fight(2, "monster.knight");
    damaged_fighter(&mut scenario, 1);
    lay_on_hands(&mut scenario, "one", "fighter");
    attack(&mut scenario, D20CheckOutcome::Success);
    assert!(smites_offered(&scenario).is_empty());
}

#[test]
fn an_allys_hit_offers_the_paladin_no_smite() {
    let mut scenario = fight(2, "monster.knight");
    scenario.probe("paladin").end_turn();
    scenario
        .probe("fighter")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
            D20CheckOutcome::Success,
        )
        .act("action.melee_attack")
        .target_entity("monster")
        .perform();
    assert!(smites_offered(&scenario).is_empty());
}

#[test]
fn an_unarmed_strike_can_smite() {
    let mut scenario = fight(2, "monster.knight");
    scenario
        .probe("paladin")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Unarmed)),
            D20CheckOutcome::Success,
        )
        .act("action.unarmed_attack")
        .target_entity("monster")
        .perform();
    assert_eq!(smites_offered(&scenario), [0, 1]);
}

/// "after hitting a target with a Melee weapon", which a thrown Javelin still is
#[test]
fn a_thrown_melee_weapon_can_smite() {
    let mut scenario = fight(2, "monster.knight");
    scenario
        .probe("paladin")
        .equip("item.javelin")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
            D20CheckOutcome::Success,
        )
        .act("action.thrown_attack")
        .target_entity("monster")
        .perform();
    assert_eq!(smites_offered(&scenario), [0, 1]);
}

// -- Level 3: Channel Divinity and the Oath of Devotion --

fn imbue(scenario: &mut Scenario) {
    scenario.act("paladin", IMBUE).perform();
}

/// What Sacred Weapon adds to the Paladin's attack roll on `target`
fn sacred_bonus(scenario: &mut Scenario, target: &str, slot: EquipmentSlot) -> Option<i32> {
    scenario
        .probe("paladin")
        .preview_attack_roll(target, "action.melee_attack", slot)
        .modifiers()
        .get(&ModifierSource::Effect(SACRED_WEAPON.into()))
        .map(|bonus| match bonus {
            ModifierKind::Flat(value) => *value,
            other => panic!("Sacred Weapon adds a number, not {other:?}"),
        })
}

fn in_pack(item: &str) -> InventoryItemIdentifier {
    InventoryItemIdentifier::Id {
        id: ItemId::from(item),
        filter: ItemIdFilter::First,
    }
}

#[test]
fn a_level_3_paladin_channels_divinity_and_has_his_oaths_spells() {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 3);
    scenario
        .probe("paladin")
        .assert_resource(LAY_ON_HANDS, Operator::Equal(15))
        .assert_resource_tiered(SLOT, 1, Operator::Equal(3))
        .assert_resource(CHANNEL_DIVINITY, Operator::Equal(2))
        .assert_action_available("action.paladin.divine_sense")
        .assert_action_available(IMBUE)
        // Always prepared, beside the four spells he chose
        .assert_action_available("action.protection_from_evil_and_good")
        .assert_action_available("action.shield_of_faith");
}

#[test]
fn channel_divinity_regains_one_use_on_a_short_rest_and_all_on_a_long_one() {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 3);
    imbue(&mut scenario);
    imbue(&mut scenario);
    scenario
        .probe("paladin")
        .assert_resource(CHANNEL_DIVINITY, Operator::Equal(0))
        .assert_action_unavailable("action.paladin.divine_sense")
        .assert_action_unavailable(IMBUE)
        .rest(RestKind::Short)
        .assert_resource(CHANNEL_DIVINITY, Operator::Equal(1))
        .rest(RestKind::Long)
        .assert_resource(CHANNEL_DIVINITY, Operator::Equal(2));
}

#[test]
fn divine_sense_takes_a_bonus_action_and_lasts_10_minutes() {
    let mut scenario = fight(3, "monster.ogre_zombie");
    scenario
        .act("paladin", "action.paladin.divine_sense")
        .perform();
    scenario
        .probe("paladin")
        .assert_effect(DIVINE_SENSE)
        .assert_resource(CHANNEL_DIVINITY, Operator::Equal(1))
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource("resource.action", Operator::Equal(1));
    assert_eq!(
        scenario
            .probe("paladin")
            .effect_remaining_turns(DIVINE_SENSE),
        Some(100)
    );
}

#[rstest]
#[case("effect.condition.incapacitated")]
#[case("effect.condition.stunned")]
fn divine_sense_ends_on_an_incapacitated_paladin(#[case] condition: &str) {
    let mut scenario = fight(3, "monster.ogre_zombie");
    scenario
        .act("paladin", "action.paladin.divine_sense")
        .perform();
    scenario.probe("paladin").apply_effect(condition);
    scenario.probe("paladin").assert_no_effect(DIVINE_SENSE);
}

#[test]
fn sacred_weapon_adds_charisma_to_the_swords_attack_rolls_for_10_minutes() {
    let mut scenario = fight(3, "monster.knight");
    assert_eq!(sacred_bonus(&mut scenario, "monster", MAIN), None);
    imbue(&mut scenario);
    scenario
        .probe("paladin")
        .assert_resource(CHANNEL_DIVINITY, Operator::Equal(1))
        // Part of the Attack action: nothing of its own
        .assert_resource("resource.action", Operator::Equal(1))
        .assert_resource("resource.bonus_action", Operator::Equal(1));
    // Charisma 15
    assert_eq!(sacred_bonus(&mut scenario, "monster", MAIN), Some(2));
    assert_eq!(
        scenario
            .probe("paladin")
            .effect_remaining_turns(SACRED_WEAPON),
        Some(100)
    );
}

#[test]
fn sacred_weapon_adds_at_least_1() {
    let mut scenario = fight(3, "monster.knight");
    let paladin = scenario.entity("paladin");
    systems::helpers::get_component_mut::<AbilityScoreMap>(
        &mut scenario.engine_state.world,
        paladin,
    )
    .set(Ability::Charisma, AbilityScore::new(Ability::Charisma, 6));
    imbue(&mut scenario);
    assert_eq!(sacred_bonus(&mut scenario, "monster", MAIN), Some(1));
}

#[test]
fn sacred_weapon_deals_radiant_to_a_target_that_minds_it_more() {
    let mut scenario = fight(3, "monster.knight");
    imbue(&mut scenario);
    attack(&mut scenario, D20CheckOutcome::Success);
    scenario.react("paladin").option_none().perform();
    assert_eq!(
        last_damage_roll(&scenario).components[0].damage_type,
        DamageType::Slashing
    );

    let mut scenario = fight(3, "monster.knight");
    // Resistance to Bludgeoning, Piercing and Slashing damage
    scenario
        .probe("monster")
        .apply_effect("effect.barbarian.rage");
    imbue(&mut scenario);
    attack(&mut scenario, D20CheckOutcome::Success);
    scenario.react("paladin").option_none().perform();
    assert_eq!(
        last_damage_roll(&scenario).components[0].damage_type,
        DamageType::Radiant
    );
}

#[test]
fn the_action_is_owed_to_an_attack_once_the_weapon_is_imbued() {
    let mut scenario = fight(3, "monster.knight");
    scenario
        .probe("paladin")
        .assert_action_available("action.bless")
        .assert_action_available("action.dodge");
    imbue(&mut scenario);
    scenario
        .probe("paladin")
        .assert_action_unavailable("action.bless")
        .assert_action_unavailable("action.dodge")
        .assert_action_available("action.melee_attack");
    attack(&mut scenario, D20CheckOutcome::Failure);
    scenario
        .probe("paladin")
        .assert_no_resource("resource.attack_action.owed")
        // No attack is left to imbue it for
        .assert_action_unavailable(IMBUE)
        .end_turn();
    scenario.probe("fighter").end_turn();
    scenario.probe("monster").end_turn();
    scenario
        .probe("paladin")
        .assert_effect(SACRED_WEAPON)
        .assert_action_available("action.bless");
}

#[test]
fn the_action_is_free_again_next_turn_when_no_attack_came() {
    let mut scenario = fight(3, "monster.knight");
    imbue(&mut scenario);
    for handle in ["paladin", "fighter", "monster"] {
        scenario.probe(handle).end_turn();
    }
    scenario
        .probe("paladin")
        .assert_no_resource("resource.attack_action.owed")
        .assert_action_available("action.bless");
}

#[test]
fn sacred_weapon_wants_a_melee_weapon_in_hand() {
    let mut scenario = fight(3, "monster.knight");
    scenario
        .probe("paladin")
        .unequip(&MAIN)
        .assert_action_unavailable(IMBUE)
        .equip("item.longbow")
        .assert_action_unavailable(IMBUE)
        .equip("item.mace")
        .assert_action_available(IMBUE);
}

#[test]
fn only_the_imbued_weapon_is_sacred_and_only_while_it_is_carried() {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 3);
    scenario
        .spawn_monster("monster", "monster.knight")
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    scenario.probe("paladin").give_item("item.mace");
    imbue(&mut scenario);

    // Put away for a mace, which isn't sacred; drawn again, it still is
    scenario
        .probe("paladin")
        .equip_from_inventory(in_pack("item.mace"))
        .assert_equipped(&MAIN, Some("item.mace"))
        .assert_effect(SACRED_WEAPON);
    assert_eq!(sacred_bonus(&mut scenario, "monster", MAIN), None);
    scenario
        .probe("paladin")
        .equip_from_inventory(in_pack("item.longsword"));
    assert_eq!(sacred_bonus(&mut scenario, "monster", MAIN), Some(2));

    scenario
        .probe("paladin")
        .drop_item(ItemLocation::Equipped(MAIN), "sword")
        .assert_no_effect(SACRED_WEAPON);
}

#[test]
fn a_spare_of_the_kind_does_not_keep_a_dropped_weapon_sacred() {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 3);
    scenario.probe("paladin").give_item("item.longsword");
    imbue(&mut scenario);
    // The spare may go: the sacred one is in his hand
    scenario
        .probe("paladin")
        .drop_item(ItemLocation::Inventory(in_pack("item.longsword")), "spare")
        .assert_effect(SACRED_WEAPON)
        .give_item("item.longsword")
        .drop_item(ItemLocation::Equipped(MAIN), "sword")
        .assert_no_effect(SACRED_WEAPON)
        .equip_from_inventory(in_pack("item.longsword"))
        .assert_no_effect(SACRED_WEAPON);
}

/// Putting the weapon away ends Magic Weapon on it, and that end is an event of its own while the
/// weapon is neither in the hand nor yet in the pack
#[test]
fn a_sacred_weapon_put_away_stays_sacred_when_a_spell_on_it_ends() {
    let magic = "effect.spell.magic_weapon.melee";
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 3);
    let paladin = scenario.entity("paladin");
    systems::spells::add_spell(
        &mut scenario.engine_state,
        paladin,
        &SpellId::new("nat20_core", "spell.magic_weapon"),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species("nat20_core::species.human".parse().unwrap()),
            level: 2,
        },
    )
    .unwrap();
    imbue(&mut scenario);
    scenario
        .probe("paladin")
        .act("action.magic_weapon")
        .variant("variant.magic_weapon.melee")
        .target_entity("paladin")
        .perform();
    scenario
        .probe("paladin")
        .assert_effect(magic)
        .assert_effect(SACRED_WEAPON)
        .unequip_to_inventory(&MAIN)
        .assert_no_effect(magic)
        .assert_effect(SACRED_WEAPON);
}

#[test]
fn a_sacred_weapon_sheds_light() {
    let mut scenario = Scenario::new();
    spawn_paladin(&mut scenario, 3);
    let source = ModifierSource::Effect(SACRED_WEAPON.into());
    let lit = |scenario: &Scenario| {
        scenario
            .engine_state
            .world
            .get::<&LightSources>(scenario.entity("paladin"))
            .is_ok_and(|lights| lights.contains(&source))
    };
    assert!(!lit(&scenario));
    imbue(&mut scenario);
    assert!(lit(&scenario));
}

#[test]
fn a_level_4_paladin_raises_charisma() {
    let mut scenario = fight(4, "monster.knight");
    imbue(&mut scenario);
    // Charisma 15, then 17
    assert_eq!(sacred_bonus(&mut scenario, "monster", MAIN), Some(3));
    scenario
        .probe("paladin")
        .assert_resource(LAY_ON_HANDS, Operator::Equal(20))
        .assert_action_available("action.divine_favor");
}
