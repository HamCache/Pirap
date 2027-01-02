package script

import "testing"

func TestScriptThatOnlySaysOutOfMemoryIsNotAMemoryStop(t *testing.T) {
	result := run(t, newRunner(t, QuickJS), Input{Source: `throw new Error("the printer is out of memory")`})
	if result.Stop != NotStopped {
		t.Errorf("stop = %q by %q, want none: the script only threw an error", result.Stop, result.StoppedBy)
	}
}
