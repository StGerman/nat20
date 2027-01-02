//! Helpers shared by the SRD bestiary's batch test files: the seed, a spawned
//! block, and the attack and save DC comparison of rule B5.

#![allow(dead_code)]

use std::{collections::HashMap, fs, path::PathBuf};

use hecs::Entity;
use nat20_core::{
    components::{
        ability::Ability,
        actions::action::{
            ActionCondition, ActionContext, ActionPayloadComponent, AttackRollProvider,
            DamageOnFailure, SavingThrowProvider,
        },
        d20::D20CheckDC,
        id::{ActionId, EffectId, MonsterId},
        items::equipment::slots::EquipmentSlot,
        level::{ChallengeRating, Level},
        saving_throw::SavingThrowKind,
        skill::Skill,
        spells::spellbook::{GrantedSpellSource, SpellSource, Spellbook},
    },
    engine::engine_state::EngineState,
    registry::registry::{ActionsRegistry, EffectsRegistry, rules},
    systems,
    test_utils::fixtures,
};
use serde_json::Value;

pub fn seed() -> HashMap<String, Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/srd-5.2.1-monsters.json");
    let seed: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    seed["monsters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["id"].as_str().unwrap().to_string(), row.clone()))
        .collect()
}

pub fn spawn(engine_state: &mut EngineState, block: &str) -> Entity {
    let id = MonsterId::new("nat20_core", format!("monster.{block}").as_str());
    systems::monsters::spawn(engine_state, &id).unwrap_or_else(|error| panic!("{block}: {error}"))
}

/// The lowest and highest a damage expression can deal: `1d6 + 3` is (4, 9).
pub fn range(dice: &str) -> (i32, i32) {
    let text = dice.replace('\u{2212}', "-").replace(' ', "");
    let (dice, flat) = match text.find(['+', '-']) {
        Some(at) => (&text[..at], text[at..].parse::<i32>().unwrap()),
        None => (text.as_str(), 0),
    };
    match dice.split_once('d') {
        Some((count, size)) => {
            let (count, size) = (count.parse::<i32>().unwrap(), size.parse::<i32>().unwrap());
            (count + flat, count * size + flat)
        }
        None => {
            let flat = dice.parse::<i32>().unwrap() + flat;
            (flat, flat)
        }
    }
}

/// The equipped weapon named `entry` of the given kind, in either hand: its slot
/// and context.
pub fn weapon_slot(
    engine_state: &EngineState,
    monster: Entity,
    kind: &str,
    entry: &str,
) -> (EquipmentSlot, ActionContext) {
    let slots = match kind {
        // A melee weapon with the Thrown property: compared in its melee form,
        // whose bonus and damage the thrown form shares. The Wereboar's Javelin is in
        // a ranged slot: its tusks fill the melee ones.
        "melee" => &[EquipmentSlot::MeleeMainHand, EquipmentSlot::MeleeOffHand][..],
        "melee_or_ranged" => EquipmentSlot::weapon_slots(),
        "ranged" => &[EquipmentSlot::RangedMainHand, EquipmentSlot::RangedOffHand],
        other => panic!("{entry}: attack kind {other} is not compared yet"),
    };
    let loadout = systems::loadout::loadout(&engine_state.world, monster);
    let slot = *slots
        .iter()
        .find(|slot| {
            loadout
                .weapon_in_hand(slot)
                .is_some_and(|weapon| weapon.item().name == entry)
        })
        .unwrap_or_else(|| panic!("{entry}: no {kind} weapon of that name in hand"));
    let context = if slot.is_melee() {
        ActionContext::melee_weapon(slot)
    } else {
        ActionContext::ranged_weapon(slot)
    };
    (slot, context)
}

/// The attack riders of the block's effects that call for a saving throw: the
/// name of the weapon each is bound to, its saving throw and its DC, as the
/// engine holds them. A rider with no save (the Brown Bear's Claw) has no DC for
/// the seed to state, so it is left out here and has its own tests.
pub fn attack_riders(engine_state: &EngineState, monster: Entity) -> Vec<(String, Value, i32)> {
    systems::effects::effects(&engine_state.world, monster)
        .values()
        .filter_map(|instance| instance.effect().attack_rider.clone())
        .filter_map(|rider| {
            let loadout = systems::loadout::loadout(&engine_state.world, monster);
            let weapon = EquipmentSlot::weapon_slots()
                .iter()
                .filter_map(|slot| loadout.weapon_in_hand(slot))
                .find(|weapon| rider.weapon.as_ref() == Some(&weapon.item().id))
                .unwrap_or_else(|| {
                    panic!(
                        "{}: the rider's weapon is not in hand",
                        rider.weapon.as_ref().unwrap()
                    )
                })
                .item()
                .name
                .clone();
            let (saving_throw, dc) = rider.saving_throw.zip(rider.dc)?;
            let ability = Value::from(saving_throw.to_string().to_lowercase());
            Some((weapon, ability, dc))
        })
        .collect()
}

/// The extra damage of the block's riders on the weapon named `entry` (dice and
/// type), leaving out dice that replace the weapon's own (the Goat's Ram).
pub fn rider_extra_damage(
    engine_state: &EngineState,
    monster: Entity,
    entry: &str,
) -> Vec<(String, Value)> {
    let loadout = systems::loadout::loadout(&engine_state.world, monster);
    systems::effects::effects(&engine_state.world, monster)
        .values()
        .filter_map(|instance| instance.effect().attack_rider.clone())
        .filter(|rider| {
            EquipmentSlot::weapon_slots()
                .iter()
                .filter_map(|slot| loadout.weapon_in_hand(slot))
                .any(|weapon| {
                    rider.weapon.as_ref() == Some(&weapon.item().id) && weapon.item().name == entry
                })
        })
        .filter_map(|rider| rider.damage)
        .filter(|damage| !damage.replaces)
        .map(|damage| {
            (
                damage.dice.to_string(),
                serde_json::to_value(damage.damage_type).unwrap(),
            )
        })
        .collect()
}

/// Compares each block's attacks (bonus, damage dice and type, as the engine
/// derives them from its weapon) and each seed save (the `attack_rider` on the
/// attack it names: ability and DC; or the action that carries it: ability, DC,
/// damage dice and type, and half damage on a success) with its seed row (rule B5). Block id ->
/// seed row.
pub fn attacks_match_the_srd(blocks: &[(&str, &str)]) {
    let seed = seed();
    let mut engine_state = fixtures::engine::engine_state();
    for (block, row) in blocks {
        let expected = &seed[*row];
        let monster = spawn(&mut engine_state, block);
        attacks_match(&engine_state, monster, block, expected);

        let entries = account_entries(block);
        saves_match(&engine_state, monster, block, &entries, expected);
        escape_dcs_match(&engine_state, monster, block, &entries, expected);
        check_dcs_match(&engine_state, monster, block, &entries, expected);

        // A dropped entry (the Sea Hag's Coven Magic, the Doppelganger's Read
        // Thoughts) has no DC to compare
        for spell in expected["spell_save_dcs"].as_array().unwrap() {
            let entry = spell["entry"].as_str().unwrap();
            if let Some(carrier) = entries.get(entry) {
                assert_eq!(carrier, "spellcasting", "{block} {entry}");
                assert_eq!(
                    i64::from(spell_save_dc(&engine_state, monster)),
                    spell["dc"].as_i64().unwrap(),
                    "{block} {entry} spell save DC"
                );
            }
        }
    }
}

/// A cast of the first spell of the monster's stat block.
pub fn stat_block_cast(engine_state: &EngineState, monster: Entity) -> ActionContext {
    let spellbook = systems::helpers::get_component::<Spellbook>(&engine_state.world, monster);
    let spell = &spellbook.stat_block().expect("spellcasting").spells[0];
    ActionContext::spell(
        spell.id.clone(),
        SpellSource::Granted {
            source: GrantedSpellSource::StatBlock,
            level: spell.cast_level(),
        },
        spell.cast_level(),
    )
}

/// The save DC of the spells the monster's stat block casts.
pub fn spell_save_dc(engine_state: &EngineState, monster: Entity) -> i32 {
    let world = &engine_state.world;
    match systems::helpers::get_component::<Spellbook>(world, monster).saving_throw(
        world,
        monster,
        &stat_block_cast(engine_state, monster),
        SavingThrowKind::Ability(Ability::Wisdom),
    ) {
        D20CheckDC::SavingThrow { dc, .. } => dc.total(),
        other => panic!("not a saving throw: {other:?}"),
    }
}

/// The damage parts of a seed row, each as its lowest, its highest and its type.
fn damage_parts(parts: &Value) -> Vec<(i32, i32, Value)> {
    parts
        .as_array()
        .unwrap()
        .iter()
        .map(|part| {
            let (min, max) = range(part["dice"].as_str().unwrap());
            (min, max, part["type"].clone())
        })
        .collect()
}

/// Each attack's bonus, damage and conditional extra damage.
fn attacks_match(engine_state: &EngineState, monster: Entity, block: &str, expected: &Value) {
    let proficiency_bonus =
        systems::helpers::get_component::<ChallengeRating>(&engine_state.world, monster)
            .proficiency_bonus();

    for attack in expected["attacks"].as_array().unwrap() {
        let entry = attack["entry"].as_str().unwrap();
        let kind = attack["kind"].as_str().unwrap();
        let (slot, context) = weapon_slot(engine_state, monster, kind, entry);

        let world = &engine_state.world;
        let (_, check) = systems::loadout::loadout(world, monster)
            .attack_roll(world, monster, monster, &context);
        let bonus = check.roll().total_modifier()
            + check
                .proficiency()
                .map_or(0, |p| i32::from(p.bonus(proficiency_bonus)));
        assert_eq!(
            i64::from(bonus),
            attack["bonus"].as_i64().unwrap(),
            "{block} {entry} attack bonus"
        );

        let derived: Vec<(i32, i32, Value)> =
            systems::loadout::weapon_damage_roll(world, monster, &slot)
                .min_max_rolls()
                .into_iter()
                .map(|(min, max, damage_type)| {
                    (min, max, serde_json::to_value(damage_type).unwrap())
                })
                .collect();
        let stated: Vec<(i32, i32, Value)> = damage_parts(&attack["damage"]);
        assert_eq!(derived, stated, "{block} {entry} damage");
        // Conditional extra damage (the Boar's Gore after a charge: "an extra
        // 3 (1d6) Piercing damage") is the damage of a rider on that weapon
        let extra: Vec<(i32, i32, Value)> = rider_extra_damage(engine_state, monster, entry)
            .into_iter()
            .map(|(dice, damage_type)| {
                let (min, max) = range(&dice);
                (min, max, damage_type)
            })
            .collect();
        let stated_extra: Vec<(i32, i32, Value)> = attack
            .get("extra_damage")
            .map_or_else(Vec::new, damage_parts);
        assert_eq!(extra, stated_extra, "{block} {entry} extra damage");
    }
}

/// Each save the seed states is a rider on the attack it names, or the
/// saving throw of the action the account file names for it, with the same
/// ability and DC; a rider the seed doesn't state fails too.
fn saves_match(
    engine_state: &EngineState,
    monster: Entity,
    block: &str,
    entries: &HashMap<String, String>,
    expected: &Value,
) {
    let mut riders = attack_riders(engine_state, monster);
    for save in expected["saves"].as_array().unwrap() {
        let entry = save["entry"].as_str().unwrap();
        // A save at a DC plus the damage taken (Undead Fortitude) is the
        // `undead_fortitude` of the effect the account file names for it
        if save["plus_damage_taken"] == Value::Bool(true) {
            let (ability, dc) = fortitude_save(entries, block, entry);
            assert_eq!(ability, save["ability"], "{block} {entry} save ability");
            assert_eq!(
                i64::from(dc),
                save["dc"].as_i64().unwrap(),
                "{block} {entry} save DC before the damage taken"
            );
            continue;
        }
        let (ability, dc) = match riders.iter().position(|(weapon, _, _)| weapon == entry) {
            Some(at) => {
                let (_, ability, dc) = riders.remove(at);
                (ability, dc)
            }
            None => {
                let save_action = action_save(engine_state, monster, entries, block, entry);
                if let Some(damage) = save.get("damage") {
                    let stated: Vec<(i32, i32, Value)> = damage_parts(damage);
                    assert_eq!(save_action.damage, stated, "{block} {entry} save damage");
                    assert_eq!(
                        Value::from(save_action.half_on_success),
                        save["half_on_success"],
                        "{block} {entry} half damage on a success"
                    );
                }
                (save_action.ability, save_action.dc)
            }
        };
        assert_eq!(ability, save["ability"], "{block} {entry} save ability");
        assert_eq!(
            i64::from(dc),
            save["dc"].as_i64().unwrap(),
            "{block} {entry} save DC"
        );
    }
    assert!(
        riders.is_empty(),
        "{block}: riders not in the seed: {riders:?}"
    );
}

/// Each escape DC the seed states is the grapple of the rider on the
/// attack it names or of the action the account file names; a grapple
/// the seed doesn't state fails too.
fn escape_dcs_match(
    engine_state: &EngineState,
    monster: Entity,
    block: &str,
    entries: &HashMap<String, String>,
    expected: &Value,
) {
    let mut grapples = rider_grapples(engine_state, monster);
    for escape in expected["escape_dcs"].as_array().unwrap() {
        let entry = escape["entry"].as_str().unwrap();
        let dc = match grapples.iter().position(|(weapon, _)| weapon == entry) {
            Some(at) => grapples.remove(at).1,
            None => action_escape_dc(entries, block, entry),
        };
        assert_eq!(
            i64::from(dc),
            escape["dc"].as_i64().unwrap(),
            "{block} {entry} escape DC"
        );
    }
    assert!(
        grapples.is_empty(),
        "{block}: grapples not in the seed: {grapples:?}"
    );
}

/// Each check DC the seed states ends what the rider on the attack it names
/// lays: a default action (one every creature has) whose skill check ends
/// that effect, with the same skill, ability and DC (the Bearded Devil's
/// stanch of the infernal wound). A dropped entry (the Green Hag's Mimicry) has
/// no check to compare.
fn check_dcs_match(
    engine_state: &EngineState,
    monster: Entity,
    block: &str,
    entries: &HashMap<String, String>,
    expected: &Value,
) {
    for check in expected["check_dcs"].as_array().unwrap() {
        let entry = check["entry"].as_str().unwrap();
        if !entries.contains_key(entry) {
            continue;
        }
        let effect = engulfed_effect(&entries[entry])
            .unwrap_or_else(|| rider_effect(engine_state, monster, block, entry));
        let (skill, dc) = effect_check(&effect, block, entry);
        assert_eq!(
            Value::from(skill.to_string().to_lowercase()),
            check["skill"],
            "{block} {entry} check skill"
        );
        assert_eq!(
            Value::from(skill.ability().to_string().to_lowercase()),
            check["ability"],
            "{block} {entry} check ability"
        );
        assert_eq!(
            i64::from(dc),
            check["dc"].as_i64().unwrap(),
            "{block} {entry} check DC"
        );
    }
}

/// The effect a charge leaves on whoever fails its save, `carrier` being that action
/// (the Gelatinous Cube's Engulf).
fn engulfed_effect(carrier: &str) -> Option<EffectId> {
    let action = ActionsRegistry::get(&carrier.parse().ok()?)?;
    action.charge.as_ref()?.effect_on_failure.clone()
}

/// The effect the rider on the weapon named `entry` lays.
fn rider_effect(engine_state: &EngineState, monster: Entity, block: &str, entry: &str) -> EffectId {
    systems::effects::effects(&engine_state.world, monster)
        .values()
        .filter_map(|instance| instance.effect().attack_rider.clone())
        .find(|rider| {
            let loadout = systems::loadout::loadout(&engine_state.world, monster);
            EquipmentSlot::weapon_slots()
                .iter()
                .filter_map(|slot| loadout.weapon_in_hand(slot))
                .any(|weapon| {
                    rider.weapon.as_ref() == Some(&weapon.item().id) && weapon.item().name == entry
                })
        })
        .and_then(|rider| rider.effect)
        .unwrap_or_else(|| panic!("{block} {entry}: no rider effect for the check DC"))
}

/// The skill and DC of the default action whose check ends `effect`.
fn effect_check(effect: &EffectId, block: &str, entry: &str) -> (Skill, i32) {
    for id in &rules().default_actions {
        let Some(action) = ActionsRegistry::get(id) else {
            continue;
        };
        for phase in action.kind.phases(None) {
            let ends = phase.payload.components().iter().any(|component| {
                matches!(component, ActionPayloadComponent::EndCondition(ended) if ended == effect)
            });
            if let (true, ActionCondition::SkillCheck(D20CheckDC::Skill { skill, dc })) =
                (ends, &phase.condition)
            {
                return (*skill, dc.total());
            }
        }
    }
    panic!("{block} {entry}: no default action's check ends {effect}")
}

/// The ability and the DC before the damage taken of the Undead Fortitude the
/// account file names for `entry`.
fn fortitude_save(entries: &HashMap<String, String>, block: &str, entry: &str) -> (Value, i32) {
    let id = entries
        .get(entry)
        .unwrap_or_else(|| panic!("{block}: no account entry for {entry}"));
    let effect = EffectsRegistry::get(&id.parse::<EffectId>().unwrap())
        .unwrap_or_else(|| panic!("{block} {entry}: no effect {id}"));
    let fortitude = effect
        .undead_fortitude
        .as_ref()
        .unwrap_or_else(|| panic!("{block} {entry}: {id} has no undead_fortitude"));
    (
        Value::from(fortitude.saving_throw.to_string().to_lowercase()),
        fortitude.dc_base,
    )
}

/// The block's account file entries: SRD entry name -> carrier id.
pub fn account_entries(block: &str) -> HashMap<String, String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("tests/data/monsters/{block}.test.json"));
    let Ok(text) = fs::read_to_string(path) else {
        return HashMap::new();
    };
    let account: Value = serde_json::from_str(&text).unwrap();
    account["entries"]
        .as_object()
        .map(|entries| {
            entries
                .iter()
                .map(|(name, id)| (name.clone(), id.as_str().unwrap().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn entry_action<'a>(
    entries: &HashMap<String, String>,
    block: &str,
    entry: &str,
) -> &'a nat20_core::components::actions::action::Action {
    let carrier = entries
        .get(entry)
        .unwrap_or_else(|| panic!("{block} {entry}: the seed's DC needs a rider or an action"));
    // An effect whose death runs a save action (the Magmin's Death Burst), or
    // whose aura does (the Sea Hag's Vile Appearance), states that action's save
    let death_action = carrier
        .parse::<EffectId>()
        .ok()
        .and_then(|id| EffectsRegistry::get(&id))
        .and_then(|effect| {
            effect
                .death_action
                .clone()
                .or_else(|| effect.turn_start_aura.clone())
        });
    let id: ActionId = death_action.unwrap_or_else(|| {
        carrier
            .parse()
            .unwrap_or_else(|_| panic!("{block} {entry}: not an action id"))
    });
    nat20_core::registry::registry::ActionsRegistry::get(&id)
        .unwrap_or_else(|| panic!("{block} {entry}: no action {id}"))
}

/// What a save action makes and deals, as the engine evaluates it for the
/// spawned monster.
struct SaveAction {
    ability: Value,
    dc: i32,
    /// Each damage part: lowest and highest roll and damage type.
    damage: Vec<(i32, i32, Value)>,
    /// Whether a successful save still takes half the damage.
    half_on_success: bool,
}

/// The saving throw ability and DC of the action that carries `entry`, and the
/// damage it deals on a failure, as the engine evaluates them for the spawned
/// monster.
fn action_save(
    engine_state: &EngineState,
    monster: Entity,
    entries: &HashMap<String, String>,
    block: &str,
    entry: &str,
) -> SaveAction {
    let action = entry_action(entries, block, entry);
    // A charge (the Centaur Trooper's Trampling Charge) carries its save itself
    if let Some(charge) = &action.charge {
        let bonus = charge.damage.bonus;
        return SaveAction {
            ability: serde_json::to_value(charge.saving_throw).unwrap(),
            dc: charge.dc as i32,
            damage: vec![(
                charge.damage.dice.min_roll() as i32 + bonus,
                charge.damage.dice.max_roll() as i32 + bonus,
                serde_json::to_value(charge.damage.damage_type).unwrap(),
            )],
            half_on_success: charge.half_on_success,
        };
    }
    let phases = action.kind.phases(None);
    let saving_throw = phases
        .iter()
        .find_map(|phase| match &phase.condition {
            ActionCondition::SavingThrow(saving_throw) => Some(saving_throw.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{block} {entry}: the action makes no saving throw"));
    let dc = saving_throw(&engine_state.world, monster, &ActionContext::empty());
    let D20CheckDC::SavingThrow { saving_throw, dc } = dc else {
        panic!("{block} {entry}: not a saving throw DC");
    };
    let ability = Value::from(saving_throw.to_string().to_lowercase());
    let mut damage = Vec::new();
    let mut half_on_success = false;
    for component in phases.iter().flat_map(|phase| phase.payload.components()) {
        if let ActionPayloadComponent::Damage {
            damage: roll,
            damage_on_failure,
            ..
        } = component
        {
            let roll = roll(&engine_state.world, monster, &ActionContext::empty());
            damage.extend(
                roll.min_max_rolls()
                    .into_iter()
                    .map(|(min, max, kind)| (min, max, serde_json::to_value(kind).unwrap())),
            );
            half_on_success |= matches!(damage_on_failure, Some(DamageOnFailure::Half));
        }
    }
    SaveAction {
        ability,
        dc: dc.total(),
        damage,
        half_on_success,
    }
}

/// The escape DC of the grapple the action that carries `entry` lays.
fn action_escape_dc(entries: &HashMap<String, String>, block: &str, entry: &str) -> u8 {
    let action = entry_action(entries, block, entry);
    action
        .kind
        .phases(None)
        .iter()
        .flat_map(|phase| phase.payload.components())
        .find_map(|component| match component {
            // The action's own grapple, or that of the form it lays, which
            // sticks what touches the creature (the Mimic's Adhesive)
            ActionPayloadComponent::Effect(template) => template
                .grapple
                .as_ref()
                .map(|grapple| grapple.escape_dc)
                .or_else(|| {
                    EffectsRegistry::get(&template.effect_id)
                        .and_then(|effect| effect.adhesive.as_ref())
                        .map(|adhesive| adhesive.grapple.escape_dc)
                }),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{block} {entry}: the action lays no grapple"))
}

/// The attack riders of the block's effects that grapple: the name of the weapon
/// each is bound to and its escape DC.
pub fn rider_grapples(engine_state: &EngineState, monster: Entity) -> Vec<(String, u8)> {
    systems::effects::effects(&engine_state.world, monster)
        .values()
        .filter_map(|instance| instance.effect().attack_rider.clone())
        .filter_map(|rider| {
            let escape_dc = rider.grapple.as_ref()?.escape_dc;
            let loadout = systems::loadout::loadout(&engine_state.world, monster);
            let weapon = EquipmentSlot::weapon_slots()
                .iter()
                .filter_map(|slot| loadout.weapon_in_hand(slot))
                .find(|weapon| rider.weapon.as_ref() == Some(&weapon.item().id))?
                .item()
                .name
                .clone();
            Some((weapon, escape_dc))
        })
        .collect()
}
