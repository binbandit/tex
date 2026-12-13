mod scan;
mod update;

use std::fs::File;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use rustix::fs::{self, AtFlags, FileType, Mode, OFlags};
use rustix::io::Errno;
use tokio_util::sync::CancellationToken;

use crate::{Outcome, ReadFile, bounded, check_cancelled};

const MAX_FILE: usize = 1024 * 1024;
const MAX_PATH: usize = 4096;
const MAX_DEPTH: usize = 32;

pub fn allowed(name: &str) -> bool {
    if name.is_empty()
        || matches!(name, "." | "..")
        || name.contains(['/', '\\', ':'])
        || name.contains(char::is_control)
    {
        return false;
    }

    let lower = name.to_lowercase();
    let name = lower.as_str();
    !matches!(
        name,
        ".git"
            | ".ssh"
            | ".gnupg"
            | ".aws"
            | ".azure"
            | ".kube"
            | ".docker"
            | "gcloud"
            | ".netrc"
            | "_netrc"
            | ".npmrc"
            | ".yarnrc.yml"
            | ".pypirc"
            | ".git-credentials"
            | ".gitconfig"
            | ".pgpass"
            | ".htpasswd"
            | "auth.json"
            | "hosts.yml"
            | ".bash_history"
            | ".zsh_history"
    ) && ![
        ".env",
        ".dev.vars",
        ".tex-tmp-",
        "id_rsa",
        "id_dsa",
        "id_ed25519",
        "id_ecdsa",
        "service-account",
        "service_account",
        "client_secret",
        ".terraform.tfstate",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
        && !matches!(
            name.trim_start_matches('.').split('.').next(),
            Some("env" | "secret" | "secrets" | "credentials" | "token" | "tokens")
        )
        && ![
            ".env",
            ".pem",
            ".key",
            ".p12",
            ".pfx",
            ".jks",
            ".keystore",
            ".tfstate",
            ".tfstate.backup",
            ".secrets",
            ".kdbx",
        ]
        .iter()
        .any(|suffix| name.ends_with(suffix))
}

// Validate every component before creating even the first missing directory.
fn relative(input: &str) -> Result<String> {
    ensure!(
        !input.is_empty() && input.len() <= MAX_PATH && !input.starts_with('/'),
        "expected a relative workspace path up to {MAX_PATH} bytes"
    );
    let mut parts = Vec::new();
    for name in input.split('/') {
        if matches!(name, "" | ".") {
            continue;
        }
        ensure!(allowed(name), "restricted or invalid workspace path");
        parts.push(name);
    }
    ensure!(parts.len() <= MAX_DEPTH, "workspace path too deep");
    Ok(parts.join("/"))
}

fn file_path(input: &str) -> Result<String> {
    let path = relative(input)?;
    ensure!(
        !path.is_empty() && !input.ends_with('/') && !input.ends_with("/."),
        "expected a file path"
    );
    Ok(path)
}

fn dir_flags() -> OFlags {
    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW
}

fn open_dir(parent: &File, name: &str) -> rustix::io::Result<File> {
    fs::openat(parent, name, dir_flags(), Mode::empty()).map(File::from)
}

fn file_type(parent: &File, name: &str) -> rustix::io::Result<FileType> {
    let info = fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
    let kind = FileType::from_raw_mode(info.st_mode);
    if kind == FileType::RegularFile && info.st_nlink != 1 {
        return Ok(FileType::Unknown);
    }
    Ok(kind)
}

fn open_file(parent: &File, name: &str) -> Result<File> {
    ensure!(
        file_type(parent, name)? == FileType::RegularFile,
        "expected a regular file"
    );
    let flags =
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY;
    let file = File::from(fs::openat(parent, name, flags, Mode::empty())?);
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.nlink() == 1,
        "expected a regular file without hard links"
    );
    Ok(file)
}

fn read_text(file: &File) -> Result<String> {
    read_with_budget(file, &mut (MAX_FILE as u64 + 1))
}

fn read_with_budget(file: &File, remaining: &mut u64) -> Result<String> {
    ensure!(
        file.metadata()?.len() <= MAX_FILE as u64,
        "file exceeds 1 MiB"
    );
    let limit = (MAX_FILE as u64 + 1).min(*remaining);
    let mut reader = file.take(limit);
    let mut bytes = Vec::new();
    let result = reader.read_to_end(&mut bytes);
    *remaining -= limit - reader.limit();
    result?;
    ensure!(reader.limit() > 0, "file exceeds read limit");
    let text = String::from_utf8(bytes).context("expected a UTF-8 text file")?;
    check_text(&text)?;
    Ok(text)
}

fn check_text(text: &str) -> Result<()> {
    ensure!(text.len() <= MAX_FILE, "file exceeds 1 MiB");
    ensure!(!text.contains('\0'), "binary files are unsupported");
    Ok(())
}

pub(super) struct Workspace<'a> {
    root: File,
    cancel: &'a CancellationToken,
}

impl<'a> Workspace<'a> {
    pub(super) fn open(root: &Path, cancel: &'a CancellationToken) -> Result<Self> {
        let root = fs::open(root, dir_flags(), Mode::empty())
            .context("cannot open workspace directory")?;
        Ok(Self {
            root: root.into(),
            cancel,
        })
    }

    // Only pass a single validated component to each no-follow syscall. A
    // symlink swapped in after validation cannot redirect the next lookup.
    fn directory(&self, path: &str, create: bool) -> Result<File> {
        let mut dir = self.root.try_clone()?;
        for name in path.split('/').filter(|s| !s.is_empty()) {
            check_cancelled(self.cancel)?;
            dir = match open_dir(&dir, name) {
                Err(Errno::NOENT) if create => {
                    match fs::mkdirat(&dir, name, Mode::from_raw_mode(0o755)) {
                        Ok(()) | Err(Errno::EXIST) => {}
                        Err(error) => return Err(error.into()),
                    }
                    open_dir(&dir, name)?
                }
                result => result?,
            };
        }
        Ok(dir)
    }

    fn parent<'p>(&self, path: &'p str, create: bool) -> Result<(File, &'p str)> {
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        Ok((self.directory(dir, create)?, name))
    }

    pub(super) fn read(&self, args: ReadFile) -> Result<Outcome> {
        let path = file_path(&args.path)?;
        let start = args.start_line.unwrap_or(1);
        let end = args.end_line.unwrap_or(usize::MAX);
        ensure!(start > 0 && end >= start, "invalid inclusive line range");
        let (dir, name) = self.parent(&path, false)?;
        let text = read_text(&open_file(&dir, name)?)?;
        let lines = text
            .split_inclusive('\n')
            .skip(start - 1)
            .take(end - start + 1);
        Ok(Outcome::text(bounded(lines.collect(), false)))
    }
}
