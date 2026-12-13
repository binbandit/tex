use anyhow::{Context, Result, bail, ensure};
use rustix::fs::{self, AtFlags, Mode, OFlags};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{Read, Write},
    path::{Component, Path},
    time::SystemTime,
};
use uuid::Uuid;

const MAX_FILE: u64 = 1024 * 1024;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_FILES: usize = 20_000;

pub struct Change {
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

pub fn branch(root: &Path) -> Option<String> {
    let (dir, name) = parent(root, ".git/HEAD").ok()?;
    let head = read(&dir, name).ok()??;
    let head = head.trim();
    if let Some(branch) = head.strip_prefix("ref: refs/heads/") {
        return (!branch.contains(char::is_whitespace) && branch.len() <= 1024)
            .then(|| branch.to_string());
    }
    (matches!(head.len(), 40 | 64) && head.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| head[..8].to_owned())
}

fn visible(name: &str) -> bool {
    tex_tools::allowed_component(name)
        && !matches!(
            name.to_ascii_lowercase().as_str(),
            "node_modules" | "target" | "dist" | "build" | "vendor" | "coverage" | ".ds_store"
        )
}

fn project_walk(root: &Path) -> ignore::WalkBuilder {
    let mut builder = ignore::WalkBuilder::new(root);
    builder
        .hidden(false)
        .follow_links(false)
        .require_git(false)
        .filter_entry(|entry| entry.depth() == 0 || visible(&entry.file_name().to_string_lossy()));
    builder
}

#[derive(serde::Serialize)]
pub struct ProjectFiles {
    paths: Vec<String>,
    truncated: bool,
}

// Return relative names only. Opening Files never snapshots project contents.
pub fn project_files(root: &Path) -> Result<ProjectFiles> {
    ensure!(root.is_absolute(), "Choose a project directory");
    let root = root.canonicalize().context("Project unavailable")?;
    ensure!(
        root.is_dir() && root.parent().is_some(),
        "Choose a project directory"
    );
    let mut paths = Vec::new();
    let mut bytes = 0;
    let mut truncated = false;
    for (index, entry) in project_walk(&root)
        .sort_by_file_name(|a, b| a.cmp(b))
        .build()
        .enumerate()
    {
        if index >= MAX_FILES {
            truncated = true;
            break;
        }
        let entry = entry.context("Could not list this project")?;
        if !entry.file_type().is_some_and(|file| file.is_file()) {
            continue;
        }
        if let Some(path) = entry.path().strip_prefix(&root)?.to_str() {
            bytes += path.len();
            if bytes > 512 * 1024 {
                truncated = true;
                break;
            }
            paths.push(path.to_owned());
        }
    }
    Ok(ProjectFiles { paths, truncated })
}

// Resolve each parent through an open directory handle. Never follow a path
// the external agent may have replaced with a symlink during the run.
fn parent<'a>(root: &Path, path: &'a str) -> Result<(File, &'a std::ffi::OsStr)> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut dir = File::from(fs::open(root, flags, Mode::empty())?);
    let mut parts = Path::new(path).components().peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            bail!("Invalid project path")
        };
        if parts.peek().is_none() {
            return Ok((dir, name));
        }
        dir = fs::openat(&dir, name, flags, Mode::empty())?.into();
    }
    bail!("Missing project path")
}

fn read(dir: &File, name: &std::ffi::OsStr) -> Result<Option<String>> {
    let file = match fs::openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        fd => File::from(fd?),
    };
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= MAX_FILE,
        "Not a small text file"
    );
    let mut text = String::new();
    file.take(MAX_FILE + 1).read_to_string(&mut text)?;
    ensure!(
        text.len() <= MAX_FILE as usize && !text.contains('\0'),
        "Not a small text file"
    );
    Ok(Some(text))
}

pub fn read_plugin_file(root: &Path, relative: &str) -> Result<Option<String>> {
    let (dir, name) = parent(root, relative)?;
    read(&dir, name)
}

pub fn revert(root: &Path, change: &Change) -> Result<()> {
    let (dir, name) = parent(root, &change.path)?;
    ensure!(
        read(&dir, name)? == change.after,
        "File changed since this run. Your current version was left in place."
    );
    if let Some(text) = &change.before {
        let tmp = format!(".tex-{}", Uuid::new_v4());
        let mode = fs::statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW)
            .map(|st| Mode::from_raw_mode(st.st_mode) & Mode::from_raw_mode(0o777))
            .unwrap_or(Mode::RUSR | Mode::WUSR);
        let mut file = File::from(fs::openat(
            &dir,
            &tmp,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
            mode,
        )?);
        let result = (|| -> Result<()> {
            file.write_all(text.as_bytes())?;
            ensure!(
                read(&dir, name)? == change.after,
                "File changed while restoring"
            );
            fs::renameat(&dir, &tmp, &dir, name)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::unlinkat(&dir, &tmp, AtFlags::empty());
        }
        result
    } else {
        fs::unlinkat(&dir, name, AtFlags::empty())?;
        Ok(())
    }
}

pub struct Snapshot {
    started: SystemTime,
    files: BTreeMap<String, Option<String>>,
}

impl Snapshot {
    pub fn capture(root: &Path) -> Result<Self> {
        let mut snapshot = Self {
            started: SystemTime::now(),
            files: BTreeMap::new(),
        };
        let mut bytes = 0;
        let walk = project_walk(root).build();
        for entry in walk {
            let entry = entry.context("Could not scan this project")?;
            if entry.depth() == 0 || entry.file_type().is_some_and(|ft| ft.is_dir()) {
                continue;
            }
            let Some(path) = entry.path().strip_prefix(root)?.to_str() else {
                continue;
            };
            let text = if entry.file_type().is_some_and(|ft| ft.is_file()) {
                let (dir, name) = parent(root, path)?;
                read(&dir, name).ok().flatten()
            } else {
                None
            };
            bytes += text.as_ref().map(String::len).unwrap_or(0);
            ensure!(
                bytes <= MAX_BYTES && snapshot.files.len() < MAX_FILES,
                "Change review skipped. Workspace exceeds 64 MiB of text or 20,000 files."
            );
            snapshot.files.insert(path.into(), text);
        }
        Ok(snapshot)
    }

    pub fn changes(mut self, mut end: Self, root: &Path) -> Vec<Change> {
        let paths: BTreeSet<String> = self.files.keys().chain(end.files.keys()).cloned().collect();
        paths
            .into_iter()
            .filter_map(|path| {
                let before = self.files.remove(&path);
                let after = end.files.remove(&path);
                // A change to ignore rules may expose an existing file. Only
                // offer deletion for files known to be born during this run.
                if before.is_none()
                    && !root
                        .join(&path)
                        .symlink_metadata()
                        .and_then(|meta| meta.created())
                        .is_ok_and(|created| created >= self.started)
                {
                    return None;
                }
                // None inside Some marks an excluded binary, link or unreadable file.
                if before == after
                    || matches!(before, Some(None))
                    || matches!(after, Some(None))
                    || (after.is_none() && root.join(&path).symlink_metadata().is_ok())
                {
                    return None;
                }
                Some(Change {
                    path,
                    before: before.flatten(),
                    after: after.flatten(),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn context_lists_only_visible_project_files() -> Result<()> {
        let project = tempfile::tempdir()?;
        let root = project.path();
        fs::create_dir_all(root.join(".agents/skills/test"))?;
        fs::write(root.join(".agents/skills/test/SKILL.md"), "example")?;
        fs::write(root.join(".gitignore"), "ignored.txt\n")?;
        fs::write(root.join("ignored.txt"), "private")?;
        fs::write(root.join(".env.local"), "private")?;
        fs::write(root.join("notes.md"), "notes")?;
        symlink(root.join("notes.md"), root.join("linked"))?;
        let result = project_files(root)?;
        assert_eq!(
            result.paths,
            [".agents/skills/test/SKILL.md", ".gitignore", "notes.md"]
        );
        assert!(!result.truncated);
        assert!(project_files(Path::new("/")).is_err());
        Ok(())
    }

    #[test]
    fn unignoring_an_existing_file_is_not_a_revertible_creation() -> Result<()> {
        let project = tempfile::tempdir()?;
        let root = project.path();
        fs::write(root.join("notes"), "existing")?;
        fs::write(root.join(".gitignore"), "notes\n")?;
        let before = Snapshot::capture(root)?;
        fs::write(root.join(".gitignore"), "")?;
        fs::write(root.join("added"), "new")?;
        let changes = before.changes(Snapshot::capture(root)?, root);
        assert!(!changes.iter().any(|c| c.path == "notes"));
        let added = changes.iter().find(|c| c.path == "added").unwrap();
        revert(root, added)?;
        assert!(!root.join("added").exists());
        Ok(())
    }

    #[test]
    fn branch_and_revert_do_not_follow_directory_links() -> Result<()> {
        let project = tempfile::tempdir()?;
        let outside = tempfile::tempdir()?;
        fs::write(outside.path().join("HEAD"), "ref: refs/heads/private")?;
        symlink(outside.path(), project.path().join(".git"))?;
        assert!(branch(project.path()).is_none());
        let change = Change {
            path: ".git/HEAD".into(),
            before: None,
            after: Some("ref: refs/heads/private".into()),
        };
        assert!(revert(project.path(), &change).is_err());
        assert!(outside.path().join("HEAD").exists());
        Ok(())
    }
}
