use super::*;
use serde_json::json;
use std::{fs, os::unix::fs::PermissionsExt, time::Duration};
use tokio::time::{sleep, timeout};

impl Engine {
    fn start_with(&self, prompt: Prompt, executable: Option<PathBuf>) -> Result<String> {
        self.start_resolved(prompt, |_| executable.clone(), Gateway::provider)
    }
}

struct Project {
    dir: tempfile::TempDir,
    executable: PathBuf,
    root: PathBuf,
}

impl Project {
    fn new(body: &str) -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("workspace");
        fs::create_dir(&root)?;
        let executable = dir.path().join("agent");
        fs::write(
            &executable,
            format!(
                r#"#!/bin/sh
set -eu
receive() {{ IFS= read -r line; }}
send() {{ printf '%s\n' "$1"; }}
receive
{body}
"#
            ),
        )?;
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))?;
        Ok(Self {
            dir,
            root,
            executable,
        })
    }

    fn prompt(&self, agent: Agent, id: &str) -> Prompt {
        Prompt {
            team: vec![],
            plugins: vec![],
            id: id.into(),
            root: self.root.to_string_lossy().into(),
            text: "test task".into(),
            files: vec![],
            model: String::new(),
            agent,
            gateway: String::new(),
            mode: Mode::Agents,
            permission: Permission::Ask,
        }
    }

    fn engine(&self) -> Result<Engine> {
        Engine::open(
            &self.dir.path().join("testing.sqlite"),
            Arc::new(Hub::default()),
            &[42; 32],
        )
    }
}

#[test]
fn presentation_preferences_survive_restart() -> Result<()> {
    let project = Project::new("")?;
    let engine = project.engine()?;
    assert!(engine.snapshot("", "")?.preferences.is_empty());
    engine.set_preference(Preference::WideChat, true)?;
    engine.set_preference(Preference::CommandEnter, true)?;
    engine.set_preference(Preference::WideChat, false)?;
    drop(engine);
    let snapshot = serde_json::to_value(project.engine()?.snapshot("", "")?)?;
    assert_eq!(
        snapshot["preferences"],
        json!({"wideChat":false, "commandEnter":true})
    );
    Ok(())
}

async fn wait(engine: &Engine, id: &str, status: Status) -> Result<Value> {
    timeout(Duration::from_secs(5), async {
        loop {
            let task = engine.lock().db.task(id)?;
            if task.status == status {
                return Ok(serde_json::to_value(engine.snapshot(id, "")?)?);
            }
            ensure!(
                matches!(task.status, Status::Approval | Status::Running),
                "Unexpected {:?}: {}",
                task.status,
                serde_json::to_value(engine.snapshot(id, "")?)?
            );
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await?
}

#[tokio::test]
async fn approval_resume_review_and_safe_revert() -> Result<()> {
    let project = Project::new(
        r#"
send '{"id":1,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}}'
receive
case "$line" in
  *session/new*)
    send '{"id":2,"result":{"sessionId":"original"}}'
    receive
    send '{"id":20,"method":"session/request_permission","params":{"sessionId":"original","toolCall":{"title":"Edit notes"},"options":[{"kind":"allow_always","optionId":"never"},{"kind":"allow_once","optionId":"once"}]}}'
    receive
    case "$line" in *once*) ;; *) exit 1 ;; esac
    echo after > notes
    send '{"method":"session/update","params":{"sessionId":"original","update":{"sessionUpdate":"tool_call","title":"Edit notes","status":"completed","toolCallId":"1"}}}'
    ;;
  *session/load*original*)
    send '{"method":"session/update","params":{"sessionId":"original","update":{"sessionUpdate":"agent_message_chunk","content":{"text":"replayed"}}}}'
    send '{"id":2,"result":{}}'
    receive
    echo final > notes
    echo created > another
    ;;
  *) exit 1 ;;
esac
send '{"method":"session/update","params":{"sessionId":"original","update":{"sessionUpdate":"agent_message_chunk","content":{"text":"done"}}}}'
send '{"id":3,"result":{"stopReason":"end_turn"}}'
"#,
    )?;
    let notes = project.root.join("notes");
    fs::write(&notes, "my uncommitted edit\n")?;
    let engine = project.engine()?;
    let prompt = project.prompt(Agent::Gemini, "");
    let id = engine.start_with(prompt, Some(project.executable.clone()))?;
    let snapshot = wait(&engine, &id, Status::Approval).await?;
    let approval = snapshot["detail"]["live"]["activity"]["approval"]
        .as_str()
        .unwrap();
    let inbox = serde_json::to_value(engine.snapshot("", &id)?)?;
    assert!(inbox["detail"].is_null());
    assert_eq!(inbox["preview"]["activity"]["approval"], approval);
    assert_eq!(inbox["preview"]["pending"], 1);
    assert!(engine.snapshot("", "")?.preview.is_none());
    assert!(engine.respond(&id, "stale", true).is_err());
    assert!(
        engine
            .start_with(
                project.prompt(Agent::Gemini, ""),
                Some(project.executable.clone())
            )
            .is_err()
    );
    engine.respond(&id, approval, true)?;
    assert!(engine.respond(&id, approval, true).is_err());
    let completed = wait(&engine, &id, Status::Complete).await?;
    assert_eq!(completed["detail"]["changes"][0]["path"], "notes");
    assert!(completed["tasks"][0].get("session").is_none());
    drop(engine);
    let engine = project.engine()?;
    let inbox = serde_json::to_value(engine.snapshot("", &id)?)?;
    assert_eq!(inbox["reviewCounts"][&id], 1);
    assert_eq!(
        inbox["preview"]["files"],
        json!([{"path":"notes","added":1,"removed":1}])
    );
    assert!(inbox["preview"]["activity"].is_null());
    assert!(!inbox.to_string().contains("my uncommitted edit"));
    engine.update(&id, "Archived".into(), true)?;
    assert!(engine.snapshot("", &id)?.preview.is_none());
    engine.update(&id, "Restored".into(), false)?;
    engine.start_with(
        project.prompt(Agent::Gemini, &id),
        Some(project.executable.clone()),
    )?;
    let snapshot = wait(&engine, &id, Status::Complete).await?;
    assert_eq!(snapshot["detail"]["entries"].as_array().unwrap().len(), 5);
    assert!(!snapshot.to_string().contains("replayed"));
    assert_eq!(fs::read_to_string(&notes)?, "final\n");
    fs::write(&notes, "manual")?;
    assert!(engine.review(&id, "notes", true).is_err());
    assert_eq!(fs::read_to_string(&notes)?, "manual");
    fs::write(&notes, "final\n")?;
    engine.review(&id, "notes", true)?;
    assert_eq!(fs::read_to_string(&notes)?, "my uncommitted edit\n");
    engine.review(&id, "", false)?;
    assert!(engine.snapshot("", "")?.review_counts.is_empty());
    assert!(project.root.join("another").exists());
    Ok(())
}

#[tokio::test]
async fn v2_prompt_acknowledgement_does_not_end_a_turn() -> Result<()> {
    let project = Project::new(
        r#"
send '{"id":1,"result":{"protocolVersion":2}}'
receive
case "$line" in *oauth-personal*) ;; *) exit 1 ;; esac
send '{"id":4,"result":{}}'
receive
send '{"id":2,"result":{"sessionId":"s"}}'
receive
send '{"id":3,"result":{}}'
send '{"method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"text":"early"}}}}'
send '{"method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_message","content":[{"type":"text","text":"final"}]}}}'
send '{"method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"state_update","state":"idle","stopReason":"end_turn","usage":{"inputTokens":17,"outputTokens":4}}}}'
"#,
    )?;
    let engine = project.engine()?;
    let id = engine.start_with(
        project.prompt(Agent::Antigravity, ""),
        Some(project.executable.clone()),
    )?;
    let snapshot = wait(&engine, &id, Status::Complete).await?;
    assert_eq!(snapshot["detail"]["entries"][1]["text"], "final");
    assert_eq!(snapshot["tasks"][0]["inputTokens"], 17);
    Ok(())
}

#[tokio::test]
async fn inbox_approvals_stay_bound_to_their_project() -> Result<()> {
    let body = r#"
send '{"id":1,"result":{"protocolVersion":1}}'
receive
send '{"id":2,"result":{"sessionId":"s"}}'
receive
send '{"id":7,"method":"session/request_permission","params":{"sessionId":"s","toolCall":{"title":"Write notes"},"options":[{"kind":"allow_once","optionId":"allow-edit"},{"kind":"reject_once","optionId":"refuse-edit"}]}}'
receive
case "$line" in
  *allow-edit*) echo permitted > notes ;;
  *refuse-edit*|*cancelled*) ;;
  *) exit 1 ;;
esac
send '{"id":3,"result":{"stopReason":"end_turn"}}'
"#;
    let a = Project::new(body)?;
    let b = Project::new(body)?;
    let engine = a.engine()?;
    let first = engine.start_with(a.prompt(Agent::Gemini, ""), Some(a.executable.clone()))?;
    let second = engine.start_with(b.prompt(Agent::Gemini, ""), Some(b.executable.clone()))?;
    wait(&engine, &first, Status::Approval).await?;
    wait(&engine, &second, Status::Approval).await?;
    let snapshot = serde_json::to_value(engine.snapshot(&first, &second)?)?;
    let first_key = snapshot["detail"]["live"]["activity"]["approval"]
        .as_str()
        .unwrap();
    let second_key = snapshot["preview"]["activity"]["approval"]
        .as_str()
        .unwrap();
    assert_ne!(first_key, second_key);
    assert!(engine.respond(&first, second_key, true).is_err());
    engine.respond(&second, second_key, false)?;
    wait(&engine, &second, Status::Complete).await?;
    assert!(!b.root.join("notes").exists());
    assert!(!a.root.join("notes").exists());
    engine.respond(&first, first_key, true)?;
    wait(&engine, &first, Status::Complete).await?;
    assert!(a.root.join("notes").exists());
    assert_eq!(
        engine.snapshot("", "")?.review_counts,
        BTreeMap::from([(first, 1)])
    );
    Ok(())
}

#[tokio::test]
async fn cancellation_ends_a_pending_approval() -> Result<()> {
    let project = Project::new(
        r#"
send '{"id":1,"result":{"protocolVersion":1}}'
receive
send '{"id":2,"result":{"sessionId":"s"}}'
receive
send '{"id":7,"method":"session/request_permission","params":{"sessionId":"s","toolCall":{"title":"Edit"},"options":[{"kind":"allow_once","optionId":"yes"}]}}'
receive
"#,
    )?;
    let engine = project.engine()?;
    let id = engine.start_with(
        project.prompt(Agent::Gemini, ""),
        Some(project.executable.clone()),
    )?;
    let waiting = wait(&engine, &id, Status::Approval).await?;
    let key = waiting["detail"]["live"]["activity"]["approval"]
        .as_str()
        .unwrap();
    engine.interrupt(&id)?;
    assert!(engine.respond(&id, key, true).is_err());
    let snapshot = wait(&engine, &id, Status::Stopped).await?;
    assert!(snapshot["detail"]["live"].is_null());
    assert!(!engine.is_busy());
    Ok(())
}

#[tokio::test]
async fn spice_rejects_untrusted_windows_and_unknown_agents() -> Result<()> {
    let project = Project::new("")?;
    let server = crate::serve(project.engine()?)?;
    for (sender, channel, args, code) in [
        (
            "other",
            "snapshot",
            json!({"id":""}),
            "edge/untrusted-sender",
        ),
        (
            "main",
            "send",
            json!({"agent":"custom"}),
            "edge/invalid-args",
        ),
    ] {
        let frame = server
            .dispatch(
                &spice_edge::SenderId::new(sender),
                1,
                &spice_edge::method_channel("agents", channel),
                args,
            )
            .await;
        assert_eq!(serde_json::to_value(frame)?["v"]["failure"]["code"], code);
    }
    Ok(())
}

#[test]
fn encrypted_history_rejects_wrong_key_and_keeps_journal_private() -> Result<()> {
    let project = Project::new("")?;
    let dbfile = project.dir.path().join("history.db");
    let key = [17; 32];
    let db = Db::open(&dbfile, &key)?;
    let task = Task {
        id: "test".into(),
        title: "PRIVATE_PROMPT_SENTINEL".into(),
        root: "/PRIVATE_PATH_SENTINEL".into(),
        model: String::new(),
        agent: Agent::Codex,
        session: None,
        gateway: None,
        mode: Mode::Agents,
        permission: Permission::Ask,
        updated: now(),
        archived: false,
        failure_seen: false,
        input_tokens: 0,
        output_tokens: 0,
        status: Status::Complete,
    };
    db.save(&task)?;
    db.record(
        &task.id,
        workspace::Change {
            path: "secret.txt".into(),
            before: None,
            after: Some("PRIVATE_FILE_SENTINEL".into()),
        },
    )?;
    drop(db);
    let bytes = fs::read(&dbfile)?;
    assert!(!bytes.starts_with(b"SQLite format"));
    assert!(!String::from_utf8_lossy(&bytes).contains("SENTINEL"));
    assert!(Db::open(&dbfile, &[18; 32]).is_err());
    let restored = Db::open(&dbfile, &key)?;
    assert_eq!(restored.list()?[0].title, task.title);
    assert!(
        restored.diffs(&task.id)?[0]["patch"]
            .as_str()
            .unwrap()
            .contains("PRIVATE_FILE_SENTINEL")
    );
    restored.delete(&task.id)?;
    assert!(restored.list()?.is_empty());
    assert!(restored.diffs(&task.id)?.is_empty());
    Ok(())
}

#[test]
fn saved_gateways_cannot_redirect_a_conversation() -> Result<()> {
    let project = Project::new("")?;
    let engine = project.engine()?;
    let mut config = Configure {
        id: String::new(),
        url: "https://api.portkey.ai/v1/".into(),
        key: "fixture-key".into(),
        portkey: true,
        models: vec![
            "@bedrock/team-model".into(),
            "@azure/team-deployment".into(),
        ],
    };
    let first = Gateway::configure(&config, None)?;
    config.id = first.id.clone();
    assert_eq!(first, Gateway::configure(&config, Some(&first))?);
    config.url = "https://openrouter.ai/api/v1".into();
    config.portkey = false;
    assert!(Gateway::configure(&config, Some(&first)).is_err());
    config.id.clear();
    let second = Gateway::configure(&config, None)?;
    assert_ne!(first.id, second.id);
    let task = Task {
        id: "example".into(),
        root: project.root.canonicalize()?.to_string_lossy().into_owned(),
        title: "test".into(),
        agent: Agent::Gateway,
        gateway: Some(first.id.clone()),
        model: config.models[0].clone(),
        session: None,
        mode: Mode::Agents,
        permission: Permission::Ask,
        status: Status::Complete,
        updated: now(),
        archived: false,
        failure_seen: false,
        input_tokens: 0,
        output_tokens: 0,
    };
    {
        let state = engine.lock();
        state.db.save_gateway(&first)?;
        state.db.save_gateway(&second)?;
        state.db.save(&task)?;
    }
    let snapshot = serde_json::to_value(engine.snapshot(&task.id, "")?)?;
    assert_eq!(snapshot["gateways"].as_array().unwrap().len(), 2);
    assert!(!snapshot.to_string().contains("fixture-key"));
    for (id, model) in [(&second.id, &task.model), (&first.id, &config.models[1])] {
        let mut prompt = project.prompt(Agent::Gateway, &task.id);
        prompt.model = model.clone();
        prompt.gateway = id.clone();
        let error = engine.start(prompt).unwrap_err();
        assert!(error.to_string().contains("new"));
    }
    engine.lock().db.delete_gateway(&first.id)?;
    let mut prompt = project.prompt(Agent::Gateway, &task.id);
    prompt.gateway = first.id;
    prompt.model = task.model;
    assert_eq!(
        engine.start(prompt).unwrap_err().to_string(),
        "Gateway unavailable"
    );
    assert!(engine.lock().db.entries(&task.id)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn reading_a_failure_keeps_its_history_and_does_not_hide_the_next_failure() -> Result<()> {
    let p = Project::new("exit 1")?;
    let engine = p.engine()?;
    let id = engine.start_with(p.prompt(Agent::Gemini, ""), Some(p.executable.clone()))?;
    wait(&engine, &id, Status::Failed).await?;
    let updated = engine.snapshot("", "")?.tasks[0].updated;
    assert!(engine.acknowledge_failure(&id, updated - 1).is_err());
    engine.acknowledge_failure(&id, updated)?;
    drop(engine);
    let engine = p.engine()?;
    let task = engine.snapshot(&id, "")?.tasks.remove(0);
    assert!(task.failure_seen && !task.archived && task.status == Status::Failed);
    engine.start_with(p.prompt(Agent::Gemini, &id), Some(p.executable.clone()))?;
    wait(&engine, &id, Status::Failed).await?;
    assert!(!engine.snapshot("", "")?.tasks[0].failure_seen);
    Ok(())
}

const DELEGATING_PARENT: &str = r#"
send '{"id":1,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}}'
receive
case "$line" in
  *session/new*)
    send '{"id":2,"result":{"sessionId":"parent"}}'
    receive
    case "$line" in *role-only*|*child-model*) exit 1 ;; *Reviewer*) ;; *) exit 1 ;; esac
    send '{"method":"session/update","params":{"sessionId":"parent","update":{"sessionUpdate":"agent_message_chunk","content":{"text":"{\"tex_delegate\":{\"role\":\"Reviewer\",\"task\":\"inspect notes\"}}"}}}}'
    ;;
  *session/load*parent*)
    send '{"id":2,"result":{}}'
    receive
    case "$line" in
      *role-only*) exit 1 ;;
      *child-summary*) echo shared > outcome ;;
      *withheld*) echo withheld > outcome ;;
      *skipped*) echo skipped > outcome ;;
      *) exit 1 ;;
    esac
    send '{"method":"session/update","params":{"sessionId":"parent","update":{"sessionUpdate":"agent_message_chunk","content":{"text":"done"}}}}'
    ;;
  *) exit 1 ;;
esac
send '{"id":3,"result":{"stopReason":"end_turn"}}'
"#;

fn role(name: &str, gateway: bool) -> Role {
    serde_json::from_value(json!({
        "name":name, "agent":if gateway {"gateway"}else{"gemini"},
        "gateway":if gateway {"test-gateway"}else{""}, "model":"child-model",
        "instructions":"role-only instructions", "permission":"ask"
    }))
    .unwrap()
}

#[tokio::test]
async fn subagent_gateway_isolated_then_parent_resumes_only_with_approved_report() -> Result<()> {
    use tokio::{
        io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
    };
    let project = Project::new(DELEGATING_PARENT)?;
    let engine = project.engine()?;
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/v1", server.local_addr()?);
    engine.lock().db.save_gateway(&Gateway {
        id: "test-gateway".into(),
        url: url.clone(),
        models: vec!["child-model".into()],
        portkey: false,
    })?;
    for share in [true, false] {
        let mut prompt = project.prompt(Agent::Gemini, "");
        prompt.text = "private parent transcript".into();
        prompt.permission = Permission::Read;
        prompt.team = vec![role("Reviewer", true)];
        let id = engine.start_resolved(
            prompt,
            |_| Some(project.executable.clone()),
            |g| {
                Ok(tex_provider::Provider {
                    base_url: g.url.clone(),
                    api_key: String::new(),
                    portkey: false,
                })
            },
        )?;
        let start = wait(&engine, &id, Status::Approval).await?;
        let a = &start["detail"]["live"]["activity"];
        assert_eq!(a["name"], "Start Reviewer");
        assert_eq!(a["handoff"], true);
        assert_eq!(a["args"]["destination"], format!("{url} · child-model"));
        assert_eq!(a["args"]["access"], "Read-only");
        assert!(
            a["args"]["brief"]
                .as_str()
                .unwrap()
                .contains("role-only instructions")
        );
        let ticket = a["approval"].as_str().unwrap();
        engine.respond(&id, ticket, true)?;
        let mut reader = BufReader::new(timeout(Duration::from_secs(5), server.accept()).await??.0);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            ensure!(reader.read_line(&mut headers).await? > 0, "Unexpected EOF");
        }
        let size = headers
            .to_ascii_lowercase()
            .lines()
            .find_map(|h| h.strip_prefix("content-length: "))
            .unwrap()
            .parse()?;
        let mut body = vec![0; size];
        reader.read_exact(&mut body).await?;
        let body: Value = serde_json::from_slice(&body)?;
        assert_eq!(body["model"], "child-model");
        assert_eq!(
            body["messages"],
            json!([{"role":"user","content":a["args"]["brief"]}])
        );
        assert_eq!(
            body["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["function"]["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["list_files", "read_file", "search"]
        );
        reader.get_mut().write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"child-summary\"}}]}\n\ndata: [DONE]\n\n").await?;
        drop(reader);
        let release = wait(&engine, &id, Status::Approval).await?;
        let confirm = &release["detail"]["live"]["activity"];
        assert_eq!(confirm["args"]["destination"], "Gemini CLI");
        assert_eq!(confirm["args"]["result"], "child-summary");
        assert!(engine.respond(&id, ticket, true).is_err());
        engine.respond(&id, confirm["approval"].as_str().unwrap(), share)?;
        let done = wait(&engine, &id, Status::Complete).await?;
        assert_eq!(
            fs::read_to_string(project.root.join("outcome"))?.trim(),
            if share { "shared" } else { "withheld" }
        );
        let entries = &done["detail"]["entries"];
        assert_eq!(entries[1]["args"]["shared"], share);
        assert_eq!(entries[1]["output"], "child-summary");
        assert_eq!(entries[2]["text"], "done");
        assert_eq!(
            engine.lock().db.task(&id)?.session.as_deref(),
            Some("parent")
        );
        assert_eq!(
            engine.lock().db.history(&id)?,
            [
                json!({"role":"user","content":"private parent transcript"}),
                json!({"role":"assistant","content":"done"})
            ]
        );
    }
    Ok(())
}

#[tokio::test]
async fn subagent_skipped_or_interrupted_never_launches() -> Result<()> {
    let project = Project::new(DELEGATING_PARENT)?;
    let engine = project.engine()?;
    for stop in [false, true] {
        let mut prompt = project.prompt(Agent::Gemini, "");
        prompt.team = vec![role("Reviewer", false)];
        let id = engine.start_with(prompt, Some(project.executable.clone()))?;
        let state = wait(&engine, &id, Status::Approval).await?;
        let a = &state["detail"]["live"]["activity"];
        assert_eq!(a["worker"], "Reviewer · Gemini CLI · child-model");
        assert_eq!(a["args"]["access"], "Ask before edits");
        let ticket = a["approval"].as_str().unwrap();
        if stop {
            engine.interrupt(&id)?;
            assert!(engine.respond(&id, ticket, true).is_err());
            wait(&engine, &id, Status::Stopped).await?;
        } else {
            engine.respond(&id, ticket, false)?;
            wait(&engine, &id, Status::Complete).await?;
            assert_eq!(
                fs::read_to_string(project.root.join("outcome"))?,
                "skipped\n"
            );
        }
    }
    Ok(())
}

#[test]
fn subagent_invalid_teams_fail_before_turn_creation() -> Result<()> {
    let project = Project::new("")?;
    let engine = project.engine()?;
    for team in [
        vec![role("Reviewer", false), role(" reviewer ", false)],
        vec![role("Unknown", true)],
        vec![role("bad\nname", false)],
        (0..5).map(|i| role(&i.to_string(), false)).collect(),
    ] {
        let mut prompt = project.prompt(Agent::Gemini, "");
        prompt.team = team;
        assert!(
            engine
                .start_with(prompt, Some(project.executable.clone()))
                .is_err()
        );
    }
    assert!(engine.lock().db.list()?.is_empty());
    Ok(())
}

#[tokio::test]
async fn subagent_cli_uses_separate_model_session_and_approval_with_shared_review() -> Result<()> {
    let parent = Project::new(DELEGATING_PARENT)?;
    let claude = Project::new(
        r#"
case "$*" in
  *--resume*|*acceptEdits*) exit 1 ;;
  *"--permission-mode default"*"--model child-model"*) ;;
  *) exit 1 ;;
esac
case "$line" in
  *"private parent"*|*tex_delegate*) exit 1 ;;
  *"role-only instructions"*"inspect notes"*) ;;
  *) exit 1 ;;
esac
send '{"type":"control_request","request_id":"edit","request":{"subtype":"can_use_tool","tool_name":"Edit","input":{"path":"notes"}}}'
receive
case "$line" in *allow*) echo change > notes ;; *) exit 1 ;; esac
send '{"type":"result","subtype":"success","session_id":"separate-child","result":"child-summary","usage":{"input_tokens":11,"output_tokens":7}}'
"#,
    )?;
    let engine = parent.engine()?;
    let mut prompt = parent.prompt(Agent::Gemini, "");
    prompt.text = "private parent".into();
    prompt.permission = Permission::Edits;
    prompt.team = vec![serde_json::from_value(
        json!({"name":"Reviewer","agent":"claude","model":"child-model","gateway":"","permission":"ask","instructions":"role-only instructions"}),
    )?];
    let id = engine.start_resolved(
        prompt,
        |agent| match agent {
            Agent::Claude => Some(claude.executable.clone()),
            Agent::Gemini => Some(parent.executable.clone()),
            _ => None,
        },
        Gateway::provider,
    )?;
    let start = wait(&engine, &id, Status::Approval).await?;
    let activity = &start["detail"]["live"]["activity"];
    assert_eq!(activity["args"]["access"], "Ask before edits");
    engine.respond(&id, activity["approval"].as_str().unwrap(), true)?;
    wait(&engine, &id, Status::Approval).await?;
    let inbox = serde_json::to_value(engine.snapshot("", &id)?)?;
    let edit = &inbox["preview"]["activity"];
    assert_eq!(edit["worker"], "Reviewer · Claude Code · child-model");
    assert_eq!(edit["handoff"], false);
    assert!(!parent.root.join("notes").exists());
    engine.respond(&id, edit["approval"].as_str().unwrap(), true)?;
    let confirm = wait(&engine, &id, Status::Approval).await?;
    let release = &confirm["detail"]["live"]["activity"];
    assert_eq!(release["args"]["result"], "child-summary");
    engine.respond(&id, release["approval"].as_str().unwrap(), true)?;
    let done = wait(&engine, &id, Status::Complete).await?;
    let task = engine.lock().db.task(&id)?;
    assert_eq!(task.session.as_deref(), Some("parent"));
    assert_eq!(task.input_tokens, 0);
    assert_eq!(done["detail"]["entries"][1]["args"]["inputTokens"], 11);
    assert!(
        done["detail"]["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|change| change["path"] == "notes")
    );
    Ok(())
}

#[tokio::test]
async fn plugin_selection_survives_restart_and_shares_only_approved_references() -> Result<()> {
    let project = Project::new(
        r#"
send '{"id":1,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}}'
receive
case "$line" in
  *session/new*)
    send '{"id":2,"result":{"sessionId":"parent"}}'
    receive
    case "$line" in *private-playbook*|*swapped*|*other-skill*) exit 1 ;; *selected-skill*) ;; *) exit 1 ;; esac
    send '{"method":"session/update","params":{"sessionId":"parent","update":{"sessionUpdate":"agent_message_chunk","content":{"text":"{\"tex_plugin_read\":{\"path\":\"/demo/skills/check/refs.md\"}}"}}}}'
    ;;
  *session/load*parent*)
    send '{"id":2,"result":{}}'
    receive
    case "$line" in *private-playbook*) ;; *) exit 1 ;; esac
    send '{"method":"session/update","params":{"sessionId":"parent","update":{"sessionUpdate":"agent_message_chunk","content":{"text":"done"}}}}'
    ;;
  *) exit 1 ;;
esac
send '{"id":3,"result":{"stopReason":"end_turn"}}'
"#,
    )?;
    let base = project.dir.path().join("external-plugin");
    let skill = base.join("skills/check/SKILL.md");
    fs::create_dir_all(skill.parent().unwrap())?;
    fs::write(base.join("plugin.json"), r#"{"name":"demo"}"#)?;
    fs::write(&skill, "---\nreadonly: true\n---\nselected-skill")?;
    fs::write(skill.with_file_name("refs.md"), "private-playbook")?;
    fs::create_dir_all(base.join("skills/other"))?;
    fs::write(base.join("skills/other/SKILL.md"), "other-skill")?;
    let mut prompt = project.prompt(Agent::Gemini, "");
    let id = project.engine()?.install_plugin(plugins::Install {
        source: base.to_string_lossy().into(),
        root: prompt.root.clone(),
    })?;
    fs::write(&skill, "swapped")?;
    let engine = project.engine()?;
    let selection = plugins::Selection {
        id: id.clone(),
        path: "skills/check/SKILL.md".into(),
    };
    assert!(
        engine
            .preview_plugin(&selection)?
            .contains("selected-skill")
    );
    prompt.plugins.push(selection);
    assert!(
        plugins::ContextFiles::resolve(
            &engine.lock().db,
            "/other",
            &prompt.plugins,
            Some(""),
            true
        )
        .is_err()
    );
    let task = engine.start_with(prompt, Some(project.executable.clone()))?;
    let start = wait(&engine, &task, Status::Approval).await?;
    let a = &start["detail"]["live"]["activity"];
    assert_eq!(a["args"]["path"], "/demo/skills/check/refs.md");
    assert_eq!(start["detail"]["live"]["text"], "");
    assert_eq!(start["tasks"][0]["permission"], "read");
    engine.respond(&task, a["approval"].as_str().unwrap(), true)?;
    let end = wait(&engine, &task, Status::Complete).await?;
    let entries = end["detail"]["entries"].to_string();
    assert!(entries.contains("/demo:check") && entries.contains("done"));
    assert!(!entries.contains("private-playbook") && !entries.contains("selected-skill"));
    engine.update_plugin(plugins::Update {
        id: id.clone(),
        enabled: Some(false),
        team: None,
    })?;
    let mut next = project.prompt(Agent::Gemini, "");
    next.plugins.push(plugins::Selection {
        id: id.clone(),
        path: "skills/check/SKILL.md".into(),
    });
    assert!(
        engine
            .start_with(next, Some(project.executable.clone()))
            .is_err()
    );
    engine.remove_plugin(&id)?;
    assert!(engine.snapshot("", "")?.plugins.is_empty());
    assert_eq!(fs::read_to_string(&skill)?, "swapped");
    Ok(())
}

#[tokio::test]
#[ignore = "uses the local Cursor pstack checkout in TEX_PSTACK_FIXTURE"]
async fn pstack_routes_bundled_worker_instructions_only_to_the_chosen_role() -> Result<()> {
    let source = std::env::var("TEX_PSTACK_FIXTURE")?;
    let project = Project::new(DELEGATING_PARENT)?;
    let engine = project.engine()?;
    let id = engine.install_plugin(plugins::Install {
        source: source.clone(),
        root: String::new(),
    })?;
    let selection = |path: &str| plugins::Selection {
        id: id.clone(),
        path: path.to_owned(),
    };
    let worker: Role = serde_json::from_value(json!({
        "name":"Reviewer","agent":"gemini","model":"child-model","gateway":"",
        "permission":"ask","instructions":"role-only instructions",
        "plugin":selection("agents/poteto-agent.md")
    }))?;
    engine.update_plugin(plugins::Update {
        id: id.clone(),
        enabled: None,
        team: Some(vec![worker]),
    })?;
    let mut prompt = project.prompt(Agent::Gemini, "");
    prompt.team = engine.snapshot("", "")?.plugins.pop().unwrap().team;
    prompt
        .plugins
        .push(selection("skills/poteto-mode/SKILL.md"));
    {
        let state = engine.lock();
        let context = plugins::ContextFiles::resolve(
            &state.db,
            &prompt.root,
            &prompt.plugins,
            Some(&prompt.text),
            true,
        )?;
        assert!(context.text.contains("/pstack/skills/poteto-mode/SKILL.md"));
        assert!(!context.text.contains(&source));
        assert!(!context.text.contains("# Poteto subagent"));
        assert!(
            context
                .files
                .contains_key("/pstack/skills/poteto-mode/playbooks/feature.md")
        );
        let setup = selection("skills/setup-pstack/SKILL.md");
        assert!(
            plugins::ContextFiles::resolve(&state.db, &prompt.root, &[setup], Some(""), true)
                .is_err()
        );
    }
    let task = engine.start_with(prompt, Some(project.executable.clone()))?;
    let start = wait(&engine, &task, Status::Approval).await?;
    let approval = &start["detail"]["live"]["activity"];
    let brief = approval["args"]["brief"].as_str().unwrap();
    assert!(brief.contains("# Poteto subagent"));
    assert!(brief.contains("/pstack/skills/poteto-mode/worker.md"));
    assert!(brief.contains("/pstack/skills/poteto-mode/SKILL.md"));
    assert!(!brief.contains(&source));
    engine.respond(&task, approval["approval"].as_str().unwrap(), false)?;
    wait(&engine, &task, Status::Complete).await?;
    Ok(())
}
