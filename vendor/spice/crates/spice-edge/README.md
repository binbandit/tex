# spice-edge

The served side of Spice RPC edges in Rust, independent of any transport. Speaks the same frames, envelopes, failure codes and texts as `@usespice/rpc` and `@usespice/transport-frames`.

```rust
use spice_edge::{Edge, EdgeError, EdgeServer, Event, Hub, NoArgs, Trust};

#[derive(serde::Deserialize)]
struct Rename { id: String, title: String }

#[derive(serde::Serialize)]
struct Changed { id: String }

impl Event for Changed {
    const EDGE: &'static str = "notes";
    const NAME: &'static str = "changed";
}

fn notes(hub: std::sync::Arc<Hub>) -> Edge {
    Edge::new("notes", Trust::open("only this app's windows reach the core"))
        .method("count", |_: NoArgs, _call| async { Ok::<_, EdgeError>(3) })
        .method("rename", move |args: Rename, _call| {
            let hub = hub.clone();
            async move {
                if args.title.is_empty() {
                    return Err(EdgeError::fail("notes/empty-title", "a title cannot be empty"));
                }
                hub.emit(&Changed { id: args.id }).map_err(anyhow::Error::from)?;
                Ok(())
            }
        })
}
```

- **Routing**: `EdgeServer::serve(edge)` routes `spice-rpc:<edge>:m:<method>` and `spice-rpc:<edge>:probe`; `dispatch(sender, id, ch, payload)` always returns a reply frame. A channel nobody serves replies `{ok: false, v: "no handler for <ch>"}`.
- **Order of checks**, as in `@usespice/rpc`: trust (`edge/untrusted-sender` with the denial; arguments never decoded; a panicking policy refuses), then serde decoding (`edge/invalid-args`, `<method>: args<path>: <serde message>`, undeclared fields dropped, `NoArgs` needs an object), then the handler (`EdgeError::fail(code, detail)` keeps its code; any other error is `edge/handler-failed` with the error chain). Each call runs in its own task, so a panicking handler fails only its call.
- **Pushes**: event payload types implement `Event` (the type names its channel); `Hub::emit` serializes once and sends to every connected `FrameSink`, dropping sinks whose window is gone. `Hub::send` delivers one reply.
- **Codec**: `Frame` (serde, tag `k`), `frames_of` (a lone frame or a batch, malformed entries dropped), channel helpers, `miss_detail`.

Transports implement `FrameSink` (ordered per window). `spice-edge-tauri` is the Tauri one.
