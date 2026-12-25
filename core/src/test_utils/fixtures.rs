pub mod creatures {

    use hecs::{Entity, World};

    use crate::{
        components::{ability::Ability, modifier::ModifierSource, skill::Skill},
        systems::{self, level_up::LevelUpDecision},
    };

    pub mod heroes {
        use std::collections::{HashMap, HashSet};

        use crate::{
            components::{
                id::{
                    BackgroundId, ClassId, EffectId, FeatId, ItemId, Name, SpeciesId, SpellId,
                    SubclassId, SubspeciesId,
                },
                level_up::ChoiceItem,
                modifier::KeyedModifiable,
                skill::SkillSet,
                spells::spellbook::{GrantedSpellSource, SpellSource},
            },
            entities::creature::CharacterTemplate,
            registry::registry::ClassesRegistry,
        };

        use super::*;

        /// A spell the Magic Initiate feat for `list` ("cleric" or "wizard") grants
        fn magic_initiate_spell(list: &str, id: &str, level: u8) -> ChoiceItem {
            ChoiceItem::Spell(
                SpellId::new("nat20_core", id),
                SpellSource::Granted {
                    source: GrantedSpellSource::Feat(FeatId::new(
                        "nat20_core",
                        &format!("feat.magic_initiate.{list}"),
                    )),
                    level,
                },
            )
        }

        /// Magic Initiate's two cantrips from `list`
        pub fn magic_initiate_cantrips(list: &str, cantrips: [&str; 2]) -> LevelUpDecision {
            LevelUpDecision::from_choice(
                format!("choice.magic_initiate.{list}.cantrips"),
                cantrips
                    .iter()
                    .map(|id| magic_initiate_spell(list, id, 0))
                    .collect(),
            )
        }

        /// Eldritch Invocations, by their names after `feat.warlock.invocation.`
        pub fn invocations<const N: usize>(names: [&str; N]) -> LevelUpDecision {
            LevelUpDecision::from_choice(
                "choice.warlock.eldritch_invocations",
                names
                    .iter()
                    .map(|name| {
                        ChoiceItem::Feat(FeatId::new(
                            "nat20_core",
                            format!("feat.warlock.invocation.{name}"),
                        ))
                    })
                    .collect(),
            )
        }

        /// Magic Initiate's level 1 spell from `list`
        pub fn magic_initiate_level_1(list: &str, spell: &str) -> LevelUpDecision {
            LevelUpDecision::single_choice_with_id(
                format!("choice.magic_initiate.{list}.spell"),
                magic_initiate_spell(list, spell, 1),
            )
        }

        pub fn add_initiative(world: &mut World, entity: Entity) {
            systems::helpers::get_component_mut::<SkillSet>(world, entity).add_modifier(
                &Skill::Initiative,
                ModifierSource::Custom("Admin testing".to_string()),
                20,
            );
        }

        pub fn barbarian(levels: u8) -> CharacterTemplate {
            CharacterTemplate {
                name: Name::new("Conan the Barbarian"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    LevelUpDecision::single_choice(ChoiceItem::Species(SpeciesId::new(
                        "nat20_core",
                        "species.dragonborn",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subspecies(SubspeciesId::new(
                        "nat20_core",
                        "subspecies.dragonborn.white",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Background(BackgroundId::new(
                        "nat20_core",
                        "background.soldier",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    LevelUpDecision::AbilityScores(
                        ClassesRegistry::get(&ClassId::new("nat20_core", "class.barbarian"))
                            .unwrap()
                            .default_abilities
                            .clone(),
                    ),
                    LevelUpDecision::SkillProficiency(HashSet::from([
                        Skill::Athletics,
                        Skill::Intimidation,
                    ])),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.barbarian",
                        ChoiceItem::Equipment {
                            items: vec![
                                (1, ItemId::new("nat20_core", "item.greataxe")),
                                (4, ItemId::new("nat20_core", "item.handaxe")),
                                (10, ItemId::new("nat20_core", "item.torch")),
                                (2, ItemId::new("nat20_core", "item.oil")),
                            ],
                            money: "15 GP".to_string(),
                        },
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.tool_proficiency.soldier",
                        ChoiceItem::ToolProficiency(ItemId::new(
                            "nat20_core",
                            "item.gaming_set_dice",
                        )),
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.soldier",
                        ChoiceItem::Equipment {
                            items: Vec::new(),
                            money: "50 GP".to_string(),
                        },
                    ),
                    // Level 2
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    // Level 3
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subclass(SubclassId::new(
                        "nat20_core",
                        "subclass.barbarian.path_of_the_berserker",
                    ))),
                    LevelUpDecision::SkillProficiency(HashSet::from([Skill::Survival])),
                    // Level 4
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(
                        Ability::Strength,
                        2,
                    )])),
                    // Level 5
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    // Level 6
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    // Level 7
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    // Level 8
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(
                        Ability::Constitution,
                        2,
                    )])),
                    // Level 9
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    // Level 10
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    // Level 11
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    // Level 12
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(
                        Ability::Constitution,
                        2,
                    )])),
                    // Level 13
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    // Level 14
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    // Level 15
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    // Level 16
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(
                        Ability::Dexterity,
                        2,
                    )])),
                    // Level 17
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.barbarian",
                    ))),
                ],
            }
        }

        pub fn fighter(levels: u8) -> CharacterTemplate {
            CharacterTemplate {
                name: Name::new("Johnny Fighter"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    // TODO: Everyone is dragonborn for now
                    LevelUpDecision::single_choice(ChoiceItem::Species(SpeciesId::new(
                        "nat20_core",
                        "species.dragonborn",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subspecies(SubspeciesId::new(
                        "nat20_core",
                        "subspecies.dragonborn.white",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Background(BackgroundId::new(
                        "nat20_core",
                        "background.soldier",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    LevelUpDecision::AbilityScores(
                        ClassesRegistry::get(&ClassId::new("nat20_core", "class.fighter"))
                            .unwrap()
                            .default_abilities
                            .clone(),
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.fighting_style",
                        ChoiceItem::Feat(FeatId::new(
                            "nat20_core",
                            "feat.fighting_style.great_weapon_fighting",
                        )),
                    ),
                    LevelUpDecision::SkillProficiency(HashSet::from([
                        Skill::Acrobatics,
                        Skill::Perception,
                    ])),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.fighter",
                        ChoiceItem::Equipment {
                            items: vec![
                                (1, ItemId::new("nat20_core", "item.chain_mail")),
                                (1, ItemId::new("nat20_core", "item.greatsword")),
                                (1, ItemId::new("nat20_core", "item.flail")),
                                (8, ItemId::new("nat20_core", "item.javelin")),
                                (10, ItemId::new("nat20_core", "item.torch")),
                                (2, ItemId::new("nat20_core", "item.oil")),
                            ],
                            money: "4 GP".to_string(),
                        },
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.tool_proficiency.soldier",
                        ChoiceItem::ToolProficiency(ItemId::new(
                            "nat20_core",
                            "item.gaming_set_dice",
                        )),
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.soldier",
                        ChoiceItem::Equipment {
                            items: Vec::new(),
                            money: "50 GP".to_string(),
                        },
                    ),
                    // Level 2
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    // Level 3
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subclass(SubclassId::new(
                        "nat20_core",
                        "subclass.fighter.champion",
                    ))),
                    // Level 4
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(
                        Ability::Strength,
                        2,
                    )])),
                    // Level 5
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    // Level 6
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([
                        (Ability::Strength, 1),
                        (Ability::Dexterity, 1),
                    ])),
                    // Level 7
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    LevelUpDecision::single_choice_with_id(
                        "choice.fighting_style",
                        ChoiceItem::Feat(FeatId::new("nat20_core", "feat.fighting_style.defense")),
                    ),
                    // Level 8
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(
                        Ability::Dexterity,
                        2,
                    )])),
                    // Level 9
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    // Level 10
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    // Level 11
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    // Level 12
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(
                        Ability::Dexterity,
                        2,
                    )])),
                    // Level 13
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    // Level 14
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(
                        Ability::Constitution,
                        2,
                    )])),
                    // Level 15
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    // Level 16
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    // Level 14
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(
                        Ability::Constitution,
                        2,
                    )])),
                    // Level 17
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                    // Level 18
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.fighter",
                    ))),
                ],
            }
        }

        pub fn wizard(levels: u8) -> CharacterTemplate {
            CharacterTemplate {
                name: Name::new("Jimmy Wizard"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    // TODO: Everyone is dragonborn for now
                    LevelUpDecision::single_choice(ChoiceItem::Species(SpeciesId::new(
                        "nat20_core",
                        "species.dragonborn",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subspecies(SubspeciesId::new(
                        "nat20_core",
                        "subspecies.dragonborn.red",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Background(BackgroundId::new(
                        "nat20_core",
                        "background.sage",
                    ))),
                    magic_initiate_cantrips("wizard", ["spell.prestidigitation", "spell.mending"]),
                    magic_initiate_level_1("wizard", "spell.longstrider"),
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.wizard",
                    ))),
                    LevelUpDecision::AbilityScores(
                        ClassesRegistry::get(&ClassId::new("nat20_core", "class.wizard"))
                            .unwrap()
                            .default_abilities
                            .clone(),
                    ),
                    LevelUpDecision::SkillProficiency(HashSet::from([
                        Skill::Investigation,
                        Skill::Insight,
                    ])),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.sage",
                        ChoiceItem::Equipment {
                            items: vec![
                                (1, ItemId::new("nat20_core", "item.quarterstaff")),
                                (1, ItemId::new("nat20_core", "item.calligraphers_supplies")),
                                (1, ItemId::new("nat20_core", "item.book")),
                                (8, ItemId::new("nat20_core", "item.parchment")),
                                (1, ItemId::new("nat20_core", "item.robe")),
                            ],
                            money: "8 GP".to_string(),
                        },
                    ),
                    LevelUpDecision::spells(
                        "choice.cantrips",
                        &ClassId::new("nat20_core", "class.wizard"),
                        &None,
                        vec![
                            SpellId::new("nat20_core", "spell.fire_bolt"),
                            SpellId::new("nat20_core", "spell.acid_splash"),
                            SpellId::new("nat20_core", "spell.poison_spray"),
                        ],
                    ),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &ClassId::new("nat20_core", "class.wizard"),
                        &None,
                        vec![
                            SpellId::new("nat20_core", "spell.magic_missile"),
                            SpellId::new("nat20_core", "spell.expeditious_retreat"),
                            SpellId::new("nat20_core", "spell.ice_knife"),
                            SpellId::new("nat20_core", "spell.burning_hands"),
                        ],
                    ),
                    // Level 2
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.wizard",
                    ))),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &ClassId::new("nat20_core", "class.wizard"),
                        &None,
                        vec![SpellId::new("nat20_core", "spell.shield")],
                    ),
                    // Scholar
                    LevelUpDecision::SkillProficiency(HashSet::from([Skill::Investigation])),
                    // Level 3
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.wizard",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subclass(SubclassId::new(
                        "nat20_core",
                        "subclass.wizard.evoker",
                    ))),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &ClassId::new("nat20_core", "class.wizard"),
                        &None,
                        vec![SpellId::new("nat20_core", "spell.scorching_ray")],
                    ),
                    // Level 4
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.wizard",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(
                        Ability::Intelligence,
                        2,
                    )])),
                    LevelUpDecision::spells(
                        "choice.cantrips",
                        &ClassId::new("nat20_core", "class.wizard"),
                        &None,
                        vec![SpellId::new("nat20_core", "spell.ray_of_frost")],
                    ),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &ClassId::new("nat20_core", "class.wizard"),
                        &None,
                        vec![SpellId::new("nat20_core", "spell.false_life")],
                    ),
                    // Level 5
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.wizard",
                    ))),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &ClassId::new("nat20_core", "class.wizard"),
                        &None,
                        vec![
                            SpellId::new("nat20_core", "spell.fireball"),
                            SpellId::new("nat20_core", "spell.counterspell"),
                        ],
                    ),
                    // Level 6
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.wizard",
                    ))),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &ClassId::new("nat20_core", "class.wizard"),
                        &None,
                        vec![SpellId::new("nat20_core", "spell.lightning_bolt")],
                    ),
                    // Level 7
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.wizard",
                    ))),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &ClassId::new("nat20_core", "class.wizard"),
                        &None,
                        vec![SpellId::new("nat20_core", "spell.thunderwave")],
                    ),
                ],
            }
        }

        /// A Cleric with Divine Order: Protector and every Cleric spell core has prepared
        /// (four at level 1, the fifth at level 2). Built for levels 1 to 3.
        pub fn cleric(levels: u8) -> CharacterTemplate {
            let cleric = ClassId::new("nat20_core", "class.cleric");
            let spell = |id: &str| SpellId::new("nat20_core", id);
            CharacterTemplate {
                name: Name::new("Jimmy Cleric"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    LevelUpDecision::single_choice(ChoiceItem::Species(SpeciesId::new(
                        "nat20_core",
                        "species.dragonborn",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subspecies(SubspeciesId::new(
                        "nat20_core",
                        "subspecies.dragonborn.white",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Background(BackgroundId::new(
                        "nat20_core",
                        "background.acolyte",
                    ))),
                    magic_initiate_cantrips("cleric", ["spell.thaumaturgy", "spell.mending"]),
                    magic_initiate_level_1("cleric", "spell.command"),
                    LevelUpDecision::single_choice(ChoiceItem::Class(cleric.clone())),
                    LevelUpDecision::AbilityScores(
                        ClassesRegistry::get(&cleric)
                            .unwrap()
                            .default_abilities
                            .clone(),
                    ),
                    LevelUpDecision::SkillProficiency(HashSet::from([
                        Skill::Medicine,
                        Skill::Persuasion,
                    ])),
                    LevelUpDecision::single_choice_with_id(
                        "choice.divine_order",
                        ChoiceItem::Feat(FeatId::new("nat20_core", "feat.divine_order.protector")),
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.cleric",
                        ChoiceItem::Equipment {
                            items: vec![
                                (1, ItemId::new("nat20_core", "item.shield")),
                                (1, ItemId::new("nat20_core", "item.mace")),
                                (1, ItemId::new("nat20_core", "item.lamp")),
                            ],
                            money: "7 GP".to_string(),
                        },
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.acolyte",
                        ChoiceItem::Equipment {
                            items: Vec::new(),
                            money: "50 GP".to_string(),
                        },
                    ),
                    LevelUpDecision::spells(
                        "choice.cantrips",
                        &cleric,
                        &None,
                        vec![
                            spell("spell.guidance"),
                            spell("spell.sacred_flame"),
                            spell("spell.spare_the_dying"),
                        ],
                    ),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &cleric,
                        &None,
                        vec![
                            spell("spell.bless"),
                            spell("spell.cure_wounds"),
                            spell("spell.guiding_bolt"),
                            spell("spell.healing_word"),
                        ],
                    ),
                    // Level 2
                    LevelUpDecision::single_choice(ChoiceItem::Class(cleric.clone())),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &cleric,
                        &None,
                        vec![spell("spell.shield_of_faith")],
                    ),
                    // Level 3
                    LevelUpDecision::single_choice(ChoiceItem::Class(cleric.clone())),
                    LevelUpDecision::single_choice(ChoiceItem::Subclass(SubclassId::new(
                        "nat20_core",
                        "subclass.cleric.life_domain",
                    ))),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &cleric,
                        &None,
                        vec![spell("spell.hold_person")],
                    ),
                    // Level 4
                    LevelUpDecision::single_choice(ChoiceItem::Class(cleric.clone())),
                    LevelUpDecision::spells(
                        "choice.cantrips",
                        &cleric,
                        &None,
                        vec![spell("spell.mending")],
                    ),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &cleric,
                        &None,
                        vec![spell("spell.command")],
                    ),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(Ability::Wisdom, 2)])),
                ],
            }
        }

        /// A Paladin with the Defense style who prepares Bless, Command and, at level 2,
        /// Cure Wounds. Built for levels 1 and 2.
        pub fn paladin(levels: u8) -> CharacterTemplate {
            let paladin = ClassId::new("nat20_core", "class.paladin");
            let spell = |id: &str| SpellId::new("nat20_core", id);
            CharacterTemplate {
                name: Name::new("Billy Paladin"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    LevelUpDecision::single_choice(ChoiceItem::Species(SpeciesId::new(
                        "nat20_core",
                        "species.dragonborn",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subspecies(SubspeciesId::new(
                        "nat20_core",
                        "subspecies.dragonborn.white",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Background(BackgroundId::new(
                        "nat20_core",
                        "background.acolyte",
                    ))),
                    magic_initiate_cantrips("cleric", ["spell.thaumaturgy", "spell.guidance"]),
                    magic_initiate_level_1("cleric", "spell.healing_word"),
                    LevelUpDecision::single_choice(ChoiceItem::Class(paladin.clone())),
                    LevelUpDecision::AbilityScores(
                        ClassesRegistry::get(&paladin)
                            .unwrap()
                            .default_abilities
                            .clone(),
                    ),
                    LevelUpDecision::SkillProficiency(HashSet::from([
                        Skill::Intimidation,
                        Skill::Persuasion,
                    ])),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.paladin",
                        ChoiceItem::Equipment {
                            items: vec![
                                (1, ItemId::new("nat20_core", "item.chain_mail")),
                                (1, ItemId::new("nat20_core", "item.shield")),
                                (1, ItemId::new("nat20_core", "item.longsword")),
                                (6, ItemId::new("nat20_core", "item.javelin")),
                                (1, ItemId::new("nat20_core", "item.lamp")),
                            ],
                            money: "9 GP".to_string(),
                        },
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.acolyte",
                        ChoiceItem::Equipment {
                            items: Vec::new(),
                            money: "50 GP".to_string(),
                        },
                    ),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &paladin,
                        &None,
                        vec![spell("spell.bless"), spell("spell.command")],
                    ),
                    // Level 2
                    LevelUpDecision::single_choice(ChoiceItem::Class(paladin.clone())),
                    LevelUpDecision::single_choice_with_id(
                        "choice.fighting_style",
                        ChoiceItem::Feat(FeatId::new("nat20_core", "feat.fighting_style.defense")),
                    ),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &paladin,
                        &None,
                        vec![spell("spell.cure_wounds")],
                    ),
                ],
            }
        }

        /// A Hunter Ranger with the Archery style and Colossus Slayer, who prepares
        /// Cure Wounds and Longstrider, then Detect Magic, Alarm and Speak with
        /// Animals, and raises Dexterity at level 4. Built for levels 1 to 4.
        pub fn ranger(levels: u8) -> CharacterTemplate {
            let ranger = ClassId::new("nat20_core", "class.ranger");
            let spells = |ids: &[&str]| {
                LevelUpDecision::spells(
                    "choice.spells",
                    &ranger,
                    &None,
                    ids.iter()
                        .map(|id| SpellId::new("nat20_core", *id))
                        .collect(),
                )
            };
            CharacterTemplate {
                name: Name::new("Robin Ranger"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    LevelUpDecision::single_choice(ChoiceItem::Species(SpeciesId::new(
                        "nat20_core",
                        "species.dragonborn",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subspecies(SubspeciesId::new(
                        "nat20_core",
                        "subspecies.dragonborn.white",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Background(BackgroundId::new(
                        "nat20_core",
                        "background.soldier",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Class(ranger.clone())),
                    LevelUpDecision::AbilityScores(
                        ClassesRegistry::get(&ranger)
                            .unwrap()
                            .default_abilities
                            .clone(),
                    ),
                    LevelUpDecision::SkillProficiency(HashSet::from([
                        Skill::Perception,
                        Skill::Stealth,
                        Skill::Survival,
                    ])),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.ranger",
                        ChoiceItem::Equipment {
                            items: vec![
                                (1, ItemId::new("nat20_core", "item.studded_leather_armor")),
                                (1, ItemId::new("nat20_core", "item.scimitar")),
                                (1, ItemId::new("nat20_core", "item.shortsword")),
                                (1, ItemId::new("nat20_core", "item.longbow")),
                                (1, ItemId::new("nat20_core", "item.arrows")),
                                (1, ItemId::new("nat20_core", "item.quiver")),
                                (
                                    1,
                                    ItemId::new(
                                        "nat20_core",
                                        "item.druidic_focus_sprig_of_mistletoe",
                                    ),
                                ),
                                (1, ItemId::new("nat20_core", "item.explorers_pack")),
                            ],
                            money: "7 GP".to_string(),
                        },
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.tool_proficiency.soldier",
                        ChoiceItem::ToolProficiency(ItemId::new(
                            "nat20_core",
                            "item.gaming_set_dice",
                        )),
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.soldier",
                        ChoiceItem::Equipment {
                            items: Vec::new(),
                            money: "50 GP".to_string(),
                        },
                    ),
                    spells(&["spell.cure_wounds", "spell.longstrider"]),
                    // Level 2
                    LevelUpDecision::single_choice(ChoiceItem::Class(ranger.clone())),
                    LevelUpDecision::single_choice_with_id(
                        "choice.fighting_style",
                        ChoiceItem::Feat(FeatId::new("nat20_core", "feat.fighting_style.archery")),
                    ),
                    // Deft Explorer's Expertise
                    LevelUpDecision::SkillProficiency(HashSet::from([Skill::Survival])),
                    spells(&["spell.detect_magic"]),
                    // Level 3
                    LevelUpDecision::single_choice(ChoiceItem::Class(ranger.clone())),
                    LevelUpDecision::single_choice(ChoiceItem::Subclass(SubclassId::new(
                        "nat20_core",
                        "subclass.ranger.hunter",
                    ))),
                    LevelUpDecision::single_choice_with_id(
                        "choice.hunters_prey",
                        ChoiceItem::Effect(EffectId::new(
                            "nat20_core",
                            "effect.ranger.hunter.colossus_slayer",
                        )),
                    ),
                    spells(&["spell.alarm"]),
                    // Level 4
                    LevelUpDecision::single_choice(ChoiceItem::Class(ranger.clone())),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(
                        Ability::Dexterity,
                        2,
                    )])),
                    spells(&["spell.speak_with_animals"]),
                ],
            }
        }

        /// A bard of the College of Lore who plays the lute, the flute and the drum. She
        /// knows Mending and Minor Illusion, then Dancing Lights; Cure Wounds, Healing Word,
        /// Sleep and Thunderwave, then Faerie Fire, Hold Person and Invisibility; has
        /// Expertise in Performance and Persuasion; and raises Charisma at level 4. Built for
        /// levels 1 to 4.
        pub fn bard(levels: u8) -> CharacterTemplate {
            let bard = ClassId::new("nat20_core", "class.bard");
            let pick = |id: &str, ids: &[&str]| {
                LevelUpDecision::spells(
                    id,
                    &bard,
                    &None,
                    ids.iter()
                        .map(|id| SpellId::new("nat20_core", *id))
                        .collect(),
                )
            };
            CharacterTemplate {
                name: Name::new("Bella Bard"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    LevelUpDecision::single_choice(ChoiceItem::Species(SpeciesId::new(
                        "nat20_core",
                        "species.dragonborn",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subspecies(SubspeciesId::new(
                        "nat20_core",
                        "subspecies.dragonborn.red",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Background(BackgroundId::new(
                        "nat20_core",
                        "background.soldier",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Class(bard.clone())),
                    LevelUpDecision::AbilityScores(
                        ClassesRegistry::get(&bard)
                            .unwrap()
                            .default_abilities
                            .clone(),
                    ),
                    LevelUpDecision::SkillProficiency(HashSet::from([
                        Skill::Performance,
                        Skill::Persuasion,
                        Skill::Stealth,
                    ])),
                    LevelUpDecision::from_choice(
                        "choice.tool_proficiency.bard",
                        ["item.lute", "item.flute", "item.drum"]
                            .map(|id| ChoiceItem::ToolProficiency(ItemId::new("nat20_core", id)))
                            .to_vec(),
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.bard",
                        ChoiceItem::Equipment {
                            items: vec![
                                (1, ItemId::new("nat20_core", "item.leather_armor")),
                                (2, ItemId::new("nat20_core", "item.dagger")),
                                (1, ItemId::new("nat20_core", "item.lute")),
                                (1, ItemId::new("nat20_core", "item.entertainers_pack")),
                            ],
                            money: "19 GP".to_string(),
                        },
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.tool_proficiency.soldier",
                        ChoiceItem::ToolProficiency(ItemId::new(
                            "nat20_core",
                            "item.gaming_set_dice",
                        )),
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.soldier",
                        ChoiceItem::Equipment {
                            items: Vec::new(),
                            money: "50 GP".to_string(),
                        },
                    ),
                    pick(
                        "choice.cantrips",
                        &["spell.mending", "spell.minor_illusion"],
                    ),
                    pick(
                        "choice.spells",
                        &[
                            "spell.cure_wounds",
                            "spell.healing_word",
                            "spell.sleep",
                            "spell.thunderwave",
                        ],
                    ),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 2
                    LevelUpDecision::single_choice(ChoiceItem::Class(bard.clone())),
                    LevelUpDecision::SkillProficiency(HashSet::from([
                        Skill::Performance,
                        Skill::Persuasion,
                    ])),
                    pick("choice.spells", &["spell.faerie_fire"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 3
                    LevelUpDecision::single_choice(ChoiceItem::Class(bard.clone())),
                    LevelUpDecision::single_choice(ChoiceItem::Subclass(SubclassId::new(
                        "nat20_core",
                        "subclass.bard.college_of_lore",
                    ))),
                    LevelUpDecision::SkillProficiency(HashSet::from([
                        Skill::History,
                        Skill::Insight,
                        Skill::Perception,
                    ])),
                    pick("choice.spells", &["spell.hold_person"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 4
                    LevelUpDecision::single_choice(ChoiceItem::Class(bard.clone())),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(
                        Ability::Charisma,
                        2,
                    )])),
                    pick("choice.spells", &["spell.invisibility"]),
                    pick("choice.cantrips", &["spell.dancing_lights"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                ],
            }
        }

        /// A druid of the Circle of the Land, a Warden, whose land is temperate. She knows
        /// Druidcraft and Guidance, then Mending; prepares Cure Wounds, Faerie Fire, Healing
        /// Word and Thunderwave, then one more spell a level; takes the forms of a Rat, a
        /// Riding Horse, a Spider and a Wolf, then of an Ape and a Black Bear; and raises
        /// Wisdom at level 4. Built for levels 1 to 4.
        pub fn druid(levels: u8) -> CharacterTemplate {
            let druid = ClassId::new("nat20_core", "class.druid");
            let pick = |id: &str, ids: &[&str]| {
                LevelUpDecision::spells(
                    id,
                    &druid,
                    &None,
                    ids.iter()
                        .map(|id| SpellId::new("nat20_core", *id))
                        .collect(),
                )
            };
            let forms = |id: &str, beasts: &[&str]| {
                LevelUpDecision::from_choice(
                    id,
                    beasts
                        .iter()
                        .map(|beast| {
                            ChoiceItem::Feat(FeatId::new(
                                "nat20_core",
                                format!("feat.wild_shape.{beast}"),
                            ))
                        })
                        .collect(),
                )
            };
            CharacterTemplate {
                name: Name::new("Dora Druid"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    LevelUpDecision::single_choice(ChoiceItem::Species(SpeciesId::new(
                        "nat20_core",
                        "species.dragonborn",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subspecies(SubspeciesId::new(
                        "nat20_core",
                        "subspecies.dragonborn.red",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Background(BackgroundId::new(
                        "nat20_core",
                        "background.soldier",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Class(druid.clone())),
                    LevelUpDecision::AbilityScores(
                        ClassesRegistry::get(&druid)
                            .unwrap()
                            .default_abilities
                            .clone(),
                    ),
                    LevelUpDecision::SkillProficiency(HashSet::from([
                        Skill::Nature,
                        Skill::Perception,
                    ])),
                    LevelUpDecision::single_choice_with_id(
                        "choice.primal_order",
                        ChoiceItem::Feat(FeatId::new("nat20_core", "feat.primal_order.warden")),
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.druid",
                        ChoiceItem::Equipment {
                            items: vec![
                                (1, ItemId::new("nat20_core", "item.leather_armor")),
                                (1, ItemId::new("nat20_core", "item.shield")),
                                (1, ItemId::new("nat20_core", "item.sickle")),
                                (
                                    1,
                                    ItemId::new("nat20_core", "item.druidic_focus_wooden_staff"),
                                ),
                                (1, ItemId::new("nat20_core", "item.explorers_pack")),
                                (1, ItemId::new("nat20_core", "item.herbalism_kit")),
                            ],
                            money: "9 GP".to_string(),
                        },
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.tool_proficiency.soldier",
                        ChoiceItem::ToolProficiency(ItemId::new(
                            "nat20_core",
                            "item.gaming_set_dice",
                        )),
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.soldier",
                        ChoiceItem::Equipment {
                            items: Vec::new(),
                            money: "50 GP".to_string(),
                        },
                    ),
                    pick("choice.cantrips", &["spell.druidcraft", "spell.guidance"]),
                    pick(
                        "choice.spells",
                        &[
                            "spell.cure_wounds",
                            "spell.faerie_fire",
                            "spell.healing_word",
                            "spell.thunderwave",
                        ],
                    ),
                    // Level 2
                    LevelUpDecision::single_choice(ChoiceItem::Class(druid.clone())),
                    forms(
                        "choice.druid.known_forms",
                        &["rat", "riding_horse", "spider", "wolf"],
                    ),
                    pick("choice.spells", &["spell.ice_knife"]),
                    // Level 3
                    LevelUpDecision::single_choice(ChoiceItem::Class(druid.clone())),
                    LevelUpDecision::single_choice(ChoiceItem::Subclass(SubclassId::new(
                        "nat20_core",
                        "subclass.druid.circle_of_the_land",
                    ))),
                    LevelUpDecision::single_choice_with_id(
                        "choice.druid.land",
                        ChoiceItem::Effect(EffectId::new(
                            "nat20_core",
                            "effect.druid.circle_of_the_land.temperate",
                        )),
                    ),
                    pick("choice.spells", &["spell.hold_person"]),
                    // Level 4
                    LevelUpDecision::single_choice(ChoiceItem::Class(druid.clone())),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(Ability::Wisdom, 2)])),
                    forms("choice.druid.known_forms.level_4", &["ape", "black_bear"]),
                    pick("choice.spells", &["spell.pass_without_trace"]),
                    pick("choice.cantrips", &["spell.mending"]),
                ],
            }
        }

        /// A Monk, Warrior of the Open Hand, with a Spear, five Daggers and a Flute, who raises
        /// Wisdom at level 4. Built for levels 1 to 4.
        pub fn monk(levels: u8) -> CharacterTemplate {
            let monk = ClassId::new("nat20_core", "class.monk");
            let item = |id: &str| ItemId::new("nat20_core", id);
            CharacterTemplate {
                name: Name::new("Mina Monk"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    LevelUpDecision::single_choice(ChoiceItem::Species(SpeciesId::new(
                        "nat20_core",
                        "species.dragonborn",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subspecies(SubspeciesId::new(
                        "nat20_core",
                        "subspecies.dragonborn.red",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Background(BackgroundId::new(
                        "nat20_core",
                        "background.soldier",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Class(monk.clone())),
                    LevelUpDecision::AbilityScores(
                        ClassesRegistry::get(&monk)
                            .unwrap()
                            .default_abilities
                            .clone(),
                    ),
                    LevelUpDecision::SkillProficiency(HashSet::from([
                        Skill::Acrobatics,
                        Skill::Insight,
                    ])),
                    LevelUpDecision::single_choice_with_id(
                        "choice.tool_proficiency.monk",
                        ChoiceItem::ToolProficiency(item("item.flute")),
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.monk",
                        ChoiceItem::Equipment {
                            items: vec![
                                (1, item("item.spear")),
                                (5, item("item.dagger")),
                                (1, item("item.flute")),
                                (1, item("item.explorers_pack")),
                            ],
                            money: "11 GP".to_string(),
                        },
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.tool_proficiency.soldier",
                        ChoiceItem::ToolProficiency(item("item.gaming_set_dice")),
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.soldier",
                        ChoiceItem::Equipment {
                            items: Vec::new(),
                            money: "50 GP".to_string(),
                        },
                    ),
                    // Level 2
                    LevelUpDecision::single_choice(ChoiceItem::Class(monk.clone())),
                    // Level 3
                    LevelUpDecision::single_choice(ChoiceItem::Class(monk.clone())),
                    LevelUpDecision::single_choice(ChoiceItem::Subclass(SubclassId::new(
                        "nat20_core",
                        "subclass.monk.warrior_of_the_open_hand",
                    ))),
                    // Level 4
                    LevelUpDecision::single_choice(ChoiceItem::Class(monk.clone())),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(Ability::Wisdom, 2)])),
                ],
            }
        }

        /// A Rogue, a Thief, with a Shortsword, two Daggers and a Shortbow, an expert in Sleight
        /// of Hand and Perception, who raises Dexterity and Constitution at level 4. Built for
        /// levels 1 to 4.
        pub fn rogue(levels: u8) -> CharacterTemplate {
            let rogue = ClassId::new("nat20_core", "class.rogue");
            let item = |id: &str| ItemId::new("nat20_core", id);
            CharacterTemplate {
                name: Name::new("Roza Rogue"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    LevelUpDecision::single_choice(ChoiceItem::Species(SpeciesId::new(
                        "nat20_core",
                        "species.dragonborn",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subspecies(SubspeciesId::new(
                        "nat20_core",
                        "subspecies.dragonborn.red",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Background(BackgroundId::new(
                        "nat20_core",
                        "background.soldier",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Class(rogue.clone())),
                    LevelUpDecision::AbilityScores(
                        ClassesRegistry::get(&rogue)
                            .unwrap()
                            .default_abilities
                            .clone(),
                    ),
                    LevelUpDecision::SkillProficiency(HashSet::from([
                        Skill::Acrobatics,
                        Skill::Investigation,
                        Skill::Perception,
                        Skill::SleightOfHand,
                    ])),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.rogue",
                        ChoiceItem::Equipment {
                            items: vec![
                                (1, item("item.leather_armor")),
                                (2, item("item.dagger")),
                                (1, item("item.shortsword")),
                                (1, item("item.shortbow")),
                                (1, item("item.arrows")),
                                (1, item("item.quiver")),
                                (1, item("item.thieves_tools")),
                                (1, item("item.burglars_pack")),
                            ],
                            money: "8 GP".to_string(),
                        },
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.tool_proficiency.soldier",
                        ChoiceItem::ToolProficiency(item("item.gaming_set_dice")),
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.soldier",
                        ChoiceItem::Equipment {
                            items: Vec::new(),
                            money: "50 GP".to_string(),
                        },
                    ),
                    // Expertise
                    LevelUpDecision::SkillProficiency(HashSet::from([
                        Skill::Perception,
                        Skill::SleightOfHand,
                    ])),
                    // Level 2
                    LevelUpDecision::single_choice(ChoiceItem::Class(rogue.clone())),
                    // Level 3
                    LevelUpDecision::single_choice(ChoiceItem::Class(rogue.clone())),
                    LevelUpDecision::single_choice(ChoiceItem::Subclass(SubclassId::new(
                        "nat20_core",
                        "subclass.rogue.thief",
                    ))),
                    // Level 4
                    LevelUpDecision::single_choice(ChoiceItem::Class(rogue.clone())),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([
                        (Ability::Dexterity, 1),
                        (Ability::Constitution, 1),
                    ])),
                ],
            }
        }

        /// A Draconic Sorcerer who knows Fire Bolt, Mending, Minor Illusion and
        /// Prestidigitation, then Ray of Frost; Magic Missile and Shield, then Sleep and
        /// Burning Hands, Misty Step and Scorching Ray, and Invisibility; and raises
        /// Charisma at level 4. Built for levels 1 to 4.
        pub fn sorcerer(levels: u8) -> CharacterTemplate {
            let sorcerer = ClassId::new("nat20_core", "class.sorcerer");
            let pick = |id: &str, ids: &[&str]| {
                LevelUpDecision::spells(
                    id,
                    &sorcerer,
                    &None,
                    ids.iter()
                        .map(|id| SpellId::new("nat20_core", *id))
                        .collect(),
                )
            };
            CharacterTemplate {
                name: Name::new("Sunny Sorcerer"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    LevelUpDecision::single_choice(ChoiceItem::Species(SpeciesId::new(
                        "nat20_core",
                        "species.dragonborn",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subspecies(SubspeciesId::new(
                        "nat20_core",
                        "subspecies.dragonborn.red",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Background(BackgroundId::new(
                        "nat20_core",
                        "background.soldier",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Class(sorcerer.clone())),
                    LevelUpDecision::AbilityScores(
                        ClassesRegistry::get(&sorcerer)
                            .unwrap()
                            .default_abilities
                            .clone(),
                    ),
                    LevelUpDecision::SkillProficiency(HashSet::from([
                        Skill::Arcana,
                        Skill::Persuasion,
                    ])),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.sorcerer",
                        ChoiceItem::Equipment {
                            items: vec![
                                (1, ItemId::new("nat20_core", "item.spear")),
                                (2, ItemId::new("nat20_core", "item.dagger")),
                                (1, ItemId::new("nat20_core", "item.arcane_focus_crystal")),
                                (1, ItemId::new("nat20_core", "item.dungeoneers_pack")),
                            ],
                            money: "28 GP".to_string(),
                        },
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.tool_proficiency.soldier",
                        ChoiceItem::ToolProficiency(ItemId::new(
                            "nat20_core",
                            "item.gaming_set_dice",
                        )),
                    ),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.soldier",
                        ChoiceItem::Equipment {
                            items: Vec::new(),
                            money: "50 GP".to_string(),
                        },
                    ),
                    pick(
                        "choice.cantrips",
                        &[
                            "spell.fire_bolt",
                            "spell.mending",
                            "spell.minor_illusion",
                            "spell.prestidigitation",
                        ],
                    ),
                    pick("choice.spells", &["spell.magic_missile", "spell.shield"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 2
                    LevelUpDecision::single_choice(ChoiceItem::Class(sorcerer.clone())),
                    LevelUpDecision::from_choice(
                        "choice.sorcerer.metamagic",
                        vec![
                            ChoiceItem::Feat(FeatId::new(
                                "nat20_core",
                                "feat.metamagic.quickened_spell",
                            )),
                            ChoiceItem::Feat(FeatId::new(
                                "nat20_core",
                                "feat.metamagic.empowered_spell",
                            )),
                        ],
                    ),
                    pick("choice.spells", &["spell.sleep", "spell.burning_hands"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 3
                    LevelUpDecision::single_choice(ChoiceItem::Class(sorcerer.clone())),
                    LevelUpDecision::single_choice(ChoiceItem::Subclass(SubclassId::new(
                        "nat20_core",
                        "subclass.sorcerer.draconic_sorcery",
                    ))),
                    pick(
                        "choice.spells",
                        &["spell.misty_step", "spell.scorching_ray"],
                    ),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 4
                    LevelUpDecision::single_choice(ChoiceItem::Class(sorcerer.clone())),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(
                        Ability::Charisma,
                        2,
                    )])),
                    pick("choice.spells", &["spell.invisibility"]),
                    pick("choice.cantrips", &["spell.ray_of_frost"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                ],
            }
        }

        pub fn warlock(levels: u8) -> CharacterTemplate {
            CharacterTemplate {
                name: Name::new("Bobby Warlock"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    // TODO: Everyone is dragonborn for now
                    LevelUpDecision::single_choice(ChoiceItem::Species(SpeciesId::new(
                        "nat20_core",
                        "species.dragonborn",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subspecies(SubspeciesId::new(
                        "nat20_core",
                        "subspecies.dragonborn.black",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Background(BackgroundId::new(
                        "nat20_core",
                        "background.acolyte",
                    ))),
                    magic_initiate_cantrips("cleric", ["spell.thaumaturgy", "spell.mending"]),
                    magic_initiate_level_1("cleric", "spell.command"),
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.warlock",
                    ))),
                    LevelUpDecision::AbilityScores(
                        ClassesRegistry::get(&ClassId::new("nat20_core", "class.warlock"))
                            .unwrap()
                            .default_abilities
                            .clone(),
                    ),
                    LevelUpDecision::SkillProficiency(HashSet::from([
                        Skill::Arcana,
                        Skill::Deception,
                    ])),
                    LevelUpDecision::single_choice_with_id(
                        "choice.starting_equipment.acolyte",
                        ChoiceItem::Equipment {
                            items: vec![
                                (1, ItemId::new("nat20_core", "item.calligraphers_supplies")),
                                (1, ItemId::new("nat20_core", "item.book")),
                                (1, ItemId::new("nat20_core", "item.holy_symbol_amulet")),
                                (10, ItemId::new("nat20_core", "item.parchment")),
                                (1, ItemId::new("nat20_core", "item.robe")),
                            ],
                            money: "8 GP".to_string(),
                        },
                    ),
                    LevelUpDecision::spells(
                        "choice.cantrips",
                        &ClassId::new("nat20_core", "class.warlock"),
                        &None,
                        vec![
                            SpellId::new("nat20_core", "spell.eldritch_blast"),
                            SpellId::new("nat20_core", "spell.poison_spray"),
                        ],
                    ),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &ClassId::new("nat20_core", "class.warlock"),
                        &None,
                        vec![
                            SpellId::new("nat20_core", "spell.expeditious_retreat"),
                            SpellId::new("nat20_core", "spell.hellish_rebuke"),
                        ],
                    ),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    invocations(["eldritch_mind"]),
                    // Level 2
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.warlock",
                    ))),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &ClassId::new("nat20_core", "class.warlock"),
                        &None,
                        vec![SpellId::new("nat20_core", "spell.hex")],
                    ),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    invocations(["devils_sight", "fiendish_vigor"]),
                    // Level 3
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.warlock",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Subclass(SubclassId::new(
                        "nat20_core",
                        "subclass.warlock.fiend_patron",
                    ))),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &ClassId::new("nat20_core", "class.warlock"),
                        &None,
                        vec![SpellId::new("nat20_core", "spell.hold_person")],
                    ),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 4
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.warlock",
                    ))),
                    LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new(
                        "nat20_core",
                        "feat.ability_score_improvement",
                    ))),
                    LevelUpDecision::AbilityScoreImprovement(HashMap::from([(
                        Ability::Charisma,
                        2,
                    )])),
                    LevelUpDecision::spells(
                        "choice.spells",
                        &ClassId::new("nat20_core", "class.warlock"),
                        &None,
                        vec![SpellId::new("nat20_core", "spell.misty_step")],
                    ),
                    LevelUpDecision::spells(
                        "choice.cantrips",
                        &ClassId::new("nat20_core", "class.warlock"),
                        &None,
                        vec![SpellId::new("nat20_core", "spell.prestidigitation")],
                    ),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 5
                    LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new(
                        "nat20_core",
                        "class.warlock",
                    ))),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                ],
            }
        }
    }
}

pub mod engine {
    use crate::engine::{
        engine_state::EngineState,
        geometry::{WorldGeometry, WorldGeometrySource},
    };

    pub fn engine_state() -> EngineState {
        EngineState::new(
            WorldGeometry::try_from(WorldGeometrySource::Cached {
                identifier: "scenario_terrain".to_string(),
            })
            .unwrap(),
        )
    }
}
