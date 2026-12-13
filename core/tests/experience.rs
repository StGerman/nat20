use nat20_core::{
    components::{
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        health::life_state::LifeState,
        items::equipment::weapon::WeaponKind,
        level::ChallengeRating,
        saving_throw::SavingThrowKind,
    },
    engine::event::EventKindTag,
    test_utils::scenario::{Operator, Scenario},
};

fn scenario_with_goblin(goblin_faction: Option<&str>) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(1)
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    let goblin = scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], true);
    match goblin_faction {
        Some(faction) => goblin.faction(faction).spawn(),
        None => goblin.spawn(),
    }
    scenario
}

/// Brings the goblin down to 1 HP so a single hit kills it
fn kill_goblin(scenario: &mut Scenario) {
    let hp = scenario.probe("goblin").hp();
    scenario
        .probe("goblin")
        .damage(hp - 1, DamageType::default());
    scenario
        .probe("fighter")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
            D20CheckOutcome::Success,
        )
        .act("action.melee_attack")
        .target_entity("goblin")
        .perform();
    assert!(!scenario.probe("goblin").is_alive());
}

#[test]
fn defeating_a_hostile_creature_awards_its_experience() {
    let mut scenario = scenario_with_goblin(None);

    kill_goblin(&mut scenario);

    scenario
        .probe("fighter")
        .assert_experience(Operator::Equal(ChallengeRating::Quarter.experience()));
    scenario
        .event_filter()
        .actor("fighter")
        .parent(EventKindTag::LifeStateChanged)
        .assert_event_count(1);
}

// TODO: This will fail if the (default) XP distribution rules are changed. Maybe
// we should add some way to override the rules?
#[test]
fn every_party_member_gets_the_full_experience() {
    let mut scenario = scenario_with_goblin(None);
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(1)
        .position([20.0, 0.0, 0.0], true)
        .spawn();

    kill_goblin(&mut scenario);

    for hero in ["fighter", "wizard"] {
        scenario
            .probe(hero)
            .assert_experience(Operator::Equal(ChallengeRating::Quarter.experience()));
    }
}

#[test]
fn a_revived_creature_only_awards_experience_once() {
    let mut scenario = scenario_with_goblin(None);

    kill_goblin(&mut scenario);
    scenario.probe("goblin").revive();
    scenario.probe("fighter").end_turn();
    kill_goblin(&mut scenario);

    scenario
        .event_filter()
        .life_state_changed("goblin", LifeState::Dead)
        .assert_event_count(2);
    scenario
        .probe("fighter")
        .assert_experience(Operator::Equal(ChallengeRating::Quarter.experience()));
}

#[test]
fn awarded_experience_is_remembered_across_a_save() {
    let mut scenario = scenario_with_goblin(None);

    kill_goblin(&mut scenario);
    scenario.save().unwrap();
    scenario.load(true).unwrap();
    scenario.probe("goblin").revive();
    scenario.probe("fighter").end_turn();
    kill_goblin(&mut scenario);

    scenario
        .probe("fighter")
        .assert_experience(Operator::Equal(ChallengeRating::Quarter.experience()));
}

#[test]
fn defeating_an_ally_awards_no_experience() {
    let mut scenario = scenario_with_goblin(Some("faction.players"));

    kill_goblin(&mut scenario);

    scenario
        .probe("fighter")
        .assert_experience(Operator::Equal(0));
}

#[test]
fn a_hero_dying_awards_no_experience() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(1)
        .spawn();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .level(1)
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["fighter", "wizard"])
        .build();

    scenario
        .probe("fighter")
        .d20_force_outcome(
            D20CheckKind::SavingThrow(SavingThrowKind::Death),
            D20CheckOutcome::CriticalFailure,
        )
        .kill()
        .end_turn();
    scenario.probe("wizard").end_turn();
    scenario.probe("wizard").end_turn();
    assert!(!scenario.probe("fighter").is_alive());

    for hero in ["fighter", "wizard"] {
        scenario.probe(hero).assert_experience(Operator::Equal(0));
    }
}

mod ours {
    use nat20_core::{
        components::{
            d20::{D20CheckKind, D20CheckOutcome},
            damage::{AttackSource, DamageType},
            id::ClassId,
            items::equipment::weapon::WeaponKind,
            level::{ChallengeRating, CharacterLevels},
        },
        systems,
        test_utils::scenario::{Operator, Scenario},
    };

    fn party() -> Scenario {
        let mut scenario = Scenario::new();
        scenario
            .spawn_hero("fighter", "hero.fighter")
            .level(2)
            .spawn();
        scenario
            .spawn_hero("wizard", "hero.wizard")
            .level(2)
            .spawn();
        scenario
            .spawn_monster("goblin", "monster.goblin_warrior")
            .spawn();
        scenario
    }

    fn experience(scenario: &Scenario, name: &str) -> u32 {
        systems::experience::experience(&scenario.engine_state.world, scenario.entity(name))
    }

    #[test]
    fn a_character_built_to_a_level_has_that_levels_experience() {
        let scenario = party();
        assert_eq!(experience(&scenario, "fighter"), 300);
    }

    #[test]
    fn a_monster_is_worth_its_challenge_ratings_experience() {
        let scenario = party();
        let world = &scenario.engine_state.world;
        // Goblin Warrior, CR 1/4: 50 XP.
        assert_eq!(
            systems::experience::worth(world, scenario.entity("goblin")),
            50
        );
        assert_eq!(
            systems::experience::worth(world, scenario.entity("fighter")),
            0
        );
    }

    #[test]
    fn a_cr_0_block_is_worth_the_experience_it_states() {
        let mut scenario = Scenario::new();
        scenario
            .spawn_monster("commoner", "monster.commoner")
            .spawn();
        let world = &scenario.engine_state.world;
        // The Commoner's block states XP 10 at CR 0; the rules' table still pays 0 at CR 0.
        assert_eq!(
            systems::experience::worth(world, scenario.entity("commoner")),
            10
        );
        assert_eq!(ChallengeRating::Full(0).experience(), 0);
    }

    #[test]
    fn defeating_a_cr_0_block_awards_the_experience_it_states() {
        let mut scenario = Scenario::new();
        scenario
            .spawn_hero("fighter", "hero.fighter")
            .level(1)
            .position([0.0, 0.0, 0.0], true)
            .spawn();
        scenario
            .spawn_monster("commoner", "monster.commoner")
            .position([1.0, 0.0, 0.0], true)
            .faction("faction.monsters")
            .spawn();
        let hp = scenario.probe("commoner").hp();
        scenario
            .probe("commoner")
            .damage(hp - 1, DamageType::default());
        scenario
            .probe("fighter")
            .d20_force_outcome(
                D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
                D20CheckOutcome::Success,
            )
            .act("action.melee_attack")
            .target_entity("commoner")
            .perform();
        assert!(!scenario.probe("commoner").is_alive());
        scenario
            .probe("fighter")
            .assert_experience(Operator::Equal(10));
    }

    #[test]
    fn an_award_is_split_evenly_and_rounded_down() {
        let mut scenario = party();
        let heroes = vec![scenario.entity("fighter"), scenario.entity("wizard")];
        let share = systems::experience::award(&mut scenario.engine_state, &heroes, 125);
        assert_eq!(share, 62);
        assert_eq!(experience(&scenario, "fighter"), 362);
        assert_eq!(experience(&scenario, "wizard"), 362);
        assert_eq!(
            systems::experience::award(&mut scenario.engine_state, &[], 100),
            0
        );
    }

    #[test]
    fn a_character_can_level_up_at_the_next_levels_threshold() {
        let mut scenario = party();
        let fighter = scenario.entity("fighter");
        assert!(!systems::experience::can_level_up(
            &scenario.engine_state.world,
            fighter
        ));
        systems::experience::award(&mut scenario.engine_state, &[fighter], 599);
        assert!(!systems::experience::can_level_up(
            &scenario.engine_state.world,
            fighter
        ));
        systems::experience::award(&mut scenario.engine_state, &[fighter], 1);
        assert!(systems::experience::can_level_up(
            &scenario.engine_state.world,
            fighter
        ));
        assert!(!systems::experience::can_level_up(
            &scenario.engine_state.world,
            scenario.entity("goblin")
        ));
    }

    fn level_20_fighter() -> CharacterLevels {
        let mut levels = CharacterLevels::new();
        for _ in 0..20 {
            levels
                .level_up(&ClassId::new("nat20_core", "class.fighter"))
                .unwrap();
        }
        levels
    }

    #[test]
    fn levels_never_exceed_20_however_much_experience() {
        let mut levels = level_20_fighter();
        assert_eq!(levels.total_level(), 20);
        levels.add_experience(u32::MAX);
        levels.add_experience(1);
        assert_eq!(levels.experience(), u32::MAX);
        assert!(!levels.can_level_up());
    }

    #[test]
    fn a_level_20_character_takes_no_level_in_another_class() {
        let mut levels = level_20_fighter();
        assert!(
            levels
                .level_up(&ClassId::new("nat20_core", "class.wizard"))
                .is_err()
        );
        assert_eq!(levels.total_level(), 20);
    }
}
