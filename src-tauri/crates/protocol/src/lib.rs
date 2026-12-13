//! The app owns the conversation and review UI. Installed agents own authentication and tools.
use std::{env, path::PathBuf, process::Stdio};
use tokio::process::{Child, Command};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Agent,
    ReadOnly,
    Edits,
}

#[derive(Debug, Clone)]
pub struct Request {
    pub executable: PathBuf,
    pub cwd: PathBuf,
    pub text: String,
    pub model: Option<String>,
    pub resume: Option<String>,
    pub mode: Mode,
}

#[derive(Debug)]
pub enum Event {
    Session(String),
    Delta(String),
    Message(String),
    Tool {
        name: String,
        args: serde_json::Value,
        output: String,
        failed: bool,
    },
    Approval {
        name: String,
        args: serde_json::Value,
        answer: tokio::sync::oneshot::Sender<bool>,
    },
    Delegate {
        args: serde_json::Value,
        answer: tokio::sync::oneshot::Sender<String>,
    },
    Usage {
        input: u64,
        output: u64,
    },
    Notice(String),
}

pub fn command(request: &Request) -> Command {
    let mut cmd = Command::new(&request.executable);
    cmd.current_dir(&request.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    // A desktop launch should not pass unrelated service credentials or
    // project-specific shell configuration to agents and their child tools.
    cmd.env_clear();
    for name in [
        "HOME",
        "USER",
        "LOGNAME",
        "SHELL",
        "TMPDIR",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "TZ",
        "CODEX_HOME",
        "CLAUDE_CONFIG_DIR",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
        "XDG_RUNTIME_DIR",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
    ] {
        if let Some(value) = env::var_os(name) {
            cmd.env(name, value);
        }
    }
    let mut paths: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|path| path.is_absolute())
        .collect();
    if let Some(dir) = request.executable.parent() {
        paths.push(dir.into());
    }
    paths.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    if let Ok(path) = env::join_paths(paths) {
        cmd.env("PATH", path);
    }
    cmd.env("DO_NOT_TRACK", "1")
        .env("DISABLE_TELEMETRY", "1")
        .env("DISABLE_ERROR_REPORTING", "1");
    cmd
}

pub async fn terminate(child: &mut Child) {
    #[cfg(unix)]
    if let Some(pid) = child
        .id()
        .and_then(|id| rustix::process::Pid::from_raw(id as i32))
    {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
}
