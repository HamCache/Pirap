package script

import (
	"errors"
	"time"

	"github.com/dlclark/regexp2/v2"
	"github.com/grafana/sobek"
)

var errInterrupted = errors.New("interrupted")

type sobekVM struct {
	runtime   *sobek.Runtime
	timeLimit time.Duration
}

func newSobekVM(limits Limits) *sobekVM {
	regexp2.DefaultMatchTimeout = limits.Time
	return &sobekVM{runtime: sobek.New(), timeLimit: limits.Time}
}

func (v *sobekVM) evaluate(source string) (string, error) {
	timer := time.AfterFunc(v.timeLimit, func() { v.runtime.Interrupt(errInterrupted) })
	defer timer.Stop()
	value, err := v.runtime.RunString(source)
	if err != nil {
		return "", err
	}
	return value.String(), nil
}
