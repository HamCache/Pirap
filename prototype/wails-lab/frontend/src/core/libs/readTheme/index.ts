const THEMES = ["light", "dark"] as const;

type Theme = (typeof THEMES)[number];

const isTheme = (input: string | null): input is Theme => THEMES.some((theme) => theme === input);

const readTheme = (search: string): Theme | null => {
  const theme = new URLSearchParams(search).get("theme");

  return isTheme(theme) ? theme : null;
};

export { readTheme };
export type { Theme };
