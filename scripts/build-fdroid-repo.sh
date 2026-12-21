#!/usr/bin/env bash
# Builds a small F-Droid repository from the signed Android apps of the releases.
#
# Usage: build-fdroid-repo.sh <directory with .apk files> <output directory>
#
# People add https://vicajilau.github.io/nib/fdroid/repo to F-Droid (or Droid-ify, Neo Store)
# and get updates from it, the way the apt repository does for the desktop program.
#
# The index is signed with the key whose keystore and passwords come from the environment:
#   FDROID_KEYSTORE        path of the keystore
#   FDROID_KEY_ALIAS       alias of the key in it
#   FDROID_KEY_STORE_PASS  password of the keystore (read by fdroid itself)
#   FDROID_KEY_PASS        password of the key (read by fdroid itself)
# The apps keep their own signature; this key only signs the index.
#
# Only the newest KEEP versions are published: each app is about 45 MB, and every release is
# uploaded again with the whole site.
set -euo pipefail

apks=$(realpath "$1")
out=$2
keep=${KEEP:-3}
repo_url=${REPO_URL:-https://vicajilau.github.io/nib/fdroid/repo}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/repo" "$work/metadata"

# The newest versions by version number, not by name.
ls "$apks"/*.apk | sort -V | tail -n "$keep" | while read -r apk; do
  cp "$apk" "$work/repo/"
done

cat > "$work/config.yml" <<EOF
repo_url: $repo_url
repo_name: Nib
repo_description: The Nib app for Android, to use a tablet or phone as a second display for GNOME.
repo_keyalias: ${FDROID_KEY_ALIAS}
keystore: $(realpath "${FDROID_KEYSTORE}")
archive_older: 0
EOF
chmod 600 "$work/config.yml"

cat > "$work/metadata/dev.victorcarreras.nib.yml" <<'EOF'
Categories:
  - Connectivity
License: GPL-3.0-or-later
WebSite: https://vicajilau.github.io/nib/
SourceCode: https://github.com/vicajilau/nib
IssueTracker: https://github.com/vicajilau/nib/issues
AutoName: Nib
Summary: Use your tablet or phone as a second display for GNOME
Description: |-
  Nib turns your Android tablet or phone into a low-latency external display for GNOME,
  with multitouch and stylus input, over a USB cable or over encrypted Wi-Fi.

  This app is the companion of the Nib program for GNOME, which you install on the computer.
EOF

(cd "$work" && fdroid update --create-metadata)

mkdir -p "$out"
rm -rf "$out/repo"
cp -r "$work/repo" "$out/repo"
echo "F-Droid repository written to $out/repo"
ls -l "$out/repo"
