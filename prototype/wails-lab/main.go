package main

import (
	"fmt"
	"log/slog"
	"os"

	"github.com/wailsapp/wails/v3/pkg/application"

	"hamcache.work/pirap-lab/frontend"
)

func main() {
	if err := run(); err != nil {
		slog.Error("lab stopped", "error", err)
		os.Exit(1)
	}
}

func run() error {
	options, err := parseOptions(os.Getenv)
	if err != nil {
		return fmt.Errorf("read options: %w", err)
	}
	app := application.New(application.Options{
		Name:   "Pirap Lab",
		Assets: application.AssetOptions{Handler: application.AssetFileServerFS(frontend.Assets)},
		Mac:    application.MacOptions{ApplicationShouldTerminateAfterLastWindowClosed: true},
	})
	app.Event.On("lab:rendered", func(event *application.CustomEvent) {
		slog.Info("rendered", "view", event.Data)
		if options.rendered == "" {
			return
		}
		if err := os.WriteFile(options.rendered, fmt.Append(nil, event.Data), 0o600); err != nil {
			slog.Error("report the drawn view", "error", err)
		}
	})
	app.Window.NewWithOptions(application.WebviewWindowOptions{
		Title:          "Pirap Lab",
		Width:          1280,
		Height:         800,
		MinWidth:       1024,
		MinHeight:      640,
		URL:            options.page,
		BackgroundType: application.BackgroundTypeTranslucent,
		Mac: application.MacWindow{
			Backdrop:                options.backdrop,
			TitleBar:                application.MacTitleBarHiddenInset,
			InvisibleTitleBarHeight: 52,
		},
		Windows: application.WindowsWindow{BackdropType: application.Mica},
	})
	return app.Run()
}
