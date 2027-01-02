//! Experience points (SRD 5.2.1): what defeated monsters are worth, sharing an award evenly,
//! and whether a character has the XP for its next level.
//!
//! Two ways in: [`award_for_defeat`] (upstream's) pays the rules' recipients when a monster
//! is defeated; [`award`] lets the caller decide when XP is earned (a fight won, a goal met).
//! A caller that awards XP itself marks its creatures with
//! [`ExperienceAwarded`](crate::components::level::ExperienceAwarded) so nothing pays twice.

use hecs::{Entity, World};

use crate::{
    components::{
        actions::targeting::EntityFilter,
        faction::Attitude,
        id::EntityIdentifier,
        level::{ChallengeRating, CharacterLevels, ExperienceAwarded, StatedExperience},
        ownership::OwnedBy,
    },
    engine::{
        engine_state::EngineState,
        event::{Event, EventId, EventKind},
    },
    registry::{
        registry::rules,
        rules::{EncounterDifficulty, ExperienceRecipients, ExperienceSplit},
    },
    systems,
};

// TODO: Need a more robust way to determine which entities should award experience.
// Maybe a marker of some kind?
/// Awards the experience for defeating `defeated`, at most once per creature
pub fn award_for_defeat(engine_state: &mut EngineState, defeated: Entity, parent: &EventId) {
    let Some(challenge_rating) = engine_state
        .world
        .get::<&ChallengeRating>(defeated)
        .ok()
        .map(|challenge_rating| (*challenge_rating).clone())
    else {
        return;
    };

    if engine_state
        .world
        .get::<&ExperienceAwarded>(defeated)
        .is_ok()
    {
        return;
    }

    systems::helpers::set_component(&mut engine_state.world, defeated, ExperienceAwarded);

    let candidates = match rules().experience_distribution.recipients {
        ExperienceRecipients::Party => party(&engine_state.world),

        ExperienceRecipients::EncounterParticipants => {
            match engine_state.encounter_for_entity(defeated) {
                Some(encounter) => encounter
                    .participants(&engine_state.world, &[EntityFilter::All])
                    .into_iter()
                    .filter(|&entity| is_party_member(&engine_state.world, entity))
                    .collect(),

                None => party(&engine_state.world),
            }
        }
    };

    let recipients: Vec<Entity> = candidates
        .into_iter()
        .filter(|&recipient| {
            systems::factions::perceived_threat(&engine_state.world, recipient, defeated)
                == Attitude::Hostile
        })
        .collect();

    // Every monster's challenge rating is checked against the table at registry load
    let total = match engine_state.world.get::<&StatedExperience>(defeated) {
        Ok(stated) => stated.0,
        Err(_) => rules().experience_by_challenge_rating[&challenge_rating],
    };
    let amount = split_amount(
        total,
        recipients.len(),
        rules().experience_distribution.split,
    );
    if amount == 0 {
        return;
    }

    for recipient in recipients {
        systems::helpers::get_component_mut::<CharacterLevels>(&mut engine_state.world, recipient)
            .add_experience(amount);
        engine_state.process_event(
            Event::new(EventKind::ExperienceGained {
                entity: EntityIdentifier::from_world(&engine_state.world, recipient),
                amount,
            })
            .with_parent(Some(parent)),
        );
    }
}

/// Goes by who owns a character rather than who controls it, so someone who's being
/// mind controlled still gets their experience
fn is_party_member(world: &World, entity: Entity) -> bool {
    systems::control::owner(world, entity).is_some()
        && world.get::<&CharacterLevels>(entity).is_ok()
}

fn party(world: &World) -> Vec<Entity> {
    world
        .query::<(Entity, &OwnedBy, &CharacterLevels)>()
        .iter()
        .map(|(entity, _, _)| entity)
        .collect()
}

fn split_amount(total: u32, recipients: usize, split: ExperienceSplit) -> u32 {
    if recipients == 0 {
        return 0;
    }
    match split {
        ExperienceSplit::Divided => total / recipients as u32,
        ExperienceSplit::Full => total,
    }
}

/// The XP a creature is worth when defeated: the XP its stat block states, else its Challenge
/// Rating's XP, or 0 for a creature without one (a character).
pub fn worth(world: &World, entity: Entity) -> u32 {
    if let Ok(stated) = world.get::<&StatedExperience>(entity) {
        return stated.0;
    }
    world
        .get::<&ChallengeRating>(entity)
        .map(|cr| cr.experience())
        .unwrap_or(0)
}

/// The XP the foes of a fight of `difficulty` are worth together for characters of `levels`: each
/// one's XP Budget per Character, added up, as the SRD 5.2.1 builds a combat encounter. A level
/// past the table's last counts as the last, and no level as 0.
pub fn encounter_budget(levels: &[u8], difficulty: EncounterDifficulty) -> u32 {
    let table = &rules().encounter_budget_per_character;
    let last = table.keys().copied().max().unwrap_or(0);
    levels
        .iter()
        .filter_map(|level| table.get(&(*level).min(last)))
        .map(|budget| match difficulty {
            EncounterDifficulty::Low => budget.low,
            EncounterDifficulty::Moderate => budget.moderate,
            EncounterDifficulty::High => budget.high,
        })
        .sum()
}

/// The XP a character has; 0 for a creature without character levels.
pub fn experience(world: &World, entity: Entity) -> u32 {
    world
        .get::<&CharacterLevels>(entity)
        .map(|levels| levels.experience())
        .unwrap_or(0)
}

/// Whether the character has the XP for its next level.
pub fn can_level_up(world: &World, entity: Entity) -> bool {
    world
        .get::<&CharacterLevels>(entity)
        .map(|levels| levels.can_level_up())
        .unwrap_or(false)
}

/// Splits `total` XP evenly among `characters`, rounding each share down, and adds a share to
/// each that has character levels. Returns the share.
pub fn award(engine_state: &mut EngineState, characters: &[Entity], total: u32) -> u32 {
    let Ok(count) = u32::try_from(characters.len()) else {
        return 0;
    };
    if count == 0 {
        return 0;
    }
    let share = total / count;
    for entity in characters {
        if let Ok(mut levels) = engine_state.world.get::<&mut CharacterLevels>(*entity) {
            levels.add_experience(share);
        }
    }
    share
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(ExperienceSplit::Divided, 3, 16)]
    #[case(ExperienceSplit::Divided, 1, 50)]
    #[case(ExperienceSplit::Full, 3, 50)]
    #[case(ExperienceSplit::Divided, 0, 0)]
    #[case(ExperienceSplit::Full, 0, 0)]
    fn split_amount_between_recipients(
        #[case] split: ExperienceSplit,
        #[case] recipients: usize,
        #[case] expected: u32,
    ) {
        assert_eq!(split_amount(50, recipients, split), expected);
    }
}
