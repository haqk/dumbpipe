#!/usr/bin/env bash
# Build a static x86_64 Linux release of dumbpipe in the official Rust Alpine
# image with podman, and pack it as a release archive with its sha256.
#
# Usage: bash build-musl.sh
# Output: target/dist/dumbpipe-v<version>-x86_64-unknown-linux-musl.tar.gz,
# holding the one file dumbpipe, and the same name with .sha256 added.
#
# The cargo registry and target folder live in the named podman volumes below,
# mounted at /usr/local/cargo/registry and /src/target, so a test run in the
# same image that mounts them shares this build's downloads.
set -euo pipefail

readonly IMAGE=docker.io/library/rust:1.100.1-alpine3.25
readonly CARGO_TARGET=x86_64-unknown-linux-musl
readonly BIN_NAME=dumbpipe
readonly REGISTRY_VOLUME=dumbpipe-cargo-registry
readonly TARGET_VOLUME=dumbpipe-target

src=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$src/Cargo.toml" | head -n 1)
if [[ -z $version ]]; then
    echo "build-musl.sh: no package version found in $src/Cargo.toml" >&2
    exit 1
fi

dist="$src/target/dist"
staging="$dist/$BIN_NAME-v$version-$CARGO_TARGET"
archive="$staging.tar.gz"
rm -rf "$staging" "$archive" "$archive.sha256"
mkdir -p "$staging"

podman run --rm \
    -v "$src":/src \
    -v "$REGISTRY_VOLUME":/usr/local/cargo/registry \
    -v "$TARGET_VOLUME":/src/target \
    -v "$staging":/out \
    -w /src \
    "$IMAGE" \
    sh -euc "apk add -q musl-dev
        cargo build --locked --release --target $CARGO_TARGET
        install -m 0755 target/$CARGO_TARGET/release/$BIN_NAME /out/$BIN_NAME"

# Running the binary on this host proves it needs no musl loader, and its
# printed version is the one the fleet pin checks.
printed=$("$staging/$BIN_NAME" --version)
if [[ $printed != "$BIN_NAME $version" ]]; then
    echo "build-musl.sh: the binary prints '$printed', expected '$BIN_NAME $version'" >&2
    exit 1
fi

tar --create --gzip --file "$archive" --directory "$staging" \
    --owner=0 --group=0 --numeric-owner "$BIN_NAME"
rm -rf "$staging"
(cd "$dist" && sha256sum "$(basename "$archive")" > "$(basename "$archive").sha256")

echo "$printed"
echo "$archive"
cat "$archive.sha256"
