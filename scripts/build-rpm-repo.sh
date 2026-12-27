#!/usr/bin/env bash
# Builds a signed dnf repository from the .rpm files in a directory.
#
#   scripts/build-rpm-repo.sh <directory with .rpm files> <output directory>
#
# GPG_KEY_ID names the signing key, already imported. If the key has a passphrase it is read
# from GPG_PASSPHRASE. The output directory is meant to be served as it is, for example by
# GitHub Pages: people download its `nib.repo` into /etc/yum.repos.d. It needs `rpmsign`
# (the rpm package on Debian and Ubuntu, rpm-sign on Fedora) and `createrepo_c`.
set -euo pipefail

rpms=${1:?directory with .rpm files}
out=${2:?output directory}
: "${GPG_KEY_ID:?GPG_KEY_ID must name the signing key}"

shopt -s nullglob
files=("$rpms"/*.rpm)
if [ "${#files[@]}" -eq 0 ]; then
    echo "No .rpm files in $rpms" >&2
    exit 1
fi

rm -rf "$out"
mkdir -p "$out/Packages"
cp "${files[@]}" "$out/Packages/"

# gpg reads the passphrase from a file. Both are removed whatever happens.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
chmod 700 "$work"
passfile="$work/passphrase"
printf '%s' "${GPG_PASSPHRASE:-}" > "$passfile"

# rpmsign calls gpg by itself and the way it does has changed between versions of rpm, so
# rather than writing that command again, it is given a gpg that already knows the passphrase.
cat > "$work/gpg" <<WRAPPER
#!/bin/sh
exec "$(command -v gpg)" --pinentry-mode loopback --passphrase-file "$passfile" "\$@"
WRAPPER
chmod +x "$work/gpg"

# Every package is signed, so dnf can check each one it installs. Files from earlier releases
# are signed again, which is harmless.
rpmsign --addsign --define "_gpg_name $GPG_KEY_ID" --define "__gpg $work/gpg" "$out"/Packages/*.rpm

# The index, and its signature, which is what dnf checks when the repository asks for it.
createrepo_c --quiet "$out"
gpg --batch --yes --local-user "$GPG_KEY_ID" --pinentry-mode loopback --passphrase-file "$passfile" \
    --armor --detach-sign --output "$out/repodata/repomd.xml.asc" "$out/repodata/repomd.xml"

# The public key, which people need to trust the repository.
gpg --armor --export "$GPG_KEY_ID" > "$out/nib-archive-keyring.asc"

# One file that tells dnf about the repository and where its key is.
url=${RPM_URL:-https://vicajilau.github.io/nib/rpm}
cat > "$out/nib.repo" <<REPO
[nib]
name=Nib
baseurl=$url
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=$url/nib-archive-keyring.asc
REPO
