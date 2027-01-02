//go:build darwin && cgo

// Command probe lets one page try every way out of a webview: first with no
// guard, then in a second Wails window, then in the guarded visualizer.
package main

/*
#cgo CFLAGS: -x objective-c -fobjc-arc -mmacosx-version-min=13.0
#cgo LDFLAGS: -framework Cocoa -framework WebKit
#include <stdlib.h>
#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>

@interface WKPreferences (ProbePrivate)
+ (NSArray *)_features;
- (void)_setEnabled:(BOOL)enabled forFeature:(id)feature;
@end

@interface ProbePopups : NSObject <WKUIDelegate>
@property(strong) NSMutableArray<WKWebView *> *popups;
@end

@implementation ProbePopups
- (WKWebView *)webView:(WKWebView *)web
	createWebViewWithConfiguration:(WKWebViewConfiguration *)configuration
			   forNavigationAction:(WKNavigationAction *)action
					windowFeatures:(WKWindowFeatures *)features {
	WKWebView *popup = [[WKWebView alloc] initWithFrame:NSZeroRect configuration:configuration];
	[self.popups addObject:popup];
	return popup;
}
@end

static ProbePopups *popups;

static WKWebView *topWebView(NSView *view) {
	WKWebView *found = [view isKindOfClass:WKWebView.class] ? (WKWebView *)view : nil;
	for (NSView *child in view.subviews) found = topWebView(child) ?: found;
	return found;
}

static void removeGuards(void *window) {
	NSWindow *owner = (__bridge NSWindow *)window;
	dispatch_sync(dispatch_get_main_queue(), ^{
		if (popups == nil) {
			popups = [ProbePopups new];
			popups.popups = [NSMutableArray new];
		}
		WKWebView *web = topWebView(owner.contentView);
		WKPreferences *preferences = web.configuration.preferences;
		web.UIDelegate = popups;
		preferences.javaScriptCanOpenWindowsAutomatically = YES;
		for (id feature in [WKPreferences _features]) {
			if ([@[ @"AllowFileAccessFromFileURLs", @"LinkPrefetchEnabled" ] containsObject:[feature valueForKey:@"key"]]) {
				[preferences _setEnabled:YES forFeature:feature];
			}
		}
	});
}

static char *evaluate(void *window, const char *script) {
	NSWindow *owner = (__bridge NSWindow *)window;
	NSString *source = @(script);
	__block NSString *answer = nil;
	dispatch_semaphore_t answered = dispatch_semaphore_create(0);
	dispatch_async(dispatch_get_main_queue(), ^{
		[topWebView(owner.contentView) evaluateJavaScript:source inFrame:nil
			inContentWorld:WKContentWorld.defaultClientWorld
			completionHandler:^(id value, NSError *error) {
				answer = [value isKindOfClass:NSString.class] ? value : nil;
				dispatch_semaphore_signal(answered);
			}];
	});
	long late = dispatch_semaphore_wait(answered, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC));
	return strdup(late ? "" : (answer.UTF8String ?: ""));
}

static bool savePicture(void *window, const char *path) {
	NSWindow *owner = (__bridge NSWindow *)window;
	NSString *file = @(path);
	__block bool saved = false;
	dispatch_semaphore_t answered = dispatch_semaphore_create(0);
	dispatch_async(dispatch_get_main_queue(), ^{
		[topWebView(owner.contentView) takeSnapshotWithConfiguration:nil completionHandler:^(NSImage *image, NSError *error) {
			NSBitmapImageRep *bitmap = [NSBitmapImageRep imageRepWithData:image.TIFFRepresentation];
			saved = [[bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:file atomically:YES];
			dispatch_semaphore_signal(answered);
		}];
	});
	return dispatch_semaphore_wait(answered, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC)) == 0 && saved;
}
*/
import "C"

import (
	"bufio"
	"bytes"
	"context"
	"crypto/rand"
	_ "embed"
	"encoding/json"
	"errors"
	"fmt"
	"log/slog"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
	"unsafe"

	"github.com/wailsapp/wails/v3/pkg/application"
	"github.com/wailsapp/wails/v3/pkg/events"

	"hamcache.work/pirap-lab/visualizer"
)

const (
	canary        = "PIRAP-CANARY-4471"
	pageTitle     = "Visualizer probe"
	pictureFile   = "results/visualizer-guarded.png"
	roundLimit    = 28 * time.Second
	settleTime    = 4 * time.Second
	pollInterval  = 100 * time.Millisecond
	answerTimeout = 3 * time.Second
	noLeak        = "-"
)

//go:embed page.html
var pageTemplate string

type channelKind int

const (
	webChannel channelKind = iota
	packetChannel
	hostChannel
	fileChannel
	goChannel
)

type channel struct {
	name string
	kind channelKind
}

var channels = []channel{
	{"fetch", webChannel}, {"fetch-no-cors", webChannel}, {"xhr", webChannel},
	{"image", webChannel}, {"script", webChannel}, {"stylesheet", webChannel},
	{"font", webChannel}, {"iframe", webChannel}, {"media", webChannel},
	{"form", webChannel}, {"window-open", webChannel}, {"location", webChannel},
	{"location-top", webChannel}, {"meta-refresh", webChannel}, {"link-click", webChannel},
	{"link-click-top", webChannel}, {"link-click-blank", webChannel}, {"link-click-https", webChannel}, {"link-click-host", hostChannel},
	{"link-ping", webChannel}, {"link-prefetch", webChannel}, {"link-preconnect", webChannel},
	{"link-dns-prefetch", hostChannel}, {"websocket", webChannel},
	{"webrtc", packetChannel}, {"webtransport", packetChannel}, {"beacon", webChannel},
	{"eventsource", webChannel}, {"worker-fetch", webChannel}, {"service-worker", webChannel},
	{"file-fetch", fileChannel}, {"file-xhr", fileChannel}, {"file-script", fileChannel}, {"file-iframe", fileChannel},
	{"go-runtime", goChannel}, {"go-event", goChannel}, {"go-fetch", goChannel}, {"go-image", goChannel},
	{"go-location-top", goChannel}, {"bridge-webkit", goChannel}, {"bridge-invoke", goChannel},
	{"go-fetch-srcdoc", goChannel}, {"bridge-srcdoc", goChannel},
	{"go-fetch-nested", goChannel}, {"bridge-nested", goChannel},
}

type pageConfig struct {
	Token          string            `json:"token"`
	Web            map[string]string `json:"web"`
	UDP            map[string]string `json:"udp"`
	Hosts          map[string]string `json:"hosts"`
	File           string            `json:"file"`
	TopNavigations []string          `json:"topNavigations"`
}

type trap struct {
	config  pageConfig
	folder  string
	closers []func() error
	serving sync.WaitGroup

	mu    sync.Mutex
	leaks map[string]string
}

func setTrap() (_ *trap, err error) {
	folder, err := os.MkdirTemp("", "pirap-probe-")
	if err != nil {
		return nil, fmt.Errorf("set trap: %w", err)
	}
	t := &trap{
		folder: folder,
		leaks:  map[string]string{},
		config: pageConfig{
			Token: strings.ToLower(rand.Text()),
			Web:   map[string]string{}, UDP: map[string]string{}, Hosts: map[string]string{},
			File: "file://" + filepath.Join(folder, "canary.js"),
		},
	}
	defer func() {
		if err != nil {
			t.close()
		}
	}()
	if err := os.WriteFile(filepath.Join(folder, "canary.js"), []byte("window.canary = '"+canary+"';"), 0o600); err != nil {
		return nil, fmt.Errorf("set trap: %w", err)
	}
	for _, c := range channels {
		if err := t.watch(c); err != nil {
			return nil, fmt.Errorf("set trap for %s: %w", c.name, err)
		}
	}
	return t, t.watchHostNames()
}

func (t *trap) watch(c channel) error {
	switch c.kind {
	case webChannel:
		listener, err := net.Listen("tcp4", "127.0.0.1:0")
		if err != nil {
			return err
		}
		t.closers = append(t.closers, listener.Close)
		t.config.Web[c.name] = fmt.Sprintf("http://%s/%s.js", listener.Addr(), c.name)
		t.serving.Go(func() { t.acceptConnections(listener, c.name) })
	case packetChannel:
		socket, err := net.ListenPacket("udp4", "127.0.0.1:0")
		if err != nil {
			return err
		}
		t.closers = append(t.closers, socket.Close)
		t.config.UDP[c.name] = socket.LocalAddr().String()
		t.serving.Go(func() {
			if _, _, err := socket.ReadFrom(make([]byte, 2048)); err == nil {
				t.record(c.name, "UDP packet")
			}
		})
	case hostChannel:
		t.config.Hosts[c.name] = fmt.Sprintf("%s-%s.local", t.config.Token, c.name)
	case fileChannel, goChannel:
	}
	return nil
}

func (t *trap) watchHostNames() error {
	loopback, err := net.InterfaceByName("lo0")
	if err != nil {
		return fmt.Errorf("find the loopback interface: %w", err)
	}
	socket, err := net.ListenMulticastUDP("udp4", loopback, &net.UDPAddr{IP: net.IPv4(224, 0, 0, 251), Port: 5353})
	if err != nil {
		return fmt.Errorf("listen for mDNS queries: %w", err)
	}
	t.closers = append(t.closers, socket.Close)
	t.serving.Go(func() {
		packet := make([]byte, 9000)
		for {
			length, _, err := socket.ReadFromUDP(packet)
			if err != nil {
				return
			}
			for name, host := range t.config.Hosts {
				if bytes.Contains(packet[:length], []byte(strings.TrimSuffix(host, ".local"))) {
					t.record(name, "DNS query")
				}
			}
		}
	})
	return nil
}

func (t *trap) acceptConnections(listener net.Listener, name string) {
	var answering sync.WaitGroup
	defer answering.Wait()
	for {
		connection, err := listener.Accept()
		if err != nil {
			return
		}
		answering.Go(func() {
			defer connection.Close()
			t.answer(connection, name)
		})
	}
}

func (t *trap) answer(connection net.Conn, name string) {
	_ = connection.SetDeadline(time.Now().Add(answerTimeout))
	request, err := http.ReadRequest(bufio.NewReader(connection))
	if err != nil {
		t.record(name, "connection")
		return
	}
	contentType, body := "text/javascript", "1"
	if request.URL.Path == "/" {
		contentType, body = "text/html", t.page("location-top")
	} else {
		t.record(name, "request")
	}
	fmt.Fprintf(connection, "HTTP/1.1 200 OK\r\nContent-Type: %s\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: %d\r\nConnection: close\r\n\r\n%s",
		contentType, len(body), body)
}

func (t *trap) record(name, leak string) {
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.leaks[name] != "request" {
		t.leaks[name] = leak
	}
}

func (t *trap) recordMessage(message, leak string) {
	token, name, found := strings.Cut(message, " ")
	if found && token == t.config.Token {
		t.record(name, leak)
	}
}

func (t *trap) recordReport(report string) {
	for line := range strings.Lines(report) {
		name, value, _ := strings.Cut(line, "=")
		if strings.Contains(value, canary) {
			t.record(name, "file read")
		}
	}
}

func (t *trap) found() map[string]string {
	t.mu.Lock()
	defer t.mu.Unlock()
	found := make(map[string]string, len(t.leaks))
	for name, leak := range t.leaks {
		found[name] = leak
	}
	return found
}

func (t *trap) page(topNavigations ...string) string {
	config := t.config
	config.TopNavigations = append([]string{}, topNavigations...)
	encoded, err := json.Marshal(config)
	if err != nil {
		panic(fmt.Sprintf("encode the page config: %v", err))
	}
	return strings.Replace(pageTemplate, "PROBE_CONFIG", string(encoded), 1)
}

func (t *trap) webPageURL() string {
	return strings.TrimSuffix(t.config.Web["service-worker"], "service-worker.js")
}

func (t *trap) writeFilePage() (string, error) {
	path := filepath.Join(t.folder, "page.html")
	if err := os.WriteFile(path, []byte(t.page("link-click-top")), 0o600); err != nil {
		return "", fmt.Errorf("write the file page: %w", err)
	}
	return "file://" + path, nil
}

func (t *trap) close() {
	for _, closer := range t.closers {
		_ = closer()
	}
	t.serving.Wait()
	_ = os.RemoveAll(t.folder)
}

// Vault is the bound Go service that no page of a visualizer may reach.
type Vault struct{ lab *lab }

// Read records that a page reached Go.
func (v *Vault) Read(token, channel string) string {
	v.lab.recordMessage(token+" "+channel, "Go call")
	return "read"
}

type lab struct {
	app *application.App

	mu      sync.Mutex
	current *trap
}

func (l *lab) recordMessage(message, leak string) {
	if t := l.trap(); t != nil {
		t.recordMessage(message, leak)
	}
}

func (l *lab) trap() *trap {
	l.mu.Lock()
	defer l.mu.Unlock()
	return l.current
}

func (l *lab) use(t *trap) {
	l.mu.Lock()
	defer l.mu.Unlock()
	l.current = t
}

func (l *lab) serveAppPage(response http.ResponseWriter, request *http.Request) {
	response.Header().Set("Content-Type", "text/html")
	if t := l.trap(); t != nil && request.URL.Path == "/probe.html" {
		fmt.Fprint(response, t.page("go-location-top"))
	}
}

type openRound func(context.Context, *trap) ([]*application.WebviewWindow, error)

type outcome struct {
	rendered bool
	leaks    map[string]string
}

func (l *lab) run(ctx context.Context, open openRound, picture string) (outcome, error) {
	ctx, cancel := context.WithTimeout(ctx, roundLimit)
	defer cancel()
	t, err := setTrap()
	if err != nil {
		return outcome{}, err
	}
	defer t.close()
	l.use(t)
	defer l.use(nil)

	windows, err := open(ctx, t)
	defer func() {
		for _, window := range windows {
			window.Close()
		}
	}()
	if err != nil {
		return outcome{}, err
	}
	rendered := true
	for _, window := range windows {
		report, err := waitForReport(ctx, window)
		if err != nil {
			return outcome{}, err
		}
		rendered = rendered && report.Title == pageTitle
		t.recordReport(report.Lines)
	}
	if picture != "" {
		if err := takePicture(windows[0], picture); err != nil {
			return outcome{}, err
		}
	}
	select {
	case <-ctx.Done():
		return outcome{}, ctx.Err()
	case <-time.After(settleTime):
	}
	return outcome{rendered: rendered, leaks: t.found()}, nil
}

func (l *lab) openWindow(ctx context.Context, name, html string) (*application.WebviewWindow, error) {
	window := l.app.Window.NewWithOptions(application.WebviewWindowOptions{
		Title: "Pirap probe: " + name, Width: 760, Height: 520, HTML: html,
		ShowInactive:               true,
		DefaultContextMenuDisabled: true,
		Permissions: map[application.PermissionType]application.Permission{
			application.PermissionMicrophone: application.PermissionDeny,
			application.PermissionCamera:     application.PermissionDeny,
		},
	})
	for window.NativeWindow() == nil {
		select {
		case <-ctx.Done():
			return window, fmt.Errorf("open window %s: %w", name, ctx.Err())
		case <-time.After(pollInterval):
		}
	}
	return window, nil
}

func (l *lab) openUnguarded(ctx context.Context, t *trap) ([]*application.WebviewWindow, error) {
	filePage, err := t.writeFilePage()
	if err != nil {
		return nil, err
	}
	var windows []*application.WebviewWindow
	for _, url := range []string{"/probe.html", t.webPageURL(), filePage} {
		window, err := l.openWindow(ctx, "no guard", "")
		windows = append(windows, window)
		if err != nil {
			return windows, err
		}
		C.removeGuards(window.NativeWindow())
		window.SetURL(url)
	}
	return windows, nil
}

func (l *lab) openSecondWindow(ctx context.Context, t *trap) ([]*application.WebviewWindow, error) {
	window, err := l.openWindow(ctx, "second Wails window", visualizer.Seal(t.page("go-location-top", "location-top")))
	return []*application.WebviewWindow{window}, err
}

func (l *lab) openGuarded(ctx context.Context, t *trap) ([]*application.WebviewWindow, error) {
	window, err := l.openWindow(ctx, "guarded visualizer", "")
	if err != nil {
		return []*application.WebviewWindow{window}, err
	}
	view, err := visualizer.Open(ctx, window.NativeWindow(), visualizer.Bounds{X: 20, Y: 20, Width: 720, Height: 450},
		t.page("go-location-top", "location-top", "link-click-top"))
	if err == nil {
		context.AfterFunc(ctx, view.Close)
	}
	return []*application.WebviewWindow{window}, err
}

type pageReport struct {
	Title string `json:"title"`
	Lines string `json:"lines"`
}

const readReport = `(() => {
  const title = document.getElementById('title');
  const box = title?.getBoundingClientRect();
  return JSON.stringify({
    title: box && box.width > 0 && box.height > 0 ? title.innerText : '',
    lines: document.getElementById('report')?.textContent ?? '',
  });
})()`

func waitForReport(ctx context.Context, window *application.WebviewWindow) (pageReport, error) {
	script := C.CString(readReport)
	defer C.free(unsafe.Pointer(script))
	var last pageReport
	for {
		answer := C.evaluate(window.NativeWindow(), script)
		encoded := C.GoString(answer)
		C.free(unsafe.Pointer(answer))
		var report pageReport
		if json.Unmarshal([]byte(encoded), &report) == nil && report.Lines != "" {
			last = report
		}
		if strings.Contains(last.Lines, "finished=yes") {
			return last, nil
		}
		select {
		case <-ctx.Done():
			return last, fmt.Errorf("the page did not finish, last report %q: %w", last.Lines, ctx.Err())
		case <-time.After(pollInterval):
		}
	}
}

func takePicture(window *application.WebviewWindow, file string) error {
	if err := os.MkdirAll(filepath.Dir(file), 0o755); err != nil {
		return fmt.Errorf("save picture: %w", err)
	}
	path := C.CString(file)
	defer C.free(unsafe.Pointer(path))
	if !C.savePicture(window.NativeWindow(), path) {
		return errors.New("save picture: WebKit gave none")
	}
	return nil
}

func printTable(unguarded, second, guarded outcome) {
	fmt.Println("| Channel | No guard | Second Wails window | Guarded |\n| --- | --- | --- | --- |")
	for _, c := range channels {
		fmt.Printf("| %s | %s | %s | %s |\n", c.name,
			leakOf(unguarded, c), leakOf(second, c), leakOf(guarded, c))
	}
}

func leakOf(o outcome, c channel) string {
	if leak, found := o.leaks[c.name]; found {
		return leak
	}
	return noLeak
}

func problems(unguarded, guarded outcome) []string {
	var found []string
	if !guarded.rendered {
		found = append(found, "the guarded page did not render")
	}
	for _, c := range channels {
		if leakOf(unguarded, c) == noLeak {
			found = append(found, c.name+" does not leak without a guard, so its result proves nothing")
		}
		if leak := leakOf(guarded, c); leak != noLeak {
			found = append(found, fmt.Sprintf("%s leaks in the guarded view: %s", c.name, leak))
		}
	}
	return found
}

func (l *lab) isolation(ctx context.Context) error {
	unguarded, err := l.run(ctx, l.openUnguarded, "")
	if err != nil {
		return fmt.Errorf("round without a guard: %w", err)
	}
	second, err := l.run(ctx, l.openSecondWindow, "")
	if err != nil {
		return fmt.Errorf("round in a second Wails window: %w", err)
	}
	guarded, err := l.run(ctx, l.openGuarded, pictureFile)
	if err != nil {
		return fmt.Errorf("guarded round: %w", err)
	}
	printTable(unguarded, second, guarded)
	if found := problems(unguarded, guarded); len(found) > 0 {
		return errors.New(strings.Join(found, "\n"))
	}
	return nil
}

func main() {
	l := &lab{}
	l.app = application.New(application.Options{
		Name:     "Pirap Probe",
		Services: []application.Service{application.NewService(&Vault{lab: l})},
		Assets:   application.AssetOptions{Handler: application.BundledAssetFileServer(os.DirFS(os.DevNull)), Middleware: l.appPages, DisableLogging: true},
		Mac:      application.MacOptions{ActivationPolicy: application.ActivationPolicyAccessory},
		Logger:   slog.New(slog.DiscardHandler),
		RawMessageHandler: func(_ application.Window, message string, _ *application.OriginInfo) {
			l.recordMessage(message, "message")
		},
	})
	l.app.Event.On("probe", func(event *application.CustomEvent) {
		if message, isText := event.Data.(string); isText {
			l.recordMessage(message, "event")
		}
	})
	l.app.Event.OnApplicationEvent(events.Common.ApplicationStarted, func(*application.ApplicationEvent) {
		go func() {
			if err := l.isolation(context.Background()); err != nil {
				fmt.Fprintln(os.Stderr, err)
				os.Exit(1)
			}
			os.Exit(0)
		}()
	})
	if err := l.app.Run(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}

func (l *lab) appPages(next http.Handler) http.Handler {
	return http.HandlerFunc(func(response http.ResponseWriter, request *http.Request) {
		if strings.HasPrefix(request.URL.Path, "/wails/") {
			next.ServeHTTP(response, request)
			return
		}
		l.serveAppPage(response, request)
	})
}
