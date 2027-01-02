import { expect, test } from "@playwright/test";
import { readTheme } from "../index";

const cases = [
  { name: "light", search: "?theme=light", theme: "light" },
  { name: "dark beside another parameter", search: "?view=flows&theme=dark", theme: "dark" },
  { name: "an unknown theme", search: "?theme=sepia", theme: null },
  { name: "no theme", search: "", theme: null },
] as const;

for (const { name, search, theme } of cases) {
  test(`readTheme reads ${name}`, () => {
    expect(readTheme(search)).toBe(theme);
  });
}
