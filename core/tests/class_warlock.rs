use nat20_core::{
    components::{
        d20::{AdvantageType, D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageComponent, DamageType},
        dice::{DiceSet, DieSize},
        health::hit_points::HitPoints,
        id::{EffectId, ResourceId},
        items::equipment::weapon::WeaponKind,
        modifier::{ModifierMap, ModifierSource},
        resource::{ResourceAmount, ResourceMap},
        skill::Skill,
    },
    systems::{self, time::RestKind},
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;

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
        .assert_action_available("action.scorching_ray");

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
