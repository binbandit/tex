//! Plugins are snapshots of instruction documents, never executable extensions.
use crate::{db::Db, engine::Role};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

mod cli;
mod import;
pub use cli::run_cli;
pub use tex_gateway::PluginFiles;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Skill,
    Command,
    Agent,
    Rule,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Component {
    pub kind: Kind,
    pub name: String,
    pub description: String,
    pub path: String,
    pub read_only: bool,
}

pub struct Bundle {
    name: String,
    version: String,
    description: String,
    source: String,
    revision: Option<String>,
    components: Vec<Component>,
    files: BTreeMap<String, String>,
    unsupported: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub source: String,
    pub revision: Option<String>,
    pub components: Vec<Component>,
    pub unsupported: Vec<String>,
    pub root: String,
    pub enabled: bool,
    pub team: Vec<Role>,
}

#[derive(Deserialize)]
pub struct Install {
    pub source: String,
    pub root: String,
}

#[derive(Deserialize)]
pub struct Update {
    pub id: String,
    pub enabled: Option<bool>,
    pub team: Option<Vec<Role>>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub id: String,
    pub path: String,
}

pub fn install(input: Install) -> Result<(Plugin, BTreeMap<String, String>)> {
    let root = if input.root.is_empty() {
        String::new()
    } else {
        let p = std::path::Path::new(&input.root).canonicalize()?;
        ensure!(
            p.is_dir() && p.parent().is_some(),
            "Choose a project folder"
        );
        p.to_str().context("Invalid workspace path")?.to_owned()
    };
    let b = import::load(input.source.trim())?;
    ensure!(
        !b.components.is_empty(),
        "No supported skills, commands, rules or agents were found in this folder"
    );
    ensure!(
        !matches!(b.name.as_str(), "." | "..")
            && !b.name.contains(['/', '\\'])
            && !b.name.chars().any(char::is_control),
        "Invalid plugin name"
    );
    let mut paths = BTreeSet::new();
    ensure!(
        b.components.iter().all(|c| paths.insert(&c.path)),
        "A document cannot serve as multiple plugin component types"
    );
    Ok((
        Plugin {
            id: uuid::Uuid::new_v4().to_string(),
            name: b.name,
            version: b.version,
            description: b.description,
            source: b.source,
            revision: b.revision,
            components: b.components,
            unsupported: b.unsupported,
            root,
            enabled: true,
            team: vec![],
        },
        b.files,
    ))
}

pub fn document(db: &Db, selection: &Selection) -> Result<String> {
    let (meta, files) = db.plugin(&selection.id)?;
    ensure!(
        meta.components.iter().any(|c| c.path == selection.path),
        "Unknown plugin component"
    );
    files
        .get(&selection.path)
        .cloned()
        .context("Missing plugin document")
}

#[derive(Default)]
pub struct ContextFiles {
    pub files: PluginFiles,
    pub text: String,
    pub labels: Vec<String>,
    pub read_only: bool,
}

impl ContextFiles {
    pub fn resolve(
        db: &Db,
        root: &str,
        selected: &[Selection],
        arguments: Option<&str>,
        cli: bool,
    ) -> Result<Self> {
        ensure!(selected.len() <= 6, "Select up to six plugin components");
        let mut context = Self::default();
        let child = arguments.is_none();
        let mut shared = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let mut loaded = BTreeMap::new();
        for choice in selected {
            ensure!(
                seen.insert((&choice.id, &choice.path)),
                "Repeated plugin component"
            );
            if !loaded.contains_key(&choice.id) {
                let (plugin, files) = db.plugin(&choice.id)?;
                for (path, body) in files {
                    let key = format!("/{}/{path}", plugin.name);
                    ensure!(
                        shared.insert(key, body).is_none(),
                        "Choose only one version of a plugin"
                    );
                }
                loaded.insert(choice.id.clone(), plugin);
            }
            let p = &loaded[&choice.id];
            ensure!(
                p.enabled && (p.root.is_empty() || p.root == root),
                "Plugin is disabled or unavailable for this project"
            );
            let component = p
                .components
                .iter()
                .find(|c| c.path == choice.path)
                .context("Choose an installed plugin component")?;
            ensure!(
                child == (component.kind == Kind::Agent),
                "Plugin agents must be assigned through Subagents"
            );
            ensure!(
                !(p.name == "pstack" && component.name == "setup-pstack"),
                "Open pstack setup to configure Tex subagents"
            );
            let body = shared
                .get(&format!("/{}/{}", p.name, component.path))
                .context("Missing plugin document")?;
            let expanded;
            let body = if component.kind == Kind::Command && body.contains("$ARGUMENTS") {
                let args = arguments.unwrap_or_default();
                ensure!(
                    body.matches("$ARGUMENTS").count() * args.len() <= 96 * 1024,
                    "Command arguments too long"
                );
                expanded = body.replace("$ARGUMENTS", args);
                &expanded
            } else {
                body
            };
            context
                .labels
                .push(format!("/{}:{}", p.name, component.name));
            context.read_only |= component.read_only;
            context.text.push_str(&format!(
                "\n\nPlugin document /{}/{}:\n{}",
                p.name, component.path, body
            ));
            if p.name == "pstack" && component.name == "poteto-agent" {
                for file in [
                    "skills/poteto-mode/worker.md",
                    "skills/poteto-mode/SKILL.md",
                ] {
                    if let Some(body) = shared.get(&format!("/pstack/{file}")) {
                        context
                            .text
                            .push_str(&format!("\n\nPlugin document /pstack/{file}:\n{body}"));
                    }
                }
            }
        }
        if selected.is_empty() {
            return Ok(context);
        }
        ensure!(
            context.text.len() <= 96 * 1024,
            "Choose fewer or smaller plugin documents"
        );
        context.text.push_str("\n\nTex plugin adapter: use the selected workflows for this task within the user's permissions. The absolute plugin paths above are virtual, never OS paths. Resolve relative references against the containing document. For another skill use /PLUGIN/skills/NAME/SKILL.md. Do not search user configuration or write Cursor settings. Ask questions in chat. Use only Tex's offered roles for Task requests. Tex controls models and permissions, one sequential invocation per role. Cloud workers, automation, hooks, scripts and unlisted tools are unavailable. Explain skipped steps. ");
        if child {
            context
                .text
                .push_str("You are a delegate. Never start other agents. ");
        }
        if cli {
            context.text.push_str(r#"To read a linked document, finish with ONLY {"tex_plugin_read":{"path":"/PLUGIN/skills/NAME/SKILL.md"}} and Tex will ask permission and resume you."#);
        } else {
            context
                .text
                .push_str("Use tex_plugin_read for linked Markdown documents.");
        }
        context.files = Arc::new(shared);
        Ok(context)
    }
}
