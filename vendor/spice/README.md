# Spice runtime

Tex uses [Spice v0.2.0](https://github.com/binbandit/spice/releases/tag/v0.2.0) (MIT), commit `440f99baa1bc34e59ff59d2f21f4613b476ba8968c22edfde631f561ff12ba90`. Bun installs all six TypeScript packages from npm. Tex pins the four direct dependencies in `package.json` and tracks the full set in `bun.lock`.

Spice disables publishing for its Rust crates, and Cargo's Git client cannot fetch the upstream SHA-256 repository. Tex uses unmodified copies of `spice-edge` and `spice-edge-tauri` from the same commit as local path dependencies.

## Refresh

Update `@usespice/core`, `@usespice/react`, `@usespice/rpc` and `@usespice/transport-tauri` to the same exact release in Tex's root `package.json` and run `bun install`.

Check out the matching release tag in a local Spice clone. From `vendor/spice`, refresh the Rust sources and license.

```sh
spice=/absolute/path/to/spice
git -C "$spice" archive HEAD LICENSE crates/Cargo.toml crates/spice-edge/src crates/spice-edge/Cargo.toml crates/spice-edge/README.md crates/spice-edge-tauri | tar -x
```

Remove any files deleted upstream and update the release and commit above. Verify a clean frozen install and run the store, desktop and Rust tests before landing the update.
