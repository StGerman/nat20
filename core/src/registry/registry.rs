use std::{
    collections::HashMap,
    ffi::OsString,
    fmt::{self, Debug, Display},
    fs,
    hash::Hash,
    path::{Path, PathBuf},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use serde::de::DeserializeOwned;

use tracing::{error, info};

use crate::{
    components::{
        actions::action::{Action, ActionVariant},
        background::Background,
        class::{Class, Subclass},
        effects::effect::Effect,
        faction::Faction,
        feat::Feat,
        id::{
            ActionId, ActionVariantId, BackgroundId, ClassId, EffectId, FactionId, FeatId,
            IdProvider, ItemId, MonsterId, ResourceId, ScriptId, SpeciesId, SpellId, SubclassId,
            SubspeciesId,
        },
        items::inventory::ItemInstance,
        level::ChallengeRating,
        resource::Resource,
        species::{Species, Subspecies},
        spells::spell::Spell,
    },
    registry::{
        content_hash::hash_directories,
        registry_reference::{self, ReferenceLabel, ReferenceMap, RegistryReference},
        rules::Rules,
        serialize::{
            action::{ActionDefinition, ActionVariantDefinition},
            class::ClassDefinition,
            effect::EffectDefinition,
            monster::MonsterDefinition,
            species::{SpeciesDefinition, SubspeciesDefinition},
            spell::SpellDefinition,
        },
    },
    scripts::script::{LUA_FILE_EXTENSION, Script, ScriptError},
};

pub const REGISTRIES_FOLDER: &str = "registries";

/// Environment variable that overrides [`REGISTRY_ROOT`], e.g. to load
/// registries from outside the source tree. The folder it points to should be
/// named `registries` (see [`REGISTRIES_FOLDER`]), since script IDs are derived
/// from the path below that folder.
pub static REGISTRY_ROOT_ENV_VAR: &str = "NAT20_REGISTRY_ROOT";

/// The folder the registries are loaded from: `NAT20_REGISTRY_ROOT` if it is
/// set, otherwise `assets/registries` in the source tree.
pub static REGISTRY_ROOT: LazyLock<PathBuf> =
    LazyLock::new(|| registry_root(std::env::var_os(REGISTRY_ROOT_ENV_VAR)));

pub fn registry_root(override_root: Option<OsString>) -> PathBuf {
    match override_root {
        Some(root) if !root.is_empty() => PathBuf::from(root),
        _ => PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../assets/{}", REGISTRIES_FOLDER)),
    }
}

/// Environment variable naming overlay registry folders, in the platform's path-list form
/// (`:`-separated on Unix): each is loaded after [`REGISTRY_ROOT`] into the same registries,
/// so a game can add its own content (its own namespace, e.g. `my_game::species.goblin`)
/// without changing the core tree. An id defined twice across the folders is an error.
pub static REGISTRY_OVERLAYS_ENV_VAR: &str = "NAT20_REGISTRY_OVERLAYS";

static OVERLAYS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static LOADED: AtomicBool = AtomicBool::new(false);

/// Adds an overlay registry folder (see [`REGISTRY_OVERLAYS_ENV_VAR`]) to load with the
/// registries. It takes effect only before [`REGISTRIES`] is first used: returns `false`, and
/// changes nothing, once the registries are loaded. A folder already added is not added twice.
pub fn add_registry_overlay(folder: impl Into<PathBuf>) -> bool {
    let mut overlays = OVERLAYS.lock().unwrap_or_else(|e| e.into_inner());
    if LOADED.load(Ordering::SeqCst) {
        return false;
    }
    let folder = folder.into();
    if !overlays.contains(&folder) {
        overlays.push(folder);
    }
    true
}

/// The overlay folders: those named by [`REGISTRY_OVERLAYS_ENV_VAR`], then those added with
/// [`add_registry_overlay`].
fn registry_overlays() -> Vec<PathBuf> {
    let mut overlays = OVERLAYS.lock().unwrap_or_else(|e| e.into_inner());
    LOADED.store(true, Ordering::SeqCst);
    let mut folders: Vec<PathBuf> = std::env::var_os(REGISTRY_OVERLAYS_ENV_VAR)
        .map(|value| {
            std::env::split_paths(&value)
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        })
        .unwrap_or_default();
    folders.extend(overlays.drain(..));
    // One folder named two ways (`a/../b` and `b`, a link) loads once.
    let root = canonical(&REGISTRY_ROOT);
    let mut seen = vec![root];
    folders.retain(|folder| {
        let key = canonical(folder);
        if seen.contains(&key) {
            false
        } else {
            seen.push(key);
            true
        }
    });
    folders
}

/// The folder's canonical path, or the path as given when it does not exist.
fn canonical(folder: &Path) -> PathBuf {
    std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf())
}

pub static REGISTRIES: LazyLock<RegistrySet> = LazyLock::new(|| {
    match RegistrySet::load_from_root_directories(&*REGISTRY_ROOT, &registry_overlays()) {
        Ok(set) => set,
        Err(error) => {
            error!(path = ?&*REGISTRY_ROOT, %error, "Failed to load registries");
            panic!("Failed to load registries");
        }
    }
});

#[derive(Debug, Clone)]
pub struct RegistryEntry<V, D> {
    pub value: V,
    pub definition: D,
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct Registry<K, V, D> {
    pub entries: HashMap<K, RegistryEntry<V, D>>,
}

#[derive(Debug, Clone)]
pub enum RegistryError {
    ReadDirectory {
        directory: PathBuf,
        message: String,
    },
    ReadDirectoryEntry {
        directory: PathBuf,
        message: String,
    },
    ReadFile {
        path: PathBuf,
        message: String,
    },
    DeserializeJson {
        path: PathBuf,
        message: String,
    },
    DuplicateId {
        id_debug: String,
        first_path: PathBuf,
        second_path: PathBuf,
    },
    MissingRegistryEntry {
        label: ReferenceLabel,
        reference: RegistryReference,
        suggestion: Option<String>,
    },
    ScriptError(ScriptError),
    Many(Vec<RegistryError>),
}

impl RegistryError {
    pub fn push_into(self, errors: &mut Vec<RegistryError>) {
        match self {
            RegistryError::Many(mut inner) => errors.append(&mut inner),
            other => errors.push(other),
        }
    }
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RegistryError::ReadDirectory { directory, message } => {
                write!(f, "Failed to read directory {:?}: {}", directory, message)
            }
            RegistryError::ReadDirectoryEntry { directory, message } => {
                write!(
                    f,
                    "Failed to read directory entry in {:?}: {}",
                    directory, message
                )
            }
            RegistryError::ReadFile { path, message } => {
                write!(f, "Failed to read file {:?}: {}", path, message)
            }
            RegistryError::DeserializeJson { path, message } => {
                write!(f, "Failed to deserialize JSON {:?}: {}", path, message)
            }
            RegistryError::DuplicateId {
                id_debug,
                first_path,
                second_path,
            } => {
                write!(
                    f,
                    "Duplicate id {}:\n  first:  {:?}\n  second: {:?}",
                    id_debug, first_path, second_path
                )
            }
            RegistryError::MissingRegistryEntry {
                label,
                reference,
                suggestion,
            } => {
                write!(
                    f,
                    "Missing registry entry for reference {} in definition at {:?}{:?}",
                    reference,
                    label,
                    match suggestion {
                        Some(s) => format!(". Did you mean '{}'?", s),
                        None => String::new(),
                    }
                )
            }
            RegistryError::ScriptError(script_error) => {
                write!(f, "Script error: {}", script_error)
            }
            RegistryError::Many(errors) => {
                writeln!(f, "{} registry error(s):", errors.len())?;
                for (index, error) in errors.iter().enumerate() {
                    writeln!(f, "  {}. {}", index + 1, error)?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for RegistryError {}

impl<K, V, D> Registry<K, V, D>
where
    K: Eq + Hash + Clone + Debug + Display,
    V: IdProvider<Id = K> + From<D>,
    D: DeserializeOwned + Clone,
{
    pub fn load_from_directory(directory: impl AsRef<Path>) -> Result<Self, RegistryError> {
        let directory = directory.as_ref();

        let mut entries: HashMap<K, RegistryEntry<V, D>> = HashMap::new();
        let mut id_to_path: HashMap<K, PathBuf> = HashMap::new();
        let mut errors: Vec<RegistryError> = Vec::new();

        Self::load_directory_recursive(directory, &mut entries, &mut id_to_path, &mut errors);

        if errors.is_empty() {
            Ok(Self { entries })
        } else {
            Err(RegistryError::Many(errors))
        }
    }

    fn load_directory_recursive(
        directory: &Path,
        entries: &mut HashMap<K, RegistryEntry<V, D>>,
        id_to_path: &mut HashMap<K, PathBuf>,
        errors: &mut Vec<RegistryError>,
    ) {
        let read_dir_iter = match fs::read_dir(directory) {
            Ok(iter) => iter,
            Err(error) => {
                errors.push(RegistryError::ReadDirectory {
                    directory: directory.to_path_buf(),
                    message: error.to_string(),
                });
                return;
            }
        };

        for entry_result in read_dir_iter {
            let entry = match entry_result {
                Ok(entry) => entry,
                Err(error) => {
                    errors.push(RegistryError::ReadDirectoryEntry {
                        directory: directory.to_path_buf(),
                        message: error.to_string(),
                    });
                    continue;
                }
            };

            let path = entry.path();

            if path.is_dir() {
                Self::load_directory_recursive(&path, entries, id_to_path, errors);
                continue;
            }

            if path.extension().is_none()
                || path.extension().and_then(|ext| ext.to_str()) != Some("json")
            {
                info!("Skipping non-json file in registry: {:?}", path);
                continue;
            }

            let definition: D = match load_file(&path) {
                Ok(definition) => definition,
                Err(error) => {
                    error!(%error, "Failed to load registry entry");
                    error.push_into(errors);
                    continue;
                }
            };

            let value = V::from(definition.clone());

            let id = value.id().clone();

            if let Some(first_path) = id_to_path.get(&id).cloned() {
                errors.push(RegistryError::DuplicateId {
                    id_debug: format!("{:?}", id),
                    first_path,
                    second_path: path.clone(),
                });
                continue;
            }

            id_to_path.insert(id.clone(), path.clone());

            let entry = RegistryEntry {
                value,
                definition,
                path: path.clone(),
            };

            entries.insert(id, entry);
        }
    }

    /// Loads one registry from the same folder under each root; an id defined in two of them
    /// is a [`RegistryError::DuplicateId`].
    fn load_registry(
        directories: &[PathBuf],
        errors: &mut Vec<RegistryError>,
    ) -> Option<Registry<K, V, D>> {
        let mut entries: HashMap<K, RegistryEntry<V, D>> = HashMap::new();
        let mut id_to_path: HashMap<K, PathBuf> = HashMap::new();
        let mut own: Vec<RegistryError> = Vec::new();
        for directory in directories.iter().filter(|d| d.exists()) {
            Self::load_directory_recursive(directory, &mut entries, &mut id_to_path, &mut own);
        }
        if own.is_empty() {
            Some(Registry { entries })
        } else {
            RegistryError::Many(own).push_into(errors);
            None
        }
    }

    pub fn all_keys_strings(&self) -> Vec<String> {
        self.entries.keys().map(|key| format!("{}", key)).collect()
    }
}

pub fn load_file<D>(path: &Path) -> Result<D, RegistryError>
where
    D: DeserializeOwned + Clone,
{
    let file_contents = fs::read_to_string(path).map_err(|error| RegistryError::ReadFile {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;

    registry_reference::with_label(path.to_path_buf(), || {
        serde_json::from_str::<D>(&file_contents).map_err(|error| RegistryError::DeserializeJson {
            path: path.to_path_buf(),
            message: error.to_string(),
        })
    })
}

pub struct RegistrySet {
    pub actions: Registry<ActionId, Action, ActionDefinition>,
    pub action_variants: Registry<ActionVariantId, ActionVariant, ActionVariantDefinition>,
    pub backgrounds: Registry<BackgroundId, Background, Background>,
    pub classes: Registry<ClassId, Class, ClassDefinition>,
    pub effects: Registry<EffectId, Effect, EffectDefinition>,
    pub factions: Registry<FactionId, Faction, Faction>,
    pub feats: Registry<FeatId, Feat, Feat>,
    pub items: Registry<ItemId, ItemInstance, ItemInstance>,
    pub monsters: Registry<MonsterId, MonsterDefinition, MonsterDefinition>,
    pub resources: Registry<ResourceId, Resource, Resource>,
    pub scripts: Registry<ScriptId, Script, Script>,
    pub species: Registry<SpeciesId, Species, SpeciesDefinition>,
    pub spells: Registry<SpellId, Spell, SpellDefinition>,
    pub subclasses: Registry<SubclassId, Subclass, Subclass>,
    pub subspecies: Registry<SubspeciesId, Subspecies, SubspeciesDefinition>,

    pub rules: Rules,

    /// Identifies the content (definitions and scripts) this was loaded from, so a
    /// client and a server can tell whether they have the same
    pub content_hash: u64,
}

impl RegistrySet {
    pub fn load_from_root_directory(
        root_directory: impl AsRef<Path>,
    ) -> Result<Self, RegistryError> {
        Self::load_from_root_directories(root_directory, &[])
    }

    /// Loads the registries from `root_directory` and then from each overlay folder, laid out
    /// as the root is (`species/`, `items/`, ...). Rules come from the root alone. An id
    /// defined in two folders is an error.
    pub fn load_from_root_directories(
        root_directory: impl AsRef<Path>,
        overlays: &[PathBuf],
    ) -> Result<Self, RegistryError> {
        let root_directory = root_directory.as_ref();
        let roots: Vec<&Path> = std::iter::once(root_directory)
            .chain(overlays.iter().map(PathBuf::as_path))
            .collect();
        let under = |name: &str| -> Vec<PathBuf> { roots.iter().map(|r| r.join(name)).collect() };

        let script_directories = Self::script_directories(&roots, root_directory);
        let rules_path = root_directory.join("rules.json");

        let mut errors: Vec<RegistryError> = Vec::new();
        for overlay in overlays {
            Self::refuse_overlay_scripts(overlay, &mut errors);
        }

        let (
            (
                scripts_map,
                actions,
                action_variants,
                backgrounds,
                classes,
                effects,
                factions,
                feats,
                items,
                monsters,
                resources,
                species,
                spells,
                subclasses,
                subspecies,
                rules,
            ),
            references,
        ) = registry_reference::record_references_scoped(|| {
            (
                // Load scripts first (but do not fail early).
                Self::load_scripts_from_directories(&script_directories, &mut errors),
                Registry::load_registry(&under("actions"), &mut errors),
                Registry::load_registry(&under("action_variants"), &mut errors),
                Registry::load_registry(&under("backgrounds"), &mut errors),
                Registry::load_registry(&under("classes"), &mut errors),
                Registry::load_registry(&under("effects"), &mut errors),
                Registry::load_registry(&under("factions"), &mut errors),
                Registry::load_registry(&under("feats"), &mut errors),
                Registry::load_registry(&under("items"), &mut errors),
                Registry::load_registry(&under("monsters"), &mut errors),
                Registry::load_registry(&under("resources"), &mut errors),
                Registry::load_registry(&under("species"), &mut errors),
                Registry::load_registry(&under("spells"), &mut errors),
                Registry::load_registry(&under("subclasses"), &mut errors),
                Registry::load_registry(&under("subspecies"), &mut errors),
                Rules::load(&rules_path, &mut errors),
            )
        });

        // Hashed while loading, so it can't describe files that were edited later
        let content_hash = hash_directories(&roots)
            .map_err(|error| {
                errors.push(RegistryError::ReadDirectory {
                    directory: root_directory.to_path_buf(),
                    message: error.to_string(),
                })
            })
            .ok();

        // If anything failed, report all collected diagnostics once.
        if !errors.is_empty() {
            return Err(RegistryError::Many(errors));
        }

        let set = Self {
            actions: actions.expect("validated"),
            action_variants: action_variants.expect("validated"),
            backgrounds: backgrounds.expect("validated"),
            classes: classes.expect("validated"),
            effects: effects.expect("validated"),
            factions: factions.expect("validated"),
            feats: feats.expect("validated"),
            items: items.expect("validated"),
            monsters: monsters.expect("validated"),
            resources: resources.expect("validated"),
            scripts: Registry {
                entries: scripts_map,
            },
            species: species.expect("validated"),
            spells: spells.expect("validated"),
            subclasses: subclasses.expect("validated"),
            subspecies: subspecies.expect("validated"),
            rules: rules.expect("validated"),
            content_hash: content_hash.expect("validated"),
        };

        set.validate_registry_references(&mut errors, &references);

        if !errors.is_empty() {
            return Err(RegistryError::Many(errors));
        }

        set.validate_phases();
        set.validate_monster_experience();
        set.validate_monster_spellcasting();

        Ok(set)
    }

    /// The folders scripts are loaded from. Scripts come from the root alone: a script's
    /// id is its path below the root, in core's namespace, and the Lua search path is the
    /// root's. An overlay holds JSON only.
    fn script_directories(roots: &[&Path], root_directory: &Path) -> Vec<PathBuf> {
        [
            "actions",
            "action_variants",
            "backgrounds",
            "classes",
            "effects",
            "factions",
            "feats",
            "items",
            "monsters",
            "resources",
            "species",
            "spells",
            "subclasses",
            "subspecies",
        ]
        .iter()
        .flat_map(|name| roots.iter().map(move |root| root.join(name)))
        .filter(|directory| directory.starts_with(root_directory))
        .collect()
    }

    /// Every phase of an action or a spell gets what it needs from the ones before it.
    fn validate_phases(&self) {
        for entry in self.actions.entries.values() {
            let definition = &entry.definition;
            definition.kind.validate_phase_requirements(
                &definition.id,
                &definition.targeting,
                &self.action_variants,
            );
        }
        for entry in self.spells.entries.values() {
            let definition = &entry.definition;
            definition.kind.validate_phase_requirements(
                &definition.id,
                &definition.targeting,
                &self.action_variants,
            );
        }
    }

    /// Every monster's challenge rating has its XP in the rules, and only one at
    /// challenge rating 0 states its own.
    fn validate_monster_experience(&self) {
        for entry in self.monsters.entries.values() {
            let definition = &entry.definition;
            if !self
                .rules
                .experience_by_challenge_rating
                .contains_key(&definition.challenge_rating)
            {
                panic!(
                    "Monster {} has challenge rating {}, which has no entry in the rules' experience_by_challenge_rating",
                    definition.id, definition.challenge_rating
                );
            }
            if definition.experience.is_some()
                && definition.challenge_rating != ChallengeRating::Full(0)
            {
                panic!(
                    "Monster {} states its own XP at challenge rating {}; a stat block may state XP only at challenge rating 0",
                    definition.id, definition.challenge_rating
                );
            }
        }
    }

    /// A stat block casts each spell at a level it can be cast at, and a cantrip,
    /// which is always at will, has no uses a day.
    fn validate_monster_spellcasting(&self) {
        for entry in self.monsters.entries.values() {
            let definition = &entry.definition;
            for spell in definition.spellcasting.iter().flat_map(|s| &s.spells) {
                let base_level = self.spells.entries[&spell.id].definition.base_level;
                if spell.level.is_some_and(|level| level < base_level)
                    || (base_level == 0 && (spell.level.is_some() || spell.uses.is_some()))
                {
                    panic!(
                        "Monster {} casts {}, a spell of level {}, as {:?}",
                        definition.id, spell.id, base_level, spell
                    );
                }
            }
        }
    }

    /// An overlay with a Lua script in it is an error: overlays carry JSON only for now.
    fn refuse_overlay_scripts(directory: &Path, errors: &mut Vec<RegistryError>) {
        let Ok(entries) = fs::read_dir(directory) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                Self::refuse_overlay_scripts(&path, errors);
            } else if path.extension().and_then(|e| e.to_str()) == Some(LUA_FILE_EXTENSION) {
                errors.push(RegistryError::ReadFile {
                    path,
                    message:
                        "an overlay folder holds JSON only; scripts load from the registry root"
                            .into(),
                });
            }
        }
    }

    fn load_scripts_from_directories(
        directories: &[PathBuf],
        errors: &mut Vec<RegistryError>,
    ) -> HashMap<ScriptId, RegistryEntry<Script, Script>> {
        let mut scripts = HashMap::new();
        let mut script_id_to_path = HashMap::new();

        for directory in directories {
            if !directory.exists() {
                continue;
            }

            Self::load_scripts_from_directory_recursive(
                directory,
                &mut scripts,
                &mut script_id_to_path,
                errors,
            );
        }

        scripts
    }

    fn load_scripts_from_directory_recursive(
        directory: &Path,
        scripts: &mut HashMap<ScriptId, RegistryEntry<Script, Script>>,
        script_id_to_path: &mut HashMap<ScriptId, PathBuf>,
        errors: &mut Vec<RegistryError>,
    ) {
        let read_dir_iter = match fs::read_dir(directory) {
            Ok(iter) => iter,
            Err(error) => {
                errors.push(RegistryError::ReadDirectory {
                    directory: directory.to_path_buf(),
                    message: error.to_string(),
                });
                return;
            }
        };

        for entry_result in read_dir_iter {
            let entry = match entry_result {
                Ok(entry) => entry,
                Err(error) => {
                    errors.push(RegistryError::ReadDirectoryEntry {
                        directory: directory.to_path_buf(),
                        message: error.to_string(),
                    });
                    continue;
                }
            };

            let path = entry.path();

            if path.is_dir() {
                Self::load_scripts_from_directory_recursive(
                    &path,
                    scripts,
                    script_id_to_path,
                    errors,
                );
                continue;
            }

            // Skip non-lua files (assuming scripts are lua files).
            let ext = path.extension().and_then(|e| e.to_str());
            if ext.is_none() || ext != Some(LUA_FILE_EXTENSION) {
                continue;
            }

            match Script::try_from(entry) {
                Ok(script) => {
                    let id = script.id.clone();

                    if let Some(first_path) = script_id_to_path.get(&id).cloned() {
                        errors.push(RegistryError::DuplicateId {
                            id_debug: format!("{:?}", id),
                            first_path,
                            second_path: path.clone(),
                        });
                        continue;
                    }

                    script_id_to_path.insert(id.clone(), path.clone());
                    scripts.insert(
                        id,
                        RegistryEntry {
                            value: script.clone(),
                            definition: script,
                            path: path.clone(),
                        },
                    );
                }
                Err(script_error) => {
                    errors.push(RegistryError::ReadFile {
                        path: path.clone(),
                        message: format!("Failed to load script: {:?}", script_error),
                    });
                }
            }
        }
    }

    pub fn validate_registry_references(
        &self,
        errors: &mut Vec<RegistryError>,
        references: &ReferenceMap,
    ) {
        for (reference, labels) in references {
            if !self.find_registry_reference(errors, reference) {
                for label in labels {
                    errors.push(RegistryError::MissingRegistryEntry {
                        label: label.clone(),
                        reference: reference.clone(),
                        suggestion: Some(self.find_nearest_match(&reference)),
                    });
                }
            }
        }
    }

    pub fn find_registry_reference(
        &self,
        errors: &mut Vec<RegistryError>,
        reference: &RegistryReference,
    ) -> bool {
        match reference {
            RegistryReference::Action(id) => {
                // TODO: Find a way to unify or decouple action and spell IDs
                self.actions.entries.contains_key(id)
                    || self.spells.entries.contains_key(&SpellId::from(id))
            }
            RegistryReference::ActionVariant(id) => self.action_variants.entries.contains_key(id),
            RegistryReference::Background(id) => self.backgrounds.entries.contains_key(id),
            RegistryReference::Class(id) => self.classes.entries.contains_key(id),
            RegistryReference::Effect(id) => self.effects.entries.contains_key(id),
            RegistryReference::Faction(id) => self.factions.entries.contains_key(id),
            RegistryReference::Feat(id) => self.feats.entries.contains_key(id),
            RegistryReference::Item(id) => self.items.entries.contains_key(id),
            RegistryReference::Monster(id) => self.monsters.entries.contains_key(id),
            RegistryReference::Resource(id) => self.resources.entries.contains_key(id),
            RegistryReference::Species(id) => self.species.entries.contains_key(id),
            RegistryReference::Spell(id) => {
                self.spells.entries.contains_key(id)
                    || self.actions.entries.contains_key(&ActionId::from(id))
            }
            RegistryReference::Subclass(id) => self.subclasses.entries.contains_key(id),
            RegistryReference::Subspecies(id) => self.subspecies.entries.contains_key(id),
            RegistryReference::Script(id, functions) => {
                let found = self.scripts.entries.contains_key(id);

                if found {
                    let script_entry = &self.scripts.entries[id].value;
                    if !functions.iter().any(|f| f.defined_in_script(script_entry)) {
                        errors.push(RegistryError::ScriptError(ScriptError::MissingFunction {
                            function_name: functions
                                .iter()
                                .map(|f| f.fn_name())
                                .collect::<Vec<_>>()
                                .join(" or "),
                            script_id: id.clone(),
                        }));
                    }
                }

                found
            }
        }
    }

    pub fn find_nearest_match(&self, reference: &RegistryReference) -> String {
        let (id_str, candidates) = match reference {
            RegistryReference::Action(id) => (id.to_string(), self.actions.all_keys_strings()),
            RegistryReference::ActionVariant(id) => {
                (id.to_string(), self.action_variants.all_keys_strings())
            }
            RegistryReference::Background(id) => {
                (id.to_string(), self.backgrounds.all_keys_strings())
            }
            RegistryReference::Class(id) => (id.to_string(), self.classes.all_keys_strings()),
            RegistryReference::Effect(id) => (id.to_string(), self.effects.all_keys_strings()),
            RegistryReference::Faction(id) => (id.to_string(), self.factions.all_keys_strings()),
            RegistryReference::Feat(id) => (id.to_string(), self.feats.all_keys_strings()),
            RegistryReference::Item(id) => (id.to_string(), self.items.all_keys_strings()),
            RegistryReference::Monster(id) => (id.to_string(), self.monsters.all_keys_strings()),
            RegistryReference::Resource(id) => (id.to_string(), self.resources.all_keys_strings()),
            RegistryReference::Species(id) => (id.to_string(), self.species.all_keys_strings()),
            RegistryReference::Spell(id) => (id.to_string(), self.spells.all_keys_strings()),
            RegistryReference::Subclass(id) => (id.to_string(), self.subclasses.all_keys_strings()),
            RegistryReference::Subspecies(id) => {
                (id.to_string(), self.subspecies.all_keys_strings())
            }
            RegistryReference::Script(id, _) => (
                id.to_string(),
                self.scripts
                    .entries
                    .keys()
                    .map(|k| format!("{}", k))
                    .collect(),
            ),
        };

        let mut best_match = String::new();
        let mut best_distance = usize::MAX;

        for candidate in candidates {
            let distance = strsim::levenshtein(&id_str, &candidate);
            if distance < best_distance {
                best_distance = distance;
                best_match = candidate;
            }
        }

        best_match
    }
}

macro_rules! define_registry {
    ($registry_name:ident, $key_type:ty, $value_type:ty, $field:ident) => {
        pub struct $registry_name;

        impl $registry_name {
            pub fn get(key: &$key_type) -> Option<&'static $value_type> {
                REGISTRIES.$field.entries.get(key).map(|entry| &entry.value)
            }

            pub fn keys() -> impl Iterator<Item = &'static $key_type> + 'static {
                REGISTRIES.$field.entries.keys()
            }

            pub fn values() -> impl Iterator<Item = &'static $value_type> + 'static {
                REGISTRIES.$field.entries.values().map(|entry| &entry.value)
            }
        }
    };
}

define_registry!(ActionsRegistry, ActionId, Action, actions);
define_registry!(
    ActionVariantsRegistry,
    ActionVariantId,
    ActionVariant,
    action_variants
);
define_registry!(BackgroundsRegistry, BackgroundId, Background, backgrounds);
define_registry!(ClassesRegistry, ClassId, Class, classes);
define_registry!(EffectsRegistry, EffectId, Effect, effects);
define_registry!(FactionsRegistry, FactionId, Faction, factions);
define_registry!(FeatsRegistry, FeatId, Feat, feats);
define_registry!(ItemsRegistry, ItemId, ItemInstance, items);
define_registry!(MonstersRegistry, MonsterId, MonsterDefinition, monsters);
define_registry!(ResourcesRegistry, ResourceId, Resource, resources);
define_registry!(ScriptsRegistry, ScriptId, Script, scripts);
define_registry!(SpeciesRegistry, SpeciesId, Species, species);
define_registry!(SpellsRegistry, SpellId, Spell, spells);
define_registry!(SubclassesRegistry, SubclassId, Subclass, subclasses);
define_registry!(SubspeciesRegistry, SubspeciesId, Subspecies, subspecies);

pub fn rules() -> &'static Rules {
    &REGISTRIES.rules
}
