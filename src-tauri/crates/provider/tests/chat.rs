use std::time::Duration;

use serde_json::{Value, json};
use tex_provider::Provider;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tokio::time::{advance, pause, timeout};

const SSE: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
const OK: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\ndata: [DONE]\n\n";
const LIMIT: Duration = Duration::from_secs(5);

async fn fixture() -> (Provider, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider = Provider {
        base_url: format!("http://{}/api/v1/", listener.local_addr().unwrap()),
        api_key: String::new(),
        portkey: false,
    };
    (provider, listener)
}

async fn receive(listener: &TcpListener) -> (TcpStream, String, Value) {
    let (socket, _) = timeout(LIMIT, listener.accept()).await.unwrap().unwrap();
    let mut reader = BufReader::new(socket);
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert_ne!(reader.read_line(&mut headers).await.unwrap(), 0);
    }
    let length = headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse().unwrap())
        })
        .unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body).await.unwrap();
    let body = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap()
    };
    (reader.into_inner(), headers, body)
}

async fn reply(listener: &TcpListener, response: &str) -> (String, Value) {
    let (mut socket, headers, body) = receive(listener).await;
    socket.write_all(response.as_bytes()).await.unwrap();
    (headers, body)
}

#[tokio::test]
async fn model_discovery_and_chat_share_the_explicit_auth_and_api_root() {
    let (mut provider, listener) = fixture().await;
    provider.api_key = "fixture-key".into();
    let models = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n\
        {\"data\":[{\"id\":\"@provider/deployment\",\"name\":\"ignored\"},{\"id\":\"local\"}]}";
    let chat = format!("{SSE}{OK}");
    for portkey in [true, false] {
        provider.portkey = portkey;
        let (result, (get, body)) = tokio::join!(provider.models(), reply(&listener, models));
        assert_eq!(result.unwrap(), ["@provider/deployment", "local"]);
        assert!(get.starts_with("GET /api/v1/models HTTP/1.1\r\n"));
        assert!(get.contains("accept: application/json\r\n"));
        assert!(body.is_null());

        let (result, (post, body)) = tokio::join!(
            provider.complete("@provider/deployment", &[], &[], |_| {}),
            reply(&listener, &chat)
        );
        result.unwrap();
        assert!(post.starts_with("POST /api/v1/chat/completions HTTP/1.1\r\n"));
        assert_eq!(body["model"], "@provider/deployment");
        for headers in [get, post] {
            assert_eq!(
                headers.contains("x-portkey-api-key: fixture-key\r\n"),
                portkey
            );
            assert_eq!(
                headers.contains("authorization: Bearer fixture-key\r\n"),
                !portkey
            );
        }
    }
}

#[tokio::test]
async fn model_errors_hide_payloads_and_stop_after_three_attempts() {
    let (provider, listener) = fixture().await;
    let server = async {
        for _ in 0..3 {
            reply(
                &listener,
                "HTTP/1.1 503 Busy\r\nRetry-After: 0\r\nConnection: close\r\n\r\nprivate",
            )
            .await;
        }
    };
    let (result, ()) = tokio::join!(timeout(LIMIT, provider.models()), server);
    let error = result.unwrap().unwrap_err();
    assert!(error.to_string().contains("503"));
    assert!(!format!("{error:?}").contains("private"));

    let malformed = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"data\":\"private\"}";
    let (result, _) = tokio::join!(provider.models(), reply(&listener, malformed));
    assert_eq!(
        format!("{:#}", result.unwrap_err()),
        "Invalid provider model list"
    );
}

#[tokio::test]
async fn rejects_queries_without_returning_the_url() {
    let (mut provider, _listener) = fixture().await;
    provider.base_url.push_str("?token=private");
    let error = timeout(LIMIT, provider.models())
        .await
        .unwrap()
        .unwrap_err();
    assert!(!format!("{error:?}").contains("private"));
}

#[tokio::test]
async fn streams_visible_deltas_before_eof_and_replays_calls_without_reasoning() {
    let (mut provider, listener) = fixture().await;
    provider.api_key = "fixture-key".into();
    let messages = [json!({"role":"user", "content":"inspect"})];
    let tools = [json!({"type":"function", "function":{"name":"list_files"}})];
    let mut text = Vec::new();
    let first = Notify::new();
    let server = async {
        let (mut socket, headers, body) = receive(&listener).await;
        assert!(headers.starts_with("POST /api/v1/chat/completions HTTP/1.1\r\n"));
        assert!(headers.contains("authorization: Bearer fixture-key\r\n"));
        assert!(headers.contains("accept: text/event-stream\r\n"));
        assert_eq!(
            body,
            json!({
                "model":"@catalog/model", "messages":messages, "tools":tools,
                "stream":true, "stream_options":{"include_usage":true},
            })
        );
        let start = format!(
            "{SSE}\u{feff}: OPENROUTER PROCESSING\r\n\r\n\
            data: {{\"choices\":[{{\"delta\":{{\"role\":\"assistant\",\"content\":\"\",\"reasoning_content\":\"a\"}}}}]}}\r\n\r\n\
            data: {{\"choices\":\r\ndata:[{{\"delta\":{{\"content\":\"Hi 🐚\"}}}}]}}\r\n\r\n"
        );
        let split = start.find('🐚').unwrap() + 2;
        socket.write_all(&start.as_bytes()[..split]).await.unwrap();
        tokio::task::yield_now().await;
        socket.write_all(&start.as_bytes()[split..]).await.unwrap();
        timeout(LIMIT, first.notified()).await.unwrap();
        socket.write_all(br#"data: {"choices":[{"index":1,"delta":{"content":"ignore"}},{"index":0,"delta":{"content":"!","reasoning_content":"b"}}]}

data: {"choices":[{"delta":{"tool_calls":[{"index":1,"type":"function","id":"call_","function":{"name":"read_","arguments":"{\"path\":"}},{"index":0,"id":"first","function":{"name":"list_files","arguments":"{"}}]}}]}

data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"}"}},{"index":1,"id":"2","function":{"name":"file","arguments":"\"src\"}"}}]}}]}

data: {"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":null}

data: {"choices":[],"usage":{"prompt_tokens":123,"completion_tokens":8}}

data: [DONE]

"#).await.unwrap();
    };
    let (result, ()) = tokio::join!(
        provider.complete("@catalog/model", &messages, &tools, |part| {
            text.push(part.to_owned());
            first.notify_one();
        }),
        server
    );
    let completion = result.unwrap();
    assert_eq!(text, ["Hi 🐚", "!"]);
    assert_eq!(
        (completion.input_tokens, completion.output_tokens),
        (123, 8)
    );
    assert_eq!(completion.calls.len(), 2);
    assert_eq!(completion.calls[0].name, "list_files");
    assert_eq!(completion.calls[1].id, "call_2");
    assert_eq!(completion.calls[1].name, "read_file");
    assert_eq!(completion.calls[1].arguments, r#"{"path":"src"}"#);
    assert_eq!(
        completion.message,
        json!({
            "role":"assistant", "content":"Hi 🐚!",
            "tool_calls":[
                {"type":"function","id":"first","function":{"name":"list_files","arguments":"{}"}},
                {"type":"function","id":"call_2","function":{"name":"read_file","arguments":"{\"path\":\"src\"}"}},
            ]
        })
    );

    let history = [completion.message];
    let response = format!("{SSE}{OK}");
    let (next, (_, body)) = tokio::join!(
        provider.complete("model", &history, &[], |_| {}),
        reply(&listener, &response)
    );
    assert_eq!(body["messages"], json!(history));
    assert_eq!(
        next.unwrap().message,
        json!({"role":"assistant","content":"ok"})
    );
}

#[tokio::test]
async fn local_tool_only_response_supports_finish_without_done() {
    let (mut provider, listener) = fixture().await;
    provider.base_url = provider.base_url.replace("127.0.0.1", "localhost");
    let response = format!(
        "{SSE}{}",
        r#"data: {"choices":[{"delta":{"content":null,"tool_calls":[{"id":"one","function":{"name":"read_file","arguments":"{}"}}],"reasoning":"plan","reasoning_details":[{"type":"reasoning.text","text":"plan"}]},"finish_reason":"tool_calls"}]}"#
    );
    let (result, (headers, body)) = tokio::join!(
        provider.complete("local", &[], &[], |_| panic!("no visible text expected")),
        reply(&listener, &response)
    );
    assert!(!headers.to_ascii_lowercase().contains("authorization:"));
    assert!(body.get("tools").is_none());
    let completion = result.unwrap();
    assert_eq!(completion.message["content"], Value::Null);
    assert!(completion.message.get("reasoning").is_none());
    assert!(completion.message.get("reasoning_details").is_none());
    assert_eq!(completion.calls[0].name, "read_file");
    assert_eq!((completion.input_tokens, completion.output_tokens), (0, 0));
}

#[tokio::test]
async fn transient_http_errors_retry_the_original_request_before_streaming() {
    let (provider, listener) = fixture().await;
    let server = async {
        let (_, original) = reply(
            &listener,
            "HTTP/1.1 429 Busy\r\nRetry-After: 0\r\nContent-Length: 0\r\n\r\n",
        )
        .await;
        let (_, second) = reply(
            &listener,
            "HTTP/1.1 503 Unavailable\r\nRetry-After: 0\r\nContent-Length: 0\r\n\r\n",
        )
        .await;
        let (_, last) = reply(&listener, &format!("{SSE}{OK}")).await;
        assert_eq!(original, second);
        assert_eq!(second, last);
    };
    let mut text = String::new();
    let (result, ()) = tokio::join!(
        provider.complete("model", &[], &[], |part| text.push_str(part)),
        server
    );
    result.unwrap();
    assert_eq!(text, "ok");
}

#[tokio::test]
async fn rejects_redirects_and_keeps_provider_payloads_out_of_errors() {
    let (mut provider, listener) = fixture().await;
    provider.api_key = "fixture-secret".into();
    let responses = [
        (
            format!(
                "HTTP/1.1 307 Temporary Redirect\r\nLocation: {}/elsewhere\r\nContent-Length: 0\r\n\r\n",
                provider.base_url
            ),
            "Provider returned HTTP 307 Temporary Redirect",
        ),
        (
            format!(
                "HTTP/1.1 401 Unauthorized\r\nConnection: close\r\n\r\n{}",
                r#"{"error":{"message":"bad fixture-secret"}}"#
            ),
            "Provider returned HTTP 401 Unauthorized",
        ),
        (
            "HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\nprivate 雪".into(),
            "Provider returned HTTP 400 Bad Request",
        ),
        (
            format!("{SSE}event: error\ndata: busy fixture-secret\n\n"),
            "Provider stream error",
        ),
        (
            format!("{SSE}data: {{\"error\":{{\"message\":\"unavailable\"}}}}\n\n"),
            "Provider stream error",
        ),
        (
            format!(
                "{SSE}data: {{\"choices\":[{{\"error\":\"private\",\"delta\":{{\"content\":\"private\"}}}}]}}\n\n"
            ),
            "Provider stream error",
        ),
    ];
    for (response, expected) in responses {
        let (result, _) = tokio::join!(
            timeout(
                LIMIT,
                provider.complete("model", &[], &[], |_| panic!("unexpected text"))
            ),
            reply(&listener, &response)
        );
        assert_eq!(format!("{:#}", result.unwrap().unwrap_err()), expected);
    }
}

#[tokio::test]
async fn malformed_truncated_or_oversized_streams_never_return_partial_calls() {
    let (provider, listener) = fixture().await;
    for data in [
        "bad JSON",
        r#"{"choices":[{"delta":{"tool_calls":[{"index":9999999999}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"id":"id"}]},"finish_reason":"tool_calls"}]}"#,
        r#"{"choices":[{"delta":{"content":"cut"},"finish_reason":"length"}]}"#,
        r#"{"choices":[{"delta":{"content":"cut"},"finish_reason":"error"}]}"#,
        r#"{"choices":[]}"#,
        &"x".repeat(1024 * 1024 + 1),
    ] {
        let response = format!("{SSE}data: {data}\n\ndata: [DONE]\n\n");
        let (result, _) = tokio::join!(
            provider.complete("model", &[], &[], |_| {}),
            reply(&listener, &response)
        );
        assert!(result.is_err());
    }
    let response =
        format!("{SSE}data: {{\"choices\":[{{\"delta\":{{\"content\":\"partial\"}}}}]}}\n\n");
    let mut text = String::new();
    let (result, _) = tokio::join!(
        timeout(
            LIMIT,
            provider.complete("model", &[], &[], |s| text.push_str(s))
        ),
        reply(&listener, &response)
    );
    assert!(
        result
            .unwrap()
            .unwrap_err()
            .to_string()
            .contains("ended before completion")
    );
    assert_eq!(text, "partial");
}

#[tokio::test]
async fn dropping_the_future_closes_an_active_stream() {
    let (provider, listener) = fixture().await;
    let first = Notify::new();
    let mut pending = Box::pin(provider.complete("model", &[], &[], |_| first.notify_one()));
    let server = async {
        let (mut socket, _, _) = receive(&listener).await;
        socket
            .write_all(
                format!("{SSE}data: {{\"choices\":[{{\"delta\":{{\"content\":\"start\"}}}}]}}\n\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
        timeout(LIMIT, first.notified()).await.unwrap();
        socket
    };
    let mut socket = tokio::select! {
        result = &mut pending => panic!("unexpected completion {result:?}"),
        socket = server => socket,
    };
    drop(pending);
    assert_eq!(
        timeout(LIMIT, socket.read(&mut [0]))
            .await
            .unwrap()
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn stalled_stream_times_out_after_visible_text() {
    let (provider, listener) = fixture().await;
    let first = Notify::new();
    let mut pending = Box::pin(provider.complete("model", &[], &[], |_| first.notify_one()));
    let server = async {
        let (mut socket, _, _) = receive(&listener).await;
        socket
            .write_all(
                format!("{SSE}data: {{\"choices\":[{{\"delta\":{{\"content\":\"start\"}}}}]}}\n\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
        timeout(LIMIT, first.notified()).await.unwrap();
        socket
    };
    let _socket = tokio::select! {
        result = &mut pending => panic!("unexpected completion {result:?}"),
        socket = server => socket,
    };
    pause();
    advance(Duration::from_secs(91)).await;
    let error = timeout(LIMIT, pending).await.unwrap().unwrap_err();
    assert_eq!(error.to_string(), "Provider request timed out");
}
