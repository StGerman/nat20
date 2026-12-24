//! The Light property's extra attack (SRD 5.2.1, Weapons, Light; New trades rule Li1) and the
//! Two-Weapon Fighting feat.

use nat20_core::{
    components::{
        ability::{Ability, AbilityScore, AbilityScoreMap},
        actions::action::ActionContext,
        id::ActionId,
        items::equipment::slots::EquipmentSlot,
        modifier::{Modifiable, ModifierSource},
        time::TimeMode,
    },
    systems,
    test_utils::scenario::{Operator, Scenario},
};

const LIGHT: &str = "action.light_extra_attack";
const MAIN: EquipmentSlot = EquipmentSlot::MeleeMainHand;
const OFF: EquipmentSlot = EquipmentSlot::MeleeOffHand;

/// A level 1 Fighter holding `main` and `off`, on its turn
fn armed(main: &str, off: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", "hero.fighter")
        .level(1)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("hero")
        .unequip(&MAIN)
        .unequip(&OFF)
        .equip(main)
        .equip(off);
    scenario
        .probe("hero")
        .component::<nat20_core::components::items::equipment::loadout::Loadout>(|loadout| {
            assert!(
                loadout.weapon_in_hand(&MAIN).is_some(),
                "{main} in the main hand"
            );
            assert!(
                loadout.weapon_in_hand(&OFF).is_some(),
                "{off} in the off hand"
            );
        });
    scenario
}

fn attack_with(scenario: &mut Scenario, action: &str, slot: EquipmentSlot) {
    scenario
        .probe("hero")
        .act(action)
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(slot))
        .target_point([1.0, 0.0, 0.0])
        .perform();
}

/// The hands the extra attack is offered from (a Dagger's hand twice: struck or thrown)
fn light_hands(scenario: &Scenario) -> Vec<EquipmentSlot> {
    let mut hands: Vec<EquipmentSlot> =
        systems::actions::available_actions(&scenario.engine_state, scenario.entity("hero"))
            .get(&ActionId::new("nat20_core", LIGHT))
            .map(|uses| {
                uses.iter()
                    .filter_map(|(context, _)| context.equipped_slot().copied())
                    .collect()
            })
            .unwrap_or_default();
    hands.dedup();
    hands
}

#[test]
fn an_attack_with_a_light_weapon_leaves_one_bonus_action_attack_with_the_other() {
    let mut scenario = armed("item.shortsword", "item.shortsword");
    assert!(
        light_hands(&scenario).is_empty(),
        "no extra attack before the Attack action"
    );

    attack_with(&mut scenario, "action.melee_attack", MAIN);
    assert_eq!(
        light_hands(&scenario),
        vec![OFF],
        "only the other hand, once"
    );

    attack_with(&mut scenario, LIGHT, OFF);
    scenario
        .probe("hero")
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource("resource.light_attack.melee_off_hand", Operator::Equal(0));
    assert!(light_hands(&scenario).is_empty(), "one extra attack a turn");
}

#[test]
fn an_attack_from_the_off_hand_leaves_the_extra_attack_to_the_main_hand() {
    let mut scenario = armed("item.dagger", "item.shortsword");
    attack_with(&mut scenario, "action.melee_attack", OFF);
    assert_eq!(light_hands(&scenario), vec![MAIN]);
}

#[test]
fn the_extra_attack_needs_a_light_weapon_in_both_hands() {
    // The Longsword isn't Light: neither hand's attack leaves an extra attack
    for slot in [MAIN, OFF] {
        let mut scenario = armed("item.longsword", "item.dagger");
        attack_with(&mut scenario, "action.melee_attack", slot);
        assert!(light_hands(&scenario).is_empty(), "attack from {slot:?}");
    }
}

#[test]
fn an_unspent_extra_attack_lapses_at_the_next_turn() {
    let mut scenario = armed("item.shortsword", "item.shortsword");
    attack_with(&mut scenario, "action.melee_attack", MAIN);
    assert_eq!(light_hands(&scenario), vec![OFF]);
    scenario.probe("hero").end_turn();
    scenario
        .probe("hero")
        .assert_no_resource("resource.light_attack.melee_off_hand");
    assert!(light_hands(&scenario).is_empty());
}

#[test]
fn an_attack_of_extra_attack_leaves_the_extra_attack_too() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", "hero.fighter")
        .level(5)
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("hero")
        .unequip(&MAIN)
        .unequip(&OFF)
        .equip("item.shortsword")
        .equip("item.shortsword");
    attack_with(&mut scenario, "action.melee_attack", MAIN);
    attack_with(&mut scenario, LIGHT, OFF);
    // The second attack of the Attack action is Extra Attack's; the Bonus Action is spent
    attack_with(&mut scenario, "action.melee_attack", MAIN);
    scenario
        .probe("hero")
        .assert_resource("resource.extra_attack", Operator::Equal(0))
        .assert_resource("resource.bonus_action", Operator::Equal(0));
    assert!(light_hands(&scenario).is_empty());
}

fn set_score(scenario: &mut Scenario, ability: Ability, score: i32) {
    let hero = scenario.entity("hero");
    systems::helpers::get_component_mut::<AbilityScoreMap>(&mut scenario.engine_state.world, hero)
        .set(ability, AbilityScore::new(ability, score));
}

fn ability_modifier_of_extra_attack(scenario: &Scenario) -> Option<i32> {
    let roll = systems::light::damage_roll(
        &scenario.engine_state.world,
        scenario.entity("hero"),
        &ActionContext::melee_weapon(OFF),
    );
    roll.components[0]
        .modifiers()
        .evaluate()
        .iter()
        .find_map(|(source, value)| match source {
            ModifierSource::Ability(_) => Some(value.total()),
            _ => None,
        })
}

#[test]
fn the_extra_attack_adds_no_positive_ability_modifier_to_its_damage() {
    let mut scenario = armed("item.shortsword", "item.shortsword");
    set_score(&mut scenario, Ability::Strength, 16);
    set_score(&mut scenario, Ability::Dexterity, 10);
    assert_eq!(ability_modifier_of_extra_attack(&scenario), None);

    // A negative modifier stays
    set_score(&mut scenario, Ability::Strength, 8);
    set_score(&mut scenario, Ability::Dexterity, 8);
    assert_eq!(ability_modifier_of_extra_attack(&scenario), Some(-1));
}

#[test]
fn two_weapon_fighting_keeps_the_ability_modifier_on_the_extra_attack() {
    let mut scenario = armed("item.shortsword", "item.shortsword");
    set_score(&mut scenario, Ability::Strength, 16);
    set_score(&mut scenario, Ability::Dexterity, 10);
    scenario
        .probe("hero")
        .apply_effect("effect.fighting_style.two_weapon_fighting");
    assert_eq!(ability_modifier_of_extra_attack(&scenario), Some(3));
}

#[test]
fn the_fighter_and_the_paladin_may_take_two_weapon_fighting() {
    for class in ["fighter", "paladin"] {
        let path = format!(
            "{}/../assets/registries/classes/{class}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let file = std::fs::read_to_string(&path).unwrap();
        assert!(
            file.contains("\"nat20_core::feat.fighting_style.two_weapon_fighting\""),
            "{class}'s Fighting Style choice"
        );
    }
}

#[test]
fn a_monster_with_a_light_weapon_in_each_hand_does_only_what_its_stat_block_says() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("goblin", "monster.goblin_minion")
        .time_mode(TimeMode::TurnBased { encounter_id: None })
        .spawn();
    scenario
        .probe("goblin")
        .unequip(&MAIN)
        .unequip(&OFF)
        .equip("item.dagger")
        .equip("item.dagger");
    scenario
        .probe("goblin")
        .act("action.melee_attack")
        .context_filter(move |context, _| context == &ActionContext::melee_weapon(MAIN))
        .target_point([1.0, 0.0, 0.0])
        .perform();
    scenario
        .probe("goblin")
        .assert_no_resource("resource.light_attack.melee_off_hand");
}
