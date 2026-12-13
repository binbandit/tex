use std::collections::HashMap;
use std::future::poll_fn;
use std::pin::Pin;
use std::task::Poll;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use tex_protocol::{Event, Mode};
use tokio::sync::{mpsc::Sender, oneshot};

struct Pending {
    input: Value,
    answer: oneshot::Receiver<bool>,
}

#[derive(Default)]
pub(super) struct Approvals {
    pending: HashMap<String, Pending>,
}

impl Approvals {
    pub(super) async fn request(
        &mut self,
        frame: &Value,
        mode: Mode,
        events: &Sender<Event>,
    ) -> Result<Option<Value>> {
        let id = frame["request_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("missing Claude control request ID")?;
        ensure!(
            !self.pending.contains_key(id),
            "duplicate Claude approval ID"
        );
        let request = &frame["request"];
        if request["subtype"] != "can_use_tool" {
            return Ok(Some(json!({
                "type": "control_response",
                "response": {"subtype":"error","request_id":id,"error":"Unsupported control request"}
            })));
        }
        let name = request["tool_name"]
            .as_str()
            .context("missing Claude tool name")?;
        let input = &request["input"];
        ensure!(input.is_object(), "invalid Claude tool input");
        if mode == Mode::ReadOnly {
            return Ok(Some(decision(id, false, input)));
        }
        ensure!(self.pending.len() < 32, "too many pending Claude approvals");
        let (answer, receiver) = oneshot::channel();
        events
            .send(Event::Approval {
                name: name.to_owned(),
                args: input.clone(),
                answer,
            })
            .await?;
        self.pending.insert(
            id.to_owned(),
            Pending {
                input: input.clone(),
                answer: receiver,
            },
        );
        Ok(None)
    }

    pub(super) fn cancel(&mut self, frame: &Value) {
        if let Some(id) = frame["request_id"].as_str() {
            self.pending.remove(id);
        }
    }

    // Claude can cancel a prompt or ask about another tool while the user
    // decides. Keep all receivers local to this turn and keep reading stdout.
    pub(super) async fn next(&mut self) -> Value {
        let (id, response) = poll_fn(|cx| {
            for (id, pending) in &mut self.pending {
                if let Poll::Ready(answer) = Pin::new(&mut pending.answer).poll(cx) {
                    let response = decision(id, answer.unwrap_or(false), &pending.input);
                    return Poll::Ready((id.clone(), response));
                }
            }
            Poll::Pending
        })
        .await;
        self.pending.remove(&id);
        response
    }
}

fn decision(id: &str, allowed: bool, input: &Value) -> Value {
    let response = if allowed {
        json!({"behavior":"allow","updatedInput":input})
    } else {
        json!({"behavior":"deny","message":"Permission denied by the host."})
    };
    json!({
        "type":"control_response",
        "response":{"subtype":"success","request_id":id,"response":response}
    })
}
