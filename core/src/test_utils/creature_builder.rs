use std::{collections::BTreeMap, fmt::Debug, sync::LazyLock};

use hecs::Entity;
use parry3d::na::Point3;

use crate::{
    components::{
        faction::FactionSet,
        id::{EntityIdentifier, FactionId, SpeciesId, SubspeciesId},
        level_up::ChoiceItem,
        ownership::OwnedBy,
        resource::RechargeRule,
        time::{EntityClock, TimeMode},
    },
    engine::{command::PlayerId, engine_state::EngineState},
    entities::{
        common::EntityTemplate,
        creature::{CharacterTemplate, MonsterTemplate},
    },
    registry::registry::MonstersRegistry,
    systems::{self, level_up::LevelUpDecision},
    test_utils::{fixtures::creatures::heroes, players::HOST},
};

pub static HERO_TEMPLATES: LazyLock<BTreeMap<&'static str, CharacterTemplate>> =
    LazyLock::new(|| {
        BTreeMap::from([
            ("hero.barbarian", heroes::barbarian(1)),
            ("hero.cleric", heroes::cleric(1)),
            ("hero.fighter", heroes::fighter(1)),
            ("hero.paladin", heroes::paladin(1)),
            ("hero.ranger", heroes::ranger(1)),
            ("hero.bard", heroes::bard(1)),
            ("hero.druid", heroes::druid(1)),
            ("hero.monk", heroes::monk(1)),
            ("hero.rogue", heroes::rogue(1)),
            ("hero.sorcerer", heroes::sorcerer(1)),
            ("hero.wizard", heroes::wizard(1)),
            ("hero.warlock", heroes::warlock(1)),
        ])
    });

// TODO: Not sure where this should live
pub struct CreatureBuilder<T> {
    template: T,
    position: Option<(Point3<f32>, bool)>,
    time_mode: TimeMode,
    entity_id: Option<Entity>,
    faction: Option<FactionId>,
    /// Heroes belong to the host, monsters to no one
    owner: Option<PlayerId>,
}

impl CreatureBuilder<CharacterTemplate> {
    #[track_caller]
    pub fn hero(template: &str) -> Self {
        Self::new(
            HERO_TEMPLATES
                .get(template)
                .unwrap_or_else(|| panic!("No hero template with name {template}"))
                .clone(),
            Some(HOST),
        )
    }

    pub fn level(&mut self, level: u8) -> &mut Self {
        self.template.levels = level;
        self
    }

    /// Swaps the template's species (and subspecies, dropped when `None`), e.g.
    /// `species("species.dwarf", None)`
    pub fn species(&mut self, species: &str, subspecies: Option<&str>) -> &mut Self {
        self.species_with(species, subspecies, Vec::new())
    }

    /// As [`Self::species`], with the decisions the species' own prompts ask for (an
    /// Elf's Keen Senses skill), in order, right after the subspecies
    pub fn species_with(
        &mut self,
        species: &str,
        subspecies: Option<&str>,
        mut prompts: Vec<LevelUpDecision>,
    ) -> &mut Self {
        let species = LevelUpDecision::single_choice(ChoiceItem::Species(SpeciesId::new(
            "nat20_core",
            species,
        )));
        let subspecies = subspecies.map(|subspecies| {
            LevelUpDecision::single_choice(ChoiceItem::Subspecies(SubspeciesId::new(
                "nat20_core",
                subspecies,
            )))
        });
        let mut decisions = Vec::new();
        let mut species = Some(species);
        let mut subspecies = subspecies;
        for decision in self.template.level_up_decisions.drain(..) {
            match &decision {
                LevelUpDecision::Choice { selected, .. }
                    if matches!(selected.as_slice(), [ChoiceItem::Species(_)]) =>
                {
                    decisions.extend(species.take());
                    // The new species' subspecies goes right after it, then its prompts
                    decisions.extend(subspecies.take());
                    decisions.extend(prompts.drain(..));
                }
                LevelUpDecision::Choice { selected, .. }
                    if matches!(selected.as_slice(), [ChoiceItem::Subspecies(_)]) => {}
                _ => decisions.push(decision),
            }
        }
        assert!(
            species.is_none(),
            "the hero template has no species decision to swap"
        );
        self.template.level_up_decisions = decisions;
        self
    }
}

impl CreatureBuilder<MonsterTemplate> {
    #[track_caller]
    pub fn monster(id: &str) -> Self {
        let monster_id = MonstersRegistry::keys()
            .find(|key| key.id == id)
            .unwrap_or_else(|| panic!("No monster with id {id}"))
            .clone();
        Self::new(MonsterTemplate { monster_id }, None)
    }
}

impl<T: EntityTemplate> CreatureBuilder<T>
where
    T::TemplateError: Debug,
{
    fn new(template: T, owner: Option<PlayerId>) -> Self {
        Self {
            template,
            time_mode: TimeMode::RealTime,
            position: None,
            entity_id: None,
            faction: None,
            owner,
        }
    }

    pub fn position(&mut self, position: impl Into<Point3<f32>>, on_ground: bool) -> &mut Self {
        self.position = Some((position.into(), on_ground));
        self
    }

    pub fn time_mode(&mut self, time_mode: TimeMode) -> &mut Self {
        self.time_mode = time_mode;
        self
    }

    pub fn faction(&mut self, faction: FactionId) -> &mut Self {
        self.faction = Some(faction);
        self
    }

    pub fn owner(&mut self, owner: Option<PlayerId>) -> &mut Self {
        self.owner = owner;
        self
    }

    pub fn with_id(&mut self, entity: Entity) -> &mut Self {
        self.entity_id = Some(entity);
        self
    }

    pub fn spawn(&mut self, engine_state: &mut EngineState) -> EntityIdentifier {
        let entity = match self.template.spawn(engine_state, self.entity_id) {
            Ok(entity) => entity,
            Err(err) => panic!("Failed to spawn creature: {:?}", err),
        };

        if let Some((position, on_ground)) = self.position {
            if on_ground {
                systems::geometry::teleport_to_ground(
                    &mut engine_state.world,
                    &engine_state.geometry,
                    entity,
                    &position,
                );
            } else {
                systems::geometry::teleport_to(&mut engine_state.world, entity, &position);
            }
        }

        systems::helpers::get_component_mut::<EntityClock>(&mut engine_state.world, entity)
            .set_mode(self.time_mode);

        if let Some(faction) = &self.faction {
            systems::helpers::set_component(
                &mut engine_state.world,
                entity,
                FactionSet::from([faction.clone()]),
            );
        }

        if let Some(owner) = self.owner {
            systems::helpers::set_component(&mut engine_state.world, entity, OwnedBy(owner));
        }

        let _ = systems::health::heal_full(&mut engine_state.world, entity);

        systems::resources::recharge(&mut engine_state.world, entity, &RechargeRule::Daily);

        EntityIdentifier::from_world(&engine_state.world, entity)
    }
}
