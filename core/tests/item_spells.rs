//! Casting a spell from an item (SRD 5.2.1, Magic Items, Spells and Spell Scroll;
//! nat20-table's Things design, rules Cs1 and Sc1): `systems::item_spells`, with
//! the Wand of Magic Missiles, the Circlet of Blasting and the Spell Scrolls.

use nat20_core::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::action::{ActionContext, AttackRollProvider, SavingThrowProvider},
        d20::{D20CheckDC, D20CheckKind, D20CheckOutcome},
        id::{ActionId, ItemId, SpellId},
        items::equipment::slots::EquipmentSlot,
        modifier::ModifierSource,
        resource::ResourceAmountMap,
        saving_throw::SavingThrowKind,
        spells::spellbook::{GrantedSpellSource, SpellSource, Spellbook},
    },
    engine::event::EventKind,
    systems::{self, actions::ActionUsabilityError},
    test_utils::scenario::Scenario,
};

const WAND: &str = "item.wand_of_magic_missiles";
const CIRCLET: &str = "item.circlet_of_blasting";
const MAGIC_MISSILE_SCROLL: &str = "item.spell_scroll_magic_missile";
const FIRE_BOLT_SCROLL: &str = "item.spell_scroll_fire_bolt";
const SCORCHING_RAY_SCROLL: &str = "item.spell_scroll_scorching_ray";
const MAGIC_MISSILE: &str = "spell.magic_missile";
const SCORCHING_RAY: &str = "spell.scorching_ray";
const FIRE_BOLT: &str = "spell.fire_bolt";

/// A fighter and a wizard side by side, a goblin in front of them
fn table() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("fighter", "hero.fighter")
        .position([0.0, 0.0, 0.0], true)
        .spawn();
    scenario
        .spawn_hero("wizard", "hero.wizard")
        .position([0.0, 0.0, 1.5], true)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .position([6.0, 0.0, 0.0], true)
        .spawn();
    scenario
}

fn spell_action(spell: &str) -> ActionId {
    nat20_core::registry::registry::SpellsRegistry::get(&SpellId::from(spell))
        .unwrap()
        .action()
        .id()
        .clone()
}

/// The casts of `spell` the creature has from `item`, by level, with their costs
fn casts_from(
    scenario: &Scenario,
    who: &str,
    spell: &str,
    item: &str,
) -> Vec<(ActionContext, ResourceAmountMap)> {
    let actions = systems::actions::all_actions(&scenario.engine_state, scenario.entity(who));
    let mut casts: Vec<_> = actions
        .get(&spell_action(spell))
        .map(|casts| {
            casts
                .iter()
                .filter(|(context, _)| {
                    context
                        .spell
                        .as_ref()
                        .and_then(|spell| systems::item_spells::item_of(&spell.source))
                        == Some(&ItemId::from(item))
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    casts.sort_by_key(|(context, _)| context.spell.as_ref().unwrap().level);
    casts
}

fn left(scenario: &Scenario, item: &str) -> u32 {
    systems::charges::left(&scenario.engine_state, &ItemId::from(item)).unwrap()
}

fn usable(
    scenario: &Scenario,
    who: &str,
    spell: &str,
    (context, cost): &(ActionContext, ResourceAmountMap),
) -> Result<(), ActionUsabilityError> {
    systems::actions::action_usable(
        &scenario.engine_state,
        scenario.entity(who),
        &spell_action(spell),
        None,
        context,
        cost,
        &[],
    )
}

/// Casts `spell` from `item` at `level` on the goblin, then ends the turn, which
/// outside a fight gives back the Action
fn cast(scenario: &mut Scenario, who: &str, spell: &str, item: &str, level: u8) {
    let item = ItemId::from(item);
    scenario
        .act(who, spell_action(spell))
        .context_filter(move |context, _| {
            context.spell.as_ref().is_some_and(|spell| {
                spell.level == level && systems::item_spells::item_of(&spell.source) == Some(&item)
            })
        })
        .target_entities(vec!["goblin"; 3])
        .perform();
    scenario.probe(who).end_turn();
    // These tests are about the item, not the goblin: it stands up for the next
    scenario.probe("goblin").revive();
}

fn count(scenario: &Scenario, who: &str, item: &str) -> usize {
    systems::inventory::item_count(
        &scenario.engine_state.world,
        scenario.entity(who),
        &ItemId::from(item),
    )
}

#[test]
fn the_wand_casts_magic_missile_at_one_level_a_charge_up_to_three() {
    let mut scenario = table();
    scenario.probe("fighter").give_item(WAND);
    let casts = casts_from(&scenario, "fighter", MAGIC_MISSILE, WAND);
    let levels: Vec<u8> = casts
        .iter()
        .map(|(context, _)| context.spell.as_ref().unwrap().level)
        .collect();
    assert_eq!(levels, [1, 2, 3]);
    // No spell slot: the spell's own Action only
    for (_, cost) in &casts {
        assert!(
            !cost.contains_key(&"resource.spell_slot".into()),
            "{cost:?}"
        );
    }
    assert_eq!(left(&scenario, WAND), 7);

    cast(&mut scenario, "fighter", MAGIC_MISSILE, WAND, 3);
    cast(&mut scenario, "fighter", MAGIC_MISSILE, WAND, 2);
    assert_eq!(left(&scenario, WAND), 2);
    let spent: Vec<u32> = scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::ChargesSpent { spent, .. } => Some(*spent),
            _ => None,
        })
        .collect();
    assert_eq!(spent, [3, 2]);
    let casts = casts_from(&scenario, "fighter", MAGIC_MISSILE, WAND);
    assert_eq!(
        usable(&scenario, "fighter", MAGIC_MISSILE, &casts[2]),
        Err(ActionUsabilityError::NotEnoughCharges {
            item: ItemId::from(WAND),
            left: 2
        })
    );
    assert_eq!(
        usable(&scenario, "fighter", MAGIC_MISSILE, &casts[1]),
        Ok(())
    );
    // The wand is kept
    assert_eq!(count(&scenario, "fighter", WAND), 1);
}

#[test]
fn the_wands_last_charge_rolls_to_destroy_it() {
    let mut scenario = table();
    scenario.probe("fighter").give_item(WAND);
    for level in [3, 3, 1] {
        cast(&mut scenario, "fighter", MAGIC_MISSILE, WAND, level);
    }
    let destroyed = scenario
        .engine_state
        .event_log
        .events
        .iter()
        .find_map(|event| match &event.kind {
            EventKind::LastChargeRolled { destroyed, .. } => Some(*destroyed),
            _ => None,
        })
        .expect("the last charge rolls");
    // On a 1 the wand is gone (and a wand found later is a full one); else it
    // stays, empty until dawn
    if destroyed {
        assert_eq!(count(&scenario, "fighter", WAND), 0);
    } else {
        assert_eq!(count(&scenario, "fighter", WAND), 1);
        assert_eq!(left(&scenario, WAND), 0);
    }
}

#[test]
fn the_circlet_casts_only_while_worn_with_its_own_aim_once_a_day() {
    let mut scenario = table();
    scenario.probe("fighter").give_item(CIRCLET);
    assert!(casts_from(&scenario, "fighter", SCORCHING_RAY, CIRCLET).is_empty());

    scenario.probe("fighter").equip(CIRCLET);
    let casts = casts_from(&scenario, "fighter", SCORCHING_RAY, CIRCLET);
    assert_eq!(casts.len(), 1);
    let (context, _) = &casts[0];
    assert_eq!(context.spell.as_ref().unwrap().level, 2);
    assert_eq!(context.equipped_slot(), Some(&EquipmentSlot::Headwear));

    // +5 to hit, in place of the fighter's own (it has no casting class)
    let fighter = scenario.entity("fighter");
    let goblin = scenario.entity("goblin");
    let world = &scenario.engine_state.world;
    let (_, check) = systems::helpers::get_component::<Spellbook>(world, fighter)
        .attack_roll(world, fighter, goblin, context);
    let roll = check.roll_hooks(&scenario.engine_state, fighter);
    assert_eq!(roll.total_modifier(), 5);

    cast(&mut scenario, "fighter", SCORCHING_RAY, CIRCLET, 2);
    assert_eq!(left(&scenario, CIRCLET), 0);
    assert_eq!(
        usable(&scenario, "fighter", SCORCHING_RAY, &casts[0]),
        Err(ActionUsabilityError::NotEnoughCharges {
            item: ItemId::from(CIRCLET),
            left: 0
        })
    );
    systems::charges::regain_at_dawn(&mut scenario.engine_state);
    assert_eq!(left(&scenario, CIRCLET), 1);
    assert_eq!(
        usable(&scenario, "fighter", SCORCHING_RAY, &casts[0]),
        Ok(())
    );
}

#[test]
fn a_scroll_reads_only_for_a_creature_with_its_spell_on_a_list_and_crumbles() {
    let mut scenario = table();
    for who in ["fighter", "wizard"] {
        scenario.probe(who).give_item(MAGIC_MISSILE_SCROLL);
    }
    assert!(casts_from(&scenario, "fighter", MAGIC_MISSILE, MAGIC_MISSILE_SCROLL).is_empty());
    let casts = casts_from(&scenario, "wizard", MAGIC_MISSILE, MAGIC_MISSILE_SCROLL);
    assert_eq!(casts.len(), 1);
    assert!(!casts[0].1.contains_key(&"resource.spell_slot".into()));

    cast(
        &mut scenario,
        "wizard",
        MAGIC_MISSILE,
        MAGIC_MISSILE_SCROLL,
        1,
    );
    assert_eq!(count(&scenario, "wizard", MAGIC_MISSILE_SCROLL), 0);
    assert!(casts_from(&scenario, "wizard", MAGIC_MISSILE, MAGIC_MISSILE_SCROLL).is_empty());
    // The fighter's copy stays, unread
    assert_eq!(count(&scenario, "fighter", MAGIC_MISSILE_SCROLL), 1);
}

#[test]
fn a_scrolls_attack_bonus_and_save_dc_are_its_own() {
    let mut scenario = table();
    scenario.probe("wizard").give_item(FIRE_BOLT_SCROLL);
    let casts = casts_from(&scenario, "wizard", FIRE_BOLT, FIRE_BOLT_SCROLL);
    assert_eq!(casts.len(), 1);
    let (context, _) = &casts[0];
    assert_eq!(context.spell.as_ref().unwrap().level, 0);

    let wizard = scenario.entity("wizard");
    let goblin = scenario.entity("goblin");
    let world = &scenario.engine_state.world;
    let spellbook = systems::helpers::get_component::<Spellbook>(world, wizard);
    let (_, check) = spellbook.attack_roll(world, wizard, goblin, context);
    let roll = check.roll_hooks(&scenario.engine_state, wizard);
    assert_eq!(roll.total_modifier(), 5);
    let D20CheckDC::SavingThrow { dc, .. } = spellbook.saving_throw(
        world,
        wizard,
        context,
        SavingThrowKind::Ability(Ability::Dexterity),
    ) else {
        panic!("a saving throw")
    };
    assert_eq!(dc.total(), 13);
    assert!(dc.contains_key(&ModifierSource::Item(ItemId::from(FIRE_BOLT_SCROLL))));
}

#[test]
fn an_item_that_states_no_numbers_casts_with_its_users() {
    let scenario = table();
    let wand = ItemId::from(WAND);
    let context = ActionContext::spell(
        SpellId::from(MAGIC_MISSILE),
        SpellSource::Granted {
            source: GrantedSpellSource::Item(wand),
            level: 1,
        },
        1,
    );
    let world = &scenario.engine_state.world;
    let save_dc = |who: &str| {
        let entity = scenario.entity(who);
        let spellbook = systems::helpers::get_component::<Spellbook>(world, entity);
        match spellbook.saving_throw(
            world,
            entity,
            &context,
            SavingThrowKind::Ability(Ability::Dexterity),
        ) {
            D20CheckDC::SavingThrow { dc, .. } => dc.total(),
            other => panic!("{other:?}"),
        }
    };
    // A fighter has no casting class: 8 + 0 + its Proficiency Bonus of 2
    assert_eq!(save_dc("fighter"), 10);
    // A wizard casts with Intelligence: 8 + its modifier + 2
    let wizard = scenario.entity("wizard");
    let intelligence = systems::helpers::get_component::<AbilityScoreMap>(world, wizard)
        .ability_modifier(&Ability::Intelligence)
        .total();
    assert_eq!(save_dc("wizard"), 10 + intelligence);
}

/// The reading checks the creature has made: their DCs and whether each passed
fn reading_checks(scenario: &Scenario, who: &str) -> Vec<(D20CheckDC, bool)> {
    let entity = scenario.entity(who);
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::D20CheckResolved { actor, result, dc }
                if actor.id() == entity && matches!(dc, D20CheckDC::Ability { .. }) =>
            {
                Some((dc.clone(), result.is_success(dc)))
            }
            _ => None,
        })
        .collect()
}

fn attacks_by(scenario: &Scenario, who: &str) -> usize {
    let entity = scenario.entity(who);
    scenario
        .engine_state
        .event_log
        .events
        .iter()
        .filter(|event| {
            matches!(
                &event.kind,
                EventKind::D20CheckPerformed { actor, dc: D20CheckDC::AttackRoll { .. }, .. }
                    if actor.id() == entity
            )
        })
        .count()
}

#[test]
fn a_scroll_of_a_level_the_reader_can_cast_takes_no_reading_check() {
    let mut scenario = table();
    scenario.probe("wizard").give_item(MAGIC_MISSILE_SCROLL);
    cast(
        &mut scenario,
        "wizard",
        MAGIC_MISSILE,
        MAGIC_MISSILE_SCROLL,
        1,
    );
    assert!(reading_checks(&scenario, "wizard").is_empty());
}

#[test]
fn a_scroll_above_the_readers_level_casts_on_a_passed_reading_check() {
    let mut scenario = table();
    scenario.probe("wizard").give_item(SCORCHING_RAY_SCROLL);
    let casts = casts_from(&scenario, "wizard", SCORCHING_RAY, SCORCHING_RAY_SCROLL);
    assert_eq!(casts.len(), 1);
    assert_eq!(casts[0].0.spell.as_ref().unwrap().level, 2);

    scenario.probe("wizard").d20_force_outcome(
        D20CheckKind::Ability(Ability::Intelligence),
        D20CheckOutcome::Success,
    );
    cast(
        &mut scenario,
        "wizard",
        SCORCHING_RAY,
        SCORCHING_RAY_SCROLL,
        2,
    );

    let checks = reading_checks(&scenario, "wizard");
    assert_eq!(checks.len(), 1);
    let (D20CheckDC::Ability { ability, dc }, passed) = &checks[0] else {
        unreachable!()
    };
    assert_eq!(*ability, Ability::Intelligence);
    assert_eq!(dc.total(), 12, "DC 10 plus the spell's level");
    assert!(passed);
    assert_eq!(count(&scenario, "wizard", SCORCHING_RAY_SCROLL), 0);
    // Scorching Ray's three rays, each its own attack roll, at the scroll's +5
    assert_eq!(attacks_by(&scenario, "wizard"), 3);
}

#[test]
fn a_failed_reading_check_loses_the_spell_with_no_other_effect() {
    let mut scenario = table();
    scenario.probe("wizard").give_item(SCORCHING_RAY_SCROLL);
    scenario.probe("wizard").d20_force_outcome(
        D20CheckKind::Ability(Ability::Intelligence),
        D20CheckOutcome::Failure,
    );
    cast(
        &mut scenario,
        "wizard",
        SCORCHING_RAY,
        SCORCHING_RAY_SCROLL,
        2,
    );

    let checks = reading_checks(&scenario, "wizard");
    assert_eq!(checks.len(), 1);
    assert!(!checks[0].1);
    assert_eq!(count(&scenario, "wizard", SCORCHING_RAY_SCROLL), 0);
    assert_eq!(attacks_by(&scenario, "wizard"), 0);
}
