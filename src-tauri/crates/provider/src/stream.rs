use std::collections::HashSet;

use anyhow::{Result, anyhow, bail, ensure};
use reqwest::Response;
use serde::{Deserialize, de::IgnoredAny};
use serde_json::{Value, json};

use crate::{Completion, ToolCall, sse, transport_error};

const MAX_STREAM_BYTES: usize = 32 * 1024 * 1024;
const MAX_CALLS: usize = 128;

#[derive(Deserialize)]
struct Chunk {
    #[serde(default)]
    choices: Vec<Choice>,
    usage: Option<Usage>,
    error: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct Usage {
    #[serde(alias = "input_tokens")]
    prompt_tokens: Option<u64>,
    #[serde(alias = "output_tokens")]
    completion_tokens: Option<u64>,
}

#[derive(Deserialize)]
struct Choice {
    #[serde(default)]
    index: u32,
    delta: Option<Delta>,
    finish_reason: Option<String>,
    error: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct Delta {
    content: Option<String>,
    tool_calls: Option<Vec<Fragment>>,
}

#[derive(Deserialize)]
struct Fragment {
    index: Option<usize>,
    id: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    function: Option<Function>,
}

#[derive(Deserialize)]
struct Function {
    name: Option<String>,
    arguments: Option<String>,
}

#[derive(Default)]
struct Assistant {
    content: String,
    calls: Vec<ToolCall>,
    input_tokens: u64,
    output_tokens: u64,
    finished: bool,
}

pub(super) async fn read(
    mut response: Response,
    mut on_text: impl FnMut(&str),
) -> Result<Completion> {
    let mut decoder = sse::Decoder::default();
    let mut assistant = Assistant::default();
    let mut received = 0;
    loop {
        let bytes = response.chunk().await.map_err(transport_error)?;
        // Some compatible servers close immediately after the last data line.
        let data = bytes.as_deref().unwrap_or(b"\n\n");
        received += data.len();
        ensure!(
            received <= MAX_STREAM_BYTES,
            "Provider stream exceeds 32 MiB"
        );
        for &byte in data {
            let Some(event) = decoder.push(byte)? else {
                continue;
            };
            let payload = event.data.trim_ascii();
            ensure!(!event.error, "Provider stream error");
            if payload == b"[DONE]" {
                return assistant.complete();
            }
            if !payload.is_empty() {
                assistant.apply(payload, &mut on_text)?;
            }
        }
        if bytes.is_none() {
            ensure!(
                assistant.finished,
                "Provider stream ended before completion"
            );
            return assistant.complete();
        }
    }
}

impl Assistant {
    fn apply(&mut self, data: &[u8], on_text: &mut impl FnMut(&str)) -> Result<()> {
        let chunk: Chunk = serde_json::from_slice(data).map_err(|err| {
            anyhow!(
                "Invalid provider event at line {}, column {}",
                err.line(),
                err.column()
            )
        })?;
        ensure!(chunk.error.is_none(), "Provider stream error");
        if let Some(usage) = chunk.usage {
            self.input_tokens = usage.prompt_tokens.unwrap_or(self.input_tokens);
            self.output_tokens = usage.completion_tokens.unwrap_or(self.output_tokens);
        }
        let Some(choice) = chunk.choices.into_iter().find(|c| c.index == 0) else {
            // Usage can arrive in a final chunk with an empty choices array.
            return Ok(());
        };
        ensure!(choice.error.is_none(), "Provider stream error");
        if let Some(delta) = choice.delta {
            if let Some(text) = delta.content.filter(|text| !text.is_empty()) {
                self.content.push_str(&text);
                on_text(&text);
            }
            if let Some(calls) = delta.tool_calls {
                for (position, fragment) in calls.into_iter().enumerate() {
                    self.merge_call(fragment.index.unwrap_or(position), fragment)?;
                }
            }
        }
        if let Some(reason) = choice.finish_reason {
            match reason.as_str() {
                "stop" => {}
                "tool_calls" => ensure!(!self.calls.is_empty(), "Provider omitted tool calls"),
                "length" => bail!("Provider reached its output token limit"),
                "content_filter" => bail!("Provider filtered the completion"),
                _ => bail!("Provider did not finish the completion normally"),
            }
            self.finished = true;
        }
        Ok(())
    }

    fn merge_call(&mut self, index: usize, fragment: Fragment) -> Result<()> {
        ensure!(index < MAX_CALLS, "Provider tool call index exceeds limit");
        ensure!(
            fragment
                .kind
                .as_deref()
                .is_none_or(|kind| kind == "function"),
            "Unsupported provider tool type"
        );
        if self.calls.len() <= index {
            self.calls.resize_with(index + 1, ToolCall::default);
        }
        let call = &mut self.calls[index];
        if let Some(id) = fragment.id {
            call.id.push_str(&id);
        }
        if let Some(function) = fragment.function {
            if let Some(name) = function.name {
                call.name.push_str(&name);
            }
            if let Some(arguments) = function.arguments {
                call.arguments.push_str(&arguments);
            }
        }
        Ok(())
    }

    fn complete(self) -> Result<Completion> {
        ensure!(
            !self.content.is_empty() || !self.calls.is_empty(),
            "Empty provider completion"
        );
        let mut message = json!({"role": "assistant", "content": null});
        if !self.content.is_empty() {
            message["content"] = Value::String(self.content);
        }
        if !self.calls.is_empty() {
            let mut ids = HashSet::new();
            let mut calls = Vec::with_capacity(self.calls.len());
            for call in &self.calls {
                ensure!(
                    !call.id.trim().is_empty() && !call.name.trim().is_empty(),
                    "Incomplete provider tool call"
                );
                ensure!(ids.insert(&call.id), "Duplicate provider tool call ID");
                calls.push(json!({
                    "id": call.id,
                    "type": "function",
                    "function": {"name": call.name, "arguments": call.arguments},
                }));
            }
            message["tool_calls"] = Value::Array(calls);
        }
        Ok(Completion {
            message,
            calls: self.calls,
            input_tokens: self.input_tokens,
            output_tokens: self.output_tokens,
        })
    }
}
