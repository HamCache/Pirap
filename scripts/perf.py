#!/usr/bin/env python3
from __future__ import annotations

import json
import math
import os
import platform
import statistics
import subprocess
import sys
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
from pathlib import Path

BUDGETS = Path(__file__).resolve().parent / "perf-budgets.json"
JUDGES = ("median", "p95", "worst")


class PerfError(Exception):
    pass


@dataclass(frozen=True)
class Row:
    id: str
    name: str
    unit: str
    budget: float
    judge: str
    samples: int
    median: float | None
    p95: float | None
    worst: float | None
    passed: bool

    @property
    def measured(self):
        return getattr(self, self.judge)


def is_measurement(value):
    return type(value) in (int, float) and math.isfinite(value) and value >= 0


def p95_of(samples):
    return sorted(samples)[math.ceil(len(samples) * 0.95) - 1]


def judged(budget, samples):
    if budget["judge"] not in JUDGES:
        raise PerfError(f"{budget['id']}: judge is one of {', '.join(JUDGES)}")
    shown = {key: budget[key] for key in ("id", "name", "unit", "budget", "judge")}
    if not isinstance(samples, list) or not samples or not all(map(is_measurement, samples)):
        return Row(**shown, samples=0, median=None, p95=None, worst=None, passed=False)
    values = {"median": statistics.median(samples), "p95": p95_of(samples), "worst": max(samples)}
    passed = values[budget["judge"]] <= budget["budget"]
    return Row(**shown, samples=len(samples), **values, passed=passed)


def judge_all(budgets, measured):
    ids = [budget["id"] for budget in budgets]
    if len(set(ids)) != len(ids):
        raise PerfError("a row has two budgets")
    unknown = sorted(set(measured) - set(ids))
    if unknown:
        raise PerfError(f"no budget for {', '.join(unknown)}: add it to {BUDGETS.name}")
    return [judged(budget, measured.get(budget["id"])) for budget in budgets]


def read_measurements(files):
    measured = {}
    for file in files:
        try:
            found = json.loads(Path(file).read_text())
        except (OSError, ValueError):
            continue
        if not isinstance(found, dict):
            continue
        if twice := measured.keys() & found.keys():
            raise PerfError(f"measured twice: {', '.join(sorted(twice))}")
        measured |= found
    return measured


def table(rows):
    def number(value, unit):
        return "-" if value is None else f"{value:.1f} {unit}"

    lines = [("name", "measured", "", "median", "budget", "pass")]
    for row in rows:
        verdict = "not measured" if row.measured is None else "yes" if row.passed else "NO"
        median = number(row.median, row.unit)
        lines.append(
            (row.name, number(row.measured, row.unit), row.judge, median, f"{row.budget:g} {row.unit}", verdict)
        )
    widths = [max(map(len, column)) for column in zip(*lines)]
    return "\n".join("  ".join(cell.ljust(width) for cell, width in zip(line, widths)).rstrip() for line in lines)


def output_of(*command):
    try:
        return subprocess.run(command, capture_output=True, text=True, check=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        return None


def report_of(rows):
    return {
        "at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "commit": output_of("git", "rev-parse", "HEAD"),
        "has_uncommitted_changes": output_of("git", "status", "--porcelain") != "",
        "machine": output_of("sysctl", "-n", "machdep.cpu.brand_string") or platform.processor(),
        "system": platform.platform(),
        "load_average": os.getloadavg(),
        "passed": all(row.passed for row in rows),
        "rows": [asdict(row) for row in rows],
    }


def main(arguments):
    if len(arguments) < 2:
        print("usage: perf.py <report.json> <measurements.json>...", file=sys.stderr)
        return 2
    report_file, *files = arguments
    try:
        rows = judge_all(json.loads(BUDGETS.read_text()), read_measurements(files))
    except PerfError as error:
        print(f"perf: {error}", file=sys.stderr)
        return 1
    report = report_of(rows)
    Path(report_file).write_text(json.dumps(report, indent=2) + "\n")
    print(table(rows))
    print(f"\nperf: {'passed' if report['passed'] else 'FAILED'}, {report_file}")
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
