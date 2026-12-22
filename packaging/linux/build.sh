#!/usr/bin/env bash
# Builds Lumen and its packages for Debian/Ubuntu, Fedora and Arch into dist/.
# Needs Rust. Fetches nfpm if it is not installed.
set -euo pipefail
cd "$(dirname "$0")/../.."

NFPM=2.43.0
export VERSION=${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}

cargo build --release --locked
mkdir -p dist
if ! command -v nfpm >/dev/null; then
  mkdir -p vendor
  base="https://github.com/goreleaser/nfpm/releases/download/v$NFPM"
  curl -fsSL -o "vendor/nfpm_${NFPM}_Linux_x86_64.tar.gz" "$base/nfpm_${NFPM}_Linux_x86_64.tar.gz"
  curl -fsSL "$base/checksums.txt" | grep " nfpm_${NFPM}_Linux_x86_64.tar.gz$" | (cd vendor && sha256sum -c -)
  tar -xzf "vendor/nfpm_${NFPM}_Linux_x86_64.tar.gz" -C vendor nfpm
  PATH="$PWD/vendor:$PATH"
fi
for kind in deb rpm archlinux; do
  nfpm package -f packaging/linux/nfpm.yaml -p "$kind" -t dist/
done
ls -lh dist
