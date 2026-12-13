//! The served side of Spice RPC edges, independent of any transport.
//!
//! A transport hands each call frame to [`EdgeServer::dispatch`] and delivers the reply frame back to the
//! sender's [`FrameSink`]; pushes go out through [`Hub::emit`]. Channels, frames, envelopes, failure codes
//! and texts match `@usespice/rpc` and `@usespice/transport-frames`, and the golden fixtures in
//! `packages/transport-frames/fixtures` are tested on both sides. `spice-edge-tauri` is the Tauri transport.
//!
//! ```
//! use spice_edge::{Edge, EdgeError, EdgeServer, NoArgs, SenderId, Trust};
//!
//! # async fn demo() -> anyhow::Result<()> {
//! let mut server = EdgeServer::new();
//! server.serve(
//!     Edge::new("notes", Trust::open("only this app's windows reach the core"))
//!         .method("count", |_: NoArgs, _call| async { Ok::<_, EdgeError>(3) }),
//! )?;
//! let reply = server
//!     .dispatch(&SenderId::new("main"), 1, &spice_edge::method_channel("notes", "count"), serde_json::json!({}))
//!     .await;
//! # Ok(())
//! # }
//! ```

pub mod brand;
mod edge;
mod envelope;
mod frame;
mod server;

pub use edge::{Call, Edge, EdgeError, NoArgs, SenderId, Trust};
pub use envelope::{EdgeCode, Envelope, Failure};
pub use frame::{Frame, event_channel, frames_of, method_channel, miss_detail, probe_channel};
pub use server::{EdgeServer, Event, FrameSink, Hub, SendError, ServeError};
