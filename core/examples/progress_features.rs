//! Fills in the `Implementation` and `Test` columns of `docs/progress.md`.
//!
//! For every table row it snake_cases the feature name (`Reckless Attack` ->
//! `reckless_attack`), then finds the registry files and the `#[test]`/`#[rstest]`
//! functions whose name matches, and prints ready-to-paste cells. Rows that
//! already link everything are only summarized, and links pointing at files that
//! don't exist are reported.
//!
//! A `#L42` anchor pointing at a test that has merely moved is rewritten in
//! place — the link text names the test, so there's nothing to guess. Pass
//! `--check` to report those instead of fixing them.
//!
//! `cargo run -p nat20_core --example progress_features -- [filter] [--all] [--check]`

use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
};

use nat20_core::registry::registry::REGISTRY_ROOT;

/// How the existing rows link registry files, e.g.
/// `[actions/barbarian/rage.json](../assets/registries/actions/barbarian/rage.json)`.
const LINK_PREFIX: &str = "../assets/registries/";

/// Integration tests plus the `#[cfg(test)]` modules in the engine itself.
const TEST_ROOTS: [&str; 2] = ["core/tests", "core/src"];

/// What the column holding the thing being implemented is called: the class
/// tables say `Feature`, the spell table says `Name`.
const FEATURE_COLUMNS: [&str; 2] = ["Feature", "Name"];

struct RegistryFile {
    /// Path relative to the registry root, forward slashes, e.g. `actions/barbarian/rage.json`.
    relative: String,
    stem: String,
}

struct TestFunction {
    /// Path relative to the repository root, e.g. `core/tests/class_barbarian.rs`.
    relative: String,
    name: String,
    line: usize,
}

struct Link {
    text: String,
    target: String,
}

struct Row {
    heading: String,
    level: Option<String>,
    feature: String,
    /// Every markdown link in the row, so the Test column gets checked too.
    links: Vec<Link>,
    /// Which line of `progress.md` the row sits on, so an anchor can be rewritten.
    line_index: usize,
}

/// A `#L42` anchor that no longer lands on the test its link text names.
struct StaleAnchor<'a> {
    link: &'a Link,
    description: String,
    /// The target pointing at where the test actually sits, if it could be found.
    fixed_target: Option<String>,
}

/// One link to rewrite, matched as text on the row's own line.
struct Fix {
    line_index: usize,
    old: String,
    new: String,
}

impl Row {
    fn label(&self) -> String {
        match &self.level {
            Some(level) => format!("{} / {} (level {})", self.heading, self.feature, level),
            None => format!("{} / {}", self.heading, self.feature),
        }
    }
}

/// How many rows, links and anchors are in which state.
#[derive(Default)]
struct Counts {
    up_to_date: usize,
    incomplete: usize,
    unimplemented: usize,
    untested: usize,
    broken_links: usize,
    stale_anchors: usize,
}

/// What a row links, against the files and tests its feature name matches.
struct Audit<'a> {
    snake: String,
    matched_files: Vec<&'a RegistryFile>,
    missing_files: Vec<&'a RegistryFile>,
    matched_tests: Vec<&'a TestFunction>,
    test_files: Vec<&'a str>,
    missing_test_files: Vec<&'a str>,
    /// Links whose target does not exist.
    dangling: Vec<&'a Link>,
    stale: Vec<StaleAnchor<'a>>,
    /// Linked files the feature name does not match.
    unmatched: Vec<&'a str>,
}

impl<'a> Audit<'a> {
    fn new(
        row: &'a Row,
        registry_files: &'a [RegistryFile],
        test_functions: &'a [TestFunction],
        docs_dir: &Path,
    ) -> Self {
        let snake = snake_case(&row.feature);
        let matched_files: Vec<&RegistryFile> = registry_files
            .iter()
            .filter(|file| stem_matches(&file.stem, &snake))
            .collect();
        let matched_tests: Vec<&TestFunction> = test_functions
            .iter()
            .filter(|test| stem_matches(&test.name, &snake))
            .collect();

        // Link targets carry a `#L42` anchor once tests are linked per function,
        // but the row is only ever compared at file granularity.
        let linked: BTreeSet<&str> = row
            .links
            .iter()
            .map(|link| link_path(&link.target))
            .collect();

        let missing_files: Vec<&RegistryFile> = matched_files
            .iter()
            .filter(|file| !linked.contains(registry_link(file).as_str()))
            .copied()
            .collect();

        let test_files: Vec<&str> = unique_test_files(&matched_tests);
        let missing_test_files: Vec<&str> = test_files
            .iter()
            .filter(|relative| !linked.contains(repo_link(relative).as_str()))
            .copied()
            .collect();

        let expected: BTreeSet<String> = matched_files
            .iter()
            .map(|file| registry_link(file))
            .chain(test_files.iter().map(|relative| repo_link(relative)))
            .collect();
        let dangling: Vec<&Link> = row
            .links
            .iter()
            .filter(|link| !docs_dir.join(link_path(&link.target)).exists())
            .collect();

        let stale: Vec<StaleAnchor> = row
            .links
            .iter()
            .filter_map(|link| stale_anchor(link, test_functions))
            .collect();

        // A link that doesn't resolve is already reported as broken, no need to
        // also point out that it doesn't match the feature name.
        let unmatched: Vec<&str> = linked
            .iter()
            .filter(|path| {
                !expected.contains(**path)
                    && !dangling
                        .iter()
                        .any(|link| link_path(&link.target) == **path)
            })
            .copied()
            .collect();

        Self {
            snake,
            matched_files,
            missing_files,
            matched_tests,
            test_files,
            missing_test_files,
            dangling,
            stale,
            unmatched,
        }
    }

    fn implementation_lines(&self, show_all: bool, counts: &mut Counts) -> Vec<String> {
        if self.matched_files.is_empty() {
            counts.unimplemented += 1;
            let line = format!("  implementation: no registry files match `{}`", self.snake);
            return show_all.then_some(line).into_iter().collect();
        }
        if self.missing_files.is_empty() {
            counts.up_to_date += 1;
            let line = format!(
                "  implementation: up to date ({} files)",
                self.matched_files.len()
            );
            return show_all.then_some(line).into_iter().collect();
        }

        counts.incomplete += 1;
        let mut lines = vec![format!(
            "  implementation: {} file(s) not linked:",
            self.missing_files.len()
        )];
        lines.extend(
            self.missing_files
                .iter()
                .map(|file| format!("    + {}", file.relative)),
        );
        lines.push("  paste into Implementation:".to_string());
        lines.push(format!("    {}", implementation_cell(&self.matched_files)));
        lines
    }

    fn test_lines(
        &self,
        unresolved: &[&StaleAnchor],
        show_all: bool,
        counts: &mut Counts,
    ) -> Vec<String> {
        if self.matched_tests.is_empty() {
            // Only worth flagging once something is actually implemented.
            if self.matched_files.is_empty() {
                return Vec::new();
            }
            counts.untested += 1;
            return vec![format!("  tests: none match `{}`", self.snake)];
        }
        if self.missing_test_files.is_empty() && unresolved.is_empty() {
            let line = format!(
                "  tests: up to date ({} in {} file(s))",
                self.matched_tests.len(),
                self.test_files.len()
            );
            return show_all.then_some(line).into_iter().collect();
        }

        let mut lines = vec![format!(
            "  tests: {} matching, {} file(s) not linked, {} stale anchor(s):",
            self.matched_tests.len(),
            self.missing_test_files.len(),
            unresolved.len()
        )];
        lines.extend(
            self.matched_tests
                .iter()
                .map(|test| format!("    + {}::{}", test.relative, test.name)),
        );
        lines.extend(
            unresolved
                .iter()
                .map(|anchor| format!("    ! {}", anchor.description)),
        );
        lines.push("  paste into Test:".to_string());
        lines.push(format!("    {}", test_cell(&self.matched_tests)));
        lines
    }

    /// The anchors fixed, the links that lead nowhere and the ones that don't match.
    fn link_lines(&self, fixed: &[&StaleAnchor]) -> Vec<String> {
        let fixed = fixed
            .iter()
            .map(|anchor| format!("  ~ anchor fixed: {}", anchor.description));
        let dangling = self
            .dangling
            .iter()
            .map(|link| format!("  ! link target does not exist: {}", link.target));
        let unmatched = self
            .unmatched
            .iter()
            .map(|path| format!("  ? linked but not matched by `{}`: {}", self.snake, path));
        fixed.chain(dangling).chain(unmatched).collect()
    }
}

fn main() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let docs_dir = repo_root.join("docs");
    let progress_path = docs_dir.join("progress.md");

    let args: Vec<String> = env::args().skip(1).collect();
    let show_all = args.iter().any(|arg| arg == "--all");
    let check_only = args.iter().any(|arg| arg == "--check");
    let filter = args
        .iter()
        .find(|arg| !arg.starts_with("--"))
        .map(|arg| arg.to_lowercase());

    let markdown = fs::read_to_string(&progress_path)
        .unwrap_or_else(|error| panic!("failed to read {:?}: {}", progress_path, error));

    let registry_files = collect_registry_files(&REGISTRY_ROOT);
    let test_functions = collect_test_functions(&repo_root);
    println!(
        "{} registry files, {} test functions\n",
        registry_files.len(),
        test_functions.len()
    );

    let mut counts = Counts::default();
    let mut fixes: Vec<Fix> = Vec::new();

    for row in parse_rows(&markdown) {
        if let Some(filter) = &filter {
            let haystack = format!("{} {}", row.heading, row.feature).to_lowercase();
            if !haystack.contains(filter) {
                continue;
            }
        }

        let audit = Audit::new(&row, &registry_files, &test_functions, &docs_dir);
        counts.broken_links += audit.dangling.len();
        counts.stale_anchors += audit.stale.len();

        // A test that only moved is rewritten in place; one that was renamed or
        // deleted still needs a human to decide what the row should point at.
        let (fixed, unresolved): (Vec<&StaleAnchor>, Vec<&StaleAnchor>) = audit
            .stale
            .iter()
            .partition(|anchor| !check_only && anchor.fixed_target.is_some());
        for anchor in &fixed {
            let target = anchor.fixed_target.as_ref().expect("fixable anchor");
            fixes.push(Fix {
                line_index: row.line_index,
                old: format!("[{}]({})", anchor.link.text, anchor.link.target),
                new: format!("[{}]({})", anchor.link.text, target),
            });
        }

        let mut lines = audit.implementation_lines(show_all, &mut counts);
        lines.extend(audit.test_lines(&unresolved, show_all, &mut counts));
        lines.extend(audit.link_lines(&fixed));
        if !lines.is_empty() {
            println!("{}\n{}\n", row.label(), lines.join("\n"));
        }
    }

    if !fixes.is_empty() {
        // `split_inclusive` keeps the line terminators, so a CRLF file stays CRLF.
        let mut lines: Vec<String> = markdown
            .split_inclusive('\n')
            .map(|line| line.to_string())
            .collect();
        for fix in &fixes {
            lines[fix.line_index] = lines[fix.line_index].replace(&fix.old, &fix.new);
        }
        fs::write(&progress_path, lines.concat())
            .unwrap_or_else(|error| panic!("failed to write {:?}: {}", progress_path, error));
    }

    println!(
        "{} up to date, {} incomplete, {} without registry files, {} untested, {} broken link(s), {} stale anchor(s), {} fixed",
        counts.up_to_date,
        counts.incomplete,
        counts.unimplemented,
        counts.untested,
        counts.broken_links,
        counts.stale_anchors,
        fixes.len()
    );
    if !show_all {
        println!("(pass --all to also list the rows that are already complete)");
    }
    if check_only && counts.stale_anchors > 0 {
        println!("(drop --check to rewrite the anchors that point at a test that only moved)");
    }
}

fn collect_registry_files(root: &Path) -> Vec<RegistryFile> {
    let mut files = Vec::new();
    collect_registry_files_recursive(root, root, &mut files);
    files.sort_by(|a, b| a.relative.cmp(&b.relative));
    files
}

fn collect_registry_files_recursive(root: &Path, directory: &Path, files: &mut Vec<RegistryFile>) {
    let entries = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("failed to read {:?}: {}", directory, error));

    for entry in entries {
        let path = entry
            .unwrap_or_else(|error| panic!("failed to read entry in {:?}: {}", directory, error))
            .path();

        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        // Skips `.schemas` and `.luastubs`, which aren't content.
        if name.starts_with('.') {
            continue;
        }

        if path.is_dir() {
            collect_registry_files_recursive(root, &path, files);
            continue;
        }

        let extension = path.extension().and_then(|ext| ext.to_str());
        if !matches!(extension, Some("json") | Some("lua")) {
            continue;
        }

        let relative = path
            .strip_prefix(root)
            .expect("registry file outside the registry root")
            .to_string_lossy()
            .replace('\\', "/");
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default()
            .to_string();

        files.push(RegistryFile { relative, stem });
    }
}

fn collect_test_functions(repo_root: &Path) -> Vec<TestFunction> {
    let mut tests = Vec::new();

    for root in TEST_ROOTS {
        let directory = repo_root.join(root);
        let mut sources = Vec::new();
        collect_rust_sources(&directory, &mut sources);

        for source in sources {
            let relative = format!(
                "{}/{}",
                root,
                source
                    .strip_prefix(&directory)
                    .expect("source outside the test root")
                    .to_string_lossy()
                    .replace('\\', "/")
            );
            let contents = fs::read_to_string(&source)
                .unwrap_or_else(|error| panic!("failed to read {:?}: {}", source, error));
            collect_test_functions_in_source(&relative, &contents, &mut tests);
        }
    }

    tests
}

fn collect_rust_sources(directory: &Path, sources: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("failed to read {:?}: {}", directory, error));

    for entry in entries {
        let path = entry
            .unwrap_or_else(|error| panic!("failed to read entry in {:?}: {}", directory, error))
            .path();

        if path.is_dir() {
            collect_rust_sources(&path, sources);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            sources.push(path);
        }
    }
}

/// A `#[test]`/`#[rstest]` attribute followed by the next `fn`, so the `#[case(..)]`
/// lines of an rstest in between are ignored and the whole thing counts once.
fn collect_test_functions_in_source(relative: &str, contents: &str, tests: &mut Vec<TestFunction>) {
    let mut is_test = false;

    for (index, line) in contents.lines().enumerate() {
        let trimmed = line.trim_start();

        if trimmed.starts_with("#[test]") || trimmed.starts_with("#[rstest") {
            is_test = true;
            continue;
        }

        if !trimmed.starts_with('#') {
            if is_test && let Some(name) = function_name(trimmed) {
                tests.push(TestFunction {
                    relative: relative.to_string(),
                    name,
                    line: index + 1,
                });
            }
            is_test = false;
        }
    }
}

fn function_name(line: &str) -> Option<String> {
    let rest = line
        .strip_prefix("pub ")
        .unwrap_or(line)
        .strip_prefix("async ")
        .unwrap_or(line)
        .strip_prefix("fn ")?;
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

/// Checks a `file.rs#L42` link against where the test actually sits now. The link
/// text carries the name (`class_barbarian.rs::rage_blocks_spellcasting`), so a
/// test that moved can be told apart from one that was renamed or deleted — and
/// the moved one is the case the anchor can simply be pointed at the new line.
fn stale_anchor<'a>(link: &'a Link, tests: &[TestFunction]) -> Option<StaleAnchor<'a>> {
    let anchor = link.target.split_once("#L")?.1;
    let line: usize = anchor.parse().ok()?;

    let relative = link_path(&link.target).strip_prefix("../")?;
    if !relative.ends_with(".rs") {
        return None;
    }

    let at_line = tests
        .iter()
        .find(|test| test.relative == relative && test.line == line);

    let Some((_, name)) = link.text.split_once("::") else {
        // Nothing names the test, so there's nothing to look it up by either.
        return at_line.is_none().then(|| StaleAnchor {
            link,
            description: format!("{} has no test at L{}", relative, line),
            fixed_target: None,
        });
    };

    if at_line.is_some_and(|test| test.name == name) {
        return None;
    }

    Some(
        match tests
            .iter()
            .find(|test| test.relative == relative && test.name == name)
        {
            Some(test) => StaleAnchor {
                link,
                description: format!(
                    "{}::{} is at L{}, linked as L{}",
                    relative, name, test.line, line
                ),
                fixed_target: Some(format!("{}#L{}", link_path(&link.target), test.line)),
            },
            None => StaleAnchor {
                link,
                description: format!("{} has no test named {}", relative, name),
                fixed_target: None,
            },
        },
    )
}

fn unique_test_files<'a>(tests: &[&'a TestFunction]) -> Vec<&'a str> {
    let mut files: Vec<&str> = tests.iter().map(|test| test.relative.as_str()).collect();
    files.dedup();
    files
}

/// The path half of a link target, without the `#L42` anchor.
fn link_path(link: &str) -> &str {
    link.split('#').next().unwrap_or(link)
}

fn registry_link(file: &RegistryFile) -> String {
    format!("{}{}", LINK_PREFIX, file.relative)
}

fn repo_link(relative: &str) -> String {
    format!("../{}", relative)
}

fn parse_rows(markdown: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut heading = String::new();
    let mut columns: Option<Vec<String>> = None;

    for (line_index, line) in markdown.lines().enumerate() {
        let trimmed = line.trim();

        if let Some(text) = trimmed.strip_prefix('#') {
            heading = text.trim_start_matches('#').trim().to_string();
            columns = None;
            continue;
        }

        if !trimmed.starts_with('|') {
            columns = None;
            continue;
        }

        let cells: Vec<String> = split_cells(trimmed);

        // A separator row (`| --- | --- |`) sits between the header and the data.
        if cells
            .iter()
            .all(|cell| !cell.is_empty() && cell.chars().all(|c| c == '-' || c == ':'))
        {
            continue;
        }

        let Some(header) = &columns else {
            if cells
                .iter()
                .any(|cell| FEATURE_COLUMNS.contains(&cell.as_str()))
            {
                columns = Some(cells);
            }
            continue;
        };

        let cell = |name: &str| {
            header
                .iter()
                .position(|column| column == name)
                .and_then(|index| cells.get(index))
                .cloned()
                .unwrap_or_default()
        };

        let feature = FEATURE_COLUMNS
            .iter()
            .map(|column| cell(column))
            .find(|value| !value.is_empty())
            .unwrap_or_default();
        if feature.is_empty() {
            continue;
        }

        let level = Some(cell("Level")).filter(|level| !level.is_empty());
        let links = cells.iter().flat_map(|cell| markdown_links(cell)).collect();

        rows.push(Row {
            heading: heading.clone(),
            level,
            feature,
            links,
            line_index,
        });
    }

    rows
}

fn split_cells(line: &str) -> Vec<String> {
    line.trim_start_matches('|')
        .trim_end_matches('|')
        .split('|')
        .map(|cell| cell.trim().to_string())
        .collect()
}

fn markdown_links(cell: &str) -> Vec<Link> {
    let mut links = Vec::new();
    let mut rest = cell;

    while let Some(separator) = rest.find("](") {
        let (before, after) = (&rest[..separator], &rest[separator + 2..]);
        let Some(end) = after.find(')') else {
            break;
        };

        let text = before
            .rfind('[')
            .map(|start| before[start + 1..].to_string())
            .unwrap_or_default();
        links.push(Link {
            text,
            target: after[..end].to_string(),
        });
        rest = &after[end + 1..];
    }

    links
}

fn snake_case(feature: &str) -> String {
    let mut snake = String::new();
    for character in feature.chars() {
        if character.is_alphanumeric() {
            snake.extend(character.to_lowercase());
        } else if !snake.ends_with('_') {
            snake.push('_');
        }
    }
    snake.trim_matches('_').to_string()
}

/// Matches on whole `_`-separated words, so `rage` picks up `extend_rage` and
/// `brutal_strike` picks up `improved_brutal_strike`, without matching substrings
/// in the middle of a word.
fn stem_matches(stem: &str, feature: &str) -> bool {
    stem == feature
        || stem.starts_with(&format!("{}_", feature))
        || stem.ends_with(&format!("_{}", feature))
        || stem.contains(&format!("_{}_", feature))
}

fn implementation_cell(files: &[&RegistryFile]) -> String {
    files
        .iter()
        .map(|file| format!("[{}]({})", file.relative, registry_link(file)))
        .collect::<Vec<_>>()
        .join("<br>")
}

fn test_cell(tests: &[&TestFunction]) -> String {
    tests
        .iter()
        .map(|test| {
            let file_name = test.relative.rsplit('/').next().unwrap_or(&test.relative);
            format!(
                "[{}::{}]({}#L{})",
                file_name,
                test.name,
                repo_link(&test.relative),
                test.line
            )
        })
        .collect::<Vec<_>>()
        .join("<br>")
}
