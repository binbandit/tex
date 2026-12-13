mod agents;
mod db;
mod engine;
mod gateway;
mod plugins;
mod pulls;
mod secrets;
mod workspace;

use engine::{Engine, Prompt};
use serde::Deserialize;
use spice_edge::{Edge, EdgeServer, Hub, Trust};
use std::{fs, sync::Arc};
use tauri::Manager;

#[derive(Deserialize)]
struct SetPreference {
    name: db::Preference,
    enabled: bool,
}
#[derive(Deserialize)]
struct Project {
    root: std::path::PathBuf,
}

#[derive(Deserialize)]
struct TaskId {
    id: String,
}
#[derive(Deserialize)]
struct SnapshotRequest {
    id: String,
    #[serde(default)]
    inspect: String,
}
#[derive(Deserialize)]
struct AcknowledgeFailure {
    id: String,
    updated: u64,
}
#[derive(Deserialize)]
struct Answer {
    id: String,
    approval: String,
    allow: bool,
}
#[derive(Deserialize)]
struct Update {
    id: String,
    title: String,
    archived: bool,
}
#[derive(Deserialize)]
struct Review {
    id: String,
    path: String,
    revert: bool,
}

fn serve(engine: Engine) -> anyhow::Result<EdgeServer> {
    let mut server = EdgeServer::new();
    let (read, start, stop, respond, update) = (
        engine.clone(),
        engine.clone(),
        engine.clone(),
        engine.clone(),
        engine.clone(),
    );
    let configure = engine.clone();
    let forget = engine.clone();
    let delete = engine.clone();
    let preferences = engine.clone();
    let acknowledge = engine.clone();
    let install = engine.clone();
    let preview = engine.clone();
    let update_plugin = engine.clone();
    let remove_plugin = engine.clone();
    server.serve(
        Edge::new(
            "agents",
            Trust::require(
                |id| id.as_str() == "main",
                "Only the main window may control agents",
            ),
        )
        .method("branch", |p: Project, _| async move {
            Ok(workspace::branch(&p.root))
        })
        .method("projectFiles", |p: Project, _| async move {
            Ok(
                tokio::task::spawn_blocking(move || workspace::project_files(&p.root))
                    .await
                    .map_err(anyhow::Error::from)??,
            )
        })
        .method("githubOrigin", |p: Project, _| async move {
            Ok(pulls::origin(&p.root).await)
        })
        .method("pulls", |p: pulls::List, _| async move {
            Ok(pulls::list(p).await?)
        })
        .method("pullDetail", |p: pulls::Pull, _| async move {
            Ok(p.detail().await?)
        })
        .method("pullFiles", |p: pulls::Files, _| async move {
            Ok(pulls::files(p).await?)
        })
        .method("openPull", |p: pulls::Pull, _| async move {
            Ok(p.open().await?)
        })
        .method("submitPullReview", |p: pulls::Review, _| async move {
            Ok(p.submit().await?)
        })
        .method("installPlugin", move |p: plugins::Install, _| {
            let engine = install.clone();
            async move {
                Ok(
                    tokio::task::spawn_blocking(move || engine.install_plugin(p))
                        .await
                        .map_err(anyhow::Error::from)??,
                )
            }
        })
        .method("previewPlugin", move |p: plugins::Selection, _| {
            let result = preview.preview_plugin(&p);
            async move { Ok(result?) }
        })
        .method("updatePlugin", move |p: plugins::Update, _| {
            let result = update_plugin.update_plugin(p);
            async move { Ok(result?) }
        })
        .method("removePlugin", move |p: TaskId, _| {
            let result = remove_plugin.remove_plugin(&p.id);
            async move { Ok(result?) }
        })
        .method("setPreference", move |p: SetPreference, _| {
            let result = preferences.set_preference(p.name, p.enabled);
            async move { Ok(result?) }
        })
        .method("configure", move |p: gateway::Configure, _| {
            let result = configure.configure(p);
            async move { Ok(result?) }
        })
        .method("forgetGateway", move |p: TaskId, _| {
            let result = forget.forget_gateway(&p.id);
            async move { Ok(result?) }
        })
        .method("discover", |p: gateway::Configure, _| async move {
            Ok(gateway::discover(p).await?)
        })
        .method("delete", move |p: TaskId, _| {
            let result = delete.delete(&p.id);
            async move { Ok(result?) }
        })
        .method("snapshot", move |p: SnapshotRequest, _| {
            let result = read.snapshot(&p.id, &p.inspect);
            async move { Ok(result?) }
        })
        .method("send", move |p: Prompt, _| {
            let result = start.start(p);
            async move { Ok(result?) }
        })
        .method("interrupt", move |p: TaskId, _| {
            let result = stop.interrupt(&p.id);
            async move { Ok(result?) }
        })
        .method("acknowledgeFailure", move |p: AcknowledgeFailure, _| {
            let result = acknowledge.acknowledge_failure(&p.id, p.updated);
            async move { Ok(result?) }
        })
        .method("respond", move |p: Answer, _| {
            let result = respond.respond(&p.id, &p.approval, p.allow);
            async move { Ok(result?) }
        })
        .method("update", move |p: Update, _| {
            let result = update.update(&p.id, p.title, p.archived);
            async move { Ok(result?) }
        })
        .method("review", move |p: Review, _| {
            let result = engine.review(&p.id, &p.path, p.revert);
            async move { Ok(result?) }
        }),
    )?;
    Ok(server)
}

fn setup(app: &tauri::AppHandle, hub: Arc<Hub>) -> anyhow::Result<EdgeServer> {
    let mut dir = app.path().app_data_dir()?;
    if cfg!(debug_assertions) {
        dir.push("development");
    }
    fs::create_dir_all(&dir)?;
    let lock = fs::File::create(dir.join("app.lock"))?;
    lock.try_lock()
        .map_err(|_| anyhow::anyhow!("Tex is already running"))?;
    app.manage(lock);
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    let path = dir.join("history.db");
    let key = secrets::history(&path)?;
    let engine = Engine::open(&path, hub, &key)?;
    app.manage(engine.clone());
    serve(engine)
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(spice_edge_tauri::init(setup))
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let engine = window.state::<Engine>();
                if engine.is_busy() {
                    api.prevent_close();
                    engine.notify_busy();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("Tex failed to start")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = event
                && let Some(engine) = app.try_state::<Engine>()
                && engine.is_busy()
            {
                api.prevent_exit();
                engine.notify_busy();
            }
        });
}
