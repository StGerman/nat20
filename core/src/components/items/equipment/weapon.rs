use std::{collections::HashSet, fmt::Display, str::FromStr, sync::LazyLock};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::{Display, EnumIter};
use uom::si::length::foot;

use crate::{
    components::{
        ability::{Ability, AbilityScoreMap},
        actions::targeting::{EntityFilter, TargetingRange},
        d20::{D20Check, D20CheckKind},
        damage::{AttackSource, DamageComponent, DamageRoll, DamageType},
        dice::{DamageAmount, DiceSet},
        id::{ActionId, EffectId, ItemId},
        items::{
            equipment::slots::{EquipmentSlot, SlotProvider},
            item::Item,
        },
        modifier::{KeyedFlatModifiable, Modifiable, ModifierKind, ModifierMap, ModifierSource},
        proficiency::{BinaryProficiencyMap, Proficiency},
    },
    registry::serialize::{
        item::WeaponDefinition,
        schema::{impl_schema_via, impl_string_schema},
    },
};

#[derive(
    Debug, Clone, Hash, PartialEq, Eq, Display, EnumIter, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WeaponCategory {
    Simple,
    Martial,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Display, EnumIter, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WeaponKind {
    Melee,
    Ranged,
    Unarmed,
}

/// A weapon's mastery property (SRD 5.2.1, Weapons, Mastery Properties): what a hero whose
/// Weapon Mastery covers the weapon's kind can do with it
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WeaponMastery {
    /// A melee hit allows one more attack against a creature within 5 feet of the first target
    Cleave,
    /// A miss deals the ability modifier's damage
    Graze,
    /// The Light extra attack is part of the Attack action
    Nick,
    /// A hit pushes a Large or smaller creature up to 10 feet away
    Push,
    /// A hit gives the target Disadvantage on its next attack roll
    Sap,
    /// A hit that deals damage lowers the target's Speed by 10 feet
    Slow,
    /// A hit forces a Constitution save or the target falls Prone
    Topple,
    /// A hit that deals damage gives Advantage on the next attack roll against the target
    Vex,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum WeaponProperties {
    /// Fires ammunition of the kind its description names. Read, not counted:
    /// no attack spends a piece of ammunition or needs one carried
    Ammunition,
    Finesse,
    /// Disadvantage on attack rolls with it for a creature whose Strength (a Melee
    /// weapon) or Dexterity (a Ranged weapon) score is under 13
    Heavy,
    /// The extra attack after the Attack action (`systems::light`)
    Light,
    /// One piece of ammunition per action, Bonus Action or Reaction. Read, no
    /// rule yet: no feature at levels 1 to 4 gives more than one attack with it
    Loading,
    Range(TargetingRange),
    Reach,
    Thrown(TargetingRange),
    TwoHanded,
    /// Damage if wielded with two hands
    Versatile(DiceSet),
    Enchantment(u32),
}

impl Display for WeaponProperties {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WeaponProperties::Enchantment(level) => write!(f, "Enchantment +{}", level),
            WeaponProperties::Versatile(dice) => write!(f, "Versatile ({})", dice),
            WeaponProperties::Range(range) => write!(f, "Range ({})", range),
            WeaponProperties::TwoHanded => write!(f, "Two-Handed"),
            WeaponProperties::Thrown(range) => write!(f, "Thrown ({})", range),
            _ => write!(f, "{:?}", self),
        }
    }
}

impl FromStr for WeaponProperties {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        let parts = s.split_whitespace().collect::<Vec<&str>>();
        if parts.len() == 1 {
            match s.to_lowercase().as_str() {
                "ammunition" => Ok(WeaponProperties::Ammunition),
                "finesse" => Ok(WeaponProperties::Finesse),
                "heavy" => Ok(WeaponProperties::Heavy),
                "light" => Ok(WeaponProperties::Light),
                "loading" => Ok(WeaponProperties::Loading),
                "reach" => Ok(WeaponProperties::Reach),
                "twohanded" | "two-handed" => Ok(WeaponProperties::TwoHanded),
                _ => Err(format!("Invalid weapon property: {}", s)),
            }
        } else if parts.len() > 1 {
            match parts[0].to_lowercase().as_str() {
                "enchantment" => {
                    let level = parts[1]
                        .trim()
                        .trim_start_matches('+')
                        .parse::<u32>()
                        .map_err(|_| format!("Invalid enchantment level: {}", parts[1]))?;
                    Ok(WeaponProperties::Enchantment(level))
                }
                "versatile" => {
                    let dice = DiceSet::from_str(
                        parts[1]
                            .trim()
                            .trim_start_matches('(')
                            .trim_end_matches(')'),
                    )?;
                    Ok(WeaponProperties::Versatile(dice))
                }
                "range" => {
                    let rest = parts[1..].join(" ");
                    let range = TargetingRange::from_str(
                        rest.trim()
                            .trim_start_matches('(')
                            .trim_end_matches(')')
                            // TODO: Support other units
                            .trim_end_matches("m"),
                    )?;
                    Ok(WeaponProperties::Range(range))
                }
                "thrown" => {
                    let rest = parts[1..].join(" ");
                    let range = TargetingRange::from_str(
                        rest.trim()
                            .trim_start_matches('(')
                            .trim_end_matches(')')
                            .trim_end_matches("m"),
                    )?;
                    Ok(WeaponProperties::Thrown(range))
                }
                _ => Err(format!("Invalid weapon property: {}", s)),
            }
        } else {
            Err(format!("Invalid weapon property: {}", s))
        }
    }
}

impl TryFrom<String> for WeaponProperties {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        WeaponProperties::from_str(&value)
    }
}

impl From<WeaponProperties> for String {
    fn from(val: WeaponProperties) -> Self {
        val.to_string()
    }
}

impl_string_schema!(
    WeaponProperties,
    "WeaponProperties",
    "description": "A weapon property: `ammunition`, `finesse`, `heavy`, `light`, `loading`, \
         `reach`, `two-handed`, \
         `enchantment +<N>`, `versatile (<dice>)`, `range (<normal>/<max> m)` or \
         `thrown (<normal>/<max> m)`.",
    "examples": ["finesse", "versatile (1d10)", "range (10/40 m)", "enchantment +1"]
);

// These are really extra abilities, so might have to handle them differently
// TODO: Handle these as weapon_actions
// pub enum MasteryProperty {
//     Cleave,
//     Graze,
//     Nick,
//     Push,
//     Sap,
//     Slow,
//     Topple,
//     Vex,
// }

pub type WeaponProficiencyMap = BinaryProficiencyMap<WeaponCategory>;

/// Proficiency with named weapons rather than a whole category (Bracers of
/// Archery: "proficiency with the Longbow and Shortbow"). A magic weapon counts
/// as its base (`Weapon::is_a`). Inserted on a creature the first time
/// something grants one
pub type WeaponItemProficiencyMap = BinaryProficiencyMap<ItemId>;

pub static MELEE_RANGE_DEFAULT: LazyLock<TargetingRange> =
    LazyLock::new(|| TargetingRange::new::<foot>(5.0));
pub static MELEE_RANGE_REACH: LazyLock<TargetingRange> =
    LazyLock::new(|| TargetingRange::new::<foot>(10.0));

impl_schema_via!(Weapon, WeaponDefinition);

/// A part of a stat block's attack that holds only against some targets, e.g.
/// the Bugbear Warrior's Light Hammer: "+4 (with Advantage if the target is
/// Grappled by the bugbear)". The filter is checked with the attacker as its
/// actor, so `EntityFilter::Condition { by_actor: true }` takes only a
/// condition the attacker applied (a grapple's applier is its grappler).
#[derive(Debug, Clone, PartialEq)]
pub struct WeaponTargetClause {
    /// The targets the clause holds against
    pub target: EntityFilter,
    /// The attack roll has Advantage against such a target
    pub advantage: bool,
    /// Damage the hit deals such a target, in place of the weapon's first dice
    /// or as extra dice (the Mimic's Bite: "7 (1d8 + 3) Piercing damage—or 12
    /// (2d8 + 3) Piercing damage if the target is Grappled by the mimic")
    pub damage: Option<crate::components::effects::attack_rider::RiderDamage>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(from = "WeaponDefinition")]
pub struct Weapon {
    item: Item,
    category: WeaponCategory,
    kind: WeaponKind,
    properties: HashSet<WeaponProperties>,
    damage_roll: DamageRoll,
    ability: Ability,
    extra_actions: Vec<ActionId>,
    effects: Vec<EffectId>,
    /// A stat block's fixed bonus to hit, replacing the computed one.
    attack_bonus: Option<i32>,
    /// A stat block's flat damage on the first dice, replacing the ability
    /// modifier there.
    damage_bonus: Option<i32>,
    /// Parts of the attack that hold only against some targets.
    against: Vec<WeaponTargetClause>,
    /// The weapon's own attack action, in place of the loadout's, e.g. a
    /// Recharge attack.
    attack_action: Option<ActionId>,
    /// The base weapon's mastery property
    mastery: Option<WeaponMastery>,
    /// See [`Self::is_held`]
    not_held: bool,
}

impl Weapon {
    pub fn new(
        item: Item,
        kind: WeaponKind,
        category: WeaponCategory,
        properties: HashSet<WeaponProperties>,
        damage: Vec<(DamageAmount, DamageType)>,
        extra_actions: Vec<ActionId>,
        effects: Vec<EffectId>,
    ) -> Self {
        if matches!(kind, WeaponKind::Unarmed) {
            panic!("Unarmed is not an equippable weapon kind");
        }

        if matches!(kind, WeaponKind::Ranged)
            && !properties
                .iter()
                .any(|p| matches!(p, WeaponProperties::Range(_)))
        {
            panic!("Ranged weapons must have a range property");
        }

        let ability = match kind {
            WeaponKind::Melee => Ability::Strength,
            WeaponKind::Ranged => Ability::Dexterity,
            WeaponKind::Unarmed => Ability::Strength,
        };

        if damage.is_empty() {
            panic!("Weapon must have at least one damage type");
        }

        let damage_roll = DamageRoll {
            components: damage
                .iter()
                .map(|(amount, damage_type)| {
                    let base = match amount {
                        DamageAmount::Dice(dice) => ModifierKind::Dice(*dice),
                        DamageAmount::Flat(value) => ModifierKind::Flat(*value as i32),
                    };
                    DamageComponent::new(
                        ModifierMap::from(ModifierSource::Base, base),
                        *damage_type,
                    )
                })
                .collect(),
        };

        Self {
            item,
            category,
            kind,
            properties,
            damage_roll,
            ability,
            extra_actions,
            effects,
            attack_bonus: None,
            damage_bonus: None,
            against: Vec::new(),
            attack_action: None,
            mastery: None,
            not_held: false,
        }
    }

    pub fn with_not_held(mut self, not_held: bool) -> Self {
        self.not_held = not_held;
        self
    }

    /// Whether it is a thing in a hand, which can be let go. A monster's bite, claw or slam, or
    /// the rock it picks up as it throws it, is not
    pub fn is_held(&self) -> bool {
        !self.not_held
    }

    pub fn with_mastery(mut self, mastery: Option<WeaponMastery>) -> Self {
        self.mastery = mastery;
        self
    }

    /// The base weapon's mastery property, used only by a hero whose Weapon Mastery covers it
    pub fn mastery(&self) -> Option<WeaponMastery> {
        self.mastery
    }

    /// A monster attack whose stat block states its bonus to hit outright
    /// ("Melee Attack Roll: +2") rather than as its ability modifier plus its
    /// Proficiency Bonus. The attack roll then takes that bonus and nothing
    /// else of the weapon's, and the damage dice take no ability modifier or
    /// enchantment.
    pub fn with_attack_bonus(mut self, attack_bonus: Option<i32>) -> Self {
        self.attack_bonus = attack_bonus;
        self
    }

    /// A monster attack whose stat block states the flat part of its damage
    /// outright ("Hit: 5 (1d6 + 2)" on a creature whose ability modifier is
    /// +1). The first damage dice then take that number in place of the
    /// ability modifier and enchantment; the bonus to hit is untouched.
    pub fn with_damage_bonus(mut self, damage_bonus: Option<i32>) -> Self {
        self.damage_bonus = damage_bonus;
        self
    }

    /// The parts of the attack that hold only against some targets, e.g.
    /// Advantage against a creature the attacker grapples.
    pub fn with_against(mut self, against: Vec<WeaponTargetClause>) -> Self {
        self.against = against;
        self
    }

    /// The weapon's own attack action, for a monster attack with a Recharge
    /// (the Ape's "Rock (Recharge 6)"): an action like the loadout's attack
    /// action for the weapon's slot, with its own id and cooldown. The weapon
    /// is attacked with only through it.
    pub fn with_attack_action(mut self, attack_action: Option<ActionId>) -> Self {
        self.attack_action = attack_action;
        self
    }

    pub fn attack_action(&self) -> Option<&ActionId> {
        self.attack_action.as_ref()
    }

    pub fn against(&self) -> &[WeaponTargetClause] {
        &self.against
    }

    pub fn attack_bonus(&self) -> Option<i32> {
        self.attack_bonus
    }

    /// Whether this weapon is the named one, or a magic or worn weapon made from it
    pub fn is_a(&self, weapon: &ItemId) -> bool {
        self.item.id == *weapon || self.item.base.as_ref() == Some(weapon)
    }

    pub fn item(&self) -> &Item {
        &self.item
    }

    pub fn category(&self) -> &WeaponCategory {
        &self.category
    }

    pub fn kind(&self) -> &WeaponKind {
        &self.kind
    }

    pub fn properties(&self) -> &HashSet<WeaponProperties> {
        &self.properties
    }

    pub fn has_property(&self, property: &WeaponProperties) -> bool {
        self.properties.contains(property)
    }

    pub fn attack_roll(
        &self,
        ability_scores: &AbilityScoreMap,
        weapon_proficiency: Option<&Proficiency>,
    ) -> D20Check {
        // A stated bonus is the stat block's whole number: no ability
        // modifier, proficiency or enchantment on top of it.
        if let Some(bonus) = self.attack_bonus {
            let mut attack_roll = D20Check::new(
                D20CheckKind::AttackRoll(AttackSource::Weapon(*self.kind())),
                None,
            );
            attack_roll.add_modifier(ModifierSource::Base, bonus);
            return attack_roll;
        }

        let mut attack_roll = D20Check::new(
            D20CheckKind::AttackRoll(AttackSource::Weapon(*self.kind())),
            weapon_proficiency.cloned(),
        );

        self.add_ability_modifier(ability_scores, attack_roll.modifiers_mut());

        let enchantment = self.enchantment();
        attack_roll.add_modifier(
            ModifierSource::Custom("Enchantment".to_string()),
            enchantment as i32,
        );

        // "A cumulative −1 penalty to attack rolls"
        if self.item.worn > 0 {
            attack_roll.add_modifier(
                ModifierSource::Custom("Worn".to_string()),
                -(self.item.worn as i32),
            );
        }

        attack_roll
    }

    pub fn damage_roll(
        &self,
        ability_scores: &AbilityScoreMap,
        wielding_both_hands: bool,
    ) -> DamageRoll {
        let mut damage_roll = self.damage_roll.clone();

        // Check if the weapon is versatile and the character is wielding it in two hands
        let versatile_dice = self.properties.iter().find_map(|prop| {
            if let WeaponProperties::Versatile(dice) = prop {
                Some(dice)
            } else {
                None
            }
        });

        if let Some(versatile_dice) = versatile_dice
            && wielding_both_hands
        {
            // Override the base damage dice with the versatile damage dice
            damage_roll.components[0]
                .replace_modifier(ModifierSource::Base, ModifierKind::Dice(*versatile_dice));
        }

        // A flat amount ("Hit: 1 Piercing damage") is the stat block's whole
        // number: it takes no ability modifier. So do the dice of an attack
        // with a stated bonus ("+2 ... Hit: 4 (1d8)"), which take no
        // enchantment either. Other dice take both as usual.
        let flat_damage = matches!(
            damage_roll.components[0]
                .modifiers()
                .get(&ModifierSource::Base),
            Some(ModifierKind::Flat(_))
        );
        if let Some(bonus) = self.damage_bonus {
            // A stated flat part stands in for the ability modifier and
            // enchantment ("Hit: 5 (1d6 + 2)")
            damage_roll.components[0]
                .add_modifier(ModifierSource::Custom("Stated damage".to_string()), bonus);
            return damage_roll;
        }
        if !flat_damage && self.attack_bonus.is_none() {
            self.add_ability_modifier(ability_scores, damage_roll.components[0].modifiers_mut());
        }

        let enchantment = self.enchantment();
        if enchantment > 0 && self.attack_bonus.is_none() {
            damage_roll.components[0].add_modifier(
                ModifierSource::Custom("Enchantment".to_string()),
                enchantment as i32,
            );
        }

        damage_roll
    }

    fn add_ability_modifier(&self, ability_scores: &AbilityScoreMap, modifiers: &mut ModifierMap) {
        let ability = self.determine_ability(ability_scores);
        modifiers.add_modifier(
            ModifierSource::Ability(ability),
            ability_scores.ability_modifier(&ability).total(),
        );
    }

    fn enchantment(&self) -> u32 {
        self.properties
            .iter()
            .find_map(|prop| {
                if let WeaponProperties::Enchantment(enchantment) = prop {
                    Some(*enchantment)
                } else {
                    None
                }
            })
            .unwrap_or(0)
    }

    pub fn determine_ability(&self, ability_scores: &AbilityScoreMap) -> Ability {
        if self.has_property(&WeaponProperties::Finesse) {
            // Return the higher of the two abilities
            let str = ability_scores.total(&Ability::Strength);
            let dex = ability_scores.total(&Ability::Dexterity);
            if str > dex {
                Ability::Strength
            } else {
                Ability::Dexterity
            }
        } else {
            self.ability
        }
    }

    // TODO: Can this be done in a nicer way?
    /// Returns the normal range and the long range of the weapon.
    /// When attacking a target beyond normal range, you have Disadvantage on the
    /// attack roll. You can’t attack a target beyond the long range.
    /// Note that for melee weapons the normal and long range is the same.
    pub fn range(&self) -> &TargetingRange {
        for property in &self.properties {
            match property {
                WeaponProperties::Range(range) => {
                    return range;
                }
                WeaponProperties::Reach => {
                    return &MELEE_RANGE_REACH;
                }
                _ => {}
            }
        }
        &MELEE_RANGE_DEFAULT
    }

    /// The normal and the long range of a melee weapon with the Thrown
    /// property, when it is thrown. Beyond the normal range the attack roll has
    /// Disadvantage; beyond the long range it can't be made.
    pub fn thrown_range(&self) -> Option<&TargetingRange> {
        self.properties.iter().find_map(|property| match property {
            WeaponProperties::Thrown(range) => Some(range),
            _ => None,
        })
    }

    pub fn effects(&self) -> &Vec<EffectId> {
        &self.effects
    }

    pub fn extra_actions(&self) -> &Vec<ActionId> {
        &self.extra_actions
    }
}

impl SlotProvider for Weapon {
    fn valid_slots(&self) -> &'static [EquipmentSlot] {
        match self.kind {
            WeaponKind::Melee => &[EquipmentSlot::MeleeMainHand, EquipmentSlot::MeleeOffHand],
            WeaponKind::Ranged => &[EquipmentSlot::RangedMainHand, EquipmentSlot::RangedOffHand],
            WeaponKind::Unarmed => &[],
        }
    }

    fn required_slots(&self) -> &'static [EquipmentSlot] {
        if self.has_property(&WeaponProperties::TwoHanded) {
            match self.kind {
                WeaponKind::Melee => &[EquipmentSlot::MeleeMainHand, EquipmentSlot::MeleeOffHand],
                WeaponKind::Ranged => {
                    &[EquipmentSlot::RangedMainHand, EquipmentSlot::RangedOffHand]
                }
                WeaponKind::Unarmed => &[],
            }
        } else {
            &[]
        }
    }
}

#[cfg(test)]
mod tests {

    use std::str::FromStr;

    use uom::si::{f32::Mass, mass::pound};

    use crate::components::{
        ability::AbilityScore,
        dice::DieSize,
        id::ItemId,
        items::{item::ItemRarity, money::MonetaryValue},
    };

    use super::*;

    #[test]
    fn create_weapon() {
        let item = Item {
            id: ItemId::new("nat20_core", "item.longsword"),
            name: "Longsword".to_string(),
            description: "A longsword".to_string(),
            weight: Mass::new::<pound>(5.0),
            value: MonetaryValue::from_str("1 GP").unwrap(),
            rarity: ItemRarity::Common,
            attunement: None,
            charges: None,
            spells: Vec::new(),
            base: None,
            worn: 0,
            spent_becomes: None,
        };
        let weapon = Weapon::new(
            item.clone(),
            WeaponKind::Melee,
            WeaponCategory::Martial,
            HashSet::from([WeaponProperties::Finesse, WeaponProperties::Enchantment(1)]),
            vec![("1d8".parse().unwrap(), DamageType::Slashing)],
            vec![],
            vec![],
        );

        assert_eq!(weapon.category(), &WeaponCategory::Martial);
        assert_eq!(weapon.kind(), &WeaponKind::Melee);
        assert_eq!(weapon.properties().len(), 2);
        assert_eq!(
            weapon.damage_roll.components[0]
                .modifiers()
                .get(&ModifierSource::Base),
            Some(&ModifierKind::Dice(DiceSet {
                die_size: DieSize::D8,
                num_dice: 1,
            }))
        );
        assert_eq!(weapon.item.name, "Longsword");
        println!("{:?}", weapon);
    }

    fn natural_weapon(damage: Vec<(DamageAmount, DamageType)>) -> Weapon {
        let item = Item {
            id: ItemId::new("nat20_core", "item.test_bite"),
            name: "Bite".to_string(),
            description: "A natural weapon".to_string(),
            weight: Mass::new::<pound>(0.0),
            value: MonetaryValue::from_str("0 GP").unwrap(),
            rarity: ItemRarity::Common,
            attunement: None,
            charges: None,
            spells: Vec::new(),
            base: None,
            worn: 0,
            spent_becomes: None,
        };
        Weapon::new(
            item,
            WeaponKind::Melee,
            WeaponCategory::Simple,
            HashSet::new(),
            damage,
            vec![],
            vec![],
        )
    }

    fn strength_16() -> AbilityScoreMap {
        let mut ability_scores = AbilityScoreMap::new();
        ability_scores.set(Ability::Strength, AbilityScore::new(Ability::Strength, 16));
        ability_scores
    }

    #[test]
    fn flat_weapon_damage_takes_no_ability_modifier() {
        // SRD 5.2.1 stat blocks: "Hit: 1 Piercing damage" is the whole number.
        let weapon = natural_weapon(vec![(DamageAmount::Flat(1), DamageType::Piercing)]);
        let roll = weapon.damage_roll(&strength_16(), false);
        assert_eq!(roll.min_max_rolls(), [(1, 1, DamageType::Piercing)]);
        for crit in [false, true] {
            let result = roll.roll(crit);
            assert_eq!(result.components[0].result.total(), 1, "crit {crit}");
        }
    }

    #[test]
    fn a_stated_attack_bonus_replaces_the_computed_one() {
        // SRD 5.2.1, Violet Fungus, Rotting Touch: "Melee Attack Roll: +2 ...
        // Hit: 4 (1d8) Necrotic damage." No ability modifier, proficiency or
        // enchantment is added to the stated bonus or the stated dice.
        let mut weapon = natural_weapon(vec![(
            DamageAmount::Dice(DiceSet::new(1, DieSize::D8)),
            DamageType::Necrotic,
        )])
        .with_attack_bonus(Some(2));
        weapon.properties.insert(WeaponProperties::Enchantment(1));
        let proficient = Proficiency::new(
            crate::components::proficiency::ProficiencyLevel::Proficient,
            ModifierSource::Base,
        );
        let check = weapon.attack_roll(&strength_16(), Some(&proficient));
        assert_eq!(check.roll().total_modifier(), 2);
        assert!(check.proficiency().is_none());
        assert_eq!(
            weapon.damage_roll(&strength_16(), false).min_max_rolls(),
            [(1, 8, DamageType::Necrotic)]
        );
    }

    #[test]
    fn without_a_stated_bonus_the_attack_adds_the_ability_modifier() {
        let weapon = natural_weapon(vec![(
            DamageAmount::Dice(DiceSet::new(1, DieSize::D8)),
            DamageType::Necrotic,
        )]);
        assert_eq!(weapon.attack_bonus(), None);
        let check = weapon.attack_roll(&strength_16(), None);
        assert_eq!(check.roll().total_modifier(), 3);
    }

    #[test]
    fn dice_weapon_damage_adds_the_ability_modifier() {
        let weapon = natural_weapon(vec![(
            DamageAmount::Dice(DiceSet::new(1, DieSize::D4)),
            DamageType::Piercing,
        )]);
        let roll = weapon.damage_roll(&strength_16(), false);
        assert_eq!(roll.min_max_rolls(), [(4, 7, DamageType::Piercing)]);
    }

    #[test]
    fn a_critical_hit_keeps_the_flat_part_and_doubles_the_dice() {
        // Spider: "Hit: 1 Piercing damage plus 2 (1d4) Poison damage."
        let weapon = natural_weapon(vec![
            (DamageAmount::Flat(1), DamageType::Piercing),
            (
                DamageAmount::Dice(DiceSet::new(1, DieSize::D4)),
                DamageType::Poison,
            ),
        ]);
        let roll = weapon.damage_roll(&strength_16(), false);
        for _ in 0..20 {
            let result = roll.roll(true);
            assert_eq!(result.components[0].result.total(), 1);
            assert!((2..=8).contains(&result.components[1].result.total()));
        }
    }

    #[test]
    #[should_panic(expected = "Ranged weapons must have a range property")]
    fn ranged_weapon_without_range_panics() {
        let item = Item {
            id: ItemId::new("nat20_core", "Shortbow"),
            name: "Shortbow".to_string(),
            description: "A ranged weapon".to_string(),
            weight: Mass::new::<pound>(2.0),
            value: MonetaryValue::from_str("1 GP").unwrap(),
            rarity: ItemRarity::Common,
            attunement: None,
            charges: None,
            spells: Vec::new(),
            base: None,
            worn: 0,
            spent_becomes: None,
        };
        Weapon::new(
            item,
            WeaponKind::Ranged,
            WeaponCategory::Simple,
            HashSet::new(),
            vec![("1d6".parse().unwrap(), DamageType::Piercing)],
            vec![],
            vec![],
        );
    }

    #[test]
    fn weapon_has_property() {
        let item = Item {
            id: ItemId::new("nat20_core", "Dagger"),
            name: "Dagger".to_string(),
            description: "A small dagger".to_string(),
            weight: Mass::new::<pound>(1.0),
            value: MonetaryValue::from_str("1 GP").unwrap(),
            rarity: ItemRarity::Common,
            attunement: None,
            charges: None,
            spells: Vec::new(),
            base: None,
            worn: 0,
            spent_becomes: None,
        };
        let weapon = Weapon::new(
            item,
            WeaponKind::Melee,
            WeaponCategory::Simple,
            HashSet::from([WeaponProperties::Finesse, WeaponProperties::Light]),
            vec![("1d4".parse().unwrap(), DamageType::Piercing)],
            vec![],
            vec![],
        );
        assert!(weapon.has_property(&WeaponProperties::Finesse));
        assert!(weapon.has_property(&WeaponProperties::Light));
        assert!(!weapon.has_property(&WeaponProperties::Heavy));
    }

    #[test]
    fn weapon_enchantment_property() {
        let item = Item {
            id: ItemId::new("nat20_core", "item.magic_sword"),
            name: "Magic Sword".to_string(),
            description: "A sword with enchantment".to_string(),
            weight: Mass::new::<pound>(3.0),
            value: MonetaryValue::from_str("1 GP").unwrap(),
            rarity: ItemRarity::Uncommon,
            attunement: None,
            charges: None,
            spells: Vec::new(),
            base: None,
            worn: 0,
            spent_becomes: None,
        };
        let weapon = Weapon::new(
            item,
            WeaponKind::Melee,
            WeaponCategory::Martial,
            HashSet::from([WeaponProperties::Enchantment(2)]),
            vec![("1d6".parse().unwrap(), DamageType::Slashing)],
            vec![],
            vec![],
        );
        assert_eq!(weapon.enchantment(), 2);
    }

    #[test]
    fn weapon_determine_ability_finesse() {
        let item = Item {
            id: ItemId::new("nat20_core", "item.rapier"),
            name: "Rapier".to_string(),
            description: "A finesse weapon".to_string(),
            weight: Mass::new::<pound>(2.5),
            value: MonetaryValue::from_str("1 GP").unwrap(),
            rarity: ItemRarity::Common,
            attunement: None,
            charges: None,
            spells: Vec::new(),
            base: None,
            worn: 0,
            spent_becomes: None,
        };
        let weapon = Weapon::new(
            item,
            WeaponKind::Melee,
            WeaponCategory::Martial,
            HashSet::from([WeaponProperties::Finesse]),
            vec![("1d8".parse().unwrap(), DamageType::Piercing)],
            vec![],
            vec![],
        );
        let mut ability_scores = AbilityScoreMap::new();
        ability_scores.set(Ability::Strength, AbilityScore::new(Ability::Strength, 10));
        ability_scores.set(
            Ability::Dexterity,
            AbilityScore::new(Ability::Dexterity, 18),
        );
        assert_eq!(
            weapon.determine_ability(&ability_scores),
            Ability::Dexterity
        );
    }

    #[test]
    fn weapon_name_and_effects() {
        let item = Item {
            id: ItemId::new("nat20_core", "item.warhammer"),
            name: "Warhammer".to_string(),
            description: "A heavy warhammer".to_string(),
            weight: Mass::new::<pound>(8.0),
            value: MonetaryValue::from_str("1 GP").unwrap(),
            rarity: ItemRarity::Rare,
            attunement: None,
            charges: None,
            spells: Vec::new(),
            base: None,
            worn: 0,
            spent_becomes: None,
        };
        let weapon = Weapon::new(
            item,
            WeaponKind::Melee,
            WeaponCategory::Martial,
            HashSet::new(),
            vec![("1d10".parse().unwrap(), DamageType::Bludgeoning)],
            vec![],
            vec![],
        );
        assert_eq!(weapon.item.name, "Warhammer");
        assert!(weapon.effects().is_empty());
    }

    #[test]
    fn no_extra_weapon_actions() {
        let item = Item {
            id: ItemId::new("nat20_core", "item.shortbow"),
            name: "Shortbow".to_string(),
            description: "A ranged weapon".to_string(),
            weight: Mass::new::<pound>(2.0),
            value: MonetaryValue::from_str("1 GP").unwrap(),
            rarity: ItemRarity::Common,
            attunement: None,
            charges: None,
            spells: Vec::new(),
            base: None,
            worn: 0,
            spent_becomes: None,
        };
        let weapon = Weapon::new(
            item,
            WeaponKind::Ranged,
            WeaponCategory::Simple,
            HashSet::from([WeaponProperties::Range(TargetingRange::with_max::<foot>(
                80.0, 320.0,
            ))]),
            vec![("1d6".parse().unwrap(), DamageType::Piercing)],
            vec![],
            vec![],
        );
        assert!(weapon.extra_actions().is_empty());
    }

    #[test]
    fn weapon_range_melee_default() {
        let item = Item {
            id: ItemId::new("nat20_core", "item.club"),
            name: "Club".to_string(),
            description: "A simple club".to_string(),
            weight: Mass::new::<pound>(2.0),
            value: MonetaryValue::from_str("1 GP").unwrap(),
            rarity: ItemRarity::Common,
            attunement: None,
            charges: None,
            spells: Vec::new(),
            base: None,
            worn: 0,
            spent_becomes: None,
        };
        let weapon = Weapon::new(
            item,
            WeaponKind::Melee,
            WeaponCategory::Simple,
            HashSet::new(),
            vec![("1d4".parse().unwrap(), DamageType::Bludgeoning)],
            vec![],
            vec![],
        );
        assert_eq!(weapon.range(), &TargetingRange::new::<foot>(5.0));
    }

    #[test]
    fn weapon_range_melee_reach() {
        let item = Item {
            id: ItemId::new("nat20_core", "item.whip"),
            name: "Whip".to_string(),
            description: "A whip with reach".to_string(),
            weight: Mass::new::<pound>(3.0),
            value: MonetaryValue::from_str("1 GP").unwrap(),
            rarity: ItemRarity::Uncommon,
            attunement: None,
            charges: None,
            spells: Vec::new(),
            base: None,
            worn: 0,
            spent_becomes: None,
        };
        let weapon = Weapon::new(
            item,
            WeaponKind::Melee,
            WeaponCategory::Martial,
            HashSet::from([WeaponProperties::Reach]),
            vec![("1d4".parse().unwrap(), DamageType::Slashing)],
            vec![],
            vec![],
        );
        assert_eq!(weapon.range(), &TargetingRange::new::<foot>(10.0));
    }

    #[test]
    fn weapon_range_ranged() {
        let item = Item {
            id: ItemId::new("nat20_core", "item.longbow"),
            name: "Longbow".to_string(),
            description: "A long ranged bow".to_string(),
            weight: Mass::new::<pound>(2.0),
            value: MonetaryValue::from_str("1 GP").unwrap(),
            rarity: ItemRarity::Rare,
            attunement: None,
            charges: None,
            spells: Vec::new(),
            base: None,
            worn: 0,
            spent_becomes: None,
        };
        let weapon = Weapon::new(
            item,
            WeaponKind::Ranged,
            WeaponCategory::Martial,
            HashSet::from([WeaponProperties::Range(TargetingRange::with_max::<foot>(
                150.0, 600.0,
            ))]),
            vec![("1d8".parse().unwrap(), DamageType::Piercing)],
            vec![],
            vec![],
        );
        assert_eq!(
            weapon.range(),
            &TargetingRange::with_max::<foot>(150.0, 600.0)
        );
    }

    #[test]
    fn slot_provider_valid_slots_melee() {
        let item = Item {
            id: ItemId::new("nat20_core", "item.axe"),
            name: "Axe".to_string(),
            description: "A hand axe".to_string(),
            weight: Mass::new::<pound>(2.0),
            value: MonetaryValue::from_str("1 GP").unwrap(),
            rarity: ItemRarity::Common,
            attunement: None,
            charges: None,
            spells: Vec::new(),
            base: None,
            worn: 0,
            spent_becomes: None,
        };
        let weapon = Weapon::new(
            item,
            WeaponKind::Melee,
            WeaponCategory::Simple,
            HashSet::new(),
            vec![("1d6".parse().unwrap(), DamageType::Slashing)],
            vec![],
            vec![],
        );
        let slots = <Weapon as SlotProvider>::valid_slots(&weapon);
        assert!(slots.contains(&EquipmentSlot::MeleeMainHand));
        assert!(slots.contains(&EquipmentSlot::MeleeOffHand));
    }

    #[test]
    fn slot_provider_valid_slots_ranged() {
        let item = Item {
            id: ItemId::new("nat20_core", "item.crossbow"),
            name: "Crossbow".to_string(),
            description: "A light crossbow".to_string(),
            weight: Mass::new::<pound>(3.0),
            value: MonetaryValue::from_str("1 GP").unwrap(),
            rarity: ItemRarity::Uncommon,
            attunement: None,
            charges: None,
            spells: Vec::new(),
            base: None,
            worn: 0,
            spent_becomes: None,
        };
        let weapon = Weapon::new(
            item,
            WeaponKind::Ranged,
            WeaponCategory::Simple,
            HashSet::from([WeaponProperties::Range(TargetingRange::with_max::<foot>(
                80.0, 320.0,
            ))]),
            vec![("1d8".parse().unwrap(), DamageType::Piercing)],
            vec![],
            vec![],
        );
        let slots = <Weapon as SlotProvider>::valid_slots(&weapon);
        assert!(slots.contains(&EquipmentSlot::RangedMainHand));
        assert!(slots.contains(&EquipmentSlot::RangedOffHand));
    }

    // #[test]
    // fn serialize() {
    //     let item = Item {
    //         id: ItemId::new("nat20_core", "item.spear"),
    //         name: "Spear".to_string(),
    //         description: "A simple spear".to_string(),
    //         weight: Mass::new::<pound>(3.0),
    //         value: MonetaryValue::from_str("1 GP").unwrap(),
    //         rarity: ItemRarity::Common,
    //     };
    //     let weapon = Weapon::new(
    //         item,
    //         WeaponKind::Melee,
    //         WeaponCategory::Simple,
    //         HashSet::from([
    //             WeaponProperties::Thrown,
    //             WeaponProperties::Range(TargetingRange::with_max::<foot>(20.0, 60.0)),
    //         ]),
    //         vec![("1d6".parse().unwrap(), DamageType::Piercing)],
    //         vec![],
    //         vec![],
    //     );
    //     let serialized = serde_json::to_string_pretty(&weapon).unwrap();
    //     println!("Weapon:\n{}\n", serialized);
    //     let deserialized: Weapon = serde_json::from_str(&serialized).unwrap();
    //     assert_eq!(weapon, deserialized);

    //     let item_instance = ItemInstance::Weapon(weapon);
    //     let serialized_instance = serde_json::to_string_pretty(&item_instance).unwrap();
    //     println!("ItemInstance::Weapon\n{}\n", serialized_instance);
    //     let deserialized_instance: ItemInstance =
    //         serde_json::from_str(&serialized_instance).unwrap();
    //     assert_eq!(item_instance, deserialized_instance);

    //     assert_eq!(serialized_instance, serialized);
    // }
}
