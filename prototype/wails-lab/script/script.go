package script

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os/exec"
	"time"
)

type Engine string

const (
	Sobek   Engine = "sobek"
	QuickJS Engine = "quickjs"
)

type Input struct {
	Source      string            `json:"source"`
	Modules     map[string]string `json:"modules"`
	Environment map[string]string `json:"environment"`
}

type Assertion struct {
	Name  string `json:"name"`
	Error string `json:"error"`
}

type Output struct {
	Assertions  []Assertion       `json:"assertions"`
	Environment map[string]string `json:"environment"`
	Error       string            `json:"error"`
}

type Limits struct {
	Time   time.Duration `json:"time"`
	Grace  time.Duration `json:"grace"`
	Memory int64         `json:"memory"`
}

type Stop string

const (
	NotStopped    Stop = ""
	TimeReached   Stop = "time"
	MemoryReached Stop = "memory"
)

type Stopper string

const (
	Nobody        Stopper = ""
	StoppedEngine Stopper = "engine"
	StoppedParent Stopper = "parent"
)

type Result struct {
	Output     Output
	Stop       Stop
	StoppedBy  Stopper
	StartTime  time.Duration
	RunTime    time.Duration
	PeakMemory int64
}

type Runner struct {
	Executable string
	Engine     Engine
	Limits     Limits
	CacheDir   string
}

const (
	startLimit       = 10 * time.Second
	sampleInterval   = 5 * time.Millisecond
	childOutputLimit = 16 << 20
)

var (
	ErrStartTooSlow = errors.New("the script process did not start in time")
	ErrNoResult     = errors.New("the script process ended without a result")
)

type request struct {
	Engine   Engine `json:"engine"`
	Input    Input  `json:"input"`
	Limits   Limits `json:"limits"`
	CacheDir string `json:"cacheDir"`
}

type outcome struct {
	Output Output `json:"output"`
	Stop   Stop   `json:"stop"`
}

type message struct {
	Ready   bool     `json:"ready"`
	Outcome *outcome `json:"outcome"`
}

// Run returns an error only when the process itself fails. A script that throws
// or is stopped is a Result.
func (r Runner) Run(ctx context.Context, input Input) (Result, error) {
	payload, err := json.Marshal(request{r.Engine, input, r.Limits, r.CacheDir})
	if err != nil {
		return Result{}, fmt.Errorf("encode script: %w", err)
	}
	command := exec.Command(r.Executable)
	command.Env = []string{childVariable + "=1"}
	command.Stdin = bytes.NewReader(payload)
	stdout, err := command.StdoutPipe()
	if err != nil {
		return Result{}, fmt.Errorf("open script output: %w", err)
	}
	started := time.Now()
	child, err := startProcess(command, r.Limits.Memory)
	if err != nil {
		return Result{}, fmt.Errorf("start script process: %w", err)
	}
	defer child.close()

	messages := make(chan message)
	go decodeMessages(stdout, messages)
	result, ready, watchErr := r.watch(ctx, child, messages)
	killErr := child.kill()
	for range messages {
	}
	_ = command.Wait()
	result.StartTime = ready.Sub(started)
	result.RunTime = time.Since(ready)
	result.PeakMemory = child.peakMemory()
	return result, errors.Join(watchErr, killErr)
}

func (r Runner) watch(ctx context.Context, child *process, messages <-chan message) (result Result, ready time.Time, err error) {
	if _, err := child.memory(); err != nil {
		return Result{}, time.Time{}, fmt.Errorf("measure script process: %w", err)
	}
	timeout := time.NewTimer(startLimit)
	defer timeout.Stop()
	sample := time.NewTicker(sampleInterval)
	defer sample.Stop()
	for {
		select {
		case <-ctx.Done():
			return Result{}, ready, ctx.Err()
		case received, open := <-messages:
			switch {
			case !open:
				return Result{}, ready, ErrNoResult
			case received.Outcome != nil:
				return resultOf(*received.Outcome), ready, nil
			case received.Ready:
				ready = time.Now()
				timeout.Reset(r.Limits.Time + r.Limits.Grace)
			}
		case <-timeout.C:
			if ready.IsZero() {
				return Result{}, ready, ErrStartTooSlow
			}
			return Result{Stop: TimeReached, StoppedBy: StoppedParent}, ready, nil
		case <-sample.C:
			if used, err := child.memory(); err == nil && used > r.Limits.Memory {
				return Result{Stop: MemoryReached, StoppedBy: StoppedParent}, ready, nil
			}
		}
	}
}

func resultOf(received outcome) Result {
	result := Result{Output: received.Output, Stop: received.Stop}
	if received.Stop != NotStopped {
		result.StoppedBy = StoppedEngine
	}
	return result
}

func decodeMessages(from io.Reader, to chan<- message) {
	defer close(to)
	decoder := json.NewDecoder(io.LimitReader(from, childOutputLimit))
	for {
		var next message
		if err := decoder.Decode(&next); err != nil {
			return
		}
		to <- next
	}
}
