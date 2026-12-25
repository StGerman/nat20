//! The Sorcerer, levels 1 to 4, with Draconic Sorcery (SRD 5.2.1): Spellcasting,
//! Innate Sorcery, Font of Magic, Draconic Resilience and Draconic Spells.

extern crate nat20_core;

use nat20_core::{
    components::{
        ability::Ability,
        d20::{AdvantageType, D20CheckDC, D20CheckKind, D20CheckOutcome},
        damage::{AttackSource, DamageRollResult, DamageType},
        id::{ClassId, SpeciesId},
        modifier::ModifierSource,
        saving_throw::SavingThrowKind,
        spells::spellbook::{GrantedSpellSource, SpellSource, Spellbook},
    },
    engine::event::EventKind,
    systems::{self, time::RestKind},
    test_utils::scenario::{Operator, Scenario},
};

const INNATE_SORCERY: &str = "resource.sorcerer.innate_sorcery";
const POINTS: &str = "resource.sorcerer.sorcery_points";
const SLOT: &str = "resource.spell_slot";

fn sorcerer(level: u8) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("sorcerer", "hero.sorcerer")
        .level(level)
        .spawn();
    scenario
}

#[test]
fn a_level_1_sorcerer_has_the_srd_numbers() {
    let mut scenario = sorcerer(1);
    // 6 + 2 (Constitution 15)
    assert_eq!(scenario.probe("sorcerer").max_hp(), 8);
    // No armour: 10 + Dexterity 1
    assert_eq!(scenario.probe("sorcerer").armor_class(), 11);
    scenario
        .probe("sorcerer")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(2))
        .assert_resource(INNATE_SORCERY, Operator::Equal(2))
        .assert_no_resource(POINTS)
        .assert_has_action("action.sorcerer.innate_sorcery")
        .assert_no_action("action.sorcerer.create_spell_slot_1")
        .assert_action_available("action.fire_bolt")
        .assert_action_available("action.magic_missile");
}

#[test]
fn innate_sorcery_gives_advantage_on_spell_attack_rolls_for_a_minute() {
    let mut scenario = sorcerer(1);
    scenario
        .probe("sorcerer")
        .act("action.sorcerer.innate_sorcery")
        .perform();
    scenario
        .probe("sorcerer")
        .assert_resource(INNATE_SORCERY, Operator::Equal(1))
        .assert_effect("effect.sorcerer.innate_sorcery")
        .assert_d20_advantage(
            &D20CheckKind::AttackRoll(AttackSource::Spell),
            &ModifierSource::Effect("effect.sorcerer.innate_sorcery".into()),
            AdvantageType::Advantage,
        );
    scenario.engine_state.update(61.0);
    scenario
        .probe("sorcerer")
        .assert_no_effect("effect.sorcerer.innate_sorcery");
}

/// The Sorcerer's spell save DC, as a Dexterity save
fn spell_save_dc(scenario: &Scenario) -> i32 {
    let sorcerer = scenario.entity("sorcerer");
    let world = &scenario.engine_state.world;
    let spellbook = systems::helpers::get_component::<Spellbook>(world, sorcerer);
    match spellbook.class_saving_throw(
        world,
        sorcerer,
        &ClassId::from("class.sorcerer"),
        SavingThrowKind::Ability(Ability::Dexterity),
    ) {
        D20CheckDC::SavingThrow { dc, .. } => dc.total(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn innate_sorcery_raises_the_spell_save_dc_by_1_for_a_minute() {
    let mut scenario = sorcerer(1);
    // 8 + Charisma 3 + Proficiency 2
    assert_eq!(spell_save_dc(&scenario), 13);
    scenario
        .probe("sorcerer")
        .act("action.sorcerer.innate_sorcery")
        .perform();
    assert_eq!(spell_save_dc(&scenario), 14);
    scenario.engine_state.update(61.0);
    assert_eq!(spell_save_dc(&scenario), 13);
}

#[test]
fn font_of_magic_turns_points_into_a_slot_and_slots_into_points() {
    let mut scenario = sorcerer(2);
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(2))
        .assert_resource_tiered(SLOT, 1, Operator::Equal(3))
        // Full points: nothing to convert a slot into
        .assert_action_unavailable("action.sorcerer.convert_spell_slot_1")
        // A created slot needs no spent one
        .assert_action_available("action.sorcerer.create_spell_slot_1")
        .assert_no_action("action.sorcerer.create_spell_slot_2");

    scenario
        .probe("sorcerer")
        .act("action.sorcerer.create_spell_slot_1")
        .perform();
    // One slot above the maximum of 3
    scenario
        .probe("sorcerer")
        .assert_effect("effect.sorcerer.created_spell_slot_1")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(4))
        .assert_resource(POINTS, Operator::Equal(0));

    for points in 1..=2 {
        scenario
            .probe("sorcerer")
            .act("action.sorcerer.convert_spell_slot_1")
            .perform();
        scenario
            .probe("sorcerer")
            .assert_resource(POINTS, Operator::Equal(points))
            .assert_resource_tiered(SLOT, 1, Operator::Equal(4 - points));
    }
    scenario
        .probe("sorcerer")
        .assert_action_unavailable("action.sorcerer.convert_spell_slot_1");
}

#[test]
fn a_created_spell_slot_vanishes_on_a_long_rest() {
    let mut scenario = sorcerer(2);
    scenario
        .probe("sorcerer")
        .act("action.sorcerer.create_spell_slot_1")
        .perform();
    scenario
        .probe("sorcerer")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(4))
        .rest(RestKind::Short)
        .assert_effect("effect.sorcerer.created_spell_slot_1")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(4))
        .rest(RestKind::Long)
        .assert_no_effect("effect.sorcerer.created_spell_slot_1")
        .assert_resource_tiered(SLOT, 1, Operator::Equal(3))
        .assert_resource(POINTS, Operator::Equal(2));
}

#[test]
fn a_level_3_draconic_sorcerer_has_scales_and_her_spells() {
    let mut scenario = sorcerer(3);
    // 8 + 2 × (4 + 2), and 3 from Draconic Resilience
    assert_eq!(scenario.probe("sorcerer").max_hp(), 23);
    // Unarmoured: 10 + Dexterity 1 + Charisma 3
    assert_eq!(scenario.probe("sorcerer").armor_class(), 14);
    scenario
        .probe("sorcerer")
        .assert_effect("effect.sorcerer.draconic.draconic_resilience")
        .assert_resource(POINTS, Operator::Equal(3))
        .assert_resource_tiered(SLOT, 1, Operator::Equal(4))
        .assert_resource_tiered(SLOT, 2, Operator::Equal(2))
        .assert_has_action("action.sorcerer.create_spell_slot_2")
        // Always prepared, though not on the Sorcerer list
        .assert_action_available("action.alter_self")
        .assert_action_available("action.command")
        .assert_action_available("action.scorching_ray");
}

#[test]
fn a_level_4_sorcerer_raises_charisma() {
    let mut scenario = sorcerer(4);
    // 23 + 4 + 2 + 1
    assert_eq!(scenario.probe("sorcerer").max_hp(), 30);
    // Charisma 19: + 4
    assert_eq!(scenario.probe("sorcerer").armor_class(), 15);
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(4))
        .assert_resource_tiered(SLOT, 2, Operator::Equal(3))
        .assert_action_available("action.ray_of_frost")
        .assert_action_available("action.invisibility");
}

// -- Metamagic --

const QUICKENED: &str = "action.sorcerer.metamagic.quickened_spell";
const EMPOWERED: &str = "action.sorcerer.metamagic.empowered_spell";
const EXTENDED: &str = "action.sorcerer.metamagic.extended_spell";
const SUBTLE: &str = "action.sorcerer.metamagic.subtle_spell";
const TRANSMUTED: &str = "action.sorcerer.metamagic.transmuted_spell";

/// A Sorcerer of `level` on her turn, a goblin 30 feet off
fn duel(level: u8) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("sorcerer", "hero.sorcerer")
        .level(level)
        .faction("faction.players")
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([9.0, 0.0, 0.0], false)
        .spawn();
    scenario
        .encounter()
        .initiative_order(vec!["sorcerer", "goblin"])
        .build();
    scenario
}

/// Gives the Sorcerer a Metamagic option she didn't choose (the fixture takes Quickened and
/// Empowered Spell)
fn know(scenario: &mut Scenario, option: &str) {
    scenario
        .probe("sorcerer")
        .apply_effect(format!("effect.sorcerer.metamagic.{option}").as_str());
}

fn grant(scenario: &mut Scenario, spell: &str, level: u8) {
    let entity = scenario.entity("sorcerer");
    systems::spells::add_spell(
        &mut scenario.engine_state,
        entity,
        &spell.parse().unwrap(),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species(
                "nat20_core::species.human".parse::<SpeciesId>().unwrap(),
            ),
            level,
        },
    )
    .unwrap();
}

fn fire_bolt(scenario: &mut Scenario) {
    scenario
        .probe("sorcerer")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Spell),
            D20CheckOutcome::Success,
        )
        .act("action.fire_bolt")
        .target_entity("goblin")
        .perform();
}

/// The Sorcerer's damage rolls
fn damage_rolls(scenario: &Scenario) -> Vec<DamageRollResult> {
    scenario
        .event_filter()
        .actor("sorcerer")
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::DamageRollResolved { result, .. } => Some(result.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn metamagic_gives_the_two_options_chosen_at_level_2() {
    let mut scenario = sorcerer(1);
    scenario.probe("sorcerer").assert_no_action(QUICKENED);

    let mut scenario = sorcerer(2);
    scenario
        .probe("sorcerer")
        .assert_has_action(QUICKENED)
        .assert_has_action(EMPOWERED)
        .assert_no_action(EXTENDED)
        .assert_no_action(SUBTLE)
        .assert_no_action(TRANSMUTED);
}

#[test]
fn quickened_spell_casts_an_action_spell_as_a_bonus_action() {
    let mut scenario = duel(2);
    scenario.probe("sorcerer").act(QUICKENED).perform();
    // Chosen, not yet paid
    scenario
        .probe("sorcerer")
        .assert_effect("effect.sorcerer.metamagic.quickened_spell.next_spell")
        .assert_resource(POINTS, Operator::Equal(2))
        .assert_action_unavailable(QUICKENED);

    fire_bolt(&mut scenario);
    scenario
        .probe("sorcerer")
        .assert_no_effect("effect.sorcerer.metamagic.quickened_spell.next_spell")
        .assert_resource(POINTS, Operator::Equal(0))
        .assert_resource("resource.bonus_action", Operator::Equal(0))
        .assert_resource("resource.action", Operator::Equal(1))
        // Another cantrip with the Action, but no level 1+ spell after a Quickened one
        .assert_action_available("action.fire_bolt")
        .assert_action_unavailable("action.magic_missile");
}

#[test]
fn quickened_spell_is_refused_after_a_level_1_spell_this_turn() {
    let mut scenario = duel(3);
    scenario
        .probe("sorcerer")
        .act("action.magic_missile")
        .context_spell_level(1)
        .target_entity("goblin")
        .perform();
    scenario
        .probe("sorcerer")
        .assert_action_unavailable(QUICKENED)
        .end_turn();
    scenario.probe("goblin").end_turn();
    scenario
        .probe("sorcerer")
        .assert_action_available(QUICKENED);
}

#[test]
fn a_chosen_option_costs_nothing_until_a_spell_takes_it() {
    let mut scenario = duel(2);
    know(&mut scenario, "extended_spell");
    scenario.probe("sorcerer").act(EXTENDED).perform();
    // Fire Bolt lasts no minute: Extended Spell can't change it, nor charge for it
    fire_bolt(&mut scenario);
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(2))
        .assert_effect("effect.sorcerer.metamagic.extended_spell.next_spell")
        .end_turn();
    // Unused, it lapses at the end of the turn, and nothing was paid
    scenario
        .probe("sorcerer")
        .assert_no_effect("effect.sorcerer.metamagic.extended_spell.next_spell")
        .assert_resource(POINTS, Operator::Equal(2));
}

#[test]
fn one_option_on_a_spell_but_empowered_spell_goes_with_another() {
    let mut scenario = duel(3);
    know(&mut scenario, "subtle_spell");
    scenario.probe("sorcerer").act(QUICKENED).perform();
    scenario
        .probe("sorcerer")
        .assert_action_unavailable(SUBTLE)
        .assert_action_available(EMPOWERED);
    scenario.probe("sorcerer").act(EMPOWERED).perform();
    // 2 and 1 of her 3 points
    fire_bolt(&mut scenario);
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(0))
        .assert_resource("resource.action", Operator::Equal(1));
}

#[test]
fn the_points_for_every_chosen_option_must_be_there() {
    let mut scenario = duel(2);
    scenario.probe("sorcerer").act(QUICKENED).perform();
    // Quickened's 2 are all of a level 2 Sorcerer's points
    scenario
        .probe("sorcerer")
        .assert_action_unavailable(EMPOWERED);
}

#[test]
fn empowered_spell_spends_a_point_on_a_damaging_spell() {
    let mut scenario = duel(2);
    scenario.probe("sorcerer").act(EMPOWERED).perform();
    fire_bolt(&mut scenario);
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(1))
        .assert_no_effect("effect.sorcerer.metamagic.empowered_spell.next_spell");
    let rolls = damage_rolls(&scenario);
    assert_eq!(rolls.len(), 1);
}

#[test]
fn transmuted_spell_changes_fire_to_the_type_chosen() {
    let mut scenario = duel(2);
    know(&mut scenario, "transmuted_spell");
    scenario
        .probe("sorcerer")
        .act(TRANSMUTED)
        .variant("variant.transmuted_spell.cold")
        .perform();
    fire_bolt(&mut scenario);
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(1));
    let rolls = damage_rolls(&scenario);
    assert_eq!(rolls.len(), 1);
    assert!(
        rolls[0]
            .components
            .iter()
            .all(|component| component.damage_type == DamageType::Cold),
        "{:?}",
        rolls[0]
    );
}

#[test]
fn extended_spell_doubles_a_lasting_spell_and_steadies_its_concentration() {
    let mut scenario = duel(2);
    know(&mut scenario, "extended_spell");
    grant(&mut scenario, "spell.expeditious_retreat", 1);
    scenario.probe("sorcerer").act(EXTENDED).perform();
    scenario
        .probe("sorcerer")
        .act("action.expeditious_retreat")
        .perform();
    let extended =
        ModifierSource::Effect("effect.sorcerer.metamagic.extended_spell.concentration".into());
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(1))
        .assert_effect("effect.sorcerer.metamagic.extended_spell.concentration")
        .assert_d20_advantage(
            &D20CheckKind::SavingThrow(SavingThrowKind::Concentration),
            &extended,
            AdvantageType::Advantage,
        );
    // 20 minutes, not 10: 200 turns of 6 seconds
    assert_eq!(
        scenario
            .probe("sorcerer")
            .effect_remaining_turns("effect.spell.expeditious_retreat"),
        Some(200)
    );

    let sorcerer = scenario.entity("sorcerer");
    systems::spells::break_concentration(&mut scenario.engine_state, sorcerer);
    scenario
        .probe("sorcerer")
        .assert_no_effect("effect.sorcerer.metamagic.extended_spell.concentration");
}

#[test]
fn subtle_spell_spends_its_point() {
    let mut scenario = duel(2);
    know(&mut scenario, "subtle_spell");
    scenario.probe("sorcerer").act(SUBTLE).perform();
    fire_bolt(&mut scenario);
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(1))
        .assert_no_effect("effect.sorcerer.metamagic.subtle_spell.next_spell");
}

const CAREFUL: &str = "action.sorcerer.metamagic.careful_spell";
const DISTANT: &str = "action.sorcerer.metamagic.distant_spell";
const HEIGHTENED: &str = "action.sorcerer.metamagic.heightened_spell";
const SEEKING: &str = "action.sorcerer.metamagic.seeking_spell";
const TWINNED: &str = "action.sorcerer.metamagic.twinned_spell";

/// A Fighter of the Sorcerer's party, or a stranger she may target (a Humanoid, as the goblin
/// is not), at `position`
fn spawn_fighter(scenario: &mut Scenario, handle: &str, position: [f32; 3], friend: bool) {
    let builder = scenario.spawn_hero(handle, "hero.fighter");
    let builder = builder.position(position, false);
    if friend {
        builder.faction("faction.players").spawn();
    } else {
        builder.spawn();
    }
}

#[test]
fn careful_spell_spares_the_creatures_named_from_its_save_and_half_damage() {
    let mut scenario = duel(3);
    scenario
        .probe("goblin")
        .teleport([3.0, 0.0, 0.0])
        .d20_force_outcome(
            D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution)),
            D20CheckOutcome::Failure,
        );
    spawn_fighter(&mut scenario, "fighter", [3.0, 1.0, 0.0], true);
    scenario.probe("fighter").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Constitution)),
        D20CheckOutcome::Failure,
    );
    know(&mut scenario, "careful_spell");
    grant(&mut scenario, "spell.thunderwave", 1);
    scenario
        .probe("sorcerer")
        .act(CAREFUL)
        .target_entity("fighter")
        .perform();
    scenario
        .probe("fighter")
        .assert_effect("effect.sorcerer.metamagic.careful_spell.protected");
    let fighter_hp = scenario.probe("fighter").hp();
    let goblin_hp = scenario.probe("goblin").hp();
    scenario
        .probe("sorcerer")
        .act("action.thunderwave")
        .context_spell_level(1)
        .target_point([4.0, 0.0, 0.0])
        .perform();
    scenario.update(5.0);

    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(2));
    // Her save is a success, not the failure it was rigged to be, and a success halves: so none
    assert_eq!(scenario.probe("fighter").hp(), fighter_hp);
    assert!(scenario.probe("goblin").hp() < goblin_hp);
    scenario
        .probe("fighter")
        .assert_no_effect("effect.sorcerer.metamagic.careful_spell.protected");
}

#[test]
fn heightened_spell_gives_disadvantage_on_the_save_and_its_repeats() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("sorcerer", "hero.sorcerer")
        .level(3)
        .faction("faction.players")
        .spawn();
    spawn_fighter(&mut scenario, "stranger", [9.0, 0.0, 0.0], false);
    scenario
        .encounter()
        .initiative_order(vec!["sorcerer", "stranger"])
        .build();
    know(&mut scenario, "heightened_spell");
    grant(&mut scenario, "spell.hold_person", 2);
    let wisdom = D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));
    scenario
        .probe("stranger")
        .d20_force_outcome(wisdom.clone(), D20CheckOutcome::Failure);
    scenario
        .probe("sorcerer")
        .act(HEIGHTENED)
        .target_entity("stranger")
        .perform();
    scenario
        .probe("sorcerer")
        .act("action.hold_person")
        .context_spell_level(2)
        .target_entity("stranger")
        .perform();
    scenario.update(5.0);
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(1));
    scenario
        .probe("stranger")
        .assert_effect("effect.spell.hold_person")
        .assert_no_effect("effect.sorcerer.metamagic.heightened_spell.target");

    let heightened = ModifierSource::Effect("effect.sorcerer.metamagic.heightened_spell".into());
    scenario
        .event_filter()
        .actor("stranger")
        .d20_advantage(
            wisdom.clone(),
            heightened.clone(),
            AdvantageType::Disadvantage,
        )
        .assert_event_count(1);
    // The repeat at the end of its turn is a save against the spell too: Paralyzed, its turn
    // ends as it begins
    scenario.probe("sorcerer").end_turn();
    scenario
        .event_filter()
        .actor("stranger")
        .d20_advantage(wisdom, heightened, AdvantageType::Disadvantage)
        .assert_event_count(2);
}

#[test]
fn seeking_spell_rolls_a_missed_spell_attack_again_for_its_point() {
    let mut scenario = duel(2);
    know(&mut scenario, "seeking_spell");
    // A hit: nothing to seek, nothing paid
    scenario.probe("sorcerer").act(SEEKING).perform();
    fire_bolt(&mut scenario);
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(2));

    // A miss
    let mut scenario = duel(2);
    know(&mut scenario, "seeking_spell");
    scenario.probe("sorcerer").act(SEEKING).perform();
    scenario
        .probe("sorcerer")
        .d20_force_outcome(
            D20CheckKind::AttackRoll(AttackSource::Spell),
            D20CheckOutcome::Failure,
        )
        .act("action.fire_bolt")
        .target_entity("goblin")
        .perform();
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(1));
    let rerolled = scenario
        .event_filter()
        .actor("sorcerer")
        .filter()
        .into_iter()
        .filter_map(|event| match &event.kind {
            EventKind::D20CheckPerformed { result, .. } => Some(result.rerolled.len()),
            _ => None,
        })
        .max();
    assert!(rerolled.is_some_and(|dice| dice >= 1), "{rerolled:?}");
}

#[test]
fn distant_spell_doubles_a_range_and_makes_touch_30_feet() {
    let mut scenario = duel(3);
    // 50 m is about 164 feet: past Fire Bolt's 120, within its doubled 240
    scenario.probe("goblin").teleport([50.0, 0.0, 0.0]);
    let goblin = scenario.target("goblin");
    assert!(
        scenario
            .probe("sorcerer")
            .usable_on("action.fire_bolt", goblin.clone())
            .is_err()
    );
    know(&mut scenario, "distant_spell");
    scenario.probe("sorcerer").act(DISTANT).perform();
    assert!(
        scenario
            .probe("sorcerer")
            .usable_on("action.fire_bolt", goblin)
            .is_ok()
    );
    fire_bolt(&mut scenario);
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(2))
        .assert_resource("resource.action", Operator::Equal(0));

    // Touch reaches 30 feet: a friend 6 m (about 20 feet) off
    let mut scenario = duel(3);
    know(&mut scenario, "distant_spell");
    spawn_fighter(&mut scenario, "fighter", [-6.0, 0.0, 0.0], true);
    grant(&mut scenario, "spell.cure_wounds", 1);
    let fighter = scenario.target("fighter");
    assert!(
        scenario
            .probe("sorcerer")
            .usable_on("action.cure_wounds", fighter.clone())
            .is_err()
    );
    scenario.probe("sorcerer").act(DISTANT).perform();
    assert!(
        scenario
            .probe("sorcerer")
            .usable_on("action.cure_wounds", fighter)
            .is_ok()
    );
    scenario
        .probe("sorcerer")
        .act("action.cure_wounds")
        .context_spell_level(1)
        .target_entity("fighter")
        .perform();
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(2));
}

#[test]
fn twinned_spell_gives_a_spell_one_more_creature() {
    // Fire Bolt takes no more creatures at a higher level: Twinned Spell can't change it
    let mut scenario = duel(3);
    know(&mut scenario, "twinned_spell");
    scenario.probe("sorcerer").act(TWINNED).perform();
    fire_bolt(&mut scenario);
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(3));

    let mut scenario = duel(3);
    spawn_fighter(&mut scenario, "first", [6.0, 0.0, 0.0], false);
    spawn_fighter(&mut scenario, "second", [6.0, 2.0, 0.0], false);
    know(&mut scenario, "twinned_spell");
    grant(&mut scenario, "spell.hold_person", 2);
    scenario
        .probe("sorcerer")
        .act("action.hold_person")
        .context_spell_level(2)
        .target_entities(vec!["first", "second"])
        .assert_perform_fails();
    scenario.probe("sorcerer").act(TWINNED).perform();
    scenario
        .probe("sorcerer")
        .act("action.hold_person")
        .context_spell_level(2)
        .target_entities(vec!["first", "second"])
        .perform();
    scenario
        .probe("sorcerer")
        .assert_resource(POINTS, Operator::Equal(2));
}
