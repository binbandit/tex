use anyhow::{Result, ensure};

const MAX_EVENT_BYTES: usize = 1024 * 1024;

#[derive(Default)]
pub(super) struct Event {
    pub data: Vec<u8>,
    pub error: bool,
}

/// Keep bytes until the whole event is available. HTTP chunks can split a
/// UTF-8 character, a CRLF pair or a JSON payload at any byte.
#[derive(Default)]
pub(super) struct Decoder {
    line: Vec<u8>,
    event: Event,
    after_cr: bool,
}

impl Decoder {
    pub fn push(&mut self, byte: u8) -> Result<Option<Event>> {
        let after_cr = self.after_cr;
        self.after_cr = byte == b'\r';
        if after_cr && byte == b'\n' {
            return Ok(None);
        }
        if !matches!(byte, b'\r' | b'\n') {
            ensure!(
                self.line.len() + self.event.data.len() < MAX_EVENT_BYTES,
                "Provider SSE event exceeds 1 MiB"
            );
            self.line.push(byte);
            return Ok(None);
        }

        let line = self
            .line
            .strip_prefix(b"\xef\xbb\xbf")
            .unwrap_or(&self.line);
        if line.is_empty() {
            self.line.clear();
            let event = std::mem::take(&mut self.event);
            return Ok((event.error || !event.data.is_empty()).then_some(event));
        }
        if let Some(data) = line.strip_prefix(b"data:") {
            self.event
                .data
                .extend_from_slice(data.strip_prefix(b" ").unwrap_or(data));
            self.event.data.push(b'\n');
        } else if let Some(name) = line.strip_prefix(b"event:") {
            self.event.error = name.trim_ascii() == b"error";
        }
        self.line.clear();
        Ok(None)
    }
}
