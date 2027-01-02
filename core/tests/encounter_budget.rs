//! The XP Budget per Character (SRD 5.2.1, Combat Encounters), which says how much the foes of a
//! fight may be worth together.

use nat20_core::{
    registry::{registry::rules, rules::EncounterDifficulty},
    systems::experience::encounter_budget,
};
use rstest::rstest;

#[rstest]
#[case(1, [50, 75, 100])]
#[case(2, [100, 150, 200])]
#[case(3, [150, 225, 400])]
#[case(5, [500, 750, 1_100])]
#[case(10, [1_600, 2_300, 3_100])]
#[case(20, [6_400, 13_200, 22_000])]
fn one_characters_budget_is_the_srds(#[case] level: u8, #[case] budget: [u32; 3]) {
    let of = |difficulty| encounter_budget(&[level], difficulty);
    assert_eq!(
        [
            of(EncounterDifficulty::Low),
            of(EncounterDifficulty::Moderate),
            of(EncounterDifficulty::High),
        ],
        budget
    );
}

#[test]
fn a_partys_budget_adds_up_its_characters() {
    assert_eq!(encounter_budget(&[2; 4], EncounterDifficulty::High), 800);
    assert_eq!(encounter_budget(&[1, 3], EncounterDifficulty::Low), 200);
    assert_eq!(encounter_budget(&[], EncounterDifficulty::High), 0);
}

#[test]
fn every_character_level_has_a_budget_that_grows_with_the_level_and_the_difficulty() {
    let table = &rules().encounter_budget_per_character;
    let mut before = [0; 3];
    for level in 1..=rules().max_level() {
        let row = table[&level];
        assert!(row.low < row.moderate && row.moderate < row.high, "{level}");
        let row = [row.low, row.moderate, row.high];
        assert!(
            row.iter().zip(before).all(|(now, then)| *now > then),
            "{level}"
        );
        before = row;
    }
}
