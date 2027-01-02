//! A stat block's spells (ENG-64; SRD 5.2.1, Monsters, Spellcasting and X/Day), on the
//! Cultist Fanatic: "The cultist casts one of the following spells, using Wisdom as the
//! spellcasting ability (spell save DC 12, +4 to hit with spell attacks). At Will: Light,
//! Thaumaturgy. 2/Day: Command. 1/Day: Hold Person." Its numbers and its Pact Blade are
//! compared with the seed in `monster_stat_blocks.rs` and `srd_bestiary_cr_2.rs`.

extern crate nat20_core;

mod common;

use hecs::Entity;
use nat20_core::{
    components::{
        ability::Ability,
        actions::{
            action::{ActionContext, ActionMap, AttackRollProvider},
            targeting::TargetingKind,
        },
        d20::{D20CheckKind, D20CheckOutcome},
        damage::DamageType,
        id::{ActionId, MonsterId, ResourceId, SpellId},
        level::{ChallengeRating, Level},
        resource::{RechargeRule, ResourceAmount, ResourceAmountMap, ResourceMap},
        rng,
        saving_throw::SavingThrowKind,
        spells::{
            spellbook::Spellbook,
            stat_block_spellcasting::{StatBlockSpell, StatBlockSpellUses, StatBlockSpellcasting},
        },
    },
    engine::engine_state::EngineState,
    persistence::{engine::SaveFileTarget, registry::LoadPolicy},
    registry::{registry::MonstersRegistry, serialize::monster::MonsterDefinition},
    systems::{self, time::RestKind},
    test_utils::{
        fixtures,
        scenario::{Operator, Scenario},
    },
};

const HOLD_PERSON: &str = "action.hold_person";
const HOLD_PERSON_USES: &str = "resource.monster.hold_person";
const HELD: &str = "effect.spell.hold_person";
const WISDOM_SAVE: D20CheckKind =
    D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom));

/// A fanatic and a level 5 fighter 3 meters from it, who fails or makes every Wisdom save.
fn fanatic_and_fighter(save: D20CheckOutcome) -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_monster("fanatic", "monster.cultist_fanatic")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .level(5)
        .position([3.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .probe("fighter")
        .d20_force_outcome(WISDOM_SAVE, save);
    scenario
}

fn next_turn(scenario: &mut Scenario, handle: &str) {
    let entity = scenario.entity(handle);
    systems::resources::recharge(
        &mut scenario.engine_state.world,
        entity,
        &RechargeRule::Turn,
    );
}

fn hold(scenario: &mut Scenario, caster: &str) {
    scenario
        .probe(caster)
        .act(HOLD_PERSON)
        .target_entity("fighter")
        .perform();
}

/// The fanatic's block with `change` made to it.
fn changed(change: impl FnOnce(&mut MonsterDefinition)) -> (EngineState, Entity) {
    let id = MonsterId::new("nat20_core", "monster.cultist_fanatic");
    let mut definition = MonstersRegistry::get(&id).unwrap().clone();
    change(&mut definition);
    let mut engine_state = fixtures::engine::engine_state();
    let monster = systems::monsters::spawn_definition_at(&mut engine_state, &definition, None)
        .expect("the block should spawn");
    (engine_state, monster)
}

fn spellcasting(definition: &mut MonsterDefinition) -> &mut StatBlockSpellcasting {
    definition.spellcasting.as_mut().unwrap()
}

/// The casts of `spell` the creature has: each context with its cost.
fn casts(
    engine_state: &EngineState,
    entity: Entity,
    spell: &str,
) -> Vec<(ActionContext, ResourceAmountMap)> {
    let actions: ActionMap = systems::actions::all_actions(engine_state, entity);
    actions
        .get(&ActionId::from(spell))
        .cloned()
        .unwrap_or_default()
}

#[test]
fn the_block_lists_its_spells() {
    let id = MonsterId::new("nat20_core", "monster.cultist_fanatic");
    let block = MonstersRegistry::get(&id).unwrap();
    let listed: Vec<(String, Option<u8>)> = block
        .spellcasting
        .as_ref()
        .unwrap()
        .spells
        .iter()
        .map(|spell| {
            (
                spell.id.id().to_string(),
                spell.uses.as_ref().map(|uses| uses.per_day),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("spell.light".to_string(), None),
            ("spell.thaumaturgy".to_string(), None),
            ("spell.command".to_string(), Some(2)),
            ("spell.hold_person".to_string(), Some(1)),
            ("spell.spiritual_weapon".to_string(), Some(2)),
        ]
    );
}

#[test]
fn the_spell_attack_is_4_to_hit() {
    let mut engine_state = fixtures::engine::engine_state();
    let fanatic = common::spawn(&mut engine_state, "cultist_fanatic");
    let world = &engine_state.world;
    let (_, check) = systems::helpers::get_component::<Spellbook>(world, fanatic).attack_roll(
        world,
        fanatic,
        fanatic,
        &common::stat_block_cast(&engine_state, fanatic),
    );
    let proficiency_bonus =
        systems::helpers::get_component::<ChallengeRating>(world, fanatic).proficiency_bonus();
    let bonus = check.roll().total_modifier()
        + i32::from(check.proficiency().unwrap().bonus(proficiency_bonus));
    assert_eq!(bonus, 4);
}

#[test]
fn the_block_s_own_ability_sets_the_save_dc() {
    // Wisdom 8 under Charisma 13: 8 - 1 + 2, never the better ability's 11
    let (engine_state, monster) = changed(|block| block.abilities.wisdom = 8);
    assert_eq!(common::spell_save_dc(&engine_state, monster), 9);

    let (engine_state, monster) = changed(|block| {
        block.abilities.wisdom = 8;
        spellcasting(block).ability = Ability::Charisma;
    });
    assert_eq!(common::spell_save_dc(&engine_state, monster), 11);
}

#[test]
fn hold_person_paralyzes_on_a_failed_dc_12_wisdom_save() {
    let mut scenario = fanatic_and_fighter(D20CheckOutcome::Failure);
    hold(&mut scenario, "fanatic");
    scenario
        .probe("fighter")
        .assert_effect(HELD)
        .assert_effect("effect.condition.paralyzed");
    scenario.probe("fanatic").assert_concentration(HELD);
    scenario
        .event_filter()
        .actor("fighter")
        .d20_dc(WISDOM_SAVE, 12)
        .assert_event();
}

#[test]
fn a_successful_save_leaves_no_effect_and_the_use_is_spent() {
    let mut scenario = fanatic_and_fighter(D20CheckOutcome::Success);
    hold(&mut scenario, "fanatic");
    scenario.probe("fighter").assert_no_effect(HELD);
    scenario
        .probe("fanatic")
        .assert_resource(HOLD_PERSON_USES, Operator::Equal(0));
}

#[test]
fn the_fanatic_holds_no_one_once_it_falls() {
    let mut scenario = fanatic_and_fighter(D20CheckOutcome::Failure);
    hold(&mut scenario, "fanatic");
    let hit_points = scenario.probe("fanatic").hp();
    scenario
        .probe("fanatic")
        .damage(hit_points, DamageType::Slashing);
    scenario.probe("fighter").assert_no_effect(HELD);
}

#[test]
fn hold_person_is_once_a_day_and_returns_on_a_long_rest() {
    let mut scenario = fanatic_and_fighter(D20CheckOutcome::Success);
    scenario
        .probe("fanatic")
        .assert_action_available(HOLD_PERSON);
    hold(&mut scenario, "fanatic");

    next_turn(&mut scenario, "fanatic");
    scenario
        .probe("fanatic")
        .assert_action_unavailable(HOLD_PERSON);
    scenario.probe("fanatic").rest(RestKind::Short);
    next_turn(&mut scenario, "fanatic");
    scenario
        .probe("fanatic")
        .assert_action_unavailable(HOLD_PERSON);

    scenario.probe("fanatic").rest(RestKind::Long);
    next_turn(&mut scenario, "fanatic");
    scenario
        .probe("fanatic")
        .assert_action_available(HOLD_PERSON);
}

#[test]
fn each_fanatic_has_its_own_uses() {
    let mut scenario = fanatic_and_fighter(D20CheckOutcome::Success);
    scenario
        .spawn_monster("second", "monster.cultist_fanatic")
        .position([0.0, 0.0, 3.0], true)
        .spawn();
    hold(&mut scenario, "fanatic");
    scenario
        .probe("second")
        .assert_action_available(HOLD_PERSON);
    hold(&mut scenario, "second");
}

#[test]
fn light_is_cast_at_will_and_shines() {
    let mut scenario = fanatic_and_fighter(D20CheckOutcome::Success);
    for _ in 0..3 {
        scenario.probe("fanatic").act("action.light").perform();
        next_turn(&mut scenario, "fanatic");
    }
    scenario
        .probe("fanatic")
        .assert_effect("effect.spell.light")
        .assert_action_available("action.light")
        .assert_action_available("action.thaumaturgy");
}

#[test]
fn a_spell_is_cast_at_its_lowest_level_unless_the_block_names_another() {
    let (engine_state, monster) = changed(|_| {});
    let hold_person = casts(&engine_state, monster, HOLD_PERSON);
    let levels: Vec<u8> = hold_person
        .iter()
        .map(|(context, _)| context.spell.as_ref().unwrap().level)
        .collect();
    assert_eq!(levels, [2]);

    // "Hold Person (level 3 version)"
    let (engine_state, monster) = changed(|block| spellcasting(block).spells[3].level = Some(3));
    let hold_person = casts(&engine_state, monster, HOLD_PERSON);
    assert_eq!(hold_person.len(), 1);
    let (context, cost) = &hold_person[0];
    assert_eq!(context.spell.as_ref().unwrap().level, 3);
    assert!(cost.contains_key(&ResourceId::from(HOLD_PERSON_USES)));
}

/// A cantrip whose dice or beams grow with the caster's level: a creature has no levels, so its
/// Challenge Rating stands for them, as it does for its Proficiency Bonus.
#[test]
fn a_block_s_cantrip_grows_with_its_challenge_rating() {
    let beams = |rating: ChallengeRating| {
        let (engine_state, monster) = changed(|block| {
            block.challenge_rating = rating;
            let eldritch_blast = StatBlockSpell::new(SpellId::from("spell.eldritch_blast"));
            spellcasting(block).spells.push(eldritch_blast);
        });
        let (context, _) = casts(&engine_state, monster, "action.eldritch_blast").remove(0);
        let targeting = systems::actions::targeting_context(
            &engine_state.world,
            monster,
            &ActionId::from("action.eldritch_blast"),
            &context,
        );
        match targeting.kind {
            TargetingKind::Multiple { max_targets, .. } => max_targets,
            kind => panic!("Eldritch Blast aims {kind:?}"),
        }
    };
    assert_eq!(beams(ChallengeRating::Quarter), 1);
    assert_eq!(beams(ChallengeRating::Full(2)), 1);
    assert_eq!(beams(ChallengeRating::Full(5)), 2);
}

#[test]
fn a_ritual_is_no_way_around_the_uses_a_day() {
    let (engine_state, monster) = changed(|block| {
        spellcasting(block).spells.push(StatBlockSpell {
            uses: Some(StatBlockSpellUses {
                resource: ResourceId::from(HOLD_PERSON_USES),
                per_day: 1,
            }),
            ..StatBlockSpell::new(SpellId::from("spell.detect_magic"))
        });
    });
    let detect_magic = casts(&engine_state, monster, "action.detect_magic");
    assert_eq!(detect_magic.len(), 1);
    assert!(
        detect_magic[0]
            .1
            .contains_key(&ResourceId::from(HOLD_PERSON_USES))
    );
}

#[test]
fn spells_that_name_one_resource_share_its_uses() {
    // The Priest's Divine Aid (3/Day): one of several spells each time
    let uses = StatBlockSpellUses {
        resource: ResourceId::from(HOLD_PERSON_USES),
        per_day: 3,
    };
    let (engine_state, monster) = changed(|block| {
        spellcasting(block).spells = ["spell.bless", "spell.healing_word"]
            .map(|spell| StatBlockSpell {
                uses: Some(uses.clone()),
                ..StatBlockSpell::new(SpellId::from(spell))
            })
            .to_vec();
    });
    let left = systems::helpers::get_component::<ResourceMap>(&engine_state.world, monster)
        .get(&uses.resource)
        .unwrap()
        .current_uses();
    assert_eq!(left, [ResourceAmount::Flat(3)]);
    for spell in ["action.bless", "action.healing_word"] {
        assert!(
            casts(&engine_state, monster, spell)[0]
                .1
                .contains_key(&uses.resource)
        );
    }
}

#[test]
fn a_saved_fanatic_still_knows_its_spells_and_what_it_spent() {
    let mut scenario = fanatic_and_fighter(D20CheckOutcome::Success);
    hold(&mut scenario, "fanatic");
    next_turn(&mut scenario, "fanatic");
    let entity = scenario.entity("fanatic");
    let save = scenario
        .save_to_target(SaveFileTarget::String)
        .expect("nothing blocks the save");
    scenario
        .load_from_source(save, LoadPolicy::Strict, false)
        .expect("the save loads");
    let spellbook =
        systems::helpers::get_component_clone::<Spellbook>(&scenario.engine_state.world, entity);
    assert_eq!(
        spellbook.stat_block().unwrap().spells[0].id,
        SpellId::from("spell.light")
    );
    scenario
        .probe("fanatic")
        .assert_action_available("action.light")
        .assert_action_unavailable(HOLD_PERSON);
}

#[test]
fn the_brain_casts_hold_person_and_never_more_often_than_it_can() {
    let mut cast = 0;
    for seed in 0..12 {
        rng::seed(seed);
        let mut scenario = fanatic_and_fighter(D20CheckOutcome::Success);
        scenario
            .encounter()
            .initiative_order(vec!["fighter", "fanatic"])
            .build();
        for _ in 0..8 {
            if !scenario.probe("fighter").is_alive() {
                break;
            }
            scenario.probe("fighter").end_turn();
            for _ in 0..100 {
                scenario.update(0.1);
            }
        }
        let holds = scenario
            .event_filter()
            .action_performed(HOLD_PERSON)
            .filter()
            .len();
        assert!(holds <= 1, "seed {seed}: {holds} casts of Hold Person");
        cast += holds;
    }
    assert!(cast > 0, "the brain never cast Hold Person");
}
