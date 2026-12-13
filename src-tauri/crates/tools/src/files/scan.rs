use std::fs::File;

use anyhow::{Result, ensure};
use rustix::fs::{Dir, FileType};
use tokio_util::sync::CancellationToken;

use super::{
    MAX_DEPTH, MAX_PATH, Workspace, allowed, file_type, open_dir, open_file, read_text,
    read_with_budget, relative,
};
use crate::{ListFiles, MAX_OUTPUT, Outcome, Search, bounded, check_cancelled};

const MAX_ENTRIES: usize = 10_000;
const MAX_SEARCH_BYTES: u64 = 32 * 1024 * 1024;

impl Workspace<'_> {
    pub(crate) fn list(&self, args: ListFiles) -> Result<Outcome> {
        self.scan(args.path.as_deref(), None)
    }

    pub(crate) fn search(&self, args: Search) -> Result<Outcome> {
        ensure!(
            !args.query.is_empty()
                && args.query.len() <= 1024
                && !args.query.contains(['\n', '\r', '\0']),
            "expected a single-line query of 1 to 1024 bytes"
        );
        self.scan(args.path.as_deref(), Some(&args.query))
    }

    fn scan(&self, path: Option<&str>, query: Option<&str>) -> Result<Outcome> {
        let path = relative(path.unwrap_or("."))?;
        let mut scan = Scan {
            query,
            cancel: self.cancel,
            entries: MAX_ENTRIES,
            bytes: MAX_SEARCH_BYTES,
            output: String::new(),
            truncated: false,
        };

        if let Some(query) = query
            && !path.is_empty()
        {
            let (dir, name) = self.parent(&path, false)?;
            if file_type(&dir, name)? != FileType::Directory {
                let text = read_text(&open_file(&dir, name)?)?;
                scan.matches(&path, &text, query);
                return Ok(scan.finish());
            }
        }

        let depth = path.split('/').filter(|name| !name.is_empty()).count();
        scan.walk(&self.directory(&path, false)?, &path, depth)?;
        Ok(scan.finish())
    }
}

struct Scan<'a> {
    query: Option<&'a str>,
    cancel: &'a CancellationToken,
    entries: usize,
    bytes: u64,
    output: String,
    truncated: bool,
}

impl Scan<'_> {
    fn finish(self) -> Outcome {
        Outcome::text(bounded(self.output, self.truncated || self.bytes == 0))
    }

    fn walk(&mut self, dir: &File, prefix: &str, depth: usize) -> Result<()> {
        if depth == MAX_DEPTH {
            self.truncated = true;
            return Ok(());
        }
        // Count even ignored entries before collecting names for deterministic output.
        let mut names = Vec::new();
        for entry in Dir::read_from(dir)? {
            check_cancelled(self.cancel)?;
            if self.entries == 0 {
                self.truncated = true;
                break;
            }
            self.entries -= 1;
            let entry = entry?;
            if let Ok(name) = entry.file_name().to_str()
                && allowed(name)
            {
                names.push(name.to_owned());
            }
        }

        names.sort_unstable();
        for name in names {
            check_cancelled(self.cancel)?;
            if self.output.len() > MAX_OUTPUT || self.bytes == 0 {
                break;
            }
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            if path.len() > MAX_PATH {
                self.truncated = true;
                continue;
            }
            match file_type(dir, &name) {
                Ok(FileType::Directory) => {
                    if matches!(
                        name.as_str(),
                        "node_modules"
                            | "target"
                            | "dist"
                            | "build"
                            | ".next"
                            | ".venv"
                            | "venv"
                            | "__pycache__"
                            | ".cache"
                            | "vendor"
                    ) {
                        continue;
                    }
                    if self.query.is_none() {
                        self.output.push_str(&path);
                        self.output.push_str("/\n");
                    }
                    if let Ok(child) = open_dir(dir, &name) {
                        self.walk(&child, &path, depth + 1)?;
                    }
                }
                Ok(FileType::RegularFile) => {
                    if let Some(query) = self.query {
                        if let Ok(file) = open_file(dir, &name)
                            && let Ok(text) = read_with_budget(&file, &mut self.bytes)
                        {
                            self.matches(&path, &text, query);
                        }
                    } else {
                        self.output.push_str(&path);
                        self.output.push('\n');
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn matches(&mut self, path: &str, text: &str, query: &str) {
        for (index, line) in text.lines().enumerate() {
            if let Some(pos) = line.find(query) {
                let start = line.ceil_char_boundary(pos.saturating_sub(256));
                let end = line.floor_char_boundary(pos + query.len() + 512);
                self.output.push_str(&format!("{path}:{}:", index + 1));
                if start > 0 {
                    self.output.push_str("...");
                }
                self.output.push_str(&line[start..end]);
                if end < line.len() {
                    self.output.push_str("...");
                }
                self.output.push('\n');
                if self.output.len() > MAX_OUTPUT {
                    break;
                }
            }
        }
    }
}
