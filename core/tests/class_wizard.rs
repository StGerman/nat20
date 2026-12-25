use std::collections::HashSet;

use nat20_core::{
    components::{
        class::ClassAndSubclass,
        id::{ClassId, ResourceId, SpellId},
        proficiency::ProficiencyLevel,
        resource::{ResourceAmount, ResourceMap},
        skill::{Skill, SkillSet},
        spells::spellbook::Spellbook,
    },
    systems::{self, time::RestKind},
    test_utils::scenario::{Operator, Scenario},
};

const SLOT: &str = "resource.spell_slot";
const RECOVERY: &str = "resource.wizard.arcane_recovery";

fn wizard(level: u8) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(level)
        .faction("faction.players")
        .spawn();
    scenario
}

fn spend_slots(scenario: &mut Scenario, tier: u8, amount: u8) {
    let wizard = scenario.entity("wizard");
    systems::helpers::get_component_mut::<ResourceMap>(&mut scenario.engine_state.world, wizard)
        .spend(
            &ResourceId::new("nat20_core", SLOT),
            &ResourceAmount::Tiered { tier, amount },
        )
        .expect("slots to spend");
}

#[test]
fn arcane_recovery_regains_half_her_level_in_slots_on_a_short_rest_once_a_long_rest() {
    let mut scenario = wizard(4);
    // Level 4: two levels of slots, the highest spent first
    spend_slots(&mut scenario, 1, 2);
    spend_slots(&mut scenario, 2, 1);
    scenario
        .probe("wizard")
        .assert_resource(RECOVERY, Operator::Equal(1))
        .rest(RestKind::Short)
        .assert_resource_tiered(SLOT, 2, Operator::Equal(3))
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2))
        .assert_resource(RECOVERY, Operator::Equal(0))
        // Spent: the next Short Rest brings nothing back
        .rest(RestKind::Short)
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2))
        .rest(RestKind::Long)
        .assert_resource(RECOVERY, Operator::Equal(1));
}

#[test]
fn arcane_recovery_waits_for_a_short_rest_that_finds_a_slot_spent() {
    let mut scenario = wizard(1);
    scenario
        .probe("wizard")
        .rest(RestKind::Short)
        .assert_resource(RECOVERY, Operator::Equal(1));
    spend_slots(&mut scenario, 1, 2);
    // Level 1: one level's worth
    scenario
        .probe("wizard")
        .rest(RestKind::Short)
        .assert_resource_tiered(SLOT, 1, Operator::Equal(1))
        .assert_resource(RECOVERY, Operator::Equal(0));
}

#[test]
fn scholar_gives_expertise_in_one_of_its_six_skills() {
    let scenario = wizard(2);
    let world = &scenario.engine_state.world;
    let skills = systems::helpers::get_component::<SkillSet>(world, scenario.entity("wizard"));
    let level = |skill| {
        skills
            .get(&skill)
            .proficiency()
            .map(|proficiency| *proficiency.level())
    };
    assert_eq!(
        level(Skill::Investigation),
        Some(ProficiencyLevel::Expertise)
    );
    // Insight is hers too, but not one of the Scholar's fields
    assert_eq!(level(Skill::Insight), Some(ProficiencyLevel::Proficient));
}

#[test]
fn ritual_adept_casts_a_ritual_from_her_book_unprepared() {
    let mut scenario = wizard(1);
    let wizard = scenario.entity("wizard");
    let class = ClassAndSubclass {
        class: ClassId::new("nat20_core", "class.wizard"),
        subclass: None,
    };
    let detect_magic = SpellId::new("nat20_core", "spell.detect_magic");
    {
        let resources =
            (*systems::helpers::get_component::<ResourceMap>(&scenario.engine_state.world, wizard))
                .clone();
        let mut spellbook = systems::helpers::get_component_mut::<Spellbook>(
            &mut scenario.engine_state.world,
            wizard,
        );
        // Core's book holds as many spells as she prepares (the SRD's holds six at level 1):
        // one page more, for a Ritual she has not prepared
        let state = spellbook.class_state_mut(&class).expect("a Wizard");
        let (cantrips, learned, prepared) = (
            state.selections.cantrips.max_size(),
            state.selections.learned_spells.max_size(),
            state.selections.prepared_spells.max_size(),
        );
        state.set_caps(cantrips, learned + 1, prepared);
        spellbook
            .try_learn_spell(&class, &detect_magic, &resources)
            .expect("room in her book");
    }
    let contexts: HashSet<bool> =
        systems::actions::available_actions(&scenario.engine_state, wizard)
            .get(&"action.detect_magic".into())
            .expect("Detect Magic offered")
            .iter()
            .map(|(context, _)| context.spell.as_ref().is_some_and(|spell| spell.ritual))
            .collect();
    // Unprepared: only as a Ritual
    assert_eq!(contexts, HashSet::from([true]));
    scenario
        .probe("wizard")
        .act("action.detect_magic")
        .perform();
    scenario
        .probe("wizard")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2));
}
