# Tex

Tex is a macOS desktop app for running coding agents, following their work and reviewing file changes. There is no editor, Tex account or Tex-hosted relay. The UI uses Spice stores, React and a typed Spice RPC edge. Tauri runs the Rust engine on your Mac.

## Run

Install Bun, a current stable Rust toolchain and Xcode command line tools. From the repository root run

```sh
bun install --frozen-lockfile
bun run dev
```

Build a local app with `bun run desktop`. The output is `src-tauri/target/release/bundle/macos/Tex.app`. This is a local build without a distribution signing identity or notarization. macOS may ask you to grant Keychain access again after a rebuild. `bun run web` serves the UI alone and cannot run agents. Development and release builds have separate histories and Keychain accounts.

## Start a task

1. Sign in with your coding CLI in a terminal, or add a gateway in **Settings**.
2. Choose a trusted project. In the composer, pick the agent or gateway model and check the destination. Leave a CLI model override blank for the CLI default.
3. Use **Agent** for normal work, **Chat** to request read-only work, or **Build** to ask for implementation and project checks. Shift-Tab cycles through the three modes without editing your draft. **Plan New Idea** starts a read-only planning prompt. Use the plus button or type `@` followed by a filename to reference up to six files. Type `/` followed by a skill name to attach a project skill. Select a suggestion with Return or Tab. Tex appends project-relative paths to the prompt. The agent can request file contents.
4. Send with Return. Shift-Return adds a line. Follow the streamed response, inspect proposed tools and approve or skip requests. Use the stop button to cancel. Send a follow-up in the same task to resume.
5. Check **Changes** after the run. Edits already exist on disk. **Accept** clears a pending review. **Revert** attempts to restore text from before the unaccepted change and refuses if the file contents have since changed.

Separate projects can run concurrently. Overlapping roots share one run at a time. **Archived** switches between current and archived chats. The repository filter sorts chats and can limit the list to work in progress. The **This Mac** menu controls permissions.

### Workspace

The composer and conversation resize with the window. Choose **Settings → Chat Width → Wide** to fill the available column. A resized workspace panel keeps its proportion as you expand or shrink the window.

- In a [conversation](docs/conversation.png), open [Files](docs/files.png) with Cmd-G or [Changes](docs/approval.png) with Cmd-E. Click the top-right panel icon or press Cmd-Option-B to hide the entire right side, including the Changes, Files and Chat info list. Tex remembers this for each chat until the window closes. Use the same control to bring the tools back. Cmd-T opens the panel picker. Drag the divider to resize the panel or double-click to reset it. The plus button also opens **Chat info**. Escape closes the panel.
- Cmd-K opens the [command palette](docs/search.png). Cmd-P searches files, Cmd-Option-P searches chats and Cmd-Shift-P searches actions. In the palette, Cmd-[ and Cmd-] switch filters. Select a file to add its path to the current draft. Tex builds the list locally on demand, skips ignored paths, symlinks, common credential names and build directories, and stops at 20,000 entries or 512 KiB of paths. For files outside the list, use the plus button in the composer.
- [Customize](docs/customize.png) lists available coding agents, gateway models, project skills, project rules and installed plugins. Attaching a skill adds a request to follow its `SKILL.md` to the draft. You can review the prompt before sending.
- Cmd-comma opens searchable [Settings](docs/settings.png). Chat width, sidebar density, contrast, code wrapping, token counts and Cmd-Enter sending preferences persist in the encrypted local database. Drafts and CLI model overrides last for the current session.
- Cmd-N creates a chat, Cmd-O opens a project, Cmd-B toggles the sidebar, Cmd-I focuses the composer and Cmd-/ opens the model picker. Cmd-F searches the current chat or diff, or focuses search in Settings, Customize or Files.
- Hold Control and press Tab to cycle through recent chats. Release Control to open the selection or press Escape to cancel. Cmd-[ and Cmd-] go back and forward. Cmd-1 through Cmd-9 open chats in sidebar order.

### Agent Inbox

Open the [Inbox](docs/inbox.png) with Cmd-Shift-K to see agents across projects without leaving your draft. The badge counts chats waiting for approval, file review or a failure you haven't read. Running agents appear separately. Archived chats stay out of the queue.

- Move with J and K or the arrow keys. Check the project, agent and tool arguments before you approve or skip a request. Cmd-Return approves a single request when its row or Approve button has focus. Opening the Inbox alone does not enable that shortcut.
- [Review changes](docs/inbox-review.png) opens the full diff. **Mark as read** clears the current failure while keeping the chat and pending file reviews. A new failure brings the chat back.
- Double-click a row to open the chat or its file review. Escape from the Inbox returns to your draft.

The Inbox reads local state. Only the selected row gets a preview, with up to 30 paths and 1,600 characters of recent activity. Browsing the queue makes no model requests.

### Pull requests

Open [Pull Requests](docs/pull-requests.png) with Cmd-Shift-R. Tex suggests the GitHub.com origin from the selected project's local Git configuration. Choose a folder or enter `owner/repository`, then select **Load pull requests**. Tex uses your signed-in [GitHub CLI](https://cli.github.com/manual/gh_api) for GitHub requests. Browsing requires no agent subscription and makes no changes on GitHub.

- **All PRs** shows the selected repository. **My PRs** filters to PRs you authored. Cmd-F searches loaded titles, numbers, authors, branches and linked chat titles locally. **Show more** fetches the next 40 PRs. Use Up, Down, Home and End to navigate.
- **Needs attention** groups open PRs with conflicts, requested changes, missing reviews or unfinished or failing checks. **Ready** means no such blocker was reported. Confirm the current merge requirements on GitHub.
- Browse changes, [reviews and inline threads](docs/pull-reviews.png), checks, commits and activity. Click a file to collapse its diff. Tex pages through files 30 at a time, showing up to 2,000 lines per patch. It shows up to 50 reviews, 50 conversation comments, 50 threads with 10 comments each, 100 checks and 100 commits. Use **GitHub** to open the full PR in your browser.
- Right-click a PR to copy its URL. **Add to Chat** inserts just the link into the current draft. You decide whether to send it. Use the same action on an inline thread to add its discussion link.
- Hover a line in a text diff and select **+** to add a comment to that revision. Cmd-Enter saves the draft. Use [Review pull request](docs/submit-review.png) to choose **Comment**, **Approve** or **Request changes** and add a summary. You can comment on your own PR. Use **Discard review** to clear the draft after confirmation.
- **Submit** opens a confirmation with the repository, PR number, decision, full commit SHA and comment locations. **Confirm and send** posts the review. Tex checks the open PR and head again before posting and pins the review to that commit. If the head changes between GitHub requests, the review can land on the earlier commit. If the outcome is unclear, check GitHub before retrying.
- Review drafts stay in memory by repository, PR number and head SHA until discarded, submitted or the window reloads or closes. Each review can include up to 50 single-line comments on the old or new side. Tex leaves merging to GitHub and stores no GitHub CLI token.

### Plugins

1. Open **Customize → Plugins**. For [poteto’s pstack](https://github.com/cursor/plugins/tree/main/pstack), use **Install poteto’s pstack** or type `/add-plugin pstack` in chat. For another plugin, choose **Add folder** or enter a public GitHub repository or folder URL.
2. Choose **Add for Myself** for all projects on this Mac or **Add to Project** for the current folder. Click **Install**. GitHub imports use a temporary checkout and record the revision. Tex keeps an encrypted snapshot. To update it, remove the copy and install again.
3. Click a component name to read its instructions. Use **Add to Chat** to attach a skill, command or rule. Type `/poteto-mode` and press Tab to attach it, or send `/pstack:poteto-mode Review this change` directly. Only select instructions you trust. Sending includes the selected text in the prompt to your CLI or gateway. An agent must ask before Tex shares another linked Markdown file.
4. Use `/setup-pstack` to choose the pstack roles and models offered in Tex. Check **Subagents** to adjust the team for one turn. Tex sends the selected worker instructions in the launch brief you approve. The pstack worker gets its bundled worker guide and mode instructions. Setup leaves your Cursor settings alone.

Tex recognizes Cursor, Claude and root plugin manifests, Markdown skills, commands, agent templates and rules. Selection is explicit, including for rules. These are instruction files. Tex does not start plugin hooks, MCP servers, automation jobs, scripts or cloud workers. The underlying CLI can still use its own tools and settings. Some pstack workflows require additional tools or parallel worktrees. Tex runs up to four selected roles sequentially, once each per turn. Disabling or removing a plugin prevents new uses and leaves the source, active runs and existing history unchanged.

### Subagents

Open [Subagents](docs/subagents.png) beside **This Mac** before sending a prompt or follow-up. Add up to four named roles, each with its own signed-in CLI or gateway model, instructions and access level. Leave the CLI model blank for its default. Click **Apply** and tell the parent what you want it to delegate. For example, ask Codex to have a Claude Code reviewer inspect a patch and a Portkey model assess test coverage.

- The team applies to this turn only. The parent sees role names and may choose which to use. Each role can run once. Tex runs them sequentially in the same project and offers no further delegation to children. Stop cancels the active worker and pending handoffs.
- **Read-only** is the default. **Ask before edits** uses the CLI's normal permission flow or gateway approvals. A read-only parent keeps all roles read-only. Tex never passes its auto-approve setting to a child. A CLI's own settings and tools still apply.
- Check the destination and exact brief in chat or Inbox. Tex waits for approval before starting a fresh child session. Tex sends the brief, including role instructions, without automatically forwarding the parent transcript. A child can access the shared project. Each provider has its own billing and retention policies.
- Review the child's report before returning it. **Skip** at this step withholds the report from the parent. Tex keeps the result in encrypted local history and excludes that tool record from later gateway history. Shared files and changes remain visible to the parent even if you withhold the report.
- Gateway parents use the `tex_delegate` tool. CLI parents request a handoff with a standalone structured response, then Tex resumes the original session. This requires the model to follow the handoff instructions and the CLI to support resume.

### Signed-in coding agents

| Agent | Local interface | Notes |
| --- | --- | --- |
| Codex | `codex app-server` | Thread start and resume, streamed messages, commands and edit approvals |
| Claude Code | `claude --print` with streaming JSON | Stdio permission prompts and session resume. Restricted modes need a CLI with `--restricted`. |
| Gemini CLI | `gemini --acp` | Requires an account with continued Gemini CLI access and an ACP-capable version. |
| Antigravity | `agy acp` | Google alternative with personal OAuth and ACP session support |

See [Google's account changes](https://developers.google.com/gemini-code-assist/docs/deprecations/code-assist-individuals) for individual Gemini CLI users. Availability, limits, billing and permitted use depend on the CLI, sign-in method, plan and organization. Check the active account in each CLI. Tex checks for executables and does not inspect tokens or verify subscription status. The CLI owns authentication, settings and native sessions. Removing its history can make resume unavailable.

Tex starts a process for each CLI invocation, passes prompts over stdin, filters inherited environment variables and asks the CLI to disable telemetry where supported. Existing CLI permissions, trust rules, hooks, MCP servers and provider policies may still apply. Approval behavior varies. For example, Claude's restricted edits mode excludes shell commands. Chat requests read-only behavior from the CLI. Tex does not independently sandbox a third-party CLI.

### Direct gateways

Open **Settings → Add gateway**. Save one connection per API root. The API root includes the version prefix. Enter exact model or deployment IDs, one per line, or choose **Load models from gateway** to request `GET /models`. Discovery is optional. Saving settings does not make a model request. Select the desired model from the composer on a new task.

| Connection | Example API root | Credentials and routing |
| --- | --- | --- |
| Portkey | `https://api.portkey.ai/v1` or your company endpoint | Portkey key in `x-portkey-api-key`. Use the IDs from your [provider configuration](https://portkey.ai/models/providers), e.g. `@bedrock/team-model` and `@azure/team-deployment`. |
| OpenRouter | `https://openrouter.ai/api/v1` | Bearer key and a catalog ID, e.g. `openai/gpt-4.1-mini`. |
| OpenAI compatible | `https://gateway.example.com/v1` | Bearer key and the model IDs exposed by that gateway. |

These connections use streaming Chat Completions with function tools. Bedrock and Azure are reached through a compatible gateway. Native AWS signing, Azure resource APIs and company-specific auth flows are outside this interface. Tex requires HTTPS except for loopback HTTP and follows no redirects. It does not use a system proxy. Set limits on the gateway key. Provider charges are separate from coding CLI subscriptions.

Tex asks OpenRouter for [zero data retention](https://openrouter.ai/docs/guides/features/zdr) and [no provider data collection](https://openrouter.ai/docs/guides/routing/provider-selection). Account safety retention settings and upstream policies still matter. Some models may have no eligible route. OpenRouter responses have an 8,192 token cap per request. A turn can make several requests.

Each gateway task stays bound to one connection and model. Tex never retries against another configured destination. Changing a key for the same connection keeps the task binding. Removing a connection removes its Keychain item and leaves its earlier tasks readable. Adding a new connection creates a new identity.

## Data and permissions

- Tex has no application analytics, sync service, remote fonts or remote message images. Local history includes paths, conversations, session IDs, tool records, pending file contents, diffs, installed plugin documents, saved roles and gateway metadata. SQLCipher encrypts the database in `~/Library/Application Support/dev.binbandit.tex/`. A random 256-bit key lives in the login Keychain under `dev.binbandit.tex.history`. Gateway keys live separately under `dev.binbandit.tex.gateway`. Without the history key, existing history cannot be opened. Tex does not reset it automatically.
- Drafts and CLI defaults are in memory. **Delete task** removes that task's Tex history and review data. Archive only hides the task. Deleting a task does not undo files, erase backups, or remove CLI or provider records. Project files remain ordinary files on disk. macOS, CLIs, gateways and upstream providers have their own storage and retention behavior.
- Direct mode sends your prompt, any attached paths and up to 64,000 bytes of recent user and assistant messages from the same task. It does not automatically upload the workspace. During a turn it sends tool results to the same endpoint. Tools are limited to 32 calls per turn. Reads, lists and searches require approval. **Auto-approve edits** permits direct writes and edits. **Read only** excludes edits and shell. Denying a file or shell tool disables remaining tools for that gateway invocation. Subagent handoffs have their own decisions.
- Direct file tools reject path traversal, symlinks and common credential names. This is a name filter, not a secret scanner. **Shell runs unsandboxed as your user** and always requires approval in direct mode. It can access files outside the project or the network. Check the command and what it could print before approving.
- For write-capable runs Tex locally compares small UTF-8 files before and after. Review skips ignored files, common secret names, build and dependency directories, symlinks, binaries and files over 1 MiB. It stops at 20,000 files or 64 MiB of text. Changes from other programs during a run can appear. Review is a text comparison, not a complete filesystem backup. Permissions, renames, deleted parent directories and changes during a crash may need manual recovery.

## Checks

```sh
bun run lint
bun run test
bun run build
```

Tests use temporary workspaces, local CLI fixtures, encrypted test databases and loopback HTTP fixtures. They require no API keys or paid turns. Two opt-in tests use a local pstack checkout. A third test fetches the public GitHub plugin.

```sh
TEX_PSTACK_FIXTURE=/absolute/path/to/cursor/plugins/pstack cargo test --manifest-path src-tauri/Cargo.toml --bin tex-agents pstack -- --ignored
cargo test --manifest-path src-tauri/Cargo.toml --bin tex-agents imports_public_github_plugin -- --ignored
```

For the desktop regression suite, run `bunx playwright install chromium webkit`. Run `bun run test:ui` for Chromium and `bun run test:ui --webkit` for WebKit. Set `CHROMIUM_EXECUTABLE` to reuse an existing Chromium executable. See [implementation references](docs/reference.md) and the [Spice source pin](vendor/spice/README.md).
