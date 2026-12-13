//! Model discovery and streaming chat for OpenAI-compatible gateways.

mod sse;
mod stream;

use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::LazyLock;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use reqwest::header::{ACCEPT, HeaderValue, RETRY_AFTER};
use reqwest::{Client, Method, RequestBuilder, Response, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::sleep;
use zeroize::Zeroize;

pub struct Provider {
    /// API root including the version, for example `https://openrouter.ai/api/v1`.
    pub base_url: String,
    /// May be empty for a loopback server.
    pub api_key: String,
    /// Use Portkey authentication regardless of the gateway hostname.
    pub portkey: bool,
}

impl Drop for Provider {
    fn drop(&mut self) {
        self.api_key.zeroize();
    }
}

#[derive(Debug)]
pub struct Completion {
    /// Visible content and tool calls for the next turn, without reasoning.
    pub message: Value,
    pub calls: Vec<ToolCall>,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug, Default)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: &'a [Value],
    #[serde(skip_serializing_if = "<[Value]>::is_empty")]
    tools: &'a [Value],
    stream: bool,
    stream_options: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
}

#[derive(Deserialize)]
struct ModelList {
    data: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    id: String,
}

static CLIENT: LazyLock<reqwest::Result<Client>> = LazyLock::new(|| {
    Client::builder()
        .tls_backend_rustls()
        .no_proxy()
        .resolve_to_addrs(
            "localhost",
            &[
                (Ipv4Addr::LOCALHOST, 0).into(),
                (Ipv6Addr::LOCALHOST, 0).into(),
            ],
        )
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(90))
        .timeout(Duration::from_secs(600))
        .build()
});

/// Check the API root before saving it, without requiring a key or connecting.
pub fn validate_url(base_url: &str) -> Result<()> {
    parse_base_url(base_url).map(|_| ())
}

fn parse_base_url(base_url: &str) -> Result<(Url, bool)> {
    let url = Url::parse(base_url.trim().trim_end_matches('/'))
        .map_err(|_| anyhow!("Invalid provider base URL"))?;
    ensure!(
        url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "Provider base URL cannot contain credentials, a query, or a fragment"
    );
    let host = url.host_str().context("Missing provider hostname")?;
    let local = matches!(host, "localhost" | "[::1]")
        || host.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_loopback());
    ensure!(
        url.scheme() == "https" || (url.scheme() == "http" && local),
        "Provider must use HTTPS or loopback HTTP"
    );
    Ok((url, local))
}

impl Provider {
    pub async fn models(&self) -> Result<Vec<String>> {
        const MAX_BYTES: usize = 8 * 1024 * 1024;
        let request = self
            .request(Method::GET, &["models"])?
            .header(ACCEPT, "application/json");
        let mut response = send(request).await?;
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
            ensure!(
                body.len() + chunk.len() <= MAX_BYTES,
                "Provider model list exceeds 8 MiB"
            );
            body.extend_from_slice(&chunk);
        }
        let list: ModelList =
            serde_json::from_slice(&body).map_err(|_| anyhow!("Invalid provider model list"))?;
        Ok(list.data.into_iter().map(|model| model.id).collect())
    }

    /// Streams visible text only. Dropping this future cancels the request.
    pub async fn complete(
        &self,
        model: &str,
        messages: &[Value],
        tools: &[Value],
        on_text: impl FnMut(&str) + Send,
    ) -> Result<Completion> {
        let request = self.chat_request(model, messages, tools)?;
        stream::read(send(request).await?, on_text).await
    }

    fn chat_request(
        &self,
        model: &str,
        messages: &[Value],
        tools: &[Value],
    ) -> Result<RequestBuilder> {
        let (url, _) = parse_base_url(&self.base_url)?;
        let openrouter = matches!(url.host_str(), Some("openrouter.ai" | "eu.openrouter.ai"));
        Ok(self
            .request(Method::POST, &["chat", "completions"])?
            .header(ACCEPT, "text/event-stream")
            .json(&ChatRequest {
                model,
                messages,
                tools,
                stream: true,
                stream_options: json!({"include_usage": true}),
                provider: openrouter.then(|| json!({"zdr": true, "data_collection": "deny"})),
                max_tokens: openrouter.then_some(8192),
            }))
    }

    fn request(&self, method: Method, path: &[&str]) -> Result<RequestBuilder> {
        let (mut url, local) = parse_base_url(&self.base_url)?;
        let key = self.api_key.trim();
        ensure!(local || !key.is_empty(), "Missing provider API key");
        url.path_segments_mut()
            .map_err(|_| anyhow!("Invalid provider path"))?
            .pop_if_empty()
            .extend(path);

        let client = CLIENT
            .as_ref()
            .map_err(|_| anyhow!("Could not initialize provider client"))?;
        let mut request = client.request(method, url);
        if key.is_empty() {
            return Ok(request);
        }
        if self.portkey {
            let mut header =
                HeaderValue::from_str(key).map_err(|_| anyhow!("Invalid Portkey API key"))?;
            header.set_sensitive(true);
            request = request.header("x-portkey-api-key", header);
        } else {
            request = request.bearer_auth(key);
        }
        Ok(request)
    }
}

// Only retry before handing the response to the stream reader. Replaying a
// partial completion could deliver text or tool calls more than once.
async fn send(builder: RequestBuilder) -> Result<Response> {
    let (client, request) = builder.build_split();
    let request = request.map_err(|_| anyhow!("Invalid provider request"))?;
    let mut delays = [Duration::from_millis(250), Duration::from_secs(1)].into_iter();
    loop {
        let delay = delays.next();
        let request = request
            .try_clone()
            .context("Could not copy provider request")?;
        match client.execute(request).await {
            Ok(response) if response.status().is_success() => return Ok(response),
            Ok(response) => {
                let status = response.status().as_u16();
                if matches!(status, 408 | 429 | 500 | 502 | 503 | 504 | 529)
                    && let Some(delay) = delay
                {
                    let wait = response
                        .headers()
                        .get(RETRY_AFTER)
                        .and_then(|v| v.to_str().ok()?.parse().ok())
                        .map(Duration::from_secs)
                        .unwrap_or(delay);
                    if wait <= Duration::from_secs(10) {
                        drop(response);
                        sleep(wait).await;
                        continue;
                    }
                }
                // A gateway's error body can echo keys, prompts or internal details.
                bail!("Provider returned HTTP {}", response.status());
            }
            Err(error) => {
                if let Some(delay) = delay
                    && (error.is_connect() || error.is_timeout() || error.is_request())
                {
                    sleep(delay).await;
                    continue;
                }
                return Err(transport_error(error));
            }
        }
    }
}

fn transport_error(error: reqwest::Error) -> anyhow::Error {
    if error.is_timeout() {
        anyhow!("Provider request timed out")
    } else if error.is_connect() {
        anyhow!("Could not connect to provider")
    } else {
        anyhow!("Provider connection failed")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(base: &str, key: &str, portkey: bool) -> Result<reqwest::Request> {
        Ok(Provider {
            base_url: base.into(),
            api_key: key.into(),
            portkey,
        }
        .request(Method::POST, &["chat", "completions"])?
        .build()?)
    }

    #[test]
    fn openrouter_keeps_privacy_preferences_on_tool_rounds() -> Result<()> {
        for host in ["openrouter.ai", "eu.openrouter.ai", "gateway.example.org"] {
            let provider = Provider {
                base_url: format!("https://{host}/api/v1"),
                api_key: "test-key".into(),
                portkey: false,
            };
            let tool = json!({"role":"tool","content":"approved output","tool_call_id":"abc"});
            let request = provider
                .chat_request("openai/gpt-4.1-mini", &[tool], &[])?
                .build()?;
            let payload: Value =
                serde_json::from_slice(request.body().unwrap().as_bytes().unwrap())?;
            assert_eq!(request.url().path(), "/api/v1/chat/completions");
            if host == "gateway.example.org" {
                assert!(payload.get("provider").is_none());
                assert!(payload.get("max_tokens").is_none());
            } else {
                assert_eq!(
                    payload["provider"],
                    json!({"zdr":true,"data_collection":"deny"})
                );
                assert_eq!(payload["max_tokens"], 8192);
            }
        }
        Ok(())
    }

    #[test]
    fn gateway_requests_preserve_api_prefix_and_use_the_right_key_header() {
        let router = build("https://api.portkey.ai/api/v1/", "test-key", false).unwrap();
        assert_eq!(
            router.url().as_str(),
            "https://api.portkey.ai/api/v1/chat/completions"
        );
        assert_eq!(router.headers()["authorization"], "Bearer test-key");
        assert!(router.headers()["authorization"].is_sensitive());
        assert!(!router.headers().contains_key("x-portkey-api-key"));

        let portkey = build("https://custom.example.org/v1", "test-key", true).unwrap();
        assert_eq!(portkey.url().path(), "/v1/chat/completions");
        assert_eq!(portkey.headers()["x-portkey-api-key"], "test-key");
        assert!(portkey.headers()["x-portkey-api-key"].is_sensitive());
        assert!(!portkey.headers().contains_key("authorization"));
        assert!(!format!("{portkey:?}").contains("test-key"));
    }

    #[test]
    fn only_allow_https_or_loopback_http() {
        for base in [
            "http://127.0.0.2/v1",
            "http://localhost:8080/v1",
            "http://[::1]:1234/v1",
        ] {
            validate_url(base).unwrap();
            let request = build(base, "", false).unwrap();
            assert!(!request.headers().contains_key("authorization"));
        }
        for base in [
            "http://example.org/v1",
            "http://localhost.example.org/v1",
            "http://127.0.0.1.example.org/v1",
            "http://[::]/v1",
            "http://localhost@example.org/v1",
            "https://test:pass@example.org/v1",
            "file:///v1",
            "https://example.org/v1?foo=bar",
            "https://example.org/#frag",
        ] {
            assert!(validate_url(base).is_err(), "{base}");
            assert!(build(base, "test-key", true).is_err(), "{base}");
        }
        validate_url("https://example.org/v1").unwrap();
        assert!(build("https://example.org/v1", "", false).is_err());
    }
}
