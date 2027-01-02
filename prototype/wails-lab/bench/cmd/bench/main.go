package main

import (
	"cmp"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"log/slog"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"time"

	"github.com/wailsapp/wails/v3/pkg/application"

	"hamcache.work/pirap-lab/bench"
	"hamcache.work/pirap-lab/frontend"
)

const (
	sceneLimit     = 60 * time.Second
	resourcesLimit = 80 * time.Second
	changedFile    = "options.go"
	diskBlock      = 4096
)

func main() {
	outcome, err := run(os.Args[1:])
	if err != nil {
		slog.Error("bench stopped", "error", err)
		outcome = bench.NotMeasured
	}
	os.Exit(outcome.ExitCode())
}

func run(args []string) (bench.Outcome, error) {
	if len(args) != 1 {
		return bench.NotMeasured, errors.New("want one mode: list, canvas or resources")
	}
	if args[0] == "resources" {
		return measureResources()
	}
	scene, err := bench.ParseScene(args[0])
	if err != nil {
		return bench.NotMeasured, err
	}
	return measureScene(scene)
}

func measureScene(scene bench.Scene) (bench.Outcome, error) {
	backdrop, err := parseBackdrop(os.Getenv("LAB_BACKDROP"))
	if err != nil {
		return bench.NotMeasured, err
	}
	fmt.Println("backdrop:", cmp.Or(os.Getenv("LAB_BACKDROP"), "blur"))
	letSleep, err := keepAwake()
	if err != nil {
		return bench.NotMeasured, err
	}
	messages := make(chan string, 1)
	app := application.New(application.Options{
		Name:       "Pirap Lab Bench",
		Assets:     application.AssetOptions{Handler: application.AssetFileServerFS(frontend.Assets)},
		ShouldQuit: func() bool { return false },
		Mac:        application.MacOptions{ActivationPolicy: application.ActivationPolicyAccessory},
		RawMessageHandler: func(_ application.Window, message string, _ *application.OriginInfo) {
			select {
			case messages <- message:
			default:
			}
		},
	})
	app.Window.NewWithOptions(application.WebviewWindowOptions{
		Title:          "Pirap Lab Bench",
		Width:          1280,
		Height:         800,
		MinWidth:       1024,
		MinHeight:      640,
		URL:            scene.Page,
		JS:             scene.Script(),
		AlwaysOnTop:    true,
		BackgroundType: application.BackgroundTypeTranslucent,
		Mac: application.MacWindow{
			Backdrop:                backdrop,
			TitleBar:                application.MacTitleBarHiddenInset,
			InvisibleTitleBarHeight: 52,
		},
		Windows: application.WindowsWindow{BackdropType: application.Mica},
	})
	go func() {
		outcome := awaitReport(messages, scene)
		letSleep()
		os.Exit(outcome.ExitCode())
	}()
	if err := app.Run(); err != nil {
		return bench.NotMeasured, fmt.Errorf("run the window: %w", err)
	}
	return bench.NotMeasured, errors.New("the window closed before the run ended")
}

func parseBackdrop(name string) (application.MacBackdrop, error) {
	switch name {
	case "", "blur":
		return application.MacBackdropTranslucent, nil
	case "glass":
		return application.MacBackdropLiquidGlass, nil
	case "solid":
		return application.MacBackdropNormal, nil
	default:
		return 0, fmt.Errorf("LAB_BACKDROP %q: want blur, glass or solid", name)
	}
}

func awaitReport(messages <-chan string, scene bench.Scene) bench.Outcome {
	select {
	case message := <-messages:
		run, err := bench.ParseReport([]byte(message))
		if err != nil {
			slog.Error("no numbers from the page", "error", err)
			return bench.NotMeasured
		}
		printRun(run)
		return printVerdict(bench.JudgeSmoothness(run, scene.Items))
	case <-time.After(sceneLimit):
		slog.Error("the page sent no report", "limit", sceneLimit)
		return bench.NotMeasured
	}
}

func printRun(run bench.Run) {
	period := run.RestPeriod()
	if period > 0 {
		fmt.Printf("page at rest: %.1f frames per second, %v between frames\n", float64(time.Second)/float64(period), period.Round(10*time.Microsecond))
	}
	fmt.Printf("time between frames: p50 %v, p95 %v, p99 %v, longest %v, over %v\n",
		bench.Percentile(run.Gaps, 0.5), bench.Percentile(run.Gaps, 0.95), bench.Percentile(run.Gaps, 0.99),
		bench.Percentile(run.Gaps, 1), run.Elapsed.Round(time.Millisecond))
}

func printVerdict(verdict bench.Verdict) bench.Outcome {
	for _, check := range verdict.Checks {
		fmt.Println(check)
	}
	fmt.Println("verdict:", verdict.Outcome())
	return verdict.Outcome()
}

func measureResources() (outcome bench.Outcome, err error) {
	temporary, err := os.MkdirTemp("", "pirap-bench-")
	if err != nil {
		return bench.NotMeasured, fmt.Errorf("make a temporary folder: %w", err)
	}
	defer func() { err = errors.Join(err, os.RemoveAll(temporary)) }()
	builder := builder{
		cache:  filepath.Join(temporary, "cache"),
		binary: filepath.Join(temporary, executable("lab")),
	}

	firstBuild, err := builder.build(context.Background())
	if err != nil {
		return bench.NotMeasured, err
	}
	fmt.Printf("first build with an empty cache: %.1f s\n", firstBuild.Seconds())

	ctx, cancel := context.WithTimeout(context.Background(), resourcesLimit)
	defer cancel()
	disk, err := measureDisk(builder)
	if err != nil {
		return bench.NotMeasured, err
	}
	rebuild, err := builder.rebuild(ctx, temporary)
	if err != nil {
		return bench.NotMeasured, err
	}
	states, err := measureStates(ctx, builder.binary)
	if errors.Is(err, bench.ErrMemoryNotMeasured) {
		fmt.Printf("memory is not measured on %s\n", runtime.GOOS)
	} else if err != nil {
		return bench.NotMeasured, err
	}
	return printVerdict(bench.JudgeUsage(bench.Usage{States: states, Rebuild: rebuild, Disk: disk})), nil
}

func executable(name string) string {
	if runtime.GOOS == "windows" {
		return name + ".exe"
	}
	return name
}

type builder struct {
	cache  string
	binary string
}

func (b builder) build(ctx context.Context, flags ...string) (time.Duration, error) {
	args := slices.Concat([]string{"build", "-tags", "production,private_mac_apis", "-trimpath", "-buildvcs=false", "-ldflags=-w -s"}, flags, []string{"-o", b.binary, "."})
	command := exec.CommandContext(ctx, "go", args...)
	command.Env = append(os.Environ(), "GOCACHE="+b.cache)
	started := time.Now()
	if output, err := command.CombinedOutput(); err != nil {
		return 0, fmt.Errorf("build the lab: %w\n%s", err, output)
	}
	return time.Since(started), nil
}

func (b builder) rebuild(ctx context.Context, temporary string) (time.Duration, error) {
	original, err := filepath.Abs(changedFile)
	if err != nil {
		return 0, fmt.Errorf("find %s: %w", changedFile, err)
	}
	source, err := os.ReadFile(original)
	if err != nil {
		return 0, fmt.Errorf("read the file to change: %w", err)
	}
	changed := filepath.Join(temporary, changedFile)
	source = append(source, "\nvar changedByBench = make(chan struct{})\n"...)
	if err := os.WriteFile(changed, source, 0o600); err != nil {
		return 0, fmt.Errorf("write the changed file: %w", err)
	}
	overlay, err := json.Marshal(map[string]map[string]string{"Replace": {original: changed}})
	if err != nil {
		return 0, fmt.Errorf("describe the overlay: %w", err)
	}
	overlayFile := filepath.Join(temporary, "overlay.json")
	if err := os.WriteFile(overlayFile, overlay, 0o600); err != nil {
		return 0, fmt.Errorf("write the overlay: %w", err)
	}
	return b.build(ctx, "-overlay", overlayFile)
}

func measureDisk(builder builder) (bench.Bytes, error) {
	parts := []struct {
		name    string
		path    string
		counted bool
	}{
		{"node_modules", "node_modules", false},
		{"frontend/dist", "frontend/dist", false},
		{"lab folder, with both", ".", true},
		{"binary", builder.binary, true},
		{"Go build cache, with the standard library", builder.cache, true},
	}
	var total bench.Bytes
	for _, part := range parts {
		size, err := diskUse(part.path)
		if err != nil {
			return 0, fmt.Errorf("measure %s: %w", part.name, err)
		}
		fmt.Printf("disk, %s: %s\n", part.name, size)
		if part.counted {
			total += size
		}
	}
	return total, nil
}

func diskUse(root string) (bench.Bytes, error) {
	var total bench.Bytes
	err := filepath.WalkDir(root, func(_ string, entry fs.DirEntry, err error) error {
		if err != nil || !entry.Type().IsRegular() {
			return err
		}
		info, err := entry.Info()
		if err != nil {
			return err
		}
		blocks := (info.Size() + diskBlock - 1) / diskBlock
		total += bench.Bytes(blocks * diskBlock)
		return nil
	})
	return total, err
}

func measureStates(ctx context.Context, binary string) ([]bench.AppState, error) {
	letSleep, err := keepAwake()
	if err != nil {
		return nil, err
	}
	defer letSleep()
	views := []struct {
		name, page string
		limit      bench.Bytes
	}{
		{"empty view", bench.BlankPage, bench.MemoryLimit},
		{"request view", "/?view=request", bench.MemoryLimit},
		{"editor view", "/?view=editor", bench.EditorMemoryLimit},
		{"canvas view", "/?view=canvas", bench.MemoryLimit},
	}
	var states []bench.AppState
	for _, view := range views {
		processes, err := bench.MeasureMemory(ctx, binary, view.page)
		if err != nil {
			return nil, fmt.Errorf("measure the %s: %w", view.name, err)
		}
		state := bench.AppState{Name: view.name, Limit: view.limit, Processes: processes}
		fmt.Printf("memory, %s: %s\n", state.Name, state.Total())
		for _, process := range state.Processes {
			fmt.Printf("  %6d %-40s %s\n", process.PID, strings.TrimSpace(process.Name), process.Footprint)
		}
		states = append(states, state)
	}
	return states, nil
}

func keepAwake() (func(), error) {
	if runtime.GOOS != "darwin" {
		return func() {}, nil
	}
	command := exec.Command("caffeinate", "-d", "-u", "-t", "90", "-w", strconv.Itoa(os.Getpid()))
	if err := command.Start(); err != nil {
		return nil, fmt.Errorf("keep the display awake: %w", err)
	}
	return func() {
		_ = command.Process.Kill()
		_ = command.Wait()
	}, nil
}
