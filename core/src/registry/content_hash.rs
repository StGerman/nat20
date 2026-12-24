use std::{fs, io, path::Path};

/// Hashes the files rather than what was parsed from them, since definitions contain
/// maps and sets, whose order is random
pub fn hash_directory(root: &Path) -> io::Result<u64> {
    let mut files = Vec::new();
    collect_files(root, "", &mut files)?;
    files.sort();

    let mut hash = Fnv1a::new();
    for file in files {
        hash.write(file.as_bytes());
        hash.write(&[0]);
        // Git may check out the same file with different line endings
        let content: Vec<u8> = fs::read(root.join(&file))?
            .into_iter()
            .filter(|byte| *byte != b'\r')
            .collect();
        hash.write(&content);
        hash.write(&[0]);
    }
    Ok(hash.0)
}

/// [`hash_directory`] of a root and the overlays loaded over it. A root alone hashes
/// as itself, so a registry without overlays has the same hash as upstream's
pub fn hash_directories(roots: &[&Path]) -> io::Result<u64> {
    if let [root] = roots {
        return hash_directory(root);
    }
    let mut hash = Fnv1a::new();
    for root in roots {
        hash.write(&hash_directory(root)?.to_le_bytes());
    }
    Ok(hash.0)
}

/// Paths are relative to the root and always use `/`, so they're the same on every OS
fn collect_files(directory: &Path, prefix: &str, files: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        // Only there for the editor, e.g. `.schemas`
        if name.starts_with('.') {
            continue;
        }
        let path = format!("{prefix}{name}");
        // Follows links, as the registry loader does
        if entry.path().is_dir() {
            collect_files(&entry.path(), &format!("{path}/"), files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// The hashers in `std` may change between Rust versions, so two builds of the game
/// could disagree about the same content
struct Fnv1a(u64);

impl Fnv1a {
    fn new() -> Self {
        Self(0xcbf29ce484222325)
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{env, path::PathBuf};

    use uuid::Uuid;

    use super::*;

    struct TempDirectory(PathBuf);

    impl TempDirectory {
        fn new(files: &[(&str, &str)]) -> Self {
            let root = env::temp_dir().join(format!("nat20_content_hash_{}", Uuid::new_v4()));
            for (path, content) in files {
                let path = root.join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, content).unwrap();
            }
            Self(root)
        }
    }

    impl Drop for TempDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn hash(files: &[(&str, &str)]) -> u64 {
        hash_directory(&TempDirectory::new(files).0).unwrap()
    }

    /// The loader reads a linked folder, so the hash has to read it too rather than
    /// fail on it
    #[cfg(unix)]
    #[test]
    fn content_hash_follows_linked_folders() {
        let target = TempDirectory::new(&[("a.json", "{}\n")]);
        let root = TempDirectory::new(&[("other.json", "{}\n")]);
        std::os::unix::fs::symlink(&target.0, root.0.join("spells")).unwrap();
        assert_eq!(
            hash_directory(&root.0).unwrap(),
            hash(&[("other.json", "{}\n"), ("spells/a.json", "{}\n")])
        );
    }

    #[test]
    fn overlays_change_the_hash_and_a_lone_root_keeps_its_own() {
        let root = TempDirectory::new(&[("spells/a.json", "{}\n")]);
        let overlay = TempDirectory::new(&[("spells/b.json", "{}\n")]);
        let alone = hash_directory(&root.0).unwrap();
        assert_eq!(hash_directories(&[&root.0]).unwrap(), alone);
        assert_ne!(hash_directories(&[&root.0, &overlay.0]).unwrap(), alone);
    }

    #[test]
    fn content_hash_changes_with_the_content() {
        let original = hash(&[("spells/a.json", "{}\n"), ("spells/a.lua", "x")]);
        assert_ne!(
            original,
            hash(&[("spells/a.json", "{ }\n"), ("spells/a.lua", "x")])
        );
        assert_ne!(
            original,
            hash(&[("spells/b.json", "{}\n"), ("spells/a.lua", "x")])
        );
        assert_ne!(original, hash(&[("spells/a.json", "{}\n")]));
    }

    #[test]
    fn content_hash_ignores_line_endings_and_editor_files() {
        assert_eq!(
            hash(&[("spells/a.json", "{\n}\n")]),
            hash(&[
                ("spells/a.json", "{\r\n}\r\n"),
                (".schemas/spell.json", "{}")
            ])
        );
    }
}
