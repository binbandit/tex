use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{env, os::unix::fs::PermissionsExt, path::PathBuf};
use tex_protocol::{Event, Request};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Codex,
    Claude,
    Gemini,
    Antigravity,
    Gateway,
}

#[derive(Serialize)]
pub struct Installation {
    pub agent: Agent,
    pub path: Option<PathBuf>,
}

pub(crate) fn find_cli(name: &str) -> Option<PathBuf> {
    let mut dirs = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect::<Vec<_>>();
    if let Some(home) = env::var_os("HOME") {
        dirs.extend(
            [
                ".local/bin",
                ".bun/bin",
                ".local/share/mise/shims",
                ".volta/bin",
                ".npm-global/bin",
            ]
            .map(|p| PathBuf::from(&home).join(p)),
        );
    }
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    dirs.into_iter()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|file| {
            file.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

impl Agent {
    pub fn installations() -> Vec<Installation> {
        [Self::Codex, Self::Claude, Self::Gemini, Self::Antigravity]
            .into_iter()
            .map(|agent| Installation {
                agent,
                path: agent.find(),
            })
            .collect()
    }

    pub fn find(self) -> Option<PathBuf> {
        let name = match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Gemini => "gemini",
            Self::Antigravity => "agy",
            Self::Gateway => return None,
        };
        find_cli(name)
    }

    pub async fn run(
        self,
        request: Request,
        events: mpsc::Sender<Event>,
        cancel: CancellationToken,
    ) -> Result<()> {
        ensure!(!cancel.is_cancelled(), "Run cancelled");
        match self {
            Self::Gateway => anyhow::bail!("A gateway cannot be run as a CLI"),
            Self::Codex => tex_codex::run(request, events, cancel).await,
            Self::Claude => tex_claude::run(request, events, cancel).await,
            Self::Gemini => tex_acp::run(tex_acp::Cli::Gemini, request, events, cancel).await,
            Self::Antigravity => {
                tex_acp::run(tex_acp::Cli::Antigravity, request, events, cancel).await
            }
        }
    }
}
