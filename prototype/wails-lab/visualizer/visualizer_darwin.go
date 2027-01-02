//go:build darwin && cgo

package visualizer

/*
#cgo CFLAGS: -x objective-c -fobjc-arc -mmacosx-version-min=13.0
#cgo LDFLAGS: -framework Cocoa -framework WebKit
#include <stdlib.h>
#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>

typedef NS_ENUM(int, PirapVisualizerState) {
	PirapVisualizerPending = 0,
	PirapVisualizerShown = 1,
	PirapVisualizerFailed = 2,
};

@interface WKPreferences (PirapPrivate)
+ (NSArray *)_features;
- (void)_setEnabled:(BOOL)enabled forFeature:(id)feature;
- (BOOL)_isEnabledForFeature:(id)feature;
@end

@interface PirapVisualizer : NSObject <WKNavigationDelegate>
@property(strong) WKWebView *web;
@property(copy) NSString *failure;
@property PirapVisualizerState state;
@property BOOL firstLoadStarted;
@end

@implementation PirapVisualizer
- (void)fail:(NSString *)reason {
	self.failure = reason;
	self.state = PirapVisualizerFailed;
}
- (void)webView:(WKWebView *)web
	decidePolicyForNavigationAction:(WKNavigationAction *)action
					decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
	BOOL isFirstLoad = !self.firstLoadStarted && action.targetFrame.isMainFrame &&
		[action.request.URL.absoluteString isEqualToString:@"about:blank"];
	self.firstLoadStarted = self.firstLoadStarted || isFirstLoad;
	decide(isFirstLoad ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}
- (void)webView:(WKWebView *)web didFinishNavigation:(WKNavigation *)navigation {
	self.state = PirapVisualizerShown;
}
- (void)webView:(WKWebView *)web
	didFailProvisionalNavigation:(WKNavigation *)navigation
					   withError:(NSError *)error {
	if (self.state == PirapVisualizerPending) [self fail:error.localizedDescription];
}
@end

static NSString *turnOffFeaturesThatConnect(WKPreferences *preferences) {
	if (![WKPreferences respondsToSelector:@selector(_features)] ||
		![preferences respondsToSelector:@selector(_setEnabled:forFeature:)] ||
		![preferences respondsToSelector:@selector(_isEnabledForFeature:)]) {
		return @"this WebKit cannot turn features off";
	}
	NSArray *features = [WKPreferences _features];
	for (NSString *key in @[ @"LinkPreconnect", @"PeerConnectionEnabled" ]) {
		NSUInteger index = [features indexOfObjectPassingTest:^BOOL(id feature, NSUInteger i, BOOL *stop) {
			return [[feature valueForKey:@"key"] isEqual:key];
		}];
		if (index == NSNotFound) return [@"this WebKit has no feature " stringByAppendingString:key];
		[preferences _setEnabled:NO forFeature:features[index]];
		if ([preferences _isEnabledForFeature:features[index]]) {
			return [@"this WebKit kept on the feature " stringByAppendingString:key];
		}
	}
	return nil;
}

static void attach(PirapVisualizer *visualizer, NSWindow *window, NSRect frame, NSString *rulesFolder, NSString *html) {
	WKWebViewConfiguration *configuration = [WKWebViewConfiguration new];
	NSString *problem = turnOffFeaturesThatConnect(configuration.preferences);
	if (problem != nil) {
		[visualizer fail:problem];
		return;
	}
	configuration.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
	WKContentRuleListStore *store =
		[WKContentRuleListStore storeWithURL:[NSURL fileURLWithPath:rulesFolder isDirectory:YES]];
	[store compileContentRuleListForIdentifier:@"block-every-load"
		encodedContentRuleList:@"[{\"trigger\":{\"url-filter\":\".*\"},\"action\":{\"type\":\"block\"}}]"
		completionHandler:^(WKContentRuleList *rules, NSError *error) {
			if (rules == nil) {
				[visualizer fail:error.localizedDescription ?: @"WebKit made no rule list"];
				return;
			}
			if (visualizer.state != PirapVisualizerPending) return;
			[configuration.userContentController addContentRuleList:rules];
			WKWebView *web = [[WKWebView alloc] initWithFrame:frame configuration:configuration];
			web.allowsLinkPreview = NO;
			web.navigationDelegate = visualizer;
			visualizer.web = web;
			[window.contentView addSubview:web];
			[web loadHTMLString:html baseURL:nil];
		}];
}

static void *pirapVisualizerOpen(void *window, double x, double y, double width, double height,
		const char *rulesFolder, const char *html) {
	PirapVisualizer *visualizer = [PirapVisualizer new];
	NSWindow *owner = (__bridge NSWindow *)window;
	NSString *folder = @(rulesFolder);
	NSString *page = @(html);
	NSRect frame = NSMakeRect(x, y, width, height);
	dispatch_async(dispatch_get_main_queue(), ^{
		if (page == nil) {
			[visualizer fail:@"the page is not UTF-8"];
			return;
		}
		attach(visualizer, owner, frame, folder, page);
	});
	return (void *)CFBridgingRetain(visualizer);
}

static int pirapVisualizerState(void *visualizer) {
	return ((__bridge PirapVisualizer *)visualizer).state;
}

static char *pirapVisualizerFailure(void *visualizer) {
	return strdup(((__bridge PirapVisualizer *)visualizer).failure.UTF8String ?: "");
}

static void pirapVisualizerClose(void *visualizer) {
	PirapVisualizer *closing = CFBridgingRelease(visualizer);
	dispatch_async(dispatch_get_main_queue(), ^{
		if (closing.state == PirapVisualizerPending) [closing fail:@"closed"];
		[closing.web stopLoading];
		[closing.web removeFromSuperview];
		closing.web = nil;
	});
}
*/
import "C"

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sync"
	"time"
	"unsafe"
)

const (
	statePollInterval = 20 * time.Millisecond
	loadLimit         = 10 * time.Second
)

// View is a guarded webview inside a window of the app.
type View struct {
	native unsafe.Pointer
	close  sync.Once
}

// Open shows html in a guarded webview on top of the content of window, which is
// an NSWindow. It returns once the page has loaded. It shows nothing and returns
// an error when WebKit refuses one of the guards or when the page has not loaded
// after ten seconds. Call it off the main thread.
func Open(ctx context.Context, window unsafe.Pointer, bounds Bounds, html string) (*View, error) {
	if window == nil {
		return nil, errors.New("open visualizer: the window is closed")
	}
	rulesFolder := filepath.Join(os.TempDir(), "pirap-visualizer-rules")
	if err := os.MkdirAll(rulesFolder, 0o700); err != nil {
		return nil, fmt.Errorf("open visualizer: %w", err)
	}
	folder := C.CString(rulesFolder)
	defer C.free(unsafe.Pointer(folder))
	page := C.CString(Seal(html))
	defer C.free(unsafe.Pointer(page))

	view := &View{native: C.pirapVisualizerOpen(window,
		C.double(bounds.X), C.double(bounds.Y), C.double(bounds.Width), C.double(bounds.Height), folder, page)}
	loading, stop := context.WithTimeout(ctx, loadLimit)
	defer stop()
	if err := view.waitUntilShown(loading); err != nil {
		view.Close()
		return nil, fmt.Errorf("open visualizer: %w", err)
	}
	return view, nil
}

func (v *View) waitUntilShown(ctx context.Context) error {
	ticker := time.NewTicker(statePollInterval)
	defer ticker.Stop()
	for {
		switch C.pirapVisualizerState(v.native) {
		case C.PirapVisualizerShown:
			return nil
		case C.PirapVisualizerFailed:
			failure := C.pirapVisualizerFailure(v.native)
			defer C.free(unsafe.Pointer(failure))
			return errors.New(C.GoString(failure))
		}
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-ticker.C:
		}
	}
}

// Close removes the webview from its window. A second call does nothing.
func (v *View) Close() {
	v.close.Do(func() { C.pirapVisualizerClose(v.native) })
}
