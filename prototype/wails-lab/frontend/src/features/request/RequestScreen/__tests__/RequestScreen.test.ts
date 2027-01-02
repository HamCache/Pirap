import { expect, test } from "@playwright/test";
import type { Locator, Page } from "@playwright/test";

const THEMES = ["light", "dark"] as const;

const DESKTOPS = ["white", "black"] as const;

const open = async (page: Page, theme: (typeof THEMES)[number]) => {
  await page.goto(`/?view=request&theme=${theme}`);
  await expect(page.getByRole("list", { name: "Collections" })).toBeVisible();
};

const askForTransparency = async (page: Page, value: "reduce" | "no-preference") => {
  const session = await page.context().newCDPSession(page);
  await session.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-transparency", value }] });
};

const contrastOnPixels = async (page: Page, text: Locator) => {
  const { color, opacity } = await text.evaluate((element) => {
    let opacity = 1;
    for (let at: Element | null = element; at; at = at.parentElement) opacity *= Number(getComputedStyle(at).opacity);

    return { color: getComputedStyle(element).color, opacity };
  });
  await text.evaluate((element) => element.setAttribute("style", "color: transparent !important"));
  const picture = await text.screenshot();
  await text.evaluate((element) => element.removeAttribute("style"));

  return page.evaluate(
    async ({ color, opacity, source }) => {
      const image = new Image();
      image.src = source;
      await image.decode();
      const canvas = Object.assign(document.createElement("canvas"), { width: image.width, height: image.height });
      const context = canvas.getContext("2d", { willReadFrequently: true });
      if (!context) throw new Error("no 2d context");
      const luminance = (channels: number[]) =>
        [0.2126, 0.7152, 0.0722].reduce((sum, weight, channel) => {
          const value = (channels[channel] ?? 0) / 255;

          return sum + weight * (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4);
        }, 0);
      context.fillStyle = color;
      context.fillRect(0, 0, 1, 1);
      const ink = [...context.getImageData(0, 0, 1, 1).data.slice(0, 3)];
      context.drawImage(image, 0, 0);
      const pixels = context.getImageData(0, 0, image.width, image.height).data;
      let worst = 21;
      for (let at = 0; at < pixels.length; at += 4) {
        const behind = [...pixels.slice(at, at + 3)];
        const ground = luminance(behind);
        const letter = luminance(ink.map((channel, index) => channel * opacity + (behind[index] ?? 0) * (1 - opacity)));
        worst = Math.min(worst, (Math.max(letter, ground) + 0.05) / (Math.min(letter, ground) + 0.05));
      }

      return worst;
    },
    { color, opacity, source: `data:image/png;base64,${picture.toString("base64")}` },
  );
};

test("the screen has its named landmarks", async ({ page }) => {
  await open(page, "light");

  await expect(page.getByRole("banner", { name: "แถบหัว" })).toBeVisible();
  await expect(page.getByRole("navigation", { name: "เมนูหลัก" }).getByRole("button")).toHaveCount(10);
  await expect(page.getByRole("list", { name: "Collections" })).toBeVisible();
  await expect(page.getByRole("main", { name: "Request ที่เปิดอยู่" })).toBeVisible();
  await expect(page.getByRole("contentinfo", { name: "แถบล่าง" })).toBeVisible();
});

test("the list draws only the rows near the view and reaches the last of 1,000", async ({ page }) => {
  await open(page, "light");
  const rows = page.getByRole("list", { name: "Collections" }).getByRole("listitem");
  await expect(rows.first()).toHaveAttribute("aria-setsize", "1000");
  expect(await rows.count()).toBeLessThan(80);

  await page.locator('[data-bench="list"]').evaluate((element) => element.scrollTo(0, element.scrollHeight));

  await expect(rows.last()).toHaveAttribute("aria-posinset", "1000");
  await expect(rows.last()).toBeInViewport();
  expect(await rows.count()).toBeLessThan(80);
});

for (const theme of THEMES) {
  for (const desktop of DESKTOPS) {
    test(`text on glass keeps 4.5:1 in ${theme} over a ${desktop} desktop`, async ({ page }) => {
      await open(page, theme);
      await page.evaluate((desktop) => document.body.style.setProperty("background", desktop), desktop);
      const side = page.getByRole("complementary", { name: "รายการ request" });
      const texts = {
        heading: side.getByRole("heading", { name: "Collections" }),
        get: side.getByRole("list").getByText("GET", { exact: true }).first(),
        put: side.getByRole("list").getByText("PUT", { exact: true }).first(),
        delete: side.getByRole("list").getByText("DEL", { exact: true }).first(),
        selectedMethod: side.getByRole("list").locator('[aria-current="true"] .method'),
        selectedName: side.getByRole("list").locator('[aria-current="true"] .name-text'),
        flowTag: side.getByRole("list").getByText("Flow", { exact: true }).first(),
        menu: page.getByRole("navigation").getByText("Flows"),
        version: page.getByRole("contentinfo").getByText("v0.2.0"),
      };

      for (const [name, text] of Object.entries(texts)) {
        expect(await contrastOnPixels(page, text), name).toBeGreaterThanOrEqual(4.5);
      }
    });
  }
}

const pictureOver = async (page: Page, desktop: (typeof DESKTOPS)[number], area: Locator) => {
  await page.evaluate((desktop) => document.body.style.setProperty("background", desktop), desktop);

  return (await area.screenshot()).toString("base64");
};

const glassAreas = (page: Page) => [page.getByRole("banner"), page.getByRole("navigation"), page.getByRole("complementary")];

test("the desktop shows through the glass and not through the panel", async ({ page, browserName }) => {
  if (browserName === "chromium") await askForTransparency(page, "no-preference");
  await open(page, "light");

  for (const area of glassAreas(page)) {
    const white = await pictureOver(page, "white", area);
    await expect.poll(() => pictureOver(page, "black", area)).not.toBe(white);
  }

  const panel = page.getByRole("main");
  expect(await pictureOver(page, "black", panel)).toBe(await pictureOver(page, "white", panel));
});

test("the glass is solid when the system asks for less transparency", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "Playwright can set this only through CDP");
  await askForTransparency(page, "reduce");
  await open(page, "light");

  for (const area of [page.getByRole("navigation"), page.getByRole("complementary")]) {
    const white = await pictureOver(page, "white", area);
    expect(await pictureOver(page, "black", area)).toBe(white);
  }
});
