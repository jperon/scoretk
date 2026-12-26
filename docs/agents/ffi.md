# C ABI (`scoretk-ffi`) for the KOReader Android plugin

Why this crate exists, how it mirrors the engraving server, how to build and
verify the four Android libraries and the four static Linux servers, and what
the plugin must do around them.
The Kobo side keeps its static musl `scoretk-engrave-serve` process: its glibc
2.11.1 cannot load a modern Rust `cdylib`. Android 10+ forbids `execve` of a
file in an app's data directory but allows `dlopen`, so the plugin loads
`libscoretk_ffi.so` through LuaJIT FFI in a long-lived forked child: a crash
in scoretk then cannot take down KOReader itself.

## Shared implementation, identical bytes

`crates/scoretk-ffi` is a thin ABI over `crates/scoretk-engrave-serve`:

- `Settings` (`scoretk-engrave-serve/src/settings.rs`) holds the runtime
  settings and their bounds for **both** front ends. `Server::set` and the
  `scoretk_ffi_set_*` functions only parse their arguments and call it.
  `set hide-empty on|off` is available through the line protocol (including
  `scoretk_ffi_serve`); the direct C ABI has no separate setter.
- `Document` (`scoretk-engrave-serve/src/document.rs`) owns the engraver, the
  part list and one reusable grey buffer. `Document::open_with` does the same
  work for `open <w> <h> <path>` and `scoretk_ffi_open`.
- `Document::page_height` and `Document::page` share `content_bottom_of` and
  `image_height`: the height announced before rendering is exactly the height
  returned by rendering.
- `serve` (`scoretk-engrave-serve/src/serve.rs`) is the **single** line-protocol
  loop: the standalone binary connects it to stdin/stdout, and
  `scoretk_ffi_serve` connects it to two pipe descriptors. There is no second
  command dispatcher or reply formatter.

`crates/scoretk-ffi/tests/abi.rs` calls the exported functions on the host,
reads the same page through `Server` (line protocol) and asserts byte-for-byte
equality, including with scale 1.5, text 0.5, part 0 at 50 % and overlap 1. A
second test creates two real pipes, runs `scoretk_ffi_serve` in a thread, sends
`version`, `open`, `page 0` and `quit`, and compares the whole raw dialogue
(replies **and** page bytes) with the standalone `scoretk-engrave-serve`
binary built by the workspace.

## C API

The authoritative declarations are in
`crates/scoretk-ffi/include/scoretk.h`. Its leading comment contains a plain
declaration block that can be pasted into LuaJIT's `ffi.cdef` (no `#define`,
no preprocessor). Protocol correspondence:

| Line command | C function |
| --- | --- |
| `version` | `scoretk_ffi_version()` (static NUL-terminated string) |
| whole line protocol on two fds | `scoretk_ffi_serve(in_fd, out_fd)` → `0` on `quit`/EOF |
| `set scale <f>` / `set text <f>` | `scoretk_ffi_set_scale(ctx, f)` / `..._set_text(ctx, f)` |
| `set part <index> <percent>` / `set parts reset` | `scoretk_ffi_set_part` / `scoretk_ffi_set_parts_reset` |
| `set overlap <n>` | `scoretk_ffi_set_overlap(ctx, n)` |
| `set hide-empty on\|off` | line protocol only (same `Settings` in `scoretk_ffi_serve`) |
| `set transpose <n>` | line protocol only (same `Settings` in `scoretk_ffi_serve`) |
| `scores <path>` / `set ly-score <n>\|auto` | line protocol only (`Server::scores`, shared `Settings::ly_score`) |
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
LuaJIT. `scoretk_ffi_serve` has no context to store a message, so it reports a
panic as `ERR_INTERNAL` on stderr; I/O errors become `ERR_IO`. Neither of its
descriptors is closed and 0/1/2 are left alone — the caller keeps ownership.
`context_free` also guards against a panic in `Drop`. A context is
single-threaded (one forked child owns one context); the caller must not call
it concurrently and must not reuse the pointer after freeing it.

Settings follow the server rules: they affect every subsequent `open`, survive
a `close` and a reopen, and only `set_parts_reset` clears part overrides.
`scores <path>` replies `ok <n>` then one line per LilyPond `\score` candidate,
with `*` on the recommendation; the leading index of a line is the argument of
`set ly-score <n>`, and `set ly-score auto` restores the recommended score.
A non-LilyPond path is an `err` reply that changes nothing. Like `hide-empty`,
`ly-score` has no direct C setter: it is set in the line protocol and read from
the shared `Settings` by the next `open`. The
grey buffer is `w × H` bytes without padding, 0 = black, 255 = white. Its
height is at least the screen height given to `open` and grows when a system
is taller than the screen, exactly as in the line protocol.

## Building the Android libraries

```sh
nice -n 19 ionice -c3 scripts/build-ffi-android.sh          # four ABIs
nice -n 19 ionice -c3 scripts/build-ffi-android.sh arm64    # one ABI
# (also: armv7, x86, x86_64)
# -> target/android/arm64-v8a/libscoretk_ffi.so
# -> target/android/armeabi-v7a/libscoretk_ffi.so
# -> target/android/x86/libscoretk_ffi.so
# -> target/android/x86_64/libscoretk_ffi.so
```

The script re-execs itself in `nix develop .#android`, unless its marker
(`SCORETK_FFI_IN_NIX_ANDROID`) is already set: a pre-existing
`ANDROID_NDK_HOME` (as exported by GitHub runners) must **not** skip that
re-exec, otherwise `cargo` comes from the host's rustup and fails with E0463
because the Android std is missing. Inside the shell, `cargo` and `rustc` must
resolve under `/nix/store`. The `android` devShell carries its own rust-overlay
toolchain, built from `rust-toolchain.toml` in the same nixpkgs instance as the
SDK/NDK, with the `aarch64-linux-android`, `armv7-linux-androideabi`,
`i686-linux-android` and `x86_64-linux-android` std; `RUSTC`/`CARGO` point at
it explicitly and the shell hook puts its `bin` first on `PATH`. rustup is
never asked to install anything. The API 21 clang wrappers link all four
libraries, the size-oriented `android` Cargo profile inherits `dist` (LTO,
`opt-level = "s"`, stripping) and
keeps `panic = "unwind"` for `catch_unwind`. Builds run one ABI at a time. Each
output is stripped again with `llvm-strip`, checked with `file` and
`llvm-readelf -h/-d`: `DT_NEEDED` must stay within `libc.so`, `libdl.so`,
`libm.so`, `liblog.so`, and in practice only `libc`, `libdl` and `libm` are
present — no `libc++_shared.so` to ship. Measured on 2026-12-06 after adding
`serve` and the two x86 ABIs:

| ABI | Rust target | Bytes | `file` |
| --- | --- | ---: | --- |
| `arm64-v8a` | `aarch64-linux-android` | 5 388 328 | 64-bit ARM aarch64 |
| `armeabi-v7a` | `armv7-linux-androideabi` | 3 571 936 | 32-bit ARM EABI5 |
| `x86` | `i686-linux-android` | 5 868 696 | 32-bit Intel i386 |
| `x86_64` | `x86_64-linux-android` | 5 925 688 | 64-bit x86-64 |

## Building the static Linux servers

KOReader also runs on Linux readers: `scoretk-engrave-serve` is shipped as a
static musl process for the four architectures, from Kobo Mini (glibc 2.11.1)
to desktop x86_64.

```sh
nice -n 19 ionice -c3 scripts/build-engrave-serve-linux.sh all
# or: ... <armv7|aarch64|i686|x86_64> for one architecture
```

Each binary lands in `target/<triple>/release/scoretk-engrave-serve`:

| arch | Rust target | Bytes | `file` |
| --- | --- | ---: | --- |
| `armv7` | `armv7-unknown-linux-musleabihf` | 4 163 416 | 32-bit ARM EABI5, statically linked |
| `aarch64` | `aarch64-unknown-linux-musl` | 3 600 656 | ARM aarch64, statically linked |
| `i686` | `i686-unknown-linux-musl` | 4 496 752 | Intel i386, statically linked |
| `x86_64` | `x86_64-unknown-linux-musl` | 4 233 496 | x86-64, static-pie linked |

The script re-execs itself in `nix develop -c`: the musl std comes from
`rust-toolchain.toml` and rustc's own `rust-lld` is the linker, so no cross gcc
or zig is needed and rustup never installs anything. It uses `rust-lld` with
`-C link-self-contained=yes -C target-feature=+crt-static`; the `release` output
directory is kept while the size settings of `dist` (LTO, `opt-level = "s"`,
one codegen unit, strip) are passed as `CARGO_PROFILE_RELEASE_*` environment
overrides. Builds run one architecture at a time. Every output is checked with
`file` for both the expected architecture and static linking (`statically
linked` or `static-pie linked`). The host can execute the x86_64 binary, so the
script also sends the simplest line-protocol command:

```sh
printf 'version\n' | target/x86_64-unknown-linux-musl/release/scoretk-engrave-serve
# ok 0.1.0
```

`scripts/build-engrave-serve-kobo.sh` remains as a compatibility wrapper that
calls the `armv7` case; there is no duplicate build logic. All four Rust musl
targets are declared in `rust-toolchain.toml`, so the default and Android
devShells share the same toolchain source of truth.

## Real-device smoke test

```sh
scripts/test-ffi-android.sh       # SCORETK_FFI_DEVICE=serial to override
```

It compiles `crates/scoretk-ffi/tests/device_smoke.c` with the NDK clang,
pushes the library, the small dynamically linked binary and
`tests/corpus/v3/voices.mscx` into `/data/local/tmp/scoretk-ffi-smoke`, and
removes that directory on exit. Nothing is written elsewhere on the device.
The program checks three things:

1. direct ABI calls: one `open` + page-0 render into a caller-owned buffer,
   with size, times, FNV-1a checksum and eight 100-row band checksums;
2. a **forked child** owning two pipes: the parent only reads/writes the pipe
   descriptors, while the child calls `scoretk_ffi_serve(in, out)` and
   `_exit`s after `quit`. The parent checks `version`, `open`, the page header,
   the 480 000 payload bytes and its checksum;
3. resilience: a second child is killed with `SIGKILL` shortly after `page 0`
   (while rendering); the parent survives, `waitpid` reports
   `WIFSIGNALED && SIGKILL`, and the parent then exits normally.

Measured on `hibreak.y:5555` (arm64-v8a, API 34, NDK r30), 600 × 800 screen,
default settings, `v3/voices.mscx`, six pages: direct `open_ms=8`,
`render_ms=11`; forked serve `fork_pages=6` and the same FNV-1a as the direct
render and the host test; `kill9_signaled=1 parent_alive=1`. The host test
prints the same checksum and band checksums, and the two raw page images were
also compared byte for byte while investigating an initially wrong host FNV
seed. The expected checksum is now `b2099c11a44380c0` (beam anchors, header gap,
minimum measure width and outside ties, `docs/agents/engraving.md` § 140–145;
not re-run on the device). Before that, `95baa360fad1daf1` had changed from
`b8f377812d4b6157` with the normal-note stem anchors and hook anchors
(`docs/agents/engraving.md` § 139; page 0 checked on the image, not re-run on
a device). Before that it was `b8f377812d4b6157`, changed from
`eaad2ff7580b32c1` with the stroke widths read from the style
(`docs/agents/engraving.md` § 133; page 0 checked on the image, not re-run on
a device). Before that it was `eaad2ff7580b32c1`, changed from
`1afcb530a2ee3013` with the distance between the title frame and the first
staff (`docs/agents/engraving.md` § 122; page 0 checked on the image, not
re-run on a device). Before that it was `1afcb530a2ee3013`, changed from
`67c85884afa6b280` with the engraving batches of `docs/agents/engraving.md`
§ 111 to § 119, vertical spread gaps, bar and clef widths included (page 0 checked on the
image; not re-run on a device). Before that it was `67c85884afa6b280`, changed
from `06278dcb6325f6b6` with the engraving batches described in
`docs/agents/engraving.md` § 81 to § 110 (header margins, accidental and stem
spacing, exact justification, measure numbers, text sizes; not re-run on a
device). Before that it was `06278dcb6325f6b6`, changed from
`0104b120b9d0508c` when the bar line width became part of the measure width
(`engraving.md` § 80: page 0 of this 3.01 file keeps the same elements, moved
horizontally; not re-run on a device). Before that it was `0104b120b9d0508c`,
changed from `2e08be4efef3c8ce` with the style defaults of the writing version
(`v3/voices.mscx` is a 3.01 file, see `engraving.md` § 78; not re-run on a
device). Before that it was `2e08be4efef3c8ce`, changed from
`c9212e0ec314b366` with the port of `RestLayout` rest placement (merge
`99a3e25e`): rests move on page 0 and, the measure rest above the first staff
now being the topmost ink, the whole system is drawn 27 to 28 px lower
(verified on the images: once the old one is shifted, pixels differ only on
rests). The device values above predate this change. Before that it was
`c9212e0ec314b366`, changed from
`ebb667be4e5ca190` with commit `55bc3a67` (the system-initial bar line of page 0
now spans all visible staves instead of stopping at the second one; no other
SVG element differs). Before that it was `ebb667be4e5ca190`, changed from
`0f39292e6112a2f8` with the `squeeze` merge (`d706c196`, an overfull system is
compressed to the page: the single measure of page 0 no longer runs past the
staff end and its final bar line now closes the staves). Before that it was
`0f39292e6112a2f8`, changed from `95b13b3aed2bdd38` with commit `d8be2719` ("aligner les noms d'instruments sur
la largeur maximale des crochets"): the Trombone short name on the second
system of page 0 of `v3/voices.mscx` moved 26 px to the left (the Piano name,
which owns the bracket, and all notes, staves and brackets stayed identical,
verified by rendering page 0 before and after). Rebuild the Android library
before re-running the device smoke test. The single source of truth for the
expected value is `EXPECTED_PAGE0_FNV1A` in
`crates/scoretk-ffi/tests/abi.rs`, mirrored in `scripts/test-ffi-android.sh`.

## Plugin integration notes

- `dlopen` inside the forked child; the parent must never call the ABI. The
  child then either serves the line protocol with `scoretk_ffi_serve(in_fd,
  out_fd)` on the two inherited pipes (simplest replacement of the Kobo
  process), or calls the context functions directly. `scores`, `set ly-score`
  and `set hide-empty` are available only on the line-protocol path. It must
  `_exit` rather than return into the parent's Lua state.
- Re-forking after a crash starts from a fresh context and fresh settings, so
  the plugin must replay its `scale`, `text`, `part`/`parts reset`, `overlap`,
  `hide-empty`, `transpose` and `ly-score` settings before `open`, just as it already replays them
  over the line protocol after a server restart. `waitpid` on the child reports a
  `SIGKILL`/crash; the parent stays alive, as verified on the device.
- `scoretk_ffi_serve` does not close the pipe descriptors or touch 0/1/2: the
  parent keeps its own ends and can reopen a new child after a death.
- Allocate the page buffer only after `scoretk_ffi_page_height`; do not assume
  `w × screen_height`, since a tall system grows the image.
- Do not cache pages: the ABI renders into the caller's buffer and keeps only
  one internal buffer, reused by every page.

No new third-party crate or upstream datum is introduced, so `NOTICE` and
`docs/licences-tierces.md` are unchanged.
