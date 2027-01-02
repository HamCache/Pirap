export const releaseNote = (planned: unknown): string | undefined => {
  if (planned === true) return "This page describes the agreed design. Details can change before it ships.";
  if (typeof planned !== "number") return undefined;
  return `This page describes the design for version ${versionOf(planned)}. Details can change before it ships.`;
};

export const sectionNote = (phase: number): string =>
  `This section describes the design for version ${versionOf(phase)}. Details can change before it ships.`;

const buildOrder = [1, 2, 3, 7, 4, 5, 6, 8];

const versionOf = (phase: number): string => `0.${buildOrder.indexOf(phase) + 1}.0`;
