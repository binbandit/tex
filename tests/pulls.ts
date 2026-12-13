import assert from "node:assert/strict";
import type { Page } from "playwright";
import type { Pull, PullFile, PullDetail, PullPage } from "@/edges/pulls";

export async function verifyPulls(page: Page, url: string) {
  page.setDefaultTimeout(7000);
  const errors: Error[] = [];
  page.on("pageerror", (e) => errors.push(e));
  await page.route("**/*", (route) =>
    new URL(route.request().url()).hostname === "127.0.0.1" ? route.continue() : route.abort(),
  );
  await page.addInitScript(() => {
    const createdAt = new Date(Date.now() - 12 * 60000).toISOString();
    const author = { login: "maya" };
    function pull(
      number: number,
      title: string,
      headRefName: string,
      minutes: number,
      overrides: Partial<Pull> = {},
    ): Pull {
      return {
        number,
        title,
        headRefName,
        baseRefName: "main",
        state: "OPEN",
        isDraft: false,
        viewerDidAuthor: false,
        isInMergeQueue: false,
        updatedAt: new Date(Date.now() - minutes * 60000).toISOString(),
        author,
        additions: 148,
        deletions: 34,
        checks: "SUCCESS",
        oid: "ed102ac",
        mergeable: "MERGEABLE",
        reviewDecision: "APPROVED",
        ...overrides,
      };
    }
    const pulls = [
      pull(418, "Cache workspace settings between agent turns", "feat/settings-cache", 12, {
        viewerDidAuthor: true,
        checks: "FAILURE",
        reviewDecision: "REVIEW_REQUIRED",
        additions: 11,
        deletions: 2,
      }),
      pull(417, "Refactor OAuth PKCE callback handler", "fix/oauth-pkce", 41, {
        viewerDidAuthor: true,
        reviewDecision: "CHANGES_REQUESTED",
        checks: null,
        additions: 124,
      }),
      pull(416, "Update Rustls certificate verification", "chore/tls-13", 120, {
        checks: "FAILURE",
        reviewDecision: null,
        additions: 96,
        deletions: 61,
        author: { login: "kenji" },
      }),
      pull(415, "Generate typed OpenAPI v3 SDK bindings", "feat/openapi-v3", 181, {
        additions: 312,
        deletions: 18,
        author: { login: "sara" },
      }),
      pull(413, "Trim vendor chunk size with dynamic imports", "perf/bundle-audit", 301, {
        viewerDidAuthor: true,
        additions: 54,
        deletions: 82,
      }),
      pull(412, "Wire OTLP trace exporter for local agent runs", "draft/otel-traces", 366, {
        isDraft: true,
        checks: null,
        reviewDecision: null,
        additions: 78,
        deletions: 6,
        author: { login: "devon" },
      }),
    ];
    const files: PullFile[] = [
      {
        path: "src/workspace/settings.ts",
        previous: null,
        status: "modified",
        added: 5,
        removed: 2,
        patch:
          "@@ -38,5 +38,8 @@ export class WorkspaceSettings {\n   async load(id: string) {\n-    const settings = await this.read(id);\n-    return settings;\n+    const entry = this.cache.get(id);\n+    if (entry) return entry;\n+    const value = await this.read(id);\n+    this.cache.set(id, value);\n+    return value;\n   }\n }",
      },
      {
        path: "tests/settings.test.ts",
        previous: null,
        status: "added",
        added: 6,
        removed: 0,
        patch:
          "@@ -0,0 +1,6 @@\n+test('reuses settings for one workspace', async () => {\n+  const store = new WorkspaceSettings();\n+  const saved = await store.load('ledger');\n+  const cached = await store.load('ledger');\n+  expect(cached).toBe(saved);\n+});",
      },
    ];
    const activity = { author, createdAt, bodyText: "Updated cache tests." };
    const detail: PullDetail = {
      number: 418,
      headRefOid: "ed102ac",
      changedFiles: 2,
      bodyText:
        "Reuses workspace settings when a follow-up starts. Each workspace has its own cache, which is cleared on the next settings change.",
      comments: { totalCount: 1, nodes: [activity] },
      reviews: {
        totalCount: 1,
        nodes: [
          {
            author: { login: "sara" },
            createdAt,
            state: "COMMENTED",
            bodyText: "Can we cover invalidation?",
          },
        ],
      },
      reviewThreads: {
        totalCount: 1,
        nodes: [
          {
            path: "tests/settings.test.ts",
            line: 4,
            isResolved: false,
            comments: { totalCount: 1, nodes: [activity] },
          },
        ],
      },
      checks: {
        totalCount: 2,
        nodes: [
          { name: "macOS build", status: "COMPLETED", conclusion: "FAILURE" },
          { context: "Lint", state: "SUCCESS" },
        ],
      },
      commits: {
        totalCount: 1,
        nodes: [
          {
            commit: {
              oid: "ed102ac",
              messageHeadline: "Reuse the cached workspace",
              committedDate: createdAt,
              author: { name: "Maya" },
            },
          },
        ],
      },
    };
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
              id: number;
              ch: string;
              p: { repo: string; number: number; cursor: string };
            }[];
          },
        ) {
          if (cmd === "plugin:spice|connect") {
            port = args.port;
            return;
          }
          if (cmd === "plugin:dialog|open") return "/Repos/ledger-api";
          for (const { id, ch, p } of args.frames) {
            const action = ch.split(":").at(-1);
            let value: unknown;
            if (action === "snapshot")
              value = {
                tasks: [],
                preview: null,
                reviewCounts: {},
                preferences: {},
                agents: [{ agent: "codex", path: "/test/codex" }],
                gateways: [],
                detail: null,
                branch: null,
              };
            else if (action === "branch") value = "main";
            else if (action === "githubOrigin") value = "sample/ledger-api";
            else {
              if (p.repo !== "sample/ledger-api") throw Error("Incorrect repository");
              document.body.dataset.action = action;
              if (action === "pulls")
                value = {
                  nodes: p.cursor
                    ? [pull(399, "Earlier pull", "earlier", 999, { state: "MERGED" })]
                    : pulls,
                  pageInfo: { hasNextPage: !p.cursor, endCursor: p.cursor ? null : "more" },
                } satisfies PullPage;
              else if (action === "pullDetail") value = { ...detail, number: p.number };
              else if (action === "pullFiles")
                value = p.number === 418 ? files : [{ ...files[1], path: "other.md", patch: null }];
              else if (action === "openPull") {
                document.body.dataset.open = String(p.number);
                value = null;
              } else throw Error("Unexpected call " + action);
            }
            port.onmessage([{ k: "reply", id, ok: true, v: { ok: true, value } }]);
          }
        },
      },
    });
  });
  await page.goto(url);
  const btn = (name: string) => page.getByRole("button", { name, exact: true });
  const composer = page.getByLabel("Prompt composer");
  await btn("Open project").click();
  await page.getByText("main", { exact: true }).waitFor();
  await composer.fill("Check this");
  await page.keyboard.press("Meta+Shift+r");
  const input = page.getByLabel("GitHub repository", { exact: true });
  await page.waitForFunction(
    () =>
      document.querySelector<HTMLInputElement>("input.repo-input")?.value === "sample/ledger-api",
  );
  await page.keyboard.press("Meta+f");
  assert(await input.evaluate((el) => el === document.activeElement));
  assert.equal(await input.inputValue(), "sample/ledger-api");
  assert.equal(await page.locator("body").getAttribute("data-action"), null);
  await btn("Load pull requests").click();
  const details = page.getByLabel("Pull request details");
  await details.getByText("src/workspace/settings.ts").waitFor();
  await details.getByText("Reuses workspace settings", { exact: false }).waitFor();
  const pane = page.locator(".pulls .detail-container");
  const baseWidth = await pane.evaluate((node) => node.clientWidth);
  await page.setViewportSize({ width: 1920, height: 1080 });
  assert((await pane.evaluate((node) => node.clientWidth)) > baseWidth);
  await page.setViewportSize({ width: 760, height: 560 });
  assert(await details.evaluate((element) => element.scrollWidth <= element.clientWidth));
  assert(
    await page
      .getByRole("tab", { name: /Activity/ })
      .evaluate((el) => el.getBoundingClientRect().right <= innerWidth),
  );
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.getByRole("tab", { name: /Reviews/ }).click();
  await details.getByText("Can we cover invalidation?").waitFor();
  await page.keyboard.press("ArrowRight");
  await details.getByText("macOS build").waitFor();
  await page.getByRole("tab", { name: /Commits/ }).click();
  await details.getByText("Reuse the cached workspace").waitFor();
  await page.getByRole("tab", { name: /Activity/ }).click();
  await details.getByText("Updated cache tests.").waitFor();
  await page.getByRole("button", { name: /My PRs/ }).click();
  assert.equal(await page.locator(".pr-select").count(), 3);
  await page.keyboard.press("Meta+f");
  const search = page.getByLabel("Search pull requests");
  assert(await search.evaluate((el) => el === document.activeElement));
  await search.fill("fix/oauth");
  await details.getByText("other.md").waitFor();
  await details.getByText(/No text patch/).waitFor();
  await btn("GitHub").click();
  assert.equal(await page.locator("body").getAttribute("data-open"), "417");
  await btn("Clear search").click();
  await page.getByRole("button", { name: /All PRs/ }).click();
  await btn("Show more").click();
  await page.getByText("Earlier pull", { exact: true }).waitFor();
  await page.locator(".pr-select").first().click();
  await page.keyboard.press("End");
  await details.getByRole("heading", { name: "Earlier pull" }).waitFor();
  await page.keyboard.press("Home");
  await details
    .getByRole("heading", { name: "Cache workspace settings between agent turns" })
    .waitFor();
  await search.fill("#418");
  await search.press("Enter");
  await page.locator(".pr-select").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Copy URL" }).waitFor();
  await page.keyboard.press("Escape");
  await details.getByText("src/workspace/settings.ts").waitFor();
  await details.getByRole("button", { name: "Add to Chat" }).click();
  assert.equal(
    await composer.inputValue(),
    "Check this https://github.com/sample/ledger-api/pull/418",
  );
  assert.deepEqual(errors, []);
  console.log(
    "Verified explicit PR loading, review tabs, paging, filter, detail navigation and draft handoff.",
  );
}
