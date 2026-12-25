//! The Weapon of Warning (SRD 5.2.1, Magic Items): while its wielder is attuned
//! to it, the wielder and allies within 30 feet have Advantage on Initiative
//! rolls (an effect's `initiative_aura`, `aura::initiative_check`).

use nat20_core::{
    components::{
        d20::{AdvantageType, D20CheckKind},
        effects::aura,
        health::life_state::LifeState,
        id::{EffectId, ItemId},
        modifier::ModifierSource,
        skill::Skill,
    },
    systems,
    test_utils::scenario::Scenario,
};

const SWORD: &str = "item.longsword_of_warning";

/// A fighter with the sword in hand, attuned to it or not; a wizard ally 20
/// feet away, a cleric ally 50 feet away, and a goblin beside them
fn watch(attuned: bool) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .position([6.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("cleric", "hero.cleric")
        .position([15.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([0.0, 0.0, 3.0], true)
        .spawn();
    scenario.probe("fighter").give_item(SWORD);
    if attuned {
        let fighter = scenario.entity("fighter");
        systems::attunement::attune(&mut scenario.engine_state, fighter, &ItemId::from(SWORD))
            .unwrap();
    }
    scenario.probe("fighter").equip(SWORD);
    scenario
}

fn warned(scenario: &Scenario, who: &str) -> bool {
    let check = aura::initiative_check(&scenario.engine_state, scenario.entity(who));
    assert_eq!(check.kind(), &D20CheckKind::Skill(Skill::Initiative));
    check
        .advantage_tracker()
        .summary()
        .get(&ModifierSource::Effect(EffectId::from(
            "effect.item.weapon_of_warning",
        )))
        == Some(&AdvantageType::Advantage)
}

#[test]
fn the_wielder_and_allies_within_30_feet_have_advantage_on_initiative() {
    let scenario = watch(true);
    assert!(warned(&scenario, "fighter"));
    assert!(warned(&scenario, "wizard"));
    assert!(!warned(&scenario, "cleric"));
    assert!(!warned(&scenario, "goblin"));
}

#[test]
fn the_weapon_warns_no_one_until_attuned_or_while_its_wielder_is_down() {
    let scenario = watch(false);
    assert!(!warned(&scenario, "fighter"));
    assert!(!warned(&scenario, "wizard"));

    let mut scenario = watch(true);
    let fighter = scenario.entity("fighter");
    systems::helpers::set_component(&mut scenario.engine_state.world, fighter, LifeState::Stable);
    assert!(!warned(&scenario, "wizard"));
}

#[test]
fn an_encounter_rolls_initiative_with_the_warning() {
    let mut scenario = watch(true);
    scenario.encounter().build();
    let encounter = scenario.engine_state.encounters.values().next().unwrap();
    let wizard = scenario.entity("wizard");
    let (_, roll) = encounter
        .initiative_order()
        .iter()
        .find(|(entity, _)| *entity == wizard)
        .unwrap();
    assert_eq!(roll.rolls.len(), 2);
}
