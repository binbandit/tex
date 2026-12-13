use std::{
    collections::BTreeMap,
    fmt::Write,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::{
    agents::Agent,
    gateway::Gateway,
    plugins::Plugin,
    workspace::{Change, revert as restore},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use similar::{ChangeTag, TextDiff};

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Agents,
    Chat,
    Build,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Permission {
    Ask,
    Edits,
    Read,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Running,
    Approval,
    Complete,
    Stopped,
    Failed,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub root: String,
    pub title: String,
    pub agent: Agent,
    pub gateway: Option<String>,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    pub mode: Mode,
    pub permission: Permission,
    pub status: Status,
    #[serde(default)]
    pub failure_seen: bool,
    pub updated: u64,
    pub archived: bool,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Deserialize, Serialize)]
pub struct Entry {
    pub time: u64,
    #[serde(flatten)]
    pub item: Item,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Item {
    User {
        text: String,
        files: Vec<String>,
    },
    Assistant {
        text: String,
    },
    Tool {
        name: String,
        args: Value,
        output: String,
        failed: bool,
    },
    Notice {
        text: String,
    },
}

#[derive(Serialize)]
pub struct ReviewFile {
    path: String,
    added: i64,
    removed: i64,
}

#[derive(Serialize)]
pub struct FileDiff {
    path: String,
    added: usize,
    removed: usize,
    patch: String,
}

fn diff(change: &Change) -> FileDiff {
    let delta = TextDiff::configure()
        .timeout(Duration::from_millis(150))
        .diff_lines(
            change.before.as_deref().unwrap_or_default(),
            change.after.as_deref().unwrap_or_default(),
        );
    let (mut added, mut removed) = (0, 0);
    for line in delta.iter_all_changes() {
        match line.tag() {
            ChangeTag::Insert => added += 1,
            ChangeTag::Delete => removed += 1,
            ChangeTag::Equal => (),
        }
    }
    let mut patch = delta.unified_diff().context_radius(3).to_string();
    if patch.len() > 128 * 1024 {
        patch.truncate(patch.floor_char_boundary(128 * 1024));
        patch.push_str("\n[Preview truncated]");
    }
    FileDiff {
        path: change.path.clone(),
        added,
        removed,
        patch,
    }
}

pub struct Db(Connection);

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(rename_all = "camelCase")]
pub enum Preference {
    WideChat,
    CompactSidebar,
    WrapCode,
    CommandEnter,
    ShowUsage,
    HighContrast,
}

pub type Preferences = BTreeMap<Preference, bool>;

impl Db {
    pub fn open(path: &Path, key: &[u8]) -> Result<Self> {
        ensure!(key.len() == 32, "Invalid history key");
        let db = Self(Connection::open(path)?);
        // SQLCipher raw key syntax. Verify the codec before the first schema write.
        let mut raw = zeroize::Zeroizing::new(String::with_capacity(67));
        raw.push_str("x'");
        for byte in key {
            write!(raw, "{byte:02x}")?;
        }
        raw.push('\'');
        db.0.pragma_update(None, "key", raw.as_str())?;
        let _: String =
            db.0.query_row("PRAGMA cipher_version", [], |row| row.get(0))
                .context("SQLCipher is required")?;
        db.0.execute_batch("PRAGMA temp_store=MEMORY; PRAGMA secure_delete=ON;")?;
        db.0.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS settings(name TEXT PRIMARY KEY,data TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS plugins(id TEXT PRIMARY KEY, data TEXT NOT NULL, files TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS tasks(id TEXT PRIMARY KEY, updated INTEGER NOT NULL, data TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS entries(seq INTEGER PRIMARY KEY, task TEXT REFERENCES tasks, data TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS timeline ON entries(task,seq);
             CREATE TABLE IF NOT EXISTS changes(task TEXT REFERENCES tasks, path TEXT, original TEXT, current TEXT,
                preview TEXT NOT NULL, PRIMARY KEY(task,path));"
        )?;
        for mut task in db.list()? {
            if matches!(task.status, Status::Running | Status::Approval) {
                task.status = Status::Stopped;
                db.append(
                    &task.id,
                    Item::Notice {
                        text: "Tex closed during this run. Send a follow-up to continue.".into(),
                    },
                )?;
                db.save(&task)?;
            }
        }
        Ok(db)
    }

    pub fn preferences(&self) -> Result<Preferences> {
        let data: Option<String> = self
            .0
            .query_row(
                "SELECT data FROM settings WHERE name='interface'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(data
            .map(|json| serde_json::from_str(&json))
            .transpose()?
            .unwrap_or_default())
    }

    pub fn set_preference(&self, name: Preference, enabled: bool) -> Result<()> {
        let mut preferences = self.preferences()?;
        preferences.insert(name, enabled);
        self.0.execute(
            "INSERT INTO settings VALUES ('interface', ?1) ON CONFLICT(name) DO UPDATE SET data=excluded.data",
            [serde_json::to_string(&preferences)?],
        )?;
        Ok(())
    }

    pub fn plugins(&self) -> Result<Vec<Plugin>> {
        let mut stmt = self.0.prepare("SELECT data FROM plugins ORDER BY rowid")?;
        stmt.query_map([], |row| row.get::<_, String>(0))?
            .map(|s| Ok(serde_json::from_str(&s?)?))
            .collect()
    }
    pub fn plugin(&self, id: &str) -> Result<(Plugin, BTreeMap<String, String>)> {
        let (data, files): (String, String) = self
            .0
            .query_row("SELECT data,files FROM plugins WHERE id=?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?
            .context("Plugin unavailable. Remove it from the draft or select it again.")?;
        Ok((serde_json::from_str(&data)?, serde_json::from_str(&files)?))
    }
    pub fn install_plugin(&self, meta: &Plugin, files: BTreeMap<String, String>) -> Result<()> {
        ensure!(
            !self.plugins()?.iter().any(|p| p.name == meta.name
                && (p.root.is_empty() || meta.root.is_empty() || p.root == meta.root)),
            "Plugin already installed. Remove it first to replace it."
        );
        self.0.execute(
            "INSERT INTO plugins VALUES (?1,?2,?3)",
            params![
                meta.id,
                serde_json::to_string(meta)?,
                serde_json::to_string(&files)?
            ],
        )?;
        Ok(())
    }
    pub fn update_plugin(&self, meta: &Plugin) -> Result<()> {
        ensure!(
            self.0.execute(
                "UPDATE plugins SET data=?2 WHERE id=?1",
                params![meta.id, serde_json::to_string(meta)?]
            )? == 1,
            "Plugin unavailable"
        );
        Ok(())
    }
    pub fn remove_plugin(&self, id: &str) -> Result<()> {
        self.0.execute("DELETE FROM plugins WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn gateways(&self) -> Result<Vec<Gateway>> {
        let mut statement = self
            .0
            .prepare("SELECT data FROM settings WHERE name LIKE 'gateway/%' ORDER BY rowid")?;
        statement
            .query_map([], |r| r.get::<_, String>(0))?
            .map(|json| Ok(serde_json::from_str(&json?)?))
            .collect()
    }

    pub fn save_gateway(&self, gateway: &Gateway) -> Result<()> {
        self.0.execute(
            "INSERT INTO settings VALUES (?1,?2) ON CONFLICT(name) DO UPDATE SET data=excluded.data",
            params![format!("gateway/{}",gateway.id), serde_json::to_string(gateway)?],
        )?;
        Ok(())
    }

    pub fn delete_gateway(&self, id: &str) -> Result<()> {
        self.0.execute(
            "DELETE FROM settings WHERE name=?1",
            [format!("gateway/{id}")],
        )?;
        Ok(())
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        tx.execute("DELETE FROM entries WHERE task=?1", [id])?;
        tx.execute("DELETE FROM changes WHERE task=?1", [id])?;
        tx.execute("DELETE FROM tasks WHERE id=?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn history(&self, id: &str) -> Result<Vec<Value>> {
        let mut messages = Vec::new();
        let mut budget = 64000;
        for entry in self.entries(id)?.into_iter().rev() {
            let (role, text) = match entry.item {
                Item::User { text, .. } => ("user", text),
                Item::Assistant { text } => ("assistant", text),
                _ => continue,
            };
            if text.len() > budget {
                break;
            }
            budget -= text.len();
            messages.push(serde_json::json!({"role":role,"content":text}));
        }
        messages.reverse();
        Ok(messages)
    }

    pub fn list(&self) -> Result<Vec<Task>> {
        let mut stmt = self
            .0
            .prepare("SELECT data FROM tasks ORDER BY updated DESC")?;
        stmt.query_map([], |row| row.get::<_, String>(0))?
            .map(|s| Ok(serde_json::from_str(&s?)?))
            .collect()
    }

    pub fn task(&self, id: &str) -> Result<Task> {
        let data: String = self
            .0
            .query_row("SELECT data FROM tasks WHERE id=?1", [id], |r| r.get(0))
            .context("Task not found")?;
        Ok(serde_json::from_str(&data)?)
    }

    pub fn save(&self, task: &Task) -> Result<()> {
        self.0.execute("INSERT INTO tasks VALUES (?1,?2,?3) ON CONFLICT(id) DO UPDATE SET updated=excluded.updated,data=excluded.data",
            params![task.id,i64::try_from(task.updated)?,serde_json::to_string(task)?])?;
        Ok(())
    }

    pub fn begin_turn(&self, task: &Task, text: String, files: Vec<String>) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        self.save(task)?;
        self.append(&task.id, Item::User { text, files })?;
        tx.commit()?;
        Ok(())
    }

    pub fn append(&self, id: &str, item: Item) -> Result<()> {
        let entry = Entry { time: now(), item };
        self.0.execute(
            "INSERT INTO entries(task,data) VALUES (?1,?2)",
            params![id, serde_json::to_string(&entry)?],
        )?;
        Ok(())
    }

    pub fn entries(&self, id: &str) -> Result<Vec<Entry>> {
        let mut stmt = self
            .0
            .prepare("SELECT data FROM entries WHERE task=?1 ORDER BY seq")?;
        stmt.query_map([id], |row| row.get::<_, String>(0))?
            .map(|s| Ok(serde_json::from_str(&s?)?))
            .collect()
    }

    pub fn diffs(&self, id: &str) -> Result<Vec<Value>> {
        let mut stmt = self
            .0
            .prepare("SELECT preview FROM changes WHERE task=?1 ORDER BY path")?;
        stmt.query_map([id], |row| row.get::<_, String>(0))?
            .map(|s| Ok(serde_json::from_str(&s?)?))
            .collect()
    }

    pub fn review_counts(&self) -> Result<BTreeMap<String, i64>> {
        let mut stmt = self
            .0
            .prepare("SELECT task, COUNT(*) FROM changes GROUP BY task")?;
        Ok(stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn review_files(&self, id: &str) -> Result<Vec<ReviewFile>> {
        let mut stmt = self.0.prepare(
            "SELECT path, json_extract(preview,'$.added'), json_extract(preview,'$.removed')
                    FROM changes WHERE task=?1 ORDER BY path LIMIT 30",
        )?;
        Ok(stmt
            .query_map([id], |row| {
                Ok(ReviewFile {
                    path: row.get(0)?,
                    added: row.get(1)?,
                    removed: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn last_update(&self, id: &str) -> Result<Option<String>> {
        let data: Option<String> = self
            .0
            .query_row(
                "SELECT data FROM entries WHERE task=?1 ORDER BY seq DESC LIMIT 1",
                [id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(data) = data else { return Ok(None) };
        let text = match serde_json::from_str::<Entry>(&data)?.item {
            Item::Assistant { text } | Item::Notice { text } => text,
            Item::Tool { name, .. } => name,
            Item::User { .. } => return Ok(None),
        };
        Ok(Some(text.chars().take(1600).collect()))
    }

    fn change(&self, id: &str, path: &str) -> Result<Option<Change>> {
        Ok(self
            .0
            .query_row(
                "SELECT original,current FROM changes WHERE task=?1 AND path=?2",
                [id, path],
                |r| {
                    Ok(Change {
                        path: path.into(),
                        before: r.get(0)?,
                        after: r.get(1)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn record(&self, id: &str, mut change: Change) -> Result<()> {
        // Start a new baseline after an external edit. Reverting must preserve it.
        if let Some(previous) = self.change(id, &change.path)?
            && change.before == previous.after
        {
            change.before = previous.before;
        }
        if change.before == change.after {
            self.0.execute(
                "DELETE FROM changes WHERE task=?1 AND path=?2",
                [id, &change.path],
            )?;
        } else {
            let preview = serde_json::to_string(&diff(&change))?;
            self.0.execute(
                "INSERT OR REPLACE INTO changes VALUES (?1,?2,?3,?4,?5)",
                params![id, change.path, change.before, change.after, preview],
            )?;
        }
        Ok(())
    }

    pub fn review(&self, task: &Task, path: &str, revert: bool) -> Result<()> {
        let id = &task.id;
        if revert {
            let change = self.change(id, path)?.context("Change no longer pending")?;
            restore(Path::new(&task.root), &change)?;
            self.append(
                id,
                Item::Notice {
                    text: format!("Reverted {path}"),
                },
            )?;
        }
        ensure!(
            self.0.execute(
                "DELETE FROM changes WHERE task=?1 AND (?2='' OR path=?2)",
                [id, path]
            )? > 0,
            "No changes to review"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rollback_journal_does_not_contain_plaintext() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db = Db::open(&tmp.path().join("history.db"), &[42; 32])?;
        db.0.execute(
            "INSERT INTO settings VALUES ('private','sensitive-setting-marker')",
            [],
        )?;
        let tx = db.0.unchecked_transaction()?;
        tx.execute("DELETE FROM settings", [])?;
        let journal = std::fs::read(tmp.path().join("history.db-journal"))?;
        assert!(!journal.is_empty());
        assert!(!String::from_utf8_lossy(&journal).contains("sensitive-setting-marker"));
        tx.rollback()?;
        Ok(())
    }
}
