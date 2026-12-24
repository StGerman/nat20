//! A plain ability check, with no skill (SRD 5.2.1, Rules Glossary, Ability
//! Check): `D20CheckKind::Ability`, built by `systems::d20::template` from what
//! every check of the ability's skills shares. A Spell Scroll's reading check is
//! one (`item_spells.rs`).

use nat20_core::{
    components::{
        ability::{Ability, AbilityScoreMap},
        d20::{AdvantageType, D20CheckDC, D20CheckKind},
        id::EffectId,
        modifier::{Modifiable, ModifierMap, ModifierSource},
        skill::Skill,
    },
    engine::event::EventKind,
    systems,
    test_utils::scenario::Scenario,
};

const POISONED: &str = "effect.condition.poisoned";
const STONE: &str = "effect.item.stone_of_good_luck";

fn barbarian() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("barbarian", "hero.barbarian")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
}

fn ability(ability: Ability) -> D20CheckKind {
    D20CheckKind::Ability(ability)
}

#[test]
fn a_skills_proficiency_does_not_reach_the_plain_check() {
    let scenario = barbarian();
    let world = &scenario.engine_state.world;
    let entity = scenario.entity("barbarian");
    let athletics = systems::d20::template(world, entity, D20CheckKind::Skill(Skill::Athletics));
    assert!(athletics.proficiency().is_some());
    let strength = systems::d20::template(world, entity, ability(Ability::Strength));
    assert!(strength.proficiency().is_none());
    assert_eq!(strength.ability(), Some(Ability::Strength));
}

#[test]
fn what_every_check_gets_reaches_the_plain_check() {
    let mut scenario = barbarian();
    scenario
        .probe("barbarian")
        .apply_effect(POISONED)
        .apply_effect(STONE);
    for each in [
        Ability::Strength,
        Ability::Constitution,
        Ability::Intelligence,
    ] {
        scenario.probe("barbarian").assert_d20_advantage(
            &ability(each),
            &ModifierSource::Effect(EffectId::from(POISONED)),
            AdvantageType::Disadvantage,
        );
        let world = &scenario.engine_state.world;
        let check = systems::d20::template(world, scenario.entity("barbarian"), ability(each));
        assert!(
            check
                .modifiers()
                .contains_key(&ModifierSource::Effect(EffectId::from(STONE))),
            "{each:?}: the Stone's +1"
        );
    }
}

#[test]
fn a_plain_check_rolls_the_ability_modifier_against_its_dc() {
    let mut scenario = barbarian();
    let entity = scenario.entity("barbarian");
    let modifier =
        systems::helpers::get_component::<AbilityScoreMap>(&scenario.engine_state.world, entity)
            .ability_modifier(&Ability::Constitution)
            .total();
    let dc = D20CheckDC::Ability {
        ability: Ability::Constitution,
        dc: ModifierMap::from(ModifierSource::Custom("test".into()), 12).evaluate(),
    };
    let event = systems::d20::check(&mut scenario.engine_state, entity, &dc);
    let EventKind::D20CheckPerformed { result, .. } = event.kind else {
        panic!("a check")
    };
    assert_eq!(result.total_modifier(), modifier);
    assert_eq!(
        result.is_success(&dc),
        i32::from(result.selected_roll) + modifier >= 12
    );
}
