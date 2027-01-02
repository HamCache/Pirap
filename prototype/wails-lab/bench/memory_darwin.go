package bench

/*
#include <libproc.h>
#include <signal.h>
#include <spawn.h>
#include <stdlib.h>
#include <sys/resource.h>

extern char **environ;
int responsibility_spawnattrs_setdisclaim(posix_spawnattr_t *attributes, int disclaim);
pid_t responsibility_get_pid_responsible_for_pid(pid_t pid);

static int spawnOnItsOwn(char *path, pid_t *pid) {
	posix_spawnattr_t attributes;
	int failure = posix_spawnattr_init(&attributes);
	if (failure != 0) return failure;
	failure = responsibility_spawnattrs_setdisclaim(&attributes, 1);
	if (failure == 0) {
		char *arguments[] = {path, NULL};
		failure = posix_spawn(pid, path, NULL, &attributes, arguments, environ);
	}
	posix_spawnattr_destroy(&attributes);
	return failure;
}

static int readFootprint(pid_t pid, uint64_t *footprint) {
	struct rusage_info_v4 usage;
	int failure = proc_pid_rusage(pid, RUSAGE_INFO_V4, (rusage_info_t *)&usage);
	*footprint = usage.ri_phys_footprint;
	return failure;
}
*/
import "C"

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"time"
	"unsafe"
)

const (
	pageProcess       = "com.apple.WebKit.WebContent"
	defaultStartLimit = 15 * time.Second
	settleTime        = 5 * time.Second
	stopLimit         = 3 * time.Second
	pollTime          = 100 * time.Millisecond
	processesLimit    = 16384
	nameLimit         = 64
)

var startLimit = defaultStartLimit

func init() {
	measureMemory = measureAppMemory
}

func measureAppMemory(ctx context.Context, binary, page string) (processes []Process, err error) {
	folder, err := os.MkdirTemp("", "pirap-bench-view-")
	if err != nil {
		return nil, fmt.Errorf("make a temporary folder: %w", err)
	}
	defer func() { err = errors.Join(err, os.RemoveAll(folder)) }()
	rendered := filepath.Join(folder, "rendered")

	app, err := startOnItsOwn(binary, page, rendered)
	if err != nil {
		return nil, err
	}
	defer func() { err = errors.Join(err, stop(app)) }()

	ready := func() (bool, error) { return fileExists(rendered) }
	if page == BlankPage {
		ready = func() (bool, error) {
			processes, err := processesOf(app.Pid)
			return hasPage(processes), err
		}
	}
	if err := waitUntil(ctx, ready); err != nil {
		return nil, fmt.Errorf("open %s: %w", page, err)
	}
	if err := sleep(ctx, settleTime); err != nil {
		return nil, err
	}
	processes, err = processesOf(app.Pid)
	if err != nil {
		return nil, err
	}
	if !hasPage(processes) {
		return nil, fmt.Errorf("the lab closed %s before its memory was read", page)
	}
	return processes, nil
}

// startOnItsOwn makes the app responsible for itself, as it is when the user opens it. WebKit's processes are
// children of launchd, and macOS names the app as their responsible process only then: otherwise it names the terminal.
func startOnItsOwn(binary, page, rendered string) (*os.Process, error) {
	for name, value := range map[string]string{"LAB_PAGE": page, "LAB_RENDERED": rendered} {
		if err := os.Setenv(name, value); err != nil {
			return nil, fmt.Errorf("set %s: %w", name, err)
		}
	}
	path := C.CString(binary)
	defer C.free(unsafe.Pointer(path))
	var pid C.pid_t
	if failure := C.spawnOnItsOwn(path, &pid); failure != 0 {
		return nil, fmt.Errorf("start %s: %w", binary, syscall.Errno(failure))
	}
	return os.FindProcess(int(pid))
}

func stop(app *os.Process) error {
	kill := time.AfterFunc(stopLimit, func() { _ = app.Kill() })
	defer kill.Stop()
	if err := app.Signal(syscall.SIGTERM); err != nil && !errors.Is(err, os.ErrProcessDone) {
		return fmt.Errorf("stop the lab: %w", err)
	}
	if _, err := app.Wait(); err != nil {
		return fmt.Errorf("wait for the lab to stop: %w", err)
	}
	return nil
}

func waitUntil(ctx context.Context, ready func() (bool, error)) error {
	ctx, cancel := context.WithTimeout(ctx, startLimit)
	defer cancel()
	for {
		done, err := ready()
		if done || err != nil {
			return err
		}
		if err := sleep(ctx, pollTime); err != nil {
			return fmt.Errorf("the view was not drawn: %w", err)
		}
	}
}

func fileExists(path string) (bool, error) {
	_, err := os.Stat(path)
	if errors.Is(err, os.ErrNotExist) {
		return false, nil
	}
	return err == nil, err
}

func hasPage(processes []Process) bool {
	for _, process := range processes {
		if strings.HasPrefix(process.Name, pageProcess) {
			return true
		}
	}
	return false
}

func processesOf(app int) ([]Process, error) {
	pids := make([]C.pid_t, processesLimit)
	count, err := C.proc_listallpids(unsafe.Pointer(&pids[0]), C.int(len(pids)*C.sizeof_pid_t))
	if count <= 0 {
		return nil, fmt.Errorf("list the processes: %w", err)
	}
	var processes []Process
	for _, pid := range pids[:count] {
		if int(C.responsibility_get_pid_responsible_for_pid(pid)) != app {
			continue
		}
		var footprint C.uint64_t
		if C.readFootprint(pid, &footprint) != 0 {
			continue
		}
		name := make([]C.char, nameLimit)
		C.proc_name(C.int(pid), unsafe.Pointer(&name[0]), nameLimit)
		processes = append(processes, Process{PID: int(pid), Name: C.GoString(&name[0]), Footprint: Bytes(footprint)})
	}
	return processes, nil
}

func sleep(ctx context.Context, length time.Duration) error {
	select {
	case <-time.After(length):
		return nil
	case <-ctx.Done():
		return ctx.Err()
	}
}
