// Package bench measures the lab in a real window and judges the numbers against the limits of phase 0.
package bench

import (
	"bytes"
	"context"
	_ "embed"
	"encoding/json"
	"errors"
	"fmt"
	"math"
	"slices"
	"time"
)

const (
	FrameGapLimit   = 19200 * time.Microsecond
	LateFactor      = 1.5
	LateShareLimit  = 0.05
	FrameShareFloor = 0.8
	MotionFloor     = Pixels(500)

	MemoryLimit  = 300 * Megabyte
	RebuildLimit = 10 * time.Second
	DiskLimit    = 2 * Gigabyte
)

type Bytes int64

const (
	Megabyte Bytes = 1_000_000
	Gigabyte       = 1000 * Megabyte
)

func (b Bytes) String() string {
	return fmt.Sprintf("%.1f MB", float64(b)/float64(Megabyte))
}

type Pixels float64

func (p Pixels) String() string {
	return fmt.Sprintf("%.0f px", float64(p))
}

type Scene struct {
	Name string
	Page string
}

func ParseScene(name string) (Scene, error) {
	switch name {
	case "list":
		return Scene{Name: name, Page: "/?view=request"}, nil
	case "canvas":
		return Scene{Name: name, Page: "/?view=canvas"}, nil
	default:
		return Scene{}, fmt.Errorf("scene %q: want list or canvas", name)
	}
}

//go:embed driver.js
var driver string

// Script is the JavaScript that drives the scene in the page and posts one report to the window.
func (s Scene) Script() string {
	return fmt.Sprintf("{%s\nrunBench(%q);}", driver, s.Name)
}

type Motion struct {
	Name     string
	Distance Pixels
}

type Run struct {
	Rest    []time.Duration
	Gaps    []time.Duration
	Elapsed time.Duration
	Motions []Motion
}

// ParseReport reads the message that the driver posts at the end of a run.
func ParseReport(message []byte) (Run, error) {
	var report struct {
		Rest    []float64 `json:"rest"`
		Gaps    []float64 `json:"gaps"`
		Elapsed float64   `json:"elapsed"`
		Motions []struct {
			Name     string  `json:"name"`
			Distance float64 `json:"distance"`
		} `json:"motions"`
		Error string `json:"error"`
	}
	decoder := json.NewDecoder(bytes.NewReader(message))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(&report); err != nil {
		return Run{}, fmt.Errorf("parse the report of the page: %w", err)
	}
	if report.Error != "" {
		return Run{}, fmt.Errorf("drive the page: %s", report.Error)
	}
	run := Run{
		Rest:    milliseconds(report.Rest),
		Gaps:    milliseconds(report.Gaps),
		Elapsed: millisecond(report.Elapsed),
	}
	for _, motion := range report.Motions {
		run.Motions = append(run.Motions, Motion{Name: motion.Name, Distance: Pixels(motion.Distance)})
	}
	return run, nil
}

func milliseconds(values []float64) []time.Duration {
	durations := make([]time.Duration, 0, len(values))
	for _, value := range values {
		durations = append(durations, millisecond(value))
	}
	return durations
}

func millisecond(value float64) time.Duration {
	return time.Duration(value * float64(time.Millisecond))
}

// RestPeriod is the mean gap at rest without the late frames. WebKit rounds its clock to 1 ms, so a median is off by up to 4%.
func (r Run) RestPeriod() time.Duration {
	late := lateAfter(Percentile(r.Rest, 0.5))
	var sum time.Duration
	var count int
	for _, gap := range r.Rest {
		if gap <= late {
			sum += gap
			count++
		}
	}
	if count == 0 {
		return 0
	}
	return sum / time.Duration(count)
}

func lateAfter(period time.Duration) time.Duration {
	return time.Duration(LateFactor * float64(period))
}

// Percentile returns the nearest-rank percentile, and zero for no values.
func Percentile(values []time.Duration, share float64) time.Duration {
	if len(values) == 0 {
		return 0
	}
	sorted := slices.Sorted(slices.Values(values))
	rank := int(math.Ceil(share * float64(len(sorted))))
	return sorted[max(rank, 1)-1]
}

type Process struct {
	PID       int
	Name      string
	Footprint Bytes
}

type AppState struct {
	Name      string
	Processes []Process
}

func (s AppState) Total() Bytes {
	var total Bytes
	for _, process := range s.Processes {
		total += process.Footprint
	}
	return total
}

var ErrMemoryNotMeasured = errors.New("memory is not measured on this system")

var measureMemory = func(context.Context, string, string) ([]Process, error) {
	return nil, ErrMemoryNotMeasured
}

// MeasureMemory opens the lab on a page, reads every process that belongs to it, and stops it.
func MeasureMemory(ctx context.Context, binary, page string) ([]Process, error) {
	return measureMemory(ctx, binary, page)
}

// Usage is what the lab costs. No States means that memory was not measured.
type Usage struct {
	States  []AppState
	Rebuild time.Duration
	Disk    Bytes
}

type Outcome string

const (
	Passed      Outcome = "pass"
	OverLimit   Outcome = "over the limit"
	NotMeasured Outcome = "not measured"
)

func (o Outcome) ExitCode() int {
	switch o {
	case Passed:
		return 0
	case OverLimit:
		return 1
	case NotMeasured:
		return 2
	default:
		panic(fmt.Sprintf("unhandled outcome %q", string(o)))
	}
}

type Check struct {
	Name    string
	Value   string
	Limit   string
	Outcome Outcome
}

func (c Check) String() string {
	return fmt.Sprintf("%-14s %s: %s (limit: %s)", c.Outcome, c.Name, c.Value, c.Limit)
}

type Verdict struct {
	Checks []Check
}

// Outcome is NotMeasured when any check was not measured, because the other numbers then prove nothing.
func (v Verdict) Outcome() Outcome {
	outcome := Passed
	for _, check := range v.Checks {
		switch check.Outcome {
		case NotMeasured:
			return NotMeasured
		case OverLimit:
			outcome = OverLimit
		case Passed:
		}
	}
	return outcome
}

func JudgeSmoothness(run Run) Verdict {
	period := run.RestPeriod()
	late := lateAfter(period)
	lateFrames := 0
	for _, gap := range run.Gaps {
		if gap > late {
			lateFrames++
		}
	}
	expected := 0.0
	if period > 0 {
		expected = math.Round(float64(run.Elapsed) / float64(period))
	}
	lateShare := share(float64(lateFrames), float64(len(run.Gaps)))
	frameShare := share(float64(len(run.Gaps)), expected)
	gap := Percentile(run.Gaps, 0.95)

	checks := []Check{
		{
			Name:    "frames that arrived",
			Value:   fmt.Sprintf("%d of %.0f, %.1f%%", len(run.Gaps), expected, frameShare*100),
			Limit:   fmt.Sprintf("at least %.0f%%", FrameShareFloor*100),
			Outcome: outcomeOf(frameShare >= FrameShareFloor, NotMeasured),
		},
		{
			Name:    "time between frames, p95",
			Value:   formatMilliseconds(gap),
			Limit:   "at most " + formatMilliseconds(FrameGapLimit),
			Outcome: outcomeOf(gap <= FrameGapLimit, OverLimit),
		},
		{
			Name:    "frames later than " + formatMilliseconds(late),
			Value:   fmt.Sprintf("%.2f%%", lateShare*100),
			Limit:   fmt.Sprintf("at most %.0f%%", LateShareLimit*100),
			Outcome: outcomeOf(lateShare <= LateShareLimit, OverLimit),
		},
	}
	if len(run.Motions) == 0 {
		checks = append(checks, Check{Name: "movement", Value: "none reported", Limit: "at least " + MotionFloor.String(), Outcome: NotMeasured})
	}
	for _, motion := range run.Motions {
		checks = append(checks, Check{
			Name:    "movement, " + motion.Name,
			Value:   motion.Distance.String(),
			Limit:   "at least " + MotionFloor.String(),
			Outcome: outcomeOf(motion.Distance >= MotionFloor, NotMeasured),
		})
	}
	return Verdict{Checks: checks}
}

func JudgeUsage(usage Usage) Verdict {
	memory := Check{
		Name:    "memory of every process, one window open",
		Value:   ErrMemoryNotMeasured.Error(),
		Limit:   "at most " + MemoryLimit.String(),
		Outcome: NotMeasured,
	}
	if len(usage.States) > 0 {
		highest := slices.MaxFunc(usage.States, func(a, b AppState) int { return int(a.Total() - b.Total()) })
		memory.Value = fmt.Sprintf("%s in the %s", highest.Total(), highest.Name)
		memory.Outcome = outcomeOf(highest.Total() <= MemoryLimit, OverLimit)
	}
	return Verdict{Checks: []Check{
		memory,
		{
			Name:    "rebuild after one Go file changed",
			Value:   formatSeconds(usage.Rebuild),
			Limit:   "at most " + formatSeconds(RebuildLimit),
			Outcome: outcomeOf(usage.Rebuild <= RebuildLimit, OverLimit),
		},
		{
			Name:    "disk of the lab, node_modules and build output",
			Value:   usage.Disk.String(),
			Limit:   "at most " + DiskLimit.String(),
			Outcome: outcomeOf(usage.Disk <= DiskLimit, OverLimit),
		},
	}}
}

func outcomeOf(held bool, otherwise Outcome) Outcome {
	if held {
		return Passed
	}
	return otherwise
}

func share(part, whole float64) float64 {
	if whole == 0 {
		return 0
	}
	return part / whole
}

func formatMilliseconds(length time.Duration) string {
	return fmt.Sprintf("%.1f ms", float64(length)/float64(time.Millisecond))
}

func formatSeconds(length time.Duration) string {
	return fmt.Sprintf("%.1f s", length.Seconds())
}
