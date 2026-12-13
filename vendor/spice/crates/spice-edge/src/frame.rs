use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::brand::CHANNEL_PREFIX as PREFIX;

/// One message on a link, in Spice's frame wire format (`@usespice/transport-frames` reads and writes the same).
///
/// A `reply` with `ok: true` carries the edge's envelope in `v`. A reply with `ok: false` means the call
/// never reached a handler (nobody serves the channel) and `v` is an error string; clients reject with it
/// and ask the probe channel what went wrong.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "lowercase")]
pub enum Frame {
    /// A request for the handler of `ch`; `id` pairs it with its reply.
    Call {
        /// Chosen by the client, unique among its calls in flight.
        id: u64,
        /// `spice-rpc:<edge>:m:<method>` or `spice-rpc:<edge>:probe`.
        ch: String,
        /// The arguments. JSON links drop an undefined payload, so a missing `p` reads as null.
        #[serde(default)]
        p: Value,
    },
    /// The answer to call `id`.
    Reply {
        /// The call's id.
        id: u64,
        /// Whether a handler answered (`v` is its envelope) or the call missed (`v` is an error string).
        ok: bool,
        /// The envelope, or the miss text.
        #[serde(default)]
        v: Value,
    },
    /// A broadcast on `spice-rpc:<edge>:e:<event>`.
    Event {
        /// The event channel.
        ch: String,
        /// The event payload.
        #[serde(default)]
        p: Value,
    },
}

/// The frames in one received message, lone or batched (a JSON array), without the malformed ones.
///
/// Matches `framesOf` in `@usespice/transport-frames`: a bad entry is dropped, the rest of its batch is kept.
pub fn frames_of(message: Value) -> Vec<Frame> {
    match message {
        Value::Array(entries) => entries
            .into_iter()
            .filter_map(|entry| serde_json::from_value(entry).ok())
            .collect(),
        single => serde_json::from_value(single).into_iter().collect(),
    }
}

/// `spice-rpc:<edge>:m:<method>`.
pub fn method_channel(edge: &str, method: &str) -> String {
    format!("{PREFIX}{edge}:m:{method}")
}

/// `spice-rpc:<edge>:e:<event>`.
pub fn event_channel(edge: &str, event: &str) -> String {
    format!("{PREFIX}{edge}:e:{event}")
}

/// `spice-rpc:<edge>:probe`.
pub fn probe_channel(edge: &str) -> String {
    format!("{PREFIX}{edge}:probe")
}

/// The reply text for a channel nobody serves (shared with `@usespice/transport-frames`).
pub fn miss_detail(channel: &str) -> String {
    format!("no handler for {channel}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn channels_follow_the_spice_grammar() {
        assert_eq!(
            method_channel("project", "watch"),
            format!("{PREFIX}project:m:watch")
        );
        assert_eq!(
            event_channel("project", "page"),
            format!("{PREFIX}project:e:page")
        );
        assert_eq!(
            probe_channel("agent-shells"),
            format!("{PREFIX}agent-shells:probe")
        );
    }

    #[test]
    fn a_batch_keeps_its_good_frames() {
        let frames = frames_of(json!([
            {"k": "event", "ch": "a", "p": 1},
            {"k": "bogus"},
            {"k": "event", "ch": "b", "p": 2},
        ]));
        assert_eq!(frames.len(), 2);
        assert!(frames_of(json!("not a frame")).is_empty());
    }
}
