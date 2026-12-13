use std::collections::{HashMap, HashSet};

use anyhow::{Result, bail, ensure};
use futures_util::future::select_all;
use serde_json::{Value, json};
use tex_protocol::{Event, Mode};
use tokio::sync::{mpsc::Sender, oneshot};

use crate::{Rpc, explanation, notice, unsupported};

struct Pending {
    id: Value,
    permissions: Option<Value>,
    answer: oneshot::Receiver<bool>,
}

fn decision(id: Value, permissions: Option<Value>, accepted: bool) -> Value {
    let result = if let Some(permissions) = permissions {
        json!({"scope":"turn", "permissions": if accepted { permissions } else { json!({}) }})
    } else {
        json!({"decision": if accepted { "accept" } else { "decline" }})
    };
    json!({"id":id,"result":result})
}

#[derive(Default)]
struct Items {
    // Approval requests can refer to the command or patch by item ID alone.
    started: HashMap<String, Value>,
    completed: HashSet<String>,
    messages: HashMap<String, String>,
    command_output: HashMap<String, String>,
}

impl Rpc {
    pub(super) async fn listen(
        &mut self,
        thread: &str,
        turn: &str,
        mode: Mode,
        events: &Sender<Event>,
    ) -> Result<()> {
        let mut items = Items::default();
        let mut pending: Vec<Pending> = Vec::new();
        loop {
            // Keep reading while the user reviews a request. Other approvals
            // can arrive, resolve or be answered in a different order.
            let message = tokio::select! {
                line = self.read() => line?,
                (answer, index, _) = async {
                    select_all(pending.iter_mut().map(|p| &mut p.answer)).await
                }, if !pending.is_empty() => {
                    let request = pending.swap_remove(index);
                    self.write(decision(request.id, request.permissions, answer.unwrap_or(false))).await?;
                    continue;
                }
            };
            let Some(method) = message["method"].as_str() else {
                continue;
            };
            let params = &message["params"];
            let same_thread = params["threadId"] == thread;
            let same_turn = same_thread && params["turnId"] == turn;
            if let Some(id) = message.get("id") {
                let name = match method {
                    "item/commandExecution/requestApproval" => "shell",
                    "item/fileChange/requestApproval" => "edit",
                    "item/permissions/requestApproval" => "permissions",
                    _ => {
                        self.write(unsupported(id)).await?;
                        continue;
                    }
                };
                let permissions = (name == "permissions").then(|| params["permissions"].clone());
                if !same_turn || mode == Mode::ReadOnly {
                    self.write(decision(id.clone(), permissions, false)).await?;
                    continue;
                }
                ensure!(pending.len() < 64, "Too many pending Codex approvals");
                ensure!(
                    !pending.iter().any(|p| p.id == *id),
                    "Duplicate Codex approval id"
                );
                let args = items.approval_args(params);
                let (answer, receiver) = oneshot::channel();
                events
                    .send(Event::Approval {
                        name: name.into(),
                        args,
                        answer,
                    })
                    .await?;
                pending.push(Pending {
                    id: id.clone(),
                    permissions,
                    answer: receiver,
                });
                continue;
            }
            if !params["threadId"].is_null() && !same_thread
                || !params["turnId"].is_null() && params["turnId"] != turn
            {
                continue;
            }
            match method {
                "warning" | "error" => notice(method, params, events).await?,
                "serverRequest/resolved" if same_thread => {
                    pending.retain(|p| p.id != params["requestId"])
                }
                "turn/completed" if same_thread && params["turn"]["id"] == turn => {
                    return items.finish(&params["turn"], events).await;
                }
                _ if same_turn => {
                    if let Some(event) = items.notification(method, params) {
                        events.send(event).await?;
                    }
                }
                _ => {}
            }
        }
    }
}

impl Items {
    fn approval_args(&self, params: &Value) -> Value {
        let item = params["itemId"]
            .as_str()
            .and_then(|id| self.started.get(id));
        let mut args = json!({});
        for key in [
            "command",
            "cwd",
            "kind",
            "changes",
            "grantRoot",
            "reason",
            "networkApprovalContext",
            "permissions",
        ] {
            if let Some(value) = params
                .get(key)
                .filter(|v| !v.is_null())
                .or_else(|| item.and_then(|i| i.get(key)))
            {
                args[key] = value.clone();
            }
        }
        args
    }

    fn notification(&mut self, method: &str, params: &Value) -> Option<Event> {
        let item = &params["item"];
        match method {
            "item/started"
                if matches!(
                    item["type"].as_str(),
                    Some("commandExecution" | "fileChange")
                ) =>
            {
                self.started
                    .insert(item["id"].as_str()?.into(), item.clone());
            }
            "item/fileChange/patchUpdated" => {
                let entry = self
                    .started
                    .entry(params["itemId"].as_str()?.into())
                    .or_default();
                entry["changes"] = params["changes"].clone();
            }
            "item/commandExecution/outputDelta" => {
                // The completed item's aggregatedOutput is nullable. Only
                // buffer a bounded fallback while the command runs.
                const LIMIT: usize = 64 * 1024;
                let delta = params["delta"].as_str()?;
                let id = params["itemId"].as_str()?;
                let output = self.command_output.entry(id.into()).or_default();
                if output.len() < LIMIT {
                    let end = delta.floor_char_boundary(LIMIT - output.len());
                    output.push_str(&delta[..end]);
                    if end < delta.len() {
                        output.push('…');
                    }
                }
            }
            "item/agentMessage/delta" => {
                let delta = params["delta"].as_str().filter(|s| !s.is_empty())?;
                let id = params["itemId"].as_str()?;
                self.messages
                    .entry(id.to_owned())
                    .or_default()
                    .push_str(delta);
                return Some(Event::Delta(delta.to_owned()));
            }
            "item/completed" => return self.complete(item),
            "thread/tokenUsage/updated" => {
                let usage = &params["tokenUsage"];
                let counts = usage.get("total").unwrap_or(&usage["last"]);
                return Some(Event::Usage {
                    input: counts["inputTokens"].as_u64()?,
                    output: counts["outputTokens"].as_u64()?,
                });
            }
            _ => {}
        }
        None
    }

    fn complete(&mut self, item: &Value) -> Option<Event> {
        let id = item["id"].as_str()?;
        if !self.completed.insert(id.to_owned()) {
            return None;
        }
        let started = self.started.remove(id).unwrap_or_default();
        let field = |key: &str| item.get(key).unwrap_or(&started[key]);
        let failed = item["status"] == "failed" || item["status"] == "declined";
        match item["type"].as_str()? {
            "agentMessage" => {
                let partial = self.messages.remove(id);
                let text = item["text"].as_str().map(String::from).or(partial)?;
                (!text.is_empty()).then_some(Event::Message(text))
            }
            "commandExecution" => {
                let buffered = self.command_output.remove(id).unwrap_or_default();
                Some(Event::Tool {
                    name: "shell".into(),
                    args: json!({"command":field("command"), "cwd":field("cwd"), "exitCode":item["exitCode"]}),
                    output: item["aggregatedOutput"]
                        .as_str()
                        .map(String::from)
                        .unwrap_or(buffered),
                    failed: failed || item["exitCode"].as_i64().is_some_and(|code| code != 0),
                })
            }
            "fileChange" => Some(Event::Tool {
                name: "edit".into(),
                args: json!({"changes":field("changes")}),
                output: item["status"].as_str().unwrap_or_default().into(),
                failed,
            }),
            _ => None,
        }
    }

    async fn finish(mut self, turn: &Value, events: &Sender<Event>) -> Result<()> {
        match turn["status"].as_str() {
            Some("completed") => {}
            Some("failed") => bail!("Codex turn failed: {}", explanation(&turn["error"])),
            Some("interrupted") => bail!("Codex turn was interrupted"),
            _ => bail!("Unexpected Codex turn status"),
        }
        // Some versions include completed items again in the terminal turn.
        if let Some(items) = turn["items"].as_array() {
            for item in items {
                if let Some(event) = self.complete(item) {
                    events.send(event).await?;
                }
            }
        }
        for message in self.messages.into_values() {
            events.send(Event::Message(message)).await?;
        }
        Ok(())
    }
}
