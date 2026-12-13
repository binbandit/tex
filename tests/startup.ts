import assert from "node:assert/strict";
import type { Page } from "playwright";

export async function verifyStartup(page: Page, url: string) {
  page.setDefaultTimeout(5000);
  const errors: Error[] = [];
  page.on("pageerror", (error) => errors.push(error));
  await page.route("**/*", (route) => {
    const target = new URL(route.request().url());
    if (target.origin === new URL(url).origin) return route.continue();
    errors.push(new Error("Unexpected request to " + target.origin));
    return route.abort();
  });
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const notice = page.getByRole("alert").filter({ hasText: "bun run dev" });
  await page.goto(url);
  await notice.waitFor();
  await button("Dismiss").click();
  const composer = page.getByLabel("Prompt composer");
  await composer.fill("Keep this draft");
  await composer.press("Enter");
  await notice.waitFor();
  assert.equal(await composer.inputValue(), "Keep this draft");
  assert.equal(await page.getByRole("dialog").count(), 0);
  await button("Dismiss").click();

  await button("Settings").click();
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Add gateway" }).click();
  await settings.getByRole("alert").filter({ hasText: "bun run dev" }).waitFor();
  assert.equal(await page.getByLabel("API key").count(), 0);
  await settings.getByRole("button", { name: "Back", exact: true }).click();
  await button("Dismiss").click();

  await button("Customize").click();
  await button("Skills").click();
  await button("Choose folder").click();
  await notice.waitFor();
  await button("Pull Requests").click();
  await button("Choose project folder…").click();
  await page.getByRole("status").filter({ hasText: "bun run dev" }).waitFor();
  await page.getByLabel("GitHub repository").fill("sample/repo");
  await button("Load pull requests").click();
  await notice.waitFor();

  // A failed desktop handshake must not silently drop the user into a web preview.
  await page.addInitScript(() => {
    Object.assign(window, {
      __TAURI_INTERNALS__: {
        transformCallback: () => 1,
        invoke: async () => {
          throw new Error("Desktop handshake failed");
        },
      },
    });
  });
  await page.reload();
  await page.getByText(/Could not connect to Tex.*Desktop handshake failed/).waitFor();
  assert.equal(await composer.count(), 0);
  assert.deepEqual(errors, []);
  await page.close();
  console.log("Verified offline web preview and desktop startup errors.");
}
