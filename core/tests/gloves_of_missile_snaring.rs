//! Gloves of Missile Snaring (SRD 5.2.1, Magic Items): when a Ranged or Thrown
//! weapon attack hits the wearer, a Reaction takes 1d10 plus the wearer's
//! Dexterity modifier off its damage (`action.item.snare_missile`).

use nat20_core::{
    components::{
        ability::{Ability, AbilityScoreMap},
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageRollResult},
        id::{ActionId, EffectId, ItemId},
        items::equipment::weapon::WeaponKind,
        modifier::{ModifierKindResult, ModifierSource},
    },
    engine::{action_prompt::ActionPromptKind, event::EventKind},
    systems,
    test_utils::scenario::Scenario,
};

const GLOVES: &str = "item.gloves_of_missile_snaring";
const SNARE: &str = "action.item.snare_missile";

/// A level 5 Fighter in the gloves, attuned to them or not, and a goblin 30
/// feet off with its shortbow, on the goblin's turn
fn range(attuned: bool) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .faction("faction.players")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([9.0, 0.0, 0.0], true)
        .spawn();
    scenario.probe("fighter").give_item(GLOVES);
    scenario.probe("fighter").equip(GLOVES);
    if attuned {
        let fighter = scenario.entity("fighter");
        systems::attunement::attune(&mut scenario.engine_state, fighter, &ItemId::from(GLOVES))
            .unwrap();
    }
    scenario
        .encounter()
        .initiative_order(vec!["goblin", "fighter"])
        .build();
    scenario
}

fn shoot(scenario: &mut Scenario) {
    scenario
        .probe("goblin")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Ranged)),
            D20CheckOutcome::Success,
        )
        .act("action.ranged_attack")
        .context_filter(|context, _cost| context.is_ranged_attack())
        .target_entity("fighter")
        .perform();
}

fn snare_offered(scenario: &Scenario) -> bool {
    let fighter = scenario.entity("fighter");
    let Some(prompt) = scenario.engine_state.next_prompt_entity(fighter) else {
        return false;
    };
    let ActionPromptKind::Reactions { options, .. } = &prompt.kind else {
        return false;
    };
    options
        .get(&fighter)
        .into_iter()
        .flatten()
        .any(|option| option.action_id == ActionId::from(SNARE))
}

fn goblin_damage(scenario: &Scenario) -> DamageRollResult {
    scenario
        .event_filter()
        .actor("goblin")
        .filter()
        .into_iter()
        .find_map(|event| match &event.kind {
            EventKind::DamageRollResolved { result, .. } => Some(result.clone()),
            _ => None,
        })
        .expect("the goblin rolled damage")
}

#[test]
fn gloves_offer_nothing_until_attuned() {
    let mut scenario = range(false);
    shoot(&mut scenario);
    assert!(!snare_offered(&scenario));
}

#[test]
fn a_snare_takes_1d10_plus_dexterity_off_the_shot() {
    let mut scenario = range(true);
    shoot(&mut scenario);
    assert!(snare_offered(&scenario));
    scenario
        .react("fighter")
        .option_filter(|option| option.action_id == ActionId::from(SNARE))
        .perform();

    let fighter = scenario.entity("fighter");
    let dexterity =
        systems::helpers::get_component::<AbilityScoreMap>(&scenario.engine_state.world, fighter)
            .ability_modifier(&Ability::Dexterity)
            .total();
    let roll = goblin_damage(&scenario);
    let source = ModifierSource::Effect(EffectId::from("effect.item.gloves_of_missile_snaring"));
    let mut taken = 0;
    let mut before = 0;
    for component in &roll.components {
        let mut parts = component.result.clone();
        for (from, value) in parts.iter_mut() {
            let ModifierKindResult::Flat(amount) = value else {
                before += value.total();
                continue;
            };
            if *from == source {
                taken -= *amount;
            } else {
                before += *amount;
            }
        }
    }
    assert!(taken > 0);
    // 1d10 + Dexterity, or all of it when the shot did less
    assert!(taken <= 10 + dexterity);
    assert!(taken == before || taken >= 1 + dexterity);
    assert_eq!(roll.total, before - taken);
    // The die is kept, whatever the shot had left to take
    let [snare] = &roll.reductions[..] else {
        panic!("{:?}", roll.reductions);
    };
    assert_eq!(snare.source, source);
    assert_eq!(snare.roll.dice().to_string(), "1d10");
    assert_eq!(snare.bonus, dexterity);
    assert_eq!(snare.taken, taken);
    assert_eq!(taken, before.min(snare.roll.total() as i32 + dexterity));
}
