use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use spice_edge::{Event, Hub};
use tex_protocol::{Event as AgentEvent, Request};
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    agents::{Agent, Installation},
    db::{
        Db, Entry, Item, Mode, Permission, Preference, Preferences, ReviewFile, Status, Task, now,
    },
    gateway::{Configure, Gateway},
    plugins, secrets, workspace,
};

mod delegation;
pub use delegation::Role;
use delegation::Team;

#[derive(Deserialize)]
pub struct Prompt {
    #[serde(default)]
    pub team: Vec<Role>,
    #[serde(default)]
    pub plugins: Vec<plugins::Selection>,
    pub agent: Agent,
    pub gateway: String,
    pub id: String,
    pub root: String,
    pub text: String,
    pub files: Vec<String>,
    pub model: String,
    pub mode: Mode,
    pub permission: Permission,
}

#[derive(Serialize, Clone)]
pub struct Activity {
    pub handoff: bool,
    pub worker: Option<String>,
    pub name: String,
    pub args: Value,
    pub approval: Option<String>,
}

#[derive(Serialize, Default, Clone)]
pub struct Live {
    pub worker: Option<String>,
    pub stream: String,
    pub text: String,
    pub activity: Option<Activity>,
}

struct Run {
    root: PathBuf,
    cancel: CancellationToken,
    answers: VecDeque<(Activity, oneshot::Sender<bool>)>,
    live: Live,
}

struct State {
    db: Db,

    runs: HashMap<String, Run>,
}

#[derive(Serialize)]
pub struct Detail {
    entries: Vec<Entry>,
    changes: Vec<Value>,
    live: Option<Live>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    plugins: Vec<plugins::Plugin>,
    preferences: Preferences,
    tasks: Vec<Task>,
    review_counts: BTreeMap<String, i64>,
    preview: Option<Preview>,
    detail: Option<Detail>,
    gateways: Vec<Gateway>,
    agents: Vec<Installation>,
    branch: Option<String>,
}

#[derive(Serialize)]
struct Preview {
    id: String,
    activity: Option<Activity>,
    pending: usize,
    branch: Option<String>,
    files: Vec<ReviewFile>,
    latest: Option<String>,
}

#[derive(Serialize)]
struct Changed<'a> {
    id: &'a str,
}
impl Event for Changed<'_> {
    const EDGE: &'static str = "agents";
    const NAME: &'static str = "changed";
}

#[derive(Serialize)]
struct Delta<'a> {
    id: &'a str,
    stream: &'a str,
    offset: usize,
    text: &'a str,
}
impl Event for Delta<'_> {
    const EDGE: &'static str = "agents";
    const NAME: &'static str = "delta";
}

enum Launch {
    Local(Agent, Request),
    Gateway(tex_provider::Provider, tex_gateway::Turn),
}

#[derive(Clone)]
pub struct Engine {
    state: Arc<Mutex<State>>,
    hub: Arc<Hub>,
}

impl Engine {
    pub fn open(path: &Path, hub: Arc<Hub>, key: &[u8]) -> Result<Self> {
        let state = State {
            db: Db::open(path, key)?,
            runs: HashMap::new(),
        };
        Ok(Self {
            state: Arc::new(Mutex::new(state)),
            hub,
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn changed(&self, id: &str) {
        let _ = self.hub.emit(&Changed { id });
    }

    pub fn snapshot(&self, id: &str, inspect: &str) -> Result<Snapshot> {
        let state = self.lock();
        let detail = if id.is_empty() {
            None
        } else {
            Some(Detail {
                entries: state.db.entries(id)?,
                changes: state.db.diffs(id)?,
                live: state.runs.get(id).map(|r| r.live.clone()),
            })
        };
        let mut tasks = state.db.list()?;
        // CLI resume identifiers belong to the native process only.
        for task in &mut tasks {
            task.session = None;
        }
        let branch = tasks
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| workspace::branch(Path::new(&t.root)));
        // Count all reviews, but only load the requested chat's inbox preview.
        let preview = if let Some(inspected) = tasks.iter().find(|t| t.id == inspect && !t.archived)
        {
            let run = state.runs.get(inspect);
            Some(Preview {
                id: inspect.to_owned(),
                activity: run.and_then(|r| r.live.activity.clone()),
                pending: run.map_or(0, |r| r.answers.len()),
                branch: workspace::branch(Path::new(&inspected.root)),
                files: state.db.review_files(inspect)?,
                latest: state.db.last_update(inspect)?,
            })
        } else {
            None
        };
        Ok(Snapshot {
            plugins: state.db.plugins()?,
            preferences: state.db.preferences()?,
            review_counts: state.db.review_counts()?,
            preview,
            tasks,
            detail,
            branch,
            gateways: state.db.gateways()?,
            agents: Agent::installations(),
        })
    }

    pub fn install_plugin(&self, input: plugins::Install) -> Result<String> {
        let (plugin, files) = plugins::install(input)?;
        self.lock().db.install_plugin(&plugin, files)?;
        self.changed("");
        Ok(plugin.id)
    }

    pub fn preview_plugin(&self, selection: &plugins::Selection) -> Result<String> {
        plugins::document(&self.lock().db, selection)
    }

    pub fn update_plugin(&self, input: plugins::Update) -> Result<()> {
        let state = self.lock();
        let (mut plugin, _) = state.db.plugin(&input.id)?;
        if let Some(enabled) = input.enabled {
            plugin.enabled = enabled;
        }
        if let Some(team) = input.team {
            ensure!(
                team.len() <= 4 && team.iter().all(|role| role.valid_preset(&plugin)),
                "Choose valid roles for this plugin"
            );
            plugin.team = team;
        }
        state.db.update_plugin(&plugin)?;
        drop(state);
        self.changed("");
        Ok(())
    }

    pub fn remove_plugin(&self, id: &str) -> Result<()> {
        self.lock().db.remove_plugin(id)?;
        self.changed("");
        Ok(())
    }

    pub fn set_preference(&self, name: Preference, enabled: bool) -> Result<()> {
        self.lock().db.set_preference(name, enabled)?;
        self.changed("");
        Ok(())
    }

    pub fn configure(&self, config: Configure) -> Result<()> {
        let state = self.lock();
        ensure!(
            state.runs.is_empty(),
            "Finish active runs before changing gateways"
        );
        let gateways = state.db.gateways()?;
        let previous = gateways.iter().find(|g| g.id == config.id);
        let next = Gateway::configure(&config, previous)?;
        ensure!(
            !gateways
                .iter()
                .any(|g| g.id != next.id && g.url == next.url),
            "Manage the existing connection for this URL"
        );
        secrets::save(&next.id, config.key.trim())?;
        if let Err(error) = state.db.save_gateway(&next) {
            if previous.is_none() {
                let _ = secrets::forget(&next.id);
            }
            return Err(error);
        }
        drop(state);
        self.changed("");
        Ok(())
    }

    pub fn forget_gateway(&self, id: &str) -> Result<()> {
        let state = self.lock();
        ensure!(
            state.runs.is_empty(),
            "Finish active runs before removing gateways"
        );
        ensure!(
            state.db.gateways()?.iter().any(|g| g.id == id),
            "Gateway unavailable"
        );
        secrets::forget(id)?;
        state.db.delete_gateway(id)?;
        drop(state);
        self.changed("");
        Ok(())
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let state = self.lock();
        ensure!(
            !state.runs.contains_key(id),
            "Stop this task before deleting it"
        );
        state.db.delete(id)?;
        drop(state);
        self.changed(id);
        Ok(())
    }

    pub fn start(&self, prompt: Prompt) -> Result<String> {
        self.start_resolved(prompt, Agent::find, Gateway::provider)
    }

    fn start_resolved(
        &self,
        prompt: Prompt,
        find: impl Fn(Agent) -> Option<PathBuf>,
        connect: fn(&Gateway) -> Result<tex_provider::Provider>,
    ) -> Result<String> {
        let text = prompt.text.trim().to_string();
        ensure!(
            !text.is_empty() && text.len() <= 64_000,
            "Enter a prompt up to 64 KB"
        );
        ensure!(prompt.files.len() <= 6, "Attach at most six files");
        ensure!(!prompt.root.is_empty(), "Choose a workspace");
        let root = Path::new(&prompt.root)
            .canonicalize()
            .context("Workspace is unavailable")?;
        ensure!(
            root.is_dir() && root.parent().is_some(),
            "Choose a project directory"
        );
        let mut state = self.lock();
        ensure!(
            !state
                .runs
                .values()
                .any(|run| root.starts_with(&run.root) || run.root.starts_with(&root)),
            "Another agent is working in this directory"
        );
        ensure!(
            prompt.model.len() <= 180
                && !prompt.model.starts_with('-')
                && !prompt.model.contains(char::is_whitespace),
            "Invalid model ID"
        );
        let mut files = Vec::new();
        for file in &prompt.files {
            let file = Path::new(file)
                .canonicalize()
                .context("Attached file unavailable")?;
            ensure!(
                file.is_file() && file.starts_with(&root),
                "Select files inside this project"
            );
            files.push(file.strip_prefix(&root)?.to_string_lossy().into_owned());
        }
        let mut task = if prompt.id.is_empty() {
            Task {
                agent: prompt.agent,
                gateway: (prompt.agent == Agent::Gateway).then(|| prompt.gateway.clone()),
                session: None,
                id: Uuid::new_v4().to_string(),
                title: text
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(80)
                    .collect(),
                root: root.to_string_lossy().into_owned(),
                status: Status::Running,
                failure_seen: false,
                mode: prompt.mode,
                permission: prompt.permission,
                model: prompt.model.clone(),
                updated: now(),
                archived: false,
                input_tokens: 0,
                output_tokens: 0,
            }
        } else {
            let task = state.db.task(&prompt.id)?;
            ensure!(
                Path::new(&task.root) == root && !task.archived,
                "Restore the task in its original workspace"
            );
            ensure!(
                task.agent == prompt.agent,
                "Start a new task to switch agents"
            );
            ensure!(
                prompt.agent != Agent::Gateway || task.model == prompt.model,
                "Start a new gateway task to change models"
            );
            task
        };
        task.model = prompt.model;
        task.permission = prompt.permission;
        task.mode = prompt.mode;
        task.status = Status::Running;
        task.failure_seen = false;
        task.updated = now();
        let id = task.id.clone();
        let context = plugins::ContextFiles::resolve(
            &state.db,
            &task.root,
            &prompt.plugins,
            Some(&text),
            task.agent != Agent::Gateway,
        )?;
        if context.read_only {
            task.permission = Permission::Read;
        }
        let mode = match (task.mode, task.permission) {
            (Mode::Chat, _) | (_, Permission::Read) => tex_protocol::Mode::ReadOnly,
            (_, Permission::Edits) => tex_protocol::Mode::Edits,
            _ => tex_protocol::Mode::Agent,
        };
        let mut message = text.clone();
        if !files.is_empty() {
            message.push_str(&format!(
                "\n\nUse these project files as context: {}",
                serde_json::to_string(&files)?
            ));
        }
        if task.mode == Mode::Build {
            message.push_str("\n\nImplement the requested changes and verify them with the project's checks. Report what passed and any unresolved problems.");
        }
        if task.mode == Mode::Chat {
            message.push_str("\n\nAnswer in read-only mode. Do not modify the workspace.");
        }
        message.push_str(&context.text);
        let mut team = Team::prepare(&task, prompt.team, &state.db, &find, connect)?;
        team.files = context.files;
        let launch = if task.agent == Agent::Gateway {
            let gateway = state
                .db
                .gateways()?
                .into_iter()
                .find(|g| g.id == prompt.gateway)
                .context("Gateway unavailable")?;
            ensure!(
                task.gateway.as_ref() == Some(&gateway.id) && prompt.gateway == gateway.id,
                "Gateway changed. Start a new task to use this destination."
            );
            ensure!(
                gateway.models.contains(&task.model),
                "Choose a configured gateway model"
            );
            Launch::Gateway(
                connect(&gateway)?,
                tex_gateway::Turn {
                    cwd: root.clone(),
                    text: message,
                    mode,
                    model: task.model.clone(),
                    history: state.db.history(&task.id)?,
                },
            )
        } else {
            Launch::Local(
                task.agent,
                Request {
                    executable: find(task.agent)
                        .context("Install this agent and sign in through its CLI first")?,
                    cwd: root.clone(),
                    text: message,
                    mode,
                    resume: task.session.clone(),
                    model: (!task.model.is_empty()).then(|| task.model.clone()),
                },
            )
        };
        let saved = if context.labels.is_empty() {
            text
        } else {
            format!("{}\n{}", context.labels.join(" "), text)
        };
        state.db.begin_turn(&task, saved, files)?;
        let cancel = CancellationToken::new();
        state.runs.insert(
            id.clone(),
            Run {
                root,
                cancel: cancel.clone(),
                answers: VecDeque::new(),
                live: Live {
                    stream: Uuid::new_v4().to_string(),
                    ..Live::default()
                },
            },
        );
        drop(state);
        self.changed(&id);
        let engine = self.clone();
        tokio::spawn(async move {
            let result = engine.drive(&task, launch, team, cancel).await;
            if engine.finish(&task.id, result).is_err() {
                eprintln!("Could not persist run outcome");
            }
        });
        Ok(id)
    }

    async fn drive(
        &self,
        task: &Task,
        launch: Launch,
        team: Team,
        cancel: CancellationToken,
    ) -> Result<()> {
        let capture = || {
            let root = PathBuf::from(&task.root);
            tokio::task::spawn_blocking(move || workspace::Snapshot::capture(&root))
        };
        let before = if task.permission == Permission::Read || task.mode == Mode::Chat {
            None
        } else {
            Some(capture().await?)
        };
        let result = self.execute(&task.id, launch, team, &cancel).await;
        match before {
            Some(Ok(before)) => match capture().await? {
                Ok(after) => {
                    for change in before.changes(after, Path::new(&task.root)) {
                        self.lock().db.record(&task.id, change)?;
                    }
                }
                Err(e) => self.receive(&task.id, AgentEvent::Notice(e.to_string()))?,
            },
            Some(Err(e)) => self.receive(&task.id, AgentEvent::Notice(e.to_string()))?,
            None => (),
        }
        result
    }

    pub fn interrupt(&self, id: &str) -> Result<()> {
        self.lock()
            .runs
            .get(id)
            .context("Task is no longer running")?
            .cancel
            .cancel();
        Ok(())
    }

    pub fn respond(&self, id: &str, approval: &str, allow: bool) -> Result<()> {
        let mut state = self.lock();
        let run = state
            .runs
            .get_mut(id)
            .context("Task is no longer running")?;
        ensure!(
            !run.cancel.is_cancelled()
                && run
                    .live
                    .activity
                    .as_ref()
                    .and_then(|a| a.approval.as_deref())
                    == Some(approval),
            "Request expired"
        );
        let (_, answer) = run
            .answers
            .pop_front()
            .context("Request already answered")?;
        run.answers.retain(|(_, reply)| !reply.is_closed());
        run.live.activity = run.answers.front().map(|(a, _)| a.clone());
        let pending = run.live.activity.is_some();
        let mut task = state.db.task(id)?;
        task.status = if pending {
            Status::Approval
        } else {
            Status::Running
        };
        state.db.save(&task)?;
        let delivered = answer.send(allow).is_ok();
        drop(state);
        self.changed(id);
        ensure!(delivered, "Request expired");
        Ok(())
    }

    pub fn acknowledge_failure(&self, id: &str, updated: u64) -> Result<()> {
        let state = self.lock();
        let mut task = state.db.task(id)?;
        ensure!(
            task.status == Status::Failed && task.updated == updated,
            "Run has changed"
        );
        task.failure_seen = true;
        state.db.save(&task)?;
        drop(state);
        self.changed(id);
        Ok(())
    }

    pub fn update(&self, id: &str, title: String, archived: bool) -> Result<()> {
        let state = self.lock();
        ensure!(!state.runs.contains_key(id), "Stop the task first");
        let mut task = state.db.task(id)?;
        ensure!(!title.trim().is_empty(), "Enter a title");
        task.title = title.trim().chars().take(120).collect();
        task.archived = archived;
        state.db.save(&task)?;
        drop(state);
        self.changed(id);
        Ok(())
    }

    pub fn review(&self, id: &str, path: &str, revert: bool) -> Result<()> {
        let state = self.lock();
        let task = state.db.task(id)?;
        let root = Path::new(&task.root);
        ensure!(
            !state
                .runs
                .values()
                .any(|run| root.starts_with(&run.root) || run.root.starts_with(root)),
            "Wait for the run to finish before reviewing"
        );
        state.db.review(&task, path, revert)?;
        drop(state);
        self.changed(id);
        Ok(())
    }

    fn ask(
        &self,
        id: &str,
        name: String,
        args: Value,
        answer: oneshot::Sender<bool>,
        handoff: bool,
    ) -> Result<()> {
        let mut state = self.lock();
        let State { runs, db } = &mut *state;
        let run = runs.get_mut(id).context("Task ended")?;
        ensure!(!run.cancel.is_cancelled(), "Run stopped");
        let mut task = db.task(id)?;
        task.status = Status::Approval;
        db.save(&task)?;
        run.answers.push_back((
            Activity {
                handoff,
                worker: run.live.worker.clone(),
                name,
                args,
                approval: Some(Uuid::new_v4().to_string()),
            },
            answer,
        ));
        run.live.activity = run.answers.front().map(|(a, _)| a.clone());
        drop(state);
        self.changed(id);
        Ok(())
    }

    fn receive(&self, id: &str, event: AgentEvent) -> Result<()> {
        if let AgentEvent::Approval { name, args, answer } = event {
            return self.ask(id, name, args, answer, false);
        }
        let mut state = self.lock();
        let State { runs, db } = &mut *state;
        let run = runs.get_mut(id).context("Task ended")?;
        let live = &mut run.live;
        if let AgentEvent::Delta(text) = event {
            let offset = live.text.len();
            live.text.push_str(&text);
            let _ = self.hub.emit(&Delta {
                id,
                stream: &live.stream,
                offset,
                text: &text,
            });
            return Ok(());
        }
        let mut task = db.task(id)?;
        match event {
            AgentEvent::Delta(_) | AgentEvent::Approval { .. } => unreachable!(),
            AgentEvent::Delegate { .. } => anyhow::bail!("Delegation outside a parent turn"),
            AgentEvent::Session(session) => task.session = Some(session),
            AgentEvent::Message(text) => {
                live.text.clear();
                live.stream = Uuid::new_v4().to_string();
                if !text.trim().is_empty() {
                    db.append(id, Item::Assistant { text })?;
                }
            }
            AgentEvent::Tool {
                name,
                args,
                mut output,
                failed,
            } => {
                output.truncate(output.floor_char_boundary(64 * 1024));
                db.append(
                    id,
                    Item::Tool {
                        name,
                        args,
                        output,
                        failed,
                    },
                )?;
            }
            AgentEvent::Usage { input, output } => {
                if task.agent == Agent::Codex {
                    task.input_tokens = input;
                    task.output_tokens = output;
                } else {
                    task.input_tokens = task.input_tokens.saturating_add(input);
                    task.output_tokens = task.output_tokens.saturating_add(output);
                }
            }
            AgentEvent::Notice(text) => db.append(id, Item::Notice { text })?,
        }
        db.save(&task)?;
        drop(state);
        self.changed(id);
        Ok(())
    }

    fn finish(&self, id: &str, result: Result<()>) -> Result<()> {
        let mut state = self.lock();
        let run = state.runs.remove(id).context("Missing run")?;
        let mut task = state.db.task(id)?;
        if !run.live.text.is_empty() {
            state.db.append(
                id,
                Item::Assistant {
                    text: run.live.text,
                },
            )?;
        }
        let outcome = if run.cancel.is_cancelled() {
            task.status = Status::Stopped;
            Some("Stopped by you".into())
        } else if let Err(error) = result {
            task.status = Status::Failed;
            Some(format!("{error:#}"))
        } else {
            task.status = Status::Complete;
            None
        };
        task.updated = now();
        state.db.save(&task)?;
        if let Some(text) = outcome {
            state.db.append(id, Item::Notice { text })?;
        }
        drop(state);
        self.changed(id);
        Ok(())
    }
}

#[derive(Serialize)]
struct Busy {}
impl Event for Busy {
    const EDGE: &'static str = "agents";
    const NAME: &'static str = "busy";
}

impl Engine {
    pub fn is_busy(&self) -> bool {
        !self.lock().runs.is_empty()
    }
    pub fn notify_busy(&self) {
        let _ = self.hub.emit(&Busy {});
    }
}

#[cfg(test)]
mod tests;
