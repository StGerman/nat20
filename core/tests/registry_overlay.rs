//! Overlay registry folders: a game's own content loads beside core's, in its own namespace.

use std::{fs, path::PathBuf};

use nat20_core::registry::registry::{REGISTRY_ROOT, RegistryError, RegistrySet};

/// A fresh overlay folder named `registries`, as script ids need.
fn overlay(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("nat20-overlay-{name}-{}", std::process::id()))
        .join("registries");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("species")).unwrap();
    dir
}

fn species(id: &str) -> String {
    format!(
        r#"{{
    "id": "{id}",
    "creature_type": "humanoid",
    "size": "small",
    "effects_by_level": {{ "1": ["nat20_core::effect.senses.darkvision_60"] }},
    "actions_by_level": {{}},
    "subspecies": [],
    "speed": "30 feet"
}}"#
    )
}

#[test]
fn an_overlay_adds_a_species_in_its_own_namespace() {
    let dir = overlay("adds");
    fs::write(
        dir.join("species/goblin.json"),
        species("test_game::species.goblin"),
    )
    .unwrap();
    let set = RegistrySet::load_from_root_directories(&*REGISTRY_ROOT, &[dir]).unwrap();
    let ids = set.species.all_keys_strings();
    assert!(
        ids.iter().any(|id| id == "test_game::species.goblin"),
        "{ids:?}"
    );
    assert!(
        ids.iter().any(|id| id == "nat20_core::species.halfling"),
        "{ids:?}"
    );
}

#[test]
fn an_id_defined_in_core_and_in_an_overlay_is_refused() {
    let dir = overlay("duplicate");
    fs::write(
        dir.join("species/halfling.json"),
        species("nat20_core::species.halfling"),
    )
    .unwrap();
    let error = RegistrySet::load_from_root_directories(&*REGISTRY_ROOT, &[dir])
        .err()
        .expect("a duplicate id is an error");
    let RegistryError::Many(errors) = error else {
        panic!("{error}")
    };
    assert!(
        errors
            .iter()
            .any(|e| matches!(e, RegistryError::DuplicateId { .. })),
        "{errors:?}"
    );
}

#[test]
fn an_overlay_script_is_refused() {
    let dir = overlay("script");
    fs::create_dir_all(dir.join("effects")).unwrap();
    fs::write(dir.join("effects/trick.lua"), "return {}").unwrap();
    let error = RegistrySet::load_from_root_directories(&*REGISTRY_ROOT, &[dir])
        .err()
        .expect("an overlay script is an error");
    assert!(error.to_string().contains("JSON only"), "{error}");
}
