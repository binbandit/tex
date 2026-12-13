//! Every brand string in this crate's code, so renaming the library is a one-line change here.
//!
//! Outside code the name also appears in `Cargo.toml` (`links = "tauri-plugin-spice"`, which Tauri requires to
//! match the plugin name), in the generated permissions, and in apps' capabilities (`spice:default`).

/// The Tauri plugin name: commands are `plugin:<name>|connect` and `plugin:<name>|post`.
pub const PLUGIN_NAME: &str = "spice";
