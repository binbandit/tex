use std::collections::HashMap;

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use tex_protocol::Event;
use tokio::sync::mpsc::Sender;

use crate::MAX_FRAME;

pub(super) struct Messages<'a> {
    events: &'a Sender<Event>,
    session_sent: bool,
    tools: HashMap<String, (String, Value)>,
    partial: String,
    last_message: String,
}

impl<'a> Messages<'a> {
    pub(super) fn new(events: &'a Sender<Event>) -> Self {
        Self {
            events,
            session_sent: false,
            tools: HashMap::new(),
            partial: String::new(),
            last_message: String::new(),
        }
    }

    async fn session(&mut self, frame: &Value, resume: Option<&str>) -> Result<()> {
        if !self.session_sent
            && let Some(id) = frame["session_id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .or(resume)
        {
            ensure!(
                id.len() <= 256 && !id.contains(char::is_control),
                "invalid Claude session ID"
            );
            self.events.send(Event::Session(id.to_owned())).await?;
            self.session_sent = true;
        }
        Ok(())
    }

    pub(super) async fn handle(&mut self, frame: &Value) -> Result<()> {
        if !frame["parent_tool_use_id"].is_null() || frame["isReplay"] == true {
            return Ok(());
        }
        self.session(frame, None).await?;
        match frame["type"].as_str() {
            Some("stream_event") => {
                let event = &frame["event"];
                let delta = &event["delta"];
                if event["type"] == "content_block_delta"
                    && delta["type"] == "text_delta"
                    && let Some(text) = delta["text"].as_str().filter(|s| !s.is_empty())
                {
                    ensure!(
                        self.partial.len() + text.len() <= MAX_FRAME as usize,
                        "Claude message too large"
                    );
                    self.partial.push_str(text);
                    self.events.send(Event::Delta(text.to_owned())).await?;
                }
            }
            Some("assistant") => {
                if !frame["error"].is_null() {
                    return Err(failure(frame));
                }
                let content = &frame["message"]["content"];
                let text = visible_text(content);
                if !text.is_empty() {
                    self.partial.clear();
                    self.last_message.clone_from(&text);
                    self.events.send(Event::Message(text)).await?;
                }
                for block in blocks(content).filter(|b| b["type"] == "tool_use") {
                    let id = block["id"].as_str().context("missing Claude tool ID")?;
                    let name = block["name"].as_str().context("missing Claude tool name")?;
                    ensure!(self.tools.len() < 256, "too many pending Claude tools");
                    self.tools
                        .insert(id.to_owned(), (name.to_owned(), block["input"].clone()));
                }
            }
            Some("user") => {
                for block in
                    blocks(&frame["message"]["content"]).filter(|b| b["type"] == "tool_result")
                {
                    let Some(id) = block["tool_use_id"].as_str() else {
                        continue;
                    };
                    if let Some((name, args)) = self.tools.remove(id) {
                        let mut output = visible_text(&block["content"]);
                        if output.len() > 64 * 1024 {
                            output.truncate(output.floor_char_boundary(64 * 1024));
                            output.push_str("\n[truncated]");
                        }
                        self.events
                            .send(Event::Tool {
                                name,
                                args,
                                output,
                                failed: block["is_error"] == true,
                            })
                            .await?;
                    }
                }
            }
            Some("error") => return Err(failure(frame)),
            Some("system") if frame["subtype"] == "status" && frame["status"] == "compacting" => {
                self.events
                    .send(Event::Notice(
                        "Claude is compacting the conversation.".into(),
                    ))
                    .await?;
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) async fn finish(&mut self, frame: &Value, resume: Option<&str>) -> Result<()> {
        self.session(frame, resume).await?;
        if frame["is_error"] == true || frame["subtype"].as_str().is_some_and(|s| s != "success") {
            return Err(failure(frame));
        }
        if !self.session_sent {
            bail!("Claude Code did not return a session ID");
        }
        // Normally result repeats the last complete assistant text. Some CLI
        // paths emit a result without a preceding assistant block.
        let text = frame["result"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.partial);
        if !text.is_empty() && (!self.partial.is_empty() || text != self.last_message) {
            self.events.send(Event::Message(text.to_owned())).await?;
        }
        let usage = &frame["usage"];
        if usage.is_object() {
            let tokens = |key: &str| usage[key].as_u64().unwrap_or_default();
            let input = tokens("input_tokens")
                .saturating_add(tokens("cache_creation_input_tokens"))
                .saturating_add(tokens("cache_read_input_tokens"));
            self.events
                .send(Event::Usage {
                    input,
                    output: tokens("output_tokens"),
                })
                .await?;
        }
        Ok(())
    }
}

fn blocks(content: &Value) -> impl Iterator<Item = &Value> {
    content.as_array().into_iter().flatten()
}

fn visible_text(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.to_owned();
    }
    blocks(content)
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

// Raw result/error fields can contain logs, tool arguments or credentials.
fn failure(frame: &Value) -> anyhow::Error {
    let message = match (
        frame["error"].as_str(),
        frame["api_error_status"].as_u64(),
        frame["subtype"].as_str(),
    ) {
        (Some("authentication_failed"), _, _) | (_, Some(401), _) => {
            "Claude Code needs sign-in. Run claude auth login in a terminal."
        }
        (Some("rate_limit"), _, _) | (_, Some(429), _) => "Claude Code reached its rate limit",
        (_, _, Some("error_max_turns")) => "Claude Code reached the turn limit",
        (_, _, Some("error_max_budget_usd")) => "Claude Code reached its budget limit",
        _ => "Claude Code could not complete this turn",
    };
    anyhow::anyhow!(message)
}
