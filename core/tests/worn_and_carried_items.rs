//! Magic items that work while worn, held or carried (SRD 5.2.1, Magic Items;
//! nat20-table's Things design, rules At1 and W1), each with its account in
//! `tests/data/items/`.

use nat20_core::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::action::AttackRollProvider as _,
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome},
        damage::{DamageResistances, DamageType, MitigationOperation},
        id::{EffectId, ItemId},
        items::inventory::InventoryItemIdentifier,
        modifier::{FlatModifiable as _, KeyedFlatModifiable as _, ModifierSource},
        saving_throw::SavingThrowKind,
        skill::Skill,
        spells::spellbook::Spellbook,
    },
    systems,
    test_utils::scenario::Scenario,
};

fn hero(class: &str) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("hero", &format!("hero.{class}"))
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([6.0, 0.0, 0.0], true)
        .spawn();
    scenario
}

fn effect(item: &str) -> ModifierSource {
    let id = format!("effect.item.{}", item.trim_start_matches("item."));
    ModifierSource::Effect(EffectId::from(id.as_str()))
}

/// Gives the item and puts it on: in its slot, or for a `carried` item just
/// into the pack
fn wear(scenario: &mut Scenario, item: &str) {
    scenario.probe("hero").give_item(item);
    let carried = matches!(
        nat20_core::registry::registry::ItemsRegistry::get(&ItemId::from(item)),
        Some(nat20_core::components::items::inventory::ItemInstance::Equipment(equipment))
            if equipment.kind == nat20_core::components::items::equipment::equipment::EquipmentKind::Carried
    );
    if carried {
        let hero = scenario.entity("hero");
        systems::attunement::sync_carried(&mut scenario.engine_state, hero);
    } else {
        scenario
            .probe("hero")
            .equip_from_inventory(InventoryItemIdentifier::id(ItemId::from(item)));
    }
}

fn attune(scenario: &mut Scenario, item: &str) {
    let hero = scenario.entity("hero");
    systems::attunement::attune(&mut scenario.engine_state, hero, &ItemId::from(item)).unwrap();
}

fn skill(skill: Skill) -> D20CheckKind {
    D20CheckKind::Skill(skill)
}

fn has_advantage(scenario: &mut Scenario, kind: D20CheckKind, item: &str) {
    scenario
        .probe("hero")
        .assert_d20_advantage(&kind, &effect(item), AdvantageType::Advantage);
}

fn no_advantage(scenario: &mut Scenario, kind: D20CheckKind, item: &str) {
    scenario
        .probe("hero")
        .assert_d20_no_advantage(&kind, &effect(item), AdvantageType::Advantage);
}

fn cold(scenario: &Scenario) -> Option<MitigationOperation> {
    systems::helpers::get_component::<DamageResistances>(
        &scenario.engine_state.world,
        scenario.entity("hero"),
    )
    .effective_resistance(DamageType::Cold)
    .map(|effect| effect.operation)
}

#[test]
fn boots_of_elvenkind_give_advantage_on_stealth_while_worn() {
    let mut scenario = hero("fighter");
    scenario.probe("hero").give_item("item.boots_of_elvenkind");
    no_advantage(
        &mut scenario,
        skill(Skill::Stealth),
        "item.boots_of_elvenkind",
    );
    scenario
        .probe("hero")
        .equip_from_inventory(InventoryItemIdentifier::id(ItemId::from(
            "item.boots_of_elvenkind",
        )));
    has_advantage(
        &mut scenario,
        skill(Skill::Stealth),
        "item.boots_of_elvenkind",
    );
}

#[test]
fn boots_of_the_winterlands_resist_cold_once_attuned() {
    // The fixture wizard is a red dragonborn, with no Cold Resistance of its own
    let mut scenario = hero("wizard");
    wear(&mut scenario, "item.boots_of_the_winterlands");
    assert_eq!(cold(&scenario), None);
    attune(&mut scenario, "item.boots_of_the_winterlands");
    assert_eq!(cold(&scenario), Some(MitigationOperation::Resistance));
}

#[test]
fn a_cloak_of_elvenkind_gives_advantage_on_stealth_once_attuned() {
    let mut scenario = hero("fighter");
    wear(&mut scenario, "item.cloak_of_elvenkind");
    no_advantage(
        &mut scenario,
        skill(Skill::Stealth),
        "item.cloak_of_elvenkind",
    );
    attune(&mut scenario, "item.cloak_of_elvenkind");
    has_advantage(
        &mut scenario,
        skill(Skill::Stealth),
        "item.cloak_of_elvenkind",
    );
}

#[test]
fn eyes_of_the_eagle_give_advantage_on_perception_while_carried() {
    let mut scenario = hero("fighter");
    no_advantage(
        &mut scenario,
        skill(Skill::Perception),
        "item.eyes_of_the_eagle",
    );
    wear(&mut scenario, "item.eyes_of_the_eagle");
    has_advantage(
        &mut scenario,
        skill(Skill::Perception),
        "item.eyes_of_the_eagle",
    );
}

#[test]
fn gloves_of_thievery_add_5_to_sleight_of_hand() {
    let mut scenario = hero("fighter");
    let hero = scenario.entity("hero");
    let before = systems::d20::template(
        &scenario.engine_state.world,
        hero,
        skill(Skill::SleightOfHand),
    )
    .roll_hooks(&scenario.engine_state, hero)
    .total_modifier();
    wear(&mut scenario, "item.gloves_of_thievery");
    let after = systems::d20::template(
        &scenario.engine_state.world,
        hero,
        skill(Skill::SleightOfHand),
    )
    .roll_hooks(&scenario.engine_state, hero)
    .total_modifier();
    assert_eq!(after, before + 5);
}

#[test]
fn a_necklace_of_adaptation_gives_advantage_on_saves_against_poison_once_attuned() {
    let mut scenario = hero("fighter");
    wear(&mut scenario, "item.necklace_of_adaptation");
    attune(&mut scenario, "item.necklace_of_adaptation");
    let hero = scenario.entity("hero");
    let save = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution));
    // Against Poisoned, the save has Advantage; against anything else, not
    let mut against_poison =
        systems::d20::template(&scenario.engine_state.world, hero, save.clone());
    against_poison.add_guards([EffectId::from("effect.condition.poisoned")]);
    against_poison.apply_pre_roll_hooks(&scenario.engine_state, hero);
    assert_eq!(
        against_poison
            .advantage_tracker()
            .summary()
            .get(&effect("item.necklace_of_adaptation")),
        Some(&AdvantageType::Advantage)
    );
    no_advantage(&mut scenario, save, "item.necklace_of_adaptation");
}

#[test]
fn a_sentinel_shield_gives_armor_and_advantage_on_initiative_and_perception() {
    let mut scenario = hero("fighter");
    let armor_class = scenario.probe("hero").armor_class();
    wear(&mut scenario, "item.sentinel_shield");
    assert_eq!(scenario.probe("hero").armor_class(), armor_class + 2);
    has_advantage(
        &mut scenario,
        skill(Skill::Initiative),
        "item.sentinel_shield",
    );
    has_advantage(
        &mut scenario,
        skill(Skill::Perception),
        "item.sentinel_shield",
    );
}

#[test]
fn a_wand_of_the_war_mage_adds_1_to_spell_attacks_for_an_attuned_spellcaster() {
    let mut scenario = hero("wizard");
    let wizard = scenario.entity("hero");
    let goblin = scenario.entity("goblin");
    let spell_attack = |scenario: &Scenario| {
        let world = &scenario.engine_state.world;
        let context = nat20_core::components::actions::action::ActionContext::spell(
            "spell.fire_bolt".into(),
            nat20_core::components::spells::spellbook::SpellSource::Class(
                systems::helpers::get_component::<Spellbook>(world, wizard)
                    .class_states()
                    .keys()
                    .next()
                    .unwrap()
                    .clone(),
            ),
            0,
        );
        let (_, mut check) = systems::helpers::get_component::<Spellbook>(world, wizard)
            .attack_roll(world, wizard, goblin, &context);
        check.set_forced_outcome(
            ModifierSource::Custom("test".into()),
            D20CheckOutcome::Success,
        );
        check
            .roll_hooks(&scenario.engine_state, wizard)
            .total_modifier()
    };
    let before = spell_attack(&scenario);
    wear(&mut scenario, "item.wand_of_the_war_mage_plus_1");
    assert_eq!(spell_attack(&scenario), before);
    attune(&mut scenario, "item.wand_of_the_war_mage_plus_1");
    assert_eq!(spell_attack(&scenario), before + 1);
}

#[test]
fn a_fighter_cannot_attune_to_a_wand_of_the_war_mage() {
    let mut scenario = hero("fighter");
    wear(&mut scenario, "item.wand_of_the_war_mage_plus_1");
    let hero = scenario.entity("hero");
    assert!(
        systems::attunement::attune(
            &mut scenario.engine_state,
            hero,
            &ItemId::from("item.wand_of_the_war_mage_plus_1")
        )
        .is_err()
    );
}

fn score(scenario: &Scenario, ability: Ability) -> (i32, i32) {
    let scores = systems::helpers::get_component::<AbilityScoreMap>(
        &scenario.engine_state.world,
        scenario.entity("hero"),
    );
    let score = scores.get(&ability);
    (score.total(), score.ability_modifier().total())
}

#[test]
fn gauntlets_of_ogre_power_make_strength_19_once_attuned() {
    let mut scenario = hero("wizard");
    let (strength, _) = score(&scenario, Ability::Strength);
    assert!(strength < 19);
    wear(&mut scenario, "item.gauntlets_of_ogre_power");
    assert_eq!(score(&scenario, Ability::Strength).0, strength);
    attune(&mut scenario, "item.gauntlets_of_ogre_power");
    assert_eq!(score(&scenario, Ability::Strength), (19, 4));
    // Taken off, the score is the wearer's own again
    scenario.probe("hero").unequip_to_inventory(
        &nat20_core::components::items::equipment::slots::EquipmentSlot::Gloves,
    );
    assert_eq!(score(&scenario, Ability::Strength).0, strength);
}

#[test]
fn a_headband_of_intellect_does_nothing_for_a_score_already_higher() {
    let mut scenario = hero("wizard");
    let hero = scenario.entity("hero");
    systems::helpers::get_component_mut::<AbilityScoreMap>(&mut scenario.engine_state.world, hero)
        .add_modifier(
            &Ability::Intelligence,
            ModifierSource::Custom("test".into()),
            20,
        );
    let before = score(&scenario, Ability::Intelligence);
    assert!(before.0 > 19);
    wear(&mut scenario, "item.headband_of_intellect");
    attune(&mut scenario, "item.headband_of_intellect");
    assert_eq!(score(&scenario, Ability::Intelligence), before);
}

#[test]
fn a_headband_of_intellect_makes_intelligence_19_once_attuned() {
    let mut scenario = hero("fighter");
    assert!(score(&scenario, Ability::Intelligence).0 < 19);
    wear(&mut scenario, "item.headband_of_intellect");
    attune(&mut scenario, "item.headband_of_intellect");
    assert_eq!(score(&scenario, Ability::Intelligence), (19, 4));
}
