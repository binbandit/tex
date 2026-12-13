import assert from "node:assert/strict";
import type { Page } from "playwright";
import type { Snapshot, Task, InboxPreview } from "@/edges/agents";

export async function verifyInbox(page: Page, url: string) {
  page.setDefaultTimeout(5000);
  await page.route("**/*", (route) =>
    new URL(route.request().url()).hostname === "127.0.0.1" ? route.continue() : route.abort(),
  );
  const errors: Error[] = [];
  page.on("pageerror", (e) => errors.push(e));
  await page.addInitScript(() => {
    const task = (
      id: string,
      title: string,
      agent: Task["agent"],
      status: Task["status"],
      minutes: number,
    ): Task => ({
      id,
      title,
      agent,
      status,
      root: "/Repos/" + id,
      model: agent === "gateway" ? "bedrock/team-model" : "",
      gateway: agent === "gateway" ? "company" : null,
      permission: "ask",
      mode: "agents",
      updated: Date.now() - 60000 * minutes,
      archived: false,
      failureSeen: false,
      inputTokens: 0,
      outputTokens: 0,
    });
    const tasks = [
      task("ledger-api", "Verify the new migration", "claude", "approval", 2),
      task("pulse-web", "Refactor OAuth callback handler", "codex", "complete", 6),
      task("vault-cli", "Run the package checks", "gemini", "approval", 11),
      task("transport", "Update TLS verification tests", "gateway", "failed", 18),
      task("sdk", "Generate OpenAPI client bindings", "codex", "running", 1),
      task("dashboard", "Audit bundle size and tree-shaking", "claude", "running", 4),
      { ...task("archive", "Hidden error", "codex", "failed", 10), archived: true },
    ];
    const files = [{ path: "src/oauth.ts", added: 42, removed: 19, patch: "+ return result;" }];
    const decisions: unknown[] = [];
    type Port = { onmessage: (frames: unknown[]) => void };
    let port: Port;
    Object.assign(window, {
      __TAURI_INTERNALS__: {
        transformCallback() {
          return 0;
        },
        async invoke(
          cmd: string,
          args: {
            port: Port;
            frames: {
              ch: string;
              id: number;
              p: { id: string; inspect: string; approval: string; allow: boolean };
            }[];
          },
        ) {
          if (cmd === "plugin:spice|connect") {
            port = args.port;
            return;
          }
          for (const { ch, id, p } of args.frames) {
            const action = ch.split(":").at(-1);
            let value: Snapshot | null = null;
            const selected = tasks.find((t) => t.id === p.inspect);
            if (action === "snapshot") {
              const preview: InboxPreview | null = selected
                ? {
                    id: selected.id,
                    branch: "feat/key-rotation",
                    files: selected.id === "pulse-web" ? files : [],
                    latest:
                      selected.status === "failed"
                        ? "Tests exited with status 1"
                        : "Checking project files",
                    activity:
                      selected.status === "approval"
                        ? {
                            approval: "once-" + selected.id,
                            name: "Bash",
                            worker:
                              selected.id === "vault-cli" ? "Tests · Codex · test-model" : null,
                            args: {
                              command:
                                selected.id === "ledger-api"
                                  ? "bun test tests/migrations.test.ts"
                                  : "cargo test --workspace",
                            },
                          }
                        : null,
                    pending: selected.status === "approval" ? 1 : 0,
                  }
                : null;
              value = structuredClone({
                tasks,
                preview,
                reviewCounts: { "pulse-web": 1 },
                preferences: {},
                branch: "main",
                agents: [{ agent: "codex", path: "/test/codex" }],
                gateways: [
                  {
                    id: "company",
                    url: "https://company.invalid/v1",
                    portkey: true,
                    models: ["bedrock/team-model"],
                  },
                ],
                detail: p.id
                  ? { entries: [], live: null, changes: p.id === "pulse-web" ? files : [] }
                  : null,
              });
            } else if (action === "acknowledgeFailure") {
              const failed = tasks.find((t) => t.id === p.id);
              if (!failed || failed.status !== "failed") throw Error("Not a failed run");
              failed.failureSeen = true;
            } else if (action === "respond") {
              const active = tasks.find((t) => t.id === p.id);
              if (active?.status !== "approval" || p.approval !== "once-" + active.id)
                throw Error("Wrong approval");
              decisions.push(p);
              document.body.dataset.decisions = JSON.stringify(decisions);
              active.status = "running";
            } else if (action !== "branch") throw Error("Unexpected call " + ch);
            port.onmessage([{ k: "reply", id, ok: true, v: { ok: true, value } }]);
            if (action === "respond" || action === "acknowledgeFailure")
              port.onmessage([{ k: "event", ch: "spice-rpc:agents:e:changed", p: { id: p.id } }]);
          }
        },
      },
    });
  });
  await page.goto(url);
  const btn = (name: string) => page.getByRole("button", { name, exact: true });
  const composer = page.getByLabel("Prompt composer");
  await composer.fill("Keep my draft");
  await btn("Inbox").getByText("4", { exact: true }).waitFor();
  await btn("Inbox").click();
  const queue = page.getByLabel("Agent inbox queue");
  const details = page.getByLabel("Selected item details");
  await details.getByText(/bun test tests/).waitFor();
  const pane = page.locator(".inbox .detail-container");
  const baseWidth = await pane.evaluate((node) => node.clientWidth);
  await page.setViewportSize({ width: 1920, height: 1080 });
  assert((await pane.evaluate((node) => node.clientWidth)) > baseWidth);
  await page.setViewportSize({ width: 760, height: 560 });
  assert(
    await btn("Approve").evaluate((button) => {
      const bounds = button.getBoundingClientRect();
      return bounds.right <= innerWidth && bounds.bottom <= innerHeight;
    }),
  );
  await page.setViewportSize({ width: 1280, height: 800 });
  assert.equal(await queue.getByRole("button").count(), 6);
  await page.keyboard.press("Meta+Enter");
  assert.equal(await page.locator("body").getAttribute("data-decisions"), null);
  await page.keyboard.press("ArrowDown");
  await details.getByText("src/oauth.ts").waitFor();
  await page.keyboard.press("ArrowDown");
  await details.getByText(/cargo test/).waitFor();
  await details.getByText("Tests · Codex · test-model").waitFor();
  await btn("Skip").click();
  await details.getByText(/Skipped/).waitFor();
  await queue.getByText("Verify the new migration").click();
  await details.getByText(/bun test tests/).waitFor();
  await page.keyboard.press("Meta+Enter");
  await details.getByText(/Approved/).waitFor();
  await details.getByText(/Running in background/).waitFor();
  await page.keyboard.press("ArrowUp");
  await details.getByText("Tests exited with status 1").waitFor();
  assert.deepEqual(
    JSON.parse((await page.locator("body").getAttribute("data-decisions")) ?? "[]"),
    [
      { id: "vault-cli", approval: "once-vault-cli", allow: false },
      { id: "ledger-api", approval: "once-ledger-api", allow: true },
    ],
  );
  await page.getByRole("tab", { name: /Failed/ }).click();
  await details.getByText("Tests exited with status 1").waitFor();
  assert.equal(await queue.getByRole("button").count(), 1);
  await btn("Mark as read").click();
  await queue.getByText("No matching runs").waitFor();
  await page.keyboard.press("Escape");
  assert.equal(await composer.inputValue(), "Keep my draft");
  await page.keyboard.press("Meta+Shift+k");
  await btn("Toggle inspector").click();
  await details.waitFor({ state: "hidden" });
  await btn("Toggle inspector").click();
  await page.getByRole("tab", { name: /Needs action/ }).click();
  await btn("Review changes").click();
  await page
    .getByLabel("File diff")
    .getByText(/return result/)
    .waitFor();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Meta+[");
  assert.equal(await composer.inputValue(), "Keep my draft");
  assert.deepEqual(errors, []);
  console.log(
    "Verified cross-project decisions, inbox filters, review navigation and draft preservation.",
  );
}
