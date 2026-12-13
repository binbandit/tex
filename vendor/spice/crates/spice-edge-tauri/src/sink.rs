use anyhow::anyhow;
use spice_edge::FrameSink;
use tauri::ipc::{Channel, InvokeResponseBody};
use tokio::sync::mpsc::{self, UnboundedReceiver, error::TryRecvError};

/// Frames already waiting when the pump wakes ride along in one JSON array, up to this size. A channel
/// message costs one `evaluateJavaScript` (plus a fetch round trip above 8 KiB), so sending what is queued
/// together raises throughput without delaying a lone frame (on WKWebView, 64 B events went from 77 k/s
/// unbatched to 1.1 M/s, while unbatched floods of 200 k events stalled).
pub(crate) const MAX_BATCH_BYTES: usize = 64 * 1024;

/// A webview's queue: emitters and repliers never wait on the webview.
pub(crate) struct ChannelSink {
    queue: mpsc::UnboundedSender<String>,
}

impl ChannelSink {
    pub(crate) fn spawn(channel: Channel<InvokeResponseBody>) -> Self {
        let (queue, frames) = mpsc::unbounded_channel();
        tauri::async_runtime::spawn(pump(frames, channel));
        Self { queue }
    }
}

impl FrameSink for ChannelSink {
    fn send(&self, frame: String) -> anyhow::Result<()> {
        self.queue
            .send(frame)
            .map_err(|_| anyhow!("the webview's channel is closed"))
    }
}

// Ends when the channel refuses a message (its webview is gone), which drops the queue's receiver, so the
// next send fails and the hub forgets the sink.
async fn pump(mut frames: UnboundedReceiver<String>, channel: Channel<InvokeResponseBody>) {
    while let Some(first) = frames.recv().await {
        let message = drain_batch(first, &mut frames);
        if channel.send(InvokeResponseBody::Json(message)).is_err() {
            break;
        }
    }
}

/// `first` alone, or `[first, ...]` with every frame already queued, until the batch passes the cap.
pub(crate) fn drain_batch(first: String, frames: &mut UnboundedReceiver<String>) -> String {
    let mut next = match frames.try_recv() {
        Ok(frame) => frame,
        Err(TryRecvError::Empty | TryRecvError::Disconnected) => return first,
    };
    let mut batch = String::with_capacity(first.len() + next.len() + 3);
    batch.push('[');
    batch.push_str(&first);
    loop {
        batch.push(',');
        batch.push_str(&next);
        if batch.len() >= MAX_BATCH_BYTES {
            break;
        }
        match frames.try_recv() {
            Ok(frame) => next = frame,
            Err(_) => break,
        }
    }
    batch.push(']');
    batch
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_frames_join_one_array_and_a_lone_frame_stays_bare() {
        let (queue, mut frames) = mpsc::unbounded_channel();
        assert_eq!(
            drain_batch("{\"a\":1}".to_owned(), &mut frames),
            "{\"a\":1}"
        );
        for frame in ["{\"b\":2}", "{\"c\":3}"] {
            assert!(queue.send(frame.to_owned()).is_ok());
        }
        assert_eq!(
            drain_batch("{\"a\":1}".to_owned(), &mut frames),
            "[{\"a\":1},{\"b\":2},{\"c\":3}]"
        );
    }

    #[test]
    fn a_batch_stops_growing_past_the_size_cap() {
        let (queue, mut frames) = mpsc::unbounded_channel();
        let big = format!("\"{}\"", "x".repeat(MAX_BATCH_BYTES));
        for frame in [big.as_str(), "1", "2"] {
            assert!(queue.send(frame.to_owned()).is_ok());
        }
        let batch = drain_batch("0".to_owned(), &mut frames);
        assert!(batch.starts_with("[0,\"x") && batch.ends_with("\"]"));
        assert_eq!(drain_batch("3".to_owned(), &mut frames), "[3,1,2]");
    }
}
