#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
#
# Copyright (C) 2026 jperon
#
# This program is free software: you can redistribute it and/or modify it
# under the terms of the GNU General Public License version 3 as published by
# the Free Software Foundation.
#
# This program is distributed in the hope that it will be useful, but WITHOUT
# ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
# FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for
# more details.
#
# You should have received a copy of the GNU General Public License along with
# this program. If not, see the LICENSE file at the root of this repository or
# <https://www.gnu.org/licenses/gpl-3.0.html>.

# Build the static musl `scoretk-engrave-serve` process used by KOReader.
# Static linking is required on the Kobo (glibc 2.11.1 cannot load a modern
# Rust binary) and keeps the same helper for the other Linux architectures.
#
# Usage:
#   nice -n 19 ionice -c3 scripts/build-engrave-serve-linux.sh <arch>|all
#
# Architectures and Rust targets:
#   armv7   armv7-unknown-linux-musleabihf   (Kobo Mini, EABI5 hard float)
#   aarch64 aarch64-unknown-linux-musl
#   i686    i686-unknown-linux-musl
#   x86_64  x86_64-unknown-linux-musl
#
# The script re-execs itself in `nix develop -c`: the musl standard libraries
# come from rust-toolchain.toml and the linker is rust-lld shipped with rustc,
# so no cross gcc or zig is needed and rustup never installs anything. The
# `release` output directory is kept; the size-oriented settings of `dist`
# (LTO, opt-level = "s", one codegen unit, strip) are passed as cargo profile
# environment overrides. Builds run one architecture at a time.

set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT"

if [[ -z "${SCORETK_ENGRAVE_LINUX_IN_NIX:-}" ]]; then
  export SCORETK_ENGRAVE_LINUX_IN_NIX=1
  exec nix develop -c bash "$0" "$@"
fi

if [[ $# -ne 1 ]]; then
  echo "usage: $0 <armv7|aarch64|i686|x86_64|all>" >&2
  exit 2
fi

command -v cargo >/dev/null || { echo "cargo not found" >&2; exit 1; }
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export RUSTUP_AUTO_INSTALL=0
export CARGO_PROFILE_RELEASE_LTO=true
export CARGO_PROFILE_RELEASE_OPT_LEVEL=s
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
export CARGO_PROFILE_RELEASE_STRIP=true
export RUSTFLAGS="-C link-self-contained=yes -C target-feature=+crt-static"

build() {
  local arch="$1" target="$2" expected="$3"
  export "CARGO_TARGET_$(printf '%s' "$target" | tr 'a-z-' 'A-Z_')_LINKER=rust-lld"

  echo "== $arch: $target =="
  cargo build --profile release -p scoretk-engrave-serve --target "$target"

  local binary="target/$target/release/scoretk-engrave-serve"
  [[ -x "$binary" ]] || { echo "binary not found: $binary" >&2; exit 1; }

  local info
  info=$(file "$binary")
  echo "$info"
  grep -qF "$expected" <<<"$info" || {
    echo "wrong architecture for $arch: $info" >&2
    exit 1
  }
  grep -Eq 'statically linked|static-pie linked' <<<"$info" || {
    echo "not statically linked: $info" >&2
    exit 1
  }
  stat -c 'stripped static executable: %s bytes' "$binary"

  # The host can run the x86_64 musl binary: check the simplest protocol
  # command rather than relying on `file` alone.
  if [[ "$arch" == x86_64 ]]; then
    local reply
    reply=$(printf 'version\n' | "$binary")
    [[ "$reply" == ok\ * ]] || {
      echo "unexpected version reply: $reply" >&2
      exit 1
    }
    echo "protocol version: $reply"
  fi
}

case "$1" in
  armv7)
    build armv7 armv7-unknown-linux-musleabihf 'ARM, EABI5'
    ;;
  aarch64)
    build aarch64 aarch64-unknown-linux-musl 'ARM aarch64'
    ;;
  i686)
    build i686 i686-unknown-linux-musl 'Intel i386'
    ;;
  x86_64)
    build x86_64 x86_64-unknown-linux-musl 'x86-64'
    ;;
  all)
    build armv7 armv7-unknown-linux-musleabihf 'ARM, EABI5'
    build aarch64 aarch64-unknown-linux-musl 'ARM aarch64'
    build i686 i686-unknown-linux-musl 'Intel i386'
    build x86_64 x86_64-unknown-linux-musl 'x86-64'
    ;;
  *)
    echo "unknown architecture: $1" >&2
    echo "usage: $0 <armv7|aarch64|i686|x86_64|all>" >&2
    exit 2
    ;;
esac
