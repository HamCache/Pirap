package main

import (
	"testing"

	"github.com/wailsapp/wails/v3/pkg/application"
)

func TestParseOptions(t *testing.T) {
	tests := []struct {
		name    string
		env     map[string]string
		want    options
		wantErr bool
	}{
		{"defaults", nil, options{page: "/", backdrop: application.MacBackdropTranslucent}, false},
		{"glass on a page", map[string]string{"LAB_BACKDROP": "glass", "LAB_PAGE": "/?view=canvas", "LAB_RENDERED": "/tmp/seen"}, options{page: "/?view=canvas", backdrop: application.MacBackdropLiquidGlass, rendered: "/tmp/seen"}, false},
		{"solid", map[string]string{"LAB_BACKDROP": "solid"}, options{page: "/", backdrop: application.MacBackdropNormal}, false},
		{"unknown backdrop", map[string]string{"LAB_BACKDROP": "frost"}, options{}, true},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			got, err := parseOptions(func(key string) string { return test.env[key] })
			if (err != nil) != test.wantErr {
				t.Fatalf("error = %v, want an error: %v", err, test.wantErr)
			}
			if got != test.want {
				t.Errorf("options = %+v, want %+v", got, test.want)
			}
		})
	}
}
