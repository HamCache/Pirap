import { Call, Events } from "@wailsio/runtime";

const SERVICE = "hamcache.work/pirap-lab/agent.Service";
const ANSWER_EVENT = "agent:answer";

type AnswerEvent =
  | { kind: "head"; status: number; headers: Record<string, string> }
  | { kind: "piece"; bytes: Uint8Array<ArrayBuffer> }
  | { kind: "failed"; error: string }
  | { kind: "done" };

type GoRequest = { id: string; provider: string; path: string; headers: Record<string, string>; body: string };

type Envelope = { id: string; kind: string; value: unknown };

const isRecord = (input: unknown): input is Record<string, unknown> => typeof input === "object" && input !== null;

const isHeaders = (input: unknown): input is Record<string, string> =>
  isRecord(input) && Object.values(input).every((value) => typeof value === "string");

const isEnvelope = (input: unknown): input is Envelope =>
  isRecord(input) && typeof input.id === "string" && typeof input.kind === "string" && "value" in input;

const parseAnswerEvent = ({ kind, value }: Envelope): AnswerEvent => {
  if (kind === "piece" && typeof value === "string") {
    return { kind, bytes: Uint8Array.from(atob(value), (char) => char.charCodeAt(0)) };
  }
  if (kind === "head" && isRecord(value) && typeof value.status === "number" && isHeaders(value.headers)) {
    return { kind, status: value.status, headers: value.headers };
  }
  if (kind === "end" && isRecord(value) && typeof value.error === "string") {
    return value.error === "" ? { kind: "done" } : { kind: "failed", error: value.error };
  }
  throw new TypeError(`Go sent an answer event of an unknown shape: ${kind}`);
};

const createId = (): string => crypto.getRandomValues(new Uint32Array(4)).join("-");

const openAnswer = (request: GoRequest, signal: AbortSignal): Promise<Response> => {
  const head = Promise.withResolvers<Response>();
  const listening = new AbortController();

  const stop = (): void => {
    listening.abort();
    void Call.ByName(`${SERVICE}.Stop`, request.id);
  };

  const body = new ReadableStream<Uint8Array>({
    start: (controller) => {
      const fail = (reason: unknown): void => {
        listening.abort();
        head.reject(reason);
        controller.error(reason);
      };

      const receive = (event: AnswerEvent): void => {
        switch (event.kind) {
          case "head":
            head.resolve(new Response(body, { status: event.status, headers: event.headers }));
            return;
          case "piece":
            controller.enqueue(event.bytes);
            return;
          case "failed":
            fail(new TypeError(event.error));
            return;
          case "done":
            listening.abort();
            controller.close();
            return;
          default: {
            const _exhaustive: never = event;
            return _exhaustive;
          }
        }
      };

      const abort = (): void => {
        stop();
        fail(signal.reason);
      };

      const unsubscribe = Events.On(ANSWER_EVENT, ({ data }: { data: unknown }) => {
        if (!isEnvelope(data) || data.id !== request.id) return;
        try {
          receive(parseAnswerEvent(data));
        } catch (error) {
          stop();
          fail(error);
        }
      });
      listening.signal.addEventListener("abort", unsubscribe);
      signal.addEventListener("abort", abort, { signal: listening.signal });
      Call.ByName(`${SERVICE}.Start`, request).catch(fail);
    },
    cancel: stop,
  });

  return head.promise;
};

const createGoFetch =
  (provider: string): typeof fetch =>
  async (input, init) => {
    const request = new Request(input, init);
    const body = await request.text();
    request.signal.throwIfAborted();

    return openAnswer(
      {
        id: createId(),
        provider,
        path: new URL(request.url).pathname,
        headers: Object.fromEntries(request.headers),
        body,
      },
      request.signal,
    );
  };

export { createGoFetch };
