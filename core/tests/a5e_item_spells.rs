//! The A5E magic items that cast core's spells (nat20-table ITM-19; the A5E System
//! Reference Document, CC-BY-4.0, see the fork's `NOTICE.md`): what each adds to the
//! spell it casts, and the two uses that work like a spell without casting it from the
//! item, the Friendly Joybuzzer's shock and the Family Scrapbook's page.

use std::{collections::BTreeSet, fs, path::PathBuf};

use nat20_core::{
    components::{
        ability::{Ability, AbilityScore, AbilityScoreMap},
        actions::action::{ActionConditionResolution, ActionContext, ActionResultComponent},
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageType},
        effects::effect::{EffectEntiyReference, EffectInstanceTemplate, EffectLifetimeTemplate},
        id::{ActionId, EffectId, ItemId, SpellId},
        modifier::ModifierSource,
        resource::ResourceAmountMap,
        time::{TimeDuration, TurnBoundary},
    },
    engine::event::EventKind,
    registry::registry::SpellsRegistry,
    systems,
    test_utils::scenario::Scenario,
};
use serde_json::Value;

const SPELL_ATTACK: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Spell);

/// A hero of the class given, and a goblin 1 m from it
fn table(hero: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", hero)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], true)
        .spawn();
    scenario
}

fn attune(scenario: &mut Scenario, item: &str) {
    let hero = scenario.entity("hero");
    systems::attunement::attune(&mut scenario.engine_state, hero, &ItemId::from(item)).unwrap();
}

fn action(spell: &str) -> ActionId {
    SpellsRegistry::get(&SpellId::from(spell))
        .unwrap()
        .action()
        .id()
        .clone()
}

fn is_from(context: &ActionContext, item: &str) -> bool {
    context.spell.as_ref().is_some_and(|spell| {
        systems::item_spells::item_of(&spell.source) == Some(&ItemId::from(item))
    })
}

/// How many ways the hero can cast `spell` from `item` right now
fn casts(scenario: &Scenario, spell: &str, item: &str) -> usize {
    systems::actions::available_actions(&scenario.engine_state, scenario.entity("hero"))
        .get(&action(spell))
        .into_iter()
        .flatten()
        .filter(|(context, _)| is_from(context, item))
        .count()
}

/// Casts `spell` from `item` on the hero itself
fn cast(scenario: &mut Scenario, spell: &str, item: &str) {
    let item = item.to_string();
    scenario
        .act("hero", action(spell))
        .context_filter(move |context: &ActionContext, _: &ResourceAmountMap| {
            is_from(context, &item)
        })
        .perform();
}

fn left(scenario: &Scenario, item: &str) -> Option<u32> {
    systems::charges::left(&scenario.engine_state, &ItemId::from(item))
}

fn has(scenario: &Scenario, item: &str) -> bool {
    systems::attunement::has_item(
        &scenario.engine_state.world,
        scenario.entity("hero"),
        &ItemId::from(item),
    )
}

#[test]
fn the_contract_calls_its_servant_once_a_day() {
    const CONTRACT: &str = "item.contract_of_indentured_service";
    const SERVANT: &str = "spell.unseen_servant";
    let mut scenario = table("hero.fighter");
    scenario.probe("hero").give_item(CONTRACT);
    assert_eq!(casts(&scenario, SERVANT, CONTRACT), 0, "not attuned");
    attune(&mut scenario, CONTRACT);
    cast(&mut scenario, SERVANT, CONTRACT);
    scenario
        .probe("hero")
        .assert_effect("effect.spell.unseen_servant")
        .end_turn();
    assert_eq!(casts(&scenario, SERVANT, CONTRACT), 0);
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    assert_eq!(casts(&scenario, SERVANT, CONTRACT), 1);
}

#[test]
fn breaking_the_fire_charm_scorches_with_four_rays_at_plus_7() {
    const CHARM: &str = "item.fire_charm";
    let mut scenario = table("hero.fighter");
    scenario.probe("hero").give_item(CHARM);
    assert_eq!(casts(&scenario, "spell.lesser_restoration", CHARM), 1);
    scenario
        .act("hero", action("spell.scorching_ray"))
        .context_filter(|context, _| is_from(context, CHARM))
        .target_entities(vec!["goblin"; 4])
        .perform();
    let bonuses: Vec<i32> = scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::D20CheckPerformed {
                result,
                dc: D20CheckDC::AttackRoll { .. },
                ..
            } => Some(result.modifier_result.total()),
            _ => None,
        })
        .collect();
    assert_eq!(bonuses, [7; 4]);
    assert!(!has(&scenario, CHARM));
}

#[test]
fn breaking_the_fire_charm_cleanses_a_creature() {
    const CHARM: &str = "item.fire_charm";
    const POISONED: &str = "effect.condition.poisoned";
    let mut scenario = table("hero.fighter");
    scenario.probe("hero").give_item(CHARM);
    let hero = scenario.entity("hero");
    // For a turn: Lesser Restoration leaves a permanent condition alone
    systems::effects::add_effect_template(
        &mut scenario.engine_state,
        hero,
        hero,
        ModifierSource::Custom("Test".to_string()),
        &EffectInstanceTemplate {
            effect_id: EffectId::from(POISONED),
            lifetime: EffectLifetimeTemplate::TurnBoundary {
                entity: EffectEntiyReference::Applier,
                boundary: TurnBoundary::End,
                duration: TimeDuration::from_turns(10),
            },
            end_condition: None,
            grapple: None,
        },
        None,
        ActionConditionResolution::Unconditional,
    );
    scenario.probe("hero").assert_effect(POISONED);
    scenario
        .act("hero", action("spell.lesser_restoration"))
        .variant("variant.lesser_restoration.poisoned")
        .context_filter(|context, _| is_from(context, CHARM))
        .target_entity("hero")
        .perform();
    scenario.probe("hero").assert_no_effect(POISONED);
    assert!(!has(&scenario, CHARM));
}

#[test]
fn the_focusing_eye_is_an_ordinary_opal_after_its_last_charge() {
    const EYE: &str = "item.focusing_eye";
    const THOUGHTS: &str = "spell.detect_thoughts";
    let mut scenario = table("hero.fighter");
    scenario.probe("hero").give_item(EYE);
    cast(&mut scenario, THOUGHTS, EYE);
    scenario.probe("hero").end_turn();
    assert_eq!(left(&scenario, EYE), Some(1));
    assert_eq!(casts(&scenario, THOUGHTS, EYE), 0, "it takes two charges");
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    assert_eq!(left(&scenario, EYE), Some(2));
    cast(&mut scenario, THOUGHTS, EYE);
    assert!(!has(&scenario, EYE));
}

#[test]
fn the_perfect_disguise_casts_while_worn_for_a_charge() {
    const GLASSES: &str = "item.perfect_disguise";
    const DISGUISE: &str = "spell.disguise_self";
    let mut scenario = table("hero.fighter");
    scenario.probe("hero").give_item(GLASSES);
    attune(&mut scenario, GLASSES);
    assert_eq!(casts(&scenario, DISGUISE, GLASSES), 0, "not worn");
    scenario.probe("hero").equip(GLASSES);
    cast(&mut scenario, DISGUISE, GLASSES);
    scenario
        .probe("hero")
        .assert_effect("effect.spell.disguise_self");
    assert_eq!(left(&scenario, GLASSES), Some(2));
}

#[test]
fn the_skeleton_key_opens_one_lock_and_dissolves() {
    const KEY: &str = "item.skeleton_key";
    let mut scenario = table("hero.fighter");
    scenario.probe("hero").give_item(KEY);
    cast(&mut scenario, "spell.knock", KEY);
    let told = scenario.engine_state.event_log.events.iter().any(|event| {
        matches!(&event.kind, EventKind::ActionResult { result, .. }
            if result.components.iter().any(|c| matches!(c, ActionResultComponent::Narrated(_))))
    });
    assert!(told);
    assert!(!has(&scenario, KEY));
}

#[test]
fn an_ivory_knight_whispers_only_for_who_is_attuned() {
    const KNIGHTS: &str = "item.ivory_knights";
    const WHISPER: &str = "action.item.whisper_to_ivory_knight";
    let mut scenario = table("hero.fighter");
    scenario.probe("hero").give_item(KNIGHTS);
    scenario.probe("hero").assert_action_unavailable(WHISPER);
    attune(&mut scenario, KNIGHTS);
    scenario.probe("hero").act(WHISPER).perform();
    assert!(has(&scenario, KNIGHTS));
}

#[test]
fn the_wand_of_the_scribe_casts_illusory_script_for_a_bard() {
    const WAND: &str = "item.wand_of_the_scribe";
    let mut scenario = table("hero.bard");
    scenario.probe("hero").give_item(WAND);
    attune(&mut scenario, WAND);
    cast(&mut scenario, "spell.illusory_script", WAND);
    assert_eq!(left(&scenario, WAND), Some(2));
}

#[test]
fn the_joybuzzers_shock_has_advantage_the_best_mind_and_its_highest_dice() {
    const RING: &str = "item.friendly_joybuzzer";
    const SHOCK: &str = "action.item.shock_with_friendly_joybuzzer";
    for (outcome, damage) in [
        (D20CheckOutcome::Success, 8),
        (D20CheckOutcome::CriticalSuccess, 16),
    ] {
        let mut scenario = table("hero.fighter");
        let hero = scenario.entity("hero");
        systems::helpers::get_component_mut::<AbilityScoreMap>(
            &mut scenario.engine_state.world,
            hero,
        )
        .set(Ability::Charisma, AbilityScore::new(Ability::Charisma, 18));
        scenario.probe("hero").equip(RING);
        attune(&mut scenario, RING);
        scenario
            .probe("hero")
            .d20_force_outcome(SPELL_ATTACK, outcome);
        scenario
            .probe("hero")
            .act(SHOCK)
            .target_entity("goblin")
            .perform();
        scenario.update(5.0);

        let rolls = &scenario.engine_state.event_log.events;
        let attack = rolls
            .iter()
            .find_map(|event| match &event.kind {
                EventKind::D20CheckPerformed {
                    result,
                    dc: D20CheckDC::AttackRoll { .. },
                    ..
                } => Some(result),
                _ => None,
            })
            .expect("the shock's attack roll");
        assert_eq!(attack.advantage_tracker().roll_mode(), RollMode::Advantage);
        // Charisma's +4 and the Proficiency Bonus of 2
        assert_eq!(attack.modifier_result.total(), 6);
        let dealt = rolls
            .iter()
            .find_map(|event| match &event.kind {
                EventKind::DamageRollResolved { result, .. } => Some(result),
                _ => None,
            })
            .expect("the shock's damage");
        assert_eq!(dealt.total, damage);
        assert_eq!(dealt.components[0].damage_type, DamageType::Lightning);
        assert!(!has(&scenario, RING));
    }
}

#[test]
fn a_page_of_the_scrapbook_casts_one_level_1_spell_before_the_next_turn_ends() {
    const BOOK: &str = "item.family_scrapbook";
    const TEAR: &str = "action.item.tear_family_scrapbook_page";
    const PAGE: &str = "effect.item.family_scrapbook_page";
    let page_spells = |scenario: &Scenario| {
        ["spell.magic_missile", "spell.cure_wounds"]
            .iter()
            .filter(|spell| {
                systems::actions::available_actions(&scenario.engine_state, scenario.entity("hero"))
                    .contains_key(&action(spell))
            })
            .count()
    };
    let mut scenario = table("hero.fighter");
    scenario.probe("hero").give_item(BOOK);
    assert_eq!(page_spells(&scenario), 0);
    scenario.probe("hero").act(TEAR).perform();
    assert!(!has(&scenario, BOOK));
    assert_eq!(page_spells(&scenario), 2);

    // Not used on this turn, it holds to the end of the next
    scenario.probe("hero").end_turn();
    scenario.probe("hero").assert_effect(PAGE);
    scenario
        .probe("hero")
        .act(action("spell.magic_missile"))
        .target_entities(vec!["goblin"; 3])
        .perform();
    // One page, one spell, though there is an Action again
    scenario.probe("hero").end_turn();
    assert_eq!(page_spells(&scenario), 0);
}

/// The page casts "one 1st-level spell that has a casting time of 1 action from any
/// class spell list": each such spell of the seed that core has
#[test]
fn the_scrapbooks_page_holds_each_level_1_action_spell_in_core() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let read = |path: &str| -> Value {
        serde_json::from_str(&fs::read_to_string(root.join(path)).unwrap()).unwrap()
    };
    let in_core: BTreeSet<String> = read("tests/data/srd-5.2.1-spells.json")["spells"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|spell| spell["level"] == 1 && spell["casting_time"] == "Action")
        .map(|spell| spell["id"].as_str().unwrap().to_string())
        .filter(|id| {
            root.join(format!("../assets/registries/spells/{id}.json"))
                .exists()
        })
        .collect();
    let page: BTreeSet<String> =
        read("../assets/registries/effects/item/family_scrapbook_page.json")["actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|granted| {
                let id = granted["id"].as_str().unwrap();
                id.strip_prefix("nat20_core::spell.").unwrap().to_string()
            })
            .collect();
    assert_eq!(
        page, in_core,
        "list the new level 1 spell in effects/item/family_scrapbook_page.json"
    );
}
