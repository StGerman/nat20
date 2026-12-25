//! The Periapt of Wound Closure (SRD 5.2.1, Magic Items): a Death Saving Throw
//! of 9 or lower counts as a 10 (`minimum_roll`), and a spent Hit Point Die
//! restores twice the Hit Points (`double_hit_point_dice_healing`).

use nat20_core::{
    components::{
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome},
        damage::DamageType,
        dice::DieSize,
        id::{EffectId, ItemId},
        modifier::{ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
    },
    systems::{self, time::RestKind},
    test_utils::scenario::Scenario,
};

const PERIAPT: &str = "item.periapt_of_wound_closure";

/// A level 5 Fighter wearing the periapt, attuned to it or not
fn fighter(attuned: bool) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario.probe("fighter").give_item(PERIAPT);
    scenario.probe("fighter").equip(PERIAPT);
    if attuned {
        let fighter = scenario.entity("fighter");
        systems::attunement::attune(&mut scenario.engine_state, fighter, &ItemId::from(PERIAPT))
            .unwrap();
    }
    scenario
}

/// The faces of `times` Death Saving Throws and whether any failed
fn death_saves(scenario: &Scenario, times: usize) -> (Vec<u8>, bool) {
    let fighter = scenario.entity("fighter");
    let kind = D20CheckKind::SavingThrow(SavingThrowKind::Death);
    let dc = D20CheckDC::SavingThrow {
        saving_throw: SavingThrowKind::Death,
        dc: ModifierMap::from(ModifierSource::Custom("Death Saving Throw".into()), 10).evaluate(),
    };
    let check = systems::d20::template(&scenario.engine_state.world, fighter, kind);
    let mut faces = Vec::new();
    let mut failed = false;
    for _ in 0..times {
        let result = check.roll_dc(&scenario.engine_state, fighter, &dc).unwrap();
        faces.push(result.selected_roll);
        failed |= matches!(
            result.outcome,
            Some(D20CheckOutcome::Failure | D20CheckOutcome::CriticalFailure)
        );
        if let Some(rolled) = result.raised_from {
            assert!(rolled < 10);
            assert_eq!(result.selected_roll, 10);
        }
    }
    (faces, failed)
}

#[test]
fn an_attuned_periapt_turns_a_low_death_save_into_a_10() {
    // 200 rolls without a face under 10 come up about once in 10^52
    let (faces, failed) = death_saves(&fighter(false), 200);
    assert!(faces.iter().any(|face| *face < 10));
    assert!(failed);

    let (faces, failed) = death_saves(&fighter(true), 200);
    assert!(faces.iter().all(|face| *face >= 10));
    assert!(!failed);
}

#[test]
fn an_attuned_periapt_doubles_what_a_hit_point_die_restores() {
    for attuned in [false, true] {
        let mut scenario = fighter(attuned);
        let fighter = scenario.entity("fighter");
        let max = scenario.probe("fighter").max_hp();
        scenario
            .probe("fighter")
            .damage(max - 1, DamageType::Slashing);
        systems::time::start_rest(&mut scenario.engine_state, vec![fighter], &RestKind::Short)
            .unwrap();
        let result =
            systems::health::spend_hit_point_die(&mut scenario.engine_state, fighter, DieSize::D10)
                .unwrap();
        let regained = scenario.probe("fighter").hp() - 1;
        assert_eq!(regained as i32, result.total());

        let source = ModifierSource::Effect(EffectId::from("effect.item.periapt_of_wound_closure"));
        let mut parts = result.clone();
        let doubled = parts.iter_mut().any(|(from, _)| *from == source);
        assert_eq!(doubled, attuned);
        if attuned {
            assert_eq!(result.total() % 2, 0);
            assert!(result.total() >= 2);
        }
    }
}
