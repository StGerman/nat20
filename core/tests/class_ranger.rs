//! The Ranger, levels 1 to 4, with the Hunter (SRD 5.2.1): Spellcasting with
//! Hunter's Mark always prepared, Favored Enemy's free casts, Weapon Mastery,
//! Deft Explorer, the Fighting Style, Hunter's Lore and Colossus Slayer.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::{Ability, AbilityScoreMap},
        d20::{D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageComponent, DamageRollResult, DamageType},
        dice::{DiceSet, DieSize},
        id::{ClassId, EffectId, FeatId, SpellId},
        items::equipment::{slots::EquipmentSlot, weapon::WeaponKind},
        level_up::{ChoiceItem, LevelUpPrompt},
        modifier::{KeyedFlatModifiable, ModifierKindResult, ModifierMap, ModifierSource},
        proficiency::ProficiencyLevel,
        resource::ResourceAmountMap,
        skill::{Skill, SkillSet},
        spells::spellbook::{GrantedSpellSource, SpellSource, Spellbook},
    },
    engine::event::EventKind,
    systems::{
        self,
        level_up::{LevelUpDecision, LevelUpSession},
        time::RestKind,
    },
    test_utils::scenario::{Operator, Scenario},
};

const FAVORED_ENEMY: &str = "resource.ranger.favored_enemy";
const SLOT: &str = "resource.spell_slot";
const MARK: &str = "effect.spell.hunters_mark";
const COLOSSUS_SLAYER: &str = "effect.ranger.hunter.colossus_slayer";

/// A Ranger with her scimitar, a goblin in reach, on the Ranger's turn
fn hunt(level: u8) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("ranger", "hero.ranger")
        .level(level)
        .faction("faction.players")
        .spawn();
    scenario
        .probe("ranger")
        .equip("item.studded_leather_armor")
        .equip("item.scimitar");
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["ranger", "goblin"])
        .build();
    scenario
}

fn free(cost: &ResourceAmountMap) -> bool {
    cost.contains_key(&FAVORED_ENEMY.into())
}

/// Casts Hunter's Mark on `target`, with a Favored Enemy use or a slot
fn mark(scenario: &mut Scenario, target: &str, with_favored_enemy: bool) {
    scenario
        .probe("ranger")
        .act("action.hunters_mark")
        .context_filter(move |_, cost| free(cost) == with_favored_enemy)
        .target_entity(target)
        .perform();
}

fn strike(scenario: &mut Scenario, target: &str) {
    scenario
        .probe("ranger")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
            D20CheckOutcome::Success,
        )
        .act("action.melee_attack")
        .context_filter(|context, _| context.equipped_slot() == Some(&EquipmentSlot::MeleeMainHand))
        .target_entity(target)
        .perform();
}

/// The Ranger's damage rolls, each with what was added to it
fn damage_rolls(scenario: &Scenario) -> Vec<DamageRollResult> {
    scenario
        .event_filter()
        .actor("ranger")
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::DamageRollResolved { result, .. } => Some(result.clone()),
            _ => None,
        })
        .collect()
}

/// The dice `source` added to a damage roll
fn dice_from(roll: &DamageRollResult, source: &str) -> Option<DiceSet> {
    let source = ModifierSource::Effect(EffectId::from(source));
    roll.components.iter().find_map(|component| {
        component
            .result
            .iter()
            .find_map(|(from, value)| match value {
                ModifierKindResult::Dice(dice) if *from == source => Some(dice.dice()),
                _ => None,
            })
    })
}

fn mark_damage() -> DamageComponent {
    DamageComponent::new(
        ModifierMap::from(
            ModifierSource::Effect(EffectId::from(MARK)),
            DiceSet::new(1, DieSize::D6),
        ),
        DamageType::Force,
    )
}

#[test]
fn a_level_1_ranger_has_the_srd_numbers() {
    let mut scenario = hunt(1);
    // 10 + 1 (Constitution 13)
    assert_eq!(scenario.probe("ranger").max_hp(), 11);
    // Studded leather 12 + Dexterity 3 (15, and 2 from the default abilities)
    assert_eq!(scenario.probe("ranger").armor_class(), 15);
    scenario
        .probe("ranger")
        // Half a caster's level, rounded up
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2))
        .assert_resource(FAVORED_ENEMY, Operator::Equal(2))
        .assert_resource("resource.weapon_mastery", Operator::Equal(2))
        .assert_effect("effect.ranger.favored_enemy")
        .assert_no_effect("effect.ranger.deft_explorer")
        // Always prepared, though the build chose only Cure Wounds and Longstrider
        .assert_action_available("action.hunters_mark")
        .assert_action_available("action.cure_wounds")
        .assert_action_available("action.longstrider");
}

#[test]
fn hunters_mark_adds_1d6_force_to_the_rangers_hits_on_its_quarry() {
    let mut scenario = hunt(1);
    mark(&mut scenario, "goblin", false);
    scenario
        .probe("ranger")
        .assert_concentration(MARK)
        .assert_resource_tiered(SLOT, 1, Operator::Equal(1))
        .assert_resource(FAVORED_ENEMY, Operator::Equal(2));
    scenario.probe("goblin").assert_effect(MARK);
    let goblin = scenario.entity("goblin");
    let ranger = scenario.entity("ranger");
    let marked_by = systems::effects::effects(&scenario.engine_state.world, goblin)
        .values()
        .find(|instance| instance.effect_id == EffectId::from(MARK))
        .and_then(|instance| instance.applier(&scenario.engine_state.world));
    assert_eq!(
        marked_by,
        Some(ranger),
        "Hunter's Lore reads the mark's applier"
    );

    strike(&mut scenario, "goblin");
    scenario
        .event_filter()
        .actor("ranger")
        .damage_dealt("goblin", mark_damage())
        .assert_event_count(1);
}

#[test]
fn favored_enemy_casts_hunters_mark_twice_without_a_slot() {
    let mut scenario = hunt(1);
    mark(&mut scenario, "goblin", true);
    scenario
        .probe("ranger")
        .assert_concentration(MARK)
        .assert_resource(FAVORED_ENEMY, Operator::Equal(1))
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2));

    scenario.probe("ranger").end_turn();
    scenario.probe("goblin").end_turn();
    mark(&mut scenario, "goblin", true);
    scenario
        .probe("ranger")
        .assert_resource(FAVORED_ENEMY, Operator::Equal(0))
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2));
}

/// The free cast and the slot's are told apart by their place among the action's
/// contexts, so the free one is first however often they are asked for
#[test]
fn favored_enemys_cast_always_stands_before_the_slots() {
    let scenario = hunt(1);
    let ranger = scenario.entity("ranger");
    for _ in 0..40 {
        let actions = systems::actions::available_actions(&scenario.engine_state, ranger);
        let casts: Vec<bool> = actions[&"action.hunters_mark".into()]
            .iter()
            .map(|(_, cost)| free(cost))
            .collect();
        assert_eq!(casts, [true, false]);
    }
}

#[test]
fn favored_enemy_uses_return_on_a_long_rest() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("ranger", "hero.ranger")
        .level(1)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    mark(&mut scenario, "goblin", true);
    scenario
        .probe("ranger")
        .assert_resource(FAVORED_ENEMY, Operator::Equal(1))
        .rest(RestKind::Short)
        .assert_resource(FAVORED_ENEMY, Operator::Equal(1))
        .rest(RestKind::Long)
        .assert_resource(FAVORED_ENEMY, Operator::Equal(2));
}

#[test]
fn the_mark_moves_to_a_new_quarry_once_the_first_drops() {
    let mut scenario = hunt(1);
    mark(&mut scenario, "goblin", true);
    scenario
        .probe("ranger")
        .assert_no_effect("effect.spell.hunters_mark_move")
        .assert_no_action("action.hunters_mark_move");

    scenario.probe("goblin").kill();
    scenario
        .probe("ranger")
        .assert_effect("effect.spell.hunters_mark_move")
        .assert_has_action("action.hunters_mark_move");

    scenario
        .spawn_monster("goblin2", "monster.goblin_warrior")
        .position([2.0, 0.0, 0.0], false)
        .spawn();
    // The first cast spent this turn's Bonus Action
    scenario.probe("ranger").end_turn();
    scenario.probe("goblin2").end_turn();
    scenario
        .probe("ranger")
        .act("action.hunters_mark_move")
        .target_entity("goblin2")
        .perform();
    scenario.probe("goblin2").assert_effect(MARK);
    scenario
        .probe("ranger")
        .assert_concentration(MARK)
        .assert_no_effect("effect.spell.hunters_mark_move")
        // The move spends neither a use nor a slot
        .assert_resource(FAVORED_ENEMY, Operator::Equal(1))
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2));
}

#[test]
fn a_level_2_ranger_has_deft_explorer_and_a_fighting_style() {
    let mut scenario = hunt(2);
    // 11 + 6 + 1
    assert_eq!(scenario.probe("ranger").max_hp(), 18);
    scenario
        .probe("ranger")
        .assert_effect("effect.ranger.deft_explorer")
        .assert_effect("effect.fighting_style.archery")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2))
        .assert_action_available("action.detect_magic");
}

fn skill_level(scenario: &Scenario, skill: Skill) -> Option<ProficiencyLevel> {
    let ranger = scenario.entity("ranger");
    let skills = systems::helpers::get_component::<SkillSet>(&scenario.engine_state.world, ranger);
    skills.get(&skill).proficiency().map(|p| *p.level())
}

#[test]
fn deft_explorer_gives_expertise_in_one_skill() {
    let scenario = hunt(2);
    assert_eq!(
        skill_level(&scenario, Skill::Survival),
        Some(ProficiencyLevel::Expertise)
    );
    assert_eq!(
        skill_level(&scenario, Skill::Perception),
        Some(ProficiencyLevel::Proficient)
    );
}

#[test]
fn the_expertise_prompt_offers_only_the_rangers_skills() {
    let mut scenario = hunt(1);
    let ranger = scenario.entity("ranger");
    let mut session = LevelUpSession::new(&scenario.engine_state.world, ranger);
    session
        .advance(
            &mut scenario.engine_state,
            &LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::from("class.ranger"))),
        )
        .unwrap();
    let offered = session
        .pending_prompts()
        .iter()
        .find_map(|prompt| match prompt {
            LevelUpPrompt::SkillProficiency {
                skills,
                expertise: true,
                ..
            } => Some(skills.clone()),
            _ => None,
        })
        .expect("an Expertise prompt at level 2");
    // The Ranger's three and the Soldier's two
    assert_eq!(
        offered,
        [
            Skill::Athletics,
            Skill::Intimidation,
            Skill::Perception,
            Skill::Stealth,
            Skill::Survival
        ]
        .into()
    );

    // A skill she is not proficient in is refused
    let fighting_style = LevelUpDecision::single_choice_with_id(
        "choice.fighting_style",
        ChoiceItem::Feat("feat.fighting_style.archery".into()),
    );
    session
        .advance(&mut scenario.engine_state, &fighting_style)
        .unwrap();
    assert!(
        session
            .advance(
                &mut scenario.engine_state,
                &LevelUpDecision::SkillProficiency([Skill::Arcana].into()),
            )
            .is_err()
    );
    session
        .advance(
            &mut scenario.engine_state,
            &LevelUpDecision::SkillProficiency([Skill::Stealth].into()),
        )
        .unwrap();
    assert_eq!(
        skill_level(&scenario, Skill::Stealth),
        Some(ProficiencyLevel::Expertise)
    );
}

#[test]
fn druidic_warrior_teaches_two_druid_cantrips_cast_with_wisdom() {
    let mut scenario = hunt(1);
    let ranger = scenario.entity("ranger");
    let mut session = LevelUpSession::new(&scenario.engine_state.world, ranger);
    let druidic_warrior = FeatId::from("feat.fighting_style.druidic_warrior");
    for decision in [
        LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::from("class.ranger"))),
        LevelUpDecision::single_choice_with_id(
            "choice.fighting_style",
            ChoiceItem::Feat(druidic_warrior.clone()),
        ),
    ] {
        session
            .advance(&mut scenario.engine_state, &decision)
            .unwrap();
    }
    let cantrips = session
        .pending_prompts()
        .iter()
        .find_map(|prompt| match prompt {
            LevelUpPrompt::Choice(spec) if spec.id == "choice.druidic_warrior.cantrips" => {
                Some(spec.options.clone())
            }
            _ => None,
        })
        .expect("the cantrip choice");
    let pick = |spell: &str| {
        cantrips
            .iter()
            .find(|item| matches!(item, ChoiceItem::Spell(id, _) if id == &SpellId::from(spell)))
            .expect(spell)
            .clone()
    };
    session
        .advance(
            &mut scenario.engine_state,
            &LevelUpDecision::from_choice(
                "choice.druidic_warrior.cantrips",
                vec![pick("spell.guidance"), pick("spell.poison_spray")],
            ),
        )
        .unwrap();
    scenario
        .probe("ranger")
        .assert_action_available("action.guidance")
        .assert_action_available("action.poison_spray");

    // Wisdom, even when Charisma is her highest of the three
    systems::helpers::get_component_mut::<AbilityScoreMap>(
        &mut scenario.engine_state.world,
        ranger,
    )
    .add_modifier(
        &Ability::Charisma,
        ModifierSource::Custom("test".to_string()),
        10,
    );
    let source = SpellSource::Granted {
        source: GrantedSpellSource::Feat(druidic_warrior),
        level: 0,
    };
    let world = &scenario.engine_state.world;
    let spellbook = systems::helpers::get_component::<Spellbook>(world, ranger);
    assert_eq!(
        spellbook.casting_ability(world, ranger, &source),
        Some(Ability::Wisdom)
    );
}

#[test]
fn a_level_3_hunter_has_hunters_lore_and_her_prey() {
    let mut scenario = hunt(3);
    scenario
        .probe("ranger")
        .assert_effect("effect.ranger.hunter.hunters_lore")
        .assert_effect(COLOSSUS_SLAYER)
        .assert_resource_tiered(SLOT, 1, Operator::Equal(3))
        .assert_action_available("action.alarm");
}

#[test]
fn a_level_4_ranger_raises_dexterity() {
    let mut scenario = hunt(4);
    // Studded leather 12 + Dexterity 4 (17, and 2 from the improvement)
    assert_eq!(scenario.probe("ranger").armor_class(), 16);
    scenario
        .probe("ranger")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(3))
        .assert_resource(FAVORED_ENEMY, Operator::Equal(2))
        .assert_action_available("action.speak_with_animals");
}

#[test]
fn colossus_slayer_adds_1d8_to_a_hit_on_a_hurt_creature() {
    let mut scenario = hunt(3);
    // Unhurt: no extra die
    strike(&mut scenario, "goblin");
    let rolls = damage_rolls(&scenario);
    assert_eq!(rolls.len(), 1);
    assert_eq!(dice_from(&rolls[0], COLOSSUS_SLAYER), None);

    scenario.probe("ranger").end_turn();
    scenario.probe("goblin").end_turn();
    let goblin = scenario.entity("goblin");
    let _ = systems::health::heal_full(&mut scenario.engine_state.world, goblin);
    scenario.probe("goblin").damage(1, DamageType::Slashing);
    // Hurt: the hit takes the die
    strike(&mut scenario, "goblin");
    let rolls = damage_rolls(&scenario);
    assert_eq!(rolls.len(), 2);
    let slayer = rolls
        .iter()
        .filter_map(|roll| dice_from(roll, COLOSSUS_SLAYER))
        .collect::<Vec<_>>();
    assert_eq!(slayer, vec![DiceSet::new(1, DieSize::D8)]);
}

const HORDE_BREAKER: &str = "action.ranger.hunter.horde_breaker";

/// A level 3 Hunter with Horde Breaker, a goblin in reach, a second beside it and a third far off
fn horde(outcome: D20CheckOutcome) -> Scenario {
    let mut scenario = hunt(3);
    scenario
        .probe("ranger")
        .apply_effect("effect.ranger.hunter.horde_breaker");
    scenario
        .spawn_monster("beside", "monster.goblin_warrior")
        .position([1.0, 0.0, 1.0], false)
        .spawn();
    scenario
        .spawn_monster("far", "monster.goblin_warrior")
        .position([12.0, 0.0, 0.0], false)
        .spawn();
    scenario
        .probe("ranger")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
            outcome,
        )
        .act("action.melee_attack")
        .context_filter(|context, _| context.equipped_slot() == Some(&EquipmentSlot::MeleeMainHand))
        .target_entity("goblin")
        .perform();
    scenario
}

fn horde_breaker_attacks_on(scenario: &Scenario, target: &str) -> usize {
    let target = scenario.target(target);
    scenario
        .event_filter()
        .actor("ranger")
        .action_requested(HORDE_BREAKER)
        .filter()
        .into_iter()
        .filter(|event| match &event.kind {
            EventKind::ActionRequested { action } => action.targets == vec![target.clone()],
            _ => false,
        })
        .count()
}

#[test]
fn horde_breaker_attacks_the_creature_beside_the_first_once_a_turn() {
    let mut scenario = horde(D20CheckOutcome::Success);
    assert_eq!(horde_breaker_attacks_on(&scenario, "beside"), 1);
    assert_eq!(horde_breaker_attacks_on(&scenario, "far"), 0);
    assert_eq!(horde_breaker_attacks_on(&scenario, "goblin"), 0);

    // A second attack this turn breaks no horde
    let ranger = scenario.entity("ranger");
    if let Some(budget) = systems::helpers::get_component_mut::<
        nat20_core::components::resource::ResourceMap,
    >(&mut scenario.engine_state.world, ranger)
    .get_mut(&nat20_core::components::id::ResourceId::new(
        "nat20_core",
        "resource.action",
    )) {
        budget.recharge_full();
    }
    strike(&mut scenario, "goblin");
    assert_eq!(horde_breaker_attacks_on(&scenario, "beside"), 1);
}

#[test]
fn horde_breaker_follows_a_miss_too() {
    let scenario = horde(D20CheckOutcome::Failure);
    assert_eq!(horde_breaker_attacks_on(&scenario, "beside"), 1);
}

const CHANGE_PREY: &str = "resource.ranger.hunter.change_hunters_prey";

#[test]
fn a_hunter_changes_her_prey_out_of_a_fight_once_between_rests() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("ranger", "hero.ranger")
        .level(3)
        .spawn();
    scenario
        .probe("ranger")
        .assert_effect(COLOSSUS_SLAYER)
        .assert_resource(CHANGE_PREY, Operator::Equal(1))
        .assert_action_unavailable("action.ranger.hunter.take_colossus_slayer")
        .act("action.ranger.hunter.take_horde_breaker")
        .perform();
    scenario
        .probe("ranger")
        .assert_effect("effect.ranger.hunter.horde_breaker")
        .assert_no_effect(COLOSSUS_SLAYER)
        .assert_resource(CHANGE_PREY, Operator::Equal(0))
        .assert_action_unavailable("action.ranger.hunter.take_colossus_slayer")
        .rest(RestKind::Short)
        .assert_resource(CHANGE_PREY, Operator::Equal(1))
        .act("action.ranger.hunter.take_colossus_slayer")
        .perform();
    scenario
        .probe("ranger")
        .assert_effect(COLOSSUS_SLAYER)
        .assert_no_effect("effect.ranger.hunter.horde_breaker");
}

#[test]
fn a_hunter_keeps_her_prey_in_a_fight() {
    let mut scenario = hunt(3);
    scenario
        .probe("ranger")
        .assert_resource(CHANGE_PREY, Operator::Equal(1))
        .assert_action_unavailable("action.ranger.hunter.take_horde_breaker");
}
