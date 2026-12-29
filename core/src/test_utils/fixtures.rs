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

        fn pick_species(id: &str) -> LevelUpDecision {
            LevelUpDecision::single_choice(ChoiceItem::Species(SpeciesId::new("nat20_core", id)))
        }

        fn pick_subspecies(id: &str) -> LevelUpDecision {
            LevelUpDecision::single_choice(ChoiceItem::Subspecies(SubspeciesId::new(
                "nat20_core",
                id,
            )))
        }

        fn pick_background(id: &str) -> LevelUpDecision {
            LevelUpDecision::single_choice(ChoiceItem::Background(BackgroundId::new(
                "nat20_core",
                id,
            )))
        }

        fn pick_class(id: &str) -> LevelUpDecision {
            LevelUpDecision::single_choice(ChoiceItem::Class(ClassId::new("nat20_core", id)))
        }

        fn pick_subclass(id: &str) -> LevelUpDecision {
            LevelUpDecision::single_choice(ChoiceItem::Subclass(SubclassId::new("nat20_core", id)))
        }

        fn pick_feat(id: &str) -> LevelUpDecision {
            LevelUpDecision::single_choice(ChoiceItem::Feat(FeatId::new("nat20_core", id)))
        }

        /// The ability scores the class suggests
        fn default_scores(class: &str) -> LevelUpDecision {
            LevelUpDecision::AbilityScores(
                ClassesRegistry::get(&ClassId::new("nat20_core", class))
                    .unwrap()
                    .default_abilities
                    .clone(),
            )
        }

        fn raise<const N: usize>(abilities: [(Ability, u8); N]) -> LevelUpDecision {
            LevelUpDecision::AbilityScoreImprovement(HashMap::from(abilities))
        }

        fn train<const N: usize>(skills: [Skill; N]) -> LevelUpDecision {
            LevelUpDecision::SkillProficiency(HashSet::from(skills))
        }

        fn tool(choice: &str, item: &str) -> LevelUpDecision {
            LevelUpDecision::single_choice_with_id(
                choice,
                ChoiceItem::ToolProficiency(ItemId::new("nat20_core", item)),
            )
        }

        /// One option of a starting equipment choice, which must be named whole
        fn equipment(choice: &str, items: &[(u8, &str)], money: &str) -> LevelUpDecision {
            LevelUpDecision::single_choice_with_id(
                choice,
                ChoiceItem::Equipment {
                    items: items
                        .iter()
                        .map(|(count, id)| (*count, ItemId::new("nat20_core", *id)))
                        .collect(),
                    money: money.to_string(),
                },
            )
        }

        fn class_spells(choice: &str, class: &str, spells: &[&str]) -> LevelUpDecision {
            LevelUpDecision::spells(
                choice,
                &ClassId::new("nat20_core", class),
                &None,
                spells
                    .iter()
                    .map(|id| SpellId::new("nat20_core", *id))
                    .collect(),
            )
        }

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

        /// `template` with `choice` kept as it is at every level of its class after the
        /// `first`, for a class that asks each time whether to change it
        fn keeping(
            choice: &str,
            first: usize,
            mut template: CharacterTemplate,
        ) -> CharacterTemplate {
            let mut level = 0;
            template.level_up_decisions = template
                .level_up_decisions
                .into_iter()
                .flat_map(|decision| {
                    let gains_a_level = matches!(
                        &decision,
                        LevelUpDecision::Choice { selected, .. }
                            if matches!(selected[..], [ChoiceItem::Class(_)])
                    );
                    level += usize::from(gains_a_level);
                    let kept =
                        (gains_a_level && level > first).then(|| LevelUpDecision::ReplaceFeat {
                            choice: choice.to_string(),
                            feat: None,
                        });
                    [Some(decision), kept].into_iter().flatten()
                })
                .collect();
            template
        }

        /// Magic Initiate's Spell Change at a new level, passed over
        fn keep_initiate_spells() -> LevelUpDecision {
            LevelUpDecision::ReplaceSpells { spells: Vec::new() }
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
                    pick_species("species.dragonborn"),
                    pick_subspecies("subspecies.dragonborn.white"),
                    pick_background("background.soldier"),
                    pick_class("class.barbarian"),
                    default_scores("class.barbarian"),
                    train([Skill::Athletics, Skill::Intimidation]),
                    equipment(
                        "choice.starting_equipment.barbarian",
                        &[
                            (1, "item.greataxe"),
                            (4, "item.handaxe"),
                            (10, "item.torch"),
                            (2, "item.oil"),
                        ],
                        "15 GP",
                    ),
                    tool("choice.tool_proficiency.soldier", "item.gaming_set_dice"),
                    equipment("choice.starting_equipment.soldier", &[], "50 GP"),
                    // Level 2
                    pick_class("class.barbarian"),
                    // Level 3
                    pick_class("class.barbarian"),
                    pick_subclass("subclass.barbarian.path_of_the_berserker"),
                    train([Skill::Survival]),
                    // Level 4
                    pick_class("class.barbarian"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Strength, 2)]),
                    // Level 5
                    pick_class("class.barbarian"),
                    // Level 6
                    pick_class("class.barbarian"),
                    // Level 7
                    pick_class("class.barbarian"),
                    // Level 8
                    pick_class("class.barbarian"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Constitution, 2)]),
                    // Level 9
                    pick_class("class.barbarian"),
                    // Level 10
                    pick_class("class.barbarian"),
                    // Level 11
                    pick_class("class.barbarian"),
                    // Level 12
                    pick_class("class.barbarian"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Constitution, 2)]),
                    // Level 13
                    pick_class("class.barbarian"),
                    // Level 14
                    pick_class("class.barbarian"),
                    // Level 15
                    pick_class("class.barbarian"),
                    // Level 16
                    pick_class("class.barbarian"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Dexterity, 2)]),
                    // Level 17
                    pick_class("class.barbarian"),
                ],
            }
        }

        pub fn fighter(levels: u8) -> CharacterTemplate {
            let template = CharacterTemplate {
                name: Name::new("Johnny Fighter"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    // TODO: Everyone is dragonborn for now
                    pick_species("species.dragonborn"),
                    pick_subspecies("subspecies.dragonborn.white"),
                    pick_background("background.soldier"),
                    pick_class("class.fighter"),
                    default_scores("class.fighter"),
                    LevelUpDecision::single_choice_with_id(
                        "choice.fighting_style",
                        ChoiceItem::Feat(FeatId::new(
                            "nat20_core",
                            "feat.fighting_style.great_weapon_fighting",
                        )),
                    ),
                    train([Skill::Acrobatics, Skill::Perception]),
                    equipment(
                        "choice.starting_equipment.fighter",
                        &[
                            (1, "item.chain_mail"),
                            (1, "item.greatsword"),
                            (1, "item.flail"),
                            (8, "item.javelin"),
                            (10, "item.torch"),
                            (2, "item.oil"),
                        ],
                        "4 GP",
                    ),
                    tool("choice.tool_proficiency.soldier", "item.gaming_set_dice"),
                    equipment("choice.starting_equipment.soldier", &[], "50 GP"),
                    // Level 2
                    pick_class("class.fighter"),
                    // Level 3
                    pick_class("class.fighter"),
                    pick_subclass("subclass.fighter.champion"),
                    // Level 4
                    pick_class("class.fighter"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Strength, 2)]),
                    // Level 5
                    pick_class("class.fighter"),
                    // Level 6
                    pick_class("class.fighter"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Strength, 1), (Ability::Dexterity, 1)]),
                    // Level 7
                    pick_class("class.fighter"),
                    LevelUpDecision::single_choice_with_id(
                        "choice.fighting_style",
                        ChoiceItem::Feat(FeatId::new("nat20_core", "feat.fighting_style.defense")),
                    ),
                    // Level 8
                    pick_class("class.fighter"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Dexterity, 2)]),
                    // Level 9
                    pick_class("class.fighter"),
                    // Level 10
                    pick_class("class.fighter"),
                    // Level 11
                    pick_class("class.fighter"),
                    // Level 12
                    pick_class("class.fighter"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Dexterity, 2)]),
                    // Level 13
                    pick_class("class.fighter"),
                    // Level 14
                    pick_class("class.fighter"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Constitution, 2)]),
                    // Level 15
                    pick_class("class.fighter"),
                    // Level 16
                    pick_class("class.fighter"),
                    // Level 14
                    pick_class("class.fighter"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Constitution, 2)]),
                    // Level 17
                    pick_class("class.fighter"),
                    // Level 18
                    pick_class("class.fighter"),
                ],
            };
            keeping("choice.fighting_style", 1, template)
        }

        pub fn wizard(levels: u8) -> CharacterTemplate {
            let pick = |choice: &str, ids: &[&str]| class_spells(choice, "class.wizard", ids);
            CharacterTemplate {
                name: Name::new("Jimmy Wizard"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    // TODO: Everyone is dragonborn for now
                    pick_species("species.dragonborn"),
                    pick_subspecies("subspecies.dragonborn.red"),
                    pick_background("background.sage"),
                    magic_initiate_cantrips("wizard", ["spell.prestidigitation", "spell.mending"]),
                    magic_initiate_level_1("wizard", "spell.longstrider"),
                    pick_class("class.wizard"),
                    default_scores("class.wizard"),
                    train([Skill::Investigation, Skill::Insight]),
                    equipment(
                        "choice.starting_equipment.sage",
                        &[
                            (1, "item.quarterstaff"),
                            (1, "item.calligraphers_supplies"),
                            (1, "item.book"),
                            (8, "item.parchment"),
                            (1, "item.robe"),
                        ],
                        "8 GP",
                    ),
                    pick(
                        "choice.cantrips",
                        &["spell.fire_bolt", "spell.acid_splash", "spell.poison_spray"],
                    ),
                    pick(
                        "choice.spellbook",
                        &[
                            "spell.magic_missile",
                            "spell.expeditious_retreat",
                            "spell.ice_knife",
                            "spell.burning_hands",
                            "spell.shield",
                            "spell.false_life",
                        ],
                    ),
                    pick(
                        "choice.spells",
                        &[
                            "spell.magic_missile",
                            "spell.expeditious_retreat",
                            "spell.ice_knife",
                            "spell.burning_hands",
                        ],
                    ),
                    // Level 2
                    pick_class("class.wizard"),
                    keep_initiate_spells(),
                    pick(
                        "choice.spellbook",
                        &["spell.charm_person", "spell.mage_armor"],
                    ),
                    pick("choice.spells", &["spell.shield"]),
                    // Scholar
                    train([Skill::Investigation]),
                    // Level 3
                    pick_class("class.wizard"),
                    keep_initiate_spells(),
                    pick_subclass("subclass.wizard.evoker"),
                    pick(
                        "choice.spellbook",
                        &["spell.scorching_ray", "spell.misty_step"],
                    ),
                    pick(
                        "choice.evocation_savant",
                        &["spell.shatter", "spell.thunderwave"],
                    ),
                    pick("choice.spells", &["spell.scorching_ray"]),
                    // Level 4
                    pick_class("class.wizard"),
                    keep_initiate_spells(),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Intelligence, 2)]),
                    pick("choice.cantrips", &["spell.ray_of_frost"]),
                    pick(
                        "choice.spellbook",
                        &["spell.hold_person", "spell.invisibility"],
                    ),
                    pick("choice.spells", &["spell.false_life"]),
                    // Level 5
                    pick_class("class.wizard"),
                    keep_initiate_spells(),
                    pick(
                        "choice.spellbook",
                        &["spell.fireball", "spell.counterspell"],
                    ),
                    pick("choice.spells", &["spell.fireball", "spell.counterspell"]),
                    // Level 6
                    pick_class("class.wizard"),
                    keep_initiate_spells(),
                    pick("choice.spellbook", &["spell.lightning_bolt", "spell.blur"]),
                    pick("choice.spells", &["spell.lightning_bolt"]),
                    // Level 7
                    pick_class("class.wizard"),
                    keep_initiate_spells(),
                    pick(
                        "choice.spellbook",
                        &["spell.mirror_image", "spell.see_invisibility"],
                    ),
                    pick("choice.spells", &["spell.thunderwave"]),
                ],
            }
        }

        /// A Cleric with Divine Order: Protector and every Cleric spell core has prepared
        /// (four at level 1, the fifth at level 2). Built for levels 1 to 3.
        pub fn cleric(levels: u8) -> CharacterTemplate {
            CharacterTemplate {
                name: Name::new("Jimmy Cleric"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    pick_species("species.dragonborn"),
                    pick_subspecies("subspecies.dragonborn.white"),
                    pick_background("background.acolyte"),
                    magic_initiate_cantrips("cleric", ["spell.thaumaturgy", "spell.mending"]),
                    magic_initiate_level_1("cleric", "spell.command"),
                    pick_class("class.cleric"),
                    default_scores("class.cleric"),
                    train([Skill::Medicine, Skill::Persuasion]),
                    LevelUpDecision::single_choice_with_id(
                        "choice.divine_order",
                        ChoiceItem::Feat(FeatId::new("nat20_core", "feat.divine_order.protector")),
                    ),
                    equipment(
                        "choice.starting_equipment.cleric",
                        &[(1, "item.shield"), (1, "item.mace"), (1, "item.lamp")],
                        "7 GP",
                    ),
                    equipment("choice.starting_equipment.acolyte", &[], "50 GP"),
                    class_spells(
                        "choice.cantrips",
                        "class.cleric",
                        &[
                            "spell.guidance",
                            "spell.sacred_flame",
                            "spell.spare_the_dying",
                        ],
                    ),
                    class_spells(
                        "choice.spells",
                        "class.cleric",
                        &[
                            "spell.bless",
                            "spell.cure_wounds",
                            "spell.guiding_bolt",
                            "spell.healing_word",
                        ],
                    ),
                    // Level 2
                    pick_class("class.cleric"),
                    keep_initiate_spells(),
                    class_spells("choice.spells", "class.cleric", &["spell.shield_of_faith"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 3
                    pick_class("class.cleric"),
                    keep_initiate_spells(),
                    pick_subclass("subclass.cleric.life_domain"),
                    class_spells("choice.spells", "class.cleric", &["spell.hold_person"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 4
                    pick_class("class.cleric"),
                    keep_initiate_spells(),
                    class_spells("choice.cantrips", "class.cleric", &["spell.mending"]),
                    class_spells("choice.spells", "class.cleric", &["spell.command"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Wisdom, 2)]),
                ],
            }
        }

        /// A Paladin with the Defense style who prepares Bless, Command and, at level 2,
        /// Cure Wounds, swears the Oath of Devotion at level 3, then prepares Heroism and Divine
        /// Favor, and raises Charisma at level 4. Built for levels 1 to 4.
        pub fn paladin(levels: u8) -> CharacterTemplate {
            CharacterTemplate {
                name: Name::new("Billy Paladin"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    pick_species("species.dragonborn"),
                    pick_subspecies("subspecies.dragonborn.white"),
                    pick_background("background.acolyte"),
                    magic_initiate_cantrips("cleric", ["spell.thaumaturgy", "spell.guidance"]),
                    magic_initiate_level_1("cleric", "spell.healing_word"),
                    pick_class("class.paladin"),
                    default_scores("class.paladin"),
                    train([Skill::Intimidation, Skill::Persuasion]),
                    equipment(
                        "choice.starting_equipment.paladin",
                        &[
                            (1, "item.chain_mail"),
                            (1, "item.shield"),
                            (1, "item.longsword"),
                            (6, "item.javelin"),
                            (1, "item.lamp"),
                        ],
                        "9 GP",
                    ),
                    equipment("choice.starting_equipment.acolyte", &[], "50 GP"),
                    class_spells(
                        "choice.spells",
                        "class.paladin",
                        &["spell.bless", "spell.command"],
                    ),
                    // Level 2
                    pick_class("class.paladin"),
                    keep_initiate_spells(),
                    LevelUpDecision::single_choice_with_id(
                        "choice.fighting_style",
                        ChoiceItem::Feat(FeatId::new("nat20_core", "feat.fighting_style.defense")),
                    ),
                    class_spells("choice.spells", "class.paladin", &["spell.cure_wounds"]),
                    // Level 3
                    pick_class("class.paladin"),
                    keep_initiate_spells(),
                    pick_subclass("subclass.paladin.oath_of_devotion"),
                    class_spells("choice.spells", "class.paladin", &["spell.heroism"]),
                    // Level 4
                    pick_class("class.paladin"),
                    keep_initiate_spells(),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Charisma, 2)]),
                    class_spells("choice.spells", "class.paladin", &["spell.divine_favor"]),
                ],
            }
        }

        /// A Hunter Ranger with the Archery style and Colossus Slayer, who prepares
        /// Cure Wounds and Longstrider, then Detect Magic, Alarm and Speak with
        /// Animals, and raises Dexterity at level 4. Built for levels 1 to 4.
        pub fn ranger(levels: u8) -> CharacterTemplate {
            let spells = |ids: &[&str]| class_spells("choice.spells", "class.ranger", ids);
            CharacterTemplate {
                name: Name::new("Robin Ranger"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    pick_species("species.dragonborn"),
                    pick_subspecies("subspecies.dragonborn.white"),
                    pick_background("background.soldier"),
                    pick_class("class.ranger"),
                    default_scores("class.ranger"),
                    train([Skill::Perception, Skill::Stealth, Skill::Survival]),
                    equipment(
                        "choice.starting_equipment.ranger",
                        &[
                            (1, "item.studded_leather_armor"),
                            (1, "item.scimitar"),
                            (1, "item.shortsword"),
                            (1, "item.longbow"),
                            (1, "item.arrows"),
                            (1, "item.quiver"),
                            (1, "item.druidic_focus_sprig_of_mistletoe"),
                            (1, "item.explorers_pack"),
                        ],
                        "7 GP",
                    ),
                    tool("choice.tool_proficiency.soldier", "item.gaming_set_dice"),
                    equipment("choice.starting_equipment.soldier", &[], "50 GP"),
                    spells(&["spell.cure_wounds", "spell.longstrider"]),
                    // Level 2
                    pick_class("class.ranger"),
                    LevelUpDecision::single_choice_with_id(
                        "choice.fighting_style",
                        ChoiceItem::Feat(FeatId::new("nat20_core", "feat.fighting_style.archery")),
                    ),
                    // Deft Explorer's Expertise
                    train([Skill::Survival]),
                    spells(&["spell.detect_magic"]),
                    // Level 3
                    pick_class("class.ranger"),
                    pick_subclass("subclass.ranger.hunter"),
                    LevelUpDecision::single_choice_with_id(
                        "choice.hunters_prey",
                        ChoiceItem::Effect(EffectId::new(
                            "nat20_core",
                            "effect.ranger.hunter.colossus_slayer",
                        )),
                    ),
                    spells(&["spell.alarm"]),
                    // Level 4
                    pick_class("class.ranger"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Dexterity, 2)]),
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
            let pick = |id: &str, ids: &[&str]| class_spells(id, "class.bard", ids);
            CharacterTemplate {
                name: Name::new("Bella Bard"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    pick_species("species.dragonborn"),
                    pick_subspecies("subspecies.dragonborn.red"),
                    pick_background("background.soldier"),
                    pick_class("class.bard"),
                    default_scores("class.bard"),
                    train([Skill::Performance, Skill::Persuasion, Skill::Stealth]),
                    LevelUpDecision::from_choice(
                        "choice.tool_proficiency.bard",
                        ["item.lute", "item.flute", "item.drum"]
                            .map(|id| ChoiceItem::ToolProficiency(ItemId::new("nat20_core", id)))
                            .to_vec(),
                    ),
                    equipment(
                        "choice.starting_equipment.bard",
                        &[
                            (1, "item.leather_armor"),
                            (2, "item.dagger"),
                            (1, "item.lute"),
                            (1, "item.entertainers_pack"),
                        ],
                        "19 GP",
                    ),
                    tool("choice.tool_proficiency.soldier", "item.gaming_set_dice"),
                    equipment("choice.starting_equipment.soldier", &[], "50 GP"),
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
                    // Level 2
                    pick_class("class.bard"),
                    train([Skill::Performance, Skill::Persuasion]),
                    pick("choice.spells", &["spell.faerie_fire"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 3
                    pick_class("class.bard"),
                    pick_subclass("subclass.bard.college_of_lore"),
                    train([Skill::History, Skill::Insight, Skill::Perception]),
                    pick("choice.spells", &["spell.hold_person"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 4
                    pick_class("class.bard"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Charisma, 2)]),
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
            let pick = |id: &str, ids: &[&str]| class_spells(id, "class.druid", ids);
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
                    pick_species("species.dragonborn"),
                    pick_subspecies("subspecies.dragonborn.red"),
                    pick_background("background.soldier"),
                    pick_class("class.druid"),
                    default_scores("class.druid"),
                    train([Skill::Nature, Skill::Perception]),
                    LevelUpDecision::single_choice_with_id(
                        "choice.primal_order",
                        ChoiceItem::Feat(FeatId::new("nat20_core", "feat.primal_order.warden")),
                    ),
                    equipment(
                        "choice.starting_equipment.druid",
                        &[
                            (1, "item.leather_armor"),
                            (1, "item.shield"),
                            (1, "item.sickle"),
                            (1, "item.druidic_focus_wooden_staff"),
                            (1, "item.explorers_pack"),
                            (1, "item.herbalism_kit"),
                        ],
                        "9 GP",
                    ),
                    tool("choice.tool_proficiency.soldier", "item.gaming_set_dice"),
                    equipment("choice.starting_equipment.soldier", &[], "50 GP"),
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
                    pick_class("class.druid"),
                    forms(
                        "choice.druid.known_forms",
                        &["rat", "riding_horse", "spider", "wolf"],
                    ),
                    pick("choice.spells", &["spell.ice_knife"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 3
                    pick_class("class.druid"),
                    pick_subclass("subclass.druid.circle_of_the_land"),
                    LevelUpDecision::single_choice_with_id(
                        "choice.druid.land",
                        ChoiceItem::Effect(EffectId::new(
                            "nat20_core",
                            "effect.druid.circle_of_the_land.temperate",
                        )),
                    ),
                    pick("choice.spells", &["spell.hold_person"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 4
                    pick_class("class.druid"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Wisdom, 2)]),
                    forms("choice.druid.known_forms.level_4", &["ape", "black_bear"]),
                    pick("choice.spells", &["spell.pass_without_trace"]),
                    pick("choice.cantrips", &["spell.mending"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                ],
            }
        }

        /// A Monk, Warrior of the Open Hand, with a Spear, five Daggers and a Flute, who raises
        /// Wisdom at level 4. Built for levels 1 to 4.
        pub fn monk(levels: u8) -> CharacterTemplate {
            CharacterTemplate {
                name: Name::new("Mina Monk"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    pick_species("species.dragonborn"),
                    pick_subspecies("subspecies.dragonborn.red"),
                    pick_background("background.soldier"),
                    pick_class("class.monk"),
                    default_scores("class.monk"),
                    train([Skill::Acrobatics, Skill::Insight]),
                    tool("choice.tool_proficiency.monk", "item.flute"),
                    equipment(
                        "choice.starting_equipment.monk",
                        &[
                            (1, "item.spear"),
                            (5, "item.dagger"),
                            (1, "item.flute"),
                            (1, "item.explorers_pack"),
                        ],
                        "11 GP",
                    ),
                    tool("choice.tool_proficiency.soldier", "item.gaming_set_dice"),
                    equipment("choice.starting_equipment.soldier", &[], "50 GP"),
                    // Level 2
                    pick_class("class.monk"),
                    // Level 3
                    pick_class("class.monk"),
                    pick_subclass("subclass.monk.warrior_of_the_open_hand"),
                    // Level 4
                    pick_class("class.monk"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Wisdom, 2)]),
                ],
            }
        }

        /// A Rogue, a Thief, with a Shortsword, two Daggers and a Shortbow, an expert in Sleight
        /// of Hand and Perception, who raises Dexterity and Constitution at level 4. Built for
        /// levels 1 to 4.
        pub fn rogue(levels: u8) -> CharacterTemplate {
            CharacterTemplate {
                name: Name::new("Roza Rogue"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    pick_species("species.dragonborn"),
                    pick_subspecies("subspecies.dragonborn.red"),
                    pick_background("background.soldier"),
                    pick_class("class.rogue"),
                    default_scores("class.rogue"),
                    train([
                        Skill::Acrobatics,
                        Skill::Investigation,
                        Skill::Perception,
                        Skill::SleightOfHand,
                    ]),
                    equipment(
                        "choice.starting_equipment.rogue",
                        &[
                            (1, "item.leather_armor"),
                            (2, "item.dagger"),
                            (1, "item.shortsword"),
                            (1, "item.shortbow"),
                            (1, "item.arrows"),
                            (1, "item.quiver"),
                            (1, "item.thieves_tools"),
                            (1, "item.burglars_pack"),
                        ],
                        "8 GP",
                    ),
                    tool("choice.tool_proficiency.soldier", "item.gaming_set_dice"),
                    equipment("choice.starting_equipment.soldier", &[], "50 GP"),
                    // Expertise
                    train([Skill::Perception, Skill::SleightOfHand]),
                    // Level 2
                    pick_class("class.rogue"),
                    // Level 3
                    pick_class("class.rogue"),
                    pick_subclass("subclass.rogue.thief"),
                    // Level 4
                    pick_class("class.rogue"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Dexterity, 1), (Ability::Constitution, 1)]),
                ],
            }
        }

        /// A Draconic Sorcerer who knows Fire Bolt, Mending, Minor Illusion and
        /// Prestidigitation, then Ray of Frost; Magic Missile and Shield, then Sleep and
        /// Burning Hands, Misty Step and Scorching Ray, and Invisibility; and raises
        /// Charisma at level 4. Built for levels 1 to 4.
        pub fn sorcerer(levels: u8) -> CharacterTemplate {
            let pick = |id: &str, ids: &[&str]| class_spells(id, "class.sorcerer", ids);
            let template = CharacterTemplate {
                name: Name::new("Sunny Sorcerer"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    pick_species("species.dragonborn"),
                    pick_subspecies("subspecies.dragonborn.red"),
                    pick_background("background.soldier"),
                    pick_class("class.sorcerer"),
                    default_scores("class.sorcerer"),
                    train([Skill::Arcana, Skill::Persuasion]),
                    equipment(
                        "choice.starting_equipment.sorcerer",
                        &[
                            (1, "item.spear"),
                            (2, "item.dagger"),
                            (1, "item.arcane_focus_crystal"),
                            (1, "item.dungeoneers_pack"),
                        ],
                        "28 GP",
                    ),
                    tool("choice.tool_proficiency.soldier", "item.gaming_set_dice"),
                    equipment("choice.starting_equipment.soldier", &[], "50 GP"),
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
                    // Level 2
                    pick_class("class.sorcerer"),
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
                    pick_class("class.sorcerer"),
                    pick_subclass("subclass.sorcerer.draconic_sorcery"),
                    pick(
                        "choice.spells",
                        &["spell.misty_step", "spell.scorching_ray"],
                    ),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 4
                    pick_class("class.sorcerer"),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Charisma, 2)]),
                    pick("choice.spells", &["spell.invisibility"]),
                    pick("choice.cantrips", &["spell.ray_of_frost"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                ],
            };
            keeping("choice.sorcerer.metamagic", 2, template)
        }

        pub fn warlock(levels: u8) -> CharacterTemplate {
            let template = CharacterTemplate {
                name: Name::new("Bobby Warlock"),
                levels,
                level_up_decisions: vec![
                    // Level 1
                    // TODO: Everyone is dragonborn for now
                    pick_species("species.dragonborn"),
                    pick_subspecies("subspecies.dragonborn.black"),
                    pick_background("background.acolyte"),
                    magic_initiate_cantrips("cleric", ["spell.thaumaturgy", "spell.mending"]),
                    magic_initiate_level_1("cleric", "spell.command"),
                    pick_class("class.warlock"),
                    default_scores("class.warlock"),
                    train([Skill::Arcana, Skill::Deception]),
                    equipment(
                        "choice.starting_equipment.acolyte",
                        &[
                            (1, "item.calligraphers_supplies"),
                            (1, "item.book"),
                            (1, "item.holy_symbol_amulet"),
                            (10, "item.parchment"),
                            (1, "item.robe"),
                        ],
                        "8 GP",
                    ),
                    class_spells(
                        "choice.cantrips",
                        "class.warlock",
                        &["spell.eldritch_blast", "spell.poison_spray"],
                    ),
                    class_spells(
                        "choice.spells",
                        "class.warlock",
                        &["spell.expeditious_retreat", "spell.hellish_rebuke"],
                    ),
                    invocations(["eldritch_mind"]),
                    // Level 2
                    pick_class("class.warlock"),
                    keep_initiate_spells(),
                    class_spells("choice.spells", "class.warlock", &["spell.hex"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    invocations(["devils_sight", "fiendish_vigor"]),
                    // Level 3
                    pick_class("class.warlock"),
                    keep_initiate_spells(),
                    pick_subclass("subclass.warlock.fiend_patron"),
                    class_spells("choice.spells", "class.warlock", &["spell.hold_person"]),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 4
                    pick_class("class.warlock"),
                    keep_initiate_spells(),
                    pick_feat("feat.ability_score_improvement"),
                    raise([(Ability::Charisma, 2)]),
                    class_spells("choice.spells", "class.warlock", &["spell.misty_step"]),
                    class_spells(
                        "choice.cantrips",
                        "class.warlock",
                        &["spell.prestidigitation"],
                    ),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                    // Level 5
                    pick_class("class.warlock"),
                    keep_initiate_spells(),
                    LevelUpDecision::ReplaceSpells { spells: Vec::new() },
                ],
            };
            keeping("choice.warlock.eldritch_invocations", 1, template)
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
