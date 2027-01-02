import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";

const THAI = "ตรวจว่าที่นี่ได้ผลลัพธ์ถูกต้อง กำลังดี";

const modelValue = async (page: Page) => (await page.locator("[data-ready-ms]").getAttribute("data-value")) ?? "";

const openEditor = async (page: Page) => {
  await page.goto("/?view=editor&theme=dark");
  await expect(page.locator("[data-ready-ms]")).toBeVisible({ timeout: 20_000 });
};

test("completes pm. from the app's types and picks an entry with the keyboard", async ({ page }) => {
  await openEditor(page);

  await page.keyboard.type("pm.res");
  const list = page.locator(".suggest-widget.visible");
  await expect(list.locator('.monaco-list-row[aria-label^="response,"]')).toBeVisible({ timeout: 20_000 });
  await page.keyboard.press("ArrowDown");
  const picked = await list.locator(".monaco-list-row.focused .label-name").innerText();
  await page.keyboard.press("Enter");

  expect(await modelValue(page)).toBe(`pm.${picked}`);
});

test("keeps typed Thai text as it is", async ({ page }) => {
  await openEditor(page);

  await page.keyboard.type(THAI);

  await expect.poll(() => modelValue(page)).toBe(THAI);
});

test("keeps composed Thai text as it is", async ({ page, browserName }) => {
  await openEditor(page);

  if (browserName === "chromium") {
    const session = await page.context().newCDPSession(page);
    const characters = [...THAI];
    for (const index of characters.keys()) {
      const text = characters.slice(0, index + 1).join("");
      await session.send("Input.imeSetComposition", { text, selectionStart: text.length, selectionEnd: text.length });
    }
    await session.send("Input.insertText", { text: THAI });
  } else {
    test.info().annotations.push({ type: "limit", description: "no composition API: inserted as one input event" });
    await page.keyboard.insertText(THAI);
  }

  await expect.poll(() => modelValue(page)).toBe(THAI);
});

test("removes one Thai mark for each Backspace", async ({ page }) => {
  await openEditor(page);
  await page.keyboard.type("ที่");

  for (const left of ["ที", "ท", ""]) {
    await page.keyboard.press("Backspace");
    await expect.poll(() => modelValue(page)).toBe(left);
  }
});

test("asks no other host for anything", async ({ page, context, baseURL }) => {
  const requested: string[] = [];
  context.on("request", (request) => requested.push(request.url()));
  page.on("websocket", (socket) => requested.push(socket.url()));

  await openEditor(page);
  await page.keyboard.type("pm.res");
  await expect(page.locator(".suggest-widget.visible")).toBeVisible({ timeout: 20_000 });

  const own = new URL(baseURL ?? "").host;
  const foreign = requested.map((url) => new URL(url)).filter((url) => !["data:", "blob:"].includes(url.protocol) && url.host !== own);
  expect(requested.length).toBeGreaterThan(0);
  expect(foreign.map(String)).toEqual([]);
});
