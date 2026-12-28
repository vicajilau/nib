#!/usr/bin/env python3
"""Tests for ci-changes.py. Run with: python3 scripts/test_ci_changes.py"""

import importlib.util
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("ci_changes", Path(__file__).resolve().parent / "ci-changes.py")
ci = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ci)


class NeededTest(unittest.TestCase):
    def test_a_swift_file_only_needs_the_ios_tests(self):
        self.assertEqual(ci.needed(["nib_client/ios/Runner/Nib/Mux.swift"]), {"ios"})

    def test_a_kotlin_file_only_needs_the_android_tests(self):
        self.assertEqual(
            ci.needed(["nib_client/android/app/src/main/kotlin/dev/victorcarreras/nib/LinkBridge.kt"]),
            {"android", "fdroid"},
        )

    def test_a_rust_file_needs_the_host_and_its_package(self):
        self.assertEqual(ci.needed(["src/daemon/mod.rs"]), {"rust", "package"})
        self.assertEqual(ci.needed(["nib-core/src/mux/mod.rs"]), {"rust", "package"})

    def test_dart_needs_its_own_tests_and_the_ios_build(self):
        self.assertEqual(ci.needed(["nib_client/lib/ui/decoder/waiting_view.dart"]), {"flutter", "ios"})
        self.assertEqual(ci.needed(["nib_client/test/typed_keys_test.dart"]), {"flutter"})

    def test_the_shared_vectors_need_every_implementation(self):
        self.assertEqual(ci.needed(["test-vectors/protocol.txt"]), {"rust", "flutter", "android", "ios"})

    def test_documents_need_nothing(self):
        self.assertEqual(ci.needed(["README.md", "docs/protocol.md", "site/main.js"]), set())

    def test_several_files_need_what_each_needs(self):
        self.assertEqual(
            ci.needed(["src/main.rs", "nib_client/ios/Runner/AppDelegate.swift"]),
            {"rust", "package", "ios"},
        )

    def test_a_file_nobody_knows_runs_everything(self):
        self.assertEqual(ci.needed([".github/workflows/ci.yml"]), ci.ALL)
        self.assertEqual(ci.needed(["README.md", "something/new.txt"]), ci.ALL)

    def test_every_rule_names_only_real_jobs(self):
        for _, jobs in ci.RULES:
            self.assertLessEqual(jobs, ci.ALL)


if __name__ == "__main__":
    unittest.main()
