#!/usr/bin/env python3
from __future__ import annotations

import json
import os
import re
import subprocess
import sys

DOCUMENTS = re.compile(r"^(docs/|\.hamcache/|[^/]+\.md$|\.github/FUNDING\.yml$)")
RUST_JOBS = {"quick", "app", "core"}
CACHE_KEY_FILES = [".github/workflows/ci.yml", "*Cargo.toml", "Cargo.lock", "rust-toolchain.toml"]
OWN_VERSION = re.compile(r'^[+-]version = "[^"]*"$')


def git(*arguments):
    return subprocess.run(
        ["git", *arguments], check=True, capture_output=True, text=True
    ).stdout


def github(path):
    answer = subprocess.run(
        ["gh", "api", f"repos/{os.environ['GITHUB_REPOSITORY']}/actions/{path}"],
        check=True,
        capture_output=True,
        text=True,
    )
    return json.loads(answer.stdout)


def only_documents_changed():
    changed = git("diff", "--no-renames", "--name-only", "-z", "HEAD^1", "HEAD")
    names = [name for name in changed.split("\0") if name]
    return bool(names) and all(DOCUMENTS.match(name) for name in names)


def needs_a_new_cache():
    changed = git("diff", "-U0", "HEAD^1", "HEAD", "--", *CACHE_KEY_FILES)
    lines = [line for line in changed.splitlines() if re.match(r"[+-](?![+-]{2} )", line)]
    return any(not OWN_VERSION.match(line) for line in lines)


def part_with_the_same_files():
    parents = git("log", "-1", "--format=%P").split()
    if len(parents) != 2:
        return None
    line, part = parents
    has_the_line = git("merge-base", line, part).strip() == line
    has_the_same_files = git("rev-parse", "HEAD^{tree}") == git("rev-parse", f"{part}^{{tree}}")
    return part if has_the_line and has_the_same_files else None


def passed_runs(commit, event):
    found = github(f"workflows/ci.yml/runs?head_sha={commit}&event={event}&status=success")
    here = os.environ["GITHUB_REPOSITORY"]
    return [
        run["id"]
        for run in found["workflow_runs"]
        if run["head_repository"]["full_name"] == here
    ]


def passed_in_full(run):
    jobs = github(f"runs/{run}/jobs?per_page=100")["jobs"]
    return RUST_JOBS <= {job["name"] for job in jobs if job["conclusion"] == "success"}


def reason_to_skip(event):
    if event == "pull_request":
        return "only documents changed" if only_documents_changed() else None
    if event != "push" or needs_a_new_cache():
        return None
    part = part_with_the_same_files()
    if part and any(passed_in_full(run) for run in passed_runs(part, "pull_request")):
        return f"the pull request passed with the same files at {part}"
    if only_documents_changed() and passed_runs(git("rev-parse", "HEAD^1").strip(), "push"):
        return "only documents changed since a commit of main that passed"
    return None


def main():
    try:
        reason = reason_to_skip(os.environ["GITHUB_EVENT_NAME"])
    except (subprocess.SubprocessError, OSError, ValueError, KeyError, TypeError) as error:
        print(f"ci-scope: cannot tell, so everything runs: {error}", file=sys.stderr)
        reason = None
    print(f"ci-scope: {reason or 'everything runs'}", file=sys.stderr)
    print(f"code={'false' if reason else 'true'}")


if __name__ == "__main__":
    main()
