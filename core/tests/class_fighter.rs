extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{AdvantageType, D20CheckDC, D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageType},
        dice::{DiceSet, DieSize},
        items::equipment::weapon::WeaponKind,
        modifier::{ModifierKindResult, ModifierMap, ModifierSource},
        saving_throw::SavingThrowKind,
        skill::Skill,
        time::TimeMode,
    },
    engine::event::EventKind,
    test_utils::scenario::{Operator, Scenario},
};

fn fighter_scenario(level: u8) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(level)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
}

#[test]
fn fighter_action_surge() {
    let mut scenario = fighter_scenario(5);

    scenario
        .probe("fighter")
        .assert_action_available("action.fighter.action_surge")
        .assert_resource("resource.fighter.action_surge", Operator::Equal(1))
        .assert_resource("resource.action", Operator::Equal(1))
        .act("action.fighter.action_surge")
        .perform();

    // Check that the Action Surge effect is applied and the resources are updated
    scenario
        .probe("fighter")
        .assert_effect("effect.fighter.action_surge")
        .assert_resource("resource.action", Operator::Equal(2))
        .assert_on_cooldown("action.fighter.action_surge")
        // Simulate the start of the turn to remove the Action Surge effect
        .end_turn()
        // Check that the Action Surge effect is removed after the turn starts
        .assert_no_effect("effect.fighter.action_surge")
        .assert_resource("resource.action", Operator::Equal(1))
        .assert_resource("resource.fighter.action_surge", Operator::Equal(0));
}

#[test]
fn fighter_second_wind() {
    let mut scenario = fighter_scenario(5);

    scenario
        .probe("fighter")
        .assert_action_available("action.fighter.second_wind")
        .assert_resource("resource.fighter.second_wind", Operator::Equal(3));

    // Let the fighter take some damage
    let max_hp = scenario.probe("fighter").max_hp();
    scenario
        .probe("fighter")
        .damage(max_hp / 2, DamageType::default())
        .assert_hp(Operator::Less(max_hp));

    let prev_hp = scenario.probe("fighter").hp();

    scenario
        .probe("fighter")
        .act("action.fighter.second_wind")
        .perform();

    scenario
        .probe("fighter")
        .assert_hp(Operator::Greater(prev_hp))
        .assert_resource("resource.fighter.second_wind", Operator::Equal(2));
}

#[test]
fn fighter_tactical_mind() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(2)
        .spawn();

    scenario
        .probe("fighter")
        .assert_action_available("action.fighter.tactical_mind")
        .assert_resource("resource.fighter.second_wind", Operator::Equal(2))
        // Force the fighter to fail a skill check to trigger Tactical Mind
        .d20_force_outcome(
            D20CheckKind::Skill(Skill::Stealth),
            D20CheckOutcome::CriticalFailure,
        )
        .d20_check(&D20CheckDC::Skill {
            skill: Skill::Stealth,
            dc: ModifierMap::from(ModifierSource::Custom("Test skill check".into()), 3).evaluate(),
        })
        .react()
        .option_id("action.fighter.tactical_mind")
        .perform();

    scenario
        .probe("fighter")
        .assert_resource("resource.fighter.second_wind", Operator::Equal(1))
        // The SRD names no Reaction for it
        .assert_resource("resource.reaction", Operator::Equal(1));
    scenario
        .event_filter()
        .actor("fighter")
        .d20_modifier(
            D20CheckKind::Skill(Skill::Stealth),
            ModifierSource::Action("action.fighter.tactical_mind".into()),
            DiceSet::new(1, DieSize::D10),
        )
        .assert_event();
}

#[test]
fn fighter_tactical_mind_can_turn_a_failed_check_into_a_success() {
    let dc = 15;
    let mut turned = 0;
    // The rolls are random, so try until Tactical Mind has turned a few checks
    for _ in 0..200 {
        let mut scenario = fighter_scenario(2);
        scenario.probe("fighter").d20_check(&D20CheckDC::Skill {
            skill: Skill::Stealth,
            dc: ModifierMap::from(ModifierSource::Custom("Test skill check".into()), dc).evaluate(),
        });
        let resolved = |scenario: &Scenario| {
            scenario
                .engine_state
                .event_log
                .events
                .iter()
                .find_map(|event| match &event.kind {
                    EventKind::D20CheckResolved { result, dc, .. } => {
                        Some((result.clone(), dc.clone()))
                    }
                    _ => None,
                })
        };
        if resolved(&scenario).is_some() {
            // The check succeeded, so Tactical Mind was not offered
            continue;
        }
        scenario
            .probe("fighter")
            .react()
            .option_id("action.fighter.tactical_mind")
            .perform();

        let (result, check_dc) =
            resolved(&scenario).expect("the check resolves after the reaction");
        if matches!(
            result.outcome,
            Some(D20CheckOutcome::CriticalSuccess | D20CheckOutcome::CriticalFailure)
        ) {
            continue;
        }
        let success = result.total() >= dc;
        assert_eq!(result.is_success(&check_dc), success, "{result:?}");
        if success {
            turned += 1;
            if turned == 3 {
                return;
            }
        }
    }
    panic!("Tactical Mind turned only {turned} failed checks into successes");
}

#[test]
fn fighter_tactical_shift() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .spawn();

    scenario
        .probe("fighter")
        .assert_effect("effect.fighter.tactical_shift")
        .act("action.fighter.second_wind")
        .perform();

    scenario
        .probe("fighter")
        .assert_effect("effect.fighter.tactical_shift_disengage")
        .assert_free_movement(
            ModifierSource::Effect("effect.fighter.tactical_shift_disengage".into()),
            Operator::Equal(0.5),
        );
}

/// Great Weapon Fighting (SRD 5.2.1): "treat any 1 or 2 on a damage die as a 3", in
/// the damage dealt and not only in the dice the log shows
#[test]
fn great_weapon_fighting_raises_the_damage_with_its_dice() {
    const MELEE: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
    for _ in 0..20 {
        let mut scenario = fighter_scenario(1);
        scenario
            .spawn_monster("goblin", "monster.goblin_warrior")
            .position([1.0, 0.0, 0.0], true)
            .spawn();
        scenario
            .probe("fighter")
            .equip("item.greatsword")
            .apply_effect("effect.fighting_style.great_weapon_fighting")
            .d20_force_outcome(MELEE, D20CheckOutcome::Success)
            .act("action.melee_attack")
            .target_entity("goblin")
            .perform();
        let result = scenario
            .engine_state
            .event_log
            .events
            .iter()
            .find_map(|event| match &event.kind {
                EventKind::DamageRollResolved { result, .. } => Some(result),
                _ => None,
            })
            .expect("the greatsword's damage");
        let (mut dice, mut flat) = (Vec::new(), 0);
        for (_, part) in result.components[0].result.iter() {
            match part {
                ModifierKindResult::Dice(roll) => dice.extend_from_slice(roll.rolls()),
                other => flat += other.total(),
            }
        }
        assert_eq!(dice.len(), 2);
        assert!(dice.iter().all(|die| *die >= 3), "{dice:?}");
        assert_eq!(result.total, dice.iter().sum::<u32>() as i32 + flat);
    }
}

#[test]
fn fighter_extra_attack() {
    let mut scenario = fighter_scenario(5);

    scenario
        .probe("fighter")
        .assert_effect("effect.extra_attack")
        .assert_no_resource("resource.extra_attack")
        // Fighter makes a weapon attack, which costs one Action and grants one stack of Extra Attack
        .act("action.melee_attack")
        .target_point([1.0, 0.0, 0.0])
        .perform();

    scenario
        .probe("fighter")
        .assert_resource("resource.action", Operator::Equal(0))
        .assert_resource("resource.extra_attack", Operator::Equal(1))
        // Fighter makes another attack, which should consume the Extra Attack stack
        .act("action.melee_attack")
        .target_point([1.0, 0.0, 0.0])
        .perform();

    scenario
        .probe("fighter")
        .assert_resource("resource.extra_attack", Operator::Equal(0));
}

#[test]
fn fighter_two_extra_attacks() {
    let mut scenario = fighter_scenario(11);

    scenario
        .probe("fighter")
        .assert_effect("effect.fighter.two_extra_attacks")
        .assert_no_resource("resource.extra_attack")
        .act("action.melee_attack")
        .target_point([1.0, 0.0, 0.0])
        .perform();

    scenario
        .probe("fighter")
        .assert_resource("resource.action", Operator::Equal(0))
        .assert_resource("resource.extra_attack", Operator::Equal(2))
        .act("action.melee_attack")
        .target_point([1.0, 0.0, 0.0])
        .perform();

    scenario
        .probe("fighter")
        .assert_resource("resource.extra_attack", Operator::Equal(1))
        .act("action.melee_attack")
        .target_point([1.0, 0.0, 0.0])
        .perform();

    scenario
        .probe("fighter")
        .assert_resource("resource.extra_attack", Operator::Equal(0));
}

#[test]
fn fighter_indomitable() {
    // Use Scenario for event log inspection
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(9)
        .spawn();

    let saving_throw = SavingThrowKind::Ability(Ability::Intelligence);

    scenario
        .probe("fighter")
        .assert_action_available("action.fighter.indomitable")
        .assert_resource("resource.fighter.indomitable", Operator::Equal(1))
        // Force the fighter to fail a saving throw to trigger Indomitable
        .d20_force_outcome(
            D20CheckKind::SavingThrow(saving_throw),
            D20CheckOutcome::CriticalFailure,
        )
        .d20_check(&D20CheckDC::SavingThrow {
            saving_throw,
            dc: ModifierMap::from(
                ModifierSource::Custom("Test saving throw DC".to_string()),
                99,
            )
            .evaluate(),
        })
        .react()
        .option_id("action.fighter.indomitable")
        .perform();

    // Check that the saving throw is re-rolled and the resource is consumed
    scenario
        .probe("fighter")
        .assert_resource("resource.fighter.indomitable", Operator::Equal(0));

    scenario
        .event_filter()
        .actor("fighter")
        .d20_modifier(
            D20CheckKind::SavingThrow(saving_throw),
            ModifierSource::Action("action.fighter.indomitable".into()),
            9,
        )
        .assert_event();
}

#[test]
fn fighter_studied_attacks() {
    let mut scenario = Scenario::new();

    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(13)
        .position([0.0, 0.0, 0.0], false)
        .spawn();
    scenario
        .spawn_monster("dummy", "monster.training_dummy")
        .position([1.0, 0.0, 0.0], false)
        .spawn();

    scenario
        .probe("fighter")
        .assert_effect("effect.fighter.studied_attacks");

    scenario
        .encounter()
        .initiative_order(vec!["fighter", "dummy"])
        .build();

    // Force the fighter's first attack to miss to trigger Studied Attacks
    scenario.probe("fighter").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
        D20CheckOutcome::CriticalFailure,
    );

    scenario
        .act("fighter", "action.melee_attack")
        .target_entity("dummy")
        .perform();

    // The effect is now applied to the *dummy*, not the fighter, and should
    // grant advantage on the fighter's next attack against the dummy
    scenario
        .probe("dummy")
        .assert_effect("effect.fighter.studied_attacks_advantage");

    // Prevent next attack from missing on a nat 1
    scenario.probe("fighter").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
        D20CheckOutcome::CriticalSuccess,
    );

    scenario
        .act("fighter", "action.melee_attack")
        .target_entity("dummy")
        .perform();

    scenario
        .event_filter()
        .actor("fighter")
        .d20_advantage(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
            ModifierSource::Effect("effect.fighter.studied_attacks_advantage".into()),
            AdvantageType::Advantage,
        )
        .assert_event();

    // After the attack the effect is consumed (and it's not just because the dummy died)
    scenario
        .probe("dummy")
        .assert_hp(Operator::Greater(0))
        .assert_no_effect("effect.fighter.studied_attacks_advantage");
}

/// The advantage is spent by *the fighter's* next attack, so an attack from
/// anyone else must leave it alone.
#[test]
fn fighter_studied_attacks_not_consumed_by_another_attacker() {
    let mut scenario = Scenario::new();

    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(13)
        .position([0.0, 0.0, 0.0], false)
        .spawn();
    scenario
        .spawn_monster("dummy", "monster.training_dummy")
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    // Level 1, so this one has no Studied Attacks of its own to apply
    scenario
        .spawn_hero("ally", "hero.fighter")
        .level(1)
        .position([2.0, 0.0, 0.0], false)
        .spawn();

    scenario
        .encounter()
        .initiative_order(vec!["fighter", "ally", "dummy"])
        .build();

    scenario.probe("fighter").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
        D20CheckOutcome::CriticalFailure,
    );

    scenario
        .act("fighter", "action.melee_attack")
        .target_entity("dummy")
        .perform();

    scenario
        .probe("dummy")
        .assert_effect("effect.fighter.studied_attacks_advantage");

    scenario.probe("fighter").end_turn();

    // Miss, so the dummy survives to still be carrying the effect
    scenario.probe("ally").d20_force_outcome(
        D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
        D20CheckOutcome::Failure,
    );

    scenario
        .act("ally", "action.melee_attack")
        .target_entity("dummy")
        .perform();

    scenario
        .probe("dummy")
        .assert_hp(Operator::Greater(0))
        .assert_effect("effect.fighter.studied_attacks_advantage");
}
