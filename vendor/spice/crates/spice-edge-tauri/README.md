# spice-edge-tauri

A Tauri 2 plugin that serves `spice-edge` edges to webviews. The webview side is `@usespice/transport-tauri`.

```rust
use spice_edge::{Edge, EdgeError, EdgeServer, NoArgs, ServeError, Trust};
use spice_edge_tauri::SpiceExt;

tauri::Builder::default()
    .plugin(spice_edge_tauri::init(|app, hub| {
        let mut server = EdgeServer::new();
        server.serve(
            Edge::new("notes", Trust::open("only this app's windows reach the core"))
                .method("count", |_: NoArgs, _call| async { Ok::<_, EdgeError>(3) }),
        )?;
        Ok::<_, ServeError>(server)
    }))
    .setup(|app| {
        // Later, from anywhere with a handle: app.spice().map(|spice| spice.hub().emit(&event));
        Ok(())
    });
```

and in the app's capability (`capabilities/default.json`), for the webviews that may call edges:

```json
{ "permissions": ["core:default", "spice:default"] }
```

- `init(build)` runs `build(&app_handle, hub)` during setup; edges that emit keep a clone of `hub`. The plugin manages `Spice` (`server()`, `hub()`), reachable with `SpiceExt::spice()` from any app, window or webview handle.
- Commands: `plugin:spice|connect` (the webview's `Channel`; a reloaded webview replaces its old one) and `plugin:spice|post` (call frames; each call runs on its own task and replies as soon as it is ready).
- One queue and pump per webview: everything already queued when the pump wakes goes out as one JSON array (up to 64 KiB). A channel message costs one `evaluateJavaScript`, so batching took small events from 77 k/s to 1.1 M/s on WKWebView (unbatched floods of 200 k events stalled).
- A destroyed window's webview is disconnected; a sink whose webview has gone is dropped on the next send.
- Grant `spice:default` only to webviews running your own code; never to a browser tab or other untrusted content.

The sender id a handler sees is the webview label.
