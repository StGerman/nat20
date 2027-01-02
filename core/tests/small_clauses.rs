//! Small clauses of the SRD 5.2.1 stat blocks: Parry (Noble, Knight, Bandit Captain, Warrior
//! Veteran), Blood Frenzy (Sahuagin Warrior), and the Javelins of the Ogre and the Guard Captain.

extern crate nat20_core;

use nat20_core::{
    components::{
        actions::action::{ActionContext, AttackRollProvider},
        d20::{AdvantageType, D20Check, D20CheckKind, D20CheckOutcome, RollMode},
        damage::{AttackSource, DamageType},
        id::EffectId,
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        modifier::ModifierSource,
        rng,
    },
    engine::action_prompt::ActionPromptKind,
    systems,
    test_utils::{
        players::HOST,
        scenario::{Operator, Scenario},
    },
};
use rstest::rstest;

const PARRY: &str = "action.monster.parry";
const BLOOD_FRENZY: &str = "effect.monster.blood_frenzy";
/// The Ogre's and the Guard Captain's: a roll made outside the engine leaves it out
const PROFICIENCY: i32 = 2;
const MELEE: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));
const RANGED: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Ranged));

/// A level 2 Fighter at the origin and `monster` `metres` away, in a fight, `first` to act
fn fight(monster: &str, metres: f32, first: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(2)
        .faction("faction.players")
        .spawn();
    scenario
        .spawn_monster("monster", monster)
        .faction("faction.goblins")
        .position([metres, 0.0, 0.0], false)
        // Answered by the test, not by the monster's own controller
        .owner(Some(HOST))
        .spawn();
    // Not the Greatsword, whose Graze hurts on a miss
    scenario.probe("fighter").equip("item.longsword");
    let second = if first == "monster" {
        "fighter"
    } else {
        "monster"
    };
    scenario
        .encounter()
        .initiative_order(vec![first, second])
        .build();
    scenario
}

/// The Fighter's melee attack on the monster, its total `over` the monster's Armor Class
fn attack_over(scenario: &mut Scenario, over: i32) {
    let check = scenario.probe("fighter").preview_attack_roll(
        "monster",
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
    );
    let bonus = check.roll().total_modifier();
    let die = scenario.probe("monster").armor_class() + over - bonus;
    assert!((2..20).contains(&die), "{die}");
    let plain = D20Check::new(MELEE, None);
    let seed = (0..10_000)
        .find(|seed| {
            rng::seed(*seed);
            i32::from(plain.roll().selected_roll) == die
        })
        .expect("a seed that rolls it");
    rng::seed(seed);
    scenario
        .probe("fighter")
        .act("action.melee_attack")
        .target_entity("monster")
        .perform();
}

fn parry_offered(scenario: &Scenario) -> bool {
    let monster = scenario.entity("monster");
    scenario
        .engine_state
        .next_prompt_entity(monster)
        .is_some_and(|prompt| match &prompt.kind {
            ActionPromptKind::Reactions { options, .. } => options
                .get(&monster)
                .into_iter()
                .flatten()
                .any(|option| option.action_id == PARRY.into()),
            _ => false,
        })
}

#[rstest]
#[case("monster.noble")]
#[case("monster.knight")]
#[case("monster.bandit_captain")]
#[case("monster.warrior_veteran")]
fn a_parry_turns_a_hit_by_less_than_two_into_a_miss(#[case] monster: &str) {
    for (over, hit) in [(0, false), (1, false), (2, true)] {
        let mut scenario = fight(monster, 1.5, "fighter");
        let (hp, armor_class) = (
            scenario.probe("monster").hp(),
            scenario.probe("monster").armor_class(),
        );
        attack_over(&mut scenario, over);
        assert!(parry_offered(&scenario), "{monster} {over}");
        scenario.react("monster").option_id(PARRY).perform();
        assert_eq!(scenario.probe("monster").hp() < hp, hit, "{monster} {over}");
        // Against that attack only
        assert_eq!(scenario.probe("monster").armor_class(), armor_class);
        scenario
            .probe("monster")
            .assert_resource("resource.reaction", Operator::Equal(0));
    }
}

#[test]
fn a_parry_is_not_offered_on_a_miss_or_with_empty_hands() {
    let mut scenario = fight("monster.noble", 1.5, "fighter");
    attack_over(&mut scenario, -1);
    assert!(!parry_offered(&scenario));

    let mut scenario = fight("monster.noble", 1.5, "fighter");
    scenario
        .probe("monster")
        .unequip(&EquipmentSlot::MeleeMainHand);
    attack_over(&mut scenario, 1);
    assert!(!parry_offered(&scenario));
}

#[test]
fn a_parry_does_not_turn_a_ranged_attack() {
    let mut scenario = fight("monster.noble", 6.0, "fighter");
    scenario.probe("fighter").equip("item.longbow");
    scenario
        .probe("fighter")
        .d20_force_outcome(RANGED, D20CheckOutcome::Success)
        .act("action.ranged_attack")
        .target_entity("monster")
        .perform();
    assert!(!parry_offered(&scenario));
}

#[test]
fn blood_frenzy_gives_advantage_against_the_wounded_only() {
    let mut scenario = fight("monster.sahuagin_warrior", 1.5, "monster");
    let advantage = |scenario: &mut Scenario| {
        scenario
            .probe("monster")
            .preview_attack_roll(
                "fighter",
                "action.melee_attack",
                EquipmentSlot::MeleeMainHand,
            )
            .advantage_tracker()
            .summary()
            .get(&ModifierSource::Effect(EffectId::from(BLOOD_FRENZY)))
            .cloned()
    };
    assert_eq!(advantage(&mut scenario), None);
    scenario.probe("fighter").damage(1, DamageType::Fire);
    assert_eq!(advantage(&mut scenario), Some(AdvantageType::Advantage));
}

/// "+6, range 30/120 ft." Its damage is checked with the blocks' other attacks.
#[rstest]
#[case(
    "monster.ogre",
    "action.thrown_attack",
    ActionContext::thrown_weapon(EquipmentSlot::MeleeOffHand)
)]
#[case(
    "monster.guard_captain",
    "action.ranged_attack",
    ActionContext::ranged_weapon(EquipmentSlot::RangedMainHand)
)]
fn a_javelin_flies(#[case] monster: &str, #[case] action: &str, #[case] context: ActionContext) {
    // 8 m is within 30 feet, 30 m between 30 and 120
    for (metres, mode) in [(8.0, RollMode::Normal), (30.0, RollMode::Disadvantage)] {
        let mut scenario = fight(monster, metres, "monster");
        let world = &scenario.engine_state.world;
        let (thrower, fighter) = (scenario.entity("monster"), scenario.entity("fighter"));
        let (_, check) = systems::loadout::loadout(world, thrower)
            .attack_roll(world, thrower, fighter, &context);
        assert_eq!(check.roll().total_modifier() + PROFICIENCY, 6, "{monster}");
        assert_eq!(check.advantage_tracker().roll_mode(), mode, "{monster}");
        if mode == RollMode::Disadvantage {
            continue;
        }
        let hp = scenario.probe("fighter").hp();
        scenario
            .probe("monster")
            .d20_force_outcome(MELEE, D20CheckOutcome::Success)
            .d20_force_outcome(RANGED, D20CheckOutcome::Success)
            .act(action)
            .target_entity("fighter")
            .perform();
        assert!(scenario.probe("fighter").hp() < hp, "{monster} {metres}");
    }
}
