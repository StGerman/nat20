//! A Rope or Manacles bind a creature, another unties it, and it can free itself (SRD 5.2.1,
//! Equipment, Adventuring Gear: Rope, Manacles; nat20-table's design what-never-worked,
//! rules C1 and C2). A creature that is no enemy, one that gave up, takes no roll to bind.

use nat20_core::{
    components::{
        actions::targeting::TargetInstance,
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome},
        items::{
            equipment::slots::EquipmentSlot,
            inventory::{InventoryItemIdentifier, ItemIdFilter},
        },
        modifier::ModifierSource,
        skill::Skill,
    },
    systems::{self, actions::ActionUsabilityError, inventory::ItemLocation},
    test_utils::scenario::{Operator, Scenario},
};

const TIE: &str = "action.item.tie_up_with_rope";
const BIND: &str = "action.item.bind_with_rope";
const UNTIE: &str = "action.untie";
const BOUND: &str = "effect.item.bound";
const WITH_ROPE: &str = "effect.item.bound_with_rope";
const WITH_MANACLES: &str = "effect.item.bound_with_manacles";
const RESTRAINED: &str = "effect.condition.restrained";
/// No enemy of the party's: where the table puts a creature that surrendered
const NEUTRAL: &str = "faction.townsfolk";
const HOSTILE: &str = "faction.goblins";

/// A fighter carrying `item`, a cleric, and a goblin in `faction`, all within 5 feet
fn fighter_and_goblin(item: &str, faction: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .position([0.0, 0.0, 1.2], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.2, 0.0, 0.0], true)
        .faction(faction)
        .spawn();
    scenario.probe("fighter").give_item(item);
    scenario
}

fn act(scenario: &mut Scenario, who: &str, action: &str, target: &str) {
    scenario.act(who, action).target_entity(target).perform();
    scenario.update(2.0);
}

fn check(scenario: &mut Scenario, who: &str, skill: Skill, outcome: D20CheckOutcome) {
    scenario
        .probe(who)
        .d20_force_outcome(D20CheckKind::Skill(skill), outcome);
}

#[test]
fn one_who_gave_up_is_tied_with_no_roll_and_another_unties_it() {
    let mut scenario = fighter_and_goblin("item.rope", NEUTRAL);
    // No check asked, so a failure waiting for the next one changes nothing
    check(
        &mut scenario,
        "fighter",
        Skill::SleightOfHand,
        D20CheckOutcome::Failure,
    );
    act(&mut scenario, "fighter", TIE, "goblin");

    scenario
        .probe("goblin")
        .assert_effect(WITH_ROPE)
        .assert_effect(BOUND)
        .assert_effect(RESTRAINED);
    scenario
        .probe("fighter")
        .assert_resource("resource.action", Operator::Equal(0))
        // The rope stays with the one who tied it
        .assert_has_action(TIE);

    act(&mut scenario, "cleric", UNTIE, "goblin");
    scenario
        .probe("goblin")
        .assert_no_effect(WITH_ROPE)
        .assert_no_effect(BOUND)
        .assert_no_effect(RESTRAINED)
        .assert_no_action("action.slip_rope");
}

#[test]
fn an_enemy_that_can_resist_is_not_bound() {
    let mut scenario = fighter_and_goblin("item.rope", HOSTILE);
    let goblin = scenario.target("goblin");
    let fighter = scenario.probe("fighter");
    assert!(fighter.usable_on(TIE, goblin.clone()).is_err());
    assert!(fighter.usable_on(BIND, goblin).is_err());
}

/// The list of what a creature with a rope can do also asks about what lies on the ground: a
/// dropped dagger is refused like anything else nobody holds. It used to panic, and the game that
/// asked stopped (the table, 2027-01-01).
#[test]
fn a_thing_on_the_ground_is_not_bound() {
    for (item, tie, bind) in [
        ("item.rope", TIE, BIND),
        (
            "item.manacles",
            "action.item.tie_up_with_manacles",
            "action.item.bind_with_manacles",
        ),
    ] {
        let mut scenario = fighter_and_goblin(item, HOSTILE);
        scenario
            .probe("fighter")
            .give_item("item.dagger")
            .drop_item(
                ItemLocation::Inventory(InventoryItemIdentifier::Id {
                    id: "item.dagger".into(),
                    filter: ItemIdFilter::First,
                }),
                "dagger",
            );
        let dagger = scenario.target("dagger");
        let fighter = scenario.probe("fighter");
        assert!(fighter.usable_on(tie, dagger.clone()).is_err());
        assert!(fighter.usable_on(bind, dagger).is_err());
    }
}

/// Aiming at a point of the enemy's body is aiming at the enemy
#[test]
fn an_enemy_nobody_holds_is_not_bound_through_a_point_either() {
    let mut scenario = fighter_and_goblin("item.rope", HOSTILE);
    let mut chest = scenario.probe("goblin").position();
    chest.y += 0.5;
    let point = TargetInstance::Point(chest);
    // The target is refused before the aim is judged (its own body hides the point)
    let refused = |scenario: &mut Scenario, action: &str| {
        matches!(
            scenario.probe("fighter").usable_on(action, point.clone()),
            Err(ActionUsabilityError::UsabilityFunctionError(_))
        )
    };
    assert!(refused(&mut scenario, BIND));

    scenario.probe("goblin").apply_effect(RESTRAINED);
    assert!(!refused(&mut scenario, BIND));
}

#[test]
fn a_held_enemy_is_bound_on_a_sleight_of_hand_check() {
    for condition in [
        "effect.condition.grappled",
        "effect.condition.incapacitated",
        RESTRAINED,
    ] {
        for (outcome, bound) in [
            (D20CheckOutcome::Failure, false),
            (D20CheckOutcome::Success, true),
        ] {
            let mut scenario = fighter_and_goblin("item.rope", HOSTILE);
            scenario.probe("goblin").apply_effect(condition);
            check(&mut scenario, "fighter", Skill::SleightOfHand, outcome);
            act(&mut scenario, "fighter", BIND, "goblin");
            let mut goblin = scenario.probe("goblin");
            if bound {
                goblin.assert_effect(BOUND);
            } else {
                goblin.assert_no_effect(BOUND);
            }
        }
    }
}

#[test]
fn the_bound_slips_or_bursts_the_rope_and_does_not_untie_itself() {
    for (action, skill) in [
        ("action.slip_rope", Skill::Acrobatics),
        ("action.burst_rope", Skill::Athletics),
    ] {
        let mut scenario = fighter_and_goblin("item.silk_rope", NEUTRAL);
        act(&mut scenario, "fighter", TIE, "goblin");
        let itself = scenario.target("goblin");
        assert!(scenario.probe("goblin").usable_on(UNTIE, itself).is_err());

        check(&mut scenario, "goblin", skill, D20CheckOutcome::Failure);
        scenario.act("goblin", action).perform();
        scenario.update(2.0);
        scenario.probe("goblin").assert_effect(WITH_ROPE);

        scenario.probe("goblin").end_turn();
        check(&mut scenario, "goblin", skill, D20CheckOutcome::Success);
        scenario.act("goblin", action).perform();
        scenario.update(2.0);
        scenario
            .probe("goblin")
            .assert_no_effect(WITH_ROPE)
            .assert_no_effect(RESTRAINED);
    }
}

/// What the manacles bring to the goblin's attack roll
fn manacled_attack(scenario: &mut Scenario) -> Option<AdvantageType> {
    scenario
        .probe("goblin")
        .preview_attack_roll(
            "fighter",
            "action.melee_attack",
            EquipmentSlot::MeleeMainHand,
        )
        .advantage_tracker()
        .summary()
        .get(&ModifierSource::Effect(WITH_MANACLES.into()))
        .copied()
}

#[test]
fn manacles_hold_the_hands_and_not_the_legs() {
    let mut scenario = fighter_and_goblin("item.manacles", NEUTRAL);
    assert_eq!(manacled_attack(&mut scenario), None);
    act(
        &mut scenario,
        "fighter",
        "action.item.tie_up_with_manacles",
        "goblin",
    );
    scenario
        .probe("goblin")
        .assert_effect(WITH_MANACLES)
        .assert_effect(BOUND)
        .assert_no_effect(RESTRAINED)
        .assert_has_action("action.slip_manacles")
        .assert_has_action("action.burst_manacles");
    assert_eq!(
        manacled_attack(&mut scenario),
        Some(AdvantageType::Disadvantage)
    );

    // One knot at a time
    scenario.probe("fighter").end_turn();
    let goblin = scenario.target("goblin");
    assert!(
        scenario
            .probe("fighter")
            .usable_on("action.item.tie_up_with_manacles", goblin)
            .is_err()
    );
    act(&mut scenario, "cleric", UNTIE, "goblin");
    scenario.probe("goblin").assert_no_effect(WITH_MANACLES);
    assert_eq!(manacled_attack(&mut scenario), None);
}

#[test]
fn a_fighter_with_nothing_to_tie_with_has_no_such_action() {
    let mut scenario = fighter_and_goblin("item.torch", NEUTRAL);
    let fighter = scenario.entity("fighter");
    let rope = nat20_core::components::id::ItemId::from("item.rope");
    while systems::inventory::use_up_item(&mut scenario.engine_state.world, fighter, &rope) {}
    scenario.probe("fighter").assert_no_action(TIE);
}
