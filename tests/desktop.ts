// Exercise the real Spice client and React app with a local transport at the WebView boundary.
import assert from "node:assert/strict";
import { chromium, webkit } from "playwright";
import { preview } from "vite";
import { verifyScaling, verifyTeam } from "./team";
import { verifyInbox } from "./inbox";
import { verifyPlugins } from "./plugins";
import { verifyPulls } from "./pulls";
import { verifyStartup } from "./startup";

const browser = process.argv.includes("--webkit")
  ? await webkit.launch()
  : await chromium.launch({ executablePath: process.env.CHROMIUM_EXECUTABLE });
const server = await preview({ preview: { host: "127.0.0.1", port: 0, open: false } });
try {
  const page = await browser.newPage({ viewport: { width: 800, height: 640 } });
  page.setDefaultTimeout(5000);
  const errors: Error[] = [];
  page.on("pageerror", (error) => errors.push(error));
  await page.route("**/*", (route) =>
    new URL(route.request().url()).hostname === "127.0.0.1" ? route.continue() : route.abort(),
  );
  await page.addInitScript(() => {
    type Port = { onmessage: (frames: unknown[]) => void };
    type Frame = { id: number; ch: string; p: Record<string, unknown> };
    let port: Port;
    const gateways: { id: string; models: unknown; portkey: unknown; url: unknown }[] = [];
    const plugins: Record<string, unknown>[] = [];
    const tasks: Record<string, unknown>[] = [];
    let handoff: "start" | "return" | null = null;
    const preferences: Record<string, unknown> = {};
    Object.assign(window, {
      __TAURI_INTERNALS__: {
        transformCallback() {
          return 0;
        },
        async invoke(
          cmd: string,
          args: { port: Port; frames: Frame[]; options?: { multiple?: boolean } },
        ) {
          if (cmd === "plugin:dialog|open")
            return args.options?.multiple ? ["/test/project/SKILL.md"] : "/test/project";
          if (cmd === "plugin:spice|connect") {
            port = args.port;
            return;
          }
          for (const { id, ch, p } of args.frames) {
            const action = ch.split(":").at(-1);
            let value: unknown = null;
            switch (action) {
              case "snapshot":
                value = structuredClone({
                  reviewCounts: {},
                  preview: null,
                  preferences,
                  gateways,
                  plugins,
                  tasks,
                  detail: p.id
                    ? {
                        entries: [
                          {
                            kind: "user",
                            text: "Keep this draft private",
                            files: [],
                            time: Date.now(),
                          },
                          { kind: "assistant", text: "Private project", time: Date.now() },
                        ],
                        live: handoff
                          ? {
                              text: "",
                              stream: "delegation",
                              worker: "Reviewer · Codex",
                              activity: {
                                handoff: true,
                                worker: "Reviewer · Codex",
                                name:
                                  handoff === "start" ? "Start Reviewer" : "Return Reviewer result",
                                approval: handoff,
                                args:
                                  handoff === "start"
                                    ? {
                                        from: "Portkey · @azure/team-deployment",
                                        destination: "Codex · test-model",
                                        role: "Reviewer",
                                        access: "Read-only",
                                        brief: "Check the tests.\nReport any gaps.",
                                      }
                                    : {
                                        from: "Reviewer · Codex",
                                        destination: "Portkey · @azure/team-deployment",
                                        result: "Reviewed the tests.",
                                      },
                              },
                            }
                          : null,
                        changes: [{ path: "README.md", added: 1, removed: 0, patch: "+test text" }],
                      }
                    : null,
                  branch: "main",
                  agents: [{ agent: "codex", path: "/test/codex" }],
                });
                break;
              case "installPlugin":
                document.body.dataset.install = JSON.stringify(p);
                value = "plugin";
                plugins.push({
                  ...p,
                  id: value,
                  name: "pstack",
                  version: "0.15.51",
                  description: "A collection of coding workflows for agents.",
                  revision: "67f6abcbeaa4b549c30f7fd7074424b3f747dcab",
                  enabled: true,
                  team: [],
                  unsupported: ["Automations"],
                  components: ["poteto-mode", "setup-pstack", "review", "poteto-agent"].map(
                    (name) => ({
                      name,
                      kind: name === "poteto-agent" ? "agent" : "skill",
                      description: "Apply the chosen workflow to this task.",
                      path:
                        name === "poteto-agent"
                          ? "agents/poteto-agent.md"
                          : "skills/" + name + "/SKILL.md",
                      readOnly: name === "review",
                    }),
                  ),
                });
                break;
              case "previewPlugin":
                value = "Only for local inspection";
                break;
              case "removePlugin":
                plugins.splice(0);
                break;
              case "updatePlugin":
                Object.assign(plugins[0]!, p);
                break;
              case "projectFiles":
                value = {
                  paths: [
                    ".agents/skills/review/SKILL.md",
                    "src/App.tsx",
                    "AGENTS.md",
                    "README.md",
                  ],
                  truncated: false,
                };
                break;
              case "setPreference":
                preferences[String(p.name)] = p.enabled;
                break;
              case "discover":
                value = [
                  "@bedrock/team-model",
                  "@azure/team-deployment",
                  "@bedrock-au/au.anthropic.claude-opus-5-5-20260101-v1:0",
                ];
                break;
              case "configure":
                gateways.push({ id: "company", models: p.models, portkey: p.portkey, url: p.url });
                break;
              case "branch":
                value = "main";
                break;
              case "respond":
                if (p.approval !== handoff) throw Error("Wrong handoff decision");
                handoff = handoff === "start" && p.allow ? "return" : null;
                const task = tasks.find((t) => t.id === p.id);
                if (task) task.status = handoff ? "approval" : "complete";
                document.body.dataset.decision = JSON.stringify(p);
                port.onmessage([{ k: "event", ch: "spice-rpc:agents:e:changed", p: { id: p.id } }]);
                break;
              case "send":
                if (p.team && !p.plugins) handoff = "start";
                value = p.id || "turn";
                if (p.id)
                  tasks.splice(
                    tasks.findIndex((t) => t.id === p.id),
                    1,
                  );
                tasks.push({
                  ...p,
                  id: value,
                  title: p.text,
                  status: handoff ? "approval" : "complete",
                  updated: Date.now(),
                  inputTokens: 0,
                  outputTokens: 0,
                  archived: false,
                });
                document.body.dataset.sent = JSON.stringify(p);
                break;
              default:
                throw new Error("Unexpected call " + ch);
            }
            port.onmessage([{ k: "reply", id, ok: true, v: { ok: true, value } }]);
            // The composer must see saved roles even before an update notification arrives.
            if (
              action === "removePlugin" ||
              action === "configure" ||
              action === "send" ||
              action === "setPreference"
            )
              port.onmessage([{ k: "event", ch: "spice-rpc:agents:e:changed", p: { id: "" } }]);
          }
        },
      },
    });
  });
  const url = server.resolvedUrls?.local[0];
  assert(url);
  await verifyStartup(await browser.newPage(), url);
  await page.goto(url);
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button("Inbox").waitFor();
  await verifyScaling(page, false);
  await page.keyboard.press("Meta+Shift+k");
  await page.getByText("All caught up").waitFor();
  await page.keyboard.press("Escape");
  await button("Settings").click();
  const settings = page.getByRole("dialog", { name: "Settings" });
  await page.keyboard.press("Meta+f");
  assert(
    await settings.getByLabel("Search Settings").evaluate((el) => el === document.activeElement),
  );
  await settings.getByLabel("Search Settings").fill("Chat Width");
  await settings.getByLabel("Chat Width").selectOption("Wide");
  await page.locator('[data-wide="true"]').waitFor();
  await settings.getByLabel("Chat Width").selectOption("Normal");
  await page.locator('[data-wide="false"]').waitFor();
  await settings.getByRole("button", { name: "Agents", exact: true }).click();
  await settings.getByRole("switch", { name: "Submit with ⌘ + Enter" }).click();
  await settings.getByRole("switch", { name: "Submit with ⌘ + Enter", checked: true }).waitFor();
  await settings.getByRole("button", { name: "Back", exact: true }).click();
  await button("Customize").click();
  await button("Models").click();
  await button("Add gateway").click();
  await page.getByLabel("API key").fill("fixture-key");
  await button("Load models from gateway").click();
  await page.waitForFunction(() =>
    document.querySelector("dialog textarea")?.textContent?.includes("@azure/team-deployment"),
  );
  await button("Save gateway").click();
  await button("Agent and model").click();
  const filter = page.getByLabel("Search models");
  await filter.fill("missing");
  await page.getByText("No models found").waitFor();
  await filter.fill("opus 5.5");
  await button("Portkey · AU · Opus 5.5").waitFor();
  await filter.fill("azure");
  assert.equal(await button("Portkey · @bedrock/team-model").count(), 0);
  await button("Portkey · @azure/team-deployment").click();
  await button("Chat").click();
  const composer = page.getByLabel("Prompt composer");
  await composer.fill("Keep this draft private");
  await composer.press("Shift+Tab");
  assert.equal(await button("Build").getAttribute("aria-pressed"), "true");
  await composer.press("Shift+Tab");
  await composer.press("Shift+Tab");
  assert.equal(await button("Chat").getAttribute("aria-pressed"), "true");
  await page.keyboard.press("Meta+/");
  await filter.fill("Portkey");
  await filter.press("ArrowUp");
  await filter.press("Enter");
  assert.equal(
    await button("Agent and model").getAttribute("title"),
    "Portkey · @bedrock/team-model",
  );
  await page.keyboard.press("Meta+/");
  await filter.fill("azure");
  await filter.press("Enter");
  await page.keyboard.press("Meta+e");
  await page.getByText("No pending changes").waitFor();
  await page.keyboard.press("Alt+Meta+b");
  await page.getByLabel("Workspace panel", { exact: true }).waitFor({ state: "hidden" });
  await page.keyboard.press("Meta+t");
  await page.getByLabel("Search panels").waitFor();
  await page.locator("#panel-options input:focus").waitFor();
  await page.getByLabel("Search panels").press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await page.getByText("Choose a project to browse its files.").waitFor();
  await page.keyboard.press("Escape");
  await button("Open project").click();
  await page.getByText("main", { exact: true }).waitFor();
  assert.equal(await composer.inputValue(), "Keep this draft private");
  assert.equal(await button("Chat").getAttribute("aria-pressed"), "true");
  await page.keyboard.press("Meta+g");
  await button("src").click();
  await button("Attach src/App.tsx").click();
  await button("Attached src/App.tsx").waitFor();
  await page.locator('[aria-label="Prompt composer"]:focus').waitFor();
  await page.getByLabel("Find project files").fill("readme");
  await button("Attach README.md").waitFor();
  const divider = page.getByRole("separator", { name: "Resize workspace panel" });
  const width = async () =>
    page.getByLabel("Workspace panel", { exact: true }).evaluate((el) => el.clientWidth);
  await page.setViewportSize({ width: 1280, height: 800 });
  const startWidth = await width();
  await divider.press("ArrowLeft");
  assert.equal(await width(), startWidth + 20);
  await page.setViewportSize({ width: 1920, height: 1000 });
  assert(Math.abs((await width()) - (startWidth + 20) * 1.5) <= 1);
  await page.setViewportSize({ width: 1280, height: 800 });
  await divider.dblclick();
  assert.equal(await width(), startWidth);
  await page.setViewportSize({ width: 800, height: 640 });
  await page.getByTitle("Expand panel").click();
  await page.getByTitle("Restore panel").click();
  await page.keyboard.press("Escape");
  await page.getByLabel("Workspace panel", { exact: true }).waitFor({ state: "hidden" });
  await button("App.tsx").click();
  await page.keyboard.press("Meta+p");
  await page.getByRole("option", { name: "Attach AGENTS.md" }).waitFor();
  await page.keyboard.press("Meta+p");
  await page.getByRole("option", { name: "Attach src/App.tsx", selected: true }).waitFor();
  await page.keyboard.press("Meta+[");
  assert.equal(await button("Chats").getAttribute("aria-pressed"), "true");
  await page.keyboard.press("Meta+k");
  await page.keyboard.press("Meta+k");
  await page.getByRole("combobox").waitFor({ state: "hidden" });
  await page.keyboard.press("Meta+k");
  const search = page.getByRole("combobox");
  await button("Files").click();
  await search.fill("readme");
  await page.getByRole("option", { name: "Attach README.md" }).waitFor();
  await search.press("Enter");
  await button("README.md").click();
  assert.equal(await composer.inputValue(), "Keep this draft private");
  await page.keyboard.press("Meta+k");
  await search.fill("agents.md");
  await page.getByRole("option", { name: "Attach AGENTS.md" }).click();
  await button("AGENTS.md").click();
  await composer.fill("Keep this draft private @read");
  await button("README.md ↵").waitFor();
  await composer.press("Tab");
  await button("README.md").click();
  assert.equal(await composer.inputValue(), "Keep this draft private ");
  await composer.fill("Keep this draft private /review");
  await button(".agents/skills/review/SKILL.md ↵").waitFor();
  await composer.press("Enter");
  await button("SKILL.md").click();
  assert.equal(
    await composer.inputValue(),
    "Follow the attached SKILL.md. Keep this draft private ",
  );
  await composer.fill("Keep this draft private");
  await button("Customize").click();
  await button("Skills").click();
  await button("Attach review").click();
  assert.equal(
    await composer.inputValue(),
    "Follow the attached SKILL.md. Keep this draft private",
  );
  await button("SKILL.md").click();
  await composer.fill("Keep this draft private /");
  await button("Attach project skill ↵").click();
  assert.equal(
    await composer.inputValue(),
    "Follow the attached SKILL.md. Keep this draft private ",
  );
  await button("SKILL.md").click();
  await composer.fill("Keep this draft private @");
  await composer.press("Enter");
  await button("SKILL.md").click();
  await composer.fill("Keep this draft private");
  await composer.press("End");
  await composer.press("Enter");
  assert.equal(await composer.inputValue(), "Keep this draft private\n");
  assert.equal(await page.locator("body").getAttribute("data-sent"), null);
  await composer.fill("Keep this draft private");
  await composer.press("Meta+Enter");
  await page.locator(".thread-row.active").waitFor();
  const payload = await page.locator("body").getAttribute("data-sent");
  assert(payload);
  assert.deepEqual(JSON.parse(payload), {
    id: "",
    text: "Keep this draft private",
    root: "/test/project",
    agent: "gateway",
    gateway: "company",
    model: "@azure/team-deployment",
    permission: "read",
    mode: "chat",
    files: [],
  });
  await page.setViewportSize({ width: 1280, height: 800 });
  const rail = page.getByLabel("Chat tools", { exact: true });
  const workspace = page.getByLabel("Workspace panel", { exact: true });
  const chatColumn = page.locator(".canvas-center");
  const chatWidth = () => chatColumn.evaluate((el) => el.clientWidth);
  await rail.waitFor();
  const initial = await chatWidth();
  await composer.fill("Preserve this follow-up");
  await button("Hide Apps Panel").click();
  await rail.waitFor({ state: "hidden" });
  assert((await chatWidth()) > initial);
  await page.keyboard.press("Alt+Meta+b");
  await rail.getByRole("button", { name: "Files" }).click();
  await workspace.getByRole("button", { name: "Hide Apps Panel" }).click();
  await workspace.waitFor({ state: "hidden" });
  assert.equal(
    await rail.isVisible(),
    false,
    "Closing the workspace should give the full column back to chat",
  );
  await page.setViewportSize({ width: 800, height: 640 });
  await button("Show Apps Panel").click();
  await workspace.getByRole("button", { name: "Files", pressed: true }).waitFor();
  await page.getByTitle("Expand panel").click();
  await button("Hide Apps Panel").click();
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.keyboard.press("Meta+n");
  await page.keyboard.press("Meta+1");
  await page.locator(".thread-row.active").waitFor();
  await button("Show Apps Panel").click();
  await rail.getByRole("button", { name: "Chat info" }).click();
  await page.keyboard.press("Alt+Meta+b");
  await workspace.waitFor({ state: "hidden" });
  assert(!(await rail.isVisible()));
  assert.equal(await composer.inputValue(), "Preserve this follow-up");
  await composer.fill("");
  await page.setViewportSize({ width: 800, height: 640 });
  await page.keyboard.press("Meta+f");
  const find = page.getByLabel("Find in Chat");
  await find.fill("private");
  await page.getByText("1 of 2").waitFor();
  await find.press("Enter");
  await page.getByText("2 of 2").waitFor();
  await find.press("Escape");
  await find.waitFor({ state: "hidden" });
  await page.keyboard.press("Meta+Shift+p");
  await search.fill("review changes");
  await search.press("Enter");
  await page.getByRole("button", { name: /README.md/ }).click();
  await page.keyboard.press("Meta+f");
  await page.getByLabel("Find in Changes").fill("+test");
  await page.getByText("1 of 1").waitFor();
  await page.keyboard.press("Escape");
  await page.getByLabel("File diff").getByText("test text").click();
  await page.keyboard.press("Meta+f");
  await page.getByLabel("Find in Changes").waitFor();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await page.locator(".thread-row.active").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Rename" }).click();
  await page.getByLabel("Task title").waitFor();
  await page.keyboard.press("Escape");
  await page.getByTitle("Sidebar filters").click();
  await button("In progress only").click();
  await page.getByText("No chats in progress").waitFor();
  await button("In progress only").click();
  await page.keyboard.press("Escape");
  await button("New Chat").click();
  await page.keyboard.press("Meta+[");
  await page.locator(".thread-row.active").waitFor();
  await page.keyboard.press("Meta+]");
  await page.locator(".thread-row.active").waitFor({ state: "hidden" });
  await page.keyboard.down("Control");
  await page.keyboard.press("Shift+Tab");
  await page.getByRole("dialog", { name: "Recent chats" }).waitFor();
  await page.keyboard.press("Escape");
  await page.keyboard.up("Control");
  await page.getByRole("dialog", { name: "Recent chats" }).waitFor({ state: "hidden" });
  assert.equal(await page.locator(".thread-row.active").count(), 0);
  await page.keyboard.down("Control");
  await page.keyboard.press("Tab");
  await page.getByRole("dialog", { name: "Recent chats" }).waitFor();
  await page.keyboard.up("Control");
  await page.locator(".thread-row.active").waitFor();
  await page.keyboard.press("Meta+n");
  await page.keyboard.press("Meta+1");
  await page.locator(".thread-row.active").waitFor();
  await page.keyboard.press("Meta+n");
  await page.locator(".thread-row.active").waitFor({ state: "hidden" });
  await page.keyboard.press("Meta+k");
  await search.fill("azure");
  await search.press("Enter");
  await page.locator(".thread-row.active").waitFor();
  assert.equal(await page.evaluate(() => localStorage.length + sessionStorage.length), 0);
  await verifyScaling(page, true);
  await verifyTeam(page);
  await verifyPlugins(page);
  assert.deepEqual(errors, []);
  console.log(
    "Verified navigation, shortcuts, menus, Find, settings, context and read-only gateway routing.",
  );
  await verifyInbox(await browser.newPage({ viewport: { width: 1280, height: 800 } }), url);
  await verifyPulls(await browser.newPage({ viewport: { width: 1280, height: 800 } }), url);
} finally {
  await browser.close();
  await server.close();
}
