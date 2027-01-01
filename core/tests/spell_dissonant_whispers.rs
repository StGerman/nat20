//! Dissonant Whispers (SRD 5.2.1): the damage, and the flight a failed save costs the target's
//! Reaction.

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionConditionResolution,
        d20::{D20CheckKind, D20CheckOutcome},
        effects::effect::{EffectInstanceTemplate, EffectLifetimeTemplate},
        id::{SpeciesId, SpellId},
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
        spells::spellbook::{GrantedSpellSource, SpellSource},
        time::TimeMode,
    },
    systems,
    test_utils::scenario::{Operator, Scenario},
};
use uom::si::length::meter;

const WISDOM_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));
const REACTION: &str = "resource.reaction";

/// A bard, a foe 3 m from her whose save ends as `outcome`, and a fighter in reach of the foe. The
/// foe's turn is over, all its movement walked; it is the bard's
fn whispers(outcome: D20CheckOutcome) -> Scenario {
    let mut scenario = Scenario::new();
    for (handle, hero, faction, at) in [
        ("bard", "hero.bard", "faction.players", [0.0, 0.0, 0.0]),
        (
            "fighter",
            "hero.fighter",
            "faction.players",
            [3.0, 0.0, 1.5],
        ),
        ("foe", "hero.fighter", "faction.goblins", [3.0, 0.0, 0.0]),
    ] {
        scenario
            .spawn_hero(handle, hero)
            .level(4)
            .faction(faction)
            .position(at, false)
            .time_mode(TimeMode::TurnBased { encounter_id: None })
            .spawn();
    }
    let bard = scenario.entity("bard");
    systems::spells::add_spell(
        &mut scenario.engine_state,
        bard,
        &SpellId::new("nat20_core", "spell.dissonant_whispers"),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species(
                "nat20_core::species.human".parse::<SpeciesId>().unwrap(),
            ),
            level: 1,
        },
    )
    .unwrap();
    scenario
        .encounter()
        .initiative_order(vec!["foe", "bard", "fighter"])
        .build();
    let foe = scenario.entity("foe");
    let speed = systems::movement::speed(&scenario.engine_state, foe).remaining_movement();
    systems::helpers::get_component_mut::<nat20_core::components::speed::Speed>(
        &mut scenario.engine_state.world,
        foe,
    )
    .record_movement(speed);
    scenario
        .probe("foe")
        .end_turn()
        .d20_force_outcome(WISDOM_SAVE, outcome);
    scenario
}

fn cast(scenario: &mut Scenario) {
    scenario
        .probe("bard")
        .act("action.dissonant_whispers")
        .target_entity("foe")
        .perform();
}

fn lost(scenario: &mut Scenario) -> u32 {
    let probe = scenario.probe("foe");
    probe.max_hp() - probe.hp()
}

#[test]
fn a_failed_save_costs_the_reaction_and_sends_the_creature_as_far_as_it_can_go() {
    let mut scenario = whispers(D20CheckOutcome::Failure);
    cast(&mut scenario);
    // It leaves the fighter's reach by a walk of its own, which he may punish
    scenario.react("fighter").option_none().perform();
    let damage = lost(&mut scenario);
    assert!((3..=18).contains(&damage), "3d6, not {damage}");
    scenario
        .probe("foe")
        .assert_resource(REACTION, Operator::Equal(0));
    // Its whole Speed, 30 feet, straight away from the bard, though it had walked on its turn
    let at = scenario.position("foe");
    assert!((at.x - 12.0).abs() < 0.3 && at.z.abs() < 0.3, "{at:?}");
    let foe = scenario.entity("foe");
    let left = systems::movement::speed(&scenario.engine_state, foe).remaining_movement();
    assert!(left.get::<meter>() < 0.3);
}

/// "You can't willingly move closer to the source of fear" (Conditions > Frightened): this flight
/// isn't willing
#[test]
fn fear_of_another_creature_on_the_way_does_not_hold_the_flight_back() {
    let mut scenario = whispers(D20CheckOutcome::Failure);
    scenario.probe("fighter").teleport([15.0, 0.0, 0.0]);
    let (fighter, foe) = (scenario.entity("fighter"), scenario.entity("foe"));
    systems::effects::add_effect_template(
        &mut scenario.engine_state,
        fighter,
        foe,
        ModifierSource::Base,
        &EffectInstanceTemplate {
            effect_id: "effect.condition.frightened".into(),
            lifetime: EffectLifetimeTemplate::Permanent,
            end_condition: None,
            grapple: None,
        },
        None,
        ActionConditionResolution::Unconditional,
    );
    cast(&mut scenario);
    let at = scenario.position("foe");
    assert!((at.x - 12.0).abs() < 0.3 && at.z.abs() < 0.3, "{at:?}");
}

/// "you gain extra movement for the current turn" (Actions > Dash): not for a flight after it
#[test]
fn a_dash_on_its_own_turn_takes_the_creature_no_farther() {
    let mut scenario = whispers(D20CheckOutcome::Failure);
    scenario.probe("fighter").teleport([0.0, 0.0, 9.0]);
    scenario.probe("foe").apply_effect("effect.dash");
    cast(&mut scenario);
    let at = scenario.position("foe");
    assert!((at.x - 12.0).abs() < 0.3 && at.z.abs() < 0.3, "{at:?}");
}

#[test]
fn a_successful_save_halves_the_damage_only() {
    let mut scenario = whispers(D20CheckOutcome::Success);
    cast(&mut scenario);
    assert!((1..=9).contains(&lost(&mut scenario)));
    scenario
        .probe("foe")
        .assert_resource(REACTION, Operator::Equal(1));
    assert_eq!(scenario.position("foe").x, 3.0);
}

#[test]
fn a_creature_with_no_reaction_left_stays_where_it_is() {
    let mut scenario = whispers(D20CheckOutcome::Failure);
    let foe = scenario.entity("foe");
    let reaction = nat20_core::components::resource::ResourceAmountMap::from_iter([(
        nat20_core::components::id::ResourceId::from(REACTION),
        nat20_core::components::resource::ResourceAmount::Flat(1),
    )]);
    systems::resources::spend(&mut scenario.engine_state.world, foe, &reaction).unwrap();
    cast(&mut scenario);
    assert!(lost(&mut scenario) >= 3);
    assert_eq!(scenario.position("foe").x, 3.0);
}
