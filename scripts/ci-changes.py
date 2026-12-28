#!/usr/bin/env python3
"""Says which CI jobs a change needs, so that a change to the Swift files only runs the iOS
tests, one to the Rust only the host's, and so on.

Usage: ci-changes.py <base> <head>   (writes `job=true|false` lines to $GITHUB_OUTPUT, or stdout)

Every changed file is looked up in RULES. A file that no rule knows, such as the workflow itself,
runs everything: it is better to run a job that was not needed than to skip one that was.
Without a base (a tag, a manual run, a first push) everything runs too.
"""

import fnmatch
import os
import subprocess
import sys

JOBS = ["rust", "package", "flutter", "android", "ios", "fdroid"]
ALL = set(JOBS)

# The first pattern that matches a file decides which jobs it needs. `*` matches across folders.
RULES = [
    # Nothing that CI builds or tests.
    ("*.md", set()),
    ("docs/*", set()),
    ("LICENSE", set()),
    ("site/*", set()),
    ("site-src/*", set()),
    ("scripts/build-site.py", set()),
    ("scripts/apt-index.html", set()),
    (".github/dependabot.yml", set()),
    (".github/workflows/pages.yml", set()),
    (".github/workflows/audit.yml", set()),
    # The version checks always run; these are what they read.
    ("dev.victorcarreras.Nib.doap", set()),
    ("scripts/check-versions.py", set()),
    ("scripts/bump-version.py", set()),
    ("scripts/test_release_scripts.py", set()),
    ("scripts/test_ci_changes.py", set()),
    ("scripts/ci-changes.py", set()),
    # The host and its package.
    ("src/*", {"rust", "package"}),
    ("nib-core/*", {"rust", "package"}),
    ("Cargo.toml", {"rust", "package"}),
    ("Cargo.lock", {"rust", "package"}),
    ("build.rs", {"rust", "package"}),
    ("scripts/build-apt-repo.sh", {"package"}),
    ("scripts/build-rpm-repo.sh", {"package"}),
    ("data/icons/*", {"rust", "package", "fdroid"}),
    ("data/fdroid-icon.png", {"fdroid"}),
    ("data/*", {"rust", "package"}),
    # The apps. Dart is compiled into both, but only the iOS job builds it.
    ("nib_client/android/*", {"android", "fdroid"}),
    ("nib_client/ios/*", {"ios"}),
    ("nib_client/pubspec.*", {"flutter", "android", "ios"}),
    ("nib_client/lib/*", {"flutter", "ios"}),
    ("nib_client/test/*", {"flutter"}),
    ("nib_client/analysis_options.yaml", {"flutter"}),
    ("nib_client/l10n.yaml", {"flutter", "ios"}),
    ("nib_client/.gitignore", set()),
    ("nib_client/.metadata", set()),
    ("scripts/build-fdroid-repo.sh", {"fdroid"}),
    # What every implementation of the protocol is tested against.
    ("test-vectors/*", {"rust", "flutter", "android", "ios"}),
]


def needed(files):
    jobs = set()
    for path in files:
        for pattern, wanted in RULES:
            if fnmatch.fnmatchcase(path, pattern):
                jobs |= wanted
                break
        else:
            return set(ALL)
    return jobs


def changed(base, head):
    out = subprocess.run(
        ["git", "diff", "--name-only", f"{base}...{head}"],
        check=True, capture_output=True, text=True,
    ).stdout
    return [line for line in out.splitlines() if line]


def main(argv):
    base = argv[1] if len(argv) > 1 else ""
    head = argv[2] if len(argv) > 2 else "HEAD"
    if not base or set(base) == {"0"}:
        jobs = set(ALL)
    else:
        try:
            jobs = needed(changed(base, head))
        except subprocess.CalledProcessError:
            jobs = set(ALL)
    lines = [f"{job}={'true' if job in jobs else 'false'}" for job in JOBS]
    target = os.environ.get("GITHUB_OUTPUT")
    if target:
        with open(target, "a") as f:
            f.write("\n".join(lines) + "\n")
    print("\n".join(lines))


if __name__ == "__main__":
    main(sys.argv)
