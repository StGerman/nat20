//! The Black Pudding (SRD 5.2.1): what its Corrosive Form does to whoever hits it in melee, and
//! that the rules it shares with the Gray Ooze and the Ochre Jelly hold together on one creature.

extern crate nat20_core;

mod common;

use nat20_core::{
    components::{
        actions::action::ActionResultComponent,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        id::{ItemId, SpeciesId, SpellId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        level::ChallengeRating,
        spells::spellbook::{GrantedSpellSource, SpellSource},
        time::TimeMode,
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::Scenario,
};

const MELEE: AttackSource = AttackSource::Weapon(WeaponKind::Melee);
const RANGED: AttackSource = AttackSource::Weapon(WeaponKind::Ranged);

/// Its own, and the Gray Ooze's, which no other test reads against the seed
#[test]
fn corroding_attacks_match_the_srd() {
    common::attacks_match_the_srd(&[
        ("black_pudding", "black-pudding"),
        ("gray_ooze", "gray-ooze"),
    ]);
}

/// A level 5 `hero` beside a Black Pudding
fn beside(hero: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", hero)
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .spawn_monster("pudding", "monster.black_pudding")
        .position([1.5, 0.0, 0.0], true)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

fn attack(scenario: &mut Scenario, action: &str, with: AttackSource, outcome: D20CheckOutcome) {
    let held = match with {
        RANGED => EquipmentSlot::RangedMainHand,
        _ => EquipmentSlot::MeleeMainHand,
    };
    scenario
        .probe("hero")
        .d20_force_outcome(D20CheckKind::AttackRoll(with), outcome)
        .act(action)
        .context_filter(|context, _| context.equipped_slot().is_none_or(|slot| *slot == held))
        .target_entity("pudding")
        .perform();
    scenario.update(0.0);
}

/// The Acid damage the hero has taken, each time as its roll
fn burns(scenario: &Scenario) -> Vec<u32> {
    let hero = scenario.entity("hero");
    let events = scenario.engine_state.event_log.events.iter();
    events
        .filter_map(|event| match &event.kind {
            EventKind::ActionResult { result, .. } if result.target.id() == hero => Some(result),
            _ => None,
        })
        .flat_map(|result| &result.components)
        .filter_map(|component| match component {
            ActionResultComponent::Damage(damage) => damage.damage_roll.as_ref(),
            _ => None,
        })
        .map(|roll| {
            assert_eq!(roll.components.len(), 1);
            assert_eq!(roll.components[0].damage_type, DamageType::Acid);
            roll.total as u32
        })
        .collect()
}

/// How many times it has split, each time into Black Puddings
fn splits(scenario: &Scenario) -> usize {
    let world = &scenario.engine_state.world;
    let events = scenario.engine_state.event_log.events.iter();
    events
        .filter_map(|event| match &event.kind {
            EventKind::CreatureSplit { into, .. } => Some(into),
            _ => None,
        })
        .inspect(|into| {
            for piece in *into {
                let cr = world.get::<&ChallengeRating>(piece.id()).unwrap();
                assert_eq!(cr.to_string(), "4");
            }
        })
        .count()
}

fn in_hand(scenario: &mut Scenario) -> Option<ItemId> {
    scenario
        .probe("hero")
        .equipped_item(&EquipmentSlot::MeleeMainHand)
}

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

#[test]
fn a_melee_hit_burns_whoever_made_it() {
    let mut scenario = beside("hero.fighter");
    let full = scenario.probe("hero").hp();

    let sword = in_hand(&mut scenario);
    attack(
        &mut scenario,
        "action.melee_attack",
        MELEE,
        D20CheckOutcome::Success,
    );
    let [burn] = burns(&scenario)[..] else {
        panic!("{:?}", burns(&scenario))
    };
    assert!((1..=8).contains(&burn));
    assert_eq!(scenario.probe("hero").hp(), full - burn);
    // Cut, it splits, and the blade that did it no harm is as it was
    assert_eq!(splits(&scenario), 1);
    assert_eq!(in_hand(&mut scenario), sword);
}

#[test]
fn a_miss_burns_nobody() {
    let mut scenario = beside("hero.fighter");
    attack(
        &mut scenario,
        "action.melee_attack",
        MELEE,
        D20CheckOutcome::Failure,
    );
    assert!(burns(&scenario).is_empty());
    // What the Greatsword's Graze does on a miss is a cut all the same
    assert_eq!(splits(&scenario), 1);
}

#[test]
fn a_weapon_that_hurts_it_wears_and_its_bearer_burns() {
    let mut scenario = beside("hero.fighter");
    scenario.probe("hero").equip("item.mace");
    attack(
        &mut scenario,
        "action.melee_attack",
        MELEE,
        D20CheckOutcome::Success,
    );
    assert_eq!(burns(&scenario).len(), 1);
    assert_eq!(in_hand(&mut scenario), Some("item.mace_worn_1".into()));
    assert_eq!(splits(&scenario), 0, "neither cut nor Bloodied");
}

#[test]
fn a_spell_in_melee_burns_too_and_a_ranged_one_does_not() {
    for (spell, burned) in [("shocking_grasp", 1), ("fire_bolt", 0)] {
        let mut scenario = beside("hero.wizard");
        know(&mut scenario, "hero", spell);
        let action = format!("action.{spell}");
        attack(
            &mut scenario,
            &action,
            AttackSource::Spell,
            D20CheckOutcome::Success,
        );
        assert_eq!(burns(&scenario).len(), burned, "{spell}");
    }
}

#[test]
fn an_arrow_burns_nobody() {
    let mut scenario = beside("hero.fighter");
    scenario.probe("hero").equip("item.longbow");
    attack(
        &mut scenario,
        "action.ranged_attack",
        RANGED,
        D20CheckOutcome::Success,
    );
    assert!(burns(&scenario).is_empty());
}
