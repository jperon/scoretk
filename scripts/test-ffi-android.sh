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

# Real-device smoke test of libscoretk_ffi.so (arm64-v8a, API 21 minimum).
#
# Usage: scripts/test-ffi-android.sh
#   SCORETK_FFI_DEVICE=serial  selects another adb target (default hibreak.y:5555)
#
# Needs `scripts/build-ffi-android.sh` first. The test binary, the library and
# one corpus score are pushed to /data/local/tmp/scoretk-ffi-smoke only; the
# directory is removed on exit, whatever the outcome.

set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT"

if [[ -z "${ANDROID_NDK_HOME:-}" && -z "${SCORETK_FFI_IN_NIX_ANDROID:-}" ]]; then
  export SCORETK_FFI_IN_NIX_ANDROID=1
  exec nix develop .#android -c bash "$0" "$@"
fi

: "${ANDROID_NDK_HOME:?ANDROID_NDK_HOME is missing: use nix develop .#android}"
device="${SCORETK_FFI_DEVICE:-hibreak.y:5555}"
adb_bin="${ADB:-adb}"
remote=/data/local/tmp/scoretk-ffi-smoke
# FNV-1a of page 0 of v3/voices.mscx at 600x800 (EXPECTED_PAGE0_FNV1A in
# crates/scoretk-ffi/tests/abi.rs); changed with the full-height system-initial bar line.
expected=c9212e0ec314b366
library=target/android/arm64-v8a/libscoretk_ffi.so
[[ -f "$library" ]] || {
  echo "missing $library: run scripts/build-ffi-android.sh first" >&2
  exit 1
}

ndk_bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
clang="$ndk_bin/aarch64-linux-android21-clang"
binary=target/android/arm64-v8a/device_smoke
"$clang" --target=aarch64-linux-android21 -Wall -Wextra -Werror \
  -I crates/scoretk-ffi/include \
  crates/scoretk-ffi/tests/device_smoke.c -ldl -o "$binary"
file "$binary"
stat -c 'test binary: %s bytes' "$binary"
stat -c 'shared library: %s bytes' "$library"

"$adb_bin" -s "$device" get-state >/dev/null
"$adb_bin" -s "$device" shell "mkdir -p $remote"
cleanup() {
  "$adb_bin" -s "$device" shell "rm -rf $remote" >/dev/null 2>&1 || true
}
trap cleanup EXIT

"$adb_bin" -s "$device" push "$library" "$remote/libscoretk_ffi.so" >/dev/null
"$adb_bin" -s "$device" push "$binary" "$remote/device_smoke" >/dev/null
"$adb_bin" -s "$device" push tests/corpus/v3/voices.mscx "$remote/score.mscx" >/dev/null
"$adb_bin" -s "$device" shell "chmod +x $remote/device_smoke"

output=$("$adb_bin" -s "$device" shell "cd $remote && LD_LIBRARY_PATH=. ./device_smoke")
printf '%s\n' "$output"
if ! printf '%s\n' "$output" | grep -q "fnv1a=$expected"; then
  echo "checksum differs from the host ($expected)" >&2
  exit 1
fi
if ! printf '%s\n' "$output" | grep -q "fork_page=0 .*fnv1a=$expected"; then
  echo "forked serve dialogue differs from the host ($expected)" >&2
  exit 1
fi
if ! printf '%s\n' "$output" | grep -q "fork_version=0.1.0"; then
  echo "forked serve did not answer version" >&2
  exit 1
fi
if ! printf '%s\n' "$output" | grep -q "kill9_signaled=1 parent_alive=1"; then
  echo "kill -9 resilience check failed" >&2
  exit 1
fi
echo "device, forked serve and kill -9 checks all match host fnv1a=$expected"
