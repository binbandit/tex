//! Workspace tools for Tex. The caller checks approval before invoking a tool.
//! Direct file operations use directory descriptors. Shell commands are unsandboxed.

mod files;
mod shell;

pub use files::allowed as allowed_component;

use std::path::Path;

use anyhow::{Result, bail, ensure};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

const MAX_OUTPUT: usize = 64 * 1024;
const TRUNCATED: &str = "\n[output truncated]";

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    Shell,
}

#[derive(Debug)]
pub struct Outcome {
    pub output: String,
    /// A command can exit unsuccessfully and still return useful output.
    pub failed: bool,
    pub change: Option<Change>,
}

#[derive(Debug)]
pub struct Change {
    pub path: String,
    pub before: Option<String>,
    pub after: String,
}

fn bounded(mut output: String, truncated: bool) -> String {
    if truncated || output.len() > MAX_OUTPUT {
        output.truncate(output.floor_char_boundary(MAX_OUTPUT - TRUNCATED.len()));
        output.push_str(TRUNCATED);
    }
    output
}

impl Outcome {
    fn text(output: String) -> Self {
        Self {
            output,
            failed: false,
            change: None,
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListFiles {
    /// Relative directory, defaults to the workspace root.
    path: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadFile {
    path: String,
    /// First line to return, counting from 1.
    start_line: Option<usize>,
    /// Last line to return, inclusive.
    end_line: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Search {
    query: String,
    /// Relative file or directory, defaults to the workspace root.
    path: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditFile {
    path: String,
    old_text: String,
    new_text: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WriteFile {
    path: String,
    content: String,
    /// Required to overwrite an existing file. Must match its entire current contents.
    expected_content: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Shell {
    command: String,
    /// Timeout in seconds, from 1 to 120. Defaults to 30.
    timeout_secs: Option<u64>,
}

fn definition<T: JsonSchema>(name: &str, description: &str) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": name,
            "description": description,
            "parameters": T::json_schema(&mut Default::default())
        }
    })
}

pub fn definitions() -> Vec<Value> {
    vec![
        definition::<ListFiles>(
            "list_files",
            "Recursively list workspace paths, skipping symlinks, secrets, .git and common build and dependency directories.",
        ),
        definition::<ReadFile>(
            "read_file",
            "Read a relative UTF-8 file up to 1 MiB. Use line ranges for output over 64 KiB.",
        ),
        definition::<Search>(
            "search",
            "Find lines containing a case-sensitive literal query in workspace text files. Returns path:line:text.",
        ),
        definition::<EditFile>(
            "edit_file",
            "Replace one exact, nonempty, unique old_text with new_text in a relative UTF-8 file. Include enough context to make the match unique.",
        ),
        definition::<WriteFile>(
            "write_file",
            "Create a relative UTF-8 file up to 1 MiB and missing parent directories. To replace a file, supply expected_content.",
        ),
        definition::<Shell>(
            "shell",
            "Run an approved, unsandboxed /bin/sh command in the workspace with a minimal environment. Returns exit status and bounded stdout and stderr.",
        ),
    ]
}

pub fn access(name: &str) -> Result<Access> {
    match name {
        "list_files" | "read_file" | "search" => Ok(Access::Read),
        "edit_file" | "write_file" => Ok(Access::Write),
        "shell" => Ok(Access::Shell),
        _ => bail!("unknown tool"),
    }
}

fn check_cancelled(cancel: &CancellationToken) -> Result<()> {
    ensure!(!cancel.is_cancelled(), "tool cancelled");
    Ok(())
}

pub async fn execute(
    root: &Path,
    name: &str,
    args: Value,
    cancel: CancellationToken,
) -> Result<Outcome> {
    check_cancelled(&cancel)?;
    ensure!(args.is_object(), "tool arguments must be an object");
    if name == "shell" {
        return shell::run(root, serde_json::from_value(args)?, cancel).await;
    }

    let root = root.to_owned();
    let name = name.to_owned();
    // Dropping a future does not stop a running blocking task.
    let cancel = cancel.child_token();
    let _guard = cancel.clone().drop_guard();
    tokio::task::spawn_blocking(move || {
        check_cancelled(&cancel)?;
        let workspace = files::Workspace::open(&root, &cancel)?;
        match name.as_str() {
            "list_files" => workspace.list(serde_json::from_value(args)?),
            "read_file" => workspace.read(serde_json::from_value(args)?),
            "search" => workspace.search(serde_json::from_value(args)?),
            "edit_file" => workspace.edit(serde_json::from_value(args)?),
            "write_file" => workspace.write(serde_json::from_value(args)?),
            _ => bail!("unknown tool"),
        }
    })
    .await?
}

/// Undo a reviewed direct change only while the file still matches `change.after`.
/// The caller supplies a trusted change from an earlier outcome.
pub fn revert(root: &Path, change: &Change) -> Result<()> {
    files::Workspace::open(root, &CancellationToken::new())?.revert(change)
}
