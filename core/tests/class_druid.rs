//! The Druid, levels 1 to 4, with the Circle of the Land (SRD 5.2.1):
//! Spellcasting, Druidic, Primal Order, Wild Shape's known forms and hours,
//! Circle of the Land Spells and Land's Aid. What a Beast's form gives and
//! leaves is tested on the kit, in `wild_shape.rs`.

extern crate nat20_core;

use std::collections::BTreeSet;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome},
        id::{ActionId, ClassId, FeatId, ItemId, MonsterId, SpellId},
        items::equipment::{
            armor::{ArmorTrainingMap, ArmorType},
            weapon::WeaponCategory,
        },
        level::ChallengeRating,
        level_up::{ChoiceItem, LevelUpPrompt},
        modifier::{ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        skill::Skill,
        species::CreatureType,
    },
    registry::registry::{ClassesRegistry, FeatsRegistry, MonstersRegistry, SpellsRegistry},
    systems::{self, time::RestKind},
    test_utils::scenario::{Operator, Scenario},
};

const WILD_SHAPE: &str = "action.druid.wild_shape";
const USES: &str = "resource.druid.wild_shape";
const SLOT: &str = "resource.spell_slot";
const LANDS_AID: &str = "action.druid.circle_of_the_land.lands_aid";
const CHANGE: &str = "resource.druid.circle_of_the_land.change_land";
const TAKE_ARID: &str = "action.druid.circle_of_the_land.take_arid";
const TAKE_TEMPERATE: &str = "action.druid.circle_of_the_land.take_temperate";
/// The fixture Druid's Wisdom is 17 (15 plus the default +2)
const WISDOM_MODIFIER: i32 = 3;

/// A Druid of `level` in a grove, a Fighter beside her
fn grove(level: u8) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("druid", "hero.druid")
        .level(level)
        .faction("faction.players")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(2)
        .faction("faction.players")
        .position([2.0, 0.0, 0.0], true)
        .spawn();
    scenario
}

/// The Beasts a choice of `level` offers, by the end of their feat's id
fn forms_offered(level: u8) -> BTreeSet<String> {
    let druid = ClassesRegistry::get(&ClassId::from("class.druid")).expect("the Druid");
    druid.base.prompts_by_level[&level]
        .iter()
        .filter_map(|prompt| match prompt {
            LevelUpPrompt::Choice(spec) if spec.id.starts_with("choice.druid.known_forms") => {
                Some(spec.options.clone())
            }
            _ => None,
        })
        .flatten()
        .filter_map(|item| match item {
            ChoiceItem::Feat(feat) => Some(feat.id().replace("feat.wild_shape.", "")),
            _ => None,
        })
        .collect()
}

/// The Beasts in core of one of `ratings`, swarms left out
fn beasts_up_to(ratings: &[ChallengeRating]) -> BTreeSet<String> {
    MonstersRegistry::keys()
        .filter(|id| !id.id().starts_with("monster.swarm_of_"))
        .filter(|id| {
            let block = MonstersRegistry::get(id).unwrap();
            block.creature_type == CreatureType::Beast
                && block.fly_speed.is_none()
                && ratings.contains(&block.challenge_rating)
        })
        .map(|id: &MonsterId| id.id().replace("monster.", ""))
        .collect()
}

#[test]
fn a_level_1_druid_has_the_srd_numbers() {
    let mut scenario = grove(1);
    // 8 + 2 (Constitution 15)
    assert_eq!(scenario.probe("druid").max_hp(), 10);
    // Leather Armor 11 + Dexterity 1 + Shield 2
    assert_eq!(scenario.probe("druid").armor_class(), 14);
    scenario
        .probe("druid")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2))
        .assert_no_action(WILD_SHAPE)
        .assert_action_available("action.cure_wounds")
        .assert_action_available("action.guidance");
    let world = &scenario.engine_state.world;
    assert!(systems::tools::is_proficient(
        world,
        scenario.entity("druid"),
        &ItemId::from("item.herbalism_kit")
    ));
}

#[test]
fn druidic_keeps_speak_with_animals_prepared() {
    let mut scenario = grove(1);
    // Not one of the four she prepared
    scenario
        .probe("druid")
        .assert_effect("effect.druid.druidic")
        .assert_action_available("action.speak_with_animals");
}

#[test]
fn a_warden_is_trained_with_martial_weapons_and_medium_armor() {
    let scenario = grove(1);
    let world = &scenario.engine_state.world;
    let druid = scenario.entity("druid");
    let armor = systems::helpers::get_component::<ArmorTrainingMap>(world, druid);
    assert!(armor.is_proficient(&ArmorType::Medium));
    assert!(!armor.is_proficient(&ArmorType::Heavy));
    let feat = FeatsRegistry::get(&FeatId::from("feat.primal_order.warden")).unwrap();
    assert!(
        feat.weapon_proficiencies()
            .iter()
            .any(|category| *category == WeaponCategory::Martial)
    );
}

#[test]
fn a_magician_adds_wisdom_to_arcana_and_nature_checks() {
    let mut scenario = grove(1);
    scenario
        .probe("druid")
        .apply_effect("effect.druid.magician");
    let check = |skill| D20CheckDC::Skill {
        skill,
        dc: ModifierMap::from(ModifierSource::Custom("Test check".to_string()), 1).evaluate(),
    };
    scenario
        .probe("druid")
        .d20_check(&check(Skill::Arcana))
        .d20_check(&check(Skill::Nature))
        .d20_check(&check(Skill::Religion));
    for (skill, count) in [(Skill::Arcana, 1), (Skill::Nature, 1), (Skill::Religion, 0)] {
        scenario
            .event_filter()
            .actor("druid")
            .d20_modifier(
                D20CheckKind::Skill(skill),
                ModifierSource::Effect("effect.druid.magician".into()),
                WISDOM_MODIFIER,
            )
            .assert_event_count(count);
    }
}

#[test]
fn a_magician_is_offered_every_druid_cantrip() {
    let feat = FeatsRegistry::get(&FeatId::from("feat.primal_order.magician")).unwrap();
    let offered: BTreeSet<SpellId> = feat
        .prompts()
        .iter()
        .flat_map(|prompt| match prompt {
            LevelUpPrompt::Choice(spec) => spec.options.clone(),
            _ => Vec::new(),
        })
        .filter_map(|item| match item {
            ChoiceItem::Spell(spell, _) => Some(spell),
            _ => None,
        })
        .collect();
    let cantrips: BTreeSet<SpellId> = ClassesRegistry::get(&ClassId::from("class.druid"))
        .unwrap()
        .spellcasting_rules(&None)
        .unwrap()
        .spell_list
        .iter()
        .filter(|spell| SpellsRegistry::get(spell).is_some_and(|spell| spell.is_cantrip()))
        .cloned()
        .collect();
    assert_eq!(offered, cantrips);
}

#[test]
fn known_forms_offers_every_eligible_beast() {
    let hint = "run python3 -I core/tests/data/gen_wild_shape_forms.py";
    let mut ratings = vec![
        ChallengeRating::Full(0),
        ChallengeRating::Eighth,
        ChallengeRating::Quarter,
    ];
    assert_eq!(forms_offered(2), beasts_up_to(&ratings), "{hint}");
    ratings.push(ChallengeRating::Half);
    assert_eq!(forms_offered(4), beasts_up_to(&ratings), "{hint}");
}

#[test]
fn wild_shape_takes_only_a_form_she_knows() {
    let mut scenario = grove(2);
    scenario
        .probe("druid")
        .act(WILD_SHAPE)
        .variant("variant.wild_shape.cat")
        .assert_perform_fails();
    scenario
        .probe("druid")
        .act(WILD_SHAPE)
        .variant("variant.wild_shape.wolf")
        .perform();
    scenario
        .probe("druid")
        .assert_effect("effect.druid.wild_shape_wolf")
        .assert_resource(USES, Operator::Equal(1));
}

#[test]
fn a_form_gives_the_druids_level_in_temporary_hit_points() {
    let mut scenario = grove(3);
    scenario
        .probe("druid")
        .act(WILD_SHAPE)
        .variant("variant.wild_shape.wolf")
        .perform();
    scenario.probe("druid").component(
        |hp: &nat20_core::components::health::hit_points::HitPoints| {
            assert_eq!(hp.temp().map(|temp| temp.amount()), Some(3));
        },
    );
}

/// The form ends for no loss of its Temporary Hit Points: she is a wolf until
/// she leaves it, its hours are out, or she is Incapacitated or dead
#[test]
fn a_form_outlasts_its_temporary_hit_points() {
    let mut scenario = grove(3);
    scenario
        .probe("druid")
        .act(WILD_SHAPE)
        .variant("variant.wild_shape.wolf")
        .perform();
    wound(&mut scenario, "druid", 5);
    scenario.probe("druid").component(
        |hp: &nat20_core::components::health::hit_points::HitPoints| {
            assert_eq!(hp.temp().map(|temp| temp.amount()), None);
            assert_eq!(hp.current(), hp.max() - 2);
        },
    );
    scenario
        .probe("druid")
        .assert_effect("effect.druid.wild_shape_wolf");
}

#[test]
fn a_form_lasts_half_the_druids_level_in_hours() {
    const HOUR: u32 = 600;
    for (level, beast, hours) in [(2, "wolf", 1), (3, "wolf", 1), (4, "black_bear", 2)] {
        let mut scenario = grove(level);
        scenario
            .probe("druid")
            .act(WILD_SHAPE)
            .variant(format!("variant.wild_shape.{beast}").as_str())
            .perform();
        let turns = scenario
            .probe("druid")
            .effect_remaining_turns(format!("effect.druid.wild_shape_{beast}").as_str())
            .expect("a form with an end");
        assert!(
            turns <= hours * HOUR && turns + 1 >= hours * HOUR,
            "level {level}: {turns} turns"
        );
    }
}

#[test]
fn the_land_keeps_its_spells_prepared() {
    let mut scenario = grove(3);
    scenario
        .probe("druid")
        .assert_action_available("action.misty_step")
        .assert_action_available("action.sleep")
        .assert_action_available("action.shocking_grasp")
        .assert_no_action("action.fire_bolt");
}

#[test]
fn a_new_land_takes_the_place_of_the_old_once_a_long_rest() {
    let mut scenario = grove(3);
    scenario
        .probe("druid")
        .assert_action_unavailable(TAKE_TEMPERATE)
        .act(TAKE_ARID)
        .perform();
    scenario
        .probe("druid")
        .assert_action_available("action.burning_hands")
        .assert_action_available("action.fire_bolt")
        .assert_no_action("action.misty_step")
        .assert_action_unavailable(TAKE_TEMPERATE)
        .rest(RestKind::Short)
        .assert_resource(CHANGE, Operator::Equal(0))
        .rest(RestKind::Long)
        .assert_action_available(TAKE_TEMPERATE);
}

/// A point in the open within 10 feet of the goblin, and of the Fighter beside it
const BESIDE: [f32; 3] = [6.75, 1.0, 2.0];

/// A goblin 20 feet from the Druid, the Fighter beside it
fn thorns(save: D20CheckOutcome) -> Scenario {
    let mut scenario = grove(3);
    scenario
        .spawn_monster("goblin", "monster.goblin_boss")
        .position([6.0, 0.0, 0.0], true)
        .spawn();
    scenario.probe("fighter").teleport([7.5, 0.0, 0.0]);
    scenario.probe("goblin").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution)),
        save,
    );
    scenario
}

fn wound(scenario: &mut Scenario, handle: &str, amount: u32) {
    scenario.probe(handle).damage(
        amount,
        nat20_core::components::damage::DamageType::Bludgeoning,
    );
}

fn lands_aid(scenario: &mut Scenario, at: [f32; 3]) {
    scenario
        .act("druid", ActionId::from(LANDS_AID))
        .target_point(at)
        .perform();
    scenario.update(5.0);
}

#[test]
fn lands_aid_hurts_a_foe_and_heals_a_friend_in_the_same_sphere() {
    let mut scenario = thorns(D20CheckOutcome::Failure);
    wound(&mut scenario, "fighter", 15);
    let foe = scenario.probe("goblin").hp();
    let friend = scenario.probe("fighter").hp();

    lands_aid(&mut scenario, BESIDE);

    let lost = foe - scenario.probe("goblin").hp();
    let gained = scenario.probe("fighter").hp() - friend;
    assert!((2..=12).contains(&lost), "{lost} lost");
    assert!((2..=12).contains(&gained), "{gained} regained");
    scenario
        .probe("druid")
        .assert_resource(USES, Operator::Equal(1));
}

#[test]
fn a_saved_foe_takes_half_and_no_friend_is_hurt() {
    let mut scenario = thorns(D20CheckOutcome::Success);
    let foe = scenario.probe("goblin").hp();
    let friend = scenario.probe("fighter").hp();
    lands_aid(&mut scenario, BESIDE);
    let lost = foe - scenario.probe("goblin").hp();
    assert!((1..=6).contains(&lost), "{lost} lost");
    scenario.probe("fighter").assert_hp(Operator::Equal(friend));
}

#[test]
fn lands_aid_heals_one_friend_the_one_in_most_need() {
    let mut scenario = thorns(D20CheckOutcome::Failure);
    scenario.probe("fighter").teleport([1.5, 0.0, 0.0]);
    wound(&mut scenario, "druid", 2);
    wound(&mut scenario, "fighter", 15);
    let (druid, fighter) = (scenario.probe("druid").hp(), scenario.probe("fighter").hp());

    // No foe in the sphere: the flowers alone
    lands_aid(&mut scenario, [0.5, 1.0, 0.0]);

    scenario.probe("druid").assert_hp(Operator::Equal(druid));
    assert!(scenario.probe("fighter").hp() > fighter);
}

#[test]
fn lands_aid_does_not_heal_a_friend_outside_the_sphere() {
    let mut scenario = thorns(D20CheckOutcome::Failure);
    scenario.probe("fighter").teleport([0.0, 0.0, 6.0]);
    wound(&mut scenario, "fighter", 15);
    let foe = scenario.probe("goblin").hp();
    let fighter = scenario.probe("fighter").hp();
    lands_aid(&mut scenario, BESIDE);
    scenario
        .probe("fighter")
        .assert_hp(Operator::Equal(fighter));
    assert!(scenario.probe("goblin").hp() < foe, "the thorns grew");
}

#[test]
fn a_level_4_druid_raises_wisdom_and_knows_six_forms() {
    let mut scenario = grove(4);
    scenario
        .probe("druid")
        .assert_resource(USES, Operator::Equal(2))
        .assert_resource_tiered(SLOT, 1, Operator::Equal(4))
        .assert_resource_tiered(SLOT, 2, Operator::Equal(3))
        .assert_action_available("action.mending");
    let feats = systems::feats::feats(&scenario.engine_state.world, scenario.entity("druid"));
    let forms = feats
        .iter()
        .filter(|feat| feat.id().starts_with("feat.wild_shape."))
        .count();
    assert_eq!(forms, 6);
}
