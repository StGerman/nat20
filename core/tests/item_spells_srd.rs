//! The Uncommon items of the SRD 5.2.1 that cast an enchantment, a divination or an
//! illusion (Magic Items; nat20-table ITM-14): Eyes of Charming, Hat of Disguise,
//! Helm of Comprehending Languages, Helm of Telepathy, Medallion of Thoughts and
//! Potion of Animal Friendship. Each casts through `systems::item_spells`; what is tested here is what
//! the item adds: its levels, charges and DC, and when its spell ends.

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionContext,
        d20::{D20CheckKind, D20CheckOutcome},
        id::{ActionId, ItemId, SpellId},
        items::equipment::slots::EquipmentSlot,
        resource::ResourceAmountMap,
        saving_throw::SavingThrowKind,
    },
    registry::registry::SpellsRegistry,
    systems,
    test_utils::scenario::Scenario,
};

const EYES: &str = "item.eyes_of_charming";
const HAT: &str = "item.hat_of_disguise";
const HELM: &str = "item.helm_of_comprehending_languages";
const MEDALLION: &str = "item.medallion_of_thoughts";
const TELEPATHY: &str = "item.helm_of_telepathy";
const POTION: &str = "item.potion_of_animal_friendship";
const WISDOM: D20CheckKind = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));

/// A Fighter, who casts nothing of its own, and the creatures given 3 m from it
fn table(creatures: &[(&str, &str)]) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    for (index, (name, monster)) in creatures.iter().enumerate() {
        scenario
            .spawn_monster(*name, *monster)
            .position([3.0, 0.0, index as f32 * 1.5], true)
            .spawn();
    }
    scenario
}

fn attune(scenario: &mut Scenario, item: &str) {
    let fighter = scenario.entity("fighter");
    systems::attunement::attune(&mut scenario.engine_state, fighter, &ItemId::from(item)).unwrap();
}

fn action(spell: &str) -> ActionId {
    SpellsRegistry::get(&SpellId::from(spell))
        .unwrap()
        .action()
        .id()
        .clone()
}

/// The levels the Fighter can cast `spell` at from `item`
fn levels(scenario: &Scenario, spell: &str, item: &str) -> Vec<u8> {
    let mut levels: Vec<u8> =
        systems::actions::all_actions(&scenario.engine_state, scenario.entity("fighter"))
            .get(&action(spell))
            .into_iter()
            .flatten()
            .filter(|(context, _)| is_from(context, item))
            .map(|(context, _)| context.spell.as_ref().unwrap().level)
            .collect();
    levels.sort();
    levels
}

fn is_from(context: &ActionContext, item: &str) -> bool {
    context.spell.as_ref().is_some_and(|spell| {
        systems::item_spells::item_of(&spell.source) == Some(&ItemId::from(item))
    })
}

/// Casts `spell` from `item` at `level`, on the creatures given
fn cast(scenario: &mut Scenario, spell: &str, item: &str, level: u8, targets: &[&str]) {
    let item = item.to_string();
    let cast = scenario.act("fighter", action(spell)).context_filter(
        move |context: &ActionContext, _: &ResourceAmountMap| {
            is_from(context, &item) && context.spell.as_ref().unwrap().level == level
        },
    );
    if targets.is_empty() {
        cast.perform();
    } else {
        cast.target_entities(targets.to_vec()).perform();
    }
}

fn left(scenario: &Scenario, item: &str) -> Option<u32> {
    systems::charges::left(&scenario.engine_state, &ItemId::from(item))
}

#[test]
fn the_eyes_charm_one_humanoid_more_for_each_further_charge_at_dc_13() {
    const CHARM: &str = "spell.charm_person";
    let mut scenario = table(&[("one", "monster.bandit"), ("two", "monster.bandit")]);
    scenario.probe("fighter").give_item(EYES);
    assert!(levels(&scenario, CHARM, EYES).is_empty(), "not attuned");
    attune(&mut scenario, EYES);
    assert_eq!(levels(&scenario, CHARM, EYES), [1, 2, 3]);

    for name in ["one", "two"] {
        scenario
            .probe(name)
            .d20_force_outcome(WISDOM, D20CheckOutcome::Failure);
    }
    cast(&mut scenario, CHARM, EYES, 2, &["one", "two"]);
    for name in ["one", "two"] {
        scenario
            .probe(name)
            .assert_effect("effect.condition.charmed");
        scenario
            .event_filter()
            .actor(name)
            .d20_dc(WISDOM, 13)
            .assert_event_count(1);
    }
    assert_eq!(left(&scenario, EYES), Some(1));
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    assert_eq!(left(&scenario, EYES), Some(3));
}

#[test]
fn the_hats_disguise_ends_when_it_is_taken_off() {
    const DISGUISE: &str = "spell.disguise_self";
    const DISGUISED: &str = "effect.spell.disguise_self";
    let mut scenario = table(&[]);
    scenario.probe("fighter").equip(HAT);
    attune(&mut scenario, HAT);
    cast(&mut scenario, DISGUISE, HAT, 1, &[]);
    scenario
        .probe("fighter")
        .assert_effect(DISGUISED)
        .end_turn();
    // At will: it casts again
    assert_eq!(left(&scenario, HAT), None);
    assert_eq!(levels(&scenario, DISGUISE, HAT), [1]);

    let fighter = scenario.entity("fighter");
    systems::inventory::unequip(
        &mut scenario.engine_state,
        fighter,
        &EquipmentSlot::Headwear,
    )
    .unwrap();
    scenario.probe("fighter").assert_no_effect(DISGUISED);
    assert!(levels(&scenario, DISGUISE, HAT).is_empty());
}

#[test]
fn another_hat_in_its_place_ends_the_disguise_too() {
    const DISGUISED: &str = "effect.spell.disguise_self";
    let mut scenario = table(&[]);
    scenario.probe("fighter").equip(HAT);
    attune(&mut scenario, HAT);
    cast(&mut scenario, "spell.disguise_self", HAT, 1, &[]);
    scenario
        .probe("fighter")
        .assert_effect(DISGUISED)
        .equip(HELM);
    scenario.probe("fighter").assert_no_effect(DISGUISED);
}

#[test]
fn the_helms_understanding_outlasts_the_helm() {
    const UNDERSTANDS: &str = "effect.spell.comprehend_languages";
    let mut scenario = table(&[]);
    scenario.probe("fighter").equip(HELM);
    cast(&mut scenario, "spell.comprehend_languages", HELM, 1, &[]);
    let fighter = scenario.entity("fighter");
    systems::inventory::unequip(
        &mut scenario.engine_state,
        fighter,
        &EquipmentSlot::Headwear,
    )
    .unwrap();
    // The SRD ends the hat's spell with the hat, and says no such thing of the helm
    scenario.probe("fighter").assert_effect(UNDERSTANDS);
}

#[test]
fn the_medallions_deeper_probe_is_saved_against_at_dc_13() {
    let mut scenario = table(&[("bandit", "monster.bandit")]);
    scenario.probe("fighter").equip(MEDALLION);
    attune(&mut scenario, MEDALLION);
    cast(&mut scenario, "spell.detect_thoughts", MEDALLION, 2, &[]);
    assert_eq!(left(&scenario, MEDALLION), Some(4));
    scenario
        .probe("fighter")
        .assert_concentration("effect.spell.detect_thoughts")
        .end_turn();
    scenario
        .probe("fighter")
        .act("action.detect_thoughts_probe")
        .target_entity("bandit")
        .perform();
    scenario
        .event_filter()
        .actor("bandit")
        .d20_dc(WISDOM, 13)
        .assert_event_count(1);
}

#[test]
fn the_helm_of_telepathy_casts_each_of_its_spells_once_until_dawn() {
    const THOUGHTS: &str = "spell.detect_thoughts";
    const SUGGESTION: &str = "spell.suggestion";
    let mut scenario = table(&[("bandit", "monster.bandit")]);
    scenario.probe("fighter").equip(TELEPATHY);
    assert!(
        levels(&scenario, SUGGESTION, TELEPATHY).is_empty(),
        "not attuned"
    );
    attune(&mut scenario, TELEPATHY);
    let usable = |scenario: &Scenario, spell: &str| {
        systems::actions::available_actions(&scenario.engine_state, scenario.entity("fighter"))
            .get(&action(spell))
            .is_some_and(|ways| ways.iter().any(|(context, _)| is_from(context, TELEPATHY)))
    };

    cast(&mut scenario, SUGGESTION, TELEPATHY, 2, &["bandit"]);
    scenario
        .event_filter()
        .actor("bandit")
        .d20_dc(WISDOM, 13)
        .assert_event_count(1);
    scenario.probe("fighter").end_turn();
    assert!(!usable(&scenario, SUGGESTION), "cast today");
    assert!(usable(&scenario, THOUGHTS), "the other spell is its own");

    // A saved game remembers what was cast
    let saved = serde_json::to_string(&scenario.engine_state.item_charges).unwrap();
    scenario.engine_state.item_charges = serde_json::from_str(&saved).unwrap();
    cast(&mut scenario, THOUGHTS, TELEPATHY, 2, &[]);
    scenario.probe("fighter").end_turn();
    assert!(!usable(&scenario, SUGGESTION) && !usable(&scenario, THOUGHTS));

    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    assert!(usable(&scenario, SUGGESTION) && usable(&scenario, THOUGHTS));
    assert!(scenario.engine_state.item_charges.spent_items().is_empty());
}

#[test]
fn the_potion_befriends_up_to_three_beasts_and_is_gone() {
    const FRIENDSHIP: &str = "spell.animal_friendship";
    let wolves = ["one", "two", "three"];
    let mut scenario = table(&wolves.map(|name| (name, "monster.wolf")));
    scenario.probe("fighter").give_item(POTION);
    assert_eq!(levels(&scenario, FRIENDSHIP, POTION), [3]);
    for name in wolves {
        scenario
            .probe(name)
            .d20_force_outcome(WISDOM, D20CheckOutcome::Failure);
    }
    cast(&mut scenario, FRIENDSHIP, POTION, 3, &wolves);
    for name in wolves {
        scenario
            .probe(name)
            .assert_effect("effect.condition.charmed");
    }
    scenario
        .event_filter()
        .d20_dc(WISDOM, 13)
        .assert_event_count(3);
    assert!(levels(&scenario, FRIENDSHIP, POTION).is_empty());
    let fighter = scenario.entity("fighter");
    assert_eq!(
        systems::inventory::item_count(
            &scenario.engine_state.world,
            fighter,
            &ItemId::from(POTION)
        ),
        0
    );
}
