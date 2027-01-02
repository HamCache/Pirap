import { expect, test } from "@playwright/test";
import type { Locator, Page } from "@playwright/test";

type Point = { x: number; y: number };

const boxOf = (page: Page, id: string) => page.locator(`[data-node-id="${id}"]`);
const lineOf = (page: Page, id: string) => page.locator(`.react-flow__edge[data-id="${id}"] path.react-flow__edge-path`);

const rectOf = async (target: Locator) => {
  const rect = await target.boundingBox();
  if (!rect) throw new Error("the element has no bounding box");

  return rect;
};

const centreOf = async (target: Locator): Promise<Point> => {
  const { x, y, width, height } = await rectOf(target);

  return { x: x + width / 2, y: y + height / 2 };
};

const drag = async (page: Page, from: Point, by: Point) => {
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x + by.x, from.y + by.y, { steps: 10 });
  await page.mouse.up();
};

const zoomNow = (page: Page) =>
  page.locator(".react-flow__viewport").evaluate((element) => new DOMMatrix(getComputedStyle(element).transform).a);

const pinch = (page: Page, deltaY: number, at: Point) =>
  page.locator(".react-flow__pane").evaluate(
    (pane, { deltaY, at }) => {
      pane.dispatchEvent(new WheelEvent("wheel", { deltaY, ctrlKey: true, clientX: at.x, clientY: at.y, bubbles: true, cancelable: true }));
    },
    { deltaY, at },
  );

const zoomTo = async (page: Page, target: number, at: Point) => {
  const start = await zoomNow(page);
  await pinch(page, -10, at);
  await expect.poll(() => zoomNow(page)).toBeGreaterThan(start);
  const probe = await zoomNow(page);
  await pinch(page, -10 * (Math.log(target / probe) / Math.log(probe / start)), at);
  await expect.poll(() => zoomNow(page)).toBeCloseTo(target, 2);
};

for (const theme of ["light", "dark"] as const) {
  test.describe(`canvas in ${theme}`, () => {
    test.beforeEach(async ({ page }) => {
      await page.goto(`/?view=canvas&theme=${theme}`);
      await expect(boxOf(page, "step-1")).toBeVisible();
    });

    test("has all 60 boxes", async ({ page }) => {
      await expect(page.locator("[data-node-id]")).toHaveCount(60);
    });

    test("moves a dragged box and its line", async ({ page }) => {
      const box = boxOf(page, "step-2");
      const before = await rectOf(box);
      const line = await lineOf(page, "step-1-step-2").getAttribute("d");

      await drag(page, await centreOf(box), { x: 120, y: 30 });

      const after = await rectOf(box);
      expect(after.x - before.x).toBeCloseTo(120, -0.5);
      expect(after.y - before.y).toBeCloseTo(30, -0.5);
      await expect(lineOf(page, "step-1-step-2")).not.toHaveAttribute("d", line ?? "");
    });

    test("puts a dragged box back with Undo", async ({ page }) => {
      const box = boxOf(page, "step-2");
      const before = await rectOf(box);
      await drag(page, await centreOf(box), { x: 120, y: 30 });

      await page.getByRole("button", { name: "Undo" }).click();

      await expect.poll(async () => (await rectOf(box)).x).toBeCloseTo(before.x, 0);
    });

    test("leaves Undo off after a click", async ({ page }) => {
      await boxOf(page, "step-2").click();

      await expect(page.getByRole("button", { name: "Undo" })).toBeDisabled();
    });

    test("makes a line from one handle to another", async ({ page }) => {
      const edges = page.locator(".react-flow__edge");
      await expect(lineOf(page, "step-1-step-2")).toBeAttached();
      const count = await edges.count();
      const from = await centreOf(boxOf(page, "step-1").locator(".react-flow__handle.source"));
      const to = await centreOf(boxOf(page, "step-3").locator(".react-flow__handle.target"));

      await drag(page, from, { x: to.x - from.x, y: to.y - from.y });

      await expect(edges).toHaveCount(count + 1);
    });

    test("zooms with a pinch between 0.25 and 2", async ({ page }) => {
      const at = await centreOf(page.locator(".react-flow__pane"));

      for (let turn = 0; turn < 40; turn += 1) await pinch(page, -100, at);
      await expect.poll(() => zoomNow(page)).toBeCloseTo(2, 3);

      for (let turn = 0; turn < 40; turn += 1) await pinch(page, 100, at);
      await expect.poll(() => zoomNow(page)).toBeCloseTo(0.25, 3);
    });

    for (const zoom of [0.5, 1, 1.5]) {
      test(`moves the box under the pointer by the drag distance at zoom ${zoom}`, async ({ page }) => {
        const box = boxOf(page, "step-2");
        await zoomTo(page, zoom, await centreOf(box));
        const before = await rectOf(box);
        const neighbour = await rectOf(boxOf(page, "step-1"));

        await drag(page, await centreOf(box), { x: 100, y: 20 });

        const after = await rectOf(box);
        expect(Math.abs(after.x - before.x - 100)).toBeLessThan(2);
        expect(Math.abs(after.y - before.y - 20)).toBeLessThan(2);
        expect(await rectOf(boxOf(page, "step-1"))).toEqual(neighbour);
      });
    }

    test("moves the boxes of a loop with its frame", async ({ page }) => {
      const frame = boxOf(page, "step-5");
      const child = boxOf(page, "step-5-1");
      const frameBefore = await rectOf(frame);
      const childBefore = await rectOf(child);

      await drag(page, { x: frameBefore.x + frameBefore.width - 12, y: frameBefore.y + 12 }, { x: 80, y: 40 });

      const frameAfter = await rectOf(frame);
      const childAfter = await rectOf(child);
      expect(frameAfter.x - frameBefore.x).toBeCloseTo(80, -0.5);
      expect(childAfter.x - childBefore.x).toBeCloseTo(frameAfter.x - frameBefore.x, 0);
      expect(childAfter.y - childBefore.y).toBeCloseTo(frameAfter.y - frameBefore.y, 0);
    });

    test("keeps a box inside its loop", async ({ page }) => {
      const frame = boxOf(page, "step-5");
      const child = boxOf(page, "step-5-1");
      const frameBefore = await rectOf(frame);
      const childBefore = await rectOf(child);

      await drag(page, await centreOf(child), { x: 400, y: -200 });

      const outer = await rectOf(frame);
      const inner = await rectOf(child);
      expect(outer).toEqual(frameBefore);
      expect(inner.x - childBefore.x).toBeGreaterThan(5);
      expect(inner.x).toBeGreaterThanOrEqual(outer.x - 1);
      expect(inner.y).toBeGreaterThanOrEqual(outer.y - 1);
      expect(inner.x + inner.width).toBeLessThanOrEqual(outer.x + outer.width + 1);
      expect(inner.y + inner.height).toBeLessThanOrEqual(outer.y + outer.height + 1);
    });
  });
}
