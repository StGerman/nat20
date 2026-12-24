//! Charges (SRD 5.2.1, Magic Items, Charges): `systems::charges`, with the Pipes
//! of Haunting.

use nat20_core::{
    components::{
        actions::action::ActionContext,
        id::{ActionId, ItemId},
        items::charges::ChargeRegain,
    },
    engine::event::EventKind,
    persistence::{
        engine::{SaveFileSource, SaveFileTarget},
        registry::LoadPolicy,
    },
    systems::{self, actions::ActionUsabilityError},
    test_utils::scenario::Scenario,
};

const PIPES: &str = "item.pipes_of_haunting";
const PLAY: &str = "action.item.play_pipes_of_haunting";

fn pipes() -> ItemId {
    ItemId::from(PIPES)
}

/// A piper, a friend beside it, a goblin in earshot
fn table() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("piper", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("friend", "hero.fighter")
        .position([0.0, 0.0, 1.5], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([3.0, 0.0, 0.0], true)
        .spawn();
    scenario.probe("piper").give_item(PIPES);
    let piper = scenario.entity("piper");
    systems::attunement::sync_carried(&mut scenario.engine_state, piper);
    scenario
}

fn left(scenario: &Scenario) -> u32 {
    systems::charges::left(&scenario.engine_state, &pipes()).unwrap()
}

fn context() -> ActionContext {
    ActionContext::item(pipes())
}

fn play(scenario: &mut Scenario, who: &str) {
    scenario.act(who, PLAY).target_entity("goblin").perform();
    // Outside a fight, ending the turn gives back the Action
    scenario.probe(who).end_turn();
    // A goblin that saved is immune to the tune for 24 hours; these tests are
    // about the charges, so it may hear the next one
    let goblin = scenario.entity("goblin");
    systems::effects::remove_effects_by_id(
        &mut scenario.engine_state,
        goblin,
        &"effect.item.pipes_of_haunting_immunity".into(),
    );
}

fn usable(scenario: &Scenario, who: &str) -> Result<(), ActionUsabilityError> {
    let cost = systems::actions::get_action(&ActionId::from(PLAY))
        .unwrap()
        .resource_cost
        .clone();
    systems::actions::action_usable(
        &scenario.engine_state,
        scenario.entity(who),
        &ActionId::from(PLAY),
        None,
        &context(),
        &cost,
        &[],
    )
}

#[test]
fn carrying_the_pipes_gives_their_tune() {
    let scenario = table();
    assert_eq!(left(&scenario), 3);
    let actions = systems::actions::all_actions(&scenario.engine_state, scenario.entity("piper"));
    assert!(actions.contains_key(&ActionId::from(PLAY)));
    let friend = systems::actions::all_actions(&scenario.engine_state, scenario.entity("friend"));
    assert!(!friend.contains_key(&ActionId::from(PLAY)));
}

#[test]
fn each_tune_spends_a_charge_and_none_is_offered_without_one() {
    let mut scenario = table();
    for expected in [2, 1, 0] {
        assert_eq!(usable(&scenario, "piper"), Ok(()));
        play(&mut scenario, "piper");
        assert_eq!(left(&scenario), expected);
    }
    assert_eq!(
        usable(&scenario, "piper"),
        Err(ActionUsabilityError::NotEnoughCharges {
            item: pipes(),
            left: 0
        })
    );
    let spent = scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter(|event| matches!(&event.kind, EventKind::ChargesSpent { spent: 1, .. }))
        .count();
    assert_eq!(spent, 3);
    // The pipes are kept: only a consumable is used up by its action
    assert_eq!(
        systems::inventory::item_count(
            &scenario.engine_state.world,
            scenario.entity("piper"),
            &pipes()
        ),
        1
    );
}

#[test]
fn the_count_goes_with_the_item_id_wherever_the_pipes_go() {
    let mut scenario = table();
    play(&mut scenario, "piper");
    let (piper, friend) = (scenario.entity("piper"), scenario.entity("friend"));
    // Handed on, they are as spent as they were
    assert!(systems::inventory::give_item(
        &mut scenario.engine_state.world,
        piper,
        friend,
        &pipes()
    ));
    systems::attunement::sync_carried(&mut scenario.engine_state, friend);
    assert_eq!(left(&scenario), 2);
    play(&mut scenario, "friend");
    assert_eq!(left(&scenario), 1);
}

#[test]
fn two_sets_of_pipes_share_their_charges() {
    // Decision 0154, option C: core keeps no item instances, so the charges are
    // counted per item id, and two copies of one item share them
    let mut scenario = table();
    scenario.probe("friend").give_item(PIPES);
    let friend = scenario.entity("friend");
    systems::attunement::sync_carried(&mut scenario.engine_state, friend);
    play(&mut scenario, "piper");
    play(&mut scenario, "friend");
    assert_eq!(left(&scenario), 1);
}

#[test]
fn dawn_rolls_the_pipes_regain_up_to_their_maximum() {
    let mut scenario = table();
    play(&mut scenario, "piper");
    play(&mut scenario, "piper");
    play(&mut scenario, "piper");
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    let (roll, regained, now_left) = scenario
        .engine_state
        .event_log
        .events
        .iter()
        .find_map(|event| match &event.kind {
            EventKind::ChargesRegained {
                item,
                roll,
                regained,
                left,
            } if *item == pipes() => Some((roll.clone(), *regained, *left)),
            _ => None,
        })
        .expect("the pipes regain at dawn");
    let roll = roll.expect("1d3 is a roll");
    assert!((1..=3).contains(&roll.total()));
    assert_eq!(regained, roll.total());
    assert_eq!(now_left, regained);
    assert_eq!(left(&scenario), regained);

    // Never above the maximum: a full set regains nothing and rolls nothing
    for _ in 0..3 {
        systems::charges::regain_at_dawn(&mut scenario.engine_state);
    }
    assert_eq!(left(&scenario), 3);
}

#[test]
fn a_regain_reads_all_dice_and_a_bonus() {
    assert_eq!("all".parse::<ChargeRegain>().unwrap(), ChargeRegain::All);
    assert_eq!(
        "1d6 + 1".parse::<ChargeRegain>().unwrap().to_string(),
        "1d6 + 1"
    );
    assert_eq!(ChargeRegain::All.roll(4).0, 4);
    let (amount, roll) = "1d6 + 1".parse::<ChargeRegain>().unwrap().roll(7);
    assert_eq!(amount, roll.unwrap().total() + 1);
}

#[test]
fn the_tune_frightens_a_creature_that_fails_its_save() {
    // DC 15: the goblin is frightened on a failure, immune on a success
    let mut scenario = table();
    scenario
        .act("piper", PLAY)
        .target_entity("goblin")
        .perform();
    let goblin = scenario.entity("goblin");
    let save = scenario
        .engine_state
        .event_log
        .events
        .iter()
        .find_map(|event| match &event.kind {
            EventKind::D20CheckResolved { actor, result, dc } if actor.id() == goblin => {
                Some((result.clone(), dc.clone()))
            }
            _ => None,
        });
    let (result, dc) = save.expect("the goblin saves against the tune");
    assert!(format!("{dc:?}").contains("15"), "{dc:?}");
    let frightened = scenario
        .probe("goblin")
        .has_effect("effect.condition.frightened");
    let immune = scenario
        .probe("goblin")
        .has_effect("effect.item.pipes_of_haunting_immunity");
    assert_ne!(frightened, immune, "{result:?}");
}

#[test]
fn spent_charges_survive_save_and_reload() {
    let mut scenario = table();
    play(&mut scenario, "piper");
    let SaveFileSource::Struct(save_file) =
        scenario.save_to_target(SaveFileTarget::Struct).unwrap()
    else {
        panic!("Expected save file to be in memory");
    };
    scenario
        .load_from_source(
            SaveFileSource::String(serde_json::to_string(&save_file).unwrap()),
            LoadPolicy::Strict,
            false,
        )
        .unwrap();
    assert_eq!(left(&scenario), 2);
}
