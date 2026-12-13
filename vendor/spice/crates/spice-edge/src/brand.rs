//! Every brand string in this crate, so renaming the library is a one-line change here (plus the golden
//! fixtures, which are data).

/// Starts every channel: `<prefix><edge>:m:<method>`, `<prefix><edge>:e:<event>`, `<prefix><edge>:probe`.
pub const CHANNEL_PREFIX: &str = "spice-rpc:";
