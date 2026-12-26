//! "You can't replace an invocation if it's a prerequisite for another invocation that you have"
//! (SRD 5.2.1, Warlock). The invocations that need another are for level 5 and up, so this one
//! is an overlay's. One test in its own file: the registry loads once in a process.

use std::{fs, slice};

use nat20_core::{
    components::{
        id::{ClassId, FeatId},
        level_up::{ChoiceItem, LevelUpPrompt},
    },
    registry::registry::add_registry_overlay,
    systems::{
        self,
        level_up::{LevelUpDecision, LevelUpSession},
    },
    test_utils::scenario::Scenario,
};

const NEEDS_THE_MIND: &str = r#"{
    "id": "test_game::feat.needs_the_mind",
    "description": "Asks for Eldritch Mind.",
    "prerequisite": { "feat": "nat20_core::feat.warlock.invocation.eldritch_mind" }
}"#;

/// A level 2 Warlock, called "hero"
fn warlock() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", "hero.warlock")
        .level(2)
        .faction("faction.players")
        .spawn();
    scenario
}

/// The invocations the Warlock's next level lets them give up
fn given_up(scenario: &mut Scenario) -> Vec<FeatId> {
    let mut session = LevelUpSession::new(&scenario.engine_state.world, scenario.entity("hero"));
    let class = ChoiceItem::Class(ClassId::new("nat20_core", "class.warlock"));
    let class = LevelUpDecision::single_choice(class);
    session.advance(&mut scenario.engine_state, &class).unwrap();
    session
        .pending_prompts()
        .iter()
        .find_map(|prompt| match prompt {
            LevelUpPrompt::ReplaceFeat { feats, .. } => Some(feats.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

#[test]
fn an_invocation_another_one_needs_is_not_given_up() {
    let overlay = std::env::temp_dir()
        .join(format!("nat20-feat-needs-{}", std::process::id()))
        .join("registries");
    fs::create_dir_all(overlay.join("feats")).unwrap();
    fs::write(overlay.join("feats/needs_the_mind.json"), NEEDS_THE_MIND).unwrap();
    assert!(add_registry_overlay(&overlay));

    let invocation =
        |id: &str| -> FeatId { FeatId::new("nat20_core", format!("feat.warlock.invocation.{id}")) };
    let free = [invocation("devils_sight"), invocation("fiendish_vigor")];
    let mut plain = warlock();
    let mind = invocation("eldritch_mind");
    assert_eq!(
        given_up(&mut plain),
        [slice::from_ref(&mind), &free].concat()
    );

    let mut needing = warlock();
    let entity = needing.entity("hero");
    let needs: FeatId = "test_game::feat.needs_the_mind".parse().unwrap();
    systems::feats::add_feat(&mut needing.engine_state, entity, &needs).unwrap();
    assert_eq!(given_up(&mut needing), free);
}
