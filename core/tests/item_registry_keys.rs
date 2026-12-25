//! Every item file says only what core reads. An item file is one of several
//! shapes (a plain item, armor, equipment, a tool, ...), and serde drops a key
//! its shape does not have without a word: a `spells` list beside `item`,
//! instead of inside it, once left an item without its spell. So each file's
//! keys are checked against the generated schema of the shape it matches.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use serde_json::Value;

/// Keys for a reader or an editor, not for core
const NOTES: &[&str] = &["$schema", "_comment"];

/// Upstream's own leftovers, which core has never read: an armor's
/// `stealth_disadvantage` (always false; its Disadvantage is an effect) and a
/// Quarterstaff's `ability`. Kept as he wrote them, so syncs stay cheap; the
/// items made from those files carry them too
const UPSTREAM_LEFTOVERS: &[(&str, &str)] = &[
    ("armor_class", "stealth_disadvantage"),
    ("damage", "ability"),
];

fn registries() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../assets/registries")
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap())
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn json_files(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            json_files(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "json") {
            files.push(path);
        }
    }
}

/// The keys an object in the schema may have, and those it must have
struct Shape {
    known: BTreeSet<String>,
    required: BTreeSet<String>,
}

impl Shape {
    fn of(definition: &Value) -> Self {
        Self {
            known: definition["properties"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect(),
            required: definition["required"]
                .as_array()
                .unwrap()
                .iter()
                .map(|key| key.as_str().unwrap().to_string())
                .collect(),
        }
    }

    fn matches(&self, data: &Value) -> bool {
        self.required.iter().all(|key| data.get(key).is_some())
    }

    fn strays(&self, data: &Value) -> Vec<String> {
        data.as_object()
            .unwrap()
            .keys()
            .filter(|key| {
                let key = key.as_str();
                !self.known.contains(key)
                    && !NOTES.contains(&key)
                    && !UPSTREAM_LEFTOVERS
                        .iter()
                        .any(|(shape, leftover)| *leftover == key && data.get(*shape).is_some())
            })
            .cloned()
            .collect()
    }
}

#[test]
fn every_item_file_has_only_keys_core_reads() {
    let schema = read(&registries().join(".schemas/item.schema.json"));
    let shapes: Vec<Shape> = schema["anyOf"]
        .as_array()
        .unwrap()
        .iter()
        .map(|shape| {
            let name = shape["$ref"].as_str().unwrap().rsplit('/').next().unwrap();
            Shape::of(&schema["definitions"][name])
        })
        .collect();
    let item = Shape::of(&schema["definitions"]["ItemDefinition"]);

    let mut files = Vec::new();
    json_files(&registries().join("items"), &mut files);
    assert!(files.len() > 500, "{} item files", files.len());
    let mut errors = Vec::new();
    for path in files {
        let data = read(&path);
        // The shapes are tried in order, as `ItemInstance` tries them
        let Some(shape) = shapes.iter().find(|shape| shape.matches(&data)) else {
            errors.push(format!("{}: matches no item shape", path.display()));
            continue;
        };
        let mut strays = shape.strays(&data);
        if let Some(block) = data.get("item") {
            strays.extend(item.strays(block));
        }
        if !strays.is_empty() {
            errors.push(format!(
                "{}: core does not read {strays:?} there",
                path.display()
            ));
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}
