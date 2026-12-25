//! The Periapt of Health (SRD 5.2.1, Magic Items): a worn item's own action
//! (`worn` context, offered by the loadout), 2d4 + 2 Hit Points once until the
//! next dawn (one charge), and Advantage on saves against Poisoned.

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::ActionContext,
        d20::{AdvantageType, D20CheckKind},
        damage::DamageType,
        id::{ActionId, EffectId, ItemId},
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
    },
    systems::{self, actions::ActionUsabilityError},
    test_utils::scenario::Scenario,
};

const PERIAPT: &str = "item.periapt_of_health";
const DRAW: &str = "action.item.periapt_of_health";

/// A level 5 Fighter holding the periapt: worn or in the pack, attuned or not
fn fighter(worn: bool, attuned: bool) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario.probe("fighter").give_item(PERIAPT);
    if worn {
        scenario.probe("fighter").equip(PERIAPT);
    }
    if attuned {
        let fighter = scenario.entity("fighter");
        systems::attunement::attune(&mut scenario.engine_state, fighter, &ItemId::from(PERIAPT))
            .unwrap();
    }
    scenario
}

fn offered(scenario: &Scenario) -> bool {
    systems::actions::all_actions(&scenario.engine_state, scenario.entity("fighter"))
        .contains_key(&ActionId::from(DRAW))
}

fn usable(scenario: &Scenario) -> Result<(), ActionUsabilityError> {
    let action = ActionId::from(DRAW);
    let cost = systems::actions::get_action(&action)
        .unwrap()
        .resource_cost
        .clone();
    systems::actions::action_usable(
        &scenario.engine_state,
        scenario.entity("fighter"),
        &action,
        None,
        &ActionContext::worn(ItemId::from(PERIAPT)),
        &cost,
        &[],
    )
}

#[test]
fn only_a_worn_and_attuned_periapt_offers_its_healing() {
    assert!(!offered(&fighter(false, false)));
    assert!(!offered(&fighter(true, false)));
    assert!(!offered(&fighter(false, true)));
    assert!(offered(&fighter(true, true)));
    // In the pack, the pendant's action can't be taken at all
    assert!(usable(&fighter(false, true)).is_err());
}

#[test]
fn the_periapt_heals_2d4_plus_2_once_until_dawn() {
    let mut scenario = fighter(true, true);
    let max = scenario.probe("fighter").max_hp();
    scenario
        .probe("fighter")
        .damage(max - 1, DamageType::Slashing);
    assert_eq!(usable(&scenario), Ok(()));
    scenario.act("fighter", DRAW).perform();
    scenario.probe("fighter").end_turn();
    let regained = scenario.probe("fighter").hp() - 1;
    assert!((4..=10).contains(&regained), "regained {regained}");

    assert_eq!(
        usable(&scenario),
        Err(ActionUsabilityError::NotEnoughCharges {
            item: ItemId::from(PERIAPT),
            left: 0
        })
    );
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    assert_eq!(usable(&scenario), Ok(()));
}

#[test]
fn the_periapt_gives_advantage_on_saves_against_poison() {
    let scenario = fighter(true, true);
    let fighter = scenario.entity("fighter");
    let save = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));
    let advantage = |guarded: bool| {
        let mut check = systems::d20::template(&scenario.engine_state.world, fighter, save.clone());
        if guarded {
            check.add_guards([EffectId::from("effect.condition.poisoned")]);
        }
        check.apply_pre_roll_hooks(&scenario.engine_state, fighter);
        check
            .advantage_tracker()
            .summary()
            .get(&ModifierSource::Effect(EffectId::from(
                "effect.item.periapt_of_health",
            )))
            .copied()
    };
    assert_eq!(advantage(true), Some(AdvantageType::Advantage));
    assert_eq!(advantage(false), None);
}
