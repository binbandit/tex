use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, PoisonError, RwLock},
};

use serde::Serialize;
use serde_json::Value;

use crate::{
    edge::{Call, Edge, Run, SenderId, Trust},
    envelope::{EdgeCode, Envelope, Failure},
    frame::{Frame, event_channel, method_channel, miss_detail, probe_channel},
};

/// Where a window's outgoing frames go. Frames sent to one sink must arrive in send order, which
/// is what makes snapshot-then-push safe: a `watch` reply always lands before later pushes.
pub trait FrameSink: Send + Sync + 'static {
    /// Delivers one serialized frame (JSON). An error means the window is gone; the hub then drops the sink.
    fn send(&self, frame: String) -> anyhow::Result<()>;
}

/// A push payload. The type names its channel, so emitting an event cannot misspell it.
///
/// ```
/// use spice_edge::Event;
///
/// #[derive(serde::Serialize)]
/// struct Page { count: u32 }
///
/// impl Event for Page {
///     const EDGE: &'static str = "notes";
///     const NAME: &'static str = "page";
/// }
/// ```
pub trait Event: Serialize {
    /// The edge the event belongs to.
    const EDGE: &'static str;
    /// The event's name; the channel is `spice-rpc:<EDGE>:e:<NAME>`.
    const NAME: &'static str;
}

/// Why [`EdgeServer::serve`] refused an edge.
#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    /// The edge, or one of its methods, is already served.
    #[error("{0} is served twice")]
    Duplicate(String),
}

/// Why a frame did not reach a window.
#[derive(Debug, thiserror::Error)]
pub enum SendError {
    /// The payload could not be written as JSON.
    #[error("the frame did not serialize: {0}")]
    Serialize(#[from] serde_json::Error),
    /// No window with that id is connected.
    #[error("{0} is not connected")]
    NotConnected(SenderId),
    /// The window's sink refused the frame.
    #[error("delivery to {sender} failed: {source:#}")]
    Sink {
        /// The window.
        sender: SenderId,
        /// What the sink reported.
        source: anyhow::Error,
    },
}

/// The connected windows. Replies go to one sink; events go to all of them.
#[derive(Default)]
pub struct Hub {
    sinks: RwLock<HashMap<SenderId, Arc<dyn FrameSink>>>,
}

impl Hub {
    /// Replaces any earlier sink for `sender` (a reloaded webview reconnects with a new channel).
    pub fn connect(&self, sender: SenderId, sink: Arc<dyn FrameSink>) {
        self.sinks
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(sender, sink);
    }

    /// Forgets `sender`'s sink; true if it was connected.
    pub fn disconnect(&self, sender: &SenderId) -> bool {
        self.sinks
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(sender)
            .is_some()
    }

    // Forgets `sender`'s sink only while it is still `failed`: a window that reloaded and reconnected while the
    // failing send was in flight keeps its new sink.
    fn drop_failed(&self, sender: &SenderId, failed: &Arc<dyn FrameSink>) {
        let mut sinks = self.sinks.write().unwrap_or_else(PoisonError::into_inner);
        if sinks
            .get(sender)
            .is_some_and(|current| Arc::ptr_eq(current, failed))
        {
            sinks.remove(sender);
        }
    }

    /// Sends one frame (typically a reply) to `sender`.
    pub fn send(&self, sender: &SenderId, frame: &Frame) -> Result<(), SendError> {
        let sink = self
            .sinks
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(sender)
            .cloned();
        let sink = sink.ok_or_else(|| SendError::NotConnected(sender.clone()))?;
        sink.send(serde_json::to_string(frame)?)
            .map_err(|source| SendError::Sink {
                sender: sender.clone(),
                source,
            })
    }

    /// Broadcasts `event` to every connected window and returns how many took it. A sink that fails is
    /// dropped (under Tauri that only happens once its webview is gone), unless its window has already
    /// reconnected with a new sink.
    pub fn emit<E: Event>(&self, event: &E) -> Result<usize, SendError> {
        #[derive(Serialize)]
        struct EventFrame<'a, P> {
            k: &'static str,
            ch: &'a str,
            p: &'a P,
        }

        let ch = event_channel(E::EDGE, E::NAME);
        let json = serde_json::to_string(&EventFrame {
            k: "event",
            ch: &ch,
            p: event,
        })?;
        let sinks: Vec<_> = self
            .sinks
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(sender, sink)| (sender.clone(), Arc::clone(sink)))
            .collect();

        let mut delivered = 0;
        for (sender, sink) in sinks {
            match sink.send(json.clone()) {
                Ok(()) => delivered += 1,
                Err(_) => self.drop_failed(&sender, &sink),
            }
        }
        Ok(delivered)
    }
}

enum Route {
    Method {
        trust: Trust,
        run: Run,
    },
    Probe {
        edge: &'static str,
        methods: HashSet<&'static str>,
    },
}

/// Routes call frames to served edges, keyed by full channel name like Spice's `ServerTransport`.
#[derive(Default)]
pub struct EdgeServer {
    routes: HashMap<String, Route>,
}

impl EdgeServer {
    /// A server with no edges.
    pub fn new() -> Self {
        Self::default()
    }

    /// Serves `edge`: one route per method plus its probe channel.
    pub fn serve(&mut self, edge: Edge) -> Result<&mut Self, ServeError> {
        let probe = probe_channel(edge.name);
        if self.routes.contains_key(&probe) {
            return Err(ServeError::Duplicate(edge.name.to_owned()));
        }
        let mut names = HashSet::with_capacity(edge.methods.len());
        let mut routes = Vec::with_capacity(edge.methods.len());
        for method in edge.methods {
            if !names.insert(method.name) {
                return Err(ServeError::Duplicate(method_channel(
                    edge.name,
                    method.name,
                )));
            }
            routes.push((
                method_channel(edge.name, method.name),
                Route::Method {
                    trust: method.trust,
                    run: method.run,
                },
            ));
        }
        self.routes.extend(routes);
        self.routes.insert(
            probe,
            Route::Probe {
                edge: edge.name,
                methods: names,
            },
        );
        Ok(self)
    }

    /// Answers one call. Always yields a reply frame: an envelope for served channels, and a
    /// transport-level miss (`ok: false`, a string) for channels nobody serves.
    pub async fn dispatch(&self, sender: &SenderId, id: u64, ch: &str, payload: Value) -> Frame {
        let envelope = match self.routes.get(ch) {
            None => {
                return Frame::Reply {
                    id,
                    ok: false,
                    v: Value::String(miss_detail(ch)),
                };
            }
            Some(Route::Probe { edge, methods }) => probe(edge, methods, payload),
            Some(Route::Method { trust, run }) => match trust.denial(sender) {
                Some(denial) => Envelope::Failed(Failure::edge(EdgeCode::UntrustedSender, denial)),
                // A task per call keeps a panicking handler from taking the dispatcher with it.
                None => match tokio::spawn(run(
                    payload,
                    Call {
                        sender: sender.clone(),
                    },
                ))
                .await
                {
                    Ok(envelope) => envelope,
                    Err(error) => {
                        Envelope::Failed(Failure::edge(EdgeCode::HandlerFailed, error.to_string()))
                    }
                },
            },
        };
        Frame::Reply {
            id,
            ok: true,
            v: envelope.into(),
        }
    }
}

fn probe(edge: &str, methods: &HashSet<&'static str>, payload: Value) -> Envelope {
    match payload {
        Value::String(method) if methods.contains(method.as_str()) => {
            Envelope::Ok(Value::Bool(true))
        }
        Value::String(method) => Envelope::Failed(Failure::edge(
            EdgeCode::UnknownMethod,
            format!("{method}: the {edge} edge does not serve this method."),
        )),
        _ => Envelope::Failed(Failure::edge(
            EdgeCode::InvalidArgs,
            "probe: the payload must be a method name.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    };

    use anyhow::{Context, anyhow};
    use serde::Deserialize;
    use serde_json::json;

    use super::*;
    use crate::{EdgeError, NoArgs};

    #[derive(Default)]
    struct MemorySink {
        frames: Mutex<Vec<Value>>,
        broken: AtomicBool,
    }

    impl MemorySink {
        fn frames(&self) -> Vec<Value> {
            self.frames
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }
    }

    impl FrameSink for MemorySink {
        fn send(&self, frame: String) -> anyhow::Result<()> {
            if self.broken.load(Ordering::SeqCst) {
                return Err(anyhow!("webview is gone"));
            }
            self.frames
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(serde_json::from_str(&frame)?);
            Ok(())
        }
    }

    #[derive(Deserialize)]
    struct EchoArgs {
        value: Value,
    }

    #[derive(Serialize)]
    struct Tick {
        seq: u64,
    }

    impl Event for Tick {
        const EDGE: &'static str = "system";
        const NAME: &'static str = "tick";
    }

    fn server() -> anyhow::Result<EdgeServer> {
        let mut server = EdgeServer::new();
        server.serve(
            Edge::new("system", Trust::open("test windows only"))
                .method("ping", |_: NoArgs, _| async { Ok::<_, EdgeError>("pong") })
                .method("echo", |args: EchoArgs, _| async move {
                    Ok::<_, EdgeError>(args.value)
                })
                .method("refuse", |_: NoArgs, _| async {
                    Err::<(), _>(EdgeError::fail("system/refused", "always refuses"))
                })
                .method("explode", |_: NoArgs, _| async {
                    let parsed: Result<u8, _> = "x".parse::<u8>();
                    parsed.context("reading the dial").map_err(EdgeError::from)
                }),
        )?;
        Ok(server)
    }

    async fn call(server: &EdgeServer, ch: &str, p: Value) -> Value {
        match server.dispatch(&SenderId::new("main"), 1, ch, p).await {
            Frame::Reply { ok: true, v, .. } => v,
            other => json!({ "transport": serde_json::to_value(other).ok() }),
        }
    }

    #[tokio::test]
    async fn replies_wrap_values_and_failures_in_envelopes() -> anyhow::Result<()> {
        let server = server()?;
        assert_eq!(
            call(&server, &method_channel("system", "ping"), json!({})).await,
            json!({"ok": true, "value": "pong"})
        );
        assert_eq!(
            call(
                &server,
                &method_channel("system", "echo"),
                json!({"value": [1, {"a": null}]})
            )
            .await,
            json!({"ok": true, "value": [1, {"a": null}]})
        );
        assert_eq!(
            call(&server, &method_channel("system", "refuse"), json!({})).await,
            json!({"ok": false, "failure": {"code": "system/refused", "detail": "always refuses"}})
        );
        assert_eq!(
            call(&server, &method_channel("system", "explode"), json!({})).await,
            json!({"ok": false, "failure": {
                "code": "edge/handler-failed",
                "detail": "reading the dial: invalid digit found in string"
            }})
        );
        assert_eq!(
            call(&server, &method_channel("system", "echo"), json!({})).await,
            json!({"ok": false, "failure": {"code": "edge/invalid-args", "detail": "echo: args: missing field `value`"}})
        );
        Ok(())
    }

    #[tokio::test]
    async fn unserved_channels_are_transport_misses() -> anyhow::Result<()> {
        let server = server()?;
        let reply = server
            .dispatch(
                &SenderId::new("main"),
                9,
                &method_channel("system", "nope"),
                json!({}),
            )
            .await;
        assert_eq!(
            reply,
            Frame::Reply {
                id: 9,
                ok: false,
                v: json!(miss_detail(&method_channel("system", "nope")))
            }
        );
        Ok(())
    }

    #[tokio::test]
    async fn probe_tells_served_from_unknown_methods() -> anyhow::Result<()> {
        let server = server()?;
        let probe = &probe_channel("system");
        assert_eq!(
            call(&server, probe, json!("ping")).await,
            json!({"ok": true, "value": true})
        );
        assert_eq!(
            call(&server, probe, json!("nope")).await,
            json!({"ok": false, "failure": {"code": "edge/unknown-method", "detail": "nope: the system edge does not serve this method."}})
        );
        assert_eq!(
            call(&server, probe, json!({"method": "ping"})).await["failure"]["code"],
            json!("edge/invalid-args")
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_denied_sender_never_reaches_the_handler() -> anyhow::Result<()> {
        let ran = Arc::new(AtomicBool::new(false));
        let witness = Arc::clone(&ran);
        let mut server = EdgeServer::new();
        server.serve(Edge::new("prefs", Trust::open("windows")).guarded(
            "reset",
            Trust::require(
                |sender| sender.as_str() == "main",
                "only the main window resets prefs",
            ),
            move |_: NoArgs, _| {
                witness.store(true, Ordering::SeqCst);
                async { Ok::<_, EdgeError>(()) }
            },
        ))?;
        let reply = server
            .dispatch(
                &SenderId::new("settings"),
                1,
                &method_channel("prefs", "reset"),
                json!(42),
            )
            .await;
        assert_eq!(
            reply,
            Frame::Reply {
                id: 1,
                ok: true,
                v: json!({"ok": false, "failure": {
                    "code": "edge/untrusted-sender",
                    "detail": "only the main window resets prefs"
                }})
            }
        );
        assert!(!ran.load(Ordering::SeqCst));
        Ok(())
    }

    #[tokio::test]
    #[allow(clippy::panic)]
    async fn a_panicking_handler_fails_only_its_call() -> anyhow::Result<()> {
        let mut server = EdgeServer::new();
        server.serve(Edge::new("bad", Trust::open("test")).method(
            "boom",
            |_: NoArgs, _| async {
                if true {
                    panic!("kaboom")
                }
                Ok::<(), EdgeError>(())
            },
        ))?;
        let reply = call(&server, &method_channel("bad", "boom"), json!({})).await;
        assert_eq!(reply["failure"]["code"], json!("edge/handler-failed"));
        assert_eq!(
            call(&server, &probe_channel("bad"), json!("boom")).await["ok"],
            json!(true)
        );
        Ok(())
    }

    #[test]
    fn serving_a_name_twice_is_an_error() -> anyhow::Result<()> {
        let mut server = server()?;
        assert!(
            server
                .serve(Edge::new("system", Trust::open("again")))
                .is_err()
        );
        let doubled = Edge::new("x", Trust::open("t"))
            .method("a", |_: NoArgs, _| async { Ok::<_, EdgeError>(()) })
            .method("a", |_: NoArgs, _| async { Ok::<_, EdgeError>(()) });
        assert!(server.serve(doubled).is_err());
        Ok(())
    }

    #[test]
    fn events_reach_every_window_in_order_and_dead_windows_are_dropped() -> anyhow::Result<()> {
        let hub = Hub::default();
        let main = Arc::new(MemorySink::default());
        let side = Arc::new(MemorySink::default());
        hub.connect(SenderId::new("main"), main.clone());
        hub.connect(SenderId::new("side"), side.clone());

        assert_eq!(hub.emit(&Tick { seq: 1 })?, 2);
        side.broken.store(true, Ordering::SeqCst);
        assert_eq!(hub.emit(&Tick { seq: 2 })?, 1);
        assert_eq!(hub.emit(&Tick { seq: 3 })?, 1);

        let tick = |seq: u64| json!({"k": "event", "ch": event_channel("system", "tick"), "p": {"seq": seq}});
        assert_eq!(main.frames(), vec![tick(1), tick(2), tick(3)]);
        assert_eq!(side.frames(), vec![tick(1)]);
        assert!(matches!(
            hub.send(&SenderId::new("side"), &tick_frame()),
            Err(SendError::NotConnected(_))
        ));
        Ok(())
    }

    fn tick_frame() -> Frame {
        Frame::Event {
            ch: event_channel("system", "tick"),
            p: json!({"seq": 0}),
        }
    }
}
