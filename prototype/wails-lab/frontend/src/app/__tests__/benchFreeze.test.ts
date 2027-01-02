import { readFileSync } from "node:fs";
import { expect, test } from "@playwright/test";

const DRIVER = readFileSync("bench/driver.js", "utf8");

test("the bench reports a freeze that lasts until the end of the run", async ({ page }) => {
  test.setTimeout(60_000);
  const reported = Promise.withResolvers<{ items: number; gaps: number[]; error?: string }>();
  await page.exposeFunction("report", (message: string) => reported.resolve(JSON.parse(message)));
  await page.setContent(`<div data-bench="list" style="height:400px;overflow:auto">${Array.from({ length: 1000 }, (_, at) => `<div aria-posinset="${at + 1}" aria-setsize="1000" style="height:30px">row</div>`).join("")}</div>`);
  await page.addScriptTag({
    content: `Object.defineProperty(window, "webkit", { value: { messageHandlers: { external: { postMessage: window.report } } } });
      ${DRIVER}
      runBench("list");
      setTimeout(() => { const until = performance.now() + 3600; while (performance.now() < until); }, 22900);`,
  });

  const report = await reported.promise;

  expect(report.error).toBeUndefined();
  expect(Math.max(...report.gaps)).toBeGreaterThan(250);
});
