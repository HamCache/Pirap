#!/usr/bin/env python3
import contextlib
import io
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import ci_scope

ROOT = Path(__file__).resolve().parent.parent
IN_FULL = {"quick": "success", "app": "success", "core": "success"}
WITHOUT_RUST = {"docs": "success", "matrix.part": "skipped"}
LOCK = '[[package]]\nname = "serde"\nversion = "{}"\nchecksum = "{}"\n[[package]]\nname = "pirap"\nversion = "{}"\n'


class Repository(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(folder.name)
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.name", "Test")
        self.git("config", "user.email", "test@example.com")
        self.runs = []
        self.home = {"full_name": "owner/app"}
        self.commit("src/lib.rs", "one")
        self.commit("Cargo.lock", LOCK.format("1.0.0", "a", "0.1.0"))

    def git(self, *arguments):
        command = ["git", "-c", "commit.gpgsign=false", *arguments]
        return subprocess.run(command, check=True, capture_output=True, text=True).stdout.strip()

    def commit(self, name, text):
        Path(name).parent.mkdir(parents=True, exist_ok=True)
        Path(name).write_text(text)
        self.git("add", "-A")
        self.git("commit", "-q", "-m", name)
        return self.git("rev-parse", "HEAD")

    def part(self, *files):
        self.git("switch", "-q", "-c", "part")
        for name, text in files:
            self.commit(name, text)
        head = self.git("rev-parse", "HEAD")
        self.git("switch", "-q", "main")
        return head

    def merge(self):
        self.git("merge", "-q", "--no-ff", "-m", "merge", "part")

    def passed(self, commit, event, jobs):
        self.runs.append((commit, event, jobs))

    def answer(self, path):
        if asked := re.fullmatch(r"runs/(\d+)/jobs\?per_page=100", path):
            jobs = self.runs[int(asked[1])][2]
            return {"jobs": [{"name": name, "conclusion": end} for name, end in jobs.items()]}
        asked = re.fullmatch(
            r"workflows/ci\.yml/runs\?head_sha=(\w+)&event=(\w+)&status=success", path
        )
        found = [
            {"id": number, "head_repository": self.home}
            for number, run in enumerate(self.runs)
            if run[:2] == (asked[1], asked[2])
        ]
        return {"workflow_runs": found}

    def code(self, event="push", github=None):
        out = io.StringIO()
        with (
            mock.patch.object(ci_scope, "github", github or self.answer),
            mock.patch.dict(
                os.environ, {"GITHUB_EVENT_NAME": event, "GITHUB_REPOSITORY": "owner/app"}
            ),
            contextlib.redirect_stdout(out),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            ci_scope.main()
        return out.getvalue().strip()


class AfterAMerge(Repository):
    def test_files_that_passed_in_the_pull_request_are_not_tested_again(self):
        self.passed(self.part(("src/lib.rs", "two")), "pull_request", IN_FULL)
        self.merge()
        self.assertEqual(self.code(), "code=false")

    def test_a_pull_request_that_did_not_pass_counts_for_nothing(self):
        self.part(("src/lib.rs", "two"))
        self.merge()
        self.assertEqual(self.code(), "code=true")

    def test_each_rust_job_must_have_run_in_the_pull_request(self):
        head = self.part(("src/lib.rs", "two"))
        self.merge()
        for job in IN_FULL:
            self.runs = [(head, "pull_request", IN_FULL | {job: "skipped"})]
            self.assertEqual(self.code(), "code=true", job)

    def test_a_pull_request_from_a_fork_is_tested_again(self):
        self.passed(self.part(("src/lib.rs", "two")), "pull_request", IN_FULL)
        self.merge()
        for home in [{"full_name": "stranger/app"}, None]:
            self.home = home
            self.assertEqual(self.code(), "code=true", home)

    def test_a_branch_behind_main_is_tested_again(self):
        self.passed(self.part(("src/lib.rs", "two")), "pull_request", IN_FULL)
        self.commit("src/other.rs", "other")
        self.merge()
        self.assertEqual(self.code(), "code=true")

    def test_a_branch_behind_main_with_the_same_files_is_tested_again(self):
        self.passed(self.part(("src/lib.rs", "two")), "pull_request", IN_FULL)
        self.commit("src/lib.rs", "between")
        self.commit("src/lib.rs", "two")
        self.merge()
        self.assertEqual(self.git("diff", "HEAD^2", "HEAD"), "")
        self.assertEqual(self.code(), "code=true")

    def test_a_merge_with_changes_of_its_own_is_tested_again(self):
        self.passed(self.part(("src/lib.rs", "two")), "pull_request", IN_FULL)
        self.merge()
        Path("src/lib.rs").write_text("three")
        self.git("commit", "-q", "-a", "--amend", "--no-edit")
        self.assertEqual(self.code(), "code=true")

    def test_a_push_without_a_merge_is_tested(self):
        head = self.commit("src/lib.rs", "two")
        self.passed(head, "pull_request", IN_FULL)
        self.assertEqual(self.code(), "code=true")

    def test_a_new_dependency_runs_to_fill_the_cache(self):
        head = self.part(("Cargo.lock", LOCK.format("1.0.1", "b", "0.1.0")))
        self.passed(head, "pull_request", IN_FULL)
        self.merge()
        self.assertEqual(self.code(), "code=true")

    def test_a_change_of_the_workflow_runs_everything(self):
        head = self.part((".github/workflows/ci.yml", "jobs:"))
        self.passed(head, "pull_request", IN_FULL)
        self.merge()
        self.assertEqual(self.code(), "code=true")

    def test_a_new_version_of_the_app_needs_no_new_cache(self):
        head = self.part(("Cargo.lock", LOCK.format("1.0.0", "a", "0.1.1")))
        self.passed(head, "pull_request", IN_FULL)
        self.merge()
        self.assertEqual(self.code(), "code=false")


class Documents(Repository):
    def test_documents_on_a_green_main_are_not_tested(self):
        before = self.git("rev-parse", "HEAD")
        self.passed(self.part(("docs/a.md", "a")), "pull_request", WITHOUT_RUST)
        self.passed(before, "push", WITHOUT_RUST)
        self.merge()
        self.assertEqual(self.code(), "code=false")

    def test_documents_on_a_main_that_did_not_pass_are_tested(self):
        self.passed(self.part(("docs/a.md", "a")), "pull_request", WITHOUT_RUST)
        self.merge()
        self.assertEqual(self.code(), "code=true")

    def test_code_beside_documents_is_tested(self):
        before = self.git("rev-parse", "HEAD")
        self.part(("docs/a.md", "a"), ("src/lib.rs", "two"))
        self.passed(before, "push", IN_FULL)
        self.merge()
        self.assertEqual(self.code(), "code=true")
        self.assertEqual(self.code("pull_request"), "code=true")

    def test_a_pull_request_with_documents_alone_is_not_tested(self):
        self.part(("docs/a.md", "a"), ("README.md", "b"), (".hamcache/c", "c"))
        self.merge()
        self.assertEqual(self.code("pull_request"), "code=false")

    def test_a_pull_request_without_changes_is_tested(self):
        self.git("switch", "-q", "-c", "part")
        self.git("commit", "-q", "--allow-empty", "-m", "start CI again")
        self.git("switch", "-q", "main")
        self.merge()
        self.assertEqual(self.code("pull_request"), "code=true")

    def test_code_that_moves_into_the_documents_is_tested(self):
        self.git("switch", "-q", "-c", "part")
        Path("docs").mkdir()
        self.git("mv", "src/lib.rs", "docs/lib.rs")
        self.git("commit", "-q", "-m", "move")
        self.git("switch", "-q", "main")
        self.merge()
        self.assertEqual(self.code("pull_request"), "code=true")


class WhenNothingIsKnown(Repository):
    def test_everything_runs_when_github_does_not_answer(self):
        self.part(("src/lib.rs", "two"))
        self.merge()

        def refused(path):
            raise subprocess.CalledProcessError(1, ["gh", "api", path])

        self.assertEqual(self.code(github=refused), "code=true")
        self.assertEqual(self.code(github=lambda path: {}), "code=true")
        missing = mock.Mock(side_effect=FileNotFoundError("gh"))
        self.assertEqual(self.code(github=missing), "code=true")

    def test_everything_runs_for_another_event(self):
        self.passed(self.part(("src/lib.rs", "two")), "pull_request", IN_FULL)
        self.merge()
        self.assertEqual(self.code("workflow_dispatch"), "code=true")


class Workflow(unittest.TestCase):
    def test_the_rust_jobs_are_those_of_the_workflow(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        self.assertEqual(set(re.findall(r"- part: (\w+)", workflow)), ci_scope.RUST_JOBS)


if __name__ == "__main__":
    unittest.main()
