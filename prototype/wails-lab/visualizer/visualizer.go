// Package visualizer shows HTML that Pirap did not write in a webview with no
// network, no files and no way to the Go methods of the app.
package visualizer

import "errors"

// ErrUnsupported is returned by Open on a system that has no guarded webview yet.
var ErrUnsupported = errors.New("the visualizer is not built for this system yet")

// Bounds is the place of the view in the content area of its window, in points,
// with the origin at the bottom left.
type Bounds struct {
	X, Y, Width, Height float64
}

const contentPolicy = `<!doctype html><meta http-equiv="Content-Security-Policy" content="` +
	`default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; ` +
	`img-src data:; font-src data:; form-action 'none'; base-uri 'none'">`

// Seal puts the content policy of the visualizer in front of html.
func Seal(html string) string {
	return contentPolicy + html
}
