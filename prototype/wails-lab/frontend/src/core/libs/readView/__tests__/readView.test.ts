import { expect, test } from "@playwright/test";
import { readView } from "../index";

const cases = [
  { name: "the named view", search: "?theme=dark&view=canvas", view: "canvas" },
  { name: "request for an unknown view", search: "?view=settings", view: "request" },
  { name: "request without a view", search: "", view: "request" },
] as const;

for (const { name, search, view } of cases) {
  test(`readView reads ${name}`, () => {
    expect(readView(search)).toBe(view);
  });
}
