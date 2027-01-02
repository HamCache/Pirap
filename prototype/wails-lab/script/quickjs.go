package script

import (
	"fmt"
	"io"

	"github.com/fastschema/qjs"
)

const quickJSOutOfMemory = "InternalError: out of memory"

type quickJSVM struct {
	runtime *qjs.Runtime
}

func newQuickJSVM(limits Limits, cacheDir string) (*quickJSVM, error) {
	runtime, err := qjs.New(qjs.Option{
		MaxExecutionTime: int(limits.Time.Milliseconds()),
		MemoryLimit:      int(limits.Memory / 2),
		CacheDir:         cacheDir,
		Stdout:           io.Discard,
		Stderr:           io.Discard,
	})
	if err != nil {
		return nil, fmt.Errorf("start quickjs: %w", err)
	}
	return &quickJSVM{runtime: runtime}, nil
}

func (v *quickJSVM) evaluate(source string) (string, error) {
	value, err := v.runtime.Context().Eval("script.js", qjs.Code(source))
	if err != nil {
		return "", err
	}
	defer value.Free()
	return value.String(), nil
}
