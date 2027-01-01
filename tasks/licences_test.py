#!/usr/bin/env python3
import json
import re
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import licences
from licences import LicenceError, Notice, Package, licence_choices, with_every_declared_text


def package(licence, notices=(), authors=""):
    return Package("sample", "1.0.0", licence, authors, "https://example.test", tuple(notices))


def added_texts(licence, notices=(), authors=""):
    complete = with_every_declared_text(package(licence, notices, authors))
    return [notice.path for notice in complete.notices[len(notices) :]]


class LicenceExpressions(unittest.TestCase):
    def test_reads_or_and_with_brackets_and_the_old_slash(self):
        cases = {
            "MIT/Apache-2.0": [{"MIT"}, {"Apache-2.0"}],
            "(MIT OR Apache-2.0) AND Unicode-3.0": [{"MIT", "Unicode-3.0"}, {"Apache-2.0", "Unicode-3.0"}],
            "MIT OR ISC AND Zlib": [{"MIT"}, {"ISC", "Zlib"}],
            "Apache-2.0 WITH LLVM-exception OR MIT": [{"Apache-2.0", "LLVM-exception"}, {"MIT"}],
        }
        for expression, choices in cases.items():
            with self.subTest(expression):
                self.assertEqual(licence_choices(expression), choices)

    def test_refuses_an_expression_it_cannot_read(self):
        for expression in ("", "MIT OR", "(MIT", "MIT Apache-2.0", "OR MIT", "MIT)"):
            with self.subTest(expression), self.assertRaises(LicenceError):
                licence_choices(expression)


class DeclaredTexts(unittest.TestCase):
    def test_a_shipped_text_is_enough(self):
        shipped = Notice("LICENSE", licences.STANDARD["MIT"].replace("<year> <copyright holders>", "2020 Someone"))
        self.assertEqual(added_texts("MIT OR Apache-2.0", [shipped]), [])

    def test_a_package_without_a_file_gets_the_standard_text_with_its_authors(self):
        complete = with_every_declared_text(package("MIT", authors="Someone"))
        self.assertIn("Copyright (c) Someone\n", complete.notices[0].text)
        self.assertNotIn("<", complete.notices[0].text)

    def test_a_choice_that_needs_no_copyright_line_comes_first(self):
        self.assertEqual(added_texts("MIT OR Apache-2.0"), ["standard text of Apache-2.0"])

    def test_the_licence_of_bundled_icons_does_not_stand_for_the_package(self):
        icons = Notice("LICENSE-ICONS", licences.STANDARD["ISC"])
        self.assertEqual(added_texts("Apache-2.0", [icons]), ["standard text of Apache-2.0"])

    def test_a_file_that_only_points_to_a_text_does_not_stand_for_it(self):
        self.assertEqual(added_texts("MIT", [Notice("LICENSE", "../../LICENSE-MIT")]), ["standard text of MIT"])

    def test_every_licence_joined_by_and_is_needed(self):
        shipped = Notice("LICENSE-MIT", licences.STANDARD["MIT"])
        self.assertEqual(added_texts("MIT AND Unicode-3.0", [shipped]), ["standard text of Unicode-3.0"])

    def test_a_package_without_a_usable_licence_fails(self):
        shipped = Notice("LICENSE", "Any text")
        for licence in ("", "GPL-3.0-only", "MIT AND GPL-3.0-only"):
            with self.subTest(licence), self.assertRaisesRegex(LicenceError, "sample 1.0.0 has no usable licence"):
                with_every_declared_text(package(licence, [shipped]))

    def test_every_licence_that_deny_allows_has_a_text(self):
        deny = (licences.ROOT / "deny.toml").read_text(encoding="utf-8")
        allowed = re.findall(r'"([^"]+)"', re.search(r"^allow = \[(.*?)\]", deny, re.DOTALL | re.MULTILINE).group(1))
        self.assertIn("MIT", allowed)
        for licence in allowed:
            with self.subTest(licence):
                self.assertLessEqual(licence_choices(licence)[0], licences.STANDARD.keys())


class ShippedFiles(unittest.TestCase):
    def test_finds_notices_of_the_package_and_of_code_inside_it(self):
        with tempfile.TemporaryDirectory() as folder:
            for name in (
                "LICENSE-MIT",
                "NOTICE",
                ".licenses/Someone-MIT",
                "src/unicode/LICENSE",
                "terms.txt",
                "README.md",
                "src/copying.rs",
                "tests/fonts/LICENSE.txt",
                "examples/image.svg.LICENSE",
            ):
                path = Path(folder, name)
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(name, encoding="utf-8")
            found = [notice.path for notice in licences.shipped_notices(Path(folder), "terms.txt")]
        self.assertEqual(
            found, ["LICENSE-MIT", "NOTICE", "terms.txt", ".licenses/Someone-MIT", "src/unicode/LICENSE"]
        )


class LicenceFiles(unittest.TestCase):
    def licence_of(self, text):
        with tempfile.TemporaryDirectory() as folder:
            Path(folder, "LICENSE").write_text(text, encoding="utf-8")
            metadata = {
                "name": "sample",
                "version": "1.0.0",
                "license": None,
                "license_file": "LICENSE",
                "authors": [],
                "source": licences.CRATES_IO,
                "manifest_path": str(Path(folder, "Cargo.toml")),
            }
            return licences.crate_package(metadata).licence

    def test_a_crate_that_names_only_a_file_has_the_licence_of_that_file(self):
        text = licences.STANDARD["MIT"].replace("<year> <copyright holders>", "2025 Someone")
        self.assertEqual(self.licence_of(text), "MIT")

    def test_a_text_with_terms_of_its_own_is_not_read_as_a_licence(self):
        terms = " ".join(f"Term {number} forbids use number {number} of it." for number in range(40))
        self.assertEqual(self.licence_of(licences.STANDARD["MIT"] + terms), "")
        self.assertEqual(self.licence_of("All rights reserved."), "")


class LibrariesOfScripts(unittest.TestCase):
    def test_every_library_brings_its_text(self):
        packages = licences.script_packages()
        self.assertLessEqual({"ajv", "chai", "crypto-js", "lodash", "moment"}, {package.name for package in packages})
        for package in packages:
            with self.subTest(package.label):
                self.assertTrue(with_every_declared_text(package).notices)

    def test_a_missing_text_fails(self):
        with tempfile.TemporaryDirectory() as folder:
            library = {"name": "a", "version": "1", "licence": "MIT", "authors": "", "source": "", "folder": "a"}
            listed = json.dumps([{**library, "notice": "LICENSE"}])
            Path(folder, "libraries.json").write_text(listed, encoding="utf-8")
            with self.assertRaises(FileNotFoundError):
                licences.script_packages(Path(folder))

    def test_they_are_in_the_file_that_ships(self):
        with (
            mock.patch.object(licences, "std_packages", return_value=[]),
            mock.patch.object(licences, "app_packages", return_value=[]),
        ):
            self.assertIn("chai-postman 2.0.1", {package.label for package in licences.every_package()})


class RustStandardLibrary(unittest.TestCase):
    def test_reads_the_crates_of_the_page_that_rust_ships(self):
        page = """
            <h3>\N{PACKAGE} some-crate-1.2.3</h3>
            <p><b>Authors:</b> Someone &#60;someone@example.test&#62;</p>
            <p><b>License:</b> MIT OR Apache-2.0</p>
            <details><summary><code>LICENSE-MIT</code></summary>
            <pre>The &#34;Software&#34;</pre></details>
            <h3>\N{PACKAGE} some-crate-2.0.0</h3>
            <p><b>License:</b> ISC</p>
        """
        first, second = licences.documented_crates(page)["some_crate"]
        self.assertEqual((first.label, first.licence), ("some-crate 1.2.3", "MIT OR Apache-2.0"))
        self.assertEqual(first.authors, "Someone <someone@example.test>")
        self.assertEqual(first.notices, (Notice("LICENSE-MIT", 'The "Software"'),))
        self.assertEqual((second.label, second.licence, second.notices), ("some-crate 2.0.0", "ISC", ()))


class Page(unittest.TestCase):
    def test_a_text_that_many_packages_share_appears_once(self):
        shared = "Shared  words\nof a licence"
        first = Package("first", "1.0.0", "MIT", "", "https://first.test", (Notice("LICENSE", shared),))
        second = Package("second", "2.0.0", "MIT", "", "https://second.test", (Notice("COPYING", shared + "\n"),))
        page = licences.render([first, second])
        self.assertEqual(page.count("Shared  words"), 1)
        self.assertIn("Used by first 1.0.0 (LICENSE), second 2.0.0 (COPYING)", page)


if __name__ == "__main__":
    unittest.main()
