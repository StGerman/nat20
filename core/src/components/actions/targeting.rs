use std::{collections::HashSet, fmt, str::FromStr};

use hecs::{Entity, World};
use parry3d::{
    na::{Isometry3, Point3, Translation3, UnitQuaternion, Vector3},
    shape::{Ball, Capsule, Cone, Cuboid, Cylinder, Shape},
};
use serde::{Deserialize, Serialize};
use tracing::error;
use uom::{
    Conversion,
    si::{
        f32::{Angle, Length, Velocity},
        length::{Unit, foot, meter},
    },
};

use crate::{
    components::{
        effects::effect_manager::EffectManager,
        faction::Attitude,
        health::life_state::LifeState,
        id::{EffectId, EntityIdentifier},
        items::equipment::weapon::MELEE_RANGE_REACH,
        level::ChallengeRating,
        species::{CreatureSize, CreatureType},
    },
    engine::{engine_state::EngineState, geometry::WorldGeometry},
    registry::serialize::schema::impl_string_schema,
    systems::{
        self,
        entities::EntityKind,
        geometry::{EPSILON, ShapeTransform},
    },
};

#[derive(Debug, Clone)]
pub struct TargetingContext {
    pub kind: TargetingKind,
    pub range: TargetingRange,
    pub line_of_sight: LineOfSight,
    pub allowed_entities: Vec<EntityFilter>,
}

impl TargetingContext {
    pub fn new(
        kind: TargetingKind,
        range: TargetingRange,
        line_of_sight: LineOfSight,
        allowed_entities: Vec<EntityFilter>,
    ) -> Self {
        TargetingContext {
            kind,
            range,
            line_of_sight,
            allowed_entities,
        }
    }

    pub fn self_target() -> Self {
        TargetingContext {
            kind: TargetingKind::SelfTarget,
            range: TargetingRange::new::<meter>(0.0),
            line_of_sight: LineOfSight::ignore(),
            allowed_entities: vec![EntityFilter::All],
        }
    }

    pub fn allowed_target(
        &self,
        engine_state: &EngineState,
        entity: Entity,
        actor: Option<Entity>,
    ) -> Result<(), Vec<EntityFilter>> {
        let violated_filters: Vec<EntityFilter> = self
            .allowed_entities
            .iter()
            .filter(|filter| !filter.matches_in(engine_state, entity, actor))
            .cloned()
            .collect();

        if violated_filters.is_empty() {
            Ok(())
        } else {
            Err(violated_filters)
        }
    }

    pub fn validate_targets(
        &self,
        engine_state: &EngineState,
        actor: Entity,
        targets: &[TargetInstance],
        skip_checks: &[TargetingCheck],
    ) -> Result<(), TargetingError> {
        if targets.is_empty() {
            return Err(TargetingError::NoTargetsProvided);
        }

        for target in targets {
            self.validate_allowed(engine_state, actor, target)?;

            if !skip_checks.contains(&TargetingCheck::Range) && self.kind.check_range() {
                self.validate_range(engine_state, actor, target)?;
            }

            if !skip_checks.contains(&TargetingCheck::LineOfSight)
                && self.kind.check_line_of_sight()
            {
                self.validate_line_of_sight(engine_state, actor, target)?;
            }
        }

        self.validate_target_count(engine_state, actor, targets)
    }

    /// Whether the target, or everything an area aimed at a point must hold, is one
    /// this targeting allows
    fn validate_allowed(
        &self,
        engine_state: &EngineState,
        actor: Entity,
        target: &TargetInstance,
    ) -> Result<(), TargetingError> {
        match target {
            TargetInstance::Entity { entity, .. } => {
                if let Err(violated_filters) =
                    self.allowed_target(engine_state, entity.id(), Some(actor))
                {
                    return Err(TargetingError::InvalidTarget {
                        target: target.clone(),
                        violated_filters: violated_filters.into_iter().map(Into::into).collect(),
                    });
                }
            }

            TargetInstance::Point(point) => {
                if let TargetingKind::Area {
                    shape,
                    fixed_on_actor,
                    filters,
                } = &self.kind
                    && !filters.is_empty()
                {
                    let shape_transform =
                        shape.parry3d_shape(&engine_state.world, actor, *fixed_on_actor, point);
                    let violated_filters: Vec<TargetFilter> = filters
                        .iter()
                        .filter(|filter| {
                            !filter.matches(
                                &engine_state.world,
                                &engine_state.geometry,
                                &shape_transform,
                            )
                        })
                        .cloned()
                        .map(Into::into)
                        .collect();

                    if !violated_filters.is_empty() {
                        return Err(TargetingError::InvalidTarget {
                            target: target.clone(),
                            violated_filters,
                        });
                    }
                }
            }
        }

        Ok(())
    }

    fn validate_range(
        &self,
        engine_state: &EngineState,
        actor: Entity,
        target: &TargetInstance,
    ) -> Result<(), TargetingError> {
        let distance = match target {
            TargetInstance::Entity { entity, .. } => systems::geometry::distance_between_entities(
                &engine_state.world,
                actor,
                entity.id(),
            )
            .unwrap(),

            TargetInstance::Point(point) => {
                let actor_position =
                    systems::geometry::get_foot_position(&engine_state.world, actor).unwrap();
                Length::new::<meter>((point - actor_position).norm())
            }
        };

        if !self.range.in_range(distance) {
            return Err(TargetingError::OutOfRange {
                target: target.clone(),
                distance,
                max_range: self.range.max(),
            });
        }

        Ok(())
    }

    fn validate_line_of_sight(
        &self,
        engine_state: &EngineState,
        actor: Entity,
        target: &TargetInstance,
    ) -> Result<(), TargetingError> {
        let line_of_sight_result = systems::geometry::line_of_sight_entity_target(
            &engine_state.world,
            &engine_state.geometry,
            actor,
            target,
            &self.line_of_sight,
        );

        if !line_of_sight_result.has_line_of_sight {
            return Err(TargetingError::NoLineOfSight {
                target: target.clone(),
            });
        }

        Ok(())
    }

    /// How many targets there may be, and whether they may repeat
    fn validate_target_count(
        &self,
        engine_state: &EngineState,
        actor: Entity,
        targets: &[TargetInstance],
    ) -> Result<(), TargetingError> {
        match self.kind {
            TargetingKind::SelfTarget => {
                if targets.len() > 1 {
                    return Err(TargetingError::ExceedsMaxTargets);
                }
                let actor = EntityIdentifier::from_world(&engine_state.world, actor);
                let TargetInstance::Entity { entity, .. } = &targets[0] else {
                    return Err(TargetingError::NotSelf {
                        target: targets[0].clone(),
                        actor,
                    });
                };
                if *entity != actor {
                    return Err(TargetingError::NotSelf {
                        target: targets[0].clone(),
                        actor,
                    });
                }
            }

            TargetingKind::Single => {
                if targets.len() > 1 {
                    return Err(TargetingError::ExceedsMaxTargets);
                }
            }

            TargetingKind::Multiple {
                max_targets,
                allow_duplicates,
            } => {
                if targets.len() > max_targets {
                    return Err(TargetingError::ExceedsMaxTargets);
                }
                if !allow_duplicates {
                    let mut seen = Vec::new();
                    for target in targets {
                        if seen.contains(target) {
                            return Err(TargetingError::DuplicateTargetNotAllowed {
                                target: target.clone(),
                            });
                        }
                        seen.push(target.clone());
                    }
                }
            }

            TargetingKind::Area { .. } => {
                // No max target validation for area targeting - the shape will determine the valid targets
            }
        }

        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct LineOfSight {
    pub trajectory: LineOfSightTrajectory,
    pub extent: LineOfSightExtentTemplate,
}

impl LineOfSight {
    pub fn ignore() -> Self {
        LineOfSight {
            trajectory: LineOfSightTrajectory::Ignore,
            extent: LineOfSightExtentTemplate::Point,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineOfSightTrajectory {
    Ignore,
    Ray,
    Parabola { launch_velocity: Velocity },
}

#[derive(Debug, Clone)]
pub enum LineOfSightExtentTemplate {
    Point,
    Shape {
        shape: AreaShape,
        fixed_on_actor: bool,
    },
}

impl LineOfSightExtentTemplate {
    pub fn instantiate(
        &self,
        world: &World,
        actor: Entity,
        target_point: &Point3<f32>,
    ) -> LineOfSightExtent {
        match self {
            LineOfSightExtentTemplate::Point => LineOfSightExtent::Point,
            LineOfSightExtentTemplate::Shape {
                shape,
                fixed_on_actor,
            } => {
                let shape_transform =
                    shape.parry3d_shape(world, actor, *fixed_on_actor, target_point);
                LineOfSightExtent::Shape(shape_transform)
            }
        }
    }
}

pub enum LineOfSightExtent {
    Point,
    Shape(ShapeTransform),
}

#[derive(Debug, Clone, PartialEq)]
pub enum TargetingKind {
    SelfTarget, // e.g. Second Wind
    Single,
    Multiple {
        max_targets: usize,
        allow_duplicates: bool,
    },
    Area {
        shape: AreaShape,
        fixed_on_actor: bool,
        filters: Vec<AreaFilter>,
    },
}

impl TargetingKind {
    pub fn check_line_of_sight(&self) -> bool {
        match self {
            TargetingKind::SelfTarget => false,
            TargetingKind::Area { fixed_on_actor, .. } => !*fixed_on_actor,
            _ => true,
        }
    }

    pub fn check_range(&self) -> bool {
        match self {
            TargetingKind::SelfTarget => false,
            TargetingKind::Area { fixed_on_actor, .. } => !*fixed_on_actor,
            _ => true,
        }
    }
}

// TODO: parry3d shapes?
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AreaShape {
    // e.g. Cone of Cold. `angle` is what the file states; the area is the SRD
    // Cone of `length`, as wide at each point as its distance from the origin
    // (a full angle of about 53.13 degrees)
    Cone { angle: Angle, length: Length },
    // e.g. Fireball
    Sphere { radius: Length },
    // e.g. Wall of Force
    Cube { side_length: Length },
    // e.g. Cloudkill
    Cylinder { radius: Length, height: Length },
    // e.g. Lightning Bolt
    Line { length: Length, width: Length },
    // Mainly used for unoccupied area targeting
    Capsule { half_height: Length, radius: Length },
}

impl AreaShape {
    pub fn parry3d_shape(
        &self,
        world: &World,
        actor: Entity,
        fixed_on_actor: bool,
        target_point: &Point3<f32>,
    ) -> ShapeTransform {
        let actor_shape = systems::geometry::get_shape(world, actor).unwrap();
        let actor_position = actor_shape.translation();

        let mut translation = if fixed_on_actor {
            actor_position
        } else {
            target_point.coords
        };

        match self {
            AreaShape::Cone { length, .. } => {
                // SRD 5.2.1, Rules Glossary, Cone: "A Cone's width at any point
                // along its length is equal to that point's distance from the
                // point of origin", so its end is as wide as it is long, whatever
                // angle the file states (upstream's "60 degrees" made it 15%
                // wider)
                let length = length.get::<meter>();
                let half_height = length / 2.0;
                let radius = length / 2.0;
                let shape = Cone::new(half_height, radius);

                let mut transform = Isometry3::new(translation, Vector3::zeros());

                // Rotate to have base along +x-axis
                transform.append_rotation_wrt_center_mut(&UnitQuaternion::from_euler_angles(
                    0.0,
                    0.0,
                    std::f32::consts::FRAC_PI_2,
                ));
                transform.append_translation_mut(&Translation3::new(half_height, 0.0, 0.0));
                // Rotate to face target point
                let direction = (target_point.coords - actor_position).normalize();
                let yaw = direction.z.atan2(direction.x);
                let pitch = (-direction.y)
                    .atan2((direction.x * direction.x + direction.z * direction.z).sqrt());
                transform.append_rotation_wrt_point_mut(
                    &UnitQuaternion::from_euler_angles(0.0, 0.0, -pitch),
                    &Point3::from(actor_position),
                );
                transform.append_rotation_wrt_point_mut(
                    &UnitQuaternion::from_euler_angles(0.0, -yaw, 0.0),
                    &Point3::from(actor_position),
                );

                ShapeTransform {
                    shape: Box::new(shape),
                    transform,
                }
            }

            AreaShape::Sphere { radius } => ShapeTransform {
                shape: Box::new(Ball::new(radius.get::<meter>())),
                transform: Isometry3::new(translation, Vector3::zeros()),
            },

            AreaShape::Cube { side_length } => {
                let half_size = side_length.get::<meter>() / 2.0;
                ShapeTransform {
                    shape: Box::new(Cuboid::new(Vector3::new(half_size, half_size, half_size))),
                    transform: Isometry3::new(translation, Vector3::zeros()),
                }
            }

            AreaShape::Cylinder { radius, height } => {
                // Parry's cylinders are centered on the middle, but we want them to start on the ground
                translation.y += height.get::<meter>() / 2.0;

                ShapeTransform {
                    shape: Box::new(Cylinder::new(
                        height.get::<meter>() / 2.0,
                        radius.get::<meter>(),
                    )),
                    transform: Isometry3::new(translation, Vector3::zeros()),
                }
            }

            AreaShape::Line { length, width } => {
                let half_length = length.get::<meter>() / 2.0;
                let half_width = width.get::<meter>() / 2.0;
                let mut transform = Isometry3::new(translation, Vector3::zeros());
                if fixed_on_actor {
                    // Line starts at the actor's position
                    transform.append_translation_mut(&Translation3::new(half_length, 0.0, 0.0));
                    // Rotate to point towards target point
                    let direction = (target_point.coords - actor_position).normalize();
                    let yaw = direction.z.atan2(direction.x);
                    let pitch = (-direction.y)
                        .atan2((direction.x * direction.x + direction.z * direction.z).sqrt());
                    transform.append_rotation_wrt_point_mut(
                        &UnitQuaternion::from_euler_angles(0.0, 0.0, -pitch),
                        &Point3::from(actor_position),
                    );
                    transform.append_rotation_wrt_point_mut(
                        &UnitQuaternion::from_euler_angles(0.0, -yaw, 0.0),
                        &Point3::from(actor_position),
                    );
                }
                ShapeTransform {
                    shape: Box::new(Cuboid::new(Vector3::new(
                        half_length,
                        half_width,
                        half_width,
                    ))),
                    transform,
                }
            }

            AreaShape::Capsule {
                half_height,
                radius,
            } => {
                // Parry's capsules are centered on the middle, but we want them to start on the ground
                translation.y += 2.0 * half_height.get::<meter>();

                ShapeTransform {
                    shape: Box::new(Capsule::new_y(
                        half_height.get::<meter>(),
                        radius.get::<meter>(),
                    )),
                    transform: Isometry3::new(translation, Vector3::zeros()),
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum EntityFilter {
    All,
    Creatures,
    Characters,
    Monsters,
    WorldItems,

    NotSelf,
    Specific(HashSet<Entity>),
    NotSpecific(HashSet<Entity>),

    LifeStates(HashSet<LifeState>),
    NotLifeStates(HashSet<LifeState>),

    CreatureTypes(HashSet<CreatureType>),
    NotCreatureTypes(HashSet<CreatureType>),

    Sizes(HashSet<CreatureSize>),
    NotSizes(HashSet<CreatureSize>),

    /// A creature whose stat block has this Challenge Rating or a lower one (the A5E Death's
    /// Essence Pendant: "undead of CR 1 or lower"). A character has none
    ChallengeRatingAtMost(ChallengeRating),

    Attitudes(HashSet<Attitude>),
    NotAttitudes(HashSet<Attitude>),

    /// Not a creature that has charmed the actor (SRD 5.2.1, Conditions >
    /// Charmed: "You can't attack the charmer or target the charmer with
    /// damaging abilities"). Core checks it on every harmful action itself
    /// (systems::charmed), so a definition never needs to list it.
    NotCharmer,

    /// A creature that has this condition (or other effect), e.g. the
    /// Elephant's Trample: "one creature within 5 feet that has the Prone
    /// condition". With `by_actor`, only an instance the actor applied counts
    /// (the Chuul's "one creature Grappled by the chuul"): its applier, as a
    /// grapple's applier is the grappler.
    Condition {
        effect: EffectId,
        by_actor: bool,
    },
    /// A creature a web holds (the Giant Spider's Web): an attack on the web
    /// takes it as its target ([`crate::components::effects::web`])
    HeldByWeb,
    /// A creature that holds the actor in a grapple (the Escape action's target:
    /// "against the grapple's escape DC", one grappler's hold at a time)
    Grappler,
    /// A creature that does not have this effect; with `by_actor`, not one the
    /// actor applied (the Mummy's Dreadful Glare: a creature immune to "this
    /// mummy's Dreadful Glare" is no target of it).
    NotCondition {
        effect: EffectId,
        by_actor: bool,
    },
    /// A creature that can see the actor (the Doppelganger's Unsettling Visage:
    /// "Each creature [...] that can see the doppelganger"; the Sea Hag's Vile
    /// Appearance: "can see the hag's true form"), by
    /// [`systems::vision::can_see`]: not Blinded, and the actor not in Darkness
    /// as the creature sees it. Line of sight is the targeting's own. It needs the
    /// engine's light, so only [`EntityFilter::matches_in`] decides it.
    SeesActor,
    /// A creature the actor can see (the Mummy's Dreadful Glare: "one creature
    /// the mummy can see"), by [`systems::vision::can_see`] the other way round
    /// from [`EntityFilter::SeesActor`]; only [`EntityFilter::matches_in`]
    /// decides it.
    SeenByActor,
    /// A creature that wears no armor (Mage Armor: "a willing creature who isn't wearing
    /// armor"); clothes are none
    Unarmored,
    /// A creature that holds a metal weapon or wears metal armor (Heat Metal)
    BearsMetal,
    /// A creature that wears or carries nonmagical metal armor or a nonmagical metal
    /// weapon (the Rust Monster's Antennae)
    BearsRustable,
    /// A creature that holds a weapon that isn't magical (Magic Weapon)
    HoldsNonmagicalWeapon,
    /// A creature no more than one size larger than the actor (a hero's Grapple and Shove)
    UpToOneSizeLarger,
}

impl EntityFilter {
    pub fn not_dead() -> Self {
        EntityFilter::NotLifeStates(HashSet::from([LifeState::Dead]))
    }

    /// [`Self::matches`], with what only the engine can tell: whether `entity`
    /// can see the actor ([`EntityFilter::SeesActor`]) or the actor it
    /// ([`EntityFilter::SeenByActor`]).
    pub fn matches_in(
        &self,
        engine_state: &EngineState,
        entity: Entity,
        actor: Option<Entity>,
    ) -> bool {
        match self {
            // Only a creature sees or is a creature seen: an item on the ground is neither
            EntityFilter::SeesActor => actor.is_none_or(|actor| {
                entity == actor
                    || (engine_state
                        .world
                        .get::<&EntityKind>(entity)
                        .is_ok_and(|kind| kind.is_creature())
                        && systems::vision::can_see(engine_state, entity, actor))
            }),
            EntityFilter::SeenByActor => actor.is_none_or(|actor| {
                entity == actor
                    || (engine_state
                        .world
                        .get::<&EntityKind>(entity)
                        .is_ok_and(|kind| kind.is_creature())
                        && systems::vision::can_see(engine_state, actor, entity))
            }),
            _ => self.matches(&engine_state.world, entity, actor),
        }
    }

    /// Whether `entity` passes the filter, as the world alone tells it;
    /// [`EntityFilter::SeesActor`] and [`EntityFilter::SeenByActor`] pass here, and
    /// [`Self::matches_in`] decides them.
    pub fn matches(&self, world: &World, entity: Entity, actor: Option<Entity>) -> bool {
        match self {
            EntityFilter::SeesActor | EntityFilter::SeenByActor => true,
            EntityFilter::All => true,
            EntityFilter::Creatures => world
                .get::<&EntityKind>(entity)
                .is_ok_and(|kind| kind.is_creature()),
            EntityFilter::WorldItems => world
                .get::<&EntityKind>(entity)
                .is_ok_and(|kind| *kind == EntityKind::WorldItem),
            EntityFilter::Characters => world
                .get::<&EntityKind>(entity)
                .is_ok_and(|kind| *kind == EntityKind::Character),
            EntityFilter::Monsters => world
                .get::<&EntityKind>(entity)
                .is_ok_and(|kind| *kind == EntityKind::Monster),

            EntityFilter::NotSelf => actor.map_or(true, |actor| entity != actor),
            EntityFilter::NotCharmer => actor
                .is_none_or(|actor| !systems::charmed::charmers(world, actor).contains(&entity)),
            EntityFilter::Specific(entities) => entities.contains(&entity),
            EntityFilter::Condition { effect, by_actor } => {
                world.get::<&EffectManager>(entity).is_ok_and(|manager| {
                    manager.values().any(|instance| {
                        instance.effect_id == *effect
                            && (!*by_actor
                                || actor
                                    .is_some_and(|actor| instance.applier(world) == Some(actor)))
                    })
                })
            }

            EntityFilter::Unarmored => systems::loadout::is_unarmored(world, entity),
            EntityFilter::BearsMetal => systems::enchanted_items::bears_metal(world, entity),
            EntityFilter::BearsRustable => systems::wear::bears_rustable(world, entity, None),
            EntityFilter::HoldsNonmagicalWeapon => {
                systems::enchanted_items::holds_nonmagical_weapon(world, entity)
            }

            EntityFilter::UpToOneSizeLarger => {
                actor.is_none_or(|actor| systems::unarmed::within_a_size(world, actor, entity))
            }

            EntityFilter::HeldByWeb => crate::components::effects::web::holds(world, entity),

            EntityFilter::Grappler => {
                actor.is_some_and(|actor| systems::grapple::holds(world, entity, actor))
            }

            EntityFilter::NotCondition { effect, by_actor } => !EntityFilter::Condition {
                effect: effect.clone(),
                by_actor: *by_actor,
            }
            .matches(world, entity, actor),

            EntityFilter::NotSpecific(entities) => !entities.contains(&entity),

            EntityFilter::LifeStates(states) => world
                .get::<&LifeState>(entity)
                .is_ok_and(|life_state| states.contains(&life_state)),
            EntityFilter::NotLifeStates(states) => world
                .get::<&LifeState>(entity)
                .map_or(false, |life_state| !states.contains(&life_state)),

            EntityFilter::CreatureTypes(types) => world
                .get::<&CreatureType>(entity)
                .is_ok_and(|creature_type| types.contains(&creature_type)),
            EntityFilter::NotCreatureTypes(types) => world
                .get::<&CreatureType>(entity)
                .map_or(false, |creature_type| !types.contains(&creature_type)),

            EntityFilter::Sizes(sizes) => world
                .get::<&CreatureSize>(entity)
                .is_ok_and(|size| sizes.contains(&size)),
            EntityFilter::NotSizes(sizes) => world
                .get::<&CreatureSize>(entity)
                .map_or(false, |size| !sizes.contains(&size)),

            EntityFilter::ChallengeRatingAtMost(most) => world
                .get::<&ChallengeRating>(entity)
                .is_ok_and(|rating| rating.value() <= most.value()),

            EntityFilter::Attitudes(attitudes) => actor.map_or(false, |actor| {
                attitudes.contains(&systems::factions::mutual_attitude(world, entity, actor))
            }),
            EntityFilter::NotAttitudes(attitudes) => actor.map_or(false, |actor| {
                !attitudes.contains(&systems::factions::mutual_attitude(world, entity, actor))
            }),
        }
    }
}

impl From<EntityFilter> for TargetFilter {
    fn from(val: EntityFilter) -> Self {
        TargetFilter::Entity(val)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AreaFilter {
    Unoccupied,
    Walkable,
}

impl AreaFilter {
    pub fn matches(&self, world: &World, geometry: &WorldGeometry, shape: &ShapeTransform) -> bool {
        match self {
            AreaFilter::Unoccupied => {
                let Result::Ok(intersection) = parry3d::query::intersection_test(
                    &shape.transform,
                    shape.shape.as_ref(),
                    &Isometry3::identity(),
                    &geometry.trimesh,
                ) else {
                    // If the intersection test fails for some reason, we don't
                    // want to allow targeting the area
                    error!(
                        "Failed to perform area filter intersection test between world geometry and targeting shape: {:?}, {:?}",
                        shape.shape.as_ref().shape_type(),
                        shape.transform
                    );
                    return false;
                };

                if intersection {
                    // If the shape intersects with the world geometry, it's probably
                    // not an unoccupied area, though it could also be that we're
                    // trying to target some part of the geometry which is not a
                    // horizontal plane, so we can check if moving the shape up a
                    // bit would avoid the intersection
                    let mut moved_shape_transform = shape.transform;
                    moved_shape_transform.append_translation_mut(&Translation3::new(0.0, 0.1, 0.0));

                    let Result::Ok(intersection) = parry3d::query::intersection_test(
                        &moved_shape_transform,
                        shape.shape.as_ref(),
                        &Isometry3::identity(),
                        &geometry.trimesh,
                    ) else {
                        error!(
                            "Failed to perform area filter intersection test between world geometry and moved targeting shape: {:?}, {:?}",
                            shape.shape.as_ref().shape_type(),
                            moved_shape_transform
                        );
                        return false;
                    };
                    if !intersection {
                        // If moving the shape up avoids the intersection, then it's
                        // likely that the original intersection was just with the
                        // ground, so we can still consider it an unoccupied area
                        return true;
                    }

                    return false;
                }

                systems::geometry::entities_in_shape(
                    world,
                    shape.shape.as_ref(),
                    &shape.transform,
                    // Only a creature occupies a space: an item on the ground doesn't
                    &[EntityFilter::Creatures],
                    None,
                )
                .is_empty()
            }

            AreaFilter::Walkable => {
                let point = shape.position().into();
                if let Some(nearest_walkable) =
                    systems::geometry::navmesh_nearest_point(geometry, point)
                {
                    let xz_distance = (nearest_walkable.x - point.x).powi(2)
                        + (nearest_walkable.z - point.z).powi(2);
                    // TODO: Currently we're just checking if the point is above
                    // the navmesh. Maybe we should also check the y distance?
                    return xz_distance < EPSILON;
                }

                false
            }
        }
    }
}

impl From<AreaFilter> for TargetFilter {
    fn from(val: AreaFilter) -> Self {
        TargetFilter::Area(val)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TargetFilter {
    Entity(EntityFilter),
    Area(AreaFilter),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetInstance {
    Entity {
        entity: EntityIdentifier,
        point_on_entity: Option<Point3<f32>>,
    },
    Point(Point3<f32>),
}

impl TargetInstance {
    pub fn entity(entity: EntityIdentifier) -> Self {
        TargetInstance::Entity {
            entity,
            point_on_entity: None,
        }
    }

    pub fn position(&self, world: &World) -> Option<Point3<f32>> {
        match self {
            TargetInstance::Entity {
                entity,
                point_on_entity,
            } => {
                if let Some(point_on_entity) = point_on_entity {
                    Some(*point_on_entity)
                } else {
                    let shape = systems::geometry::get_shape(world, entity.id())?;
                    Some(shape.position().into())
                }
            }
            TargetInstance::Point(point) => Some(*point),
        }
    }
}

// TODO: Slightly more descriptive errors
#[derive(Debug, Clone, PartialEq)]
pub enum TargetingError {
    NoTargetsProvided,
    ExceedsMaxTargets,
    DuplicateTargetNotAllowed {
        target: TargetInstance,
    },
    OutOfRange {
        target: TargetInstance,
        distance: Length,
        max_range: Length,
    },
    NoLineOfSight {
        target: TargetInstance,
    },
    InvalidTarget {
        target: TargetInstance,
        violated_filters: Vec<TargetFilter>,
    },
    NotSelf {
        target: TargetInstance,
        actor: EntityIdentifier,
    },
}

impl TargetingError {
    /// Whether all that is wrong is where the target is, and somebody nearer could reach it
    pub(crate) fn is_about_place(&self) -> bool {
        matches!(
            self,
            TargetingError::OutOfRange { .. } | TargetingError::NoLineOfSight { .. }
        )
    }
}

/// Defines the range parameters for targeting an action.
///
/// `normal` is the range within which the action can be used without penalty.
/// `max` is the maximum range at which the action can be used. Targeting beyond
/// `normal` range may incur penalties (e.g., disadvantage on attack rolls).
///
/// For melee actions, `normal` and `max` are typically the same.
///
/// Note that since there's several places where it is useful to be able to `Hash`
/// a `TargetingRange`, and `f32` does not implement `Hash` (as a consequence neither
/// does `uom::si::Length`), we store the range values as `u32` internally. For
/// the sake of accuracy, these `u32` values represent the range in millimeters.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TargetingRange {
    /// Normal range of the action. Attacks made outside the normal range have
    /// disadvantage on their attack rolls
    normal: u32,
    /// Max range of the action. The action cannot target anything beyond this
    /// range
    max: u32,
}

impl TargetingRange {
    pub fn new<U>(normal: f32) -> Self
    where
        U: Unit + Conversion<f32, T = f32>,
    {
        let normal = Self::length_to_mm(Length::new::<U>(normal));
        TargetingRange {
            max: normal,
            normal,
        }
    }

    pub fn with_max<U>(normal: f32, max: f32) -> Self
    where
        U: Unit + Conversion<f32, T = f32>,
    {
        let normal = Self::length_to_mm(Length::new::<U>(normal));
        let max = Self::length_to_mm(Length::new::<U>(max));
        TargetingRange { normal, max }
    }

    pub fn normal(&self) -> Length {
        Self::mm_to_length(self.normal)
    }

    pub fn max(&self) -> Length {
        Self::mm_to_length(self.max)
    }

    pub fn in_range(&self, distance: Length) -> bool {
        let distance_mm = Self::length_to_mm(distance);
        distance_mm <= self.max
    }

    fn length_to_mm(length: Length) -> u32 {
        let length_mm = length.get::<meter>() * 1000.0;
        length_mm.round() as u32
    }

    fn mm_to_length(mm: u32) -> Length {
        Length::new::<meter>(mm as f32 / 1000.0)
    }

    /// The range `factor` times as far, e.g. Distant Spell's double
    pub fn times(&self, factor: u32) -> Self {
        TargetingRange {
            normal: self.normal * factor,
            max: self.max * factor,
        }
    }

    /// The range `feet` farther, normal and long alike, e.g. Eldritch Spear's
    pub fn plus_feet(&self, feet: f32) -> Self {
        let extra = Self::length_to_mm(Length::new::<foot>(feet));
        TargetingRange {
            normal: self.normal + extra,
            max: self.max + extra,
        }
    }

    pub fn is_melee(&self) -> bool {
        // TODO: Not the most elegant way to check for melee range
        self.max <= MELEE_RANGE_REACH.max
    }
}

impl fmt::Display for TargetingRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.normal == self.max {
            write!(f, "{} m", self.normal as f32 / 1000.0)
        } else {
            write!(
                f,
                "{} / {} m",
                self.normal as f32 / 1000.0,
                self.max as f32 / 1000.0
            )
        }
    }
}

// TODO: Proper deserialzation to support more units than meters

impl_string_schema!(
    TargetingRange,
    "TargetingRange",
    "description": "Range in meters: `<range>` or `<normal>/<max>` (targeting beyond normal \
         range has disadvantage).",
    "examples": ["1.5", "10/40"]
);

impl FromStr for TargetingRange {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let parts: Vec<&str> = s.split('/').map(|part| part.trim()).collect();
        if parts.len() == 1 {
            let normal: f32 = parts[0]
                .parse()
                .map_err(|_| format!("Invalid range value: {}", parts[0]))?;
            Ok(TargetingRange::new::<meter>(normal))
        } else if parts.len() == 2 {
            let normal: f32 = parts[0]
                .parse()
                .map_err(|_| format!("Invalid range value: {}", parts[0]))?;
            let max: f32 = parts[1]
                .parse()
                .map_err(|_| format!("Invalid range value: {}", parts[1]))?;
            Ok(TargetingRange::with_max::<meter>(normal, max))
        } else {
            Err(format!("Invalid range format: {}", s))
        }
    }
}

impl TryFrom<String> for TargetingRange {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl From<TargetingRange> for String {
    fn from(spec: TargetingRange) -> Self {
        spec.to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TargetingCheck {
    Range,
    LineOfSight,
}
