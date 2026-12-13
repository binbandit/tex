//! Runs a single turn through the installed Codex app-server over stdio.

mod turn;

use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use futures_util::StreamExt;
use serde_json::{Value, json};
use tex_protocol::{Event, Mode, Request};
use tokio::io::{self, AsyncWriteExt};
use tokio::process::{ChildStdin, ChildStdout};
use tokio::sync::mpsc::Sender;
use tokio::time::timeout;
use tokio_util::codec::{FramedRead, LinesCodec};
use tokio_util::sync::CancellationToken;

/// Start or resume a thread, then run one turn. Signal `cancel` and await this
/// future to interrupt the turn and reap the process group.
pub async fn run(request: Request, events: Sender<Event>, cancel: CancellationToken) -> Result<()> {
    if cancel.is_cancelled() {
        return Ok(());
    }
    let mut child = tex_protocol::command(&request)
        .args(["app-server", "--listen", "stdio://"])
        .spawn()
        .context("Could not start Codex app-server")?;
    let mut rpc = Rpc {
        input: child.stdin.take().context("Missing Codex stdin")?,
        output: FramedRead::new(
            child.stdout.take().context("Missing Codex stdout")?,
            LinesCodec::new_with_max_length(16 * 1024 * 1024),
        ),
        active: None,
    };
    let mut stderr = child.stderr.take().context("Missing Codex stderr")?;
    // Diagnostic output can contain private data and must not block the server.
    let drain = tokio::spawn(async move {
        let _ = io::copy(&mut stderr, &mut io::sink()).await;
    });
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            // Let Codex record the interruption before forcing cleanup, even
            // if an approval is outstanding or the server is unresponsive.
            let _ = timeout(Duration::from_millis(300), rpc.interrupt()).await;
            Ok(())
        }
        _ = events.closed() => Err(anyhow!("Codex event receiver closed")),
        result = rpc.run(&request, &events) => result,
    };
    tex_protocol::terminate(&mut child).await;
    drain.abort();
    result
}

struct Rpc {
    input: ChildStdin,
    output: FramedRead<ChildStdout, LinesCodec>,
    active: Option<(String, String)>,
}

impl Rpc {
    async fn interrupt(&mut self) -> Result<()> {
        let Some((thread, turn)) = self.active.take() else {
            return Ok(());
        };
        self.write(json!({
            "id":4, "method":"turn/interrupt", "params":{"threadId":thread, "turnId":turn}
        }))
        .await?;
        loop {
            let message = self.read().await?;
            if message["method"] == "turn/completed"
                && message["params"]["threadId"] == thread
                && message["params"]["turn"]["id"] == turn
            {
                return Ok(());
            }
        }
    }

    async fn write(&mut self, message: Value) -> Result<()> {
        let mut line = serde_json::to_vec(&message)?;
        line.push(b'\n');
        self.input
            .write_all(&line)
            .await
            .context("Could not write to Codex")
    }

    async fn read(&mut self) -> Result<Value> {
        let line = self
            .output
            .next()
            .await
            .context("Codex app-server closed before completing the turn")?
            .context("Could not read Codex app-server response")?;
        let message: Value = serde_json::from_str(&line).context("Invalid JSON from Codex")?;
        ensure!(message.is_object(), "Expected a Codex protocol message");
        Ok(message)
    }

    async fn call(
        &mut self,
        id: u64,
        method: &str,
        params: Value,
        events: &Sender<Event>,
    ) -> Result<Value> {
        timeout(Duration::from_secs(60), async {
            self.write(json!({"id":id, "method":method, "params":params}))
                .await?;
            loop {
                let mut message = self.read().await?;
                if let Some(name) = message["method"].as_str() {
                    if message.get("id").is_some() {
                        self.write(unsupported(&message["id"])).await?;
                    } else if matches!(name, "error" | "warning") {
                        notice(name, &message["params"], events).await?;
                    }
                } else if message["id"] == id {
                    if !message["error"].is_null() {
                        bail!("Codex {method} failed: {}", explanation(&message["error"]));
                    }
                    ensure!(
                        message.get("result").is_some(),
                        "Missing Codex {method} result"
                    );
                    return Ok(message["result"].take());
                }
            }
        })
        .await
        .with_context(|| format!("Timed out waiting for Codex {method}"))?
    }

    async fn run(&mut self, request: &Request, events: &Sender<Event>) -> Result<()> {
        self.call(
            1,
            "initialize",
            json!({
                "clientInfo":{"name":"tex","title":"Tex","version":env!("CARGO_PKG_VERSION")},
                "capabilities":{"experimentalApi":false,"requestAttestation":false}
            }),
            events,
        )
        .await?;
        self.write(json!({"method":"initialized"})).await?;

        let cwd = request
            .cwd
            .to_str()
            .context("Codex requires a UTF-8 workspace path")?;
        let (sandbox, approval) = match request.mode {
            Mode::Agent => ("read-only", "untrusted"),
            Mode::ReadOnly => ("read-only", "never"),
            Mode::Edits => ("workspace-write", "on-request"),
        };
        let mut params = json!({
            "cwd":cwd, "approvalPolicy":approval, "approvalsReviewer":"user",
        });
        if let Some(model) = &request.model {
            params["model"] = json!(model);
        }
        let mut thread_params = params.clone();
        thread_params["sandbox"] = json!(sandbox);
        let method = if let Some(id) = &request.resume {
            thread_params["threadId"] = json!(id);
            thread_params["excludeTurns"] = json!(true);
            "thread/resume"
        } else {
            "thread/start"
        };
        let result = self.call(2, method, thread_params, events).await?;
        let thread = identifier(&result["thread"], "thread")?;
        events.send(Event::Session(thread.to_owned())).await?;

        params["threadId"] = json!(thread);
        params["input"] = json!([{"type":"text","text":request.text,"text_elements":[]}]);
        params["sandboxPolicy"] = if request.mode == Mode::Edits {
            json!({"type":"workspaceWrite","writableRoots":[cwd],"networkAccess":false,
                "excludeTmpdirEnvVar":true,"excludeSlashTmp":true})
        } else {
            json!({"type":"readOnly","networkAccess":false})
        };
        let started = self.call(3, "turn/start", params, events).await?;
        let turn = identifier(&started["turn"], "turn")?;
        self.active = Some((thread.to_owned(), turn.to_owned()));
        self.listen(thread, turn, request.mode, events).await
    }
}

fn identifier<'a>(value: &'a Value, kind: &str) -> Result<&'a str> {
    value["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .with_context(|| format!("Missing Codex {kind} id"))
}

fn unsupported(id: &Value) -> Value {
    json!({"id":id, "error":{"code":-32601, "message":"Unsupported Codex request"}})
}

fn explanation(value: &Value) -> String {
    value["message"]
        .as_str()
        .unwrap_or("No details available")
        .chars()
        .filter(|ch| !ch.is_control())
        .take(512)
        .collect()
}

async fn notice(method: &str, params: &Value, events: &Sender<Event>) -> Result<()> {
    let text = if method == "warning" {
        explanation(params)
    } else {
        let error = explanation(&params["error"]);
        ensure!(params["willRetry"] == true, "Codex failed: {error}");
        format!("Codex is retrying: {error}")
    };
    events.send(Event::Notice(text)).await?;
    Ok(())
}
