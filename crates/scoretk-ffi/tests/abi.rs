// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published by
// the Free Software Foundation.
//
// This program is distributed in the hope that it will be useful, but WITHOUT
// ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
// FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for
// more details.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see the LICENSE file at the root of this repository or
// <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Host tests of the exported C functions.
//!
//! The same `Settings` and `Document` are reached through the line protocol
//! of `scoretk-engrave-serve`; a page produced by both front ends must be
//! byte-for-byte identical.

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::raw::{c_int, c_uint};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;

use scoretk_engrave_serve::Server;
use scoretk_ffi::{
    scoretk_ffi_context_new, scoretk_ffi_version, Context, ERR_ARGUMENT, ERR_IO, ERR_NO_DOCUMENT,
    ERR_RANGE, OK,
};

const WIDTH: u32 = 600;
const HEIGHT: u32 = 800;

/// FNV-1a of page 0 of `v3/voices.mscx` at 600 × 800, default settings.
///
/// The rests of page 0 moved with the port of `RestLayout` rest placement
/// (merge `99a3e25e`): measure rests of a staff holding several voices move
/// away from the other voices by whole lines, a measure rest hangs from its
/// line and a quarter rest of the last staff sits lower. The measure rest now
/// above the first staff is the topmost ink, so the whole system is drawn
/// 27 to 28 px lower. Verified by rendering page 0 at `609633da` and after that
/// merge and comparing the images: once the old one is shifted by that offset
/// (1 px tolerance), pixels differ only on rests.
///
/// Earlier, the system-initial bar line changed with commit `55bc3a67` ("draw one
/// system-initial bar line across all visible staves"): on page 0 it used to
/// end at the second staff and now reaches the last one (SVG height
/// 14439 → 28783, same x and y). Verified by rendering page 0 at `b998e21d`
/// and after that commit and comparing both the SVG (this one element differs)
/// and the images (pixels differ only in x 198..200, y 492..688).
///
/// Before that, the engraving of instrument names changed with commit `d8be2719`
/// ("aligner les noms d'instruments sur la largeur maximale des crochets"): a
/// name is now shifted left by the system's maximum bracket width instead of the
/// staff's own brackets, so a name on a staff covered by a bracket defined
/// above it clears that bracket. On this page only the Trombone short name on
/// the second system moved, 26 px to the left (x 54..184 → 28..158, y
/// 649..670); the Piano name (which owns the bracket) and all notes, staves
/// and brackets are unchanged. Verified by rendering page 0 before and after
/// that commit and comparing the images.
/// Then `0104b120b9d0508c` to `06278dcb6325f6b6` when the bar line width became
/// part of the measure (`engraving.md` § 80): same elements, moved in x.
/// The passage from `06278dcb6325f6b6` to the current value comes from the
/// engraving batches described in `docs/agents/engraving.md` § 81 to § 110
/// (header margins, accidental and stem spacing, exact justification, measure
/// numbers, text sizes); not re-run on a device.
/// Then `67c85884afa6b280` to `1afcb530a2ee3013` with the batches of § 111 to
/// § 119 (vertical spread gaps, bar and clef widths), to `eaad2ff7580b32c1` with
/// § 122 (distance between the title frame and the first staff), and to the
/// value with § 133 (stroke widths read from the style), then with § 139
/// (normal-note stem SMuFL anchors and hook anchors); page 0 checked on the
/// image, not re-run on a device.
/// `scripts/test-ffi-android.sh` compares the device checksum with this one.
const EXPECTED_PAGE0_FNV1A: u64 = 0x95ba_a360_fad1_daf1;

// The exported functions are `unsafe extern "C"` (their pointers have C
// preconditions). These thin wrappers keep the tests readable while still
// going through the exact exported symbols, and check them in one place.
mod ffi {
    use super::*;

    pub fn serve(in_fd: c_int, out_fd: c_int) -> c_int {
        unsafe { scoretk_ffi::scoretk_ffi_serve(in_fd, out_fd) }
    }
    pub fn last_error(ctx: *mut Context) -> *const std::os::raw::c_char {
        unsafe { scoretk_ffi::scoretk_ffi_last_error(ctx) }
    }
    pub fn context_free(ctx: *mut Context) {
        unsafe { scoretk_ffi::scoretk_ffi_context_free(ctx) }
    }
    pub fn set_scale(ctx: *mut Context, value: f64) -> c_int {
        unsafe { scoretk_ffi::scoretk_ffi_set_scale(ctx, value) }
    }
    pub fn set_text(ctx: *mut Context, value: f64) -> c_int {
        unsafe { scoretk_ffi::scoretk_ffi_set_text(ctx, value) }
    }
    pub fn set_part(ctx: *mut Context, index: c_uint, percent: c_int) -> c_int {
        unsafe { scoretk_ffi::scoretk_ffi_set_part(ctx, index, percent) }
    }
    pub fn set_parts_reset(ctx: *mut Context) -> c_int {
        unsafe { scoretk_ffi::scoretk_ffi_set_parts_reset(ctx) }
    }
    pub fn set_overlap(ctx: *mut Context, value: c_uint) -> c_int {
        unsafe { scoretk_ffi::scoretk_ffi_set_overlap(ctx, value) }
    }
    pub fn open(ctx: *mut Context, w: u32, h: u32, path: *const std::os::raw::c_char) -> c_int {
        unsafe { scoretk_ffi::scoretk_ffi_open(ctx, w, h, path) }
    }
    pub fn close(ctx: *mut Context) -> c_int {
        unsafe { scoretk_ffi::scoretk_ffi_close(ctx) }
    }
    pub fn page_count(ctx: *mut Context) -> c_int {
        unsafe { scoretk_ffi::scoretk_ffi_page_count(ctx) }
    }
    pub fn parts_count(ctx: *mut Context) -> c_int {
        unsafe { scoretk_ffi::scoretk_ffi_parts_count(ctx) }
    }
    pub fn part(
        ctx: *mut Context,
        index: c_uint,
        name: *mut std::os::raw::c_char,
        len: usize,
    ) -> c_int {
        unsafe { scoretk_ffi::scoretk_ffi_part(ctx, index, name, len) }
    }
    pub fn measures(
        ctx: *mut Context,
        page: c_uint,
        first: *mut c_int,
        last: *mut c_int,
        total: *mut c_int,
    ) -> c_int {
        unsafe { scoretk_ffi::scoretk_ffi_measures(ctx, page, first, last, total) }
    }
    pub fn page_height(ctx: *mut Context, page: c_uint) -> c_int {
        unsafe { scoretk_ffi::scoretk_ffi_page_height(ctx, page) }
    }
    pub fn render_page(ctx: *mut Context, page: c_uint, buffer: *mut u8, len: usize) -> c_int {
        unsafe { scoretk_ffi::scoretk_ffi_render_page(ctx, page, buffer, len) }
    }
}

fn corpus(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus")
        .join(relative)
}

extern "C" {
    fn pipe(fds: *mut c_int) -> c_int;
}

/// Two real unidirectional pipes; the returned `OwnedFd`s close them on drop.
fn pipe_pair() -> (OwnedFd, OwnedFd) {
    let mut fds = [0 as c_int; 2];
    assert_eq!(unsafe { pipe(fds.as_mut_ptr()) }, 0, "pipe failed");
    unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) }
}

/// The standalone helper built by the workspace, or the path given by the
/// caller. A `cargo test -p scoretk-ffi` alone does not build that binary.
fn server_binary() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("SCORETK_ENGRAVE_SERVE") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    // Cargo places integration tests under target/debug/build/<pkg>/<hash>/out;
    // walk up until the workspace's binary is found.
    let executable = std::env::current_exe().ok()?;
    executable
        .ancestors()
        .map(|dir| dir.join("scoretk-engrave-serve"))
        .find(|candidate| candidate.is_file())
}

/// Locates the `ok <count> <height>` reply in a raw protocol dialogue.
fn page_from_dialogue(out: &[u8]) -> (Vec<u8>, usize) {
    let mut offset = 0;
    loop {
        let end = out[offset..]
            .iter()
            .position(|byte| *byte == b'\n')
            .unwrap()
            + offset;
        let line = std::str::from_utf8(&out[offset..end]).unwrap();
        if let Some(values) = line.strip_prefix("ok ") {
            let mut fields = values.split(' ');
            if let (Some(count), Some(height), None) = (fields.next(), fields.next(), fields.next())
            {
                if let (Ok(count), Ok(height)) = (count.parse::<usize>(), height.parse::<usize>()) {
                    if count == WIDTH as usize * height {
                        return (out[end + 1..].to_vec(), height);
                    }
                }
            }
        }
        offset = end + 1;
    }
}

struct Ctx(*mut Context);

impl Ctx {
    fn new() -> Self {
        let ctx = scoretk_ffi_context_new();
        assert!(!ctx.is_null(), "context allocation failed");
        Self(ctx)
    }

    fn as_ptr(&self) -> *mut Context {
        self.0
    }

    fn error(&self) -> String {
        unsafe { CStr::from_ptr(ffi::last_error(self.0)) }
            .to_string_lossy()
            .into_owned()
    }
}

impl Drop for Ctx {
    fn drop(&mut self) {
        ffi::context_free(self.0)
    }
}

fn c_path(path: &Path) -> CString {
    CString::new(path.to_str().expect("UTF-8 fixture path")).unwrap()
}

fn open(ctx: &Ctx, path: &Path) -> c_int {
    let path = c_path(path);
    ffi::open(ctx.as_ptr(), WIDTH, HEIGHT, path.as_ptr())
}

/// Renders one page through the exported functions, exactly as a C caller
/// does: query `H`, allocate `w × H` bytes, render into them.
fn ffi_page(ctx: &Ctx, page: u32) -> (Vec<u8>, usize) {
    let height = ffi::page_height(ctx.as_ptr(), page);
    assert!(height > 0, "page_height({page}): {}", ctx.error());
    let height = height as usize;
    let mut bytes = vec![0u8; WIDTH as usize * height];
    let rendered = ffi::render_page(ctx.as_ptr(), page, bytes.as_mut_ptr(), bytes.len());
    assert_eq!(rendered as usize, height, "render_page: {}", ctx.error());
    (bytes, height)
}

/// Same page through the actual line server (settings lines, `open`, `page`).
fn serve_page(path: &Path, settings: &[&str], page: usize) -> (Vec<u8>, usize) {
    let mut out = Vec::new();
    {
        let mut server = Server::new(&mut out);
        for line in settings {
            assert!(server.handle_line(line).unwrap(), "setting {line}");
        }
        assert!(server
            .handle_line(&format!("open {WIDTH} {HEIGHT} {}", path.display()))
            .unwrap());
        assert!(server.handle_line(&format!("page {page}")).unwrap());
    }
    // There is one `ok` line per setting plus `ok <pages>` from open; the
    // page header is the first `ok <count> <height>` with a consistent count.
    let mut offset = 0;
    let (header, payload_at) = loop {
        let end = out[offset..]
            .iter()
            .position(|byte| *byte == b'\n')
            .unwrap()
            + offset;
        let line = std::str::from_utf8(&out[offset..end]).unwrap();
        let mut fields = line.split(' ');
        if fields.next() == Some("ok") {
            if let (Some(count), Some(height), None) = (fields.next(), fields.next(), fields.next())
            {
                if let (Ok(count), Ok(height)) = (count.parse::<usize>(), height.parse::<usize>()) {
                    if count == WIDTH as usize * height {
                        break (line, end + 1);
                    }
                }
            }
        }
        offset = end + 1;
    };
    let mut fields = header.split(' ');
    fields.next();
    let count: usize = fields.next().unwrap().parse().unwrap();
    let height: usize = fields.next().unwrap().parse().unwrap();
    let bytes = out[payload_at..].to_vec();
    assert_eq!(count, WIDTH as usize * height);
    assert_eq!(bytes.len(), count);
    (bytes, height)
}

#[test]
fn c_abi_matches_the_line_protocol_byte_for_byte() {
    let path = corpus("v3/voices.mscx");
    let ctx = Ctx::new();
    let pages = open(&ctx, &path);
    assert!(pages > 0, "open: {}", ctx.error());
    assert_eq!(pages, ffi::page_count(ctx.as_ptr()));

    for page in 0..pages as u32 {
        let (image, height) = ffi_page(&ctx, page);
        let (reference, reference_height) = serve_page(&path, &[], page as usize);
        assert_eq!(height, reference_height, "page {page} height differs");
        assert_eq!(image, reference, "page {page} differs byte for byte");
    }

    assert_eq!(ffi::close(ctx.as_ptr()), OK);
    assert_eq!(ffi::page_count(ctx.as_ptr()), ERR_NO_DOCUMENT);
    assert_eq!(ctx.error(), "no document open");
}

#[test]
fn shared_settings_produce_the_same_pages_as_the_line_protocol() {
    let path = corpus("v3/voices.mscx");
    let settings = [
        "set scale 1.5",
        "set text 0.5",
        "set part 0 50",
        "set overlap 1",
    ];
    let ctx = Ctx::new();
    for (code, value) in [
        (ffi::set_scale(ctx.as_ptr(), 1.5), "scale"),
        (ffi::set_text(ctx.as_ptr(), 0.5), "text"),
        (ffi::set_part(ctx.as_ptr(), 0, 50), "part"),
        (ffi::set_overlap(ctx.as_ptr(), 1), "overlap"),
    ] {
        assert_eq!(code, OK, "{value}: {}", ctx.error());
    }
    let pages = open(&ctx, &path);
    assert!(pages > 0, "open: {}", ctx.error());

    for page in 0..pages as u32 {
        let (image, height) = ffi_page(&ctx, page);
        let (reference, reference_height) = serve_page(&path, &settings, page as usize);
        assert_eq!(height, reference_height, "page {page} height differs");
        assert_eq!(image, reference, "page {page} differs byte for byte");
    }

    // Part names and measure ordinals come from the same shared document.
    let count = ffi::parts_count(ctx.as_ptr());
    assert_eq!(count, 2, "{}", ctx.error());
    let mut name = [0i8; 64];
    for index in 0..count as u32 {
        assert_eq!(
            ffi::part(ctx.as_ptr(), index, name.as_mut_ptr(), name.len()),
            index as c_int,
            "{}",
            ctx.error()
        );
        let name = unsafe { CStr::from_ptr(name.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        assert!(!name.is_empty());
    }
    let (mut first, mut last, mut total) = (0, 0, 0);
    assert_eq!(
        ffi::measures(ctx.as_ptr(), 0, &mut first, &mut last, &mut total),
        OK,
        "{}",
        ctx.error()
    );
    assert!(first >= 1 && last >= first && total >= last);
}

#[test]
fn errors_are_codes_with_messages_and_never_panic() {
    let ctx = Ctx::new();
    assert_eq!(
        unsafe { CStr::from_ptr(scoretk_ffi_version()) }.to_string_lossy(),
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(ffi::page_count(ctx.as_ptr()), ERR_NO_DOCUMENT);
    assert_eq!(ctx.error(), "no document open");
    assert_eq!(ffi::page_height(ctx.as_ptr(), 0), ERR_NO_DOCUMENT);
    assert_eq!(ffi::parts_count(ctx.as_ptr()), ERR_NO_DOCUMENT);

    assert_eq!(ffi::set_scale(ctx.as_ptr(), 3.1), ERR_RANGE);
    assert!(ctx.error().contains("out of range"), "{}", ctx.error());
    assert_eq!(ffi::set_text(ctx.as_ptr(), f64::NAN), ERR_RANGE);
    assert_eq!(ffi::set_part(ctx.as_ptr(), 0, 9), ERR_RANGE);
    assert_eq!(ffi::set_overlap(ctx.as_ptr(), 9), ERR_RANGE);
    assert_eq!(ffi::set_parts_reset(ctx.as_ptr()), OK);
    assert_eq!(ctx.error(), "");

    assert_eq!(
        ffi::open(ctx.as_ptr(), WIDTH, HEIGHT, std::ptr::null()),
        ERR_ARGUMENT
    );
    let missing = CString::new("/nonexistent/scoretk-ffi-test.mscx").unwrap();
    assert_eq!(
        ffi::open(ctx.as_ptr(), WIDTH, HEIGHT, missing.as_ptr()),
        ERR_IO,
        "{}",
        ctx.error()
    );
    assert!(ctx.error().starts_with("cannot read"), "{}", ctx.error());

    let path = corpus("v3/voices.mscx");
    assert!(open(&ctx, &path) > 0, "{}", ctx.error());
    let (mut first, mut last, mut total) = (0, 0, 0);
    assert_eq!(
        ffi::measures(ctx.as_ptr(), 999, &mut first, &mut last, &mut total),
        ERR_RANGE,
        "{}",
        ctx.error()
    );
    assert!(ctx.error().contains("out of range"), "{}", ctx.error());
    assert_eq!(ffi::page_height(ctx.as_ptr(), 999), ERR_RANGE);

    let short = [0u8; 8];
    assert_eq!(
        ffi::render_page(ctx.as_ptr(), 0, short.as_ptr() as *mut u8, 8),
        ERR_ARGUMENT,
        "{}",
        ctx.error()
    );
    assert!(
        ctx.error().contains("invalid page buffer"),
        "{}",
        ctx.error()
    );

    // Context-related NULL arguments are errors, not crashes.
    assert_eq!(ffi::set_scale(std::ptr::null_mut(), 1.0), ERR_ARGUMENT);
    assert_eq!(ffi::close(ctx.as_ptr()), OK, "{}", ctx.error());
    assert_eq!(ffi::close(ctx.as_ptr()), OK);
    ffi::context_free(std::ptr::null_mut());
}

/// FNV-1a of a page image, as computed by the Android smoke test.
fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[test]
fn host_checksum_for_device_smoke() {
    let ctx = Ctx::new();
    assert!(open(&ctx, &corpus("v3/voices.mscx")) > 0, "{}", ctx.error());
    let (bytes, height) = ffi_page(&ctx, 0);
    assert_eq!(checksum(&bytes), EXPECTED_PAGE0_FNV1A);
    println!(
        "scoretk-ffi host: bytes={} height={} fnv1a={:016x}",
        bytes.len(),
        height,
        checksum(&bytes)
    );
    for band in 0..8 {
        let row = band * 100 * WIDTH as usize;
        println!(
            "band[{band}]={:016x}",
            checksum(&bytes[row..row + 100 * WIDTH as usize])
        );
    }
}

#[test]
fn serve_on_pipes_matches_the_standalone_server_byte_for_byte() {
    let Some(binary) = server_binary() else {
        eprintln!("skipping: scoretk-engrave-serve binary not built; run cargo test --workspace");
        return;
    };
    let path = corpus("v3/voices.mscx");
    let commands = format!(
        "version\nopen {WIDTH} {HEIGHT} {}\npage 0\nquit\n",
        path.display()
    );

    // The thread owns the child's pipe ends: when `serve` returns on `quit`,
    // dropping them closes the reply pipe and the parent's read ends.
    let (command_read, command_write) = pipe_pair();
    let (reply_read, reply_write) = pipe_pair();
    let served =
        thread::spawn(move || ffi::serve(command_read.as_raw_fd(), reply_write.as_raw_fd()));
    let mut writer = File::from(command_write);
    writer.write_all(commands.as_bytes()).unwrap();
    writer.flush().unwrap();
    drop(writer);
    let mut from_abi = Vec::new();
    File::from(reply_read).read_to_end(&mut from_abi).unwrap();
    assert_eq!(served.join().unwrap(), OK);

    let mut child = Command::new(binary)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(commands.as_bytes())
        .unwrap();
    let mut from_binary = Vec::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_end(&mut from_binary)
        .unwrap();
    assert!(child.wait().unwrap().success());

    assert_eq!(
        from_abi, from_binary,
        "the C ABI's serve loop must be the standalone server's byte-for-byte"
    );
    let (bytes, height) = page_from_dialogue(&from_abi);
    assert_eq!(height, HEIGHT as usize);
    assert_eq!(bytes.len(), WIDTH as usize * height);
    assert_eq!(checksum(&bytes), EXPECTED_PAGE0_FNV1A);
}
