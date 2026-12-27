//! The book of a class that prepares its spells from one of its own (the Wizard): how many
//! spells it holds, which are written into it at a level, and which of them are then prepared.

use hecs::{Entity, World};

use crate::{
    components::{
        class::{ClassAndSubclass, SpellbookGift, SpellcastingRules},
        id::SpellId,
        level_up::{ChoiceItem, ChoiceSpec, LevelUpPrompt},
        resource::ResourceMap,
        spells::spellbook::{SpellSource, Spellbook, SpellbookError},
    },
    registry::registry::{ClassesRegistry, SpellsRegistry},
    systems,
};

/// The choice of the spells a level writes into the book
pub const BOOK_CHOICE: &str = "choice.spellbook";
/// The choice of the spells a level prepares, from the book for a class that has one
pub const SPELLS_CHOICE: &str = "choice.spells";

fn rules_of(class: &ClassAndSubclass) -> Option<&'static SpellcastingRules> {
    ClassesRegistry::get(&class.class)?.spellcasting_rules(&class.subclass)
}

/// The rules of the class a spell of this source belongs to, when the class has a book
fn book_of(source: &SpellSource) -> Option<(&ClassAndSubclass, &'static SpellcastingRules)> {
    let SpellSource::Class(class) = source else {
        return None;
    };
    let rules = rules_of(class)?;
    rules.has_spellbook().then_some((class, rules))
}

fn gift_of(class: &ClassAndSubclass) -> Option<&'static SpellbookGift> {
    ClassesRegistry::get(&class.class)?
        .subclass(class.subclass.as_ref()?)?
        .base()
        .spellbook_gift
        .as_ref()
}

/// How many levelled spells the book holds at `level` of the class: the class's own number, and
/// what the subclass writes for free
pub fn size(class: &ClassAndSubclass, rules: &SpellcastingRules, level: u8) -> usize {
    let own = rules.spellbook_per_level.get(&level).copied();
    let gift = gift_of(class).map_or(0, |gift| usize::from(gift.spells));
    own.unwrap_or(0) + gift
}

/// The spells of the class's list that the creature has slots for and hasn't written yet; for a
/// gift, only those of its school and no higher than it allows
fn unwritten(
    world: &World,
    entity: Entity,
    class: &ClassAndSubclass,
    gift: Option<&SpellbookGift>,
) -> Vec<ChoiceItem> {
    let Some(rules) = rules_of(class) else {
        return Vec::new();
    };
    let spellbook = systems::helpers::get_component::<Spellbook>(world, entity);
    let resources = systems::helpers::get_component::<ResourceMap>(world, entity);
    let highest = Spellbook::max_spell_level(&rules.spellcasting_resource, &resources);
    let written = spellbook
        .class_state(class)
        .map(|state| &state.selections.learned_spells);
    let mut spells: Vec<&SpellId> = rules
        .spell_list
        .iter()
        .filter(|id| !written.is_some_and(|written| written.contains(id)))
        .filter(|id| {
            SpellsRegistry::get(*id).is_some_and(|spell| {
                !spell.is_cantrip()
                    && spell.base_level() <= highest
                    && gift.is_none_or(|gift| {
                        spell.school() == gift.school && spell.base_level() <= gift.max_level
                    })
            })
        })
        .collect();
    spells.sort_by_key(ToString::to_string);
    spells
        .into_iter()
        .map(|id| ChoiceItem::Spell(id.clone(), SpellSource::Class(class.clone())))
        .collect()
}

/// Asks which spells a new level writes into the book
pub fn write_prompt(
    world: &World,
    entity: Entity,
    class: &ClassAndSubclass,
    spells: u8,
) -> LevelUpPrompt {
    LevelUpPrompt::Choice(ChoiceSpec {
        id: BOOK_CHOICE.to_string(),
        label: "Spellbook".to_string(),
        options: unwritten(world, entity, class, None),
        picks: spells,
        allow_duplicates: false,
    })
}

/// Makes room in the book for what the subclass just taken writes into it for free, and asks
/// which spells those are (the Evoker's Evocation Savant)
pub fn take_gift(
    world: &mut World,
    entity: Entity,
    class: &ClassAndSubclass,
    level: u8,
) -> Option<LevelUpPrompt> {
    let gift = gift_of(class)?;
    let size = size(class, rules_of(class)?, level);
    systems::helpers::get_component_mut::<Spellbook>(world, entity)
        .class_state_mut(class)?
        .selections
        .learned_spells
        .set_max_size(size);
    Some(LevelUpPrompt::Choice(ChoiceSpec {
        id: gift.choice.clone(),
        label: gift.label.clone(),
        options: unwritten(world, entity, class, Some(gift)),
        picks: gift.spells,
        allow_duplicates: false,
    }))
}

/// Takes the spell out of what the class chose. One with a book only stops preparing it: the
/// spell stays written
pub fn give_up(
    spellbook: &mut Spellbook,
    spell: &SpellId,
    source: &SpellSource,
) -> Result<(), SpellbookError> {
    let levelled = SpellsRegistry::get(spell).is_some_and(|spell| !spell.is_cantrip());
    match book_of(source) {
        Some((class, _)) if levelled => spellbook.unprepare_spell(class, spell),
        _ => spellbook.remove_spell(spell, source),
    }
}

/// The class whose book `spell` is written into when it is taken in the choice, and no more: a
/// later question prepares it. `None` where taking a spell learns or prepares it
pub fn written_for<'a>(
    choice: &str,
    spell: &SpellId,
    source: &'a SpellSource,
) -> Option<&'a ClassAndSubclass> {
    let (class, _) = book_of(source)?;
    let writes = choice != SPELLS_CHOICE && !SpellsRegistry::get(spell)?.is_cantrip();
    writes.then_some(class)
}

/// Once a level's spells are written, asks which to prepare, from the whole book
pub fn after_writing(
    world: &World,
    entity: Entity,
    answered: &ChoiceSpec,
) -> Option<LevelUpPrompt> {
    if answered.id != BOOK_CHOICE {
        return None;
    }
    let Some(ChoiceItem::Spell(_, SpellSource::Class(class))) = answered.options.first() else {
        return None;
    };
    let spells = {
        let spellbook = systems::helpers::get_component::<Spellbook>(world, entity);
        let prepared = &spellbook.class_state(class)?.selections.prepared_spells;
        prepared.max_size() - prepared.len()
    };
    (spells > 0).then(|| LevelUpPrompt::spells(world, entity, class, false, spells as u8))
}

/// Brings a pending choice in line with the book: a spell written since can't be written again,
/// and can be prepared
pub fn refresh(world: &World, entity: Entity, spec: &mut ChoiceSpec) {
    let Some(ChoiceItem::Spell(_, source)) = spec.options.first().cloned() else {
        return;
    };
    let Some((class, _)) = book_of(&source) else {
        return;
    };
    if spec.id == SPELLS_CHOICE {
        if let LevelUpPrompt::Choice(now) =
            LevelUpPrompt::spells(world, entity, class, false, spec.picks)
        {
            *spec = now;
        }
        return;
    }
    let spellbook = systems::helpers::get_component::<Spellbook>(world, entity);
    if let Some(state) = spellbook.class_state(class) {
        let written = &state.selections.learned_spells;
        spec.options
            .retain(|item| !matches!(item, ChoiceItem::Spell(id, _) if written.contains(id)));
    }
}
