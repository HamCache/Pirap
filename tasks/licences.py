#!/usr/bin/env python3
from __future__ import annotations

import argparse
import html
import itertools
import json
import os
import re
import subprocess
import sys
import textwrap
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STANDARD_TEXTS = ROOT / "packaging" / "licence-texts"
SCRIPT_LIBRARIES = ROOT / "packages" / "script" / "libraries"
TARGETS = ("aarch64-apple-darwin", "x86_64-apple-darwin")
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"

NOTICE_NAME = re.compile(r"licen[cs]e|copying|copyright|notice|(^|[-_.])ofl([-_.]|$)", re.IGNORECASE)
LICENCE_FOLDER = re.compile(r"\.?licen[cs]es?", re.IGNORECASE)
CODE_SUFFIXES = {
    ".c", ".cc", ".cpp", ".h", ".js", ".json", ".py", ".rs", ".sh", ".svg", ".toml", ".ts", ".yaml", ".yml",
}
FOLDERS_NOT_BUILT = {".git", "benches", "examples", "target", "test_fonts", "tests"}

COPYRIGHT_TEMPLATE = re.compile(r"^copyright\b.*(<year>|\bYEAR\b).*$", re.IGNORECASE | re.MULTILINE)
WORDS_IN_A_RUN = 5
SHARE_THAT_IDENTIFIES = 0.85

STD_CRATES_IN_THE_RUST_REPOSITORY = {
    "alloc",
    "compiler_builtins",
    "core",
    "panic_abort",
    "panic_unwind",
    "proc_macro",
    "profiler_builtins",
    "rustc_std_workspace_alloc",
    "rustc_std_workspace_core",
    "rustc_std_workspace_std",
    "std",
    "std_detect",
    "sysroot",
    "test",
    "unwind",
}


class LicenceError(Exception):
    pass


@dataclass(frozen=True)
class Notice:
    path: str
    text: str


@dataclass(frozen=True)
class Package:
    name: str
    version: str
    licence: str
    authors: str
    source: str
    notices: tuple[Notice, ...]

    @property
    def label(self) -> str:
        return f"{self.name} {self.version}"


def licence_choices(expression: str) -> list[frozenset[str]]:
    unreadable = LicenceError(f"cannot read the licence expression '{expression}'")
    tokens = re.findall(r"[()]|[^\s()]+", expression.replace("/", " OR "))[::-1]

    def take_if(word: str) -> bool:
        if tokens and tokens[-1].upper() == word:
            tokens.pop()
            return True
        return False

    def any_of() -> list[frozenset[str]]:
        choices = all_of()
        while take_if("OR"):
            choices = choices + all_of()
        return choices

    def all_of() -> list[frozenset[str]]:
        choices = one()
        while take_if("AND"):
            choices = [left | right for left, right in itertools.product(choices, one())]
        return choices

    def one() -> list[frozenset[str]]:
        if take_if("("):
            choices = any_of()
            if not take_if(")"):
                raise unreadable
            return choices
        licence = identifier()
        return [frozenset({licence, identifier()} if take_if("WITH") else {licence})]

    def identifier() -> str:
        if not tokens or tokens[-1].upper() in {"(", ")", "AND", "OR", "WITH"}:
            raise unreadable
        return tokens.pop()

    choices = any_of()
    if tokens:
        raise unreadable
    return choices


def word_runs(text: str) -> set[tuple[str, ...]]:
    words = re.findall(r"[a-z0-9]+", text.lower())
    return {tuple(words[start : start + WORDS_IN_A_RUN]) for start in range(len(words) - WORDS_IN_A_RUN + 1)}


STANDARD = {path.stem: path.read_text(encoding="utf-8") for path in sorted(STANDARD_TEXTS.glob("*.txt"))}
STANDARD_RUNS = {licence: word_runs(COPYRIGHT_TEMPLATE.sub("", text)) for licence, text in STANDARD.items()}


def licences_in(text: str) -> set[str]:
    runs = word_runs(text)
    return {
        licence
        for licence, standard in STANDARD_RUNS.items()
        if len(standard & runs) >= SHARE_THAT_IDENTIFIES * len(standard)
    }


def licence_of_file(path: Path) -> str:
    text = read_text(path)
    runs = word_runs(text)
    found = sorted(licences_in(text))
    known = set().union(*(STANDARD_RUNS[licence] for licence in found))
    return " AND ".join(found) if len(known & runs) >= SHARE_THAT_IDENTIFIES * len(runs) else ""


def standard_notice(licence: str, holders: str) -> Notice:
    text = COPYRIGHT_TEMPLATE.sub(lambda _: f"Copyright (c) {holders}", STANDARD[licence])
    return Notice(f"standard text of {licence}", text)


def with_every_declared_text(package: Package) -> Package:
    if not package.licence:
        raise LicenceError(f"{package.label} has no usable licence: it declares none")
    usable = [choice for choice in licence_choices(package.licence) if choice <= STANDARD.keys()]
    if not usable:
        raise LicenceError(
            f"{package.label} has no usable licence: '{package.licence}' needs a text in "
            f"{STANDARD_TEXTS.relative_to(ROOT)} and a place in deny.toml"
        )
    shipped = set().union(*(licences_in(notice.text) for notice in package.notices))
    missing = min(
        (choice - shipped for choice in usable),
        key=lambda licences: (len(licences), licences != {"Apache-2.0"}),
    )
    holders = package.authors or f"The {package.name} authors"
    added = tuple(standard_notice(licence, holders) for licence in sorted(missing))
    return Package(**{**vars(package), "notices": package.notices + added})


def is_notice(path: Path) -> bool:
    if path.suffix.lower() in CODE_SUFFIXES:
        return False
    return bool(NOTICE_NAME.search(path.name)) or any(LICENCE_FOLDER.fullmatch(part) for part in path.parts[:-1])


def read_text(path: Path) -> str:
    content = path.read_bytes()
    try:
        return content.decode("utf-8-sig")
    except UnicodeDecodeError:
        return content.decode("latin-1")


def shipped_notices(folder: Path, declared_file: str | None) -> tuple[Notice, ...]:
    found = {Path(declared_file)} if declared_file else set()
    for parent, folders, files in os.walk(folder):
        folders[:] = [name for name in folders if name not in FOLDERS_NOT_BUILT]
        paths = (Path(parent, name).relative_to(folder) for name in files)
        found.update(path for path in paths if is_notice(path))
    return tuple(
        Notice(str(path), read_text(folder / path)) for path in sorted(found, key=lambda path: (len(path.parts), path))
    )


def crate_source(metadata: dict) -> str:
    if metadata["source"] == CRATES_IO:
        return f"https://crates.io/crates/{metadata['name']}/{metadata['version']}"
    return metadata["repository"] or metadata["source"] or "no published source"


def crate_package(metadata: dict) -> Package:
    folder = Path(metadata["manifest_path"]).parent
    declared_file = metadata["license_file"]
    licence = metadata["license"] or (licence_of_file(folder / declared_file) if declared_file else "")
    return Package(
        name=metadata["name"],
        version=metadata["version"],
        licence=licence,
        authors=", ".join(metadata["authors"]),
        source=crate_source(metadata),
        notices=shipped_notices(folder, declared_file),
    )


def output_of(*command: str) -> str:
    result = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, encoding="utf-8")
    if result.returncode != 0:
        raise LicenceError(f"'{' '.join(command)}' failed")
    return result.stdout


def app_packages() -> list[Package]:
    metadata = json.loads(output_of("cargo", "metadata", "--locked", "--format-version", "1"))
    targets = [argument for target in TARGETS for argument in ("--target", target)]
    tree = output_of(
        "cargo", "tree", "--locked", "--package", "pirap", "--edges", "normal,build", "--prefix", "none", *targets
    )
    built = {tuple(line.split()[:2]) for line in tree.splitlines() if line}
    own = set(metadata["workspace_members"])
    return [
        crate_package(package)
        for package in metadata["packages"]
        if (package["name"], f"v{package['version']}") in built and package["id"] not in own
    ]


def script_packages(folder: Path = SCRIPT_LIBRARIES) -> list[Package]:
    listed = json.loads((folder / "libraries.json").read_text(encoding="utf-8"))
    return [
        Package(
            name=library["name"],
            version=library["version"],
            licence=library["licence"],
            authors=library["authors"],
            source=library["source"],
            notices=tuple(
                Notice(f"{library['folder']}/{name}", read_text(folder / library["folder"] / name))
                for name in [library.get("notice")]
                if name
            ),
        )
        for library in listed
    ]


def field(name: str, page: str) -> str:
    found = re.search(rf"<b>{name}:</b>(.*?)</p>", page, re.DOTALL)
    return html.unescape(found.group(1)).strip() if found else ""


def documented_crates(page: str) -> dict[str, list[Package]]:
    crates: dict[str, list[Package]] = {}
    for section in page.split("<h3>\N{PACKAGE} ")[1:]:
        title, body = section.split("</h3>", 1)
        name, version = title.rsplit("-", 1)
        notices = re.findall(r"<code>([^<]*)</code></summary>\s*<pre>(.*?)</pre>", body, re.DOTALL)
        crates.setdefault(name.replace("-", "_"), []).append(
            Package(
                name=name,
                version=version,
                licence=field("License", body),
                authors=field("Authors", body),
                source=f"https://crates.io/crates/{name}/{version}",
                notices=tuple(Notice(html.unescape(path), html.unescape(text)) for path, text in notices),
            )
        )
    return crates


def std_libraries(sysroot: Path) -> dict[str, bytes]:
    libraries: dict[str, bytes] = {}
    for target in TARGETS:
        found = sorted((sysroot / "lib" / "rustlib" / target / "lib").glob("lib*.rlib"))
        if not found:
            raise LicenceError(f"the standard library for {target} is missing, so run 'rustup target add {target}'")
        for path in found:
            name = path.name[len("lib") :].rsplit("-", 1)[0]
            libraries[name] = libraries.get(name, b"") + path.read_bytes()
    return libraries


def std_repository_package(page: str, texts: Path, version: str) -> Package:
    in_tree = page.split('<h2 id="in-tree-files">', 1)[1].split('<h2 id="out-of-tree-dependencies">', 1)[0]
    lines = (html.unescape(re.sub(r"<[^>]*>", "", line)).strip() for line in in_tree.splitlines())
    summary = "\n".join(line for line in lines if line)
    licences = sorted(
        {
            licence
            for expression in re.findall(r"^License: (.*)$", summary, re.MULTILINE)
            for choice in licence_choices(expression)
            for licence in choice
        }
    )
    return Package(
        name="Rust standard library",
        version=version,
        licence="MIT OR Apache-2.0",
        authors="The Rust Project Developers",
        source="https://github.com/rust-lang/rust",
        notices=(Notice("COPYRIGHT-library.html", summary),)
        + tuple(Notice(f"licenses/{licence}.txt", read_text(texts / f"{licence}.txt")) for licence in licences),
    )


def std_packages() -> list[Package]:
    sysroot = Path(output_of("rustc", "--print", "sysroot").strip())
    version = output_of("rustc", "--version").split()[1]
    documents = sysroot / "share" / "doc" / "rust"
    library_page = read_text(documents / "COPYRIGHT-library.html")
    crates = documented_crates(library_page)
    toolchain_crates = documented_crates(read_text(documents / "COPYRIGHT.html"))

    packages = [std_repository_package(library_page, documents / "licenses", version)]
    for name, library in std_libraries(sysroot).items():
        if name in STD_CRATES_IN_THE_RUST_REPOSITORY:
            continue
        candidates = crates.get(name) or toolchain_crates.get(name)
        if not candidates:
            raise LicenceError(f"Rust {version} does not say which licence its library '{name}' has")
        named = [crate for crate in candidates if f"{crate.name}-{crate.version}".encode() in library]
        packages.extend(named or candidates)
    return packages


def tidy(text: str) -> str:
    return "\n".join(line.rstrip() for line in text.replace("\f", "\n").splitlines()).strip("\n")


def render(packages: list[Package]) -> str:
    texts: dict[str, str] = {}
    users: dict[str, list[str]] = {}
    entries = []
    for package in packages:
        numbers = []
        for notice in package.notices:
            words = " ".join(notice.text.split())
            texts.setdefault(words, tidy(notice.text))
            users.setdefault(words, []).append(f"{package.label} ({notice.path})")
            numbers.append(list(texts).index(words) + 1)
        entries.append(
            f"{package.label}\n"
            f"  Licence: {package.licence}\n"
            f"  Source:  {package.source}\n"
            f"  Texts:   {', '.join(map(str, dict.fromkeys(numbers)))}\n"
        )
    rule = "=" * 80
    sections = [
        f"{rule}\nText {number}\n"
        + textwrap.fill("Used by " + ", ".join(users[words]), 80, break_long_words=False, break_on_hyphens=False)
        + f"\n{rule}\n\n{text}\n"
        for number, (words, text) in enumerate(texts.items(), start=1)
    ]
    introduction = textwrap.fill(
        "Pirap is built from the packages below. Each one names its licence, where its source code is, and the "
        "numbers of its licence texts. The texts follow the list. Pirap itself is under MIT or Apache-2.0: its own "
        "texts are LICENSE-MIT and LICENSE-APACHE in Pirap.app/Contents/Resources.",
        80,
    )
    return "\n".join(["THIRD-PARTY LICENCES\n", introduction + "\n", *entries, *sections])


def every_package() -> list[Package]:
    return std_packages() + app_packages() + script_packages()


def main() -> int:
    parser = argparse.ArgumentParser(description="Write the licence texts of everything built into Pirap to one file.")
    parser.add_argument("output", type=Path)
    output = parser.parse_args().output
    try:
        unique = {(package.label, package.source): package for package in every_package()}
        packages = [with_every_declared_text(package) for package in unique.values()]
    except (LicenceError, OSError) as error:
        print(f"licences: {error}", file=sys.stderr)
        return 1
    packages.sort(key=lambda package: package.label.lower())
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(render(packages), encoding="utf-8")
    print(f"licences: {len(packages)} packages in {output}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
