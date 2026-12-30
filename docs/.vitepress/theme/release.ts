export const releaseNote = (planned: unknown): string | undefined => {
  if (planned === true) return "This page describes the agreed design. Details can change before it ships.";
  if (typeof planned !== "number") return undefined;
  return `This page describes the design for phase ${planned}. Details can change before it ships.`;
};
