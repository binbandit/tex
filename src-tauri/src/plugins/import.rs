use super::{Bundle, Component, Kind};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_FILES: usize = 1024;
const MAX_ENTRIES: usize = 10_000;
const MAX_PATH_BYTES: usize = 1024;
const MAX_PATH_DEPTH: usize = 32;
const MANIFEST_PATHS: [&str; 3] = [
    ".cursor-plugin/plugin.json",
    ".claude-plugin/plugin.json",
    "plugin.json",
];
const COMPONENT_DIRS: [(Kind, &str); 4] = [
    (Kind::Skill, "skills"),
    (Kind::Agent, "agents"),
    (Kind::Command, "commands"),
    (Kind::Rule, "rules"),
];
const ROOT_DOC_DIRS: [&str; 3] = ["references", "refs", "playbooks"];
const UNSUPPORTED: [(&str, &[&str], &[&str]); 3] = [
    (
        "MCP",
        &["mcp", "mcpServers", "mcp_servers"],
        &[".mcp.json", "mcp.json", "mcp"],
    ),
    ("Hooks", &["hooks"], &[".hooks.json", "hooks.json", "hooks"]),
    (
        "Automations",
        &["automations"],
        &[".automations.json", "automations.json", "automations"],
    ),
];

pub(super) fn load(source: &str) -> Result<Bundle> {
    if Path::new(source).is_absolute() {
        let root = local_root(source)?;
        let manifest = read_manifest(&root)?;
        let unsupported =
            unsupported_features(&manifest, |path| Ok(metadata(&root, path)?.is_some()))?;
        return read_bundle(&root, source, None, manifest, unsupported);
    }

    let github = GitHub::parse(source)?;
    let temp = tempfile::tempdir().context("Could not create a temporary Git checkout")?;
    let checkout = temp.path().join(github.repo);
    fs::create_dir(&checkout)?;
    let git = Git {
        checkout: &checkout,
        home: temp.path(),
    };
    git.run(&["init", "--quiet", "--template="])?;
    git.run(&["remote", "add", "origin", &github.remote()])?;
    git.run(&[
        "fetch",
        "--depth=1",
        "--filter=blob:none",
        "--no-tags",
        "--no-recurse-submodules",
        "origin",
        github.reference,
    ])?;

    let mut patterns: BTreeSet<_> = MANIFEST_PATHS
        .iter()
        .map(|path| github.pattern(path))
        .collect();
    git.sparse_checkout(&patterns)?;
    git.run(&["checkout", "--quiet", "--detach", "FETCH_HEAD", "--"])?;
    let manifest = match directory(&checkout, &github.folder)? {
        Some(root) => read_manifest(&root)?,
        None => Manifest::default(),
    };
    let explicit_paths = manifest.component_paths()?;

    patterns.insert(github.pattern("SKILL.md"));
    for (_, dir) in COMPONENT_DIRS {
        github.add_markdown_patterns(&mut patterns, dir);
    }
    for dir in ROOT_DOC_DIRS {
        github.add_markdown_patterns(&mut patterns, dir);
    }
    for (_, path) in explicit_paths {
        github.add_markdown_patterns(&mut patterns, &path);
        if matches!(extension(&path), Some("md" | "mdc"))
            && let Some((parent, _)) = path.rsplit_once('/')
        {
            github.add_markdown_patterns(&mut patterns, parent);
        }
    }
    git.sparse_checkout(&patterns)?;

    let root = directory(&checkout, &github.folder)?
        .with_context(|| format!("Plugin directory not found: {}", github.folder))?;
    let unsupported = unsupported_features(&manifest, |path| {
        let path = github.relative(path);
        Ok(!git
            .run(&["ls-tree", "--name-only", "HEAD", "--", &path])?
            .is_empty())
    })?;
    let revision = git.run(&["rev-parse", "--verify", "HEAD"])?;
    read_bundle(
        &root,
        source,
        Some(revision.trim().to_owned()),
        manifest,
        unsupported,
    )
}

fn local_root(source: &str) -> Result<PathBuf> {
    ensure!(
        source.len() <= MAX_PATH_BYTES
            && !source.chars().any(char::is_control)
            && !source.split('/').any(|part| matches!(part, "." | "..")),
        "Invalid local plugin path"
    );
    let path = Path::new(source);
    #[cfg(target_os = "macos")]
    let private_path = ["/tmp", "/var"].into_iter().find_map(|alias| {
        let suffix = path.strip_prefix(alias).ok()?;
        let target = Path::new("/private").join(&alias[1..]);
        (fs::canonicalize(alias).ok().as_deref() == Some(target.as_path()))
            .then(|| target.join(suffix))
    });
    #[cfg(target_os = "macos")]
    let path = private_path.as_deref().unwrap_or(path);

    let mut checked = PathBuf::new();
    for part in path.components() {
        checked.push(part);
        let meta = fs::symlink_metadata(&checked)
            .with_context(|| format!("Could not open plugin directory: {}", checked.display()))?;
        ensure!(
            meta.is_dir(),
            "Expected a real plugin directory: {}",
            checked.display()
        );
    }
    let root = checked.canonicalize()?;
    ensure!(root.parent().is_some(), "Choose a plugin folder");
    Ok(root)
}

struct GitHub<'a> {
    owner: &'a str,
    repo: &'a str,
    reference: &'a str,
    folder: String,
}

impl<'a> GitHub<'a> {
    fn parse(source: &'a str) -> Result<Self> {
        let path = source
            .strip_prefix("https://github.com/")
            .context("Use an absolute plugin folder or a public https://github.com URL")?;
        ensure!(
            path.len() <= MAX_PATH_BYTES,
            "GitHub plugin URL is too long"
        );
        let path = path.strip_suffix('/').unwrap_or(path);
        let mut parts = path.split('/');
        let owner = parts.next().unwrap_or_default();
        let repo = parts.next().context("Missing GitHub repository")?;
        let repo = repo.strip_suffix(".git").unwrap_or(repo);
        ensure!(
            owner.len() <= 39
                && owner.starts_with(|c: char| c.is_ascii_alphanumeric())
                && owner.ends_with(|c: char| c.is_ascii_alphanumeric())
                && owner
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-'),
            "Invalid GitHub owner"
        );
        ensure!(
            github_segment(repo) && !matches!(repo, "." | ".."),
            "Invalid GitHub repository"
        );

        let (reference, folder) = match parts.next() {
            None => ("HEAD", String::new()),
            Some("tree") => {
                let reference = parts.next().context("Missing GitHub ref")?;
                ensure!(
                    github_segment(reference)
                        && !reference.starts_with('.')
                        && !reference.ends_with('.')
                        && !reference.ends_with(".lock")
                        && !reference.contains(".."),
                    "Invalid GitHub ref"
                );
                let folder = parts.collect::<Vec<_>>();
                ensure!(
                    folder.len() <= MAX_PATH_DEPTH
                        && folder
                            .iter()
                            .all(|part| github_segment(part) && visible(part)),
                    "Invalid GitHub plugin subfolder"
                );
                (reference, folder.join("/"))
            }
            Some(_) => bail!("Expected a GitHub repository or /tree/REF/subfolder URL"),
        };
        Ok(Self {
            owner,
            repo,
            reference,
            folder,
        })
    }

    fn remote(&self) -> String {
        format!("https://github.com/{}/{}.git", self.owner, self.repo)
    }

    fn relative(&self, path: &str) -> String {
        join(&self.folder, path)
    }

    fn pattern(&self, path: &str) -> String {
        let mut pattern = String::from("/");
        for ch in self.relative(path).chars() {
            if matches!(ch, '*' | '?' | '[' | ']' | ' ') {
                pattern.push('\\');
            }
            pattern.push(ch);
        }
        pattern
    }

    fn add_markdown_patterns(&self, patterns: &mut BTreeSet<String>, path: &str) {
        let pattern = self.pattern(path);
        patterns.insert(format!("{pattern}/**/*.md"));
        patterns.insert(format!("{pattern}/**/*.mdc"));
        if matches!(extension(path), Some("md" | "mdc")) {
            patterns.insert(pattern);
        }
    }
}

fn github_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 100
        && !segment.starts_with('-')
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

struct Git<'a> {
    checkout: &'a Path,
    home: &'a Path,
}

impl Git<'_> {
    fn run(&self, args: &[&str]) -> Result<String> {
        self.run_with_input(args, Stdio::null())
    }

    fn run_with_input(&self, args: &[&str], input: Stdio) -> Result<String> {
        let output = Command::new("/usr/bin/git")
            .current_dir(self.checkout)
            .env_clear()
            .env("HOME", self.home)
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_LFS_SKIP_SMUDGE", "1")
            .args([
                "-c",
                "credential.helper=",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "core.attributesFile=/dev/null",
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.protectHFS=true",
                "-c",
                "core.protectNTFS=true",
                "-c",
                "protocol.allow=never",
                "-c",
                "protocol.https.allow=always",
                "-c",
                "http.followRedirects=false",
                "-c",
                "submodule.recurse=false",
                "-c",
                "fetch.recurseSubmodules=false",
                "-c",
                "maintenance.auto=false",
                "-c",
                "gc.auto=0",
            ])
            .args(args)
            .stdin(input)
            .output()
            .context("Could not run /usr/bin/git")?;
        ensure!(
            output.status.success(),
            "Git {} failed: {}",
            args[0],
            String::from_utf8_lossy(&output.stderr)
                .trim()
                .chars()
                .take(500)
                .collect::<String>()
        );
        Ok(String::from_utf8(output.stdout)?)
    }

    fn sparse_checkout(&self, patterns: &BTreeSet<String>) -> Result<()> {
        let mut input = tempfile::tempfile_in(self.home)?;
        for pattern in patterns {
            writeln!(input, "{pattern}")?;
        }
        input.rewind()?;
        self.run_with_input(
            &["sparse-checkout", "set", "--no-cone", "--stdin"],
            Stdio::from(input),
        )?;
        Ok(())
    }
}

#[derive(Default, Deserialize)]
struct Manifest {
    name: Option<String>,
    version: Option<String>,
    description: Option<String>,
    #[serde(flatten)]
    fields: BTreeMap<String, serde_json::Value>,
}

impl Manifest {
    fn component_paths(&self) -> Result<Vec<(Kind, String)>> {
        let mut paths = Vec::new();
        for (kind, field) in COMPONENT_DIRS {
            let Some(value) = self.fields.get(field) else {
                continue;
            };
            let values = match value {
                serde_json::Value::Null => continue,
                serde_json::Value::Array(values) => values.as_slice(),
                value => std::slice::from_ref(value),
            };
            ensure!(
                values.len() <= MAX_FILES,
                "Too many plugin paths in {field}"
            );
            for value in values {
                let path = value
                    .as_str()
                    .with_context(|| format!("Plugin manifest {field} must contain paths"))?;
                paths.push((kind, manifest_path(path)?));
            }
        }
        Ok(paths)
    }
}

fn read_manifest(root: &Path) -> Result<Manifest> {
    for path in MANIFEST_PATHS {
        if let Some(text) = read_file(root, path)? {
            return serde_json::from_str(&text)
                .with_context(|| format!("Invalid plugin manifest: {path}"));
        }
    }
    Ok(Manifest::default())
}

fn unsupported_features(
    manifest: &Manifest,
    mut exists: impl FnMut(&str) -> Result<bool>,
) -> Result<Vec<String>> {
    let mut unsupported = Vec::new();
    for (name, fields, paths) in UNSUPPORTED {
        let mut present = fields.iter().any(|field| {
            manifest
                .fields
                .get(*field)
                .is_some_and(|value| !value.is_null() && value.as_bool() != Some(false))
        });
        for path in paths {
            if present {
                break;
            }
            present = exists(path)?;
        }
        if present {
            unsupported.push(name.to_owned());
        }
    }
    Ok(unsupported)
}

fn manifest_path(path: &str) -> Result<String> {
    let path = path
        .strip_prefix("./")
        .unwrap_or(path)
        .trim_end_matches('/');
    ensure!(
        !path.is_empty()
            && path.len() <= MAX_PATH_BYTES
            && path.split('/').count() <= MAX_PATH_DEPTH
            && path.split('/').all(visible),
        "Invalid plugin component path: {path}"
    );
    Ok(path.to_owned())
}

fn visible(name: &str) -> bool {
    if name.is_empty()
        || name.starts_with('.')
        || name.contains(['\\', ':'])
        || name.chars().any(char::is_control)
    {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    !lower.split(['.', '-', '_', ' ']).any(|part| {
        matches!(
            part,
            "secret"
                | "secrets"
                | "credential"
                | "credentials"
                | "pem"
                | "p12"
                | "keychain"
                | "keychain-db"
        )
    }) && !matches!(
        lower.split('.').next().unwrap_or_default(),
        "id_rsa" | "id_ed25519" | "id_ecdsa" | "id_dsa" | "private_key" | "private-key"
    )
}

fn join(parent: &str, child: &str) -> String {
    if parent.is_empty() {
        child.to_owned()
    } else {
        format!("{parent}/{child}")
    }
}

// A missing parent is normal for optional paths. The content read itself uses
// the workspace's no-follow reader, including when a file changes after this check.
fn metadata(root: &Path, relative: &str) -> Result<Option<fs::Metadata>> {
    let mut path = root.to_path_buf();
    let mut parts = relative.split('/').peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(err) => {
                return Err(err)
                    .with_context(|| format!("Could not inspect plugin path: {relative}"));
            }
        };
        ensure!(!meta.is_symlink(), "Plugin path is a symlink: {relative}");
        if parts.peek().is_none() {
            return Ok(Some(meta));
        }
        ensure!(
            meta.is_dir(),
            "Plugin path has a non-directory parent: {relative}"
        );
    }
    Ok(None)
}

fn directory(root: &Path, relative: &str) -> Result<Option<PathBuf>> {
    let Some(meta) = metadata(root, relative)? else {
        return Ok(None);
    };
    ensure!(meta.is_dir(), "Expected a plugin directory: {relative}");
    Ok(Some(root.join(relative)))
}

fn read_file(root: &Path, relative: &str) -> Result<Option<String>> {
    let Some(meta) = metadata(root, relative)? else {
        return Ok(None);
    };
    ensure!(
        meta.is_file() && meta.len() <= MAX_FILE_BYTES,
        "Expected a plugin text file of at most 1 MiB: {relative}"
    );
    crate::workspace::read_plugin_file(root, relative)
        .with_context(|| format!("Could not read plugin file: {relative}"))
}

fn extension(path: &str) -> Option<&str> {
    Path::new(path).extension()?.to_str()
}

#[derive(Default)]
struct Contents {
    entries: usize,
    bytes: usize,
    components: BTreeSet<(Kind, String)>,
    files: BTreeMap<String, String>,
}

impl Contents {
    fn entries(&mut self, root: &Path, dir: &str) -> Result<Vec<(String, fs::FileType)>> {
        let Some(path) = directory(root, dir)? else {
            return Ok(Vec::new());
        };
        let mut entries = Vec::new();
        for entry in
            fs::read_dir(path).with_context(|| format!("Could not list plugin directory: {dir}"))?
        {
            self.entries += 1;
            ensure!(
                self.entries <= MAX_ENTRIES,
                "Plugin has too many directory entries"
            );
            let entry = entry?;
            let name = entry.file_name();
            if let Some(name) = name.to_str().filter(|name| visible(name)) {
                let relative = join(dir, name);
                ensure!(
                    relative.len() <= MAX_PATH_BYTES
                        && relative.split('/').count() <= MAX_PATH_DEPTH,
                    "Plugin path is too long: {relative}"
                );
                entries.push((relative, entry.file_type()?));
            }
        }
        Ok(entries)
    }

    fn add_component(&mut self, root: &Path, kind: Kind, path: String) -> Result<()> {
        if self.components.contains(&(kind, path.clone())) {
            return Ok(());
        }
        if self.add_file(root, &path)? {
            ensure!(
                self.components.len() < MAX_FILES,
                "Plugin has too many components"
            );
            self.components.insert((kind, path));
        }
        Ok(())
    }

    fn add_file(&mut self, root: &Path, path: &str) -> Result<bool> {
        if self.files.contains_key(path) {
            return Ok(true);
        }
        let Some(text) = read_file(root, path)? else {
            return Ok(false);
        };
        self.bytes += text.len();
        ensure!(
            self.bytes <= MAX_BYTES && self.files.len() < MAX_FILES,
            "Plugin text exceeds the import size or file count limit"
        );
        self.files.insert(path.to_owned(), text);
        Ok(true)
    }

    fn scan_components(&mut self, root: &Path, kind: Kind, dir: &str) -> Result<()> {
        for (path, ty) in self.entries(root, dir)? {
            if kind == Kind::Skill {
                if ty.is_dir() || ty.is_symlink() {
                    self.add_component(root, kind, join(&path, "SKILL.md"))?;
                }
            } else if extension(&path) == Some(if kind == Kind::Rule { "mdc" } else { "md" })
                && !ty.is_dir()
            {
                self.add_component(root, kind, path)?;
            }
        }
        Ok(())
    }

    fn scan_docs(&mut self, root: &Path, dir: &str) -> Result<()> {
        for (path, ty) in self.entries(root, dir)? {
            if ty.is_dir() {
                self.scan_docs(root, &path)?;
            } else if ty.is_file() && extension(&path) == Some("md") {
                self.add_file(root, &path)?;
            }
        }
        Ok(())
    }
}

fn read_bundle(
    root: &Path,
    source: &str,
    revision: Option<String>,
    manifest: Manifest,
    unsupported: Vec<String>,
) -> Result<Bundle> {
    let mut contents = Contents::default();
    contents.add_component(root, Kind::Skill, "SKILL.md".to_owned())?;
    for (kind, dir) in COMPONENT_DIRS {
        contents.scan_components(root, kind, dir)?;
    }
    for (kind, path) in manifest.component_paths()? {
        let meta = metadata(root, &path)?
            .with_context(|| format!("Plugin manifest path not found: {path}"))?;
        if meta.is_dir() {
            if kind == Kind::Skill {
                contents.add_component(root, kind, join(&path, "SKILL.md"))?;
            }
            contents.scan_components(root, kind, &path)?;
        } else {
            ensure!(
                extension(&path) == Some("md")
                    || kind == Kind::Rule && extension(&path) == Some("mdc"),
                "Expected a Markdown component: {path}"
            );
            contents.add_component(root, kind, path)?;
        }
    }

    let mut dirs = BTreeSet::new();
    for (_, path) in &contents.components {
        if let Some((dir, _)) = path.rsplit_once('/') {
            dirs.insert(dir.to_owned());
        } else {
            dirs.extend(ROOT_DOC_DIRS.map(str::to_owned));
        }
    }
    // A parent component directory already includes its descendants.
    for dir in &dirs {
        if !dir
            .match_indices('/')
            .any(|(end, _)| dirs.contains(&dir[..end]))
        {
            contents.scan_docs(root, dir)?;
        }
    }

    let components: Vec<_> = contents
        .components
        .into_iter()
        .map(|(kind, path)| component(kind, path.clone(), &contents.files[&path]))
        .collect();
    let fallback_name = root
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("plugin");
    let name = manifest
        .name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| fallback_name.to_owned());
    Ok(Bundle {
        name,
        version: manifest.version.unwrap_or_else(|| "0.0.0".to_owned()),
        description: manifest.description.unwrap_or_default(),
        source: source.to_owned(),
        revision,
        components,
        files: contents.files,
        unsupported,
    })
}

fn component(kind: Kind, path: String, text: &str) -> Component {
    let path_buf = Path::new(&path);
    let stem = path_buf
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(&path);
    let fallback_name = if kind == Kind::Skill && stem == "SKILL" {
        path_buf
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .unwrap_or(stem)
    } else {
        stem
    };
    let mut name = fallback_name.to_owned();
    let mut description = String::new();
    let mut read_only = false;
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    if lines.next() == Some("---") {
        let mut header = Vec::new();
        for line in lines.by_ref() {
            if line == "---" || line == "..." {
                let mut header = header.into_iter().peekable();
                while let Some(line) = header.next() {
                    let line: &str = line;
                    if line.starts_with(char::is_whitespace) {
                        continue;
                    }
                    let Some((key, value)) = line.split_once(':') else {
                        continue;
                    };
                    let value = value.trim();
                    match key.trim_end() {
                        "name" => {
                            let value = scalar(value);
                            if !value.is_empty() {
                                name = value;
                            }
                        }
                        "description" => {
                            if matches!(value, "|" | "|-" | "|+" | ">" | ">-" | ">+") {
                                let mut block = Vec::new();
                                while header
                                    .peek()
                                    .is_some_and(|line| line.starts_with(char::is_whitespace))
                                {
                                    block.push(header.next().unwrap().trim());
                                }
                                description =
                                    block.join(if value.starts_with('|') { "\n" } else { " " });
                            } else {
                                description = scalar(value);
                            }
                        }
                        "readonly" | "read-only" | "read_only" | "readOnly" => {
                            read_only = scalar(value).eq_ignore_ascii_case("true");
                        }
                        _ => {}
                    }
                }
                break;
            }
            header.push(line);
        }
    }
    Component {
        kind,
        name,
        description,
        path,
        read_only,
    }
}

fn scalar(value: &str) -> String {
    if let Some(value) = value
        .strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
    {
        return value.replace("''", "'");
    }
    if let Some(value) = value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
    {
        return serde_json::from_str(&format!("\"{value}\"")).unwrap_or_else(|_| value.to_owned());
    }
    value
        .split_once(" #")
        .map_or(value, |(value, _)| value)
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, relative: &str, text: &str) -> Result<()> {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, text)?;
        Ok(())
    }

    #[test]
    fn imports_defaults_explicit_paths_and_only_scoped_markdown() -> Result<()> {
        let fixture = tempfile::tempdir()?;
        let root = fixture.path();
        let skill = "---\r\nname: 'worker'\r\ndescription: >-\r\n  Works with\r\n  references.\r\nreadonly: true\r\n---\r\n[Worker](refs/worker.md)\r\n";
        for (path, text) in [
            ("plugin.json", r#"{"name":"fallback"}"#),
            (".claude-plugin/plugin.json", r#"{"name":"claude"}"#),
            (
                ".cursor-plugin/plugin.json",
                r#"{"name":"cursor","version":"1.2.3","description":"Example","skills":["./custom/odd.md","./custom-bundle/"],"agents":"extra/agent.md","mcpServers":{},"hooks":"hooks.json"}"#,
            ),
            ("SKILL.md", "Root"),
            ("skills/worker/SKILL.md", skill),
            ("skills/worker/refs/worker.md", "Reference"),
            ("skills/worker/playbooks/setup.md", "Playbook"),
            ("skills/worker/refs/secrets.md", "private"),
            ("skills/worker/.hidden/notes.md", "private"),
            ("skills/worker/run.sh", "#!/bin/sh"),
            ("agents/default.md", "Default"),
            ("commands/go.md", "Command"),
            ("commands/playbooks/quick.md", "Playbook"),
            ("rules/check.mdc", "Rule"),
            ("extra/agent.md", "---\nreadOnly: true\n---\nAgent"),
            ("custom/odd.md", "Manifest skill"),
            ("custom-bundle/SKILL.md", "Skill directory"),
            ("custom-bundle/nested/SKILL.md", "Nested skill"),
            ("references/root.md", "Root reference"),
            ("automations/config.json", "{}"),
            ("docs/ignored.md", "Unrelated"),
            ("README.md", "Unrelated"),
        ] {
            write(root, path, text)?;
        }

        let source = root.to_str().unwrap();
        let bundle = load(source)?;
        assert_eq!(bundle.name, "cursor");
        assert_eq!(bundle.version, "1.2.3");
        assert_eq!(bundle.description, "Example");
        assert_eq!(bundle.source, source);
        assert_eq!(bundle.revision, None);
        assert_eq!(
            bundle
                .components
                .iter()
                .filter(|c| c.kind == Kind::Skill)
                .count(),
            5
        );
        assert_eq!(
            bundle
                .components
                .iter()
                .filter(|c| c.kind == Kind::Agent)
                .count(),
            2
        );
        assert_eq!(
            bundle
                .components
                .iter()
                .filter(|c| c.kind == Kind::Command)
                .count(),
            1
        );
        assert_eq!(
            bundle
                .components
                .iter()
                .filter(|c| c.kind == Kind::Rule)
                .count(),
            1
        );
        let worker = bundle
            .components
            .iter()
            .find(|c| c.path == "skills/worker/SKILL.md")
            .unwrap();
        assert_eq!(
            (&*worker.name, &*worker.description, worker.read_only),
            ("worker", "Works with references.", true)
        );
        assert_eq!(bundle.files["skills/worker/SKILL.md"], skill);
        assert_eq!(bundle.files["skills/worker/refs/worker.md"], "Reference");
        assert_eq!(bundle.files["skills/worker/playbooks/setup.md"], "Playbook");
        assert_eq!(bundle.files["references/root.md"], "Root reference");
        assert_eq!(bundle.unsupported, ["MCP", "Hooks", "Automations"]);
        for excluded in [
            "skills/worker/refs/secrets.md",
            "skills/worker/.hidden/notes.md",
            "skills/worker/run.sh",
            "docs/ignored.md",
            "README.md",
        ] {
            assert!(!bundle.files.contains_key(excluded), "{excluded}");
        }

        fs::remove_file(root.join(MANIFEST_PATHS[0]))?;
        assert_eq!(load(source)?.name, "claude");
        fs::remove_file(root.join(MANIFEST_PATHS[1]))?;
        assert_eq!(load(source)?.name, "fallback");
        Ok(())
    }

    #[test]
    fn rejects_unsafe_sources_and_manifest_paths() -> Result<()> {
        for source in [
            "./plugin",
            "/",
            "http://github.com/owner/repo",
            "https://github.com.evil.test/owner/repo",
            "https://x@github.com/owner/repo",
            "https://github.com/owner/repo?ref=main",
            "https://github.com/-owner/repo",
            "https://github.com/owner/-repo",
            "https://github.com/owner/..",
            "https://github.com/owner/repo/tree/-main/path",
            "https://github.com/owner/repo/tree/main:other/path",
            "https://github.com/owner/repo/tree/main/a/../b",
            "https://github.com/owner/repo/tree/main/a/%2e%2e/b",
            "https://github.com/owner/repo/tree/main/a//b",
            "https://github.com/owner/repo/tree/main/.git",
        ] {
            assert!(load(source).is_err(), "{source}");
        }
        let github = GitHub::parse("https://github.com/owner/repo/tree/main/nested/plugin/")?;
        assert_eq!(github.remote(), "https://github.com/owner/repo.git");
        assert_eq!(github.reference, "main");
        assert_eq!(github.folder, "nested/plugin");

        let fixture = tempfile::tempdir()?;
        for path in [
            "../escape.md",
            "/outside.md",
            "./a/../x.md",
            ".hidden/x.md",
            "credentials.md",
            "a\\b.md",
        ] {
            write(
                fixture.path(),
                "plugin.json",
                &serde_json::json!({"skills": path}).to_string(),
            )?;
            let error = load(fixture.path().to_str().unwrap()).err().unwrap();
            assert!(
                error.to_string().contains("Invalid plugin component path"),
                "{path}: {error}"
            );
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_roots_components_and_explicit_parents() -> Result<()> {
        use std::os::unix::fs::symlink;

        let fixture = tempfile::tempdir()?;
        let root = fixture.path().join("plugin");
        let outside = fixture.path().join("outside");
        write(&root, "SKILL.md", "Root")?;
        write(&outside, "nested/worker.md", "Outside")?;
        symlink(&outside, fixture.path().join("alias"))?;
        assert!(load(fixture.path().join("alias/nested").to_str().unwrap()).is_err());
        symlink(&root, fixture.path().join("plugin-alias"))?;
        assert!(load(fixture.path().join("plugin-alias").to_str().unwrap()).is_err());

        symlink(outside.join("nested/worker.md"), root.join("worker.md"))?;
        symlink(outside.join("nested"), root.join("linked"))?;
        let source = root.to_str().unwrap();
        assert!(!load(source)?.files.contains_key("worker.md"));
        for path in ["worker.md", "linked/worker.md"] {
            write(
                &root,
                "plugin.json",
                &serde_json::json!({"agents": path}).to_string(),
            )?;
            let error = load(source).err().unwrap();
            assert!(error.to_string().contains("symlink"), "{path}: {error}");
        }
        Ok(())
    }

    #[test]
    fn rejects_oversized_markdown() -> Result<()> {
        let fixture = tempfile::tempdir()?;
        let path = fixture.path().join("SKILL.md");
        fs::File::create(path)?.set_len(MAX_FILE_BYTES + 1)?;
        let error = load(fixture.path().to_str().unwrap()).err().unwrap();
        assert!(error.to_string().contains("at most 1 MiB"));
        Ok(())
    }

    #[test]
    fn sparse_checkout_selects_nested_markdown_and_literal_paths() -> Result<()> {
        let fixture = tempfile::tempdir()?;
        let origin = fixture.path().join("origin");
        fs::create_dir(&origin)?;
        let server = Git {
            checkout: &origin,
            home: fixture.path(),
        };
        server.run(&["init", "--quiet", "--template="])?;
        server.run(&["config", "uploadpack.allowFilter", "true"])?;
        server.run(&["config", "uploadpack.allowAnySHA1InWant", "true"])?;
        for path in [
            "nested/plugin/plugin.json",
            "nested/plugin/skills/custom/SKILL.md",
            "nested/plugin/skills/custom/refs/worker.md",
            "nested/plugin/skills/custom/run.sh",
            "nested/plugin/alt [one]/custom.md",
            "nested/plugin/alt x/custom.md",
            "other/skills/custom/SKILL.md",
        ] {
            write(&origin, path, "test")?;
        }
        server.run(&["add", "."])?;
        server.run(&[
            "-c",
            "user.name=Tex test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--quiet",
            "-m",
            "Fixture",
        ])?;
        let checkout = fixture.path().join("checkout");
        fs::create_dir(&checkout)?;
        let git = Git {
            checkout: &checkout,
            home: fixture.path(),
        };
        git.run(&["init", "--quiet", "--template="])?;
        git.run(&["config", "protocol.file.allow", "always"])?;
        git.run(&["remote", "add", "origin", origin.to_str().unwrap()])?;
        git.run(&[
            "fetch",
            "--depth=1",
            "--filter=blob:none",
            "--no-tags",
            "--no-recurse-submodules",
            "origin",
            "HEAD",
        ])?;
        let github = GitHub::parse("https://github.com/owner/repo/tree/main/nested/plugin")?;
        let mut patterns = BTreeSet::from([github.pattern("plugin.json")]);
        git.sparse_checkout(&patterns)?;
        git.run(&["checkout", "--quiet", "--detach", "FETCH_HEAD", "--"])?;
        assert_eq!(
            git.run(&["rev-parse", "--is-shallow-repository"])?.trim(),
            "true"
        );
        assert!(checkout.join("nested/plugin/plugin.json").is_file());
        assert!(!checkout.join("nested/plugin/skills").exists());
        github.add_markdown_patterns(&mut patterns, "skills");
        github.add_markdown_patterns(&mut patterns, "alt [one]");
        git.sparse_checkout(&patterns)?;
        assert!(
            checkout
                .join("nested/plugin/skills/custom/SKILL.md")
                .is_file()
        );
        assert!(
            checkout
                .join("nested/plugin/skills/custom/refs/worker.md")
                .is_file()
        );
        assert!(checkout.join("nested/plugin/alt [one]/custom.md").is_file());
        assert!(!checkout.join("nested/plugin/skills/custom/run.sh").exists());
        assert!(!checkout.join("nested/plugin/alt x").exists());
        assert!(!checkout.join("other").exists());
        Ok(())
    }

    fn assert_pstack(bundle: Bundle) {
        assert_eq!(bundle.name, "pstack");
        assert_eq!(
            bundle
                .components
                .iter()
                .filter(|c| c.kind == Kind::Skill)
                .count(),
            60
        );
        assert_eq!(
            bundle
                .components
                .iter()
                .filter(|c| c.kind == Kind::Agent)
                .count(),
            2
        );
        assert!(bundle.files.contains_key("skills/poteto-mode/worker.md"));
        assert!(bundle.unsupported.iter().any(|item| item == "Automations"));
    }

    #[test]
    #[ignore = "requires the local TEX_PSTACK_FIXTURE checkout"]
    fn imports_pstack_fixture() -> Result<()> {
        let source = std::env::var("TEX_PSTACK_FIXTURE")?;
        assert_pstack(load(&source)?);
        Ok(())
    }

    #[test]
    #[ignore = "contacts public GitHub"]
    fn imports_public_github_plugin() -> Result<()> {
        let bundle = load("https://github.com/cursor/plugins/tree/main/pstack")?;
        assert_eq!(bundle.name, "pstack");
        assert!(bundle.components.iter().any(|c| c.kind == Kind::Skill));
        assert!(bundle.files.contains_key("skills/poteto-mode/worker.md"));
        assert_eq!(bundle.revision.unwrap().len(), 40);
        Ok(())
    }
}
