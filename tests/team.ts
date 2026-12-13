import assert from "node:assert/strict";
import type { Page } from "playwright";

export async function verifyScaling(page: Page, chat: boolean) {
  const composer = page.locator(".composer-stack");
  await composer.waitFor();
  let last = 0;
  for (const width of [760, 1280, 1920, 2560]) {
    await page.setViewportSize({ width, height: Math.max(560, Math.floor(width * 0.625)) });
    const size = await composer.evaluate((node) => node.clientWidth);
    assert(size > last, "Composer must grow with the window at " + width);
    last = size;
    if (chat) {
      const transcript = await page.locator(".messages-feed").evaluate((node) => node.clientWidth);
      assert(Math.abs(size - transcript) <= 2, "Match the transcript and composer widths");
    }
    assert.equal(
      await page.locator(".composer-box").evaluate((node) => node.scrollWidth - node.clientWidth),
      0,
    );
    assert(
      await page.getByRole("button", { name: "Subagents" }).evaluate((node) => {
        const bounds = node.getBoundingClientRect();
        return bounds.right <= innerWidth && bounds.bottom <= innerHeight;
      }),
    );
  }
  await page.setViewportSize({ width: 800, height: 640 });
}

export async function verifyTeam(page: Page) {
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const dialog = page.getByRole("dialog", { name: "Subagents" });
  const role = dialog.getByLabel("Subagent role name");
  await button("Subagents").click();
  await button("Add role").click();
  await role.first().fill("Reviewer");
  await dialog.getByLabel("CLI model ID").fill("test-model");
  await dialog.getByLabel("Subagent instructions").fill("Review the changes for regressions.");
  await button("Add role").click();
  await role.nth(1).fill("reviewer");
  assert(await button("Apply").isDisabled());
  await role.nth(1).fill("Architect");
  await dialog.getByLabel("Provider or CLI model").nth(1).selectOption({ index: 1 });
  await dialog
    .getByLabel("Subagent instructions")
    .nth(1)
    .fill("Check the public API and module boundaries.");
  await page.setViewportSize({ width: 1280, height: 800 });
  await button("Apply").click();
  await button("Subagents").click();
  await page.setViewportSize({ width: 760, height: 560 });
  await button("Add role").click();
  await role.nth(2).fill("Docs");
  await button("Add role").click();
  await role.nth(3).fill("Tests");
  assert(await button("Add role").isDisabled());
  assert(
    await dialog.evaluate(
      (node) => node.scrollWidth === node.clientWidth && node.clientHeight <= innerHeight,
    ),
  );
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  assert.equal(await button("Subagents").locator("span").textContent(), "2");
  const composer = page.getByLabel("Prompt composer");
  await composer.fill("Delegate a review");
  await composer.press("Meta+Enter");
  await page.getByText("Start Reviewer").waitFor();
  const payload = await page.locator("body").getAttribute("data-sent");
  assert(payload);
  assert.deepEqual(JSON.parse(payload).team, [
    {
      name: "Reviewer",
      agent: "codex",
      model: "test-model",
      gateway: "",
      permission: "read",
      instructions: "Review the changes for regressions.",
    },
    {
      name: "Architect",
      agent: "gateway",
      model: "@bedrock/team-model",
      gateway: "company",
      permission: "read",
      instructions: "Check the public API and module boundaries.",
    },
  ]);
  await page.getByText("Codex · test-model", { exact: true }).waitFor();
  await page.getByText("Check the tests. Report any gaps.").waitFor();
  await page.setViewportSize({ width: 1920, height: 1080 });
  await button("Approve").click();
  await page.getByText("Result to share").waitFor();
  await page.getByText("Reviewed the tests.").waitFor();
  await button("Skip").click();
  await page.getByText("Result to share").waitFor({ state: "hidden" });
  const decision = await page.locator("body").getAttribute("data-decision");
  assert(decision);
  assert.deepEqual(JSON.parse(decision), { id: "turn", approval: "return", allow: false });
  assert.equal(await button("Subagents").locator("span").count(), 0);
  console.log(
    "Verified chat resizing, role configuration, handoff consent and withholding results.",
  );
}
