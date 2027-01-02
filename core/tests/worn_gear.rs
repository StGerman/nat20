//! Worn gear (SRD 5.2.1: the Gray Ooze and the Rust Monster, and the Mending cantrip): what
//! corrosion takes from a weapon or a suit of armor, when it is destroyed, that the wear goes
//! where the thing goes, and that Mending makes it whole.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionContext,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::AttackSource,
        id::{ItemId, SpellId},
        items::{
            equipment::{slots::EquipmentSlot, weapon::WeaponKind},
            inventory::{Inventory, InventoryItemIdentifier, ItemIdFilter, ItemInstance},
        },
        modifier::Modifiable,
        saving_throw::SavingThrowKind,
        spells::spellbook::{GrantedSpellSource, SpellSource},
        time::TimeMode,
    },
    engine::event::EventKind,
    registry::registry::ItemsRegistry,
    systems::{
        self,
        inventory::ItemLocation,
        wear::{Step, next_step, steps, unworn},
    },
    test_utils::{players::HOST, scenario::Scenario},
};
use rstest::rstest;
use serde_json::Value;

const MAIN: EquipmentSlot = EquipmentSlot::MeleeMainHand;
const BOW: EquipmentSlot = EquipmentSlot::RangedMainHand;
const ARMOR: EquipmentSlot = EquipmentSlot::Armor;
const MELEE: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const DEX_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity));
const ANTENNAE: &str = "action.monster.rust_monster_antennae";

fn item(name: &str) -> ItemId {
    ItemId::new("nat20_core", format!("item.{name}"))
}

/// A level 5 Fighter in Chain Mail with a Greatsword, and `monster` beside it
fn fighter_and(monster: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("monster", monster)
        .position([1.0, 0.0, 0.0], false)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

/// `monster`'s Reactions are the test's to choose, not its AI's
fn by_hand(scenario: &mut Scenario, monster: &str) {
    let monster = scenario.entity(monster);
    let world = &mut scenario.engine_state.world;
    systems::control::set_owner(world, monster, Some(HOST)).unwrap();
}

fn empty_pack(scenario: &mut Scenario) {
    let fighter = scenario.entity("fighter");
    let world = &mut scenario.engine_state.world;
    *world.get::<&mut Inventory>(fighter).unwrap() = Inventory::new();
}

fn hit_with(scenario: &mut Scenario, actor: &str, target: &str, outcome: D20CheckOutcome) {
    scenario
        .probe(actor)
        .d20_force_outcome(MELEE, outcome)
        .act("action.melee_attack")
        .context_filter(|context, _| context == &ActionContext::melee_weapon(MAIN))
        .target_entity(target)
        .perform();
}

fn hit(scenario: &mut Scenario, actor: &str, target: &str) {
    hit_with(scenario, actor, target, D20CheckOutcome::Success);
}

fn wear(scenario: &mut Scenario, who: &str, location: impl Into<ItemLocation>) {
    let entity = scenario.entity(who);
    systems::wear::add_step(&mut scenario.engine_state, entity, &location.into());
}

fn in_slot(scenario: &mut Scenario, who: &str, slot: EquipmentSlot) -> Option<String> {
    let item = scenario.probe(who).equipped_item(&slot)?;
    Some(item.id().trim_start_matches("item.").to_string())
}

fn attack_bonus(scenario: &mut Scenario) -> i32 {
    scenario
        .probe("fighter")
        .preview_attack_roll("monster", "action.melee_attack", MAIN)
        .modifiers()
        .min()
}

/// Every step taken, as the thing before and after it
fn worn(scenario: &Scenario) -> Vec<(ItemId, Option<ItemId>)> {
    let events = scenario.engine_state.event_log.events.iter();
    events
        .filter_map(|event| match &event.kind {
            EventKind::ItemWorn { item, becomes, .. } => Some((item.clone(), becomes.clone())),
            _ => None,
        })
        .collect()
}

// -- The worn things themselves --

/// A worn thing is its base in everything but its name, its steps and what they take
#[test]
fn the_worn_families_agree_with_their_bases() {
    let registries =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../assets/registries/items");
    let read = |path: std::path::PathBuf| -> Value {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    };
    let seed = read(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/srd-5.2.1-equipment.json"),
    );
    let mut expected = seed["weapons"].as_array().unwrap().len() * 4;
    for armor in seed["armor"].as_array().unwrap() {
        if let Some(armor_class) = armor["armor_class"].as_u64() {
            expected += armor_class as usize - 11;
        }
    }
    let mut count = 0;
    for entry in std::fs::read_dir(registries.join("worn")).unwrap() {
        let mut worn = read(entry.unwrap().path());
        let base = worn["item"]["base"].as_str().unwrap().to_string();
        let name = base.rsplit('.').next().unwrap();
        let steps = worn["item"]["worn"].as_i64().unwrap();
        let mut whole = read(registries.join(format!("{name}.json")));
        assert_eq!(
            worn["item"]["id"],
            Value::from(format!("{base}_worn_{steps}"))
        );
        if let Some(armor_class) = whole["armor_class"].as_i64() {
            assert!(armor_class - steps > 10, "{base} offers 10 at {steps}");
            whole["armor_class"] = Value::from(armor_class - steps);
        }
        for file in [&mut worn, &mut whole] {
            file.as_object_mut().unwrap().remove("_comment");
            for key in ["id", "name", "description", "base", "worn"] {
                file["item"].as_object_mut().unwrap().remove(key);
            }
        }
        assert_eq!(
            worn, whole,
            "{base} at {steps}: run gen_worn_families.py again"
        );
        count += 1;
    }
    assert_eq!(count, expected);
}

#[rstest]
#[case("longsword", Some(Step::Worn(item("longsword_worn_1"))))]
#[case("longsword_worn_3", Some(Step::Worn(item("longsword_worn_4"))))]
#[case("longsword_worn_4", Some(Step::Destroyed))]
#[case("chain_mail", Some(Step::Worn(item("chain_mail_worn_1"))))]
#[case("chain_mail_worn_5", Some(Step::Destroyed))]
#[case("leather_armor", Some(Step::Destroyed))]
// Magic things, a Shield, a natural weapon and what is no weapon stay as they are
#[case("longsword_plus_1", None)]
#[case("adamantine_chain_mail", None)]
#[case("shield", None)]
#[case("rust_monster_bite", None)]
#[case("lamp", None)]
fn corrosion_takes_a_step_from_plain_weapons_and_armor(
    #[case] name: &str,
    #[case] expected: Option<Step>,
) {
    assert_eq!(next_step(&item(name)), expected);
}

#[test]
fn a_worn_thing_is_still_the_thing_it_was() {
    assert_eq!(unworn(&item("longsword_worn_2")), item("longsword"));
    assert_eq!(steps(&item("longsword_worn_2")), 2);
    // A +1 Longsword is made from a Longsword, and is not a worn one
    assert_eq!(unworn(&item("longsword_plus_1")), item("longsword_plus_1"));
    let Some(ItemInstance::Weapon(weapon)) = ItemsRegistry::get(&item("longsword_worn_2")) else {
        panic!("a worn Longsword is a weapon");
    };
    assert!(weapon.is_a(&item("longsword")));
    assert_eq!(weapon.item().worn, 2);
}

// -- The Gray Ooze --

#[test]
fn a_weapon_that_damages_the_ooze_takes_a_step() {
    // "Any nonmagical weapon takes a cumulative -1 penalty to attack rolls immediately after
    // dealing damage to the ooze and coming into contact with it."
    let mut scenario = fighter_and("monster.gray_ooze");
    scenario
        .spawn_hero("other", "hero.fighter")
        .level(5)
        .position([5.0, 0.0, 0.0], true)
        .spawn();
    let whole = attack_bonus(&mut scenario);
    hit(&mut scenario, "fighter", "monster");
    assert_eq!(
        in_slot(&mut scenario, "fighter", MAIN).unwrap(),
        "greatsword_worn_1"
    );
    assert_eq!(attack_bonus(&mut scenario), whole - 1);
    assert_eq!(
        worn(&scenario),
        vec![(item("greatsword"), Some(item("greatsword_worn_1")))]
    );
    // Another hero's sword of the same kind stays whole
    assert_eq!(in_slot(&mut scenario, "other", MAIN).unwrap(), "greatsword");
}

#[test]
fn a_miss_and_a_magic_weapon_and_another_monster_cost_nothing() {
    let mut scenario = fighter_and("monster.gray_ooze");
    hit_with(
        &mut scenario,
        "fighter",
        "monster",
        D20CheckOutcome::Failure,
    );
    assert!(worn(&scenario).is_empty());

    let mut scenario = fighter_and("monster.gray_ooze");
    scenario.probe("fighter").equip("item.greatsword_plus_1");
    hit(&mut scenario, "fighter", "monster");
    assert!(worn(&scenario).is_empty());

    let mut scenario = fighter_and("monster.ogre");
    hit(&mut scenario, "fighter", "monster");
    assert!(worn(&scenario).is_empty());
}

#[test]
fn a_bow_never_touches_the_ooze() {
    let mut scenario = fighter_and("monster.gray_ooze");
    scenario
        .probe("fighter")
        .equip("item.shortbow")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Ranged)),
            D20CheckOutcome::Success,
        )
        .act("action.ranged_attack")
        .context_filter(|context, _| context.equipped_slot() == Some(&BOW))
        .target_entity("monster")
        .perform();
    assert!(worn(&scenario).is_empty());
}

#[test]
fn the_fifth_step_destroys_the_weapon() {
    // "The weapon is destroyed if the penalty reaches -5."
    let mut scenario = fighter_and("monster.gray_ooze");
    for _ in 0..4 {
        wear(&mut scenario, "fighter", MAIN);
    }
    assert_eq!(
        in_slot(&mut scenario, "fighter", MAIN).unwrap(),
        "greatsword_worn_4"
    );
    hit(&mut scenario, "fighter", "monster");
    assert_eq!(in_slot(&mut scenario, "fighter", MAIN), None);
    assert_eq!(
        worn(&scenario).last().unwrap(),
        &(item("greatsword_worn_4"), None)
    );
    // It is gone, not put away
    let fighter = scenario.entity("fighter");
    let world = &scenario.engine_state.world;
    assert_eq!(systems::wear::most_worn(world, fighter).map(|_| ()), None);
}

#[test]
fn the_pseudopod_wears_armor_down_until_it_offers_10() {
    // "Nonmagical armor worn by the target takes a -1 penalty to the AC it offers. The armor is
    // destroyed if the penalty reduces its AC to 10."
    let stealth = "effect.item.armor_stealth_disadvantage";
    let mut scenario = fighter_and("monster.gray_ooze");
    let whole = scenario.probe("fighter").armor_class();
    hit(&mut scenario, "monster", "fighter");
    assert_eq!(scenario.probe("fighter").armor_class(), whole - 1);
    // Chain mail still clinks, once
    scenario
        .probe("fighter")
        .assert_effect_instances(stealth, 1);
    for _ in 0..4 {
        wear(&mut scenario, "fighter", ARMOR);
    }
    assert_eq!(
        in_slot(&mut scenario, "fighter", ARMOR).unwrap(),
        "chain_mail_worn_5"
    );
    wear(&mut scenario, "fighter", ARMOR);
    scenario
        .probe("fighter")
        .assert_equipped(&ARMOR, None)
        .assert_no_effect(stealth);
    // Nothing worn, nothing to corrode
    let steps = worn(&scenario).len();
    wear(&mut scenario, "fighter", ARMOR);
    assert_eq!(worn(&scenario).len(), steps);
}

// -- The Rust Monster --

fn antennae(scenario: &mut Scenario, variant: &str, save: D20CheckOutcome) {
    scenario.probe("fighter").d20_force_outcome(DEX_SAVE, save);
    scenario
        .probe("monster")
        .act(ANTENNAE)
        .variant(format!("variant.monster.rust_monster_antennae.{variant}").as_str())
        .target_entity("fighter")
        .perform();
}

#[rstest]
#[case("armor", "chain_mail", "chain_mail_worn_1")]
#[case("weapon", "greatsword", "greatsword_worn_1")]
#[case("pack", "mace", "mace_worn_1")]
fn a_failed_save_against_the_antennae_rusts_the_object_chosen(
    #[case] variant: &str,
    #[case] whole: &str,
    #[case] rusted: &str,
) {
    let armed = || {
        let mut scenario = fighter_and("monster.rust_monster");
        empty_pack(&mut scenario);
        // Wood and magic in the pack are no choice
        for thing in ["item.club", "item.mace_plus_1", "item.mace"] {
            scenario.probe("fighter").give_item(thing);
        }
        scenario
    };
    let mut scenario = armed();
    antennae(&mut scenario, variant, D20CheckOutcome::Success);
    assert!(worn(&scenario).is_empty(), "the save keeps it whole");

    let mut scenario = armed();
    antennae(&mut scenario, variant, D20CheckOutcome::Failure);
    assert_eq!(worn(&scenario), vec![(item(whole), Some(item(rusted)))]);
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(DEX_SAVE, 11)
        .assert_event();
}

#[test]
fn the_antennae_take_what_there_is_and_want_metal() {
    let mut scenario = fighter_and("monster.rust_monster");
    scenario.probe("fighter").unequip(&ARMOR);
    antennae(&mut scenario, "armor", D20CheckOutcome::Failure);
    assert_eq!(worn(&scenario)[0].0, item("greatsword"));

    // Nothing of metal on it: no target
    let mut scenario = fighter_and("monster.rust_monster");
    scenario
        .probe("fighter")
        .unequip(&ARMOR)
        .equip("item.quarterstaff");
    for bow in [BOW, EquipmentSlot::RangedOffHand] {
        scenario.probe("fighter").unequip(&bow);
    }
    empty_pack(&mut scenario);
    scenario
        .probe("monster")
        .act(ANTENNAE)
        .variant("variant.monster.rust_monster_antennae.armor")
        .target_entity("fighter")
        .assert_perform_fails();
}

#[test]
fn the_multiattack_is_one_bite_and_two_antennae() {
    // "The rust monster makes one Bite attack and uses Antennae twice."
    let mut scenario = fighter_and("monster.rust_monster");
    by_hand(&mut scenario, "monster");
    let parts = |scenario: &mut Scenario| {
        antennae(scenario, "armor", D20CheckOutcome::Success);
        let action = scenario.probe("monster").resource("resource.action");
        assert_eq!(action, 0, "the first part spends the action");
        hit(scenario, "monster", "fighter");
        antennae(scenario, "weapon", D20CheckOutcome::Success);
        // Nothing is left of it: no third Antennae, no second Bite
        for action in [ANTENNAE, "action.melee_attack"] {
            scenario.probe("monster").assert_action_unavailable(action);
        }
    };
    parts(&mut scenario);
    scenario.probe("monster").end_turn();
    parts(&mut scenario);
    scenario
        .event_filter()
        .actor("monster")
        .action_performed(ANTENNAE)
        .assert_event_count(4);
}

#[rstest]
#[case("weapon", "greatsword")]
#[case("armor", "chain_mail")]
fn the_reflexive_antennae_answer_a_hit(#[case] reach: &str, #[case] rusted: &str) {
    // "Trigger: An attack roll hits the rust monster. Response: The rust monster uses Antennae."
    let mut scenario = fighter_and("monster.rust_monster");
    by_hand(&mut scenario, "monster");
    hit(&mut scenario, "fighter", "monster");
    assert!(worn(&scenario).is_empty());
    scenario
        .probe("fighter")
        .d20_force_outcome(DEX_SAVE, D20CheckOutcome::Failure);
    scenario
        .probe("monster")
        .react()
        .option_id(format!("action.monster.rust_monster_reflexive_antennae_{reach}").as_str())
        .perform();
    assert_eq!(worn(&scenario).len(), 1);
    assert_eq!(worn(&scenario)[0].0, item(rusted));
}

#[test]
fn the_reflexive_antennae_take_the_weapon_that_hit() {
    let off = EquipmentSlot::MeleeOffHand;
    let mut scenario = fighter_and("monster.rust_monster");
    by_hand(&mut scenario, "monster");
    scenario.probe("fighter").equip("item.shortsword");
    let fighter = scenario.entity("fighter");
    systems::loadout::equip_in_slot(&mut scenario.engine_state, fighter, &off, &item("scimitar"))
        .unwrap();
    hit(&mut scenario, "fighter", "monster");
    scenario.probe("monster").react().option_none().perform();
    scenario
        .probe("fighter")
        .d20_force_outcome(DEX_SAVE, D20CheckOutcome::Failure)
        .act("action.melee_attack")
        .context_filter(move |context, _| context.equipped_slot() == Some(&off))
        .target_entity("monster")
        .perform();
    scenario
        .probe("monster")
        .react()
        .option_id("action.monster.rust_monster_reflexive_antennae_weapon")
        .perform();
    assert_eq!(worn(&scenario)[0].0, item("scimitar"));
}

// -- The wear goes where the thing goes --

#[test]
fn the_wear_stays_with_the_thing() {
    let mut scenario = fighter_and("monster.ogre");
    wear(&mut scenario, "fighter", MAIN);
    scenario
        .probe("fighter")
        .unequip_to_inventory(&MAIN)
        // A whole one beside it stays whole
        .give_item("item.greatsword");
    let worn_sword = item("greatsword_worn_1");
    let carried = InventoryItemIdentifier::Id {
        id: worn_sword.clone(),
        filter: ItemIdFilter::First,
    };
    wear(&mut scenario, "fighter", carried);
    let twice = item("greatsword_worn_2");
    let (fighter, monster) = (scenario.entity("fighter"), scenario.entity("monster"));
    let count = |scenario: &Scenario, who, id: &ItemId| {
        systems::inventory::item_count(&scenario.engine_state.world, who, id)
    };
    assert_eq!(count(&scenario, fighter, &twice), 1);
    assert_eq!(count(&scenario, fighter, &item("greatsword")), 1);

    assert!(systems::inventory::give_item(
        &mut scenario.engine_state.world,
        fighter,
        monster,
        &twice
    ));
    assert_eq!(count(&scenario, monster, &twice), 1);
    let dropped = systems::inventory::drop_item(
        &mut scenario.engine_state,
        monster,
        &InventoryItemIdentifier::Id {
            id: twice.clone(),
            filter: ItemIdFilter::First,
        }
        .into(),
    )
    .unwrap();
    let picked =
        systems::inventory::pick_up(&mut scenario.engine_state, fighter, dropped[0]).unwrap();
    assert_eq!(picked, twice);

    scenario.save().unwrap();
    scenario.load(true).unwrap();
    let fighter = scenario.entity("fighter");
    assert_eq!(count(&scenario, fighter, &twice), 1);
    assert_eq!(count(&scenario, fighter, &item("greatsword")), 1);
}

#[test]
fn a_worn_weapon_is_a_kind_its_wielder_has_mastered() {
    let mut scenario = fighter_and("monster.ogre");
    let fighter = scenario.entity("fighter");
    let before = systems::mastery::mastered(&scenario.engine_state.world, fighter);
    wear(&mut scenario, "fighter", MAIN);
    let after = systems::mastery::mastered(&scenario.engine_state.world, fighter);
    assert!(after.contains(&item("greatsword")));
    assert_eq!(before, after);
}

// -- Mending --

fn learn(scenario: &mut Scenario, who: &str, spell: &str) {
    let entity = scenario.entity(who);
    systems::spells::add_spell(
        &mut scenario.engine_state,
        entity,
        &SpellId::new("nat20_core", spell),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species("nat20_core::species.human".parse().unwrap()),
            level: 2,
        },
    )
    .unwrap();
}

#[test]
fn magic_weapon_keeps_a_weapon_whole_and_stays_on_a_worn_one() {
    let mut scenario = fighter_and("monster.ogre");
    learn(&mut scenario, "fighter", "spell.magic_weapon");
    wear(&mut scenario, "fighter", MAIN);
    scenario
        .probe("fighter")
        .act("action.magic_weapon")
        .variant("variant.magic_weapon.melee")
        .target_entity("fighter")
        .perform();
    wear(&mut scenario, "fighter", MAIN);
    assert_eq!(
        in_slot(&mut scenario, "fighter", MAIN).unwrap(),
        "greatsword_worn_1",
        "it is a magic weapon for now"
    );
    let fighter = scenario.entity("fighter");
    assert!(systems::wear::mend(
        &mut scenario.engine_state,
        fighter,
        &MAIN.into()
    ));
    scenario
        .probe("fighter")
        .assert_equipped(&MAIN, Some("item.greatsword"))
        .assert_effect("effect.spell.magic_weapon.melee");
    // The spell knows the sword still: a step is refused as before
    wear(&mut scenario, "fighter", MAIN);
    assert_eq!(
        in_slot(&mut scenario, "fighter", MAIN).unwrap(),
        "greatsword"
    );
}

#[test]
fn sacred_weapon_is_no_magic_weapon_and_stays_on_the_worn_one() {
    let sacred = "effect.paladin.devotion.sacred_weapon";
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("paladin", "hero.paladin")
        .level(3)
        .spawn();
    let sword = scenario.probe("paladin").equipped_item(&MAIN).unwrap();
    scenario
        .act("paladin", "action.paladin.devotion.sacred_weapon")
        .perform();
    wear(&mut scenario, "paladin", MAIN);
    let worn_sword = scenario.probe("paladin").equipped_item(&MAIN).unwrap();
    assert_eq!((unworn(&worn_sword), steps(&worn_sword)), (sword, 1));
    scenario.probe("paladin").assert_effect(sacred);
    // The fifth step takes the sword, and the light with it
    for _ in 0..4 {
        wear(&mut scenario, "paladin", MAIN);
    }
    scenario.engine_state.update(0.0);
    scenario
        .probe("paladin")
        .assert_equipped(&MAIN, None)
        .assert_no_effect(sacred);
}

#[test]
fn mending_makes_one_thing_whole_out_of_a_fight() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .spawn();
    learn(&mut scenario, "fighter", "spell.mending");
    wear(&mut scenario, "fighter", MAIN);
    for _ in 0..3 {
        wear(&mut scenario, "fighter", ARMOR);
    }
    let mend = |scenario: &mut Scenario| {
        scenario
            .probe("fighter")
            .act("action.mending")
            .target_entity("fighter")
            .perform();
        scenario.probe("fighter").end_turn();
    };
    // The most worn first, every step of it at once
    mend(&mut scenario);
    scenario
        .probe("fighter")
        .assert_equipped(&ARMOR, Some("item.chain_mail"))
        .assert_equipped(&MAIN, Some("item.greatsword_worn_1"));
    mend(&mut scenario);
    scenario
        .probe("fighter")
        .assert_equipped(&MAIN, Some("item.greatsword"));
    let mended = scenario.engine_state.event_log.events.iter();
    let mended: Vec<_> = mended
        .filter_map(|event| match &event.kind {
            EventKind::ItemMended { item, becomes, .. } => Some((item.clone(), becomes.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        mended,
        vec![
            (item("chain_mail_worn_3"), item("chain_mail")),
            (item("greatsword_worn_1"), item("greatsword")),
        ]
    );
    // Nothing worn: a torn cloak is still mended, in words
    mend(&mut scenario);

    // A minute's work is not for a fight
    scenario
        .spawn_monster("monster", "monster.gray_ooze")
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["fighter", "monster"])
        .build();
    scenario
        .probe("fighter")
        .act("action.mending")
        .target_entity("fighter")
        .assert_perform_fails();
}
