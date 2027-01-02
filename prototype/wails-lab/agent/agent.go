// Package agent sends the requests of the AI SDK in the window to the saved
// address of a provider, with the key that only Go holds.
package agent

import (
	"context"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"slices"
	"strings"
	"sync"
	"time"

	"github.com/wailsapp/wails/v3/pkg/application"
)

// EventName is the event that carries every part of every answer.
const EventName = "agent:answer"

// Anthropic is the id that the window uses for the Anthropic provider.
const Anthropic ProviderID = "anthropic"

const (
	pieceBytes   = 4096
	shutdownWait = time.Second
)

var (
	ErrAddress         = errors.New("address must be https, or http on 127.0.0.1 or ::1")
	ErrUnknownProvider = errors.New("unknown provider")
	ErrOutsideAddress  = errors.New("path is outside the saved address")
	ErrRedirect        = errors.New("provider answered with a redirect")
	ErrNoWindow        = errors.New("request did not come from a window")
	ErrRepeatedID      = errors.New("request id is already in use")
)

var (
	passedRequestHeaders  = []string{"Accept", "Anthropic-Beta", "Anthropic-Version", "Content-Type"}
	passedResponseHeaders = []string{"Content-Type", "Request-Id", "Retry-After"}
)

// ProviderID names a provider in a request from the window.
type ProviderID string

// Provider is a saved address and the key that belongs to it.
type Provider struct {
	address   *url.URL
	keyHeader string
	key       string
}

// NewAnthropic checks the saved address of an Anthropic provider.
func NewAnthropic(address, key string) (Provider, error) {
	parsed, err := url.Parse(address)
	if err != nil {
		return Provider{}, fmt.Errorf("parse address: %w", err)
	}
	if parsed.Hostname() == "" || (parsed.Scheme != "https" && !isLocal(parsed)) {
		return Provider{}, fmt.Errorf("address %q: %w", address, ErrAddress)
	}
	return Provider{address: parsed.JoinPath("/"), keyHeader: "X-Api-Key", key: key}, nil
}

func isLocal(address *url.URL) bool {
	ip := net.ParseIP(address.Hostname())
	return address.Scheme == "http" && ip != nil && ip.IsLoopback()
}

func (p Provider) endpoint(path string) (string, error) {
	endpoint := p.address.JoinPath(path)
	climbs := slices.Contains(strings.Split(endpoint.Path, "/"), "..")
	if climbs || !strings.HasPrefix(endpoint.Path, p.address.Path) {
		return "", fmt.Errorf("path %q: %w", path, ErrOutsideAddress)
	}
	return endpoint.String(), nil
}

// Request is what the fetch of the window hands to Go.
type Request struct {
	ID       string            `json:"id"`
	Provider ProviderID        `json:"provider"`
	Path     string            `json:"path"`
	Headers  map[string]string `json:"headers"`
	Body     string            `json:"body"`
}

// Event is one part of an answer: a Head, then Pieces, then an End.
type Event interface{ kind() string }

// Head is the status and the headers of the answer.
type Head struct {
	Status  int               `json:"status"`
	Headers map[string]string `json:"headers"`
}

// Piece is the next bytes of the body. JSON carries them as base64.
type Piece []byte

// End closes the answer. Error is empty when the whole answer arrived.
type End struct {
	Error string `json:"error"`
}

func (Head) kind() string  { return "head" }
func (Piece) kind() string { return "piece" }
func (End) kind() string   { return "end" }

// Agent sends requests to the providers that the user saved.
type Agent struct {
	providers map[ProviderID]Provider
	client    *http.Client
}

// New returns an Agent that knows only the given providers.
func New(providers map[ProviderID]Provider) *Agent {
	refuse := func(*http.Request, []*http.Request) error { return ErrRedirect }
	return &Agent{providers: providers, client: &http.Client{CheckRedirect: refuse}}
}

// Send posts the request and emits the answer while it arrives. It returns when
// the answer ends or ctx is cancelled.
func (a *Agent) Send(ctx context.Context, request Request, emit func(Event)) error {
	provider, ok := a.providers[request.Provider]
	if !ok {
		return fmt.Errorf("provider %q: %w", request.Provider, ErrUnknownProvider)
	}
	post, err := newPost(ctx, provider, request)
	if err != nil {
		return err
	}
	response, err := a.client.Do(post)
	if err != nil {
		return provider.hideKeyIn(fmt.Errorf("send to %s: %w", request.Provider, err))
	}
	defer response.Body.Close()
	headers := pick(response.Header, passedResponseHeaders)
	for name, value := range headers {
		headers[name] = provider.hideKey(value)
	}
	emit(Head{Status: response.StatusCode, Headers: headers})
	return provider.hideKeyIn(emitPieces(response.Body, &redactor{key: []byte(provider.key)}, emit))
}

func newPost(ctx context.Context, provider Provider, request Request) (*http.Request, error) {
	endpoint, err := provider.endpoint(request.Path)
	if err != nil {
		return nil, err
	}
	post, err := http.NewRequestWithContext(ctx, http.MethodPost, endpoint, strings.NewReader(request.Body))
	if err != nil {
		return nil, fmt.Errorf("build request: %w", err)
	}
	for name, value := range request.Headers {
		if slices.Contains(passedRequestHeaders, http.CanonicalHeaderKey(name)) {
			post.Header.Set(name, value)
		}
	}
	post.Header.Set(provider.keyHeader, provider.key)
	return post, nil
}

func pick(header http.Header, names []string) map[string]string {
	picked := make(map[string]string, len(names))
	for _, name := range names {
		if value := header.Get(name); value != "" {
			picked[name] = value
		}
	}
	return picked
}

func emitPieces(body io.Reader, redactor *redactor, emit func(Event)) error {
	send := func(piece []byte) {
		if len(piece) > 0 {
			emit(Piece(piece))
		}
	}
	defer func() { send(redactor.rest()) }()
	buffer := make([]byte, pieceBytes)
	for {
		n, err := body.Read(buffer)
		send(redactor.clean(buffer[:n]))
		if errors.Is(err, io.EOF) {
			return nil
		}
		if err != nil {
			return fmt.Errorf("read answer: %w", err)
		}
	}
}

// Service is the part of the agent that the window can call.
type Service struct {
	agent   *Agent
	answers sync.WaitGroup
	mu      sync.Mutex
	stops   map[string]context.CancelFunc
}

// NewService returns the Wails service of agent.
func NewService(agent *Agent) *Service {
	return &Service{agent: agent, stops: make(map[string]context.CancelFunc)}
}

type envelope struct {
	ID    string `json:"id"`
	Kind  string `json:"kind"`
	Value Event  `json:"value"`
}

// Start sends the request and returns at once. The answer goes to the window
// that asked, as events named EventName.
func (s *Service) Start(ctx context.Context, request Request) error {
	window, ok := ctx.Value(application.WindowKey).(application.Window)
	if !ok {
		return ErrNoWindow
	}
	answerCtx, stop := context.WithCancel(context.WithoutCancel(ctx))
	if !s.track(request.ID, stop) {
		stop()
		return fmt.Errorf("request %q: %w", request.ID, ErrRepeatedID)
	}
	emit := func(event Event) {
		data := envelope{ID: request.ID, Kind: event.kind(), Value: event}
		window.DispatchWailsEvent(&application.CustomEvent{Name: EventName, Data: data})
	}
	s.answers.Go(func() {
		defer s.Stop(request.ID)
		end := End{}
		if err := s.agent.Send(answerCtx, request, emit); err != nil {
			end.Error = err.Error()
		}
		emit(end)
	})
	return nil
}

func (s *Service) track(id string, stop context.CancelFunc) bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	if _, used := s.stops[id]; used {
		return false
	}
	s.stops[id] = stop
	return true
}

// Stop cancels the request with this id. An unknown id is an answer that
// already ended.
func (s *Service) Stop(id string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if stop, ok := s.stops[id]; ok {
		stop()
		delete(s.stops, id)
	}
}

// ServiceShutdown cancels every request and waits up to a second for them to
// end. Wails calls it on the main thread before it closes the windows, so an
// answer that waits for room in a window's event queue cannot end until this
// returns.
func (s *Service) ServiceShutdown() error {
	s.mu.Lock()
	for _, stop := range s.stops {
		stop()
	}
	s.mu.Unlock()
	ended := make(chan struct{})
	go func() {
		s.answers.Wait()
		close(ended)
	}()
	select {
	case <-ended:
	case <-time.After(shutdownWait):
	}
	return nil
}
