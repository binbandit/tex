#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use rustix::process::{Pid, test_kill_process};
use serde_json::{Value, json};
use tempfile::TempDir;
use tex_protocol::{Event, Mode, Request};
use tokio::sync::mpsc::{self, Receiver};
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;

const LIMIT: Duration = Duration::from_secs(5);
const HANDSHAKE: &str = r#"#!/bin/sh
set -eu
[ "$*" = "app-server --listen stdio://" ]
receive() {
    IFS= read -r request
    printf '%s\n' "$request" >> requests.jsonl
}
send() { printf '%s\n' "$1"; }
receive
send '{"id":1,"result":{"userAgent":"fixture"}}'
receive
receive
send '{"id":2,"result":{"thread":{"id":"thread","sessionId":"root","turns":[]}}}'
receive
send '{"id":3,"result":{"turn":{"id":"turn","status":"inProgress"}}}'
"#;
const DONE: &str = r#"send '{"method":"turn/completed","params":{"threadId":"thread","turn":{"id":"turn","status":"completed","items":[]}}}'"#;

fn fixture(mode: Mode, script: &str) -> (TempDir, Request) {
    let dir = tempfile::tempdir().unwrap();
    let executable = dir.path().join("fixture agent");
    fs::write(&executable, format!("{HANDSHAKE}\n{script}\n{DONE}\n")).unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    let request = Request {
        executable,
        cwd: dir.path().into(),
        text: "two lines\nand \"quotes\"".into(),
        model: None,
        resume: None,
        mode,
    };
    (dir, request)
}

fn requests(dir: &TempDir) -> Vec<Value> {
    fs::read_to_string(dir.path().join("requests.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

async fn next(events: &mut Receiver<Event>) -> Event {
    timeout(LIMIT, events.recv())
        .await
        .unwrap()
        .expect("missing event")
}

#[tokio::test]
async fn starts_thread_and_streams_only_visible_items_for_this_turn() {
    let (dir, mut request) = fixture(
        Mode::Agent,
        r#"
send '{"method":"item/agentMessage/delta","params":{"threadId":"other","turnId":"turn","itemId":"a","delta":"unrelated"}}'
send '{"method":"turn/completed","params":{"threadId":"thread","turn":{"id":"old","status":"failed"}}}'
send '{"method":"item/reasoning/textDelta","params":{"threadId":"thread","turnId":"turn","itemId":"r","delta":"private"}}'
send '{"method":"item/completed","params":{"threadId":"thread","turnId":"turn","item":{"id":"r","type":"reasoning","content":["private"]}}}'
send '{"method":"error","params":{"threadId":"thread","turnId":"turn","error":{"message":"retrying","additionalDetails":"private"},"willRetry":true}}'
send '{"method":"item/agentMessage/delta","params":{"threadId":"thread","turnId":"turn","itemId":"a","delta":"Hi "}}'
send '{"method":"item/agentMessage/delta","params":{"threadId":"thread","turnId":"turn","itemId":"a","delta":"世界"}}'
send '{"method":"item/completed","params":{"threadId":"thread","turnId":"turn","item":{"type":"agentMessage","id":"a","text":"Hi 世界"}}}'
send '{"method":"thread/tokenUsage/updated","params":{"threadId":"thread","turnId":"turn","tokenUsage":{"total":{"inputTokens":32,"outputTokens":9},"last":{"inputTokens":2,"outputTokens":1}}}}'
send '{"method":"turn/completed","params":{"threadId":"thread","turn":{"id":"turn","status":"completed","items":[{"type":"agentMessage","id":"a","text":"Hi 世界"},{"type":"agentMessage","id":"b","text":"Done"}]}}}'
"#,
    );
    request.model = Some("fixture-model".into());
    let (tx, mut rx) = mpsc::channel(16);
    timeout(LIMIT, tex_codex::run(request, tx, CancellationToken::new()))
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(next(&mut rx).await, Event::Session(id) if id == "thread"));
    assert!(
        matches!(next(&mut rx).await, Event::Notice(s) if s.contains("retrying") && !s.contains("private"))
    );
    assert!(matches!(next(&mut rx).await, Event::Delta(s) if s == "Hi "));
    assert!(matches!(next(&mut rx).await, Event::Delta(s) if s == "世界"));
    assert!(matches!(next(&mut rx).await, Event::Message(s) if s == "Hi 世界"));
    assert!(matches!(
        next(&mut rx).await,
        Event::Usage {
            input: 32,
            output: 9
        }
    ));
    assert!(matches!(next(&mut rx).await, Event::Message(s) if s == "Done"));
    assert!(rx.recv().await.is_none());

    let sent = requests(&dir);
    assert_eq!(sent[0]["method"], "initialize");
    assert_eq!(sent[1], json!({"method":"initialized"}));
    assert_eq!(sent[2]["method"], "thread/start");
    assert_eq!(sent[2]["params"]["sandbox"], "read-only");
    assert_eq!(sent[3]["method"], "turn/start");
    assert_eq!(sent[3]["params"]["threadId"], "thread");
    assert_eq!(
        sent[3]["params"]["input"][0]["text"],
        "two lines\nand \"quotes\""
    );
    assert_eq!(sent[3]["params"]["sandboxPolicy"]["type"], "readOnly");
    for msg in &sent[2..] {
        assert_eq!(msg["params"]["model"], "fixture-model");
        assert_eq!(msg["params"]["cwd"], json!(dir.path()));
        assert_eq!(msg["params"]["approvalPolicy"], "untrusted");
        assert_eq!(msg["params"]["approvalsReviewer"], "user");
    }
}

#[tokio::test]
async fn resumes_and_matches_parallel_approvals_by_rpc_id() {
    let (dir, mut request) = fixture(
        Mode::Edits,
        r#"
send '{"method":"item/started","params":{"threadId":"thread","turnId":"turn","item":{"id":"cmd","type":"commandExecution","command":"cargo check","cwd":"/project"}}}'
send '{"method":"item/commandExecution/requestApproval","id":2,"params":{"threadId":"thread","turnId":"turn","itemId":"cmd","approvalId":"not-the-request-id"}}'
send '{"method":"item/started","params":{"threadId":"thread","turnId":"turn","item":{"id":"patch","type":"fileChange","changes":[]}}}'
send '{"method":"item/fileChange/patchUpdated","params":{"threadId":"thread","turnId":"turn","itemId":"patch","changes":[{"path":"lib.rs","diff":"+new"}]}}'
send '{"method":"item/fileChange/requestApproval","id":"file","params":{"threadId":"thread","turnId":"turn","itemId":"patch","reason":"update"}}'
receive
send '{"method":"item/completed","params":{"threadId":"thread","turnId":"turn","item":{"type":"fileChange","id":"patch","changes":[{"path":"lib.rs","diff":"+new"}],"status":"completed"}}}'
receive
send '{"method":"item/completed","params":{"threadId":"thread","turnId":"turn","item":{"type":"commandExecution","id":"cmd","command":"cargo check","status":"declined","aggregatedOutput":"declined"}}}'
"#,
    );
    request.resume = Some("thread".into());
    let (tx, mut rx) = mpsc::channel(1);
    let task = tokio::spawn(tex_codex::run(request, tx, CancellationToken::new()));
    assert!(matches!(next(&mut rx).await, Event::Session(id) if id == "thread"));
    let Event::Approval {
        name,
        args,
        answer: command,
    } = next(&mut rx).await
    else {
        panic!()
    };
    assert_eq!(name, "shell");
    assert_eq!(args["command"], "cargo check");
    let Event::Approval {
        name,
        args,
        answer: file,
    } = next(&mut rx).await
    else {
        panic!()
    };
    assert_eq!(name, "edit");
    assert_eq!(args["changes"][0]["diff"], "+new");
    file.send(true).unwrap();
    assert!(
        matches!(next(&mut rx).await, Event::Tool {name, args, failed:false, ..} if name == "edit" && args["changes"][0]["path"] == "lib.rs")
    );
    command.send(false).unwrap();
    assert!(
        matches!(next(&mut rx).await, Event::Tool {name, output, failed:true, ..} if name == "shell" && output == "declined")
    );
    timeout(LIMIT, task).await.unwrap().unwrap().unwrap();

    let sent = requests(&dir);
    assert_eq!(sent[2]["method"], "thread/resume");
    assert_eq!(sent[2]["params"]["threadId"], "thread");
    assert_eq!(sent[2]["params"]["excludeTurns"], true);
    assert!(sent[2]["params"].get("model").is_none());
    assert_eq!(sent[2]["params"]["sandbox"], "workspace-write");
    assert_eq!(sent[3]["params"]["approvalPolicy"], "on-request");
    assert_eq!(
        sent[3]["params"]["sandboxPolicy"],
        json!({
            "type":"workspaceWrite", "writableRoots":[dir.path()], "networkAccess":false,
            "excludeTmpdirEnvVar":true, "excludeSlashTmp":true,
        })
    );
    assert_eq!(sent[4], json!({"id":"file","result":{"decision":"accept"}}));
    assert_eq!(sent[5], json!({"id":2,"result":{"decision":"decline"}}));
}

#[tokio::test]
async fn read_only_rejects_all_changes_and_unknown_requests() {
    let (dir, request) = fixture(
        Mode::ReadOnly,
        r#"
send '{"method":"item/fileChange/requestApproval","id":8,"params":{"threadId":"thread","turnId":"turn","itemId":"patch"}}'
receive
send '{"method":"item/commandExecution/requestApproval","id":9,"params":{"threadId":"thread","turnId":"turn","itemId":"cmd"}}'
receive
send '{"method":"item/permissions/requestApproval","id":10,"params":{"threadId":"thread","turnId":"turn","permissions":{"network":{"enabled":true}}}}'
receive
send '{"method":"unknown","id":11,"params":{"private":"hidden"}}'
receive
"#,
    );
    let (tx, mut rx) = mpsc::channel(8);
    timeout(LIMIT, tex_codex::run(request, tx, CancellationToken::new()))
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(next(&mut rx).await, Event::Session(_)));
    assert!(rx.recv().await.is_none());
    let sent = requests(&dir);
    assert_eq!(sent[2]["params"]["sandbox"], "read-only");
    assert_eq!(sent[3]["params"]["sandboxPolicy"]["type"], "readOnly");
    assert_eq!(sent[3]["params"]["approvalPolicy"], "never");
    assert_eq!(sent[4]["result"]["decision"], "decline");
    assert_eq!(sent[5]["result"]["decision"], "decline");
    assert_eq!(sent[6]["result"], json!({"permissions":{}, "scope":"turn"}));
    assert_eq!(sent[7]["error"]["code"], -32601);
}

#[tokio::test]
async fn cancelling_during_approval_stops_server_and_descendants() {
    let (dir, request) = fixture(
        Mode::Agent,
        r#"
sleep 60 &
printf '%s\n' "$!" > descendant
send '{"method":"item/commandExecution/requestApproval","id":7,"params":{"threadId":"thread","turnId":"turn","itemId":"cmd","command":"cargo test"}}'
receive
send '{"id":4,"result":{}}'
send '{"method":"turn/completed","params":{"threadId":"thread","turn":{"id":"turn","status":"interrupted"}}}'
wait
"#,
    );
    let (tx, mut rx) = mpsc::channel(1);
    let cancel = CancellationToken::new();
    let task = tokio::spawn(tex_codex::run(request, tx, cancel.clone()));
    assert!(matches!(next(&mut rx).await, Event::Session(_)));
    let Event::Approval { answer, .. } = next(&mut rx).await else {
        panic!()
    };
    let child = fs::read_to_string(dir.path().join("descendant")).unwrap();
    let pid = Pid::from_raw(child.trim().parse().unwrap()).unwrap();
    test_kill_process(pid).unwrap();
    cancel.cancel();
    timeout(LIMIT, task).await.unwrap().unwrap().unwrap();
    assert!(answer.is_closed());
    assert_eq!(
        requests(&dir)[4],
        json!({
            "method":"turn/interrupt", "id":4, "params":{"threadId":"thread", "turnId":"turn"}
        })
    );
    timeout(LIMIT, async {
        while test_kill_process(pid).is_ok() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn server_errors_and_early_exit_do_not_expose_diagnostics() {
    for (line, expected) in [
        (
            r#"send '{"method":"turn/completed","params":{"threadId":"thread","turn":{"id":"turn","status":"failed","error":{"message":"not signed in","additionalDetails":"private"}}}}'"#,
            "not signed in",
        ),
        (
            r#"send '{"method":"error","params":{"threadId":"thread","turnId":"turn","error":{"message":"denied","additionalDetails":"private"},"willRetry":false}}'"#,
            "denied",
        ),
        ("send 'private broken JSON'", "Invalid JSON"),
        ("exit 3", "closed"),
    ] {
        let (_dir, request) = fixture(Mode::Agent, &format!("echo private >&2\n{line}"));
        let (tx, _rx) = mpsc::channel(8);
        let result = timeout(LIMIT, tex_codex::run(request, tx, CancellationToken::new()))
            .await
            .unwrap();
        let error = format!("{:#}", result.unwrap_err());
        assert!(error.contains(expected), "{error}");
        assert!(!error.contains("private"));
    }
}

#[tokio::test]
async fn withdrawn_and_unrelated_approvals_cannot_grant_permissions() {
    let (dir, request) = fixture(
        Mode::Agent,
        r#"
send '{"method":"item/fileChange/requestApproval","id":12,"params":{"threadId":"other","turnId":"turn","itemId":"foreign"}}'
receive
send '{"method":"item/commandExecution/requestApproval","id":13,"params":{"threadId":"thread","turnId":"turn","itemId":"cmd","command":"cargo test"}}'
send '{"method":"serverRequest/resolved","params":{"threadId":"thread","requestId":13}}'
send '{"method":"item/permissions/requestApproval","id":14,"params":{"threadId":"thread","turnId":"turn","itemId":"perm","permissions":{"fileSystem":{"read":["/project"]}}}}'
receive
send '{"method":"item/commandExecution/requestApproval","id":15,"params":{"threadId":"thread","turnId":"turn","itemId":"cmd2","command":"cargo fmt"}}'
receive
"#,
    );
    let (tx, mut rx) = mpsc::channel(1);
    let task = tokio::spawn(tex_codex::run(request, tx, CancellationToken::new()));
    assert!(matches!(next(&mut rx).await, Event::Session(_)));
    let Event::Approval { answer: stale, .. } = next(&mut rx).await else {
        panic!()
    };
    let Event::Approval { name, args, answer } = next(&mut rx).await else {
        panic!()
    };
    assert_eq!(name, "permissions");
    assert!(stale.is_closed());
    answer.send(true).unwrap();
    let Event::Approval { answer, .. } = next(&mut rx).await else {
        panic!()
    };
    drop(answer);
    timeout(LIMIT, task).await.unwrap().unwrap().unwrap();
    let sent = requests(&dir);
    assert_eq!(sent[4], json!({"id":12, "result":{"decision":"decline"}}));
    assert_eq!(
        sent[5],
        json!({"id":14, "result":{"scope":"turn","permissions":args["permissions"]}})
    );
    assert_eq!(sent[6], json!({"id":15, "result":{"decision":"decline"}}));
}

#[tokio::test]
async fn command_output_falls_back_to_deltas_without_streaming_them_as_messages() {
    let (_dir, request) = fixture(
        Mode::Edits,
        r#"
send '{"method":"item/commandExecution/outputDelta","params":{"threadId":"thread","turnId":"turn","itemId":"cmd","delta":"line 1\n"}}'
send '{"method":"item/commandExecution/outputDelta","params":{"threadId":"thread","turnId":"turn","itemId":"cmd","delta":"line 2"}}'
send '{"method":"item/completed","params":{"threadId":"thread","turnId":"turn","item":{"id":"cmd","type":"commandExecution","status":"completed","command":"cat lib.rs","exitCode":0,"aggregatedOutput":null}}}'
"#,
    );
    let (tx, mut rx) = mpsc::channel(8);
    timeout(LIMIT, tex_codex::run(request, tx, CancellationToken::new()))
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(next(&mut rx).await, Event::Session(_)));
    assert!(
        matches!(next(&mut rx).await, Event::Tool {name, output, failed:false, ..} if name == "shell" && output == "line 1\nline 2")
    );
    assert!(rx.recv().await.is_none());
}

#[tokio::test]
async fn startup_error_surfaces_only_the_public_message_even_with_noisy_stderr() {
    let (_dir, request) = fixture(Mode::Agent, "");
    fs::write(
        &request.executable,
        r#"#!/bin/sh
IFS= read -r request
dd if=/dev/zero bs=65536 count=4 >&2 2>/dev/null
printf '%s\n' '{"id":1,"error":{"code":-32000,"message":"setup failed","data":"private"}}'
"#,
    )
    .unwrap();
    let (tx, _rx) = mpsc::channel(1);
    let result = timeout(LIMIT, tex_codex::run(request, tx, CancellationToken::new()))
        .await
        .unwrap();
    let error = format!("{:#}", result.unwrap_err());
    assert!(error.contains("setup failed"), "{error}");
    assert!(!error.contains("private"));
}
