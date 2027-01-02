package script

import (
	"errors"
	"fmt"
	"os/exec"
	"unsafe"

	"golang.org/x/sys/windows"
)

type process struct {
	command *exec.Cmd
	job     windows.Handle
}

func startProcess(command *exec.Cmd, memoryLimit int64) (*process, error) {
	job, err := windows.CreateJobObject(nil, nil)
	if err != nil {
		return nil, fmt.Errorf("create job: %w", err)
	}
	child := &process{command, job}
	if err := child.limit(memoryLimit); err != nil {
		child.close()
		return nil, err
	}
	if err := command.Start(); err != nil {
		child.close()
		return nil, err
	}
	if err := child.joinJob(); err != nil {
		err = errors.Join(err, command.Process.Kill())
		_ = command.Wait()
		child.close()
		return nil, err
	}
	return child, nil
}

func (p *process) limit(memoryLimit int64) error {
	limits := windows.JOBOBJECT_EXTENDED_LIMIT_INFORMATION{
		BasicLimitInformation: windows.JOBOBJECT_BASIC_LIMIT_INFORMATION{
			LimitFlags: windows.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | windows.JOB_OBJECT_LIMIT_PROCESS_MEMORY,
		},
		ProcessMemoryLimit: uintptr(2 * memoryLimit),
	}
	_, err := windows.SetInformationJobObject(p.job, windows.JobObjectExtendedLimitInformation, uintptr(unsafe.Pointer(&limits)), uint32(unsafe.Sizeof(limits)))
	if err != nil {
		return fmt.Errorf("limit job: %w", err)
	}
	return nil
}

func (p *process) joinJob() error {
	handle, err := windows.OpenProcess(windows.PROCESS_SET_QUOTA|windows.PROCESS_TERMINATE, false, uint32(p.command.Process.Pid))
	if err != nil {
		return fmt.Errorf("open script process: %w", err)
	}
	defer windows.CloseHandle(handle)
	if err := windows.AssignProcessToJobObject(p.job, handle); err != nil {
		return fmt.Errorf("put script process in job: %w", err)
	}
	return nil
}

func (p *process) kill() error {
	if err := windows.TerminateJobObject(p.job, 1); err != nil {
		return fmt.Errorf("end job: %w", err)
	}
	return nil
}

func (p *process) memory() (int64, error) {
	var limits windows.JOBOBJECT_EXTENDED_LIMIT_INFORMATION
	err := windows.QueryInformationJobObject(p.job, windows.JobObjectExtendedLimitInformation, uintptr(unsafe.Pointer(&limits)), uint32(unsafe.Sizeof(limits)), nil)
	if err != nil {
		return 0, fmt.Errorf("query job: %w", err)
	}
	return int64(limits.PeakProcessMemoryUsed), nil
}

func (p *process) peakMemory() int64 {
	peak, err := p.memory()
	if err != nil {
		return 0
	}
	return peak
}

func (p *process) close() { _ = windows.CloseHandle(p.job) }
