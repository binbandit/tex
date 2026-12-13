# Spice runtime

Tex pins [binbandit/spice](https://github.com/binbandit/spice/tree/440f99baa1bc34e59ff59d2f21f4613b476ba8968c22edfde631f561ff12ba90) at `440f99baa1bc34e59ff59d2f21f4613b476ba8968c22edfde631f561ff12ba90` (MIT). The six TypeScript archives are unmodified builds from this commit. The prerelease suffix identifies the local build. Bun resolves the direct and transitive packages together using relative paths and lockfile hashes. Switch the four direct dependencies back to the registry and remove the overrides and archives together when adopting a published release that includes these changes.

Cargo's Git client cannot fetch this SHA-256 repository. The Rust path dependencies are unchanged since `f7dd0e4`. Tex includes the workspace manifest, library sources, Tauri plugin, documentation and license.

## Refresh

From this directory, use a clean disposable checkout of the desired Spice commit. The release build resolves each package's source aliases and emits its declarations. Use the same version for every package.

```sh
spice=/absolute/path/to/spice
destination="$PWD/packages"
git -C "$spice" archive HEAD LICENSE crates/Cargo.toml crates/spice-edge/src crates/spice-edge/Cargo.toml crates/spice-edge/README.md crates/spice-edge-tauri | tar -x
(
  set -e
  cd "$spice"
  bun install --frozen-lockfile --ignore-scripts
  RELEASE_VERSION="0.1.3-tex.$(git rev-parse --short=7 HEAD)" bun run build
  mkdir -p "$destination"
  for package in core react rpc scheduling transport-frames transport-tauri; do
    (cd ".release/packages/$package" && bun pm pack --destination "$destination")
  done
)
```

Update the source pin, package paths and overrides in Tex, remove the superseded archives and run `bun install`. Verify a clean frozen install and run the store, desktop and Rust tests before landing the update.
