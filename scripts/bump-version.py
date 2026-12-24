#!/usr/bin/env python3
"""Bump the version everywhere it is declared, ready for a release.

Usage:
    scripts/bump-version.py 0.4.0
    scripts/bump-version.py 0.4.0 --date 2026-12-31
    scripts/bump-version.py 0.4.0 --dry-run

It changes Cargo.toml and Cargo.lock, the Android app's pubspec.yaml (the number after the +
grows by one, as Android requires) and adds an entry at the top of the metainfo's releases with a
stub for the notes. Write the notes in place of the stub: `check-versions.py --expect`, which CI
runs on a tag, refuses a release whose notes still say TODO.

Nothing is written unless every file could be worked out, so a failure leaves nothing half done.
"""

import argparse
import datetime
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CARGO_TOML = ROOT / "Cargo.toml"
CARGO_LOCK = ROOT / "Cargo.lock"
PUBSPEC = ROOT / "nib_client" / "pubspec.yaml"
METAINFO = ROOT / "data" / "dev.victorcarreras.Nib.metainfo.xml"

STUB = "TODO: write the notes of this release"


def parse(version: str) -> tuple[int, int, int]:
    match = re.fullmatch(r"(\d+)\.(\d+)\.(\d+)", version)
    if not match:
        raise SystemExit(f"'{version}' is not a version like 1.2.3")
    return tuple(int(part) for part in match.groups())  # type: ignore[return-value]


def bump_cargo_toml(text: str, version: str) -> str:
    """Changes the version of the package, the first `version = ` line of the file."""
    new, count = re.subn(r'^version = "[^"]*"', f'version = "{version}"', text, count=1, flags=re.M)
    if count != 1:
        raise SystemExit("Cargo.toml: no package version found")
    return new


def bump_cargo_lock(text: str, version: str) -> str:
    """Changes the version of the `nib` package in the lock file."""
    new, count = re.subn(
        r'(name = "nib"\nversion = )"[^"]*"', rf'\1"{version}"', text, count=1
    )
    if count != 1:
        raise SystemExit("Cargo.lock: no nib package found")
    return new


def bump_pubspec(text: str, version: str) -> str:
    """Changes the version and adds one to the build number."""
    match = re.search(r"^version:\s*[^\s+]+\+(\d+)", text, re.M)
    if not match:
        raise SystemExit("pubspec.yaml: no version with a build number found")
    build = int(match.group(1)) + 1
    return re.sub(r"^version:.*$", f"version: {version}+{build}", text, count=1, flags=re.M)


def add_release(text: str, version: str, date: str) -> str:
    """Puts a new release, with a stub for its notes, at the top of the list."""
    if f'<release version="{version}"' in text:
        raise SystemExit(f"The metainfo already has a release {version}")
    entry = (
        f'    <release version="{version}" date="{date}">\n'
        "      <description>\n"
        f"        <p>{STUB}</p>\n"
        "      </description>\n"
        "    </release>\n"
    )
    new, count = re.subn(r"(  <releases>\n)", lambda m: m.group(1) + entry, text, count=1)
    if count != 1:
        raise SystemExit("metainfo: no <releases> found")
    return new


def current_version() -> str:
    match = re.search(r'^version = "([^"]*)"', CARGO_TOML.read_text(), re.M)
    return match.group(1) if match else "0.0.0"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("version", help="the new version, like 0.4.0")
    parser.add_argument("--date", default=datetime.date.today().isoformat(), help="release date, default today")
    parser.add_argument("--dry-run", action="store_true", help="say what would change and change nothing")
    args = parser.parse_args()

    if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", args.date):
        raise SystemExit(f"'{args.date}' is not a date like 2026-12-31")
    current = current_version()
    if parse(args.version) <= parse(current):
        raise SystemExit(f"{args.version} is not newer than the current version {current}")

    changes = [
        (CARGO_TOML, lambda t: bump_cargo_toml(t, args.version)),
        (CARGO_LOCK, lambda t: bump_cargo_lock(t, args.version)),
        (PUBSPEC, lambda t: bump_pubspec(t, args.version)),
        (METAINFO, lambda t: add_release(t, args.version, args.date)),
    ]
    # Every file is worked out before any is written, so a failure leaves nothing half done.
    new_texts = [(path, change(path.read_text())) for path, change in changes]
    for path, _ in new_texts:
        print(f"{'would change' if args.dry_run else 'changing'} {path.relative_to(ROOT)}")
    if args.dry_run:
        return 0
    for path, text in new_texts:
        path.write_text(text)

    print(f"\nWrite the notes of {args.version} in the metainfo, in place of the TODO. Then:")
    print(f"  scripts/check-versions.py --expect {args.version}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
