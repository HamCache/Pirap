#!/usr/bin/env python3
import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path

import perf
from perf import PerfError, judge_all, judged


def budget(row="open", limit=10, judge="worst"):
    return {"id": row, "name": row, "unit": "ms", "budget": limit, "judge": judge, "from": "T18"}


class Judging(unittest.TestCase):
    def test_the_named_number_is_held_against_the_budget(self):
        samples = [1.0] * 95 + [50.0] * 5
        for judge, passed in [("median", True), ("p95", True), ("worst", False)]:
            with self.subTest(judge):
                self.assertEqual(judged(budget(judge=judge), samples).passed, passed)
        self.assertFalse(judged(budget(judge="p95"), [1.0] * 94 + [50.0] * 6).passed)

    def test_exactly_the_budget_passes(self):
        self.assertTrue(judged(budget(), [10]).passed)
        self.assertFalse(judged(budget(), [10.01]).passed)

    def test_what_is_not_a_measurement_fails(self):
        for samples in (None, [], [float("nan")], [float("inf")], [-1.0], [None], ["1"], [True], 5, {}):
            with self.subTest(samples=samples):
                row = judged(budget(), samples)
                self.assertFalse(row.passed)
                self.assertIsNone(row.measured)

    def test_a_row_without_a_budget_or_with_two_is_an_error(self):
        with self.assertRaises(PerfError):
            judge_all([budget()], {"open": [1], "close": [1]})
        with self.assertRaises(PerfError):
            judge_all([budget(), budget()], {})
        with self.assertRaises(PerfError):
            judged(budget(judge="average"), [1])


class Report(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.budgets = json.loads(perf.BUDGETS.read_text())

    def run_with(self, *measured):
        files = []
        for number, text in enumerate(measured):
            file = self.folder / f"{number}.json"
            file.write_text(text)
            files.append(str(file))
        report = self.folder / "report.json"
        printed = io.StringIO()
        with contextlib.redirect_stdout(printed), contextlib.redirect_stderr(printed):
            code = perf.main([str(report), *files, str(self.folder / "missing.json")])
        return code, printed.getvalue(), report

    def test_every_row_must_be_measured(self):
        whole = {row["id"]: [0.5] for row in self.budgets}
        code, printed, report = self.run_with(json.dumps(whole))
        self.assertEqual((code, json.loads(report.read_text())["passed"]), (0, True), printed)
        for missing in whole:
            with self.subTest(missing):
                part = {row: samples for row, samples in whole.items() if row != missing}
                code, printed, report = self.run_with(json.dumps(part))
                self.assertEqual((code, json.loads(report.read_text())["passed"]), (1, False))
                self.assertIn("not measured", printed)

    def test_one_slow_row_fails(self):
        whole = {row["id"]: [0.5] for row in self.budgets}
        whole["save_with_secret"] = [1.0, 50.1]
        code, printed, _ = self.run_with(json.dumps(whole))
        self.assertEqual(code, 1)
        self.assertIn("NO", printed)

    def test_text_that_is_not_json_counts_as_not_measured(self):
        code, printed, _ = self.run_with("Pirap has no window yet", "")
        self.assertEqual(code, 1)
        self.assertEqual(printed.count("not measured"), len(self.budgets))

    def test_a_row_measured_by_two_programs_is_an_error(self):
        code, printed, _ = self.run_with('{"git_graph": [1]}', '{"git_graph": [2]}')
        self.assertEqual(code, 1)
        self.assertIn("measured twice", printed)


if __name__ == "__main__":
    unittest.main()
