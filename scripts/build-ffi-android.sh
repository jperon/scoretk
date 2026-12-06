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

# Build the four Android cdylibs consumed by the KOReader score plugin.
#
# Usage:
#   nice -n 19 ionice -c3 scripts/build-ffi-android.sh [all|arm64|armv7|x86|x86_64]
#
# The script re-execs itself in `nix develop .#android`: the Rust toolchain
# (including the four Android standard libraries) and the NDK come from
# nixpkgs, never from rustup. API 21 is the minimum supported by KOReader, so
# all four linkers are the API 21 clang wrappers. By default the ABIs are
# built one at a time; an explicit ABI builds only that one.
#
# Outputs:
#   target/android/arm64-v8a/libscoretk_ffi.so
#   target/android/armeabi-v7a/libscoretk_ffi.so
#   target/android/x86/libscoretk_ffi.so
#   target/android/x86_64/libscoretk_ffi.so

set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT"

# The marker, not ANDROID_NDK_HOME, proves we are inside the Nix shell: CI
# runners export ANDROID_NDK_HOME themselves, which must not short-circuit the
# re-exec and leave us with a rustup cargo lacking the Android std (E0463).
if [[ -z "${SCORETK_FFI_IN_NIX_ANDROID:-}" ]]; then
  export SCORETK_FFI_IN_NIX_ANDROID=1
  exec nix develop .#android -c bash "$0" "$@"
fi

: "${ANDROID_NDK_HOME:?ANDROID_NDK_HOME is missing: use nix develop .#android}"

# The Nix toolchain must be the only one visible in this shell, even when
# rustup shims are on the inherited PATH.
for tool in cargo rustc; do
  tool_path=$(command -v "$tool" || true)
  [[ "$tool_path" == /nix/store/* ]] || {
    echo "$tool is not from Nix: ${tool_path:-not found}; use nix develop .#android" >&2
    exit 1
  }
done

export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
# Never let a rustup shim try to change the toolchain or install a target.
export RUSTUP_AUTO_INSTALL=0

ndk_bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
[[ -d "$ndk_bin" ]] || { echo "NDK toolchain not found: $ndk_bin" >&2; exit 1; }
clang64="$ndk_bin/aarch64-linux-android21-clang"
clang32="$ndk_bin/armv7a-linux-androideabi21-clang"
clang_x86="$ndk_bin/i686-linux-android21-clang"
clang_x86_64="$ndk_bin/x86_64-linux-android21-clang"
for wrapper in "$clang64" "$clang32" "$clang_x86" "$clang_x86_64"; do
  [[ -x "$wrapper" ]] || {
    echo "API 21 clang wrapper not found: $wrapper" >&2
    exit 1
  }
done

export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$clang64"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$clang32"
export CARGO_TARGET_I686_LINUX_ANDROID_LINKER="$clang_x86"
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$clang_x86_64"

build() {
  local target="$1" abi="$2"

  local libdir
  libdir=$(rustc --print target-libdir --target "$target")
  [[ -d "$libdir" ]] || {
    echo "missing std for $target: $libdir (the Nix toolchain must provide it)" >&2
    exit 1
  }

  cargo build --profile android -p scoretk-ffi --target "$target"

  local built="target/$target/android/libscoretk_ffi.so"
  local out="target/android/$abi/libscoretk_ffi.so"
  [[ -f "$built" ]] || { echo "library not found: $built" >&2; exit 1; }
  mkdir -p "target/android/$abi"
  cp "$built" "$out"
  "$ndk_bin/llvm-strip" --strip-unneeded "$out"

  echo "== $abi: $out =="
  file "$out"
  "$ndk_bin/llvm-readelf" -h "$out" | grep 'Machine:'
  "$ndk_bin/llvm-readelf" -d "$out" | grep 'NEEDED' || true
  stat -c 'stripped shared library: %s bytes' "$out"

  # Keep the dynamic dependencies to the Android system libraries; in
  # particular no libc++_shared.so (which would have to be shipped too).
  local needed
  needed=$("$ndk_bin/llvm-readelf" -d "$out" | sed -n 's/.*NEEDED.*\[\(.*\)\].*/\1/p' | sort -u)
  local unexpected
  unexpected=$(echo "$needed" | grep -v -E '^(libc\.so|libdl\.so|libm\.so|liblog\.so)$' || true)
  if [[ -n "$unexpected" ]]; then
    echo "unexpected DT_NEEDED for $abi: $unexpected" >&2
    exit 1
  fi
}

[[ $# -le 1 ]] || {
  echo "usage: $0 [all|arm64|armv7|x86|x86_64]" >&2
  exit 2
}

case "${1:-all}" in
  arm64)
    build aarch64-linux-android arm64-v8a
    ;;
  armv7)
    build armv7-linux-androideabi armeabi-v7a
    ;;
  x86)
    build i686-linux-android x86
    ;;
  x86_64)
    build x86_64-linux-android x86_64
    ;;
  all)
    build aarch64-linux-android arm64-v8a
    build armv7-linux-androideabi armeabi-v7a
    build i686-linux-android x86
    build x86_64-linux-android x86_64
    ;;
  *)
    echo "unknown ABI: $1" >&2
    echo "usage: $0 [all|arm64|armv7|x86|x86_64]" >&2
    exit 2
    ;;
esac
