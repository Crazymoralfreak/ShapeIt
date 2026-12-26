import { test, expect } from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import { startServe } from "./shapeit.mjs";

let shapeit;
test.beforeAll(async () => { shapeit = await startServe(); });
test.afterAll(() => shapeit?.stop());

test("the start screen is there by role and name", async ({ page }) => {
  await page.goto(shapeit.url);
  await expect(page.getByRole("button", { name: "File" })).toBeVisible();
  await expect(page.getByText("Start", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "New document" })).toBeVisible();
});

test("a menu opens with a click and closes with Escape", async ({ page }) => {
  await page.goto(shapeit.url);
  await page.getByRole("button", { name: "File" }).click();
  await expect(page.getByRole("button", { name: /^Save as…/ })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("button", { name: /^Save as…/ })).toHaveCount(0);
});

test("settings open by their key and take typed text", async ({ page }) => {
  await page.goto(shapeit.url);
  await expect(page.getByRole("button", { name: "File" })).toBeVisible();
  await page.keyboard.press("Control+Comma");
  const address = page.getByRole("textbox", { name: "Chat model address" });
  await expect(address).toBeVisible();
  await address.fill("http://localhost:11434/v1");
  await expect.poll(() => address.inputValue()).toBe("http://localhost:11434/v1");
  await page.getByRole("button", { name: "Close window" }).click();
  await expect(address).toHaveCount(0);
});

test("the page has no accessibility violations axe can find", async ({ page }) => {
  await page.goto(shapeit.url);
  await expect(page.getByRole("button", { name: "File" })).toBeVisible();
  const results = await new AxeBuilder({ page })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"])
    .analyze();
  expect(results.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
});

test("the page refuses an address without the secret", async ({ request }) => {
  const bare = shapeit.url.replace(/\?s=.*/, "");
  const answer = await request.get(bare);
  expect(answer.status()).toBe(403);
});
