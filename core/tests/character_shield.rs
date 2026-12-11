use nat20_core::{
    components::{
        ability::Ability,
        id::ItemId,
        items::equipment::{loadout::Loadout, slots::EquipmentSlot, weapon::WeaponKind},
        modifier::{FlatModifierMap, ModifierSource},
    },
    test_utils::scenario::Scenario,
};

fn barbarian_scenario() -> Scenario {
    let mut scenario = Scenario::new();
    scenario
        .spawn_hero("barbarian", "hero.barbarian")
        .level(3)
        .spawn();
    scenario
}

#[test]
fn shield_armor_class() {
    let mut scenario = barbarian_scenario();

    scenario
        .probe("barbarian")
        // Unarmored Defense still applies with a Shield
        .equip("item.shield")
        .assert_armor_class(&FlatModifierMap::from_iter(vec![
            (ModifierSource::Base, 10),
            (ModifierSource::Ability(Ability::Dexterity), 2),
            (ModifierSource::Ability(Ability::Constitution), 3),
            (
                ModifierSource::Item(ItemId::new("nat20_core", "item.shield")),
                2,
            ),
        ]))
        .equip("item.chain_mail")
        .assert_armor_class(&FlatModifierMap::from_iter(vec![
            (
                ModifierSource::Item(ItemId::new("nat20_core", "item.chain_mail")),
                16,
            ),
            (
                ModifierSource::Item(ItemId::new("nat20_core", "item.shield")),
                2,
            ),
        ]))
        .unequip(&EquipmentSlot::MeleeOffHand)
        .assert_armor_class(&FlatModifierMap::from_iter(vec![(
            ModifierSource::Item(ItemId::new("nat20_core", "item.chain_mail")),
            16,
        )]));
}

#[test]
fn shield_and_two_handed_weapon_displace_each_other() {
    let mut scenario = barbarian_scenario();
    let mut barbarian = scenario.probe("barbarian");

    barbarian.component::<Loadout>(|loadout| {
        assert_eq!(
            loadout.item_in_slot(&EquipmentSlot::MeleeMainHand),
            Some(&ItemId::new("nat20_core", "item.greataxe"))
        );
    });

    barbarian
        .equip("item.shield")
        .component::<Loadout>(|loadout| {
            assert_eq!(loadout.item_in_slot(&EquipmentSlot::MeleeMainHand), None);
            assert_eq!(
                loadout.item_in_slot(&EquipmentSlot::MeleeOffHand),
                Some(&ItemId::new("nat20_core", "item.shield"))
            );
        });

    barbarian
        .equip("item.greataxe")
        .component::<Loadout>(|loadout| {
            assert_eq!(
                loadout.item_in_slot(&EquipmentSlot::MeleeMainHand),
                Some(&ItemId::new("nat20_core", "item.greataxe"))
            );
            assert_eq!(loadout.item_in_slot(&EquipmentSlot::MeleeOffHand), None);
        });
}

#[test]
fn versatile_weapon_with_shield_is_one_handed() {
    let mut scenario = barbarian_scenario();

    scenario
        .probe("barbarian")
        .equip("item.longsword")
        .component::<Loadout>(|loadout| {
            assert!(loadout.is_wielding_weapon_with_both_hands(&WeaponKind::Melee));
        });

    scenario
        .probe("barbarian")
        .equip("item.shield")
        .component::<Loadout>(|loadout| {
            assert!(!loadout.is_wielding_weapon_with_both_hands(&WeaponKind::Melee));
        });
}

mod ours {
    use nat20_core::{
        components::{
            id::ItemId,
            items::equipment::{loadout::TryEquipError, slots::EquipmentSlot, weapon::WeaponKind},
            modifier::FlatModifiable,
        },
        engine::engine_state::EngineState,
        entities::creature::Character,
        systems,
        test_utils::fixtures,
    };

    fn item(id: &str) -> ItemId {
        ItemId::new("nat20_core", id)
    }

    fn equip(engine_state: &mut EngineState, entity: hecs::Entity, slot: EquipmentSlot, id: &str) {
        systems::loadout::equip_in_slot(engine_state, entity, &slot, &item(id))
            .unwrap_or_else(|e| panic!("{id} in {slot}: {e:?}"));
    }

    #[test]
    fn shield_goes_in_the_off_hand_only() {
        let mut engine_state = fixtures::engine::engine_state();
        let character = nat20_core::entities::common::spawn_bundle(
            &mut engine_state,
            Character::default(),
            None,
        );
        for slot in [EquipmentSlot::Armor, EquipmentSlot::MeleeMainHand] {
            assert!(matches!(
                systems::loadout::equip_in_slot(
                    &mut engine_state,
                    character,
                    &slot,
                    &item("item.shield")
                ),
                Err(TryEquipError::InvalidSlot { .. })
            ));
        }
        // Equipped without a slot, it finds the off hand.
        systems::loadout::equip(&mut engine_state, character, &item("item.shield")).unwrap();
        assert_eq!(
            systems::loadout::loadout(&engine_state.world, character)
                .item_in_slot(&EquipmentSlot::MeleeOffHand),
            Some(&item("item.shield"))
        );
    }

    #[test]
    fn shield_without_training_adds_nothing() {
        let mut engine_state = fixtures::engine::engine_state();
        // No class, so no armour training at all.
        let character = nat20_core::entities::common::spawn_bundle(
            &mut engine_state,
            Character::default(),
            None,
        );
        equip(
            &mut engine_state,
            character,
            EquipmentSlot::MeleeOffHand,
            "item.shield",
        );
        assert_eq!(
            systems::loadout::armor_class(&engine_state, character).total(),
            10
        );
    }

    #[test]
    fn mace_and_leather_armor() {
        let mut engine_state = fixtures::engine::engine_state();
        let character = nat20_core::entities::common::spawn_bundle(
            &mut engine_state,
            Character::default(),
            None,
        );
        equip(
            &mut engine_state,
            character,
            EquipmentSlot::Armor,
            "item.leather_armor",
        );
        // Leather Armor: 11 + Dexterity modifier (10 by default, so +0).
        assert_eq!(
            systems::loadout::armor_class(&engine_state, character).total(),
            11
        );
        equip(
            &mut engine_state,
            character,
            EquipmentSlot::MeleeMainHand,
            "item.mace",
        );
        let loadout = systems::loadout::loadout(&engine_state.world, character);
        let mace = loadout
            .weapon_in_hand(&EquipmentSlot::MeleeMainHand)
            .expect("the mace is a weapon");
        assert_eq!(mace.kind(), &WeaponKind::Melee);
        assert!(mace.properties().is_empty());
    }
}
