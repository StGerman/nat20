use std::collections::HashSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    components::{
        damage::DamageType,
        dice::DamageAmount,
        id::{ActionId, EffectId, ItemId},
        items::{
            attunement::AttunementRequirement,
            charges::ChargesDefinition,
            equipment::{
                armor::{Armor, ArmorDexterityBonus, ArmorType, Shield},
                weapon::{
                    Weapon, WeaponCategory, WeaponKind, WeaponProperties, WeaponTargetClause,
                },
            },
            item::{Item, ItemRarity},
            item_spell::ItemSpell,
            money::MonetaryValue,
        },
    },
    registry::serialize::{quantity::MassExpressionDefinition, targeting::EntityFilterDefinition},
};

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct ItemDefinition {
    pub id: ItemId,
    pub name: String,
    pub description: String,
    pub weight: MassExpressionDefinition,
    pub value: MonetaryValue,
    pub rarity: ItemRarity,
    /// The item a magic weapon, armour, shield or ammunition is made from
    /// (`nat20_core::item.longsword` for a +1 Longsword). The file states the
    /// base's damage, properties, weight and mastery as they are, and what the
    /// magic changes; the magic-item seed test checks the two agree. At play
    /// the item counts as its base where a rule names a weapon (Bracers of
    /// Archery: "attacks made with a Longbow").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<ItemId>,
    /// The steps corrosion has worn a weapon or a suit of armor down from its
    /// `base`: each takes 1 from the weapon's attack rolls; armor states the
    /// Armor Class it has left. `core/tests/data/gen_worn_families.py` writes them
    #[serde(default, skip_serializing_if = "is_whole")]
    pub worn: u32,
    /// "Requires Attunement": who can attune to it (`any`, `spellcaster`, or
    /// `{"classes": [...]}`). Its effects then work only for a creature attuned
    /// to it; what its base gives (a shield's +2) needs none
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attunement: Option<AttunementRequirement>,
    /// The charges it holds: `max`, what it regains at dawn, the d20 roll that
    /// destroys it when its last charge is spent
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charges: Option<ChargesDefinition>,
    /// The ordinary item it becomes once every use of its actions is spent: "Once the
    /// last patch is removed, the robe becomes an ordinary garment"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spent_becomes: Option<ItemId>,
    /// The spells it casts: each at its level, for its charges, with the save DC
    /// and attack bonus it states
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spells: Vec<ItemSpell>,
}

fn is_whole(worn: &u32) -> bool {
    *worn == 0
}

impl From<ItemDefinition> for Item {
    fn from(def: ItemDefinition) -> Self {
        Item {
            id: def.id,
            name: def.name,
            description: def.description,
            weight: def
                .weight
                .evaluate_without_variables()
                .expect("Failed to evaluate weight expression"),
            value: def.value,
            rarity: def.rarity,
            attunement: def.attunement,
            charges: def.charges,
            spent_becomes: def.spent_becomes,
            spells: def.spells,
            base: def.base,
            worn: def.worn,
        }
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct WeaponDefinition {
    pub item: ItemDefinition,
    pub kind: WeaponKind,
    pub category: WeaponCategory,
    pub properties: HashSet<WeaponProperties>,
    pub damage: Vec<(DamageAmount, DamageType)>,
    #[serde(default)]
    pub extra_weapon_actions: Vec<ActionId>,
    #[serde(default)]
    pub effects: Vec<EffectId>,
    /// A monster attack's stated bonus to hit ("Melee Attack Roll: +2"), for a
    /// stat block whose bonus is not its ability modifier plus its Proficiency
    /// Bonus. It replaces the computed bonus (ability modifier, proficiency and
    /// enchantment), and the stated damage dice then take no ability modifier
    /// or enchantment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attack_bonus: Option<i32>,
    /// A monster attack's stated flat damage on its first dice ("Hit: 5 (1d6 +
    /// 2)"), for a stat block whose damage is not its dice plus its ability
    /// modifier (the Giant Frog's Bite, Strength +1). It replaces the ability
    /// modifier and enchantment on that damage; the bonus to hit is computed
    /// as usual.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage_bonus: Option<i32>,
    /// Parts of the attack that hold only against some targets, e.g. the
    /// Bugbear Warrior's Light Hammer, "with Advantage if the target is
    /// Grappled by the bugbear": `{"target": {"condition":
    /// "nat20_core::effect.condition.grappled", "by_actor": true},
    /// "advantage": true}`. The target filter is checked with the attacker as
    /// its actor.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub against: Vec<WeaponTargetClauseDefinition>,
    /// The weapon's own attack action, for a monster attack with a Recharge
    /// (the Ape's "Rock (Recharge 6). Ranged Attack Roll"): an action shaped
    /// like the loadout's attack action for the weapon's slot (e.g.
    /// `action.ranged_attack`) with its own id and `cooldown`. The weapon is
    /// then attacked with only through it, so the attack is spent until its
    /// recharge roll succeeds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attack_action: Option<ActionId>,
    /// The base weapon's mastery property (SRD 5.2.1, Weapons): `cleave`, `graze`, `nick`,
    /// `push`, `sap`, `slow`, `topple` or `vex`. Only a hero whose Weapon Mastery covers the
    /// weapon uses it; a monster's attack has none
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mastery: Option<crate::components::items::equipment::weapon::WeaponMastery>,
    /// A monster attack that is no thing in its hand: a bite, a claw, a slam, or a rock it picks
    /// up as it throws it. A creature told to drop what it holds keeps it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_held: bool,
}

/// A part of a weapon's attack that holds only against the targets a filter
/// takes.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WeaponTargetClauseDefinition {
    /// The targets the clause holds against
    pub target: EntityFilterDefinition,
    /// The attack roll has Advantage against such a target
    #[serde(default)]
    pub advantage: bool,
    /// Damage the hit deals such a target: `{"dice": "2d8", "damage_type":
    /// "piercing", "replaces": true}` stands in for the weapon's first dice,
    /// keeping its ability modifier (the Mimic's Bite: "or 12 (2d8 + 3)
    /// Piercing damage if the target is Grappled by the mimic"); without
    /// `replaces` the dice are extra damage
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage: Option<crate::components::effects::attack_rider::RiderDamage>,
}

impl From<WeaponDefinition> for Weapon {
    fn from(def: WeaponDefinition) -> Self {
        Weapon::new(
            def.item.into(),
            def.kind,
            def.category,
            def.properties,
            def.damage,
            def.extra_weapon_actions,
            def.effects,
        )
        .with_attack_bonus(def.attack_bonus)
        .with_damage_bonus(def.damage_bonus)
        .with_against(
            def.against
                .iter()
                .map(|clause| WeaponTargetClause {
                    target: clause.target.evaluate(),
                    advantage: clause.advantage,
                    damage: clause.damage,
                })
                .collect(),
        )
        .with_attack_action(def.attack_action)
        .with_mastery(def.mastery)
        .with_not_held(def.not_held)
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct ArmorDefinition {
    pub item: ItemDefinition,
    pub armor_type: ArmorType,
    pub armor_class: i32,
    pub dexterity_bonus: ArmorDexterityBonus,
    /// Armor for an animal: only a Beast or a creature trained to be ridden can wear it, and it
    /// wears no other
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub barding: bool,
    #[serde(default)]
    pub effects: Vec<EffectId>,
}

impl TryFrom<ArmorDefinition> for Armor {
    type Error = String;

    fn try_from(def: ArmorDefinition) -> Result<Self, Self::Error> {
        if def.armor_type == ArmorType::Shield {
            return Err(format!(
                "Armor {} has armor_type 'shield'; shields are their own item type \
                 (`armor_class_bonus` instead of `armor_type`/`armor_class`/`dexterity_bonus`)",
                def.item.id
            ));
        }

        Ok(Armor {
            item: def.item.into(),
            armor_type: def.armor_type,
            armor_class: def.armor_class,
            dexterity_bonus: def.dexterity_bonus,
            barding: def.barding,
            effects: def.effects,
        })
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct ShieldDefinition {
    pub item: ItemDefinition,
    pub armor_class_bonus: i32,
    #[serde(default)]
    pub effects: Vec<EffectId>,
}

impl From<ShieldDefinition> for Shield {
    fn from(def: ShieldDefinition) -> Self {
        Shield {
            item: def.item.into(),
            armor_class_bonus: def.armor_class_bonus,
            effects: def.effects,
        }
    }
}
