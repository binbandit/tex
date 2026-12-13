import assert from "node:assert/strict";
import type { Page } from "playwright";
import type { Prompt } from "@/edges/agents";

export async function verifyPlugins(page: Page) {
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const composer = page.getByLabel("Prompt composer");
  const url = "https://github.com/cursor/plugins/tree/main/pstack";
  await page.setViewportSize({ width: 1280, height: 800 });
  await button("Customize").click();
  await button("Plugins").click();
  await page.locator(".plugins").getByRole("button", { name: "Add folder" }).click();
  assert.equal(await page.getByLabel("Plugin folder").inputValue(), "/test/project");
  await button("Close installation").click();
  await button("Install poteto’s pstack").click();
  assert.equal(await page.getByLabel("GitHub URL").inputValue(), url);
  await page.getByLabel("Plugin scope").selectOption("project");
  await button("Install").click();
  await button("Add to Chat poteto-mode").waitFor();
  assert.deepEqual(JSON.parse((await page.locator("body").getAttribute("data-install"))!), {
    source: url,
    root: "/test/project",
  });
  await page.getByTitle("Preview skills/poteto-mode/SKILL.md").click();
  await page.getByText("Only for local inspection").waitFor();
  await page.keyboard.press("Meta+f");
  const search = page.getByLabel("Filter plugins and skills");
  assert(await search.evaluate((el) => el === document.activeElement));
  await search.fill("poteto-agent");
  await button("Use in Subagents poteto-agent").waitFor();
  await search.fill("");
  await button("Configure setup-pstack").click();
  const defaults = page.getByRole("dialog", { name: "pstack defaults" });
  await defaults.getByLabel("Provider or CLI model").selectOption({ index: 1 });
  await button("Save defaults").click();
  await defaults.waitFor({ state: "hidden" });
  await page.setViewportSize({ width: 760, height: 560 });
  assert(await page.locator(".plugins").evaluate((el) => el.scrollWidth <= el.clientWidth));
  await page.keyboard.press("Escape");
  await composer.fill("/poteto-mode");
  await composer.press("Tab");
  await button("/pstack:poteto-mode").waitFor();
  assert.equal(await button("Subagents").locator("span").textContent(), "1");
  await composer.fill("Audit this change");
  await composer.press("Meta+Enter");
  await page.waitForFunction(() => document.body.dataset.sent?.includes("Audit this change"));
  const sent: Prompt = JSON.parse((await page.locator("body").getAttribute("data-sent"))!);
  assert.equal(sent.team?.[0]?.agent, "gateway");
  assert.deepEqual(sent.team?.[0]?.plugin, { id: "plugin", path: "agents/poteto-agent.md" });
  assert.deepEqual(sent.plugins, [{ id: "plugin", path: "skills/poteto-mode/SKILL.md" }]);
  assert.equal(sent.text, "Audit this change");
  await button("/pstack:poteto-mode").waitFor({ state: "hidden" });
  await composer.fill("/pstack:review Inspect the diff");
  await composer.press("Meta+Enter");
  await page.waitForFunction(() => document.body.dataset.sent?.includes("Inspect the diff"));
  const review: Prompt = JSON.parse((await page.locator("body").getAttribute("data-sent"))!);
  assert.equal(review.permission, "read");
  assert.equal(review.text, "Inspect the diff");
  await composer.fill("/add-plugin pstack");
  await composer.press("Meta+Enter");
  assert.equal(await page.getByLabel("GitHub URL").inputValue(), url);
  await button("Close installation").click();
  await page.getByRole("switch", { name: "Enable pstack" }).click();
  await page.getByRole("switch", { name: "Enable pstack", checked: false }).waitFor();
  assert(await button("Add to Chat poteto-mode").isDisabled());
  await button("Remove").click();
  await button("Remove plugin").click();
  await button("Install poteto’s pstack").waitFor();
  await page.keyboard.press("Escape");
  await composer.fill("/pstack:review Private review");
  await composer.press("Meta+Enter");
  await page.getByText(/This plugin command is unavailable/).waitFor();
  assert.equal(await composer.inputValue(), "/pstack:review Private review");
  assert.equal(await page.locator("body").getAttribute("data-sent"), JSON.stringify(review));
  console.log(
    "Verified plugin install, preview, role defaults, slash commands, scope, disabling and removal.",
  );
}
