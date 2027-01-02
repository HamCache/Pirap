#!/usr/bin/env python3
import contextlib
import io
import json
import tempfile
import threading
import unittest
from pathlib import Path
from unittest import mock

import run_tests
from run_tests import Suite, in_order, run, run_all, suites_in


def artifact(name, kind="test", is_test=True, executable="/t/program"):
    return json.dumps(
        {
            "reason": "compiler-artifact",
            "manifest_path": "/repo/packages/net/Cargo.toml",
            "target": {"name": name, "kind": [kind]},
            "profile": {"test": is_test},
            "executable": executable,
        }
    )


def program(folder, name, script):
    file = Path(folder, name)
    file.write_text(f"#!/bin/sh\n{script}\n")
    file.chmod(0o755)
    return Suite("net", name, str(file), str(folder))


class Running(unittest.TestCase):
    def test_every_program_with_tests_is_found_and_nothing_else(self):
        messages = [
            "text of a build",
            artifact("auth"),
            artifact("pirap_net", kind="lib"),
            artifact("pirap_net", kind="lib", is_test=False, executable=None),
            artifact("helper", kind="bin", is_test=False),
            json.dumps({"reason": "build-finished", "success": True}),
        ]
        titles = [suite.title for suite in suites_in("\n".join(messages))]
        self.assertEqual(titles, ["net/auth", "net/src"])

    def test_the_slowest_comes_first_and_an_unknown_one_before_it(self):
        suites = [Suite("net", name, "", "") for name in ("fast", "slow", "new")]
        times = {"net/fast": 1, "net/slow": 9}
        self.assertEqual([suite.name for suite in in_order(suites, times)], ["new", "slow", "fast"])

    def test_a_program_runs_in_its_package_and_its_result_is_read(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = str(Path(folder).resolve())
            line = "test result: ok. 3 passed; 0 failed; 1 ignored; 0 measured"
            good = run(program(folder, "good", f'pwd; echo "$CARGO_MANIFEST_DIR"; echo "{line}"'))
            bad = run(program(folder, "bad", "echo why >&2; exit 101"))
        self.assertEqual(good.output.splitlines()[:2], [folder, folder])
        self.assertEqual((good.code, good.counts), (0, (3, 1)))
        self.assertEqual((bad.code, bad.output), (101, "why\n"))

    def test_suites_run_side_by_side(self):
        both = threading.Barrier(2, timeout=10)

        def fake(suite):
            both.wait()
            return suite.name

        suites = [Suite("net", name, "", "") for name in ("a", "b")]
        with mock.patch.object(run_tests, "run", fake):
            self.assertEqual(list(run_all(suites, {}, 2)), ["a", "b"])

    def test_a_failed_suite_fails_the_run_and_the_others_still_run(self):
        line = "test result: ok. 2 passed; 0 failed; 0 ignored"
        with tempfile.TemporaryDirectory() as folder:
            suites = [
                program(folder, "bad", "echo why; exit 101"),
                program(folder, "good", f"echo '{line}'"),
            ]
            said = io.StringIO()
            with mock.patch.object(run_tests, "build", lambda _: suites), mock.patch.dict(
                "os.environ", {"CARGO_TARGET_DIR": folder}
            ), contextlib.redirect_stdout(said), self.assertRaises(SystemExit) as stopped:
                run_tests.main([])
        self.assertEqual(stopped.exception.code, "tests: failed: net/bad")
        self.assertIn("why\n", said.getvalue())
        self.assertIn("2 passed, 0 ignored, 1 of 2 suites failed", said.getvalue())


if __name__ == "__main__":
    unittest.main()
