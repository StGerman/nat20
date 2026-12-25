//! A narrated spell: the engine records the cast and resolves any condition, but
//! the effect is told, not modelled (Prestidigitation's sparks, a warmed cup).
//! One that lasts leaves an effect named for the spell while it lasts, with no
//! rule, so whoever tells the story finds it on the record (N1, N2).

use nat20_core::{
    components::{
        ability::Ability,
        actions::action::{
            ActionConditionResolution, ActionPayload, ActionPayloadComponent, ActionPayloadError,
            ActionResult, ActionResultComponent, NarratedResult, PayloadDelivery,
        },
        d20::{D20CheckKind, D20CheckOutcome},
        health::{hit_points::HitPoints, life_state::LifeStateChange},
        id::{ResourceId, SpeciesId, SpellId},
        saving_throw::SavingThrowKind,
        spells::spellbook::{GrantedSpellSource, SpellSource},
    },
    engine::event::EventKind,
    registry::registry::SpellsRegistry,
    systems,
    test_utils::scenario::{Operator, Scenario},
};
use rstest::rstest;

const PRESTIDIGITATION: &str = "nat20_core::spell.prestidigitation";
const COMMAND: &str = "nat20_core::spell.command";
const PRONE: &str = "nat20_core::effect.condition.prone";
const COMMANDED: &str = "nat20_core::effect.spell.command";

fn id<T: std::str::FromStr>(id: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    id.parse().unwrap()
}

fn grant(scenario: &mut Scenario, handle: &str, spell: &str, level: u8) {
    let entity = scenario.entity(handle);
    systems::spells::add_spell(
        &mut scenario.engine_state,
        entity,
        &id(spell),
        &SpellSource::Granted {
            source: GrantedSpellSource::Species(id::<SpeciesId>("nat20_core::species.dragonborn")),
            level,
        },
    )
    .unwrap();
}

fn narrated_results(scenario: &Scenario, actor: &str, action: &str) -> Vec<ActionResult> {
    scenario
        .event_filter()
        .actor(actor)
        .action_performed(action)
        .filter()
        .into_iter()
        .map(|event| match &event.kind {
            EventKind::ActionResult { result, .. } => result.clone(),
            _ => unreachable!(),
        })
        .collect()
}

#[test]
fn a_narrated_spell_loads_from_the_registry() {
    let spell = SpellsRegistry::get(&id::<SpellId>(PRESTIDIGITATION)).unwrap();
    assert!(spell.is_cantrip());
}

#[test]
fn a_narrated_spell_is_cast_and_recorded_with_no_payload() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("caster", "hero.fighter")
        .level(1)
        .spawn();
    grant(&mut scenario, "caster", PRESTIDIGITATION, 0);

    let action = id::<ResourceId>("nat20_core::resource.action");
    let actions_before = scenario.probe("caster").resource(action.clone());

    scenario
        .probe("caster")
        .assert_action_available("action.prestidigitation")
        .act("action.prestidigitation")
        .target_entity("caster")
        .perform();

    scenario
        .event_filter()
        .actor("caster")
        .action_requested("action.prestidigitation")
        .assert_event();
    let results = narrated_results(&scenario, "caster", "action.prestidigitation");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].target.id(), scenario.entity("caster"));
    assert_eq!(
        results[0].components,
        vec![ActionResultComponent::Narrated(NarratedResult {
            resolution: ActionConditionResolution::Unconditional,
        })]
    );
    assert!(results[0].resolution().is_success());

    scenario
        .probe("caster")
        .assert_resource(action, Operator::Equal(actions_before - 1));
}

#[test]
fn prestidigitation_reaches_another_creature_within_10_feet_only() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("caster", "hero.fighter")
        .level(1)
        .spawn();
    scenario
        .spawn_monster("near", "monster.goblin_warrior")
        .position([2.0, 0.0, 0.0], false)
        .spawn();
    scenario
        // Far enough that the builder can't walk the caster into range either
        .spawn_monster("far", "monster.goblin_warrior")
        .position([100.0, 0.0, 0.0], false)
        .spawn();
    grant(&mut scenario, "caster", PRESTIDIGITATION, 0);

    scenario
        .probe("caster")
        .act("action.prestidigitation")
        .target_entity("far")
        .assert_perform_fails();

    scenario
        .probe("caster")
        .act("action.prestidigitation")
        .target_entity("near")
        .perform();
    let results = narrated_results(&scenario, "caster", "action.prestidigitation");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].target.id(), scenario.entity("near"));
}

/// Command's Wisdom save is rolled and recorded on the narrated result: a made
/// save reads as a failure of the spell, a failed one as a success
#[rstest]
#[case(D20CheckOutcome::CriticalFailure, true)]
#[case(D20CheckOutcome::CriticalSuccess, false)]
fn a_narrated_phase_records_its_saving_throw(#[case] save: D20CheckOutcome, #[case] obeys: bool) {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("caster", "hero.fighter")
        .level(1)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .spawn();
    grant(&mut scenario, "caster", COMMAND, 1);

    scenario.probe("goblin").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom)),
        save,
    );
    scenario
        .probe("caster")
        .act("action.command")
        .variant("variant.command.halt")
        .target_entity("goblin")
        .perform();

    let results = narrated_results(&scenario, "caster", "action.command");
    let narrated: Vec<_> = results
        .iter()
        .filter(|result| {
            matches!(
                result.components.as_slice(),
                [ActionResultComponent::Narrated(_)]
            )
        })
        .collect();
    assert_eq!(narrated.len(), 1, "{results:#?}");
    let [ActionResultComponent::Narrated(told)] = narrated[0].components.as_slice() else {
        unreachable!()
    };
    assert!(matches!(
        told.resolution,
        ActionConditionResolution::Conditional { .. }
    ));
    assert_eq!(narrated[0].resolution().is_success(), obeys);
    scenario.probe("goblin").assert_no_effect(PRONE);
    // The command it obeys is on its record until the end of its next turn
    assert_eq!(scenario.probe("goblin").has_effect(COMMANDED), obeys);
    if obeys {
        scenario.probe("goblin").end_turn();
        scenario.probe("goblin").assert_no_effect(COMMANDED);
    }
}

#[rstest]
#[case(D20CheckOutcome::CriticalFailure, true)]
#[case(D20CheckOutcome::CriticalSuccess, false)]
fn command_grovel_knocks_prone_on_a_failed_save(
    #[case] save: D20CheckOutcome,
    #[case] prone: bool,
) {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("caster", "hero.fighter")
        .level(1)
        .spawn();
    scenario
        .spawn_monster("goblin", "monster.goblin_warrior")
        .spawn();
    grant(&mut scenario, "caster", COMMAND, 1);

    scenario.probe("goblin").d20_force_outcome(
        D20CheckKind::SavingThrow(SavingThrowKind::Ability(Ability::Wisdom)),
        save,
    );
    scenario
        .probe("caster")
        .act("action.command")
        .variant("variant.command.grovel")
        .target_entity("goblin")
        .perform();

    assert_eq!(scenario.probe("goblin").has_effect(PRONE), prone);
}

#[test]
fn an_empty_payload_needs_the_narrated_mark_and_a_narrated_one_has_no_components() {
    assert_eq!(
        ActionPayload::new(Vec::new(), PayloadDelivery::Immediate).err(),
        Some(ActionPayloadError::EmptyPayload)
    );
    assert!(ActionPayload::narrated(Vec::new(), PayloadDelivery::Immediate).is_ok());
    assert_eq!(
        ActionPayload::narrated(
            vec![ActionPayloadComponent::LifeState(LifeStateChange::Stable)],
            PayloadDelivery::Immediate
        )
        .err(),
        Some(ActionPayloadError::NarratedWithComponents)
    );
}

/// Thaumaturgy is narrated, but Booming Voice also gives Advantage on
/// Intimidation for a minute
#[rstest]
#[case("variant.thaumaturgy.booming_voice", true)]
#[case("variant.thaumaturgy.tremors", false)]
fn thaumaturgy_booming_voice_helps_intimidation(#[case] variant: &str, #[case] booming: bool) {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("caster", "hero.fighter")
        .level(1)
        .spawn();
    grant(&mut scenario, "caster", "nat20_core::spell.thaumaturgy", 0);

    scenario
        .probe("caster")
        .act("action.thaumaturgy")
        .variant(variant)
        .perform();

    let results = narrated_results(&scenario, "caster", "action.thaumaturgy");
    assert!(
        results.iter().any(|result| matches!(
            result.components.as_slice(),
            [ActionResultComponent::Narrated(_)]
        )),
        "{results:#?}"
    );
    assert_eq!(
        scenario
            .probe("caster")
            .has_effect("nat20_core::effect.spell.thaumaturgy.booming_voice"),
        booming
    );
}

#[test]
fn mending_touches_a_creature_within_5_feet() {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("caster", "hero.fighter")
        .level(1)
        .spawn();
    grant(&mut scenario, "caster", "nat20_core::spell.mending", 0);

    scenario
        .probe("caster")
        .act("action.mending")
        .target_entity("caster")
        .perform();

    let results = narrated_results(&scenario, "caster", "action.mending");
    assert_eq!(results.len(), 1);
    assert!(matches!(
        results[0].components.as_slice(),
        [ActionResultComponent::Narrated(_)]
    ));
}

fn caster() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("caster", "hero.fighter")
        .level(1)
        .spawn();
    scenario
}

fn hit_points(scenario: &Scenario) -> u32 {
    systems::helpers::get_component::<HitPoints>(
        &scenario.engine_state.world,
        scenario.entity("caster"),
    )
    .current()
}

fn effect_count(scenario: &Scenario, handle: &str) -> usize {
    systems::effects::effects(&scenario.engine_state.world, scenario.entity(handle))
        .effects
        .len()
}

/// Casts `spell` (with `variant`, if any) on the caster herself
fn cast(scenario: &mut Scenario, spell: &str, level: u8, variant: Option<&str>) {
    grant(
        scenario,
        "caster",
        &format!("nat20_core::spell.{spell}"),
        level,
    );
    let action = format!("action.{spell}");
    let mut probe = scenario.probe("caster");
    let mut act = probe.act(action.as_str());
    if let Some(variant) = variant {
        act = act.variant(variant);
    }
    // An aura is laid on a creature by touch
    if spell == "arcanists_magic_aura" {
        act = act.target_entity("caster");
    }
    // Cast with its slot or use, not as a Ritual
    act.context_filter(|context, _| context.spell.as_ref().is_some_and(|spell| !spell.ritual))
        .perform();
}

/// N1 and N2: a narrated spell that lasts leaves one effect named for it on its
/// caster and changes nothing else of hers
#[rstest]
#[case("alarm", 1, None, "effect.spell.alarm")]
#[case("dancing_lights", 0, None, "effect.spell.dancing_lights")]
#[case("darkness", 2, None, "effect.spell.darkness")]
#[case("detect_magic", 1, None, "effect.spell.detect_magic")]
#[case(
    "detect_poison_and_disease",
    1,
    None,
    "effect.spell.detect_poison_and_disease"
)]
#[case("minor_illusion", 0, None, "effect.spell.minor_illusion")]
#[case("pass_without_trace", 2, None, "effect.spell.pass_without_trace")]
#[case("speak_with_animals", 1, None, "effect.spell.speak_with_animals")]
#[case("unseen_servant", 1, None, "effect.spell.unseen_servant")]
#[case("animal_messenger", 2, None, "effect.spell.animal_messenger")]
#[case("arcane_lock", 2, None, "effect.spell.arcane_lock")]
#[case("comprehend_languages", 1, None, "effect.spell.comprehend_languages")]
#[case("detect_evil_and_good", 1, None, "effect.spell.detect_evil_and_good")]
#[case("detect_thoughts", 2, None, "effect.spell.detect_thoughts")]
#[case("disguise_self", 1, None, "effect.spell.disguise_self")]
#[case("gentle_repose", 2, None, "effect.spell.gentle_repose")]
#[case("illusory_script", 1, None, "effect.spell.illusory_script")]
#[case("locate_object", 2, None, "effect.spell.locate_object")]
#[case("magic_mouth", 2, None, "effect.spell.magic_mouth")]
#[case("rope_trick", 2, None, "effect.spell.rope_trick")]
#[case("silent_image", 1, None, "effect.spell.silent_image")]
#[case(
    "arcanists_magic_aura",
    2,
    Some("variant.arcanists_magic_aura.false_aura"),
    "effect.spell.arcanists_magic_aura.false_aura"
)]
#[case(
    "thaumaturgy",
    0,
    Some("variant.thaumaturgy.altered_eyes"),
    "effect.spell.thaumaturgy.altered_eyes"
)]
#[case(
    "thaumaturgy",
    0,
    Some("variant.thaumaturgy.fire_play"),
    "effect.spell.thaumaturgy.fire_play"
)]
#[case(
    "thaumaturgy",
    0,
    Some("variant.thaumaturgy.tremors"),
    "effect.spell.thaumaturgy.tremors"
)]
fn a_narrated_spell_that_lasts_leaves_its_named_effect(
    #[case] spell: &str,
    #[case] level: u8,
    #[case] variant: Option<&str>,
    #[case] effect: &str,
) {
    let mut scenario = caster();
    let before = hit_points(&scenario);
    let effects = effect_count(&scenario, "caster");
    cast(&mut scenario, spell, level, variant);

    scenario.probe("caster").assert_effect(effect);
    assert_eq!(effect_count(&scenario, "caster"), effects + 1);
    assert_eq!(hit_points(&scenario), before);
    // Still a told spell: its narrated result is on the record
    let results = narrated_results(&scenario, "caster", &format!("action.{spell}"));
    assert!(
        results.iter().any(|result| matches!(
            result.components.as_slice(),
            [ActionResultComponent::Narrated(_)]
        )),
        "{results:#?}"
    );
}

/// A narrated spell over in its casting leaves nothing on the record
#[rstest]
#[case("druidcraft", None)]
#[case("mending", None)]
#[case("prestidigitation", None)]
#[case("thaumaturgy", Some("variant.thaumaturgy.invisible_hand"))]
#[case("thaumaturgy", Some("variant.thaumaturgy.phantom_sound"))]
#[case(
    "create_or_destroy_water",
    Some("variant.create_or_destroy_water.create")
)]
#[case(
    "create_or_destroy_water",
    Some("variant.create_or_destroy_water.destroy")
)]
#[case("augury", None)]
#[case("find_traps", None)]
#[case("identify", None)]
#[case("knock", None)]
#[case("locate_animals_or_plants", None)]
#[case("purify_food_and_drink", None)]
fn a_narrated_spell_over_at_once_leaves_no_effect(
    #[case] spell: &str,
    #[case] variant: Option<&str>,
) {
    let mut scenario = caster();
    let effects = effect_count(&scenario, "caster");
    let spell_id = format!("nat20_core::spell.{spell}");
    let level = SpellsRegistry::get(&id::<SpellId>(&spell_id))
        .unwrap()
        .base_level();
    grant(&mut scenario, "caster", &spell_id, level);
    let action = format!("action.{spell}");
    let mut probe = scenario.probe("caster");
    let mut act = probe.act(action.as_str());
    if let Some(variant) = variant {
        act = act.variant(variant);
    }
    // Mending and Prestidigitation touch a creature or an object; the others
    // are cast on the caster
    if matches!(spell, "mending" | "prestidigitation") {
        act = act.target_entity("caster");
    }
    act.context_filter(|context, _| context.spell.as_ref().is_some_and(|spell| !spell.ritual))
        .perform();
    assert_eq!(effect_count(&scenario, "caster"), effects);
}

/// The effect ends with the spell's duration
#[test]
fn speak_with_animals_ends_after_10_minutes() {
    let mut scenario = caster();
    cast(&mut scenario, "speak_with_animals", 1, None);
    const SPEAKING: &str = "effect.spell.speak_with_animals";
    scenario.engine_state.update(9.0 * 60.0);
    scenario.probe("caster").assert_effect(SPEAKING);
    scenario.engine_state.update(2.0 * 60.0);
    scenario.probe("caster").assert_no_effect(SPEAKING);
}

/// And with the caster's Concentration
#[test]
fn detect_magic_ends_with_concentration() {
    let mut scenario = caster();
    cast(&mut scenario, "detect_magic", 1, None);
    const SENSING: &str = "effect.spell.detect_magic";
    scenario.probe("caster").assert_effect(SENSING);
    let entity = scenario.entity("caster");
    systems::spells::break_concentration(&mut scenario.engine_state, entity);
    scenario.probe("caster").assert_no_effect(SENSING);
}
