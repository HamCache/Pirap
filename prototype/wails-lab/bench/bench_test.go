package bench

import (
	"slices"
	"strings"
	"testing"
	"time"
)

const sixtyHertz = time.Second / 60

func repeat(gap time.Duration, count int) []time.Duration {
	return slices.Repeat([]time.Duration{gap}, count)
}

func smoothRun() Run {
	return Run{
		Rest:    repeat(sixtyHertz, 120),
		Gaps:    repeat(sixtyHertz, 1200),
		Elapsed: 20 * time.Second,
		Items:   1000,
		Motions: []Motion{{Name: "scroll", Distance: 40_000, Asked: 50_000}},
	}
}

func TestJudgeSmoothness(t *testing.T) {
	tests := []struct {
		name   string
		change func(*Run)
		want   Outcome
	}{
		{"steady 60 frames per second", func(*Run) {}, Passed},
		{"p95 at the limit", func(r *Run) { r.Gaps = repeat(FrameGapLimit, 1041) }, Passed},
		{"p95 over the limit", func(r *Run) { r.Gaps = repeat(FrameGapLimit+time.Microsecond, 1041) }, OverLimit},
		{"5% late frames", func(r *Run) { r.Gaps = slices.Concat(repeat(sixtyHertz, 1140), repeat(2*sixtyHertz, 60)) }, Passed},
		{"more than 5% late frames on a page of 120 frames per second", func(r *Run) {
			r.Rest = repeat(sixtyHertz/2, 240)
			r.Gaps = slices.Concat(repeat(sixtyHertz/2, 2200), repeat(sixtyHertz, 130))
		}, OverLimit},
		{"80% of the frames", func(r *Run) { r.Gaps = repeat(sixtyHertz, 960) }, Passed},
		{"fewer than 80% of the frames", func(r *Run) { r.Gaps = repeat(sixtyHertz, 959) }, NotMeasured},
		{"half of the frames because each one is slow", func(r *Run) { r.Gaps = repeat(2*sixtyHertz, 600) }, NotMeasured},
		{"no frames", func(r *Run) { r.Gaps = nil }, NotMeasured},
		{"no frames at rest", func(r *Run) { r.Rest = nil }, NotMeasured},
		{"page did not move", func(r *Run) { r.Motions = []Motion{{Name: "scroll"}} }, NotMeasured},
		{"one of two things did not move", func(r *Run) { r.Motions = append(r.Motions, Motion{Name: "box", Distance: MotionFloor - 1}) }, NotMeasured},
		{"less than half of the movement asked for", func(r *Run) { r.Motions[0].Distance = 24_999 }, NotMeasured},
		{"half of the movement asked for", func(r *Run) { r.Motions[0].Distance = 25_000 }, Passed},
		{"fewer items than asked for", func(r *Run) { r.Items = 999 }, NotMeasured},
		{"one gap at the limit", func(r *Run) { r.Gaps[7] = FreezeLimit }, Passed},
		{"one freeze", func(r *Run) { r.Gaps[7] = FreezeLimit + time.Microsecond }, OverLimit},
		{"no movement reported", func(r *Run) { r.Motions = nil }, NotMeasured},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			run := smoothRun()
			test.change(&run)
			verdict := JudgeSmoothness(run, 1000)
			if verdict.Outcome() != test.want {
				t.Errorf("outcome = %q, want %q, checks:\n%v", verdict.Outcome(), test.want, verdict.Checks)
			}
		})
	}
}

func TestJudgeUsage(t *testing.T) {
	stateOf := func(footprints ...Bytes) AppState {
		state := AppState{Name: "view", Limit: MemoryLimit}
		for _, footprint := range footprints {
			state.Processes = append(state.Processes, Process{Footprint: footprint})
		}
		return state
	}
	editorOf := func(footprint Bytes) AppState {
		return AppState{Name: "editor", Limit: EditorMemoryLimit, Processes: []Process{{Footprint: footprint}}}
	}
	tests := []struct {
		name  string
		usage Usage
		want  Outcome
	}{
		{"every number at its limit", Usage{[]AppState{stateOf(100*Megabyte, 200*Megabyte)}, RebuildLimit, DiskLimit}, Passed},
		{"processes over the memory limit together", Usage{[]AppState{stateOf(Megabyte), stateOf(200*Megabyte, 101*Megabyte)}, time.Second, Gigabyte}, OverLimit},
		{"editor at its own limit", Usage{[]AppState{stateOf(Megabyte), editorOf(EditorMemoryLimit)}, time.Second, Gigabyte}, Passed},
		{"editor over its own limit", Usage{[]AppState{stateOf(Megabyte), editorOf(EditorMemoryLimit + 1)}, time.Second, Gigabyte}, OverLimit},
		{"another view over its limit beside a larger editor", Usage{[]AppState{stateOf(MemoryLimit + 1), editorOf(EditorMemoryLimit)}, time.Second, Gigabyte}, OverLimit},
		{"slow rebuild", Usage{[]AppState{stateOf(Megabyte)}, RebuildLimit + 1, Gigabyte}, OverLimit},
		{"too much disk", Usage{[]AppState{stateOf(Megabyte)}, time.Second, DiskLimit + 1}, OverLimit},
		{"memory not measured", Usage{nil, time.Second, Gigabyte}, NotMeasured},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			verdict := JudgeUsage(test.usage)
			if verdict.Outcome() != test.want {
				t.Errorf("outcome = %q, want %q, checks:\n%v", verdict.Outcome(), test.want, verdict.Checks)
			}
		})
	}
}

func TestExitCodeIsZeroOnlyForAPass(t *testing.T) {
	for outcome, want := range map[Outcome]int{Passed: 0, OverLimit: 1, NotMeasured: 2} {
		if got := outcome.ExitCode(); got != want {
			t.Errorf("exit code of %q = %d, want %d", outcome, got, want)
		}
	}
}

func TestRestPeriod(t *testing.T) {
	const millisecond = time.Millisecond
	rounded := slices.Repeat([]time.Duration{17 * millisecond, 17 * millisecond, 16 * millisecond}, 40)
	tests := []struct {
		name string
		rest []time.Duration
		want time.Duration
	}{
		{"clock rounded to 1 ms", rounded, 50 * millisecond / 3},
		{"late frames left out", slices.Concat(rounded, repeat(200*millisecond, 5)), 50 * millisecond / 3},
		{"no frames", nil, 0},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			if got := (Run{Rest: test.rest}).RestPeriod(); got != test.want {
				t.Errorf("period = %v, want %v", got, test.want)
			}
		})
	}
}

func TestPercentile(t *testing.T) {
	var values []time.Duration
	for i := range 100 {
		values = append(values, time.Duration(100-i))
	}
	tests := []struct {
		name   string
		values []time.Duration
		share  float64
		want   time.Duration
	}{
		{"p95", values, 0.95, 95},
		{"longest", values, 1, 100},
		{"shortest", values, 0, 1},
		{"no values", nil, 0.95, 0},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			if got := Percentile(test.values, test.share); got != test.want {
				t.Errorf("percentile = %d, want %d", got, test.want)
			}
		})
	}
}

func TestParseReport(t *testing.T) {
	run, err := ParseReport([]byte(`{"rest":[16.5],"gaps":[17,33.25],"elapsed":20000,"items":60,"motions":[{"name":"scroll","distance":12.5,"asked":14}]}`))
	if err != nil {
		t.Fatal(err)
	}
	if !slices.Equal(run.Rest, []time.Duration{16500 * time.Microsecond}) ||
		!slices.Equal(run.Gaps, []time.Duration{17 * time.Millisecond, 33250 * time.Microsecond}) ||
		run.Elapsed != 20*time.Second ||
		!slices.Equal(run.Motions, []Motion{{"scroll", 12.5, 14}}) ||
		run.Items != 60 {
		t.Errorf("run = %+v", run)
	}

	refused := []struct{ name, message, want string }{
		{"error of the page", `{"error":"no element matches .x"}`, "no element matches .x"},
		{"unknown field", `{"frames":3}`, "unknown field"},
		{"not JSON", `hello`, "parse the report"},
	}
	for _, test := range refused {
		t.Run(test.name, func(t *testing.T) {
			if _, err := ParseReport([]byte(test.message)); err == nil || !strings.Contains(err.Error(), test.want) {
				t.Errorf("error = %v, want it to contain %q", err, test.want)
			}
		})
	}
}

func TestParseScene(t *testing.T) {
	tests := []struct {
		name string
		page string
	}{
		{"list", "/?view=request"},
		{"canvas", "/?view=canvas"},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			scene, err := ParseScene(test.name)
			if err != nil {
				t.Fatal(err)
			}
			if scene.Page != test.page {
				t.Errorf("page = %q, want %q", scene.Page, test.page)
			}
			if call := `runBench("` + test.name + `");}`; !strings.HasSuffix(scene.Script(), call) {
				t.Errorf("script does not end with %s", call)
			}
		})
	}
	if _, err := ParseScene("resources"); err == nil {
		t.Error("an unknown scene was accepted")
	}
}
