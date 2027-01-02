package bench

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func TestMemoryOfAViewThatIsNeverDrawnIsNotMeasured(t *testing.T) {
	lab := filepath.Join(t.TempDir(), "lab")
	if err := os.WriteFile(lab, []byte("#!/bin/sh\nexec sleep 60\n"), 0o700); err != nil {
		t.Fatal(err)
	}
	startLimit = 300 * time.Millisecond
	t.Cleanup(func() { startLimit = defaultStartLimit })

	_, err := MeasureMemory(t.Context(), lab, "/?view=editor")

	if err == nil || !strings.Contains(err.Error(), "the view was not drawn") {
		t.Errorf("error = %v, want it to say that the view was not drawn", err)
	}
}
