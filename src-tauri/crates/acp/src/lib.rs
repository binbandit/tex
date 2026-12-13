//! Agent Client Protocol over newline-delimited JSON-RPC.
use std::{collections::HashMap, process::Stdio, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tex_protocol::{Event, Mode, Request, command, terminate};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{ChildStdin, ChildStdout},
    sync::{mpsc, oneshot},
};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cli {
    Gemini,
    Antigravity,
}

pub async fn run(
    cli: Cli,
    request: Request,
    events: mpsc::Sender<Event>,
    cancel: CancellationToken,
) -> Result<()> {
    let mut cmd = command(&request);
    match cli {
        Cli::Gemini => {
            cmd.args([
                "--acp",
                "--approval-mode",
                match request.mode {
                    Mode::Agent => "default",
                    Mode::ReadOnly => "plan",
                    Mode::Edits => "auto_edit",
                },
            ]);
            if let Some(model) = &request.model {
                cmd.arg("--model").arg(model);
            }
        }
        Cli::Antigravity => {
            cmd.args(["acp", "--stdio", "--sandbox", "--disable-telemetry"]);
        }
    }
    cmd.stderr(Stdio::null());
    let mut child = cmd.spawn().context("Could not launch ACP agent")?;
    let mut client = Client {
        stdin: child.stdin.take().context("No ACP input")?,
        stdout: BufReader::new(child.stdout.take().context("No ACP output")?),
        events,
        session: String::new(),
        pending: HashMap::new(),
        text: String::new(),
        mode: request.mode,
        cli,
        version: 1,
    };
    let result = tokio::select! {
        result = client.converse(&request) => result,
        _ = cancel.cancelled() => {
            let _ = tokio::time::timeout(Duration::from_millis(200), client.send(json!({
                "jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":client.session}
            }))).await;
            Ok(())
        },
    };
    terminate(&mut child).await;
    result
}

struct Client {
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    events: mpsc::Sender<Event>,
    session: String,
    pending: HashMap<String, Value>,
    text: String,
    mode: Mode,
    cli: Cli,
    version: u64,
}

impl Client {
    async fn converse(&mut self, request: &Request) -> Result<()> {
        let setup = async {
            let init = self
                .call(
                    1,
                    "initialize",
                    json!({"protocolVersion":2,"clientCapabilities":{},
                "clientInfo":{"name":"tex","version":"0.1.0"}}),
                )
                .await?;
            self.version = init["protocolVersion"]
                .as_u64()
                .context("Missing ACP version")?;
            ensure!(matches!(self.version, 1 | 2), "Unsupported ACP version");
            let agy = self.cli == Cli::Antigravity;
            if agy {
                self.call(4, "authenticate", json!({"methodId":"oauth-personal"}))
                    .await?;
            }
            let mut params = json!({"cwd":request.cwd,"mcpServers":[]});
            let session = if let Some(id) = &request.resume {
                params["sessionId"] = json!(id);
                let method =
                    if init["agentCapabilities"]["sessionCapabilities"]["resume"].is_object() {
                        "session/resume"
                    } else {
                        ensure!(
                            init["agentCapabilities"]["loadSession"] == true,
                            "This agent cannot resume sessions. Update it or create a new task."
                        );
                        "session/load"
                    };
                self.call(2, method, params).await?
            } else {
                self.call(2, "session/new", params).await?
            };
            self.session = request
                .resume
                .clone()
                .or_else(|| session["sessionId"].as_str().map(String::from))
                .context("Missing ACP session ID")?;
            let options = session["configOptions"].as_array();
            let mode_option = options.and_then(|options| {
                options
                    .iter()
                    .find(|o| o["category"] == "mode" || o["id"] == "mode")
            });
            let desired = match (request.mode, agy) {
                (Mode::ReadOnly, _) => "plan",
                (Mode::Edits, false) => "auto_edit",
                _ => "default",
            };
            if let Some(option) = mode_option {
                if option["currentValue"] != desired {
                    self.call(
                        5,
                        "session/set_config_option",
                        json!({"sessionId":self.session,"configId":option["id"],"value":desired}),
                    )
                    .await?;
                }
            } else if session["modes"].is_object() && session["modes"]["currentModeId"] != desired {
                self.call(
                    5,
                    "session/set_mode",
                    json!({"sessionId":self.session,"modeId":desired}),
                )
                .await?;
            } else if agy && self.mode == Mode::ReadOnly && session["modes"].is_null() {
                bail!("This Antigravity CLI does not provide a read-only plan mode.");
            }
            if agy && let Some(model) = &request.model {
                self.call(
                    6,
                    "session/set_config_option",
                    json!({"sessionId":self.session,"configId":"model","value":model}),
                )
                .await?;
            }
            self.events
                .send(Event::Session(self.session.clone()))
                .await?;
            Ok::<_, anyhow::Error>(())
        };
        tokio::time::timeout(Duration::from_secs(60), setup)
            .await
            .context("Agent setup timed out. Check your CLI sign-in.")??;
        let response = self
            .call(
                3,
                "session/prompt",
                json!({"sessionId":self.session,
            "prompt":[{"type":"text","text":request.text}]}),
            )
            .await?;
        self.flush().await?;
        if let Some(usage) = response.get("usage") {
            self.events
                .send(Event::Usage {
                    input: usage["inputTokens"].as_u64().unwrap_or(0),
                    output: usage["outputTokens"].as_u64().unwrap_or(0),
                })
                .await?;
        }
        ensure!(
            response["stopReason"] == "end_turn",
            "Agent stopped: {}",
            response["stopReason"]
        );
        Ok(())
    }

    async fn send(&mut self, value: Value) -> Result<()> {
        let mut bytes = serde_json::to_vec(&value)?;
        bytes.push(b'\n');
        self.stdin.write_all(&bytes).await?;
        Ok(())
    }

    async fn call(&mut self, id: u64, method: &str, params: Value) -> Result<Value> {
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        let wait_idle = self.version == 2 && method == "session/prompt";
        let mut acknowledged = false;
        let mut idle = None;
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            let size = (&mut self.stdout)
                .take(8_388_609)
                .read_until(b'\n', &mut bytes)
                .await?;
            ensure!(
                size > 0,
                "ACP agent exited. Check that your CLI supports ACP and is signed in."
            );
            ensure!(size <= 8_388_608, "Oversized ACP response");
            let frame: Value = serde_json::from_slice(&bytes).context("Invalid ACP frame")?;
            let params = &frame["params"];
            let current = !self.session.is_empty() && params["sessionId"] == self.session;
            match frame["method"].as_str() {
                Some("session/update") if current => {
                    let update = &params["update"];
                    if wait_idle
                        && update["sessionUpdate"] == "state_update"
                        && update["state"] == "idle"
                    {
                        if !update["error"].is_null() {
                            bail!(
                                "Agent: {}",
                                update["error"]["message"].as_str().unwrap_or("Turn failed")
                            );
                        }
                        let outcome = json!({
                            "stopReason": update["stopReason"].as_str().unwrap_or("end_turn"),
                            "usage": update["usage"]
                        });
                        if acknowledged {
                            return Ok(outcome);
                        }
                        idle = Some(outcome);
                    } else {
                        self.update(update).await?;
                    }
                }
                Some("session/request_permission") => {
                    let outcome = self.permission(params, current).await?;
                    self.send(json!({
                        "jsonrpc": "2.0", "id": frame["id"], "result": {"outcome": outcome}
                    }))
                    .await?;
                }
                Some(_) if frame.get("id").is_some() => {
                    self.send(json!({
                        "jsonrpc": "2.0", "id": frame["id"],
                        "error": {"code": -32601, "message": "Unsupported client method"}
                    }))
                    .await?;
                }
                None if frame["id"] == id => {
                    if let Some(error) = frame.get("error") {
                        if error["code"] == -32000 {
                            bail!("Sign in to the ACP agent in a terminal, then try again.");
                        }
                        bail!(
                            "Agent: {}",
                            error["message"].as_str().unwrap_or("Request failed")
                        );
                    }
                    if !wait_idle || frame["result"]["stopReason"].is_string() {
                        return Ok(frame["result"].clone());
                    }
                    // ACP v2 sends an acknowledgement and an idle notification in either order.
                    if let Some(outcome) = idle.take() {
                        return Ok(outcome);
                    }
                    acknowledged = true;
                }
                _ => (), // Ignore replayed history during session/load.
            }
        }
    }

    async fn permission(&self, params: &Value, current: bool) -> Result<Value> {
        let options = params["options"]
            .as_array()
            .context("Missing permission options")?;
        let option = |kind: &str| {
            options
                .iter()
                .find(|o| o["kind"] == kind)
                .and_then(|o| o["optionId"].as_str())
        };
        let mut choice = option("reject_once");
        if current
            && self.mode != Mode::ReadOnly
            && let Some(allow) = option("allow_once")
        {
            let (answer, response) = oneshot::channel();
            let tool = params
                .get("toolCall")
                .or_else(|| params["subject"].get("toolCall"))
                .unwrap_or(&params["subject"]);
            if self.mode == Mode::Edits
                && tool["kind"] == "edit"
                && tool["locations"].as_array().is_some_and(|v| {
                    !v.is_empty()
                        && v.iter().all(|l| {
                            l["path"].as_str().is_some_and(|p| {
                                let path = std::path::Path::new(p);
                                path.is_relative()
                                    && path
                                        .components()
                                        .all(|c| matches!(c, std::path::Component::Normal(_)))
                            })
                        })
                })
            {
                return Ok(json!({"outcome":"selected","optionId":allow}));
            }
            self.events
                .send(Event::Approval {
                    name: params["title"]
                        .as_str()
                        .or_else(|| tool["title"].as_str())
                        .unwrap_or("Agent tool")
                        .into(),
                    args: json!({"details":params["description"],"tool":tool}),
                    answer,
                })
                .await?;
            if response.await.unwrap_or(false) {
                choice = Some(allow);
            }
        }
        Ok(match choice {
            Some(id) => json!({"outcome":"selected","optionId":id}),
            None => json!({"outcome":"cancelled"}),
        })
    }

    async fn flush(&mut self) -> Result<()> {
        if !self.text.is_empty() {
            self.events
                .send(Event::Message(std::mem::take(&mut self.text)))
                .await?;
        }
        Ok(())
    }

    async fn update(&mut self, update: &Value) -> Result<()> {
        match update["sessionUpdate"].as_str() {
            Some("agent_message") => {
                if let Some(content) = update["content"].as_array() {
                    self.text = content
                        .iter()
                        .filter_map(|b| b["text"].as_str())
                        .collect::<String>();
                }
            }
            Some("agent_message_chunk") => {
                if let Some(text) = update["content"]["text"].as_str() {
                    self.text.push_str(text);
                    self.events.send(Event::Delta(text.into())).await?;
                }
            }
            Some("tool_call" | "tool_call_update") => {
                let id = update["toolCallId"]
                    .as_str()
                    .context("Missing tool call ID")?;
                let tool = self.pending.entry(id.into()).or_insert_with(|| json!({}));
                for key in ["title", "rawInput", "rawOutput", "content", "status"] {
                    if let Some(v) = update.get(key) {
                        tool[key] = v.clone();
                    }
                }
                if matches!(tool["status"].as_str(), Some("completed" | "failed")) {
                    let tool = self.pending.remove(id).context("Missing tool")?;
                    self.flush().await?;
                    let output = tool.get("rawOutput").unwrap_or(&tool["content"]);
                    self.events
                        .send(Event::Tool {
                            name: tool["title"].as_str().unwrap_or("Tool").into(),
                            args: tool["rawInput"].clone(),
                            output: output
                                .as_str()
                                .map(String::from)
                                .unwrap_or_else(|| output.to_string()),
                            failed: tool["status"] == "failed",
                        })
                        .await?;
                }
            }
            _ => (),
        }
        Ok(())
    }
}
