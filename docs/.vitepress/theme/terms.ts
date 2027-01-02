export type Term = {
  name: string;
  text: string;
};

export const isTerm = (value: unknown): value is Term =>
  typeof value === "object" &&
  value !== null &&
  "name" in value &&
  typeof value.name === "string" &&
  "text" in value &&
  typeof value.text === "string";
