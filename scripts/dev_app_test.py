#!/usr/bin/env python3
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("dev-app.sh")
BUILD = """#!/bin/sh
mkdir -p "${CARGO_TARGET_DIR:-target}/release"
printf fresh > "${CARGO_TARGET_DIR:-target}/release/pirap"
"""


def packed_binary(target_folder):
    with tempfile.TemporaryDirectory() as made:
        root = Path(made)
        for folder in ("scripts", "packaging", "tools", "target/release"):
            (root / folder).mkdir(parents=True)
        shutil.copy(SCRIPT, root / "scripts")
        (root / "scripts/licences.py").touch()
        for name in ("LICENSE-MIT", "LICENSE-APACHE", "packaging/pirap.icns", "packaging/Info.plist"):
            (root / name).touch()
        (root / "target/release/pirap").write_text("stale")
        for name, text in (("cargo", BUILD), ("codesign", "#!/bin/sh\n"), ("plutil", "#!/bin/sh\n")):
            tool = root / "tools" / name
            tool.write_text(text)
            tool.chmod(0o755)
        env = {name: value for name, value in os.environ.items() if name != "CARGO_TARGET_DIR"}
        env["PATH"] = f"{root / 'tools'}:{env['PATH']}"
        if target_folder:
            env["CARGO_TARGET_DIR"] = str(root / target_folder)
        command = ["bash", root / "scripts/dev-app.sh"]
        subprocess.run(command, env=env, check=True, capture_output=True)
        return (root / "target/Pirap Dev.app/Contents/MacOS/pirap").read_text()


class DevApp(unittest.TestCase):
    def test_the_binary_comes_from_the_folder_that_cargo_built_into(self):
        for target_folder in (None, "elsewhere"):
            with self.subTest(target_folder=target_folder):
                self.assertEqual(packed_binary(target_folder), "fresh")


if __name__ == "__main__":
    unittest.main()
