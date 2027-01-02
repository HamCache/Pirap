type Method = "GET" | "POST" | "PUT" | "PATCH" | "DELETE";

type BoxContent =
  | { kind: "start"; title: string }
  | { kind: "request"; number: string; title: string; method: Method; note: string }
  | { kind: "condition"; number: string; title: string; note: string }
  | { kind: "wait"; number: string; title: string }
  | { kind: "fail"; title: string }
  | { kind: "loop"; number: string; title: string; note: string };

type FlowBox = {
  id: string;
  parentId?: string;
  x: number;
  y: number;
  width: number;
  height: number;
  content: BoxContent;
};

type FlowLink = { id: string; from: string; to: string; branch?: "yes" | "no" };

type Flow = { boxes: FlowBox[]; links: FlowLink[] };

const MAIN_COUNT = 48;
const LOOP_SIZE = 6;
const LOOP_AT = [5, 20];
const CONDITION_AT = 3;

const WIDTH = 232;
const HEIGHT = 50;
const PILL_WIDTH = 96;
const PILL_HEIGHT = 30;
const GAP = 44;
const LOOP_WIDTH = 304;
const LOOP_HEAD = 60;
const LOOP_GAP = 30;

const METHODS = ["POST", "GET", "PUT", "PATCH", "DELETE"] as const;
const REQUESTS = ["Sign up", "Create order", "Get order", "Pay order", "Receipt", "Send email"];

const centred = (width: number) => (WIDTH - width) / 2;

const requestContent = (number: string, index: number): BoxContent => ({
  kind: "request",
  number,
  title: REQUESTS[index % REQUESTS.length] ?? "Request",
  method: METHODS[index % METHODS.length] ?? "GET",
  note: "Copied from Orders",
});

const stepContent = (number: string, index: number): BoxContent =>
  index % 4 === 3 ? { kind: "wait", number, title: "Wait 500 ms" } : requestContent(number, index);

const loopChildren = (loopId: string, loopNumber: string): Flow => {
  const boxes: FlowBox[] = [
    {
      id: `${loopId}-start`,
      parentId: loopId,
      x: (LOOP_WIDTH - PILL_WIDTH) / 2,
      y: LOOP_HEAD,
      width: PILL_WIDTH,
      height: PILL_HEIGHT,
      content: { kind: "start", title: "Round start" },
    },
  ];
  let top = LOOP_HEAD + PILL_HEIGHT + LOOP_GAP;

  for (let step = 1; step < LOOP_SIZE; step += 1) {
    boxes.push({
      id: `${loopId}-${step}`,
      parentId: loopId,
      x: (LOOP_WIDTH - WIDTH) / 2,
      y: top,
      width: WIDTH,
      height: HEIGHT,
      content: stepContent(`${loopNumber}.${step}`, step),
    });
    top += HEIGHT + LOOP_GAP;
  }

  const links = boxes.slice(1).map((box, index) => {
    const from = boxes[index]?.id ?? loopId;

    return { id: `${from}-${box.id}`, from, to: box.id };
  });

  return { boxes, links };
};

const LOOP_HEIGHT = LOOP_HEAD + PILL_HEIGHT + LOOP_GAP + (LOOP_SIZE - 1) * (HEIGHT + LOOP_GAP);

const sampleFlow = (): Flow => {
  const boxes: FlowBox[] = [
    { id: "start", x: centred(PILL_WIDTH), y: 0, width: PILL_WIDTH, height: PILL_HEIGHT, content: { kind: "start", title: "Start" } },
  ];
  const links: FlowLink[] = [];
  const lineCount = MAIN_COUNT - 2;
  let top = PILL_HEIGHT + GAP;
  let previous = "start";

  for (let step = 1; step <= lineCount; step += 1) {
    const number = String(step);
    const id = `step-${step}`;
    const branch = previous === `step-${CONDITION_AT}` ? "yes" : undefined;
    links.push({ id: `${previous}-${id}`, from: previous, to: id, ...(branch && { branch }) });
    previous = id;

    if (LOOP_AT.includes(step)) {
      const children = loopChildren(id, number);
      boxes.push(
        {
          id,
          x: centred(LOOP_WIDTH),
          y: top,
          width: LOOP_WIDTH,
          height: LOOP_HEIGHT,
          content: { kind: "loop", number, title: "Repeat until status = paid", note: "At most 10 rounds" },
        },
        ...children.boxes,
      );
      links.push(...children.links);
      top += LOOP_HEIGHT + GAP;
      continue;
    }

    const content: BoxContent =
      step === CONDITION_AT
        ? { kind: "condition", number, title: "status = 201", note: "Previous step's result" }
        : stepContent(number, step - 1);
    boxes.push({ id, x: 0, y: top, width: WIDTH, height: HEIGHT, content });

    if (step === CONDITION_AT) {
      boxes.push({ id: "fail", x: WIDTH + 56, y: top + HEIGHT + GAP / 2, width: 160, height: 36, content: { kind: "fail", title: "End as failed" } });
      links.push({ id: `${id}-fail`, from: id, to: "fail", branch: "no" });
    }

    top += HEIGHT + GAP;
  }

  return { boxes, links };
};

export { sampleFlow };
export type { BoxContent, Flow, FlowBox, FlowLink, Method };
