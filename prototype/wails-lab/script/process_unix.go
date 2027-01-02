//go:build darwin || linux

package script

import (
	"errors"
	"fmt"
	"os"
	"os/exec"
	"runtime"
	"sync"
	"syscall"

	"github.com/ebitengine/purego"
)

type process struct {
	command *exec.Cmd
}

func startProcess(command *exec.Cmd, _ int64) (*process, error) {
	command.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	if err := command.Start(); err != nil {
		return nil, err
	}
	return &process{command}, nil
}

func (p *process) kill() error {
	err := syscall.Kill(-p.command.Process.Pid, syscall.SIGKILL)
	groupHasEnded := errors.Is(err, syscall.ESRCH) || errors.Is(err, syscall.EPERM)
	if err != nil && !groupHasEnded {
		return fmt.Errorf("kill script process group: %w", err)
	}
	return nil
}

func (p *process) memory() (int64, error) {
	if runtime.GOOS == "darwin" {
		return darwinMemory(p.command.Process.Pid)
	}
	return linuxMemory(p.command.Process.Pid)
}

func (p *process) peakMemory() int64 {
	usage, ok := p.command.ProcessState.SysUsage().(*syscall.Rusage)
	if !ok {
		return 0
	}
	if runtime.GOOS == "darwin" {
		return int64(usage.Maxrss)
	}
	return int64(usage.Maxrss) * 1024
}

func (p *process) close() {}

func linuxMemory(pid int) (int64, error) {
	status, err := os.ReadFile(fmt.Sprintf("/proc/%d/statm", pid))
	if err != nil {
		return 0, err
	}
	var size, resident int64
	if _, err := fmt.Sscan(string(status), &size, &resident); err != nil {
		return 0, fmt.Errorf("parse statm: %w", err)
	}
	return resident * int64(os.Getpagesize()), nil
}

type darwinUsage struct {
	UUID                 [16]byte
	UserTime             uint64
	SystemTime           uint64
	PackageIdleWakeups   uint64
	InterruptWakeups     uint64
	PageIns              uint64
	WiredSize            uint64
	ResidentSize         uint64
	PhysicalFootprint    uint64
	ProcessStartAbsolute uint64
	ProcessExitAbsolute  uint64
}

const darwinUsageVersion = 0

var loadDarwinUsage = sync.OnceValues(func() (func(pid, version int32, usage *darwinUsage) int32, error) {
	library, err := purego.Dlopen("/usr/lib/libSystem.B.dylib", purego.RTLD_LAZY)
	if err != nil {
		return nil, err
	}
	var usage func(pid, version int32, usage *darwinUsage) int32
	purego.RegisterLibFunc(&usage, library, "proc_pid_rusage")
	return usage, nil
})

func darwinMemory(pid int) (int64, error) {
	readUsage, err := loadDarwinUsage()
	if err != nil {
		return 0, err
	}
	var usage darwinUsage
	if status := readUsage(int32(pid), darwinUsageVersion, &usage); status != 0 {
		return 0, fmt.Errorf("proc_pid_rusage of %d returned %d", pid, status)
	}
	return int64(max(usage.ResidentSize, usage.PhysicalFootprint)), nil
}
