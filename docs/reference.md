# Tex implementation guide

## Runtime

[Spice](https://github.com/binbandit/spice) connects the native engine and the interface. The `agents` edge trusts only the main window, validates calls and emits change notifications and byte-offset text deltas. The [pinned runtime](../vendor/spice/README.md) uses Spice resources for loading snapshots. An explicit chat or inbox selection supersedes a pending read. Background notifications and stream gaps call `invalidate()` so the current read can finish and a burst requests one follow-up. The store displays the last good snapshot while the next one loads. Tex still checks the stream ID and UTF-8 byte offset and preserves text that arrived after the snapshot was taken. Acknowledged plugin settings apply synchronously so the next prompt can use the chosen roles before a background refresh arrives. The Rust engine owns execution, approvals and encrypted persistence. Direct model access is separate from CLI authentication.

Tex records each task locally. The provider owns the CLI session and Tex saves its session ID so the next turn can resume it. Each invocation runs in its own process. All adapters report messages, text deltas, tool activity, approvals, usage and notices through the same interface.

### Adapter references

See [T3 Code at ee8afce](https://github.com/pingdotgg/t3code/tree/ee8afcedf003ab35733e85983d9267b453e770e9/apps/server/src/orchestration-v2/Adapters), including its Codex, Claude and Antigravity adapters and [ACP support](https://github.com/pingdotgg/t3code/tree/ee8afcedf003ab35733e85983d9267b453e770e9/apps/server/src/provider/acp). T3 Code multiplexes Codex app-server sessions, uses the Claude Agent SDK and integrates Google's Antigravity via ACP.

An ACP v2 prompt acknowledgement can arrive before the idle update. The adapter waits for the terminal outcome and ignores replayed content during session loading.

## Keyboard and pointer controls

| Interaction | Behavior in Tex |
| --- | --- |
| Palette | Cmd-K toggles All. Cmd-P opens Files and advances results when repeated. Cmd-Option-P opens Chats. Cmd-Shift-P filters to actions. Cmd-[ and Cmd-] change filters |
| Chat navigation | Cmd-[ and Cmd-] go back and forward. Cmd-1 through Cmd-9 follow visible row order. Option-Up and Option-Down move between chats. Control-Tab and Control-Shift-Tab cycle up to ten chats. Release selects, Escape cancels |
| Composer | Cmd-/ opens the model picker. Shift-Tab cycles the available Tex modes. File and skill suggestions insert project references into the draft |
| Panel and Find | Cmd-E opens Changes, Cmd-G opens Files and Cmd-Option-B toggles the panel. Cmd-T opens the panel chooser. Cmd-F searches the focused chat or diff, or focuses a visible search field |
| Chat rows | Secondary click opens actions for that row. Running chats keep rename and archive disabled |

## Workspace

The transcript and composer share a column. Wide mode fills the available space. Resizing the window expands the columns while keeping text and controls at their native size.

The [Inbox](inbox.png) groups work across projects. Select an item to preview the task or open [file review](inbox-review.png). Use [Subagents](subagents.png) to configure each worker’s model, instructions and permissions. Tex asks before starting a worker and again before sharing its result.

The pull request view uses the signed-in GitHub CLI. The [changes view](pull-requests.png) shows old and new line numbers alongside the patch. [Review threads](pull-reviews.png) collect comments on individual changes.

The [review popover](submit-review.png) collects a decision, summary and pending inline comments. Before posting, Tex checks the destination and head commit. Drafts stay in the window and are keyed by repository, pull request and revision.

## Plugin documents

Tex checks for `.cursor-plugin/plugin.json`, `.claude-plugin/plugin.json` and `plugin.json` in that order. It reads the root skill, standard component directories and explicit manifest paths. The installer saves a snapshot of the documents in the encrypted database. A project installation is scoped to the selected folder on this Mac.

The [pstack test fixture](https://github.com/cursor/plugins/tree/67f6abcbeaa4b549c30f7fd7074424b3f747dcab/pstack) contains 60 skills and two roles. Tests cover virtual paths, setup and the worker brief using a simulated CLI.

## Chat tools

The right-hand toolbar button and Cmd-Option-B hide both the quick links and any expanded tool. Tex remembers this per chat until the window closes. On narrower windows the same control opens a tool directly.

## Previews

The [new chat](new-chat.png), [conversation](conversation.png), [file browser](files.png), [approval with file review](approval.png), [settings](settings.png) and [project skills](customize.png) previews use local fixture data. Native macOS title bar buttons appear only in the app.

## App icon

The [icon studies](icon-options.png) show graphite, silver and fog blue finishes. The app uses the graphite version. Render `src-tauri/icons/tex.svg` on a transparent 1024 × 1024 canvas and run `bunx tauri icon` on the PNG to generate the macOS icon family. The sidebar uses `src/tex.svg`.
