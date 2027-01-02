package script

import (
	"fmt"
	"os"
	"slices"
	"strconv"
	"testing"
	"time"
)

const mebibyte = 1 << 20

var engines = []Engine{Sobek, QuickJS}

func TestMain(m *testing.M) {
	if IsChild() {
		if err := RunChild(os.Stdin, os.Stdout); err != nil {
			fmt.Fprintln(os.Stderr, err)
			os.Exit(1)
		}
		os.Exit(0)
	}
	os.Exit(m.Run())
}

func newRunner(t *testing.T, engine Engine) Runner {
	t.Helper()
	executable, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	return Runner{
		Executable: executable,
		Engine:     engine,
		Limits:     Limits{Time: 500 * time.Millisecond, Grace: 300 * time.Millisecond, Memory: 256 * mebibyte},
	}
}

func run(t *testing.T, runner Runner, input Input) Result {
	t.Helper()
	result, err := runner.Run(t.Context(), input)
	if err != nil {
		t.Fatalf("run: %v", err)
	}
	return result
}

func TestLimits(t *testing.T) {
	const quick, long = 500 * time.Millisecond, 10 * time.Second
	tests := []struct {
		name   string
		limit  time.Duration
		source string
		want   Stop
	}{
		{"endless loop", quick, `for (;;) {}`, TimeReached},
		{"endless loop that catches", quick, `for (;;) { try { for (;;) {} } catch {} }`, TimeReached},
		{"regex", quick, `/^(a+)+$/.test("a".repeat(40) + "!")`, TimeReached},
		{"regex with lookahead", quick, `/^(?=a)(a+)+$/.test("a".repeat(40) + "!")`, TimeReached},
		{"loop inside a built-in", quick, `Array.prototype.indexOf.call({ length: 2 ** 53 - 1 }, 1)`, TimeReached},
		{"memory in arrays", long, `const all = []; for (;;) all.push(new Array(1000).fill(all.length))`, MemoryReached},
		{"memory in strings", long, `const all = []; for (;;) all.push("x".repeat(8 << 20) + all.length)`, MemoryReached},
		{"memory in buffers", long, `const all = []; for (;;) all.push(new Uint8Array(8 << 20).fill(1))`, MemoryReached},
		{"memory that catches", long, `const all = []; for (;;) { try { all.push(new Array(1000).fill(1)) } catch {} }`, MemoryReached},
	}
	for _, engine := range engines {
		for _, test := range tests {
			t.Run(string(engine)+"/"+test.name, func(t *testing.T) {
				runner := newRunner(t, engine)
				runner.Limits.Time = test.limit
				result := run(t, runner, Input{Source: test.source})
				t.Logf("stop=%q by=%q after=%v peak=%d MB start=%v error=%q", result.Stop, result.StoppedBy,
					result.RunTime.Round(time.Millisecond), result.PeakMemory/mebibyte, result.StartTime.Round(time.Millisecond), result.Output.Error)
				if result.Stop != test.want {
					t.Errorf("stop = %q, want %q", result.Stop, test.want)
				}
				if limit := runner.Limits.Time + time.Second; result.RunTime > limit {
					t.Errorf("ended after %v, want at most %v", result.RunTime, limit)
				}
				if result.PeakMemory <= 0 || result.PeakMemory >= 512*mebibyte {
					t.Errorf("peak = %d MB, want below 512", result.PeakMemory/mebibyte)
				}
				requireNormalScript(t, runner)
			})
		}
	}
}

func requireNormalScript(t *testing.T, runner Runner) {
	t.Helper()
	result := run(t, runner, Input{Source: `pm.test("adds", () => pm.expect(1 + 1).to.equal(2))`})
	if result.Stop != NotStopped || result.Output.Error != "" || !slices.Equal(result.Output.Assertions, []Assertion{{Name: "adds"}}) {
		t.Errorf("normal script afterwards = %+v", result)
	}
}

func TestPostmanScript(t *testing.T) {
	input := Input{
		Environment: map[string]string{"host": "localhost"},
		Modules:     map[string]string{"double": `module.exports = (n) => n * 2`},
		Source: `
			const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
			pm.test("passes", () => pm.expect(pm.environment.get("host")).to.equal("localhost"));
			pm.test("fails", () => pm.expect(1).to.equal(2));
			pm.test("waits", async () => { await wait(20); pm.expect(require("double")(21)).to.equal(42); });
			await wait(10);
			pm.environment.set("token", "abc");
		`,
	}
	for _, engine := range engines {
		t.Run(string(engine), func(t *testing.T) {
			result := run(t, newRunner(t, engine), input)
			want := []Assertion{{Name: "passes"}, {Name: "fails", Error: "Error: expected 1 to equal 2"}, {Name: "waits"}}
			if !slices.Equal(result.Output.Assertions, want) {
				t.Errorf("assertions = %+v, want %+v", result.Output.Assertions, want)
			}
			if result.Output.Environment["token"] != "abc" || result.Output.Error != "" {
				t.Errorf("output = %+v", result.Output)
			}
		})
	}
}

func TestScripts(t *testing.T) {
	_, secondsEastOfUTC := time.Now().Zone()
	features := []struct{ name, expression, want string }{
		{"async/await with setTimeout", "await new Promise((done) => setTimeout(() => done('late'), 5))", "late"},
		{"tagged template", "((parts, value) => parts.raw.join(value))`a${1}b`", "a1b"},
		{"optional chaining", "({ a: null }).a?.b.c ?? 'none'", "none"},
		{"class private fields", "new (class { #a = 1; static { this.b = 2 } get() { return this.#a } })().get()", "1"},
		{"BigInt", "2n ** 64n", "18446744073709551616"},
		{"for await", "await (async () => { let sum = 0; for await (const n of [1, Promise.resolve(2)]) sum += n; return sum })()", "3"},
		{"async generator", "(await (async function* () { yield 1 })().next()).value", "1"},
		{"regex lookbehind", `"$42".match(/(?<=\$)(?<n>\d+)/).groups.n`, "42"},
		{"regex unicode property", `/^\p{L}+$/u.test("กขค")`, "true"},
		{"Object.groupBy", "Object.keys(Object.groupBy([1, 2], (n) => n % 2 ? 'odd' : 'even')).join()", "odd,even"},
		{"Array.toSorted", "[2, 1].toSorted().join()", "1,2"},
		{"Number.toLocaleString", "(1234567.5).toLocaleString('en-US')", "1,234,567.5"},
		{"Date.toLocaleString", "new Date(0).toLocaleString('en-US', { timeZone: 'UTC' })", "1/1/1970, 12:00:00 AM"},
		{"local time zone", "new Date().getTimezoneOffset()", strconv.Itoa(-secondsEastOfUTC / 60)},
		{"Intl", "new Intl.NumberFormat('en-US').format(1234)", "1,234"},
		{"structuredClone", "structuredClone({ a: 1 }).a", "1"},
		{"URL", "new URL('https://a.test/b').pathname", "/b"},
		{"atob", "atob('YQ==')", "a"},
		{"TextEncoder", "new TextEncoder().encode('a')[0]", "97"},
	}
	for _, engine := range engines {
		for _, feature := range features {
			t.Run(string(engine)+"/"+feature.name, func(t *testing.T) {
				result := run(t, newRunner(t, engine), Input{Source: `pm.environment.set("value", ` + feature.expression + `)`})
				if got := result.Output.Environment["value"]; got != feature.want {
					t.Logf("MISSING %s %s: got %q, error %q", engine, feature.name, got, result.Output.Error)
				}
			})
		}
	}
}

func TestStart(t *testing.T) {
	cacheDir := t.TempDir()
	tests := []struct {
		name     string
		engine   Engine
		cacheDir string
	}{
		{"sobek", Sobek, ""},
		{"quickjs without a cache", QuickJS, ""},
		{"quickjs with a cache", QuickJS, cacheDir},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			runner := newRunner(t, test.engine)
			runner.CacheDir = test.cacheDir
			run(t, runner, Input{})
			var starts, peaks []int64
			for range 10 {
				result := run(t, runner, Input{})
				starts = append(starts, result.StartTime.Milliseconds())
				peaks = append(peaks, result.PeakMemory/mebibyte)
			}
			slices.Sort(starts)
			slices.Sort(peaks)
			t.Logf("start median=%d ms max=%d ms, idle peak median=%d MB", starts[5], starts[9], peaks[5])
		})
	}
}
