//go:build !darwin || !cgo

package visualizer

import (
	"context"
	"unsafe"
)

// View is a guarded webview. This system has none yet.
type View struct{}

// Open returns ErrUnsupported on this system.
func Open(context.Context, unsafe.Pointer, Bounds, string) (*View, error) {
	return nil, ErrUnsupported
}

// Close does nothing on this system.
func (*View) Close() {}
