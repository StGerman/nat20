//! Magic items and gear that waited for another milestone's rule and got it
//! (nat20-table ITM-20): the SRD 5.2.1 Dust of Disappearance (the Invisible
//! condition), and from the A5E System Reference Document (CC-BY-4.0, see the fork's
//! `NOTICE.md`) the hook hand and the Barbed Devil's Bracelet (an Unarmed Strike's
//! die), the Fizzy Lifter (the Unconscious condition) and the Mug of Warming.

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionConditionResolution,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageRollResult, DamageType},
        dice::{DiceSet, DieSize},
        effects::effect::{EffectEntiyReference, EffectInstanceTemplate, EffectLifetimeTemplate},
        id::{EffectId, ItemId},
        items::equipment::weapon::WeaponKind,
        modifier::{ModifierKindResult, ModifierSource},
        saving_throw::SavingThrowKind,
        time::{TimeDuration, TurnBoundary},
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::Scenario,
};

const INVISIBLE: &str = "effect.condition.invisible";
const UNCONSCIOUS: &str = "effect.condition.unconscious";
const UNARMED: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Unarmed));

/// A hero of the class given with the item in its pack, a goblin 1 m from it and
/// another 6 m away
fn yard(hero: &str, item: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", hero)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    for (goblin, x) in [("near", 1.0), ("far", 6.0)] {
        scenario
            .spawn_monster(goblin, "monster.goblin_warrior")
            .position([x, 0.0, 0.0], true)
            .spawn();
    }
    scenario.probe("hero").give_item(item);
    scenario
}

fn count(scenario: &Scenario, item: &str) -> usize {
    systems::inventory::item_count(
        &scenario.engine_state.world,
        scenario.entity("hero"),
        &ItemId::from(item),
    )
}

/// The hero's damage rolls, oldest first
fn damage_rolls(scenario: &Scenario) -> Vec<DamageRollResult> {
    let hero = scenario.entity("hero");
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::DamageRollResolved { actor, result } if actor.id() == hero => {
                Some(result.clone())
            }
            _ => None,
        })
        .collect()
}

fn punch(scenario: &mut Scenario) -> DamageRollResult {
    scenario
        .probe("hero")
        .d20_force_outcome(UNARMED, D20CheckOutcome::Success)
        .act("action.unarmed_attack")
        .target_entity("near")
        .perform();
    scenario.update(5.0);
    damage_rolls(scenario).pop().expect("the strike's damage")
}

#[test]
fn the_dust_hides_friend_and_foe_until_each_strikes() {
    const DUST: &str = "item.dust_of_disappearance";
    let mut scenario = yard("hero.fighter", DUST);
    scenario
        .probe("hero")
        .act("action.item.throw_dust_of_disappearance")
        .target_point([0.0, 0.0, 0.0])
        .perform();
    scenario.update(5.0);
    scenario.probe("hero").assert_effect(INVISIBLE);
    scenario.probe("near").assert_effect(INVISIBLE);
    scenario.probe("far").assert_no_effect(INVISIBLE);
    assert_eq!(count(&scenario, DUST), 0);

    scenario.probe("hero").end_turn();
    scenario
        .probe("hero")
        .act("action.unarmed_attack")
        .target_entity("near")
        .perform();
    scenario.update(5.0);
    scenario.probe("hero").assert_no_effect(INVISIBLE);
    scenario.probe("near").assert_effect(INVISIBLE);
}

#[test]
fn a_hook_and_the_devils_claw_strike_for_1d6_piercing_with_strength() {
    for (hero, item, attuned) in [
        ("hero.fighter", "item.hook_hand", false),
        ("hero.warlock", "item.barbed_devils_bracelet", true),
    ] {
        let mut scenario = yard(hero, item);
        let bare = punch(&mut scenario);
        assert_eq!(
            bare.components[0].damage_type,
            DamageType::Bludgeoning,
            "{item} in the pack is no claw"
        );
        scenario.probe("near").revive();
        scenario.probe("hero").equip(item);
        if attuned {
            let entity = scenario.entity("hero");
            systems::attunement::attune(&mut scenario.engine_state, entity, &ItemId::from(item))
                .unwrap();
        }
        scenario.probe("hero").end_turn();
        let claw = punch(&mut scenario);
        let part = &claw.components[0];
        assert_eq!(part.damage_type, DamageType::Piercing, "{item}");
        let sources: Vec<_> = part.result.iter().collect();
        let die = |kind: &ModifierKindResult| matches!(kind, ModifierKindResult::Dice(roll) if roll.dice() == DiceSet::new(1, DieSize::D6));
        assert!(
            sources.iter().any(|(_, kind)| die(kind)),
            "{item}: {sources:?}"
        );
        assert!(
            sources
                .iter()
                .any(|(source, _)| **source == ModifierSource::Ability(Ability::Strength)),
            "{item}: {sources:?}"
        );
    }
}

#[test]
fn a_sniff_of_the_fizzy_lifter_wakes_a_sleeper_but_not_the_dying() {
    const SNIFF: &str = "action.item.sniff_fizzy_lifter";
    let mut scenario = yard("hero.fighter", "item.fizzy_lifter");
    // An enchanted sleep: Unconscious with Hit Points left
    let (hero, near) = (scenario.entity("hero"), scenario.entity("near"));
    systems::effects::add_effect_template(
        &mut scenario.engine_state,
        hero,
        near,
        ModifierSource::Custom("Test".to_string()),
        &EffectInstanceTemplate {
            effect_id: EffectId::from("effect.item.spindle_slumber"),
            lifetime: EffectLifetimeTemplate::TurnBoundary {
                entity: EffectEntiyReference::Applier,
                boundary: TurnBoundary::Start,
                duration: TimeDuration::from_turns(100),
            },
            end_condition: None,
            grapple: None,
        },
        None,
        ActionConditionResolution::Unconditional,
    );
    scenario.probe("near").assert_effect(UNCONSCIOUS);
    scenario
        .probe("hero")
        .act(SNIFF)
        .target_entity("near")
        .perform();
    scenario.update(5.0);
    scenario.probe("near").assert_no_effect(UNCONSCIOUS);
    assert_eq!(count(&scenario, "item.fizzy_lifter"), 1);

    scenario
        .spawn_hero("friend", "hero.cleric")
        .position([0.0, 0.0, 1.0], true)
        .spawn();
    let hp = scenario.probe("friend").hp();
    scenario.probe("friend").damage(hp, DamageType::Force);
    scenario.probe("friend").assert_effect(UNCONSCIOUS);
    scenario.probe("hero").end_turn();
    scenario
        .probe("hero")
        .act(SNIFF)
        .target_entity("friend")
        .assert_perform_fails();
}

#[test]
fn a_splash_of_the_mug_burns_whoever_does_not_dodge() {
    const MUG: &str = "item.mug_of_warming";
    let mut scenario = yard("hero.fighter", MUG);
    let dodge = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Dexterity));
    scenario
        .probe("near")
        .d20_force_outcome(dodge, D20CheckOutcome::Failure);
    scenario
        .probe("hero")
        .act("action.item.splash_mug_of_warming")
        .target_entity("near")
        .perform();
    scenario.update(5.0);
    let burn = damage_rolls(&scenario).pop().expect("the burn");
    assert_eq!(burn.components[0].damage_type, DamageType::Fire);
    assert!((1..=4).contains(&burn.total));
    assert_eq!(
        systems::charges::left(&scenario.engine_state, &ItemId::from(MUG)),
        Some(2)
    );
}
