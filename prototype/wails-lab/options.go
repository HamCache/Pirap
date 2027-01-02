package main

import (
	"fmt"

	"github.com/wailsapp/wails/v3/pkg/application"
)

type options struct {
	page     string
	backdrop application.MacBackdrop
	rendered string
}

func parseOptions(getenv func(string) string) (options, error) {
	backdrop, err := parseBackdrop(getenv("LAB_BACKDROP"))
	if err != nil {
		return options{}, err
	}
	page := getenv("LAB_PAGE")
	if page == "" {
		page = "/"
	}
	return options{page: page, backdrop: backdrop, rendered: getenv("LAB_RENDERED")}, nil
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
