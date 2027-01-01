//! What a stat block changes in the spells it lists (SRD 5.2.1): cast as a Bonus Action (the
//! Priest's Divine Aid), "(24-hour duration)" and "(self only)" (the Green Hag), and "The spell
//! ends early if the dryad casts the spell again". Here on a Cultist Fanatic given such spells;
//! the blocks themselves have their own tests.

use nat20_core::{
    components::{
        ability::Ability,
        d20::{D20CheckKind, D20CheckOutcome},
        id::SpellId,
        resource::RechargeRule,
        saving_throw::SavingThrowKind,
        spells::{spellbook::Spellbook, stat_block_spellcasting::StatBlockSpell},
        time::TimeDuration,
    },
    persistence::{engine::SaveFileTarget, registry::LoadPolicy},
    systems,
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;

const WISDOM_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));
const CHARMED: &str = "effect.spell.charm_monster";

fn spell(id: &str) -> StatBlockSpell {
    StatBlockSpell::new(SpellId::from(id))
}

/// A fanatic whose block lists `spells`, and two fighters 3 metres from it
fn fanatic_with(spells: Vec<StatBlockSpell>) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("fanatic", "monster.cultist_fanatic")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    for (handle, at) in [("first", [3.0, 0.0, 0.0]), ("second", [0.0, 0.0, 3.0])] {
        scenario
            .spawn_hero(handle, "hero.fighter")
            .level(5)
            .position(at, true)
            .spawn();
    }
    let fanatic = scenario.entity("fanatic");
    systems::helpers::get_component_mut::<Spellbook>(&mut scenario.engine_state.world, fanatic)
        .stat_block_mut()
        .unwrap()
        .spells = spells;
    scenario
}

/// The fanatic's cast of Charm Monster on `target`, whose save ends as `outcome`, and its next turn
fn charm(scenario: &mut Scenario, target: &str, outcome: D20CheckOutcome) {
    scenario
        .probe(target)
        .d20_force_outcome(WISDOM_SAVE, outcome);
    scenario
        .probe("fanatic")
        .act("action.charm_monster")
        .target_entity(target)
        .perform();
    let fanatic = scenario.entity("fanatic");
    systems::resources::recharge(
        &mut scenario.engine_state.world,
        fanatic,
        &RechargeRule::Turn,
    );
}

#[rstest]
#[case::leveled("bless", "fanatic")]
#[case::cantrip("sacred_flame", "first")]
fn a_spell_the_block_casts_as_a_bonus_action_leaves_the_action(
    #[case] id: &str,
    #[case] target: &str,
) {
    let mut scenario = fanatic_with(vec![StatBlockSpell {
        bonus_action: true,
        ..spell(&format!("spell.{id}"))
    }]);
    scenario
        .probe("fanatic")
        .act(format!("action.{id}").as_str())
        .target_entity(target)
        .perform();
    scenario
        .probe("fanatic")
        .assert_resource("resource.action", Operator::Equal(1))
        .assert_resource("resource.bonus_action", Operator::Equal(0));
}

#[rstest]
#[case(true)]
#[case(false)]
fn self_only_leaves_the_caster_no_other_target(#[case] self_only: bool) {
    let mut scenario = fanatic_with(vec![StatBlockSpell {
        self_only,
        ..spell("spell.invisibility")
    }]);
    let near = scenario.target("first");
    scenario.probe("first").teleport([1.0, 0.0, 0.0]);
    let on_another = scenario
        .probe("fanatic")
        .usable_on("action.invisibility", near);
    assert_eq!(on_another.is_ok(), !self_only, "{on_another:?}");
    // A cast on oneself alone asks for no target
    let mut probe = scenario.probe("fanatic");
    let cast = probe.act("action.invisibility");
    if self_only {
        cast.perform();
    } else {
        cast.target_entity("fanatic").perform();
    }
    scenario
        .probe("fanatic")
        .assert_effect("effect.condition.invisible");
}

#[test]
fn the_block_s_duration_takes_the_place_of_the_spell_s_and_is_saved() {
    let day = TimeDuration::from_seconds(24.0 * 3600.0);
    for (duration, turns) in [(None, 600), (Some(day), 14_400)] {
        let mut scenario = fanatic_with(vec![StatBlockSpell {
            duration,
            ..spell("spell.charm_monster")
        }]);
        let save = scenario
            .save_to_target(SaveFileTarget::String)
            .expect("nothing blocks the save");
        scenario
            .load_from_source(save, LoadPolicy::Strict, false)
            .expect("the save loads");
        charm(&mut scenario, "first", D20CheckOutcome::Failure);
        let left = scenario.probe("first").effect_remaining_turns(CHARMED);
        assert_eq!(left, Some(turns));
    }
}

/// Whoever the new cast is aimed at, and though they make their save
#[rstest]
#[case(true)]
#[case(false)]
fn a_spell_that_ends_when_cast_again_ends_with_the_cast(#[case] ends: bool) {
    let mut scenario = fanatic_with(vec![StatBlockSpell {
        ends_when_cast_again: ends,
        ..spell("spell.charm_monster")
    }]);
    charm(&mut scenario, "first", D20CheckOutcome::Failure);
    scenario.probe("first").assert_effect(CHARMED);
    charm(&mut scenario, "second", D20CheckOutcome::Success);
    scenario.probe("second").assert_no_effect(CHARMED);
    assert_eq!(scenario.probe("first").has_effect(CHARMED), !ends);
}
