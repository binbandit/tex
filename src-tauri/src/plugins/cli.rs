use super::PluginFiles;
use crate::agents::Agent;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use tex_protocol::{Event, Request};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadRequest {
    tex_plugin_read: Document,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    path: String,
}

/// A CLI can request a linked document with one final message, then resume its own session.
pub async fn run_cli(
    agent: Agent,
    mut request: Request,
    events: mpsc::Sender<Event>,
    cancel: CancellationToken,
    files: PluginFiles,
) -> Result<()> {
    if files.is_empty() {
        return agent.run(request, events, cancel).await;
    }
    for _ in 0..16 {
        let (tx, mut rx) = mpsc::channel(64);
        let child = cancel.child_token();
        let job = tokio::spawn(agent.run(request.clone(), tx, child.clone()));
        let mut pending = None;
        while let Some(event) = rx.recv().await {
            if matches!(
                event,
                Event::Message(_) | Event::Delta(_) | Event::Tool { .. } | Event::Approval { .. }
            ) && let Some((_, text)) = pending.take()
            {
                events.send(Event::Message(text)).await?;
            }
            match event {
                Event::Session(ref session) => request.resume = Some(session.clone()),
                Event::Message(text)
                    if let Ok(read) = serde_json::from_str::<ReadRequest>(text.trim()) =>
                {
                    pending = Some((read.tex_plugin_read.path, text));
                    continue;
                }
                _ => (),
            }
            if events.send(event).await.is_err() {
                child.cancel();
                break;
            }
        }
        job.await??;
        let Some((path, _)) = pending else {
            return Ok(());
        };
        events.send(Event::Message(String::new())).await?;
        ensure!(
            request.resume.is_some(),
            "This CLI cannot resume after plugin reads"
        );
        let text = tokio::select! {
            biased;
            _=cancel.cancelled()=>return Ok(()),
            result=tex_gateway::read_plugin(&files,&path,&events)=>result.context("Plugin read failed")?,
        };
        request.text = format!(
            "Resume the original task with this plugin reference. Keep observing Tex permissions.\n{path}\n{text}"
        );
    }
    anyhow::bail!("Reached the CLI plugin reference limit")
}
