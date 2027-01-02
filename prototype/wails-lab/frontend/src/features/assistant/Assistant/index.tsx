import { memo, useCallback, useId, useState } from "react";
import type { ChangeEvent, SubmitEvent } from "react";
import { useAnswer } from "@lab/services/assistant/useAnswer";

const Assistant = memo(function Assistant() {
  const [question, setQuestion] = useState("");
  const { answer, send, stop } = useAnswer();
  const questionId = useId();
  const isWriting = answer.kind === "writing";

  const handleChange = useCallback((event: ChangeEvent<HTMLTextAreaElement>) => setQuestion(event.target.value), []);

  const handleSubmit = useCallback(
    (event: SubmitEvent<HTMLFormElement>) => {
      event.preventDefault();
      void send(question);
    },
    [question, send],
  );

  return (
    <main data-view="assistant" className="flex h-screen flex-col gap-4 p-16">
      <form onSubmit={handleSubmit} className="flex flex-col gap-2">
        <label htmlFor={questionId}>Question</label>
        <textarea id={questionId} value={question} onChange={handleChange} rows={3} className="border p-2" />

        <div className="flex gap-2">
          <button type="submit" disabled={isWriting || question.trim() === ""} className="border px-3 py-1">
            Send
          </button>

          <button type="button" disabled={!isWriting} onClick={stop} className="border px-3 py-1">
            Stop
          </button>
        </div>
      </form>

      <output htmlFor={questionId} data-answer={answer.kind} className="overflow-auto whitespace-pre-wrap">
        {answer.kind === "idle" ? null : answer.text}
      </output>

      {answer.kind === "failed" ? <p role="alert">{answer.error}</p> : null}
    </main>
  );
});

Assistant.displayName = "Assistant";

export { Assistant };
