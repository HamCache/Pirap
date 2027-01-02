const VIEWS = ["request", "editor", "canvas", "assistant"] as const;

type View = (typeof VIEWS)[number];

const isView = (input: string | null): input is View => VIEWS.some((view) => view === input);

const readView = (search: string): View => {
  const view = new URLSearchParams(search).get("view");

  return isView(view) ? view : "request";
};

export { readView };
export type { View };
