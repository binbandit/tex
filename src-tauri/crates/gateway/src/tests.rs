use std::{fs, path::Path, time::Duration};

use tempfile::tempdir;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::*;

const TIMEOUT: Duration = Duration::from_secs(5);
const SSE: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";

struct Chat {
    server: TcpListener,
    events: mpsc::Receiver<Event>,
    cancel: CancellationToken,
    runner: JoinHandle<Result<()>>,
}

impl Chat {
    async fn start(cwd: &Path, mode: Mode, capacity: usize) -> Self {
        Self::with_roles(cwd, mode, capacity, vec![]).await
    }

    async fn with_roles(cwd: &Path, mode: Mode, capacity: usize, roles: Vec<String>) -> Self {
        Self::with_plugins(cwd, mode, capacity, roles, PluginFiles::default()).await
    }

    async fn with_plugins(
        cwd: &Path,
        mode: Mode,
        capacity: usize,
        roles: Vec<String>,
        files: PluginFiles,
    ) -> Self {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let provider = Provider {
            base_url: format!("http://{}/v1", server.local_addr().unwrap()),
            api_key: String::new(),
            portkey: false,
        };
        let request = Turn {
            cwd: cwd.to_owned(),
            text: "Inspect note".into(),
            model: "@test/model".into(),
            mode,
            history: vec![
                json!({"role":"user","content":"Hello"}),
                json!({"role":"assistant","content":"Hi","reasoning":"private"}),
                json!({"role":"tool","content":"private"}),
                json!({"role":"system","content":"private"}),
            ],
        };
        let (sender, events) = mpsc::channel(capacity);
        let cancel = CancellationToken::new();
        let runner = tokio::spawn(run_with_plugins(
            provider,
            request,
            sender,
            cancel.clone(),
            roles,
            files,
        ));
        Self {
            server,
            events,
            cancel,
            runner,
        }
    }

    async fn receive(&self) -> (TcpStream, Value) {
        timeout(TIMEOUT, async {
            let (socket, _) = self.server.accept().await.unwrap();
            let mut reader = BufReader::new(socket);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut headers).await.unwrap(), 0);
            }
            let size = headers
                .to_ascii_lowercase()
                .lines()
                .find_map(|h| h.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            let mut body = vec![0; size];
            reader.read_exact(&mut body).await.unwrap();
            (reader.into_inner(), serde_json::from_slice(&body).unwrap())
        })
        .await
        .unwrap()
    }

    async fn reply(&self, deltas: &[Value]) -> Value {
        let (mut socket, body) = self.receive().await;
        let mut response = SSE.to_owned();
        for delta in deltas {
            let event = json!({"choices":[{"delta":delta}]});
            response.push_str(&format!("data: {event}\n\n"));
        }
        response.push_str("data: [DONE]\n\n");
        socket.write_all(response.as_bytes()).await.unwrap();
        body
    }

    async fn next(&mut self) -> Event {
        timeout(TIMEOUT, self.events.recv()).await.unwrap().unwrap()
    }

    async fn permission(&mut self, label: &str, expected: Value) -> oneshot::Sender<bool> {
        let Event::Approval { name, args, answer } = self.next().await else {
            panic!("expected approval for {label}");
        };
        assert!(name.contains(label) && name.contains("gateway"), "{name}");
        assert_eq!(args, expected);
        answer
    }

    async fn tool(&mut self, expected: &str, failure: bool) -> String {
        let Event::Tool {
            name,
            output,
            failed,
            ..
        } = self.next().await
        else {
            panic!("expected tool result for {expected}");
        };
        assert_eq!(name, expected);
        assert_eq!(failed, failure, "{output}");
        output
    }

    async fn finish(self) -> Result<()> {
        timeout(TIMEOUT, self.runner).await.unwrap().unwrap()
    }
}

fn call(id: &str, name: &str, args: Value) -> Value {
    json!({"id":id,"function":{"name":name, "arguments":args.to_string()}})
}

#[tokio::test]
async fn streamed_calls_are_assembled_approved_and_replayed_in_order() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("note"), "local text").unwrap();
    fs::write(root.path().join("AGENTS.md"), "private instructions").unwrap();
    let mut chat = Chat::start(root.path(), Mode::ReadOnly, 16).await;
    let (mut socket, body) = chat.receive().await;
    assert_eq!(body["model"], "@test/model");
    assert_eq!(
        body["messages"],
        json!([
            {"role":"user","content":"Hello"},
            {"role":"assistant","content":"Hi"},
            {"role":"user","content":"Inspect note"}
        ])
    );
    let names: Vec<_> = body["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["function"]["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["list_files", "read_file", "search"]);

    socket.write_all(SSE.as_bytes()).await.unwrap();
    socket
        .write_all(
            br#"data: {"choices":[{"delta":{"content":"Look","reasoning_content":"private"}}]}

"#,
        )
        .await
        .unwrap();
    assert!(matches!(chat.next().await, Event::Delta(s) if s == "Look"));
    socket.write_all(br#"data: {"choices":[{"delta":{"content":"ing","tool_calls":[{"index":1,"id":"b","function":{"name":"se","arguments":"{\"query\":"}},{"index":0,"id":"a","function":{"name":"read_","arguments":"{\"path\":"}}]}}]}

data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"name":"file","arguments":"\"note\"}"}},{"index":1,"function":{"name":"arch","arguments":"\"local\"}"}}]},"finish_reason":"tool_calls"}]}

data: {"choices":[],"usage":{"prompt_tokens":11,"completion_tokens":7}}

data: [DONE]

"#).await.unwrap();
    assert!(matches!(chat.next().await, Event::Delta(s) if s == "ing"));
    assert!(matches!(chat.next().await, Event::Message(s) if s == "Looking"));
    assert!(matches!(
        chat.next().await,
        Event::Usage {
            input: 11,
            output: 7
        }
    ));

    chat.permission("read_file", json!({"path":"note"}))
        .await
        .send(true)
        .unwrap();
    assert_eq!(chat.tool("read_file", false).await, "local text");
    chat.permission("search", json!({"query":"local"}))
        .await
        .send(true)
        .unwrap();
    assert_eq!(chat.tool("search", false).await, "note:1:local text\n");

    let next = chat.reply(&[json!({"content":"Done"})]).await;
    assert!(!next.to_string().contains("private"));
    let messages = &next["messages"];
    assert_eq!(messages[3]["content"], "Looking");
    assert_eq!(
        messages[3]["tool_calls"][0]["function"]["name"],
        "read_file"
    );
    assert_eq!(
        messages[4],
        json!({"role":"tool","tool_call_id":"a","content":"local text"})
    );
    assert_eq!(
        messages[5],
        json!({"role":"tool","tool_call_id":"b","content":"note:1:local text\n"})
    );
    assert!(matches!(chat.next().await, Event::Delta(s) if s == "Done"));
    assert!(matches!(chat.next().await, Event::Message(s) if s == "Done"));
    chat.finish().await.unwrap();
}

#[tokio::test]
async fn edits_mode_only_auto_approves_direct_writes_and_edits() {
    let root = tempdir().unwrap();
    let mut chat = Chat::start(root.path(), Mode::Edits, 16).await;
    let command = json!({"command":"printf error >&2; exit 7"});
    let read = json!({"path":"note"});
    fs::write(root.path().join("note"), "private line\nold").unwrap();
    chat.reply(&[json!({"tool_calls":[
        call("1", "write_file", json!({"path":"new","content":"created"})),
        call("2", "edit_file", json!({"path":"note","old_text":"old","new_text":"updated"})),
        call("3", "shell", command.clone()),
        call("4", "read_file", read.clone()),
        call("5", "write_file", json!({"path":"skipped","content":"skip"}))
    ]})])
    .await;
    chat.tool("write_file", false).await;
    chat.tool("edit_file", false).await;
    assert_eq!(
        fs::read_to_string(root.path().join("new")).unwrap(),
        "created"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("note")).unwrap(),
        "private line\nupdated"
    );
    chat.permission("unsandboxed", command)
        .await
        .send(true)
        .unwrap();
    assert!(chat.tool("shell", true).await.contains("error"));
    chat.permission("read_file", read)
        .await
        .send(false)
        .unwrap();
    assert!(chat.tool("read_file", true).await.contains("denied"));
    chat.tool("write_file", true).await;

    let last = chat.reply(&[json!({"content":"Stopped"})]).await;
    assert!(last.get("tools").is_none());
    assert!(!last.to_string().contains("private line"));
    assert_eq!(last["messages"].as_array().unwrap().len(), 9);
    assert!(!root.path().join("skipped").exists());
    chat.finish().await.unwrap();
}

#[tokio::test]
async fn readonly_rejects_unadvertised_tools_and_bad_arguments_without_prompting() {
    let root = tempdir().unwrap();
    let mut chat = Chat::start(root.path(), Mode::ReadOnly, 8).await;
    chat.reply(&[json!({"tool_calls":[
        call("1", "shell", json!({"command":"touch ran"})),
        call("2", "write_file", json!({"path":"ran","content":"created"})),
        call("3", "web", json!({})),
        {"id":"4","function":{"name":"read_file","arguments":"{"}}
    ]})])
    .await;
    for name in ["shell", "write_file", "web", "read_file"] {
        chat.tool(name, true).await;
    }
    chat.reply(&[json!({"content":"Done"})]).await;
    chat.finish().await.unwrap();
    assert!(!root.path().join("ran").exists());
}

#[tokio::test]
async fn dropped_approval_disables_tools_even_if_the_gateway_retries() {
    let root = tempdir().unwrap();
    let mut chat = Chat::start(root.path(), Mode::Agent, 8).await;
    let write = json!({"path":"note","content":"text"});
    chat.reply(&[json!({"tool_calls":[call("1","write_file",write.clone())]})])
        .await;
    drop(chat.permission("write_file", write).await);
    chat.tool("write_file", true).await;
    let next = chat
        .reply(&[json!({"tool_calls":[call("2","shell",json!({"command":"touch note"}))]})])
        .await;
    assert!(next.get("tools").is_none());
    assert!(
        chat.finish()
            .await
            .unwrap_err()
            .to_string()
            .contains("denial")
    );
    assert!(!root.path().join("note").exists());
}

#[tokio::test]
async fn cancelling_while_awaiting_approval_expires_the_prompt() {
    let root = tempdir().unwrap();
    let mut chat = Chat::start(root.path(), Mode::Agent, 1).await;
    let args = json!({"path":"note","content":"text"});
    chat.reply(&[json!({"tool_calls":[call("1","write_file",args.clone())]})])
        .await;
    let answer = chat.permission("write_file", args).await;
    chat.cancel.cancel();
    chat.finish().await.unwrap();
    assert!(answer.send(true).is_err());
    assert!(!root.path().join("note").exists());
}

#[tokio::test]
async fn cancelling_interrupts_a_stalled_stream() {
    let root = tempdir().unwrap();
    let mut chat = Chat::start(root.path(), Mode::Agent, 1).await;
    let (mut socket, _) = chat.receive().await;
    socket.write_all(SSE.as_bytes()).await.unwrap();
    socket
        .write_all(
            br#"data: {"choices":[{"delta":{"content":"hello"}}]}

"#,
        )
        .await
        .unwrap();
    assert!(matches!(chat.next().await, Event::Delta(s) if s == "hello"));
    chat.cancel.cancel();
    chat.finish().await.unwrap();
    assert_eq!(
        timeout(TIMEOUT, socket.read(&mut [0]))
            .await
            .unwrap()
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn small_channel_still_delivers_the_complete_message() {
    let root = tempdir().unwrap();
    let mut chat = Chat::start(root.path(), Mode::Agent, 1).await;
    chat.reply(&[
        json!({"content":"one"}),
        json!({"content":"two"}),
        json!({"content":"three"}),
    ])
    .await;
    assert!(matches!(chat.next().await, Event::Delta(s) if s == "one"));
    loop {
        match chat.next().await {
            Event::Delta(_) => continue,
            Event::Message(s) => {
                assert_eq!(s, "onetwothree");
                break;
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
    chat.finish().await.unwrap();
}

#[tokio::test]
async fn tool_limit_is_shared_across_requests() {
    let root = tempdir().unwrap();
    let chat = Chat::start(root.path(), Mode::ReadOnly, MAX_TOOL_CALLS).await;
    for round in 0..2 {
        let calls: Vec<_> = (0..MAX_TOOL_CALLS / 2)
            .map(|index| call(&format!("{round}-{index}"), "unknown", json!({})))
            .collect();
        chat.reply(&[json!({"tool_calls":calls})]).await;
    }
    let last = chat
        .reply(&[json!({"tool_calls":[call("extra","list_files",json!({}))]})])
        .await;
    assert!(last.get("tools").is_none());
    assert!(
        chat.finish()
            .await
            .unwrap_err()
            .to_string()
            .contains("limit")
    );
}

#[tokio::test]
async fn subagent_calls_offer_only_remaining_roles_and_replay_reports() {
    let root = tempdir().unwrap();
    let mut chat = Chat::with_roles(
        root.path(),
        Mode::ReadOnly,
        16,
        vec!["Reviewer".into(), "Tests".into()],
    )
    .await;
    let args = json!({"role":"Reviewer","task":"inspect notes"});
    let initial = chat
        .reply(&[json!({"tool_calls":[call("1","tex_delegate",args.clone())]})])
        .await;
    assert_eq!(
        initial["tools"][3]["function"]["parameters"]["properties"]["role"]["enum"],
        json!(["Reviewer", "Tests"])
    );
    let Event::Delegate {
        args: forwarded,
        answer,
    } = chat.next().await
    else {
        panic!("expected handoff")
    };
    assert_eq!(forwarded, args);
    answer.send("approved result".into()).unwrap();
    let next = chat
        .reply(&[json!({"tool_calls":[call("2","tex_delegate",args)]})])
        .await;
    assert_eq!(
        next["tools"][3]["function"]["parameters"]["properties"]["role"]["enum"],
        json!(["Tests"])
    );
    assert_eq!(
        next["messages"].as_array().unwrap().last().unwrap()["content"],
        "approved result"
    );
    let final_body = chat.reply(&[json!({"content":"done"})]).await;
    assert!(
        final_body["messages"].as_array().unwrap().last().unwrap()["content"]
            .as_str()
            .unwrap()
            .contains("unavailable")
    );
    chat.finish().await.unwrap();
}

#[tokio::test]
async fn plugin_reads_are_scoped_and_disclosed_only_on_approval() {
    let root = tempdir().unwrap();
    let path = "/demo/skills/check/notes.md";
    let secret = "local-only notes";
    for allow in [false, true] {
        let files = Arc::new(BTreeMap::from([(path.to_string(), secret.to_string())]));
        let mut chat = Chat::with_plugins(
            root.path(),
            Mode::ReadOnly,
            16,
            vec!["Reviewer".into()],
            files,
        )
        .await;
        let first=chat.reply(&[json!({"tool_calls":[call("1","tex_plugin_read",json!({"path":"/other/notes.md"}))]})]).await;
        assert!(!first.to_string().contains(secret));
        assert!(first["tools"].to_string().contains("tex_delegate"));
        assert!(first["tools"].to_string().contains("tex_plugin_read"));
        let retry = chat
            .reply(&[json!({"tool_calls":[call("2","tex_plugin_read",json!({"path":path}))]})])
            .await;
        assert!(
            retry["messages"]
                .to_string()
                .contains("No such plugin reference")
        );
        let Event::Approval { args, answer, .. } = chat.next().await else {
            panic!("missing plugin approval")
        };
        assert_eq!(args, json!({"path":path,"bytes":secret.len()}));
        answer.send(allow).unwrap();
        assert!(!chat.tool("tex_plugin_read", !allow).await.contains(secret));
        let end = chat.reply(&[json!({"content":"done"})]).await;
        assert_eq!(end["messages"].to_string().contains(secret), allow);
        chat.finish().await.unwrap();
    }
}
