use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, ensure};
use rustix::process::{Pid, Signal, kill_process_group};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::{MAX_OUTPUT, Outcome, Shell, bounded};

pub(super) async fn run(root: &Path, args: Shell, cancel: CancellationToken) -> Result<Outcome> {
    let seconds = args.timeout_secs.unwrap_or(30);
    ensure!(
        (1..=120).contains(&seconds),
        "timeout_secs must be 1 to 120"
    );
    ensure!(
        !args.command.trim().is_empty() && args.command.len() <= 32 * 1024,
        "expected a nonempty command up to 32 KiB"
    );

    let mut child = Command::new("/bin/sh")
        .arg("-c")
        .arg(args.command)
        .current_dir(root)
        .env_clear()
        .env(
            "PATH",
            "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
        )
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
        .context("cannot start shell")?;

    let group = ProcessGroup(
        child
            .id()
            .and_then(|id| Pid::from_raw(id as i32))
            .context("no shell PID")?,
    );
    let stdout = child.stdout.take().context("no shell stdout")?;
    let stderr = child.stderr.take().context("no shell stderr")?;
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(anyhow!("shell cancelled")),
        _ = tokio::time::sleep(Duration::from_secs(seconds)) => Err(anyhow!("shell timed out after {seconds}s")),
        result = async {
            let wait = async {
                let status = child.wait().await;
                // Background children can keep the output pipes open after the shell exits.
                drop(group);
                status
            };
            tokio::try_join!(wait, capture(stdout), capture(stderr))
        } => result.map_err(Into::into)
    };
    if result.is_err() && child.id().is_some() {
        let _ = child.kill().await;
    }
    let (status, stdout, stderr) = result?;
    let output = format!("{status}\nstdout:\n{stdout}\nstderr:\n{stderr}");
    Ok(Outcome {
        output: bounded(output, false),
        failed: !status.success(),
        change: None,
    })
}

// Also runs if the caller drops the execution future.
struct ProcessGroup(Pid);

impl Drop for ProcessGroup {
    fn drop(&mut self) {
        let _ = kill_process_group(self.0, Signal::KILL);
    }
}

// Continue draining both pipes even when we have enough output. Closing a
// full pipe early could change the command's exit status via SIGPIPE.
async fn capture(mut stream: impl AsyncRead + Unpin) -> io::Result<String> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        let n = stream.read(&mut buffer).await?;
        if n == 0 {
            return Ok(String::from_utf8_lossy(&bytes).into_owned());
        }
        let keep = n.min(MAX_OUTPUT + 1 - bytes.len());
        bytes.extend_from_slice(&buffer[..keep]);
    }
}
