import { useCallback, useEffect, useRef, useState } from "react";
import { createGoFetch } from "@lab/core/libs/goFetch";

const MODEL = "claude-sonnet-5-6";
const MAX_STEPS = 3;

type Answer =
  | { kind: "idle" }
  | { kind: "writing"; text: string }
  | { kind: "done"; text: string }
  | { kind: "stopped"; text: string }
  | { kind: "failed"; text: string; error: string };

const ask = async (question: string, signal: AbortSignal) => {
  const { createAnthropic } = await import("@ai-sdk/anthropic");
  const { isStepCount, jsonSchema, streamText, tool } = await import("ai");
  const anthropic = createAnthropic({
    baseURL: "https://provider.invalid/v1",
    apiKey: "held-by-go",
    fetch: createGoFetch("anthropic"),
  });

  return streamText({
    model: anthropic(MODEL),
    prompt: question,
    tools: {
      windowSize: tool({
        description: "Read the size of the Pirap window in CSS pixels",
        inputSchema: jsonSchema<Record<string, never>>({ type: "object", properties: {}, additionalProperties: false }),
        execute: () => ({ width: window.innerWidth, height: window.innerHeight }),
      }),
    },
    stopWhen: isStepCount(MAX_STEPS),
    abortSignal: signal,
  }).stream;
};

const toMessage = (error: unknown): string => (error instanceof Error ? error.message : String(error));

const useAnswer = () => {
  const [answer, setAnswer] = useState<Answer>({ kind: "idle" });
  const current = useRef<AbortController | null>(null);

  const stop = useCallback(() => current.current?.abort(), []);

  const send = useCallback(
    async (question: string) => {
      stop();
      const controller = new AbortController();
      current.current = controller;
      const show = (next: Answer): void => {
        if (current.current === controller) setAnswer(next);
      };
      let text = "";
      show({ kind: "writing", text });
      try {
        for await (const part of await ask(question, controller.signal)) {
          if (part.type === "error") throw part.error;
          if (part.type === "text-delta") {
            text += part.text;
            show({ kind: "writing", text });
          }
        }
        show({ kind: controller.signal.aborted ? "stopped" : "done", text });
      } catch (error) {
        show(controller.signal.aborted ? { kind: "stopped", text } : { kind: "failed", text, error: toMessage(error) });
      }
    },
    [stop],
  );

  useEffect(() => stop, [stop]);

  return { answer, send, stop };
};

export { useAnswer };
export type { Answer };
