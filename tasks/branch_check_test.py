#!/usr/bin/env python3
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("branch-check.sh")
IDENTITY = {
    "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_CONFIG_NOSYSTEM": "1",
    **{f"GIT_{role}_{field}": "test" for role in ("AUTHOR", "COMMITTER") for field in ("NAME", "EMAIL")},
}


class BranchCheck(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        env = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
        self.env = {**env, **IDENTITY}
        self.git("init", "-q", "-b", "main")
        self.commit("start")
        self.git("switch", "-q", "-c", "feat/whole")
        self.commit("whole")

    def git(self, *command):
        subprocess.run(["git", *command], cwd=self.root, env=self.env, check=True, capture_output=True)

    def commit(self, name):
        (self.root / name).write_text(name)
        self.git("add", name)
        self.git("commit", "-qm", name)

    def part(self, name, start="feat/whole"):
        self.git("switch", "-q", "-c", f"feat/{name}", start)
        self.commit(name)
        self.git("switch", "-q", "feat/whole")

    def merge(self, *command):
        self.git("merge", "-q", "--no-ff", "-m", "merge", *command)

    def problem(self, branch="feat/whole"):
        command = ["bash", SCRIPT, branch, "main"]
        ran = subprocess.run(command, cwd=self.root, env=self.env, capture_output=True, text=True)
        self.assertEqual(ran.returncode == 0, not ran.stderr)
        return ran.stderr

    def test_a_straight_line_passes(self):
        self.assertEqual(self.problem(), "")

    def test_parts_that_were_rebased_before_their_merge_pass(self):
        for name in ("one", "two"):
            self.part(name)
            self.merge(f"feat/{name}")
        self.assertEqual(self.problem(), "")

    def test_a_part_that_was_not_rebased_fails(self):
        self.part("one")
        self.part("two")
        self.merge("feat/one")
        self.merge("feat/two")
        self.assertIn("rebase the part", self.problem())

    def test_a_merge_of_main_fails(self):
        self.git("switch", "-q", "main")
        self.commit("newer")
        self.git("switch", "-q", "feat/whole")
        self.assertIn("rebase feat/whole onto main", self.problem())
        self.merge("main")
        self.assertIn("rebase the part", self.problem())

    def test_a_merge_of_two_parts_at_once_fails(self):
        self.part("one")
        self.part("two")
        self.merge("feat/one", "feat/two")
        self.assertIn("rebase the part", self.problem())

    def test_a_merge_that_changes_a_file_fails(self):
        self.part("one")
        self.merge("--no-commit", "feat/one")
        self.commit("slipped-in")
        self.assertIn("holds changes of its own", self.problem())

    def test_a_branch_without_a_type_fails(self):
        self.assertIn("name the branch", self.problem("whole"))


if __name__ == "__main__":
    unittest.main()
