// Command stream opens the assistant page in a real Wails window, plays the
// provider on this computer and checks how the answers travel.
package main

import (
	"cmp"
	"context"
	"crypto/rand"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"log/slog"
	"net/http"
	"net/http/httptest"
	"os"
	"slices"
	"strings"
	"sync"
	"time"

	"github.com/wailsapp/wails/v3/pkg/application"

	"hamcache.work/pirap-lab/agent"
	"hamcache.work/pirap-lab/frontend"
)

const (
	pieceCount   = 200
	stallAfter   = 100
	pieceGap     = 20 * time.Millisecond
	probeTimeout = 45 * time.Second
	closeTimeout = 5 * time.Second

	askStream = "stream 200 pieces"
	askStall  = "stall in the middle"
	askTool   = "use one tool"
)

var errChecksFailed = errors.New("a check failed")

func main() {
	exit(run())
}

func run() error {
	canary := "canary-" + rand.Text()
	provider := &mockProvider{}
	server := httptest.NewServer(provider)
	defer server.Close()
	saved, err := agent.NewAnthropic(server.URL, canary)
	if err != nil {
		return fmt.Errorf("save provider: %w", err)
	}
	page, err := pageWithProbe()
	if err != nil {
		return fmt.Errorf("prepare page: %w", err)
	}
	reports := make(chan report, 1)
	service := agent.NewService(agent.New(map[agent.ProviderID]agent.Provider{agent.Anthropic: saved}))
	verdict := make(chan error, 1)
	app := application.New(application.Options{
		Name:     "Pirap Lab stream check",
		Services: []application.Service{application.NewService(service)},
		Assets: application.AssetOptions{
			Handler:        application.AssetFileServerFS(frontend.Assets),
			Middleware:     probeRoutes(page, reports),
			DisableLogging: true,
		},
		LogLevel: slog.LevelWarn,
		// On macOS the process ends inside Quit, and Run never returns.
		PostShutdown: func() {
			select {
			case err := <-verdict:
				exit(err)
			default:
				exit(errors.New("the window closed before the checks ended"))
			}
		},
		Mac: application.MacOptions{
			ActivationPolicy: application.ActivationPolicyAccessory,
			ApplicationShouldTerminateAfterLastWindowClosed: true,
		},
	})
	app.Window.NewWithOptions(application.WebviewWindowOptions{
		Title:        "Pirap Lab stream check",
		Width:        1024,
		Height:       640,
		URL:          "/?view=assistant",
		ShowInactive: true,
	})
	go func() {
		defer func() {
			time.AfterFunc(closeTimeout, func() { exit(fmt.Errorf("the window did not close within %s", closeTimeout)) })
			app.Quit()
		}()
		select {
		case seen := <-reports:
			verdict <- judge(seen, provider, canary)
		case <-time.After(probeTimeout):
			verdict <- fmt.Errorf("the page sent no report within %s", probeTimeout)
		}
	}()
	if err := app.Run(); err != nil {
		return fmt.Errorf("run window: %w", err)
	}
	return errors.New("the window closed without a verdict")
}

func exit(err error) {
	if err != nil {
		slog.Error("stream failed", "error", err)
		os.Exit(1)
	}
	os.Exit(0)
}

func pageWithProbe() ([]byte, error) {
	index, err := fs.ReadFile(frontend.Assets, "dist/index.html")
	if err != nil {
		return nil, err
	}
	html := strings.Replace(string(index), "<head>", `<head><script src="/probe.js"></script>`, 1)
	return []byte(html), nil
}

func probeRoutes(page []byte, reports chan<- report) application.Middleware {
	return func(next http.Handler) http.Handler {
		routes := http.NewServeMux()
		routes.Handle("/", next)
		routes.HandleFunc("GET /{$}", func(w http.ResponseWriter, _ *http.Request) {
			w.Header().Set("Content-Type", "text/html; charset=utf-8")
			_, _ = w.Write(page)
		})
		routes.HandleFunc("GET /probe.js", func(w http.ResponseWriter, _ *http.Request) {
			w.Header().Set("Content-Type", "text/javascript; charset=utf-8")
			_, _ = w.Write([]byte(probe))
		})
		routes.HandleFunc("POST /probe/report", func(w http.ResponseWriter, r *http.Request) {
			var seen report
			if err := json.NewDecoder(r.Body).Decode(&seen); err != nil {
				seen = report{Error: fmt.Sprintf("unreadable report: %v", err)}
			}
			select {
			case reports <- seen:
			default:
			}
			w.WriteHeader(http.StatusNoContent)
		})
		return routes
	}
}

type report struct {
	Error  string `json:"error"`
	Stream struct {
		Error        string  `json:"error"`
		Text         string  `json:"text"`
		Kind         string  `json:"kind"`
		SeenAt       []int64 `json:"seenAt"`
		FirstFrameAt int64   `json:"firstFrameAt"`
	} `json:"stream"`
	Stall struct {
		Error     string `json:"error"`
		Text      string `json:"text"`
		Kind      string `json:"kind"`
		PressedAt int64  `json:"pressedAt"`
	} `json:"stall"`
	Tool struct {
		Error string `json:"error"`
		Text  string `json:"text"`
		Kind  string `json:"kind"`
	} `json:"tool"`
	Width         int      `json:"width"`
	Height        int      `json:"height"`
	KeysFromPage  []string `json:"keysFromPage"`
	Events        []string `json:"events"`
	CallResponses []string `json:"callResponses"`
	HTML          []string `json:"html"`
	State         []string `json:"state"`
}

type check struct {
	name   string
	detail string
	passed bool
}

func judge(seen report, provider *mockProvider, canary string) error {
	if seen.Error != "" {
		return fmt.Errorf("probe: %s", seen.Error)
	}
	provider.mu.Lock()
	defer provider.mu.Unlock()
	var failed []string
	for _, c := range []check{
		checkPieces(seen, provider),
		checkStop(seen, provider),
		checkTool(seen, provider),
		checkKey(seen, provider, canary),
		checkHeaders(seen, provider, canary),
	} {
		mark := "ok  "
		if !c.passed {
			mark = "FAIL"
			failed = append(failed, c.name)
		}
		fmt.Printf("%s %s: %s\n", mark, c.name, c.detail)
	}
	if len(failed) > 0 {
		return fmt.Errorf("%w: %s", errChecksFailed, strings.Join(failed, ", "))
	}
	return nil
}

func checkPieces(seen report, provider *mockProvider) check {
	c := check{name: "1-pieces"}
	if seen.Stream.Error != "" {
		c.detail = seen.Stream.Error
		return c
	}
	arrived, left := seen.Stream.SeenAt, provider.leftAt
	if len(arrived) != pieceCount || len(left) != pieceCount {
		c.detail = fmt.Sprintf("%d pieces left the server, %d reached the page", len(left), len(arrived))
		return c
	}
	var gaps, delays []int64
	for i := range arrived {
		delays = append(delays, arrived[i]-left[i])
		if i > 0 {
			gaps = append(gaps, arrived[i]-arrived[i-1])
		}
	}
	span, serverSpan := arrived[pieceCount-1]-arrived[0], left[pieceCount-1]-left[0]
	inOrder := seen.Stream.Text == piecesText(pieceCount) && seen.Stream.Kind == "done"
	spread := span*10 >= serverSpan*9 && percentile(gaps, 50) >= pieceGap.Milliseconds()/2
	c.passed = inOrder && spread && delays[0] <= 200
	c.detail = fmt.Sprintf(
		"first piece %d ms (frame %d ms), all in order %t, gap p50 %d ms p95 %d ms max %d ms, delay p50 %d ms p95 %d ms, spread over %d ms of the server's %d ms",
		delays[0], seen.Stream.FirstFrameAt-left[0], inOrder,
		percentile(gaps, 50), percentile(gaps, 95), slices.Max(gaps),
		percentile(delays, 50), percentile(delays, 95), span, serverSpan)
	return c
}

func percentile(values []int64, percent int) int64 {
	sorted := slices.Sorted(slices.Values(values))
	return sorted[(len(sorted)-1)*percent/100]
}

func checkStop(seen report, provider *mockProvider) check {
	if seen.Stall.Error != "" {
		return check{name: "2-stop", detail: seen.Stall.Error}
	}
	if provider.cancelledAt == 0 {
		return check{name: "2-stop", detail: "the server never saw a cancel"}
	}
	delay := provider.cancelledAt - seen.Stall.PressedAt
	return check{
		name:   "2-stop",
		passed: delay <= 1000 && seen.Stall.Kind == "stopped" && seen.Stall.Text == piecesText(stallAfter),
		detail: fmt.Sprintf("cancel reached the server %d ms after Stop, page is %q with %d pieces kept",
			delay, seen.Stall.Kind, strings.Count(seen.Stall.Text, "p")),
	}
}

func checkTool(seen report, provider *mockProvider) check {
	if seen.Tool.Error != "" {
		return check{name: "3-tool", detail: seen.Tool.Error}
	}
	want := fmt.Sprintf(`{"width":%d,"height":%d}`, seen.Width, seen.Height)
	return check{
		name:   "3-tool",
		passed: provider.toolResult == want && seen.Tool.Kind == "done" && seen.Tool.Text == toolAnswer,
		detail: fmt.Sprintf("second request carried %s from the window, page shows %q", provider.toolResult, seen.Tool.Text),
	}
}

func checkKey(seen report, provider *mockProvider, canary string) check {
	decoded := decodePieces(seen.Events)
	places := []struct {
		name    string
		texts   []string
		control string
	}{
		{"DOM", seen.HTML, piecesText(stallAfter)},
		{"state", seen.State, askStream},
		{"events", seen.Events, agent.EventName},
		{"event bytes", decoded, "p199"},
		{"call responses", seen.CallResponses, ""},
	}
	c := check{name: "4-key", passed: len(provider.headers) > 0}
	var counts []string
	for _, place := range places {
		holds := func(part string) bool {
			return slices.ContainsFunc(place.texts, func(text string) bool { return strings.Contains(text, part) })
		}
		if holds(canary) || !holds(place.control) {
			c.passed = false
		}
		counts = append(counts, fmt.Sprintf("%s %d texts, key %t, control %t", place.name, len(place.texts), holds(canary), holds(place.control)))
	}
	for _, header := range provider.headers {
		if header.Get("X-Api-Key") != canary {
			c.passed = false
		}
	}
	c.detail = fmt.Sprintf("server got the key in %d requests; %s", len(provider.headers), strings.Join(counts, "; "))
	return c
}

func decodePieces(events []string) []string {
	var decoded []string
	for _, event := range events {
		var sent struct {
			Data struct {
				Kind  string          `json:"kind"`
				Value json.RawMessage `json:"value"`
			} `json:"data"`
		}
		if json.Unmarshal([]byte(event), &sent) != nil || sent.Data.Kind != "piece" {
			continue
		}
		var encoded string
		if json.Unmarshal(sent.Data.Value, &encoded) != nil {
			continue
		}
		if bytes, err := base64.StdEncoding.DecodeString(encoded); err == nil {
			decoded = append(decoded, string(bytes))
		}
	}
	return decoded
}

func checkHeaders(seen report, provider *mockProvider, canary string) check {
	leaked := 0
	for _, header := range provider.headers {
		keys := header.Values("X-Api-Key")
		if header.Get("Authorization") != "" || len(keys) != 1 || keys[0] != canary || strings.Contains(fmt.Sprint(header), "from-the-page") {
			leaked++
		}
	}
	sent := len(seen.KeysFromPage)
	return check{
		name:   "5-headers",
		passed: leaked == 0 && sent > 0 && sent == len(provider.headers) && !slices.Contains(seen.KeysFromPage, ""),
		detail: fmt.Sprintf("page set authorization and x-api-key (%s) on %d requests, %d of %d reached the server with them",
			strings.Join(slices.Compact(slices.Sorted(slices.Values(seen.KeysFromPage))), ", "), sent, leaked, len(provider.headers)),
	}
}

const toolAnswer = "the tool answered"

type mockProvider struct {
	mu          sync.Mutex
	headers     []http.Header
	leftAt      []int64
	cancelledAt int64
	toolResult  string
}

type messagesRequest struct {
	Messages []struct {
		Content []struct {
			Type    string          `json:"type"`
			Text    string          `json:"text"`
			Content json.RawMessage `json:"content"`
		} `json:"content"`
	} `json:"messages"`
}

func (p *mockProvider) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	var request messagesRequest
	if err := json.NewDecoder(r.Body).Decode(&request); err != nil || len(request.Messages) == 0 || len(request.Messages[0].Content) == 0 {
		http.Error(w, "unreadable request", http.StatusBadRequest)
		return
	}
	p.mu.Lock()
	p.headers = append(p.headers, r.Header.Clone())
	p.mu.Unlock()
	w.Header().Set("Content-Type", "text/event-stream")
	answer := answerWriter{w: w, flush: http.NewResponseController(w).Flush}
	answer.event("message_start", `{"message":{"id":"msg_1","type":"message","role":"assistant","model":"mock","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":1,"output_tokens":1}}}`)
	last := request.Messages[len(request.Messages)-1].Content
	switch request.Messages[0].Content[0].Text {
	case askStream:
		left := answer.pieces(r.Context(), pieceCount)
		p.mu.Lock()
		p.leftAt = left
		p.mu.Unlock()
		answer.end("end_turn")
	case askStall:
		answer.pieces(r.Context(), stallAfter)
		<-r.Context().Done()
		p.mu.Lock()
		p.cancelledAt = time.Now().UnixMilli()
		p.mu.Unlock()
	case askTool:
		if last[0].Type != "tool_result" {
			answer.toolCall()
			return
		}
		p.mu.Lock()
		p.toolResult = toolText(last[0].Content)
		p.mu.Unlock()
		answer.open(`{"type":"text","text":""}`)
		answer.text(toolAnswer)
		answer.end("end_turn")
	}
}

func toolText(content json.RawMessage) string {
	var text string
	if json.Unmarshal(content, &text) == nil {
		return text
	}
	return string(content)
}

type answerWriter struct {
	w     http.ResponseWriter
	flush func() error
}

func (a answerWriter) event(name, fields string) {
	separator := cmp.Or(strings.TrimPrefix(fields, "{"), "}")
	if separator != "}" {
		separator = "," + separator
	}
	fmt.Fprintf(a.w, "event: %s\ndata: {\"type\":%q%s\n\n", name, name, separator)
	_ = a.flush()
}

func (a answerWriter) open(block string) {
	a.event("content_block_start", `{"index":0,"content_block":`+block+`}`)
}

func (a answerWriter) text(text string) {
	a.event("content_block_delta", fmt.Sprintf(`{"index":0,"delta":{"type":"text_delta","text":%q}}`, text))
}

func (a answerWriter) pieces(ctx context.Context, count int) []int64 {
	a.open(`{"type":"text","text":""}`)
	ticks := time.NewTicker(pieceGap)
	defer ticks.Stop()
	var left []int64
	for i := range count {
		select {
		case <-ctx.Done():
			return left
		case <-ticks.C:
			left = append(left, time.Now().UnixMilli())
			a.text(pieceText(i))
		}
	}
	return left
}

func (a answerWriter) toolCall() {
	a.open(`{"type":"tool_use","id":"toolu_1","name":"windowSize","input":{}}`)
	a.event("content_block_delta", `{"index":0,"delta":{"type":"input_json_delta","partial_json":"{}"}}`)
	a.end("tool_use")
}

func (a answerWriter) end(reason string) {
	a.event("content_block_stop", `{"index":0}`)
	a.event("message_delta", fmt.Sprintf(`{"delta":{"stop_reason":%q,"stop_sequence":null},"usage":{"output_tokens":1}}`, reason))
	a.event("message_stop", "{}")
}

func pieceText(i int) string { return fmt.Sprintf("p%03d ", i) }

func piecesText(count int) string {
	var text strings.Builder
	for i := range count {
		text.WriteString(pieceText(i))
	}
	return text.String()
}

const probe = `(() => {
  const events = [], callResponses = [], keysFromPage = [], html = new Set(), state = new Set();
  const own = new Set([events, callResponses, keysFromPage, html, state]);

  let dispatch;
  window._wails = {};
  Object.defineProperty(window._wails, "dispatchWailsEvent", {
    get: () => dispatch,
    set: (next) => {
      dispatch = (event) => {
        events.push(JSON.stringify(event));
        next(event);
      };
    },
  });

  const realFetch = window.fetch;
  window.fetch = async (input, init) => {
    let options = init;
    const call = typeof init?.body === "string" && init.body.includes("Service.Start") ? JSON.parse(init.body) : null;
    if (call) {
      const headers = call.args.args[0].headers;
      keysFromPage.push(headers["x-api-key"] ?? "");
      headers.authorization = "Bearer from-the-page";
      headers["X-Api-Key"] = "from-the-page";
      options = { ...init, body: JSON.stringify(call) };
    }
    const response = await realFetch(input, options);
    if (String(input).includes("/wails/")) callResponses.push(await response.clone().text());
    return response;
  };

  const until = (name, test) => new Promise((resolve, reject) => {
    const observer = new MutationObserver(() => check());
    const timer = setTimeout(() => {
      observer.disconnect();
      reject(new Error("timed out waiting for " + name + ", page shows: " + document.body.innerText.slice(0, 300)));
    }, 12000);
    const check = () => {
      if (!test()) return;
      observer.disconnect();
      clearTimeout(timer);
      resolve();
    };
    observer.observe(document, { subtree: true, childList: true, characterData: true, attributes: true });
    check();
  });

  const find = (selector) => document.querySelector("[data-view=assistant] " + selector);
  const kind = () => find("output")?.dataset.answer;
  const text = () => find("output").textContent;

  const ask = async (question) => {
    await until("the form", () => find("textarea"));
    const area = find("textarea");
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value").set.call(area, question);
    area.dispatchEvent(new Event("input", { bubbles: true }));
    await until("Send", () => !find("[type=submit]").disabled);
    find("[type=submit]").click();
    await until("the answer to start", () => kind() === "writing");
  };

  const finish = async () => {
    await until("the answer to end", () => kind() !== "writing");
    return { text: text(), kind: kind() };
  };

  const scan = () => {
    html.add(document.documentElement.outerHTML);
    state.add(document.cookie);
    performance.getEntries().forEach((entry) => state.add(entry.name));
    const visited = new Set(own);
    const waiting = [window, localStorage, sessionStorage, ...document.querySelectorAll("*")];
    while (waiting.length > 0) {
      const value = waiting.pop();
      if (typeof value === "string") state.add(value);
      if (value === null || (typeof value !== "object" && typeof value !== "function") || visited.has(value)) continue;
      visited.add(value);
      if (value instanceof Uint8Array) state.add(new TextDecoder().decode(value));
      if (value instanceof Map) waiting.push(...value.keys(), ...value.values());
      if (value instanceof Set) waiting.push(...value);
      if (ArrayBuffer.isView(value)) continue;
      for (const key of Reflect.ownKeys(value)) {
        waiting.push(typeof key === "symbol" ? key.description : key);
        try {
          waiting.push(value[key]);
        } catch {
          continue;
        }
      }
    }
  };

  const watchPieces = () => {
    const seenAt = [];
    const frame = { at: 0 };
    const observer = new MutationObserver(() => {
      const count = Math.floor(text().length / 5);
      if (count > 0 && seenAt.length === 0) requestAnimationFrame(() => { frame.at = Date.now(); });
      while (seenAt.length < count) seenAt.push(Date.now());
    });
    observer.observe(find("output"), { subtree: true, childList: true, characterData: true });
    return { seenAt, frame, stop: () => observer.disconnect() };
  };

  const step = async (play) => {
    try {
      return await play();
    } catch (error) {
      if (kind() === "writing") find("button[type=button]").click();
      return { error: String(error) };
    } finally {
      scan();
    }
  };

  const run = async () => {
    await until("the form", () => find("output"));

    const watch = watchPieces();
    const stream = await step(async () => {
      await ask("` + askStream + `");
      return finish();
    });
    watch.stop();

    const stall = await step(async () => {
      await ask("` + askStall + `");
      await until("the stall", () => text().endsWith("p099 "));
      scan();
      const pressedAt = Date.now();
      find("button[type=button]").click();
      return { ...(await finish()), pressedAt };
    });

    const tool = await step(async () => {
      await ask("` + askTool + `");
      return finish();
    });

    return {
      stream: { ...stream, seenAt: watch.seenAt, firstFrameAt: watch.frame.at },
      stall,
      tool,
      width: window.innerWidth,
      height: window.innerHeight,
      keysFromPage, events, callResponses,
      html: [...html],
      state: [...state],
    };
  };

  const send = (report) => realFetch("/probe/report", { method: "POST", body: JSON.stringify(report) });
  run().then(send, (error) => send({ error: String(error) }));
})();
`
