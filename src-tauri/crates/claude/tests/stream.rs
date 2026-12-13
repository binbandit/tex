#![cfg(unix)]

use std::{fs, os::unix::fs::PermissionsExt, time::Duration};

use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};
use tex_claude::run;
use tex_protocol::{Event, Mode, Request};
use tokio::{sync::mpsc, time::timeout};
use tokio_util::sync::CancellationToken;

const WAIT: Duration = Duration::from_secs(5);

fn fixture(mode: Mode, script: &str) -> (TempDir, Request) {
    let dir = tempdir().unwrap();
    let executable = dir.path().join("test CLI");
    let prelude = r#"#!/bin/sh
set -eu
printf '%s\n' "$@" > args
receive() {
    IFS= read -r frame
    printf '%s\n' "$frame" >> input
}
receive
"#;
    fs::write(&executable, format!("{prelude}{script}\n")).unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    let request = Request {
        executable,
        cwd: dir.path().to_owned(),
        text: "Hello, \"Claude\"\nSecond line".into(),
        model: None,
        resume: None,
        mode,
    };
    (dir, request)
}

fn input(dir: &TempDir) -> Vec<Value> {
    fs::read_to_string(dir.path().join("input"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn args(dir: &TempDir) -> String {
    let args = fs::read_to_string(dir.path().join("args")).unwrap();
    assert!(!args.contains("bypass") && !args.contains("skip-permissions"));
    args
}

async fn collect(request: Request) -> (anyhow::Result<()>, Vec<Event>) {
    let (tx, mut rx) = mpsc::channel(32);
    let result = timeout(WAIT, run(request, tx, CancellationToken::new()))
        .await
        .unwrap();
    let mut events = Vec::new();
    while let Some(event) = rx.recv().await {
        events.push(event);
    }
    (result, events)
}

#[tokio::test]
async fn streams_visible_text_once_and_correlates_interleaved_tool_results() {
    let (dir, mut request) = fixture(
        Mode::Agent,
        r#"
dd if=/dev/zero bs=16384 count=16 >&2
cat <<'JSON'
{"type":"system","subtype":"init","session_id":"old-session"}
{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"hidden"}}}
{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"hidden"},{"type":"tool_use","name":"Read","id":"a","input":{"file_path":"src/lib.rs"}}]}}
{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","id":"b","input":{"command":"false"}}]}}
{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"b","content":"failed","is_error":true},{"type":"tool_result","tool_use_id":"a","content":[{"type":"text","text":"one"},{"type":"image","data":"hidden"},{"type":"text","text":"two"}]}]}}
{"type":"assistant","parent_tool_use_id":"b","message":{"content":[{"type":"text","text":"nested"}]}}
{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hi "}}}
{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"there"}}}
{"type":"assistant","message":{"content":[{"type":"text","text":"Hi there"}]}}
{"type":"result","subtype":"success","session_id":"old-session","result":"Hi there","usage":{"input_tokens":4,"cache_read_input_tokens":3,"cache_creation_input_tokens":2,"output_tokens":5}}
JSON
if IFS= read -r extra; then exit 1; fi
"#,
    );
    request.resume = Some("old-session".into());
    request.model = Some("sonnet".into());
    let text = request.text.clone();
    let (result, events) = collect(request).await;
    result.unwrap();
    let args = args(&dir);
    for expected in [
        "--print",
        "--verbose",
        "--input-format\nstream-json",
        "--output-format\nstream-json",
        "--permission-prompt-tool\nstdio",
        "--include-partial-messages",
        "--permission-mode\ndefault",
        "--resume\nold-session",
        "--model\nsonnet",
    ] {
        assert!(args.contains(expected), "missing {expected}");
    }
    assert!(!args.contains("Hello"));
    assert_eq!(
        input(&dir),
        [json!({
            "type":"user","session_id":"old-session","parent_tool_use_id":null,
            "message":{"role":"user","content":text}
        })]
    );
    let [
        Event::Session(session),
        Event::Tool {
            name: bash,
            args: command,
            output: failure,
            failed: true,
        },
        Event::Tool {
            name: read,
            args: path,
            output: contents,
            failed: false,
        },
        Event::Delta(a),
        Event::Delta(b),
        Event::Message(message),
        Event::Usage {
            input: 9,
            output: 5,
        },
    ] = events.as_slice()
    else {
        panic!("{events:?}")
    };
    assert_eq!(session, "old-session");
    assert_eq!(bash, "Bash");
    assert_eq!(command["command"], "false");
    assert_eq!(failure, "failed");
    assert_eq!(read, "Read");
    assert_eq!(path["file_path"], "src/lib.rs");
    assert_eq!(contents, "one\ntwo");
    assert_eq!(format!("{a}{b}"), *message);
    assert_eq!(message, "Hi there");
}

#[tokio::test]
async fn answers_by_request_id_and_drops_withdrawn_prompts() {
    let (dir, request) = fixture(
        Mode::Agent,
        r#"
cat <<'JSON'
{"type":"control_request","request_id":"gone","request":{"subtype":"can_use_tool","tool_name":"Read","input":{}}}
{"type":"control_cancel_request","request_id":"gone"}
{"type":"control_request","request_id":"first","request":{"subtype":"can_use_tool","tool_name":"Edit","input":{"path":"a"}}}
{"type":"control_request","request_id":"second","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"echo test"},"permission_suggestions":[{"type":"setMode"}]}}
JSON
receive
printf '%s\n' '{"type":"system","subtype":"init","session_id":"new-session"}'
receive
printf '%s\n' '{"type":"control_request","request_id":"third","request":{"subtype":"can_use_tool","tool_name":"Write","input":{}}}'
receive
printf '%s\n' '{"type":"result","subtype":"success","result":"done"}'
"#,
    );
    let (tx, mut rx) = mpsc::channel(4);
    let turn = tokio::spawn(run(request, tx, CancellationToken::new()));
    timeout(WAIT, async {
        let Some(Event::Approval { answer: gone, .. }) = rx.recv().await else {
            panic!()
        };
        let Some(Event::Approval { answer: first, .. }) = rx.recv().await else {
            panic!()
        };
        assert!(gone.send(true).is_err());
        let Some(Event::Approval {
            name,
            args,
            answer: second,
        }) = rx.recv().await
        else {
            panic!()
        };
        assert_eq!(name, "Bash");
        assert_eq!(args["command"], "echo test");
        second.send(true).unwrap();
        assert!(matches!(rx.recv().await, Some(Event::Session(_))));
        first.send(false).unwrap();
        let Some(Event::Approval { answer, .. }) = rx.recv().await else {
            panic!()
        };
        drop(answer);
        assert!(matches!(rx.recv().await, Some(Event::Message(text)) if text == "done"));
        turn.await.unwrap().unwrap();
    })
    .await
    .unwrap();
    let sent = input(&dir);
    assert_eq!(sent.len(), 4);
    assert_eq!(
        sent[1],
        json!({
            "type":"control_response",
            "response":{"subtype":"success","request_id":"second","response":{"behavior":"allow","updatedInput":{"command":"echo test"}}}
        })
    );
    for (idx, id) in [(2, "first"), (3, "third")] {
        assert_eq!(sent[idx]["response"]["request_id"], id);
        assert_eq!(sent[idx]["response"]["response"]["behavior"], "deny");
    }
}

#[tokio::test]
async fn read_only_denies_mode_changes_and_restricts_tools_on_resume() {
    let (dir, mut request) = fixture(
        Mode::ReadOnly,
        r#"
printf '%s\n' '{"type":"control_request","request_id":"exit","request":{"subtype":"can_use_tool","tool_name":"ExitPlanMode","input":{}}}'
receive
printf '%s\n' '{"type":"result","subtype":"success","result":"plan"}'
"#,
    );
    request.resume = Some("resume-id".into());
    let (result, events) = collect(request).await;
    result.unwrap();
    let args = args(&dir);
    assert!(args.contains("--permission-mode\nplan"));
    assert!(args.contains("--restricted\n--strict-mcp-config\n--tools\nRead,Glob,Grep\n"));
    assert_eq!(input(&dir)[1]["response"]["response"]["behavior"], "deny");
    assert!(
        matches!(events.as_slice(), [Event::Session(id), Event::Message(s)] if id == "resume-id" && s == "plan")
    );
}

#[tokio::test]
async fn edits_limits_tools_and_finalizes_partial_text_from_result() {
    let (dir, request) = fixture(
        Mode::Edits,
        r#"
printf '%s\n' '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"partial"}}}'
printf '%s\n' '{"type":"result","session_id":"from-result","subtype":"success","result":"partial text"}'
"#,
    );
    let (result, events) = collect(request).await;
    result.unwrap();
    let args = args(&dir);
    assert!(args.contains("--permission-mode\nacceptEdits"));
    assert!(args.contains(
        "--restricted\n--strict-mcp-config\n--tools\nRead,Glob,Grep,Edit,Write,NotebookEdit\n"
    ));
    assert!(!args.contains("Bash"));
    assert!(
        matches!(events.as_slice(), [Event::Delta(_), Event::Session(id), Event::Message(s)] if id == "from-result" && s == "partial text")
    );
}

#[tokio::test]
async fn cancellation_stops_descendants_while_waiting_for_approval() {
    let (dir, request) = fixture(
        Mode::Agent,
        r#"
(sleep 0.5; printf orphan > survived) &
printf '%s\n' '{"type":"control_request","request_id":"pending","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{}}}'
wait
"#,
    );
    let cancel = CancellationToken::new();
    let (tx, mut rx) = mpsc::channel(1);
    let turn = tokio::spawn(run(request, tx, cancel.clone()));
    let Some(Event::Approval { answer, .. }) = timeout(WAIT, rx.recv()).await.unwrap() else {
        panic!()
    };
    cancel.cancel();
    let err = timeout(WAIT, turn).await.unwrap().unwrap().unwrap_err();
    assert!(err.to_string().contains("cancelled"));
    assert!(answer.send(true).is_err());
    tokio::time::sleep(Duration::from_millis(650)).await;
    assert!(!dir.path().join("survived").exists());
}

#[tokio::test]
async fn errors_do_not_expose_raw_events_or_diagnostics() {
    for script in [
        r#"printf '%s\n' '{"type":"result","is_error":true,"session_id":"s","subtype":"success","api_error_status":401,"result":"private"}'"#,
        r#"printf '%s\n' '{"type":"assistant","error":"authentication_failed","message":{"content":[{"type":"text","text":"private"}]}}'"#,
        r#"printf '%s\n' '{"type":"result","session_id":"s","subtype":"error_during_execution","errors":["private"]}'"#,
        r#"printf '%s\n' 'private malformed output'"#,
        r#"printf '%s\n' 'private diagnostics' >&2; exit 1"#,
        r#"printf '%s\n' '{"type":"system","subtype":"init","session_id":"s"}'"#,
        r#"printf '%s\n' '{"type":"result","subtype":"success","session_id":"s"}'; exit 1"#,
    ] {
        let (_dir, request) = fixture(Mode::Agent, script);
        let (result, events) = collect(request).await;
        let err = result.unwrap_err();
        assert!(!format!("{err:?} {events:?}").contains("private"));
    }
}

#[tokio::test]
async fn cancelled_or_invalid_requests_never_start_the_cli() {
    let (dir, mut request) = fixture(Mode::Agent, "exit 1");
    request.resume = Some("--dangerously-skip-permissions".into());
    let (result, _) = collect(request).await;
    assert!(result.is_err());
    assert!(!dir.path().join("args").exists());

    let (dir, request) = fixture(Mode::Agent, "exit 1");
    let cancel = CancellationToken::new();
    cancel.cancel();
    let (tx, _rx) = mpsc::channel(1);
    assert!(run(request, tx, cancel).await.is_err());
    assert!(!dir.path().join("args").exists());
}

#[tokio::test]
async fn duplicate_result_after_tool_does_not_repeat_assistant_text() {
    let (_dir, request) = fixture(
        Mode::Agent,
        r#"
cat <<'JSON'
{"type":"system","subtype":"init","session_id":"current"}
{"type":"assistant","message":{"content":[{"type":"text","text":"Reading."},{"type":"tool_use","name":"Read","id":"read","input":{}}]}}
{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"read","content":"hello"}]}}
{"type":"result","subtype":"success","result":"Reading."}
JSON
"#,
    );
    let (result, events) = collect(request).await;
    result.unwrap();
    assert!(
        matches!(
            events.as_slice(),
            [Event::Session(_), Event::Message(_), Event::Tool { .. }]
        ),
        "{events:?}"
    );
}
