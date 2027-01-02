package script

import (
	"encoding/json"
	"fmt"
	"io"
	"os"
	"runtime/debug"
	"strconv"
	"strings"
	"time"
)

const childVariable = "LAB_SCRIPT_CHILD"

type vm interface {
	evaluate(source string) (string, error)
}

func IsChild() bool { return os.Getenv(childVariable) == "1" }

func RunChild(stdin io.Reader, stdout io.Writer) error {
	decoder := json.NewDecoder(stdin)
	decoder.DisallowUnknownFields()
	var task request
	if err := decoder.Decode(&task); err != nil {
		return fmt.Errorf("decode script: %w", err)
	}
	debug.SetMemoryLimit(task.Limits.Memory / 4 * 3)
	machine, err := newVM(task)
	if err != nil {
		return err
	}
	encoder := json.NewEncoder(stdout)
	if err := encoder.Encode(message{Ready: true}); err != nil {
		return fmt.Errorf("report ready: %w", err)
	}
	exitWhenNobodyKills(task.Limits)
	finished := execute(machine, task)
	if err := encoder.Encode(message{Outcome: &finished}); err != nil {
		return fmt.Errorf("report result: %w", err)
	}
	return nil
}

func exitWhenNobodyKills(limits Limits) {
	time.AfterFunc(limits.Time+2*limits.Grace, func() { os.Exit(3) })
}

func newVM(task request) (vm, error) {
	switch task.Engine {
	case Sobek:
		return newSobekVM(task.Limits), nil
	case QuickJS:
		return newQuickJSVM(task.Limits, task.CacheDir)
	default:
		return nil, fmt.Errorf("engine %q: want %s or %s", task.Engine, Sobek, QuickJS)
	}
}

func execute(machine vm, task request) outcome {
	deadline := time.Now().Add(task.Limits.Time)
	output, err := runScript(machine, task.Input, deadline)
	if err != nil {
		output.Error = err.Error()
	}
	switch {
	case !time.Now().Before(deadline):
		return outcome{Output: output, Stop: TimeReached}
	case task.Engine == QuickJS && strings.HasPrefix(output.Error, quickJSOutOfMemory):
		return outcome{Output: output, Stop: MemoryReached}
	default:
		return outcome{Output: output, Stop: NotStopped}
	}
}

func runScript(machine vm, input Input, deadline time.Time) (Output, error) {
	encoded, err := json.Marshal(input)
	if err != nil {
		return Output{}, fmt.Errorf("encode script: %w", err)
	}
	if _, err := machine.evaluate(prelude); err != nil {
		return Output{}, fmt.Errorf("load pm: %w", err)
	}
	if _, err := machine.evaluate("lab.start(" + string(encoded) + ")"); err != nil {
		return Output{}, err
	}
	if err := runTimers(machine, deadline); err != nil {
		return Output{}, err
	}
	report, err := machine.evaluate("lab.report()")
	if err != nil {
		return Output{}, err
	}
	var output Output
	if err := json.Unmarshal([]byte(report), &output); err != nil {
		return Output{}, fmt.Errorf("decode report: %w", err)
	}
	return output, nil
}

func runTimers(machine vm, deadline time.Time) error {
	for time.Now().Before(deadline) {
		answer, err := machine.evaluate("lab.nextTimer()")
		if err != nil {
			return err
		}
		if answer == noTimer {
			return nil
		}
		milliseconds, err := strconv.ParseFloat(answer, 64)
		if err != nil {
			return fmt.Errorf("read timer: %w", err)
		}
		delay := time.Duration(milliseconds * float64(time.Millisecond))
		time.Sleep(min(delay, time.Until(deadline)))
		if _, err := machine.evaluate("lab.fireTimer()"); err != nil {
			return err
		}
	}
	return nil
}

const noTimer = "none"

const prelude = `
globalThis.lab = (() => {
  const assertions = [];
  const timers = [];
  const loaded = {};
  let environment = {};
  let modules = {};
  let failure = "";
  let nextId = 1;
  const describe = (error) => String(error);
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  const expect = (actual) => {
    const check = (passed, text) => {
      if (!passed) throw new Error("expected " + JSON.stringify(actual) + " to " + text);
    };
    return { to: {
      equal: (wanted) => check(actual === wanted, "equal " + String(wanted)),
      eql: (wanted) => check(same(actual, wanted), "eql " + JSON.stringify(wanted)),
    } };
  };
  const pm = {
    expect,
    environment: {
      get: (key) => environment[key],
      set: (key, value) => { environment[key] = String(value); },
    },
    test: (name, body) => {
      const record = { name, error: "" };
      assertions.push(record);
      const fail = (error) => { record.error = describe(error); };
      try {
        const pending = body();
        if (pending instanceof Promise) return pending.catch(fail);
      } catch (error) {
        fail(error);
      }
    },
  };
  const require = (name) => {
    if (loaded[name]) return loaded[name].exports;
    if (!Object.hasOwn(modules, name)) throw new Error("Cannot find module '" + name + "'");
    const module = loaded[name] = { exports: {} };
    new Function("module", "exports", "require", modules[name])(module, module.exports, require);
    return module.exports;
  };
  globalThis.setTimeout = (callback, delay = 0, ...values) => {
    const id = nextId++;
    timers.push({ id, due: Date.now() + delay, run: () => callback(...values) });
    timers.sort((a, b) => a.due - b.due || a.id - b.id);
    return id;
  };
  globalThis.clearTimeout = (id) => {
    const index = timers.findIndex((timer) => timer.id === id);
    if (index >= 0) timers.splice(index, 1);
  };
  return {
    start: (input) => {
      environment = input.environment ?? {};
      modules = input.modules ?? {};
      const AsyncFunction = (async () => {}).constructor;
      new AsyncFunction("pm", "require", input.source)(pm, require)
        .catch((error) => { failure = describe(error); });
    },
    nextTimer: () => timers.length === 0 ? "none" : String(Math.max(0, timers[0].due - Date.now())),
    fireTimer: () => { timers.shift().run(); },
    report: () => JSON.stringify({ assertions, environment, error: failure }),
  };
})();
`
