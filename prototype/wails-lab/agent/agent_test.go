package agent_test

import (
	"context"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"hamcache.work/pirap-lab/agent"
)

const key = "key-that-only-go-has"

func newAgent(t *testing.T, address string) *agent.Agent {
	t.Helper()
	provider, err := agent.NewAnthropic(address, key)
	if err != nil {
		t.Fatal(err)
	}
	return agent.New(map[agent.ProviderID]agent.Provider{agent.Anthropic: provider})
}

func messages() agent.Request {
	return agent.Request{Provider: agent.Anthropic, Path: "/v1/messages", Body: `{"stream":true}`}
}

func TestSendAddsTheKeyAndDropsHeadersOfTheWindow(t *testing.T) {
	received := make(chan *http.Request, 1)
	server := httptest.NewServer(http.HandlerFunc(func(_ http.ResponseWriter, r *http.Request) {
		received <- r
	}))
	defer server.Close()
	request := messages()
	request.Headers = map[string]string{
		"authorization":     "Bearer from-the-window",
		"X-API-KEY":         "from-the-window",
		"cookie":            "from=the-window",
		"host":              "from-the-window",
		"anthropic-version": "2023-06-01",
	}

	if err := newAgent(t, server.URL).Send(t.Context(), request, func(agent.Event) {}); err != nil {
		t.Fatal(err)
	}

	got := <-received
	if values := got.Header.Values("X-Api-Key"); len(values) != 1 || values[0] != key {
		t.Errorf("X-Api-Key = %q, want only the key of Go", values)
	}
	if version := got.Header.Get("Anthropic-Version"); version != "2023-06-01" {
		t.Errorf("Anthropic-Version = %q, want the value of the window", version)
	}
	if sent := fmt.Sprint(got.Host, got.Header); strings.Contains(sent, "the-window") {
		t.Errorf("a header of the window reached the provider: %s", sent)
	}
}

func TestSendEmitsTheAnswerWithoutTheKey(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "text/event-stream")
		w.Header().Set("Set-Cookie", "session=1")
		w.WriteHeader(http.StatusTooManyRequests)
		_, _ = io.WriteString(w, strings.Repeat("พิราบ", 2000))
	}))
	defer server.Close()
	var head agent.Head
	var body strings.Builder
	var everything strings.Builder

	err := newAgent(t, server.URL).Send(t.Context(), messages(), func(event agent.Event) {
		switch event := event.(type) {
		case agent.Head:
			head = event
			fmt.Fprint(&everything, event)
		case agent.Piece:
			body.Write(event)
			everything.Write(event)
		case agent.End:
			t.Error("Send emitted an End, which belongs to the service")
		}
	})

	if err != nil {
		t.Fatal(err)
	}
	if head.Status != http.StatusTooManyRequests || head.Headers["Content-Type"] != "text/event-stream" {
		t.Errorf("head = %+v", head)
	}
	if len(head.Headers) != 1 {
		t.Errorf("headers = %v, want only Content-Type", head.Headers)
	}
	if body.String() != strings.Repeat("พิราบ", 2000) {
		t.Errorf("body of %d bytes differs from what the server sent", body.Len())
	}
	if strings.Contains(everything.String(), key) {
		t.Error("the key is in an event")
	}
}

func TestSendRemovesAKeyThatTheProviderSendsBack(t *testing.T) {
	const removed = "[key removed]"
	tests := []struct {
		name   string
		pieces []string
		want   string
	}{
		{"in one piece", []string{"bad key " + key + "!"}, "bad key " + removed + "!"},
		{"across two pieces", []string{"bad key " + key[:5], key[5:] + "!"}, "bad key " + removed + "!"},
		{"one letter at a time", strings.Split("bad key "+key+"!", ""), "bad key " + removed + "!"},
		{"twice", []string{key + key[:3], key[3:]}, removed + removed},
		{"cut after its public start", []string{"bad key " + key[:8]}, "bad key " + key[:8]},
		{"cut after more than that", []string{"bad key " + key[:9]}, "bad key " + removed},
		{"cut before its last letter", []string{"bad key " + key[:len(key)-1]}, "bad key " + removed},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
				w.Header().Set("Request-Id", "for-"+key)
				for _, piece := range test.pieces {
					_, _ = io.WriteString(w, piece)
					_ = http.NewResponseController(w).Flush()
				}
			}))
			defer server.Close()
			var head agent.Head
			var body strings.Builder

			err := newAgent(t, server.URL).Send(t.Context(), messages(), func(event agent.Event) {
				switch event := event.(type) {
				case agent.Head:
					head = event
				case agent.Piece:
					body.Write(event)
				}
			})

			if err != nil {
				t.Fatal(err)
			}
			if body.String() != test.want {
				t.Errorf("body = %q, want %q", body.String(), test.want)
			}
			if id := head.Headers["Request-Id"]; id != "for-[key removed]" {
				t.Errorf("Request-Id = %q, want it without the key", id)
			}
		})
	}
}

func TestSendRemovesTheKeyFromAnError(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		connection, _, err := http.NewResponseController(w).Hijack()
		if err != nil {
			t.Error(err)
			return
		}
		_, _ = io.WriteString(connection, "HTTP/1.1 "+key+" broken\r\n\r\n")
		_ = connection.Close()
	}))
	defer server.Close()

	err := newAgent(t, server.URL).Send(t.Context(), messages(), func(agent.Event) {})

	if err == nil || strings.Contains(err.Error(), key) || !strings.Contains(err.Error(), "[key removed]") {
		t.Errorf("error = %v, want it to name the broken answer without the key", err)
	}
}

func TestSendRefusesARedirect(t *testing.T) {
	reached := make(chan struct{}, 1)
	target := httptest.NewServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		reached <- struct{}{}
	}))
	defer target.Close()
	for _, status := range []int{http.StatusFound, http.StatusTemporaryRedirect, http.StatusPermanentRedirect} {
		t.Run(http.StatusText(status), func(t *testing.T) {
			server := httptest.NewServer(http.RedirectHandler(target.URL, status))
			defer server.Close()

			err := newAgent(t, server.URL).Send(t.Context(), messages(), func(event agent.Event) {
				t.Errorf("emitted %v", event)
			})

			if !errors.Is(err, agent.ErrRedirect) {
				t.Errorf("error = %v, want ErrRedirect", err)
			}
			select {
			case <-reached:
				t.Error("the request followed the redirect")
			default:
			}
		})
	}
}

func TestSendStaysInsideTheSavedAddress(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(_ http.ResponseWriter, r *http.Request) {
		t.Errorf("the server received %s", r.URL)
	}))
	defer server.Close()
	for _, path := range []string{"/../admin", "/%2e%2e/admin", "/v1/../../admin"} {
		t.Run(path, func(t *testing.T) {
			request := messages()
			request.Path = path

			err := newAgent(t, server.URL+"/tenant").Send(t.Context(), request, func(agent.Event) {})

			if !errors.Is(err, agent.ErrOutsideAddress) {
				t.Errorf("error = %v, want ErrOutsideAddress", err)
			}
		})
	}
}

func TestSendRefusesAnUnknownProvider(t *testing.T) {
	request := messages()
	request.Provider = "https://elsewhere.example"

	err := newAgent(t, "https://api.anthropic.com").Send(t.Context(), request, func(agent.Event) {})

	if !errors.Is(err, agent.ErrUnknownProvider) {
		t.Errorf("error = %v, want ErrUnknownProvider", err)
	}
}

func TestNewAnthropicRefusesAnAddressThatIsNotSafe(t *testing.T) {
	for _, address := range []string{"", "api.anthropic.com", "http://api.anthropic.com", "file:///etc/hosts"} {
		if _, err := agent.NewAnthropic(address, key); !errors.Is(err, agent.ErrAddress) {
			t.Errorf("NewAnthropic(%q) error = %v, want ErrAddress", address, err)
		}
	}
}

func TestCancelEndsTheRequestOnTheServer(t *testing.T) {
	cancelled := make(chan struct{})
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		_, _ = io.WriteString(w, "first")
		_ = http.NewResponseController(w).Flush()
		<-r.Context().Done()
		close(cancelled)
	}))
	defer server.Close()
	ctx, stop := context.WithTimeout(t.Context(), 5*time.Second)
	defer stop()

	err := newAgent(t, server.URL).Send(ctx, messages(), func(event agent.Event) {
		if _, ok := event.(agent.Piece); ok {
			stop()
		}
	})

	if !errors.Is(err, context.Canceled) {
		t.Errorf("error = %v, want context.Canceled", err)
	}
	select {
	case <-cancelled:
	case <-time.After(time.Second):
		t.Error("the server did not see the cancel within 1 second")
	}
}
