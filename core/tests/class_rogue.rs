//! The Rogue, levels 1 to 4, with the Thief (SRD 5.2.1): Expertise, Sneak Attack, Weapon
//! Mastery, Cunning Action, Steady Aim and Fast Hands.

extern crate nat20_core;

use nat20_core::{
    components::{
        actions::action::ActionContext,
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageRollResult, DamageType},
        id::ItemId,
        items::{
            equipment::{
                slots::EquipmentSlot,
                weapon::{WeaponCategory, WeaponKind, WeaponProperties},
            },
            inventory::ItemInstance,
        },
        modifier::{ModifierKindResult, ModifierSource},
        proficiency::ProficiencyLevel,
        skill::{Skill, SkillSet},
    },
    engine::event::EventKind,
    registry::registry::{ActionsRegistry, ItemsRegistry},
    systems,
    test_utils::scenario::{Operator, Scenario},
};

const BONUS_ACTION: &str = "resource.bonus_action";
const ACTION: &str = "resource.action";
const WAND: &str = "item.wand_of_magic_missiles";
const SNEAK_ATTACK: &str = "effect.rogue.sneak_attack";
const STEADY_AIM: &str = "action.rogue.steady_aim";
const AIM: &str = "effect.rogue.steady_aim";
const MELEE: D20CheckKind = D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee));

/// A Rogue of `level` with an ogre before her and her friend the Fighter behind it, or far away
fn alley(level: u8, friend_beside_it: bool) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("rogue", "hero.rogue")
        .level(level)
        .faction("faction.players")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("ogre", "monster.ogre")
        .faction("faction.goblins")
        .position([2.0, 0.0, 0.0], true)
        .spawn();
    let friend = if friend_beside_it { 4.0 } else { -12.0 };
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(2)
        .faction("faction.players")
        .position([friend, 0.0, 0.0], true)
        .spawn();
    wield(&mut scenario, "item.shortsword");
    scenario
        .encounter()
        .initiative_order(vec!["rogue", "ogre", "fighter"])
        .build();
    scenario
}

/// Puts `weapon` alone in the Rogue's melee hands
fn wield(scenario: &mut Scenario, weapon: &str) {
    for hand in [EquipmentSlot::MeleeMainHand, EquipmentSlot::MeleeOffHand] {
        if scenario.probe("rogue").equipped_item(&hand).is_some() {
            scenario.probe("rogue").unequip(&hand);
        }
    }
    scenario.probe("rogue").equip(weapon);
}

/// The Rogue hits the ogre, with the d20 as `advantage` makes it
fn stab(scenario: &mut Scenario, advantage: Option<&str>) {
    if let Some(effect) = advantage {
        scenario.probe("rogue").apply_effect(effect);
    }
    scenario
        .probe("rogue")
        .d20_force_outcome(MELEE, D20CheckOutcome::Success)
        .act("action.melee_attack")
        .target_entity("ogre")
        .perform();
}

/// The Rogue's damage rolls, the oldest first
fn damage_rolls(scenario: &Scenario) -> Vec<DamageRollResult> {
    scenario
        .event_filter()
        .actor("rogue")
        .filter()
        .into_iter()
        .rev()
        .filter_map(|event| match &event.kind {
            EventKind::DamageRollResolved { result, .. } => Some(result.clone()),
            _ => None,
        })
        .collect()
}

/// How many d6 of Sneak Attack a damage roll carries, and of what type
fn sneak(roll: &DamageRollResult) -> Option<(u32, DamageType)> {
    let source = ModifierSource::Effect(SNEAK_ATTACK.into());
    roll.components.iter().find_map(|component| {
        component
            .result
            .iter()
            .find(|(from, _)| **from == source)
            .and_then(|(_, value)| match value {
                ModifierKindResult::Dice(dice) => {
                    Some((dice.dice().num_dice, component.damage_type))
                }
                _ => None,
            })
    })
}

#[test]
fn a_level_1_rogue_has_the_srd_numbers() {
    let scenario = {
        let mut scenario = alley(1, false);
        // 8 + 2 (Constitution 14); Leather Armor 11 + Dexterity 3 (17)
        assert_eq!(scenario.probe("rogue").max_hp(), 10);
        assert_eq!(scenario.probe("rogue").armor_class(), 14);
        scenario
    };
    let world = &scenario.engine_state.world;
    let rogue = scenario.entity("rogue");
    assert!(systems::tools::is_proficient(
        world,
        rogue,
        &ItemId::from("item.thieves_tools")
    ));
    let skills = systems::helpers::get_component::<SkillSet>(world, rogue);
    let level = |skill| skills.get(&skill).proficiency().map(|p| p.level().clone());
    assert_eq!(
        level(Skill::SleightOfHand),
        Some(ProficiencyLevel::Expertise)
    );
    assert_eq!(level(Skill::Perception), Some(ProficiencyLevel::Expertise));
    assert_eq!(level(Skill::Acrobatics), Some(ProficiencyLevel::Proficient));
}

#[test]
fn sneak_attack_with_advantage_needs_no_friend() {
    let mut scenario = alley(1, false);
    stab(&mut scenario, Some(AIM));
    assert_eq!(
        sneak(&damage_rolls(&scenario)[0]),
        Some((1, DamageType::Piercing))
    );
}

#[test]
fn sneak_attack_without_advantage_needs_a_friend_beside_the_target() {
    let mut scenario = alley(3, true);
    stab(&mut scenario, None);
    // 2d6 at level 3
    assert_eq!(
        sneak(&damage_rolls(&scenario)[0]),
        Some((2, DamageType::Piercing))
    );

    let mut scenario = alley(3, false);
    stab(&mut scenario, None);
    assert_eq!(sneak(&damage_rolls(&scenario)[0]), None);

    let mut scenario = alley(3, true);
    scenario
        .probe("fighter")
        .apply_effect("effect.condition.incapacitated");
    stab(&mut scenario, None);
    assert_eq!(sneak(&damage_rolls(&scenario)[0]), None);
}

#[test]
fn disadvantage_stops_sneak_attack() {
    let mut scenario = alley(1, true);
    stab(&mut scenario, Some("effect.condition.poisoned"));
    assert_eq!(sneak(&damage_rolls(&scenario)[0]), None);

    // With Advantage too, she has neither, and the friend is enough
    let mut scenario = alley(1, true);
    scenario
        .probe("rogue")
        .apply_effect("effect.condition.poisoned");
    stab(&mut scenario, Some(AIM));
    assert!(sneak(&damage_rolls(&scenario)[0]).is_some());
}

#[test]
fn sneak_attack_needs_a_finesse_or_ranged_weapon() {
    let mut scenario = alley(1, true);
    wield(&mut scenario, "item.club");
    stab(&mut scenario, None);
    assert_eq!(sneak(&damage_rolls(&scenario)[0]), None);
}

#[test]
fn sneak_attack_is_dealt_once_per_turn() {
    let mut scenario = alley(1, true);
    stab(&mut scenario, None);
    let rogue = scenario.entity("rogue");
    systems::resources::recharge(
        &mut scenario.engine_state.world,
        rogue,
        &nat20_core::components::resource::RechargeRule::Turn,
    );
    stab(&mut scenario, None);
    let dealt: Vec<bool> = damage_rolls(&scenario)
        .iter()
        .map(|roll| sneak(roll).is_some())
        .collect();
    assert_eq!(dealt, [true, false]);
}

#[test]
fn a_rogue_masters_only_kinds_she_is_proficient_with() {
    let mut scenario = alley(1, true);
    let mastered = |scenario: &Scenario| {
        systems::mastery::mastered(&scenario.engine_state.world, scenario.entity("rogue"))
    };
    wield(&mut scenario, "item.rapier");
    let kinds = mastered(&scenario);
    assert_eq!(kinds.len(), 2);
    assert!(kinds.contains(&ItemId::from("item.rapier")));
    wield(&mut scenario, "item.longsword");
    let kinds = mastered(&scenario);
    assert_eq!(kinds.len(), 2);
    assert!(!kinds.contains(&ItemId::from("item.longsword")));
}

#[test]
fn cunning_action_dashes_and_disengages_for_the_bonus_action() {
    for (action, effect) in [
        ("action.rogue.cunning_action_dash", "effect.dash"),
        ("action.rogue.cunning_action_disengage", "effect.disengage"),
    ] {
        let mut scenario = alley(2, true);
        scenario.probe("rogue").act(action).perform();
        scenario
            .probe("rogue")
            .assert_effect(effect)
            .assert_resource(BONUS_ACTION, Operator::Equal(0))
            .assert_resource(ACTION, Operator::Equal(1));
    }
    alley(1, true)
        .probe("rogue")
        .assert_no_action("action.rogue.cunning_action_dash");
}

#[test]
fn steady_aim_gives_advantage_once_and_holds_her_still() {
    let mut scenario = alley(3, false);
    scenario.probe("rogue").act(STEADY_AIM).perform();
    assert_eq!(scenario.probe("rogue").movement_speed().value, 0.0);
    stab(&mut scenario, None);
    assert!(sneak(&damage_rolls(&scenario)[0]).is_some());
    scenario.probe("rogue").assert_no_effect(AIM);
    scenario.probe("rogue").apply_effect("effect.dash");
    assert_eq!(scenario.probe("rogue").movement_speed().value, 0.0);
    scenario.probe("rogue").end_turn();
    assert!(scenario.probe("rogue").movement_speed().value > 0.0);
}

#[test]
fn an_aim_not_used_ends_with_the_turn() {
    let mut scenario = alley(3, false);
    scenario.probe("rogue").act(STEADY_AIM).perform();
    scenario.probe("rogue").end_turn();
    scenario.probe("rogue").assert_no_effect(AIM);
}

#[test]
fn steady_aim_is_refused_after_moving() {
    let mut scenario = alley(3, false);
    scenario.movement("rogue", [-2.0, 0.0, 0.0]);
    scenario
        .probe("rogue")
        .assert_action_unavailable(STEADY_AIM);
}

#[test]
fn fast_hands_uses_an_object_with_the_bonus_action_then_the_action() {
    let mut scenario = alley(3, true);
    let bead = ItemId::from("item.bead_of_tracking");
    scenario.probe("rogue").give_item(bead.clone());
    let rogue = scenario.entity("rogue");
    systems::attunement::attune(&mut scenario.engine_state, rogue, &bead).unwrap();
    for (bonus, action) in [(0, 1), (0, 0)] {
        scenario
            .probe("rogue")
            .act("action.item.place_bead_of_tracking")
            .target_entity("ogre")
            .perform();
        scenario
            .probe("rogue")
            .assert_resource(BONUS_ACTION, Operator::Equal(bonus))
            .assert_resource(ACTION, Operator::Equal(action));
    }
}

/// "take the Magic action to use a magic item that requires that action"
#[test]
fn fast_hands_casts_from_a_wand_with_the_bonus_action() {
    for (level, bonus, action) in [(3, 0, 1), (2, 1, 0)] {
        let mut scenario = alley(level, true);
        scenario.probe("rogue").give_item(WAND);
        scenario
            .probe("rogue")
            .act("action.magic_missile")
            .context_spell_level(1)
            .target_entities(vec!["ogre"; 3])
            .perform();
        scenario
            .probe("rogue")
            .assert_resource(BONUS_ACTION, Operator::Equal(bonus))
            .assert_resource(ACTION, Operator::Equal(action));
    }
}

#[test]
fn fast_hands_leaves_what_replaces_an_attack_to_the_action() {
    let scenario = alley(3, true);
    let rogue = scenario.entity("rogue");
    let mut checked = 0;
    for id in ActionsRegistry::keys() {
        let action = ActionsRegistry::get(id).unwrap();
        let replaces_an_attack = action
            .description
            .starts_with("When you take the Attack action");
        if !replaces_an_attack || !id.id().starts_with("action.item.") {
            continue;
        }
        let mut cost = action.resource_cost.clone();
        for effect in systems::effects::effects(&scenario.engine_state.world, rogue).values() {
            if let Some(hook) = &effect.effect().on_resource_cost {
                hook(
                    &scenario.engine_state,
                    rogue,
                    id,
                    &ActionContext::default(),
                    &mut cost,
                );
            }
        }
        assert!(cost.contains_key(&ACTION.into()), "{id}");
        checked += 1;
    }
    assert!(checked >= 5, "{checked}");
}

#[test]
fn a_rogue_is_trained_in_every_martial_weapon_that_is_finesse_or_light() {
    let scenario = alley(1, true);
    let rogue = scenario.entity("rogue");
    let mut trained = 0;
    for id in ItemsRegistry::keys() {
        let Some(ItemInstance::Weapon(weapon)) = ItemsRegistry::get(id) else {
            continue;
        };
        // Upstream's test weapon and the monsters' own are not on the equipment list
        let unlisted = ["item.admin_dagger", "item.spy_", "item.cultist_fanatic_"]
            .iter()
            .any(|prefix| id.id().starts_with(prefix));
        if unlisted || *weapon.category() != WeaponCategory::Martial {
            continue;
        }
        let fits = weapon.has_property(&WeaponProperties::Finesse)
            || weapon.has_property(&WeaponProperties::Light);
        let proficient =
            systems::loadout::weapon_proficiency(&scenario.engine_state.world, rogue, weapon)
                .is_some();
        assert_eq!(proficient, fits, "{id}");
        trained += usize::from(fits);
    }
    assert!(trained >= 5, "{trained}");
}
