use std::{fmt::Display, str::FromStr};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::IntoEnumIterator;

use crate::{
    components::{
        ability::Ability,
        d20::{D20Check, D20CheckKind, D20CheckMap},
        id::{EffectId, SpellId},
    },
    registry::{
        registry::{EffectsRegistry, SpellsRegistry},
        serialize::schema::impl_string_schema,
    },
};

/// What a saving throw is made against, for a trait that holds only for some
/// saves (Magic Resistance: "Advantage on saving throws against spells and other
/// magical effects").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SaveAgainst {
    /// Spells and other magical effects (SRD 5.2.1 Rules Glossary, Magical
    /// Effect: "created by a spell, a magic item, or a phenomenon that a rule
    /// labels as magical"). The engine tells a save against a spell: one that a
    /// spell's action calls for, first or repeated (a repeat save carries the
    /// action that laid its effect). A magic item's or a labelled phenomenon's
    /// save is not told apart yet.
    Magic,
    /// Avoiding or ending the Poisoned condition (Antitoxin, Dwarven
    /// Resilience): a save whose failure lays it, or that would end it, itself
    /// or as a part of another effect
    Poisoned,
    /// Avoiding or ending the Charmed condition (Fey Ancestry), as for Poisoned
    Charmed,
    /// Avoiding or ending the Frightened condition (the A5E Maternal Cameo), as
    /// for Poisoned
    Frightened,
    /// A magical sleep (Sleep, an Elf's Trance): a save whose failure lays an
    /// effect that holds `effect.spell.asleep`, or that would end one
    Sleep,
}

impl SaveAgainst {
    /// Whether the saving throw `check` is made against this.
    pub fn matches(&self, check: &D20Check) -> bool {
        match self {
            SaveAgainst::Magic => check
                .action()
                .is_some_and(|action| SpellsRegistry::get(&SpellId::from(action)).is_some()),
            SaveAgainst::Poisoned => guards_condition(check, "effect.condition.poisoned"),
            SaveAgainst::Charmed => guards_condition(check, "effect.condition.charmed"),
            SaveAgainst::Frightened => guards_condition(check, "effect.condition.frightened"),
            SaveAgainst::Sleep => guards_condition(check, "effect.spell.asleep"),
        }
    }
}

/// Whether one of the effects `check` guards against is the condition or holds
/// it among its children
fn guards_condition(check: &D20Check, condition: &str) -> bool {
    let condition = EffectId::new("nat20_core", condition);
    check
        .guards()
        .iter()
        .any(|guard| imposes(guard, &condition, 0))
}

fn imposes(effect: &EffectId, condition: &EffectId, depth: u8) -> bool {
    if effect == condition {
        return true;
    }
    // Children nest only a few deep; the bound keeps a cycle from looping
    depth < 8
        && EffectsRegistry::get(effect).is_some_and(|effect| {
            effect
                .children
                .iter()
                .any(|child| imposes(child, condition, depth + 1))
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum SavingThrowKind {
    Ability(Ability),
    Death, // sounds a bit edgy lol
    Concentration,
}

impl SavingThrowKind {
    pub fn ability(&self) -> Option<Ability> {
        match self {
            SavingThrowKind::Ability(ability) => Some(*ability),
            SavingThrowKind::Death => None,
            SavingThrowKind::Concentration => Some(Ability::Constitution),
        }
    }
}

impl Default for SavingThrowKind {
    fn default() -> Self {
        SavingThrowKind::Ability(Ability::Strength)
    }
}

impl IntoEnumIterator for SavingThrowKind {
    type Iterator = std::vec::IntoIter<SavingThrowKind>;

    fn iter() -> Self::Iterator {
        let mut v = Vec::with_capacity(2 + Ability::iter().len());
        v.push(SavingThrowKind::Death);
        v.push(SavingThrowKind::Concentration);
        v.extend(Ability::iter().map(SavingThrowKind::Ability));
        v.into_iter()
    }
}

impl Display for SavingThrowKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SavingThrowKind::Ability(ability) => write!(f, "{}", ability),
            SavingThrowKind::Death => write!(f, "Death"),
            SavingThrowKind::Concentration => write!(f, "Concentration"),
        }
    }
}

impl FromStr for SavingThrowKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.eq_ignore_ascii_case("death") {
            return Ok(SavingThrowKind::Death);
        }
        if s.eq_ignore_ascii_case("concentration") {
            return Ok(SavingThrowKind::Concentration);
        }
        for ability in Ability::iter() {
            if let Ok(parsed_ability) = s.parse::<Ability>()
                && parsed_ability == ability
            {
                return Ok(SavingThrowKind::Ability(ability));
            }
        }
        Err(format!("Unknown saving throw kind: {}", s))
    }
}

impl TryFrom<String> for SavingThrowKind {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl_string_schema!(
    SavingThrowKind,
    "SavingThrowKind",
    "description": "A saving throw kind: an ability (full name or acronym), `death` or \
         `concentration`.",
    "examples": ["dexterity", "constitution", "death", "concentration"]
);

impl From<SavingThrowKind> for String {
    fn from(kind: SavingThrowKind) -> Self {
        kind.to_string()
    }
}

pub type SavingThrowSet = D20CheckMap<SavingThrowKind>;

impl Default for SavingThrowSet {
    fn default() -> Self {
        Self::new(|kind| D20CheckKind::SavingThrow(*kind))
    }
}
