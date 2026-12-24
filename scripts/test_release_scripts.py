#!/usr/bin/env python3
"""Tests for bump-version.py. Run with: python3 scripts/test_release_scripts.py"""

import importlib.util
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


def load(name: str, file: str):
    spec = importlib.util.spec_from_file_location(name, HERE / file)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


bump = load("bump_version", "bump-version.py")

CARGO = '''[package]
name = "nib"
version = "0.3.0"
edition = "2021"

[dependencies]
serde = { version = "1.0" }
'''

LOCK = '''[[package]]
name = "nibble"
version = "9.9.9"

[[package]]
name = "nib"
version = "0.3.0"
dependencies = [
 "serde",
]
'''

METAINFO = '''<component>
  <releases>
    <release version="0.3.0" date="2026-12-23">
      <description><p>Notes</p></description>
    </release>
  </releases>
</component>
'''


class BumpTests(unittest.TestCase):
    def test_only_the_package_version_changes_in_cargo_toml(self):
        out = bump.bump_cargo_toml(CARGO, "0.4.0")
        self.assertIn('version = "0.4.0"', out)
        self.assertIn('serde = { version = "1.0" }', out)

    def test_only_the_nib_package_changes_in_the_lock(self):
        out = bump.bump_cargo_lock(LOCK, "0.4.0")
        self.assertIn('name = "nib"\nversion = "0.4.0"', out)
        self.assertIn('name = "nibble"\nversion = "9.9.9"', out)

    def test_the_build_number_grows(self):
        out = bump.bump_pubspec("name: x\nversion: 0.3.0+5\n", "0.4.0")
        self.assertIn("version: 0.4.0+6", out)

    def test_the_new_release_goes_first_with_a_stub(self):
        out = bump.add_release(METAINFO, "0.4.0", "2026-12-31")
        self.assertLess(out.index('version="0.4.0"'), out.index('version="0.3.0"'))
        self.assertIn(bump.STUB, out)

    def test_a_release_is_not_added_twice(self):
        with self.assertRaises(SystemExit):
            bump.add_release(METAINFO, "0.3.0", "2026-12-31")

    def test_versions_are_compared_by_number(self):
        self.assertGreater(bump.parse("0.10.0"), bump.parse("0.9.0"))
        with self.assertRaises(SystemExit):
            bump.parse("1.2")


if __name__ == "__main__":
    unittest.main()
