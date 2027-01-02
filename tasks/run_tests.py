#!/usr/bin/env python3
from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SLOWEST_SHOWN = 8
CORES_FOR_EACH = 3
PASSED = re.compile(r"^test result: ok\. (\d+) passed; 0 failed; (\d+) ignored", re.MULTILINE)


@dataclass(frozen=True)
class Suite:
    package: str
    name: str
    program: str
    folder: str

    @property
    def title(self):
        return f"{self.package}/{self.name}"


@dataclass(frozen=True)
class Ran:
    suite: Suite
    code: int
    output: str
    seconds: float

    @property
    def counts(self):
        found = PASSED.findall(self.output)
        return sum(int(passed) for passed, _ in found), sum(int(ignored) for _, ignored in found)


def suites_in(messages):
    suites = []
    for line in messages.splitlines():
        if not line.startswith("{"):
            continue
        message = json.loads(line)
        if message.get("reason") != "compiler-artifact" or not message["profile"]["test"]:
            continue
        if message["executable"]:
            folder = Path(message["manifest_path"]).parent
            kind = message["target"]["kind"][0]
            name = message["target"]["name"] if kind == "test" else "src"
            suites.append(Suite(folder.name, name, message["executable"], str(folder)))
    return suites


def build(arguments):
    command = ["cargo", "test", *arguments, "--no-run", "--message-format=json-render-diagnostics"]
    built = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, text=True)
    if built.returncode:
        sys.exit(built.returncode)
    return suites_in(built.stdout)


def run(suite):
    started = time.monotonic()
    ran = subprocess.run(
        [suite.program, "--quiet"],
        cwd=suite.folder,
        env={**os.environ, "CARGO_MANIFEST_DIR": suite.folder},
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        errors="replace",
    )
    return Ran(suite, ran.returncode, ran.stdout, time.monotonic() - started)


def in_order(suites, times):
    return sorted(suites, key=lambda suite: -times.get(suite.title, float("inf")))


def run_all(suites, times, at_once):
    with ThreadPoolExecutor(at_once) as pool:
        yield from pool.map(run, in_order(suites, times))


def times_in(file):
    try:
        return json.loads(file.read_text())
    except (OSError, ValueError):
        return {}


def main(arguments):
    started = time.monotonic()
    suites = build(arguments)
    built = time.monotonic()
    times_file = ROOT / os.environ.get("CARGO_TARGET_DIR", "target") / "test-times.json"
    times = times_in(times_file)
    at_once = int(os.environ.get("TESTS_AT_ONCE", max(1, (os.cpu_count() or 1) // CORES_FOR_EACH)))
    done = []
    for ran in run_all(suites, times, at_once):
        done.append(ran)
        if ran.code:
            print(f"{ran.output}\ntests: {ran.suite.title} failed", flush=True)
    times_file.write_text(json.dumps({**times, **{ran.suite.title: ran.seconds for ran in done}}))
    for ran in sorted(done, key=lambda ran: -ran.seconds)[:SLOWEST_SHOWN]:
        print(f"tests: {ran.seconds:6.1f} s  {ran.suite.title}")
    passed, ignored = (sum(numbers) for numbers in zip(*(ran.counts for ran in done)))
    failed = [ran.suite.title for ran in done if ran.code]
    print(
        f"tests: {passed} passed, {ignored} ignored, {len(failed)} of {len(done)} suites failed; "
        f"built in {built - started:.0f} s, ran in {time.monotonic() - built:.0f} s, {at_once} at once"
    )
    if failed:
        sys.exit(f"tests: failed: {', '.join(failed)}")


if __name__ == "__main__":
    main(sys.argv[1:])
