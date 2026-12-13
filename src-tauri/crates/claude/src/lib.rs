//! One Claude Code stream-json turn per process. Claude owns tools and session storage.

mod approvals;
mod messages;

use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tex_protocol::{Event, Mode, Request, command, terminate};
use tokio::io::{self, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc::Sender;
use tokio_util::sync::CancellationToken;

use approvals::Approvals;
use messages::Messages;

const MAX_FRAME: u64 = 8 * 1024 * 1024;

fn claude(request: &Request) -> Result<Command> {
    let mut cmd = command(request);
    cmd.args([
        "--print",
        "--verbose",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--include-partial-messages",
        "--permission-prompt-tool",
        "stdio",
        "--permission-mode",
        match request.mode {
            Mode::Agent => "default",
            Mode::ReadOnly => "plan",
            Mode::Edits => "acceptEdits",
        },
    ]);

    match request.mode {
        Mode::Agent => {
            cmd.args([
                "--settings",
                r#"{"permissions":{"ask":["Bash","PowerShell","Edit","Write","NotebookEdit"]}}"#,
            ]);
        }
        Mode::ReadOnly | Mode::Edits => {
            // Plan mode alone can ask to leave the plan. Limit the available
            // tools as well, including on a resumed session.
            cmd.args([
                "--restricted",
                "--strict-mcp-config",
                "--tools",
                if request.mode == Mode::ReadOnly {
                    "Read,Glob,Grep"
                } else {
                    "Read,Glob,Grep,Edit,Write,NotebookEdit"
                },
            ]);
        }
    }
    for (flag, value) in [("--model", &request.model), ("--resume", &request.resume)] {
        if let Some(value) = value {
            ensure!(
                !value.trim().is_empty()
                    && !value.starts_with('-')
                    && !value.contains(char::is_control),
                "invalid Claude {flag} value"
            );
            cmd.arg(flag).arg(value);
        }
    }
    Ok(cmd)
}

/// Stream one turn, keeping stdin open for permission decisions until the result.
pub async fn run(request: Request, events: Sender<Event>, cancel: CancellationToken) -> Result<()> {
    ensure!(!cancel.is_cancelled(), "Claude turn cancelled");
    ensure!(!events.is_closed(), "Claude event receiver closed");
    let mut child = claude(&request)?
        .spawn()
        .context("cannot start Claude Code")?;
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(anyhow::anyhow!("Claude turn cancelled")),
        _ = events.closed() => Err(anyhow::anyhow!("Claude event receiver closed")),
        result = communicate(&mut child, &request, &events) => result,
    };
    if result.is_err() {
        terminate(&mut child).await;
    }
    result
}

async fn communicate(child: &mut Child, request: &Request, events: &Sender<Event>) -> Result<()> {
    let mut stderr = child.stderr.take().context("missing Claude stderr")?;
    let mut sink = io::sink();
    let mut turn = std::pin::pin!(exchange(child, request, events));
    // Diagnostic logs may contain private context. Drain without retaining them.
    tokio::select! {
        result = &mut turn => result,
        drained = io::copy(&mut stderr, &mut sink) => {
            drained?;
            turn.await
        }
    }
}

async fn send(stdin: &mut ChildStdin, message: Value) -> Result<()> {
    let mut bytes = serde_json::to_vec(&message)?;
    bytes.push(b'\n');
    stdin
        .write_all(&bytes)
        .await
        .context("cannot write to Claude Code")
}

async fn exchange(child: &mut Child, request: &Request, events: &Sender<Event>) -> Result<()> {
    let mut stdin = child.stdin.take().context("missing Claude stdin")?;
    let stdout = child.stdout.take().context("missing Claude stdout")?;
    let mut reader = BufReader::new(stdout).take(MAX_FRAME + 1);
    let mut messages = Messages::new(events);
    let mut approvals = Approvals::default();
    send(
        &mut stdin,
        json!({
            "type": "user",
            "session_id": request.resume.as_deref().unwrap_or_default(),
            "parent_tool_use_id": null,
            "message": {"role":"user", "content":request.text}
        }),
    )
    .await?;

    // read_until preserves a partial line when an approval wins the select.
    let mut line = Vec::new();
    loop {
        tokio::select! {
            response = approvals.next() => {
                send(&mut stdin, response).await?;
                continue;
            }
            read = reader.read_until(b'\n', &mut line) => {
                ensure!(read? != 0, "Claude Code closed its output before returning a result");
                ensure!(reader.limit() > 0, "Claude Code stream frame exceeds 8 MiB");
                reader.set_limit(MAX_FRAME + 1);
            }
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            line.clear();
            continue;
        }
        let frame: Value =
            serde_json::from_slice(&line).context("invalid Claude Code stream JSON")?;
        line.clear();
        match frame["type"].as_str() {
            Some("control_request") => {
                if let Some(response) = approvals.request(&frame, request.mode, events).await? {
                    send(&mut stdin, response).await?;
                }
            }
            Some("control_cancel_request") => approvals.cancel(&frame),
            Some("result") => {
                drop(stdin);
                messages.finish(&frame, request.resume.as_deref()).await?;
                break;
            }
            Some(_) => messages.handle(&frame).await?,
            None => bail!("missing Claude Code event type"),
        }
    }

    // Closing stdin ends the streaming session. Drain any trailing events so
    // the CLI can finish persisting the session before we report success.
    let status = tokio::time::timeout(Duration::from_secs(5), async {
        io::copy(reader.get_mut(), &mut io::sink()).await?;
        child.wait().await
    })
    .await
    .context("Claude Code did not exit after its result")??;
    ensure!(status.success(), "Claude Code exited with {status}");
    Ok(())
}
