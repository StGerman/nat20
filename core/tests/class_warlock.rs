use std::collections::BTreeSet;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{AdvantageType, D20Check, D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageComponent, DamageType},
        dice::{DiceSet, DieSize},
        health::hit_points::HitPoints,
        id::{ActionId, ClassId, EffectId, FeatId, ItemId, ResourceId, SpellId},
        items::{
            equipment::{slots::EquipmentSlot, weapon::WeaponKind},
            inventory::Inventory,
        },
        level_up::{ChoiceItem, LevelUpPrompt},
        modifier::{Modifiable, ModifierMap, ModifierSource},
        proficiency::ProficiencyLevel,
        resource::{ResourceAmount, ResourceMap},
        saving_throw::SavingThrowKind,
        skill::Skill,
        spells::spellbook::{GrantedSpellSource, SpellSource, Spellbook},
        vision::LightLevel,
    },
    registry::registry::{FeatsRegistry, SpellsRegistry},
    systems::{
        self,
        level_up::{LevelUpDecision, LevelUpSession},
        time::RestKind,
    },
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;
use uom::si::{
    f32::Length,
    length::{foot, meter},
};

#[rstest]
#[case(1, 1)]
#[case(5, 2)]
// #[case(11, 3)] TODO: Warlock can't get to level 11 yet :^)
fn warlock_eldritch_blast(#[case] warlock_level: u8, #[case] expected_beams: u8) {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("warlock", "hero.warlock")
        .level(warlock_level)
        .spawn();
    // Spawn someone who doesn't get one shot
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([1.0, 0.0, 0.0], false)
        .spawn();

    scenario
        .probe("warlock")
        // Force Eldritch Blast to hit
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Spell),
            D20CheckOutcome::Success,
        )
        .act("action.eldritch_blast")
        .target_entities(vec!["fighter"; expected_beams as usize])
        .perform();

    scenario
        .event_filter()
        .actor("warlock")
        .damage_roll(DamageComponent::new(
            ModifierMap::from(ModifierSource::Base, DiceSet::new(1, DieSize::D10)),
            DamageType::Force,
        ))
        .assert_event_count(expected_beams as usize);
}

#[test]
fn warlock_hellish_rebuke() {
    let mut scenario = Scenario::new();
    // Level 3 is just to make sure he has enough HP to survive the attack and react
    scenario
        .spawn_hero("warlock", "hero.warlock")
        .level(3)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], false)
        .spawn();

    scenario
        .probe("goblin")
        // Make sure the goblin hits so we trigger the reaction
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
            D20CheckOutcome::CriticalSuccess,
        )
        .act("action.melee_attack")
        .target_entity("warlock")
        .perform();

    scenario
        .probe("warlock")
        .react()
        .option_id("action.hellish_rebuke")
        .perform();

    scenario
        .event_filter()
        .actor("warlock")
        .damage_roll(DamageComponent::new(
            // At level 3 the warlock has level 2 spell slots, so base 2d10
            // plus 1d10 for the spell slot level, for a total of 3d10
            ModifierMap::from(ModifierSource::Base, DiceSet::new(3, DieSize::D10)),
            DamageType::Fire,
        ))
        .assert_event();
}

#[rstest]
#[case("variant.hex.strength", "effect.spell.hex.strength", &[Skill::Athletics])]
#[case(
    "variant.hex.dexterity",
    "effect.spell.hex.dexterity",
    &[Skill::Acrobatics, Skill::SleightOfHand, Skill::Stealth,  Skill::Initiative]
)]
// TODO: What to do with constitution? It's not really associated with a skill
#[case("variant.hex.constitution", "effect.spell.hex.constitution", &[])]
#[case(
    "variant.hex.intelligence",
    "effect.spell.hex.intelligence",
    &[Skill::Arcana, Skill::History, Skill::Investigation, Skill::Nature, Skill::Religion]
)]
#[case("variant.hex.wisdom", "effect.spell.hex.wisdom", &[Skill::AnimalHandling, Skill::Insight, Skill::Medicine, Skill::Perception, Skill::Survival])]
#[case("variant.hex.charisma", "effect.spell.hex.charisma", &[Skill::Deception, Skill::Intimidation, Skill::Performance, Skill::Persuasion])]
fn warlock_hex_disadvantage(
    #[case] hex_variant_id: &str,
    #[case] effect_id: &str,
    #[case] skills: &[Skill],
) {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("warlock", "hero.warlock")
        .level(2)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], false)
        .spawn();

    scenario
        .probe("warlock")
        .assert_no_concentration()
        .act("action.hex")
        .variant(hex_variant_id)
        .target_entity("goblin")
        .perform();

    scenario.probe("warlock").assert_concentration(effect_id);

    scenario.probe("goblin").assert_effect(effect_id);

    for skill in skills {
        scenario
            .probe("goblin")
            .assert_effect(effect_id)
            .assert_d20_advantage(
                &D20CheckKind::Skill(*skill),
                &ModifierSource::Effect(effect_id.into()),
                AdvantageType::Disadvantage,
            );
    }
}

#[test]
fn warlock_hex_damage() {
    let mut scenario = Scenario::new();
    // Level 5 so we get two beams on Eldritch Blast
    scenario
        .spawn_hero("warlock", "hero.warlock")
        .level(5)
        .spawn();
    // Spawn someone who doesn't get one shot
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([1.0, 0.0, 0.0], false)
        .spawn();

    scenario
        .probe("warlock")
        .act("action.hex")
        .variant("variant.hex.strength")
        .target_entity("fighter")
        .perform();

    scenario
        .probe("warlock")
        // Force Eldritch Blast to hit so we can see the damage from Hex
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Spell),
            D20CheckOutcome::Success,
        )
        .act("action.eldritch_blast")
        .target_entities(vec!["fighter"; 2])
        .perform();

    scenario
        .event_filter()
        .actor("warlock")
        .damage_roll(DamageComponent::new(
            ModifierMap::from(ModifierSource::Base, DiceSet::new(1, DieSize::D10)),
            DamageType::Force,
        ))
        .assert_event_count(2);

    // Hex damage isn't rolled separately, but rather applied to the Eldritch Blast
    // damage roll when the target takes damage, so we check for it in the action result
    scenario
        .event_filter()
        .actor("warlock")
        .damage_dealt(
            "fighter",
            DamageComponent::new(
                ModifierMap::from(
                    ModifierSource::Effect(EffectId::new("nat20_core", "effect.spell.hex")),
                    DiceSet::new(1, DieSize::D6),
                ),
                DamageType::Necrotic,
            ),
        )
        .assert_event_count(2);
}

#[test]
fn warlock_hex_reapply_on_kill() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("warlock", "hero.warlock")
        .level(5)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([1.0, 0.0, 0.0], false)
        .spawn();

    // Force goblin to be killed by the Eldritch Blast so we can test the reapplication of Hex
    scenario.probe("goblin").damage(9, DamageType::default());

    scenario
        .probe("warlock")
        .assert_no_concentration()
        .act("action.hex")
        .variant("variant.hex.strength")
        .target_entity("goblin")
        .perform();

    scenario
        .probe("warlock")
        .assert_concentration("effect.spell.hex.strength");

    // Kill the goblin to trigger the reapplication of Hex
    scenario
        .probe("warlock")
        // Force Eldritch Blast to hit so we can kill the goblin
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Spell),
            D20CheckOutcome::CriticalSuccess,
        )
        .act("action.eldritch_blast")
        .target_entities(vec!["goblin"; 2])
        .perform();

    scenario
        .probe("warlock")
        .assert_effect("effect.spell.hex_reapply")
        .assert_has_action("action.hex_reapply");

    // Start a new turn to recharge the bonus action for Hex reapplication
    scenario.probe("warlock").end_turn();

    // Spawn a new goblin to reapply Hex to
    scenario
        .spawn_monster("goblin2", "monster.goblin_warrior")
        .position([2.0, 0.0, 0.0], false)
        .spawn();

    scenario
        .probe("warlock")
        .assert_action_available("action.hex_reapply")
        .act("action.hex_reapply")
        .variant("variant.hex.strength")
        .target_entity("goblin2")
        .perform();

    // Hex reapply effect consumes itself
    scenario
        .probe("warlock")
        .assert_concentration("effect.spell.hex.strength")
        .assert_no_effect("effect.spell.hex_reapply")
        .assert_no_action("action.hex_reapply");
}

// -- Magical Cunning and the Fiend Patron --

const PACT: &str = "resource.warlock.pact_magic_spell_slot";
const CUNNING: &str = "action.warlock.magical_cunning";
const BLESSING: &str = "effect.warlock.fiend.dark_ones_blessing";

/// A Warlock of `level` on the players' side, a goblin warrior `metres` east of her
fn warlock_and_goblin(level: u8, metres: f32) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("warlock", "hero.warlock")
        .level(level)
        .faction("faction.players")
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([metres, 0.0, 0.0], false)
        .spawn();
    scenario
}

fn temporary_hit_points(scenario: &Scenario, handle: &str) -> u32 {
    let world = &scenario.engine_state.world;
    systems::helpers::get_component::<HitPoints>(world, scenario.entity(handle))
        .temp()
        .map_or(0, |temp| temp.amount())
}

fn spend_pact_slots(scenario: &mut Scenario, tier: u8, amount: u8) {
    let warlock = scenario.entity("warlock");
    systems::helpers::get_component_mut::<ResourceMap>(&mut scenario.engine_state.world, warlock)
        .spend(
            &ResourceId::new("nat20_core", PACT),
            &ResourceAmount::Tiered { tier, amount },
        )
        .unwrap();
}

#[test]
fn magical_cunning_regains_half_the_pact_slots_once_a_long_rest() {
    let mut scenario = warlock_and_goblin(2, 9.0);
    scenario
        .probe("warlock")
        .assert_resource_tiered(PACT, 1, Operator::Equal(2))
        // Nothing spent, nothing to regain
        .assert_action_unavailable(CUNNING);

    spend_pact_slots(&mut scenario, 1, 2);
    scenario.probe("warlock").act(CUNNING).perform();
    // Half of 2, rounded up
    scenario
        .probe("warlock")
        .assert_resource_tiered(PACT, 1, Operator::Equal(1))
        .assert_resource("resource.warlock.magical_cunning", Operator::Equal(0))
        .assert_action_unavailable(CUNNING)
        .rest(RestKind::Short)
        .assert_resource_tiered(PACT, 1, Operator::Equal(2))
        .assert_resource("resource.warlock.magical_cunning", Operator::Equal(0))
        .rest(RestKind::Long)
        .assert_resource("resource.warlock.magical_cunning", Operator::Equal(1));
}

#[test]
fn magical_cunning_regains_the_slots_of_her_level_and_never_in_a_fight() {
    let mut scenario = warlock_and_goblin(3, 9.0);
    // At level 3 her two slots are level 2
    spend_pact_slots(&mut scenario, 2, 1);
    scenario
        .encounter()
        .initiative_order(vec!["warlock", "goblin"])
        .build();
    // The rite takes a minute
    scenario.probe("warlock").assert_action_unavailable(CUNNING);

    let mut scenario = warlock_and_goblin(3, 9.0);
    spend_pact_slots(&mut scenario, 2, 1);
    scenario.probe("warlock").act(CUNNING).perform();
    scenario
        .probe("warlock")
        .assert_resource_tiered(PACT, 2, Operator::Equal(2));
}

#[test]
fn a_level_3_fiend_warlock_has_the_blessing_and_her_patrons_spells() {
    let mut scenario = warlock_and_goblin(3, 9.0);
    scenario
        .probe("warlock")
        .assert_effect(BLESSING)
        // Always prepared, though not on the Warlock list
        .assert_action_available("action.burning_hands")
        .assert_action_available("action.command")
        .assert_action_available("action.scorching_ray")
        .assert_action_available("action.suggestion");

    let mut scenario = warlock_and_goblin(2, 9.0);
    scenario.probe("warlock").assert_no_effect(BLESSING);
}

#[test]
fn dark_ones_blessing_when_she_drops_an_enemy_far_off() {
    let mut scenario = warlock_and_goblin(3, 9.0);
    let hp = scenario.probe("goblin").hp();
    scenario.probe("goblin").damage(hp - 1, DamageType::Fire);
    assert_eq!(temporary_hit_points(&scenario, "warlock"), 0);

    scenario
        .probe("warlock")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Spell),
            D20CheckOutcome::Success,
        )
        .act("action.eldritch_blast")
        .target_entity("goblin")
        .perform();
    assert_eq!(scenario.probe("goblin").hp(), 0);
    // Charisma 3 + Warlock level 3
    assert_eq!(temporary_hit_points(&scenario, "warlock"), 6);
}

#[test]
fn dark_ones_blessing_when_another_drops_an_enemy_within_10_feet() {
    // About 6 feet off
    let mut scenario = warlock_and_goblin(3, 2.0);
    scenario.probe("goblin").kill();
    assert_eq!(temporary_hit_points(&scenario, "warlock"), 6);

    // 30 feet off, someone else's kill is not hers
    let mut scenario = warlock_and_goblin(3, 9.0);
    scenario.probe("goblin").kill();
    assert_eq!(temporary_hit_points(&scenario, "warlock"), 0);
}

#[test]
fn dark_ones_blessing_never_from_a_friend_dropped_beside_her() {
    let mut scenario = warlock_and_goblin(3, 9.0);
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(1)
        .faction("faction.players")
        .position([1.0, 0.0, 0.0], false)
        .spawn();
    scenario.probe("fighter").kill();
    assert_eq!(temporary_hit_points(&scenario, "warlock"), 0);
}

// -- Eldritch Invocations --

const INVOCATIONS: &str = "choice.warlock.eldritch_invocations";

fn invocation(name: &str) -> String {
    format!("effect.warlock.invocation.{name}")
}

/// The invocations a level-up of the `warlock` offers once her class is chosen, by their names
/// after `feat.warlock.invocation.`
fn offered(scenario: &mut Scenario, choice: &str) -> Vec<String> {
    let warlock = scenario.entity("warlock");
    let mut session = LevelUpSession::new(&scenario.engine_state.world, warlock);
    session
        .advance(
            &mut scenario.engine_state,
            &LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                "nat20_core",
                "class.warlock",
            ))),
        )
        .unwrap();
    pending_feats(&session, choice)
}

fn pending_feats(session: &LevelUpSession, choice: &str) -> Vec<String> {
    session
        .pending_prompts()
        .iter()
        .find_map(|prompt| match prompt {
            LevelUpPrompt::Choice(spec) if spec.id == choice => Some(spec),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {choice} pending"))
        .options
        .iter()
        .map(|item| match item {
            ChoiceItem::Feat(id) => id
                .id()
                .trim_start_matches("feat.warlock.invocation.")
                .to_string(),
            other => panic!("not a feat: {other:?}"),
        })
        .collect()
}

#[test]
fn a_warlock_has_one_invocation_at_level_1_and_three_at_level_2() {
    let mut scenario = warlock_and_goblin(1, 9.0);
    scenario
        .probe("warlock")
        .assert_effect(invocation("eldritch_mind").as_str())
        .assert_no_effect(invocation("devils_sight").as_str());

    let mut scenario = warlock_and_goblin(2, 9.0);
    scenario
        .probe("warlock")
        .assert_effect(invocation("eldritch_mind").as_str())
        .assert_effect(invocation("devils_sight").as_str())
        .assert_effect(invocation("fiendish_vigor").as_str());
}

#[test]
fn a_level_up_offers_only_the_invocations_she_qualifies_for() {
    // Level 1 to 2: she knows Eldritch Blast and Poison Spray, not Chill Touch, and holds
    // Eldritch Mind
    let mut scenario = warlock_and_goblin(1, 9.0);
    let options = offered(&mut scenario, INVOCATIONS);
    for name in [
        "agonizing_blast.eldritch_blast",
        "agonizing_blast.poison_spray",
        "devils_sight",
        "eldritch_spear.eldritch_blast",
        "eldritch_spear.poison_spray",
        "fiendish_vigor",
        "lessons_of_the_first_ones",
        "mask_of_many_faces",
        "misty_visions",
        "repelling_blast.eldritch_blast",
        "repelling_blast.poison_spray",
    ] {
        assert!(options.contains(&name.to_string()), "{name}: {options:?}");
    }
    for name in [
        "agonizing_blast.chill_touch",
        "repelling_blast.chill_touch",
        "eldritch_mind",
    ] {
        assert!(!options.contains(&name.to_string()), "{name}: {options:?}");
    }

    // At level 1 an invocation of level 2 is not hers to take
    let scenario = warlock_and_goblin(1, 9.0);
    let feat = |name: &str| {
        FeatsRegistry::get(&FeatId::new(
            "nat20_core",
            format!("feat.warlock.invocation.{name}"),
        ))
        .unwrap()
    };
    let world = &scenario.engine_state.world;
    let hero = scenario.entity("warlock");
    assert!(!feat("agonizing_blast.eldritch_blast").meets_prerequisite(world, hero));
    assert!(!feat("devils_sight").meets_prerequisite(world, hero));
    assert!(feat("eldritch_mind").meets_prerequisite(world, hero));
}

#[test]
fn lessons_of_the_first_ones_offers_an_origin_feat_she_lacks() {
    let mut scenario = warlock_and_goblin(1, 9.0);
    let warlock = scenario.entity("warlock");
    let mut session = LevelUpSession::new(&scenario.engine_state.world, warlock);
    for decision in [
        LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
            "nat20_core",
            "class.warlock",
        ))),
        LevelUpDecision::from_choice(
            INVOCATIONS,
            ["lessons_of_the_first_ones", "devils_sight"]
                .iter()
                .map(|name| {
                    ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        format!("feat.warlock.invocation.{name}"),
                    ))
                })
                .collect(),
        ),
    ] {
        session
            .advance(&mut scenario.engine_state, &decision)
            .unwrap();
    }
    let options: Vec<String> = session
        .pending_prompts()
        .iter()
        .find_map(|prompt| match prompt {
            LevelUpPrompt::Choice(spec)
                if spec.id == "choice.warlock.lessons_of_the_first_ones" =>
            {
                Some(spec)
            }
            _ => None,
        })
        .expect("the Origin feat is asked")
        .options
        .iter()
        .map(|item| match item {
            ChoiceItem::Feat(id) => id.id().to_string(),
            other => panic!("not a feat: {other:?}"),
        })
        .collect();
    // Her Acolyte's Magic Initiate is hers already
    assert!(options.contains(&"feat.alert".to_string()), "{options:?}");
    assert!(
        !options.contains(&"feat.magic_initiate.cleric".to_string()),
        "{options:?}"
    );
}

#[test]
fn agonizing_blast_adds_charisma_to_the_cantrips_damage() {
    let mut scenario = warlock_and_goblin(2, 9.0);
    scenario
        .probe("warlock")
        .apply_effect(invocation("agonizing_blast.eldritch_blast").as_str());
    scenario
        .probe("warlock")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Spell),
            D20CheckOutcome::Success,
        )
        .act("action.eldritch_blast")
        .target_entity("goblin")
        .perform();
    scenario
        .event_filter()
        .actor("warlock")
        .damage_roll(DamageComponent::new(
            ModifierMap::from(
                ModifierSource::Effect(EffectId::new(
                    "nat20_core",
                    invocation("agonizing_blast.eldritch_blast"),
                )),
                3,
            ),
            DamageType::Force,
        ))
        .assert_event_count(1);
}

#[test]
fn eldritch_spear_carries_the_cantrip_30_feet_a_warlock_level_farther() {
    // 50 metres, about 164 feet: past Eldritch Blast's 120, within 120 + 60
    let mut scenario = warlock_and_goblin(2, 50.0);
    let goblin = scenario.target("goblin");
    assert!(
        scenario
            .probe("warlock")
            .usable_on("action.eldritch_blast", goblin.clone())
            .is_err()
    );
    scenario
        .probe("warlock")
        .apply_effect(invocation("eldritch_spear.eldritch_blast").as_str());
    assert!(
        scenario
            .probe("warlock")
            .usable_on("action.eldritch_blast", goblin.clone())
            .is_ok()
    );
    // Poison Spray's Spear is another invocation
    assert!(
        scenario
            .probe("warlock")
            .usable_on("action.poison_spray", goblin)
            .is_err()
    );
}

#[test]
fn repelling_blast_pushes_a_creature_hit_10_feet_away() {
    // Where the ogre stands after the Warlock's hit, with the invocation or without
    let after_hit = |repelling: bool| {
        let mut scenario = Scenario::new();
        scenario
            .spawn_hero("warlock", "hero.warlock")
            .level(2)
            .faction("faction.players")
            .spawn();
        // Large, and with Hit Points to take the blast
        scenario
            .spawn_monster("ogre", "monster.ogre")
            .position([3.0, 0.0, 0.0], false)
            .spawn();
        if repelling {
            scenario
                .probe("warlock")
                .apply_effect(invocation("repelling_blast.eldritch_blast").as_str());
        }
        let start = scenario.probe("ogre").position();
        scenario
            .probe("warlock")
            .d20_force_outcome(
                D20CheckKind::AttackRoll(AttackSource::Spell),
                D20CheckOutcome::Success,
            )
            .act("action.eldritch_blast")
            .target_entity("ogre")
            .perform();
        (scenario, start)
    };
    let (mut scenario, start) = after_hit(false);
    scenario
        .probe("ogre")
        .assert_position(start, Length::new::<foot>(0.1));
    let (mut scenario, start) = after_hit(true);
    let end = start + parry3d::na::Vector3::x() * Length::new::<foot>(10.0).get::<meter>();
    scenario
        .probe("ogre")
        .assert_position(end, Length::new::<foot>(0.1));
}

#[test]
fn eldritch_mind_gives_advantage_on_the_save_to_keep_concentration() {
    let mut scenario = warlock_and_goblin(2, 9.0);
    scenario
        .probe("warlock")
        .act("action.hex")
        .variant("variant.hex.strength")
        .target_entity("goblin")
        .perform();
    scenario.probe("warlock").damage(2, DamageType::Fire);
    scenario
        .event_filter()
        .actor("warlock")
        .d20_advantage(
            D20CheckKind::SavingThrow(SavingThrowKind::Concentration),
            ModifierSource::Effect(EffectId::new("nat20_core", invocation("eldritch_mind"))),
            AdvantageType::Advantage,
        )
        .assert_event_count(1);
}

#[test]
fn devils_sight_sees_in_darkness_within_120_feet() {
    let sees = |level: u8, metres: f32| {
        let mut scenario = warlock_and_goblin(level, metres);
        scenario.engine_state.ambient_light = LightLevel::Darkness;
        let (warlock, goblin) = (scenario.entity("warlock"), scenario.entity("goblin"));
        systems::vision::can_see(&scenario.engine_state, warlock, goblin)
    };
    // About 82 feet off: past her Dragonborn Darkvision's 60, within Devil's Sight's 120
    assert!(sees(2, 25.0));
    assert!(!sees(1, 25.0));
    // About 164 feet off, past both
    assert!(!sees(2, 50.0));
}

#[test]
fn fiendish_vigor_casts_false_life_at_its_highest_without_a_slot() {
    let mut scenario = warlock_and_goblin(2, 9.0);
    scenario
        .probe("warlock")
        .act("action.fiendish_vigor")
        .perform();
    assert_eq!(temporary_hit_points(&scenario, "warlock"), 12);
    scenario
        .probe("warlock")
        .assert_resource_tiered(PACT, 1, Operator::Equal(2));
}

#[rstest]
#[case("mask_of_many_faces", "disguise_self")]
#[case("misty_visions", "silent_image")]
fn an_illusion_invocation_casts_its_spell_without_a_slot(#[case] name: &str, #[case] spell: &str) {
    let mut scenario = warlock_and_goblin(2, 9.0);
    let action = format!("action.{spell}");
    scenario
        .probe("warlock")
        .assert_no_action(action.as_str())
        .apply_effect(invocation(name).as_str())
        .act(action.as_str())
        .perform();
    scenario
        .probe("warlock")
        .assert_effect(format!("effect.spell.{spell}").as_str())
        .assert_resource_tiered(PACT, 1, Operator::Equal(2));
}

const TOME: &str = "nat20_core::feat.warlock.invocation.pact_of_the_tome";

fn spell_choice(choice: &str, spells: &[&str], level: u8) -> LevelUpDecision {
    LevelUpDecision::from_choice(
        choice,
        spells
            .iter()
            .map(|spell| {
                ChoiceItem::Spell(
                    SpellId::new("nat20_core", *spell),
                    SpellSource::Granted {
                        source: GrantedSpellSource::Feat(TOME.parse().unwrap()),
                        level,
                    },
                )
            })
            .collect(),
    )
}

#[test]
fn pact_of_the_tome_prepares_its_cantrips_and_rituals_cast_only_with_a_slot() {
    let mut scenario = warlock_and_goblin(1, 9.0);
    let warlock = scenario.entity("warlock");
    let mut session = LevelUpSession::new(&scenario.engine_state.world, warlock);
    for decision in [
        LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
            "nat20_core",
            "class.warlock",
        ))),
        LevelUpDecision::from_choice(
            INVOCATIONS,
            vec![
                ChoiceItem::Feat(TOME.parse().unwrap()),
                ChoiceItem::Feat(FeatId::new(
                    "nat20_core",
                    "feat.warlock.invocation.devils_sight",
                )),
            ],
        ),
        spell_choice(
            "choice.warlock.pact_of_the_tome.cantrips",
            &["spell.fire_bolt", "spell.guidance", "spell.sacred_flame"],
            0,
        ),
        spell_choice(
            "choice.warlock.pact_of_the_tome.rituals",
            &["spell.detect_magic", "spell.alarm"],
            1,
        ),
    ] {
        session
            .advance(&mut scenario.engine_state, &decision)
            .unwrap();
    }
    scenario
        .probe("warlock")
        .assert_effect("effect.warlock.invocation.pact_of_the_tome")
        .assert_action_available("action.fire_bolt")
        .assert_action_available("action.sacred_flame")
        .assert_action_available("action.detect_magic");

    // Every cast of Detect Magic spends a Pact slot or is a Ritual
    let actions = systems::actions::all_actions(&scenario.engine_state, warlock);
    let casts = actions
        .get(&ActionId::new("nat20_core", "action.detect_magic"))
        .expect("Detect Magic is cast");
    let pact = ResourceId::new("nat20_core", PACT);
    for (context, cost) in casts {
        let ritual = context.spell.as_ref().is_some_and(|spell| spell.ritual);
        assert!(
            ritual || cost.get(&pact).is_some(),
            "a cast without a slot: {context:?} {cost:?}"
        );
    }
    assert!(casts.iter().any(|(_, cost)| cost.get(&pact).is_some()));

    // Its spells are cast with Charisma, as Warlock spells
    let (context, _) = actions
        .get(&ActionId::new("nat20_core", "action.fire_bolt"))
        .unwrap()
        .first()
        .unwrap()
        .clone();
    let book = systems::helpers::get_component::<Spellbook>(&scenario.engine_state.world, warlock);
    let spell = context.spell.as_ref().unwrap();
    assert_eq!(
        book.casting_ability(&scenario.engine_state.world, warlock, &spell.source),
        Some(Ability::Charisma)
    );
}

#[test]
fn pact_of_the_tome_offers_every_cantrip_and_level_1_ritual() {
    let tome = FeatsRegistry::get(&TOME.parse().unwrap()).unwrap();
    let offered = |choice: &str| -> BTreeSet<String> {
        tome.prompts()
            .iter()
            .find_map(|prompt| match prompt {
                LevelUpPrompt::Choice(spec) if spec.id == choice => Some(spec),
                _ => None,
            })
            .unwrap()
            .options
            .iter()
            .map(|item| match item {
                ChoiceItem::Spell(id, _) => id.to_string(),
                other => panic!("not a spell: {other:?}"),
            })
            .collect()
    };
    let not_spells = [
        "nat20_core::spell.armor_of_shadows",
        "nat20_core::spell.chromatic_orb_leap",
        "nat20_core::spell.fiendish_vigor",
        "nat20_core::spell.hex_reapply",
        "nat20_core::spell.hunters_mark_move",
        "nat20_core::spell.produce_flame_hurl",
    ];
    let mut cantrips = BTreeSet::new();
    let mut rituals = BTreeSet::new();
    for id in SpellsRegistry::keys() {
        if not_spells.contains(&id.to_string().as_str()) {
            continue;
        }
        let spell = SpellsRegistry::get(id).unwrap();
        if spell.base_level() == 0 {
            cantrips.insert(id.to_string());
        } else if spell.base_level() == 1 && spell.is_ritual() {
            rituals.insert(id.to_string());
        }
    }
    assert_eq!(
        offered("choice.warlock.pact_of_the_tome.cantrips"),
        cantrips
    );
    assert_eq!(offered("choice.warlock.pact_of_the_tome.rituals"), rituals);
}

const BLADE: &str = "action.warlock.pact_of_the_blade";

/// A level 2 Warlock with Pact of the Blade and a goblin warrior beside her
fn blade_warlock() -> Scenario {
    let mut scenario = warlock_and_goblin(2, 1.0);
    scenario
        .probe("warlock")
        .apply_effect(invocation("pact_of_the_blade").as_str());
    scenario
}

fn conjure(scenario: &mut Scenario, weapon: &str) {
    scenario
        .probe("warlock")
        .act(BLADE)
        .variant(format!("variant.pact_of_the_blade.{weapon}").as_str())
        .perform();
    // A new turn, for the next Bonus Action
    scenario.probe("warlock").end_turn();
}

fn main_hand_attack(scenario: &mut Scenario) -> D20Check {
    scenario.probe("warlock").preview_attack_roll(
        "goblin",
        "action.melee_attack",
        EquipmentSlot::MeleeMainHand,
    )
}

fn proficient(check: &D20Check) -> bool {
    check
        .proficiency()
        .is_some_and(|proficiency| *proficiency.level() == ProficiencyLevel::Proficient)
}

#[test]
fn pact_of_the_blade_conjures_a_weapon_she_is_proficient_with_and_wields_with_charisma() {
    // A longsword is a Martial weapon, which a Warlock is not trained in
    let mut plain = warlock_and_goblin(2, 1.0);
    plain.probe("warlock").equip("item.longsword");
    let check = main_hand_attack(&mut plain);
    assert!(!proficient(&check));
    assert!(
        check
            .modifiers()
            .get(&ModifierSource::Ability(Ability::Charisma))
            .is_none()
    );

    let mut scenario = blade_warlock();
    let held = scenario
        .probe("warlock")
        .equipped_item(&EquipmentSlot::MeleeMainHand);
    conjure(&mut scenario, "longsword");
    scenario
        .probe("warlock")
        .assert_equipped(&EquipmentSlot::MeleeMainHand, Some("item.longsword"));
    let check = main_hand_attack(&mut scenario);
    assert!(proficient(&check));
    let modifiers = check.modifiers();
    assert!(
        modifiers
            .get(&ModifierSource::Ability(Ability::Charisma))
            .is_some()
    );
    assert!(
        modifiers
            .get(&ModifierSource::Ability(Ability::Strength))
            .is_none()
    );
    assert!(
        modifiers
            .get(&ModifierSource::Ability(Ability::Dexterity))
            .is_none()
    );

    // What she held went to her pack
    if let Some(held) = held {
        let world = &scenario.engine_state.world;
        let inventory =
            systems::helpers::get_component::<Inventory>(world, scenario.entity("warlock"));
        assert!(inventory.items().contains(&held), "{held} not in her pack");
    }

    // The damage is rolled with Charisma too
    scenario
        .probe("warlock")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
            D20CheckOutcome::Success,
        )
        .act("action.melee_attack")
        .context_filter(|context, _| context.equipped_slot() == Some(&EquipmentSlot::MeleeMainHand))
        .target_entity("goblin")
        .perform();
    scenario
        .event_filter()
        .actor("warlock")
        .damage_roll(DamageComponent::new(
            ModifierMap::from(ModifierSource::Ability(Ability::Charisma), 3),
            DamageType::Slashing,
        ))
        .assert_event_count(1);
}

#[test]
fn a_new_pact_weapon_ends_the_old_bond_and_the_conjured_weapon_disappears() {
    let mut scenario = blade_warlock();
    conjure(&mut scenario, "longsword");
    conjure(&mut scenario, "mace");
    scenario
        .probe("warlock")
        .assert_equipped(&EquipmentSlot::MeleeMainHand, Some("item.mace"));
    let world = &scenario.engine_state.world;
    let inventory = systems::helpers::get_component::<Inventory>(world, scenario.entity("warlock"));
    assert!(!inventory.items().contains(&ItemId::from("item.longsword")));
    drop(inventory);
    assert!(proficient(&main_hand_attack(&mut scenario)));
}

#[test]
fn the_pact_bond_ends_when_she_dies() {
    let mut scenario = blade_warlock();
    conjure(&mut scenario, "longsword");
    let entity = scenario.entity("warlock");
    assert!(
        scenario
            .engine_state
            .world
            .get::<&systems::invocations::PactWeapon>(entity)
            .is_ok()
    );
    let max = scenario.probe("warlock").max_hp();
    scenario
        .probe("warlock")
        .damage(max * 3, DamageType::Bludgeoning);
    assert!(
        scenario
            .engine_state
            .world
            .get::<&systems::invocations::PactWeapon>(entity)
            .is_err()
    );
    scenario
        .probe("warlock")
        .assert_equipped(&EquipmentSlot::MeleeMainHand, None);
}

#[test]
fn pact_of_the_blade_bonds_a_magic_weapon_in_hand_but_not_a_plain_one() {
    let mut scenario = blade_warlock();
    scenario.probe("warlock").equip("item.longsword");
    scenario
        .probe("warlock")
        .act(BLADE)
        .variant("variant.pact_of_the_blade.held")
        .assert_perform_fails();
    scenario
        .probe("warlock")
        .unequip_to_inventory(&EquipmentSlot::MeleeMainHand)
        .equip("item.javelin_of_lightning")
        .assert_equipped(
            &EquipmentSlot::MeleeMainHand,
            Some("item.javelin_of_lightning"),
        );
    scenario
        .probe("warlock")
        .act(BLADE)
        .variant("variant.pact_of_the_blade.held")
        .perform();
    scenario.probe("warlock").end_turn();
    let bond = scenario
        .engine_state
        .world
        .get::<&systems::invocations::PactWeapon>(scenario.entity("warlock"))
        .map(|bond| (*bond).clone())
        .expect("a bond");
    assert_eq!(bond.item, ItemId::from("item.javelin_of_lightning"));
    assert!(!bond.conjured);
    // A new bond ends this one, and a magic weapon not conjured stays: in her pack now
    conjure(&mut scenario, "mace");
    let world = &scenario.engine_state.world;
    let inventory = systems::helpers::get_component::<Inventory>(world, scenario.entity("warlock"));
    assert!(
        inventory
            .items()
            .contains(&ItemId::from("item.javelin_of_lightning"))
    );
}

#[test]
fn the_pact_weapon_deals_the_damage_its_target_minds_most() {
    let strike = |rage: bool| {
        let mut scenario = blade_warlock();
        if rage {
            // Resistance to Bludgeoning, Piercing and Slashing damage
            scenario
                .probe("goblin")
                .apply_effect("effect.barbarian.rage");
        }
        conjure(&mut scenario, "longsword");
        scenario
            .probe("warlock")
            .d20_force_outcome(
                D20CheckKind::AttackRoll(AttackSource::Weapon(WeaponKind::Melee)),
                D20CheckOutcome::Success,
            )
            .act("action.melee_attack")
            .context_filter(|context, _| {
                context.equipped_slot() == Some(&EquipmentSlot::MeleeMainHand)
            })
            .target_entity("goblin")
            .perform();
        scenario
    };
    let typed = |scenario: &Scenario, damage_type: DamageType| {
        scenario
            .event_filter()
            .actor("warlock")
            .damage_roll(DamageComponent::new(ModifierMap::default(), damage_type))
            .filter()
            .len()
    };
    let plain = strike(false);
    assert_eq!(typed(&plain, DamageType::Slashing), 1);
    let resisted = strike(true);
    assert_eq!(typed(&resisted, DamageType::Slashing), 0);
    assert_eq!(typed(&resisted, DamageType::Necrotic), 1);
}
