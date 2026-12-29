#!/usr/bin/env bash
# Builds a signed apt repository from the .deb files in a directory.
#
#   scripts/build-apt-repo.sh <directory with .deb files> <output directory>
#
# GPG_KEY_ID names the signing key, already imported. If the key has a passphrase it is read
# from GPG_PASSPHRASE. The output directory is meant to be served as it is, for example by
# GitHub Pages: users add its `dists/stable` to their apt sources.
set -euo pipefail

debs=${1:?directory with .deb files}
out=${2:?output directory}
: "${GPG_KEY_ID:?GPG_KEY_ID must name the signing key}"

shopt -s nullglob
files=("$debs"/*.deb)
if [ "${#files[@]}" -eq 0 ]; then
    echo "No .deb files in $debs" >&2
    exit 1
fi

rm -rf "$out"
pool="$out/pool/main/n/nib"
dist="$out/dists/stable"
mkdir -p "$pool"
cp "${files[@]}" "$pool/"

# Every architecture that has a package gets an index of its own, which lists its packages with
# their path relative to the repository root.
archs=$(for file in "${files[@]}"; do dpkg-deb --field "$file" Architecture; done | sort -u)
indexes=()
for arch in $archs; do
    binary="$dist/main/binary-$arch"
    mkdir -p "$binary"
    (cd "$out" && dpkg-scanpackages --arch "$arch" pool) > "$binary/Packages"
    gzip -9 --no-name --keep "$binary/Packages"
    indexes+=("main/binary-$arch/Packages" "main/binary-$arch/Packages.gz")
done

# The Release file lists the checksum and size of every index, and it is what gets signed.
{
    echo "Origin: Nib"
    echo "Label: Nib"
    echo "Suite: stable"
    echo "Codename: stable"
    echo "Date: $(date -Ru)"
    echo "Architectures: $(echo $archs)"
    echo "Components: main"
    echo "Description: Nib, use a tablet, a phone or another computer as a second display"
    echo "SHA256:"
    for index in "${indexes[@]}"; do
        printf ' %s %d %s\n' \
            "$(sha256sum "$dist/$index" | cut -d' ' -f1)" \
            "$(stat -c %s "$dist/$index")" \
            "$index"
    done
} > "$dist/Release"

sign() {
    local args=(--batch --yes --local-user "$GPG_KEY_ID")
    if [ -n "${GPG_PASSPHRASE:-}" ]; then
        printf '%s' "$GPG_PASSPHRASE" | gpg "${args[@]}" --pinentry-mode loopback --passphrase-fd 0 "$@"
    else
        gpg "${args[@]}" --pinentry-mode loopback --passphrase '' "$@"
    fi
}
sign --clearsign --output "$dist/InRelease" "$dist/Release"
sign --armor --detach-sign --output "$dist/Release.gpg" "$dist/Release"

# The public key, which people need to trust the repository, in both formats apt accepts.
gpg --armor --export "$GPG_KEY_ID" > "$out/nib-archive-keyring.asc"
gpg --export "$GPG_KEY_ID" > "$out/nib-archive-keyring.gpg"

# One file that tells apt about the repository and carries the key, so that adding it is a
# single download. In this format a blank line inside a field is written as a lone dot.
{
    echo "Types: deb"
    echo "URIs: ${APT_URL:-https://vicajilau.github.io/nib/apt}"
    echo "Suites: stable"
    echo "Components: main"
    echo "Signed-By:"
    sed -e 's/^$/./' -e 's/^/ /' "$out/nib-archive-keyring.asc"
} > "$out/nib.sources"
