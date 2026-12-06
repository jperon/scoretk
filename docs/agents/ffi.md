# C ABI (`scoretk-ffi`) for the KOReader Android plugin

Why this crate exists, how it mirrors the engraving server, how to build and
verify the two Android libraries, and what the plugin must do around them.
The Kobo side keeps its static musl `scoretk-engrave-serve` process: its glibc
2.11.1 cannot load a modern Rust `cdylib`. Android 10+ forbids `execve` of a
file in an app's data directory but allows `dlopen`, so the plugin loads
`libscoretk_ffi.so` through LuaJIT FFI in a long-lived forked child: a crash
in scoretk then cannot take down KOReader itself.

## Shared implementation, identical bytes

`crates/scoretk-ffi` is a thin ABI over `crates/scoretk-engrave-serve`:

- `Settings` (`scoretk-engrave-serve/src/settings.rs`) holds the four runtime
  settings and their bounds for **both** front ends. `Server::set` and the
  `scoretk_ffi_set_*` functions only parse their arguments and call it.
- `Document` (`scoretk-engrave-serve/src/document.rs`) owns the engraver, the
  part list and one reusable grey buffer. `Document::open_with` does the same
  work for `open <w> <h> <path>` and `scoretk_ffi_open`.
- `Document::page_height` and `Document::page` share `content_bottom_of` and
  `image_height`: the height announced before rendering is exactly the height
  returned by rendering.

`crates/scoretk-ffi/tests/abi.rs` calls the exported functions on the host,
reads the same page through `Server` (line protocol) and asserts byte-for-byte
equality, including with scale 1.5, text 0.5, part 0 at 50 % and overlap 1.

## C API

The authoritative declarations are in
`crates/scoretk-ffi/include/scoretk.h`. Its leading comment contains a plain
declaration block that can be pasted into LuaJIT's `ffi.cdef` (no `#define`,
no preprocessor). Protocol correspondence:

| Line command | C function |
| --- | --- |
| `version` | `scoretk_ffi_version()` (static NUL-terminated string) |
| `set scale <f>` / `set text <f>` | `scoretk_ffi_set_scale(ctx, f)` / `..._set_text(ctx, f)` |
| `set part <index> <percent>` / `set parts reset` | `scoretk_ffi_set_part` / `scoretk_ffi_set_parts_reset` |
| `set overlap <n>` | `scoretk_ffi_set_overlap(ctx, n)` |
| `open <w> <h> <path>` | `scoretk_ffi_open(ctx, w, h, path)`, returns the page count |
| `close` | `scoretk_ffi_close(ctx)` |
| `parts` | `scoretk_ffi_parts_count` then `scoretk_ffi_part(ctx, i, buf, len)` |
| `measures <n>` | `scoretk_ffi_measures(ctx, n, &first, &last, &total)` |
| `page <n>` header `ok <bytes> <H>` | `scoretk_ffi_page_height(ctx, n) -> H` *before* allocating |
| `page <n>` payload | `scoretk_ffi_render_page(ctx, n, buf, w*H) -> H`, bytes copied into the caller's buffer |
| one-line `err <message>` | negative code plus `scoretk_ffi_last_error(ctx)` |

Error codes: `0` is success; `-1` no open document, `-2` invalid caller
argument, `-3` out-of-range setting or page, `-4` unreadable file, `-5`
unsupported format, `-6` engraving/rendering, `-7` caught panic. The message
returned by `last_error` is one NUL-terminated line; it is `""` after a
success. It belongs to the context and stays valid until `context_free`.

Every exported function wraps its body in `catch_unwind`: a Rust panic becomes
`ERR_INTERNAL` with `internal error: …` in `last_error`, never an unwind into
LuaJIT. `context_free` also guards against a panic in `Drop`. A context is
single-threaded (one forked child owns one context); the caller must not call
it concurrently and must not reuse the pointer after freeing it.

Settings follow the server rules: they affect every subsequent `open`, survive
a `close` and a reopen, and only `set_parts_reset` clears part overrides. The
grey buffer is `w × H` bytes without padding, 0 = black, 255 = white. Its
height is at least the screen height given to `open` and grows when a system
is taller than the screen, exactly as in the line protocol.

## Building the Android libraries

```sh
scripts/build-ffi-android.sh
# -> target/android/arm64-v8a/libscoretk_ffi.so
# -> target/android/armeabi-v7a/libscoretk_ffi.so
```

The script re-execs itself in `nix develop .#android`. Rust (including
`aarch64-linux-android` and `armv7-linux-androideabi` std) and the NDK come
from nixpkgs through `rust-toolchain.toml` and `androidenv`; rustup is never
asked to install anything. The API 21 clang wrappers link both libraries, the
size-oriented `android` Cargo profile inherits `dist` (LTO, `opt-level = "s"`,
stripping) and keeps `panic = "unwind"` for `catch_unwind`. Each output is
stripped again with `llvm-strip`, checked with `file` and `llvm-readelf -h/-d`:
`DT_NEEDED` must stay within `libc.so`, `libdl.so`, `libm.so`, `liblog.so`, and
in practice only `libc`, `libdl` and `libm` are present — no `libc++_shared.so`
to ship. Measured on 2026-12-06: 5 368 312 bytes (arm64-v8a) and 3 559 016
bytes (armeabi-v7a).

## Real-device smoke test

```sh
scripts/test-ffi-android.sh       # SCORETK_FFI_DEVICE=serial to override
```

It compiles `crates/scoretk-ffi/tests/device_smoke.c` with the NDK clang,
pushes the library, the small dynamically linked binary and
`tests/corpus/v3/voices.mscx` into `/data/local/tmp/scoretk-ffi-smoke`, runs
one `open` + page-0 render, prints the size, times and FNV-1a checksum,
compares them with the host test `host_checksum_for_device_smoke`, and removes
the directory on exit. Nothing is written elsewhere on the device.

Measured on `hibreak.y:5555` (arm64-v8a, API 34, NDK r30), 600 × 800 screen,
default settings, `v3/voices.mscx`, six pages: `open_ms=9`, `render_ms=16`,
`height=800`, `bytes=480000`, `fnv1a=8f46202e03034d96`. The host test prints
the same checksum and the same eight 100-row band checksums, and the two
raw page images were also compared byte for byte while investigating an
initially wrong host FNV seed.

## Plugin integration notes

- `dlopen` from the forked child, call `version`, create one context and keep
  it for the child's lifetime; re-forking after a crash starts from a fresh
  context and fresh settings, so the plugin must replay its `scale`, `text`,
  `part`/`parts reset` and `overlap` settings before `open`, just as it already
  replays them over the line protocol after a server restart.
- Allocate the page buffer only after `scoretk_ffi_page_height`; do not assume
  `w × screen_height`, since a tall system grows the image.
- Do not cache pages: the ABI renders into the caller's buffer and keeps only
  one internal buffer, reused by every page.

No new third-party crate or upstream datum is introduced, so `NOTICE` and
`docs/licences-tierces.md` are unchanged.
