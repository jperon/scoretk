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

//! Minimal C ABI for the engraver, for `dlopen` from LuaJIT FFI.
//!
//! On Android, KOReader cannot `execve` a helper from its own data directory
//! (API 29+), but `dlopen` of a packaged shared library is allowed. This ABI
//! exposes the same operations as the line protocol of
//! `scoretk-engrave-serve`: one context owns the settings and at most one
//! document; `open` replaces it, and a page is rendered into a grey 8-bit
//! buffer owned by the caller.
//!
//! Every entry point returns `0` or a positive count on success and a
//! **negative error code** on failure; the human-readable message is kept in
//! the context and read with [`scoretk_ffi_last_error`]. All entry points
//! catch panics, so none can unwind into LuaJIT. The same `Settings`,
//! `Document` and reader are used by the line server, which keeps the two
//! front ends byte-for-byte identical.
//!
//! The C declarations (also usable as a LuaJIT `ffi.cdef` string) are in
//! `include/scoretk.h`.

use std::any::Any;
use std::ffi::CStr;
use std::fs::File;
use std::io::BufReader;
use std::mem::ManuallyDrop;
use std::os::fd::FromRawFd;
use std::os::raw::{c_char, c_int, c_uint};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;

use scoretk_engrave_serve::{Document, Settings};

/// Success, or a positive count/height depending on the function.
pub const OK: c_int = 0;
/// No document is open (the command requires one).
pub const ERR_NO_DOCUMENT: c_int = -1;
/// A pointer, path, index or buffer size supplied by the caller is invalid.
pub const ERR_ARGUMENT: c_int = -2;
/// A setting or page index is out of its accepted range.
pub const ERR_RANGE: c_int = -3;
/// The score file could not be read.
pub const ERR_IO: c_int = -4;
/// The score format is unknown or cannot be read.
pub const ERR_FORMAT: c_int = -5;
/// Engraving or rendering the page failed.
pub const ERR_RENDER: c_int = -6;
/// A panic was caught at the ABI boundary.
pub const ERR_INTERNAL: c_int = -7;

/// NUL-terminated version string, valid for the lifetime of the library.
static VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "\0");
static EMPTY_ERROR: &[u8] = b"\0";

/// Opaque context. The C side only ever holds an incomplete `struct
/// scoretk_ffi_ctx *`; its layout is not part of the ABI.
pub struct Context {
    settings: Settings,
    document: Option<Document>,
    /// Last error, escaped to one NUL-terminated line; `b"\0"` when empty.
    error: Vec<u8>,
}

impl Default for Context {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            document: None,
            error: vec![0],
        }
    }
}

impl Context {
    /// Stores `message`, collapses line breaks (C callers and the log expect
    /// one line) and returns its error code.
    fn set_error(&mut self, message: impl AsRef<str>) -> c_int {
        let message = message.as_ref();
        let code = error_code(message);
        self.error.clear();
        // C strings are bytes: keep ASCII, fold line breaks into spaces and
        // replace non-ASCII by '?' rather than emitting invalid UTF-8 pieces.
        for ch in message.chars() {
            self.error.push(match ch {
                '\n' | '\r' | '\0' => b' ',
                other if other.is_ascii() => other as u8,
                _ => b'?',
            });
        }
        self.error.push(0);
        code
    }
}

/// Coarse classification of the text errors returned by the shared crate.
/// The message itself is always preserved in `last_error`.
fn error_code(message: &str) -> c_int {
    if message.starts_with("no document open") {
        ERR_NO_DOCUMENT
    } else if message.contains("cannot read") || message.contains("cannot write") {
        ERR_IO
    } else if message.contains("unsupported input format") {
        ERR_FORMAT
    } else if message.starts_with("invalid")
        || message.contains("overflow")
        || message.contains("unknown setting")
    {
        ERR_ARGUMENT
    } else if message.contains("out of range") || message.contains("expected ") {
        ERR_RANGE
    } else if message.contains("cannot engrave") || message.contains("page buffer") {
        ERR_RENDER
    } else {
        ERR_INTERNAL
    }
}

fn panic_text(payload: &(dyn Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "unknown panic".to_owned()
    }
}

/// Runs `$body` with `&mut Context`, returning a C status code.
///
/// A NULL context, a panic and an error returned by the body all become a
/// negative code; the context always carries a one-line message. Only the
/// pointer itself is trusted here: every other argument is checked in the
/// body, inside the `catch_unwind`.
macro_rules! guarded {
    ($raw:expr, $ctx:ident, $body:expr) => {{
        let raw = $raw;
        if raw.is_null() {
            return ERR_ARGUMENT;
        }
        // `$ctx` comes from the call site so the body's uses resolve here.
        let $ctx = &mut *raw;
        let outcome = catch_unwind(AssertUnwindSafe(|| -> Result<c_int, c_int> { $body }));
        match outcome {
            Ok(Ok(value)) => {
                $ctx.error.clear();
                $ctx.error.push(0);
                value
            }
            Ok(Err(code)) => code,
            Err(payload) => $ctx.set_error(format!("internal error: {}", panic_text(&*payload))),
        }
    }};
}

/// Returns the library version (`0.1.0`) as a static NUL-terminated string.
/// Never NULL and never needs freeing.
#[no_mangle]
pub extern "C" fn scoretk_ffi_version() -> *const c_char {
    VERSION.as_ptr() as *const c_char
}

/// Runs the exact line protocol of `scoretk-engrave-serve` on two descriptors
/// supplied by the caller, until `quit` or EOF. This is what the forked
/// KOReader child calls: the parent only keeps the two pipe ends and never
/// touches the ABI itself.
///
/// Returns [`OK`] on a clean `quit`/EOF, a negative code on an I/O error or a
/// caught panic. Diagnostics go to stderr, never to `out_fd` (the protocol
/// owns that descriptor). Neither descriptor is closed and 0/1/2 are left
/// alone: the caller keeps ownership of both ends.
///
/// # Safety
/// `in_fd` and `out_fd` must be valid, open descriptors readable and writable
/// respectively, and must not be the standard streams unless that is intended.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_serve(in_fd: c_int, out_fd: c_int) -> c_int {
    if in_fd < 0 || out_fd < 0 {
        return ERR_ARGUMENT;
    }
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        // `ManuallyDrop` prevents `File` from closing the caller's fds; only
        // the borrows are used by the shared protocol loop.
        let input = ManuallyDrop::new(File::from_raw_fd(in_fd));
        let output = ManuallyDrop::new(File::from_raw_fd(out_fd));
        scoretk_engrave_serve::serve(BufReader::new(&*input), &*output)
    }));
    match outcome {
        Ok(Ok(())) => OK,
        Ok(Err(error)) => {
            eprintln!("scoretk-ffi: serve: {error}");
            ERR_IO
        }
        Err(payload) => {
            eprintln!(
                "scoretk-ffi: serve: internal error: {}",
                panic_text(&*payload)
            );
            ERR_INTERNAL
        }
    }
}

/// Returns the last error of `ctx` as a static NUL-terminated string, or an
/// empty string after a successful call. Never NULL and never needs freeing;
/// the pointer stays valid until the context is freed.
///
/// # Safety
/// `ctx` must be NULL or a live context returned by `context_new` and not yet freed.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_last_error(ctx: *mut Context) -> *const c_char {
    if ctx.is_null() {
        return EMPTY_ERROR.as_ptr() as *const c_char;
    }
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let ctx = &*ctx;
        if ctx.error.is_empty() {
            EMPTY_ERROR.as_ptr()
        } else {
            ctx.error.as_ptr()
        }
    }));
    outcome.unwrap_or(EMPTY_ERROR.as_ptr()) as *const c_char
}

/// Allocates a context holding default settings and no open document.
/// Returns NULL on allocation failure; free with [`scoretk_ffi_context_free`].
#[no_mangle]
pub extern "C" fn scoretk_ffi_context_new() -> *mut Context {
    catch_unwind(AssertUnwindSafe(|| {
        Box::into_raw(Box::new(Context::default()))
    }))
    .unwrap_or(ptr::null_mut())
}

/// Frees a context and its open document. Passing NULL is a no-op; passing a
/// pointer twice is undefined, like `free`.
///
/// # Safety
/// `ctx` must be NULL or a live context returned by `context_new`; it must not be used or freed again afterwards.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_context_free(ctx: *mut Context) {
    if ctx.is_null() {
        return;
    }
    // Nothing can report an error after the context is gone, but a panic in
    // `Drop` still must not unwind into the caller.
    let _ = catch_unwind(AssertUnwindSafe(|| drop(Box::from_raw(ctx))));
}

/// Sets the staff-size multiplier for every subsequent `open` (`set scale`).
/// Accepted range: 0.07..=3.0 (default 1.0).
///
/// # Safety
/// `ctx` must be a live, unfreed context pointer.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_set_scale(ctx: *mut Context, scale: f64) -> c_int {
    guarded!(ctx, ctx, {
        match ctx.settings.set_scale(scale) {
            Ok(()) => Ok(OK),
            Err(message) => Err(ctx.set_error(message)),
        }
    })
}

/// Sets the text-style multiplier for every subsequent `open` (`set text`).
/// Accepted range: 0.1..=3.0 (default 1.0); the staff size is unchanged.
///
/// # Safety
/// `ctx` must be a live, unfreed context pointer.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_set_text(ctx: *mut Context, text_scale: f64) -> c_int {
    guarded!(ctx, ctx, {
        match ctx.settings.set_text(text_scale) {
            Ok(()) => Ok(OK),
            Err(message) => Err(ctx.set_error(message)),
        }
    })
}

/// Sets one part's runtime size (`set part <index> <percent>`), 0-based index,
/// 10..=300 percent; 100 removes the override. Applies to the next `open`.
///
/// # Safety
/// `ctx` must be a live, unfreed context pointer.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_set_part(
    ctx: *mut Context,
    index: c_uint,
    percent: c_int,
) -> c_int {
    guarded!(ctx, ctx, {
        match ctx.settings.set_part(index as usize, percent) {
            Ok(()) => Ok(OK),
            Err(message) => Err(ctx.set_error(message)),
        }
    })
}

/// Clears every part override (`set parts reset`) for subsequent `open`s.
///
/// # Safety
/// `ctx` must be a live, unfreed context pointer.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_set_parts_reset(ctx: *mut Context) -> c_int {
    guarded!(ctx, ctx, {
        ctx.settings.reset_parts();
        Ok(OK)
    })
}

/// Sets the number of systems repeated at the top of the next page
/// (`set overlap`), 0..=8 (default 0), for subsequent `open`s.
///
/// # Safety
/// `ctx` must be a live, unfreed context pointer.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_set_overlap(ctx: *mut Context, overlap: c_uint) -> c_int {
    guarded!(ctx, ctx, {
        match ctx.settings.set_overlap(overlap as usize) {
            Ok(()) => Ok(OK),
            Err(message) => Err(ctx.set_error(message)),
        }
    })
}

/// Reads `path` and engraves it for a `width × height` screen with the
/// settings in force. The previous document, if any, is dropped first.
/// Returns the number of pages on success (`>= 1`).
///
/// # Safety
/// `ctx` must be a live context; `path` must be NULL or a valid NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_open(
    ctx: *mut Context,
    width: u32,
    height: u32,
    path: *const c_char,
) -> c_int {
    guarded!(ctx, ctx, {
        if path.is_null() {
            return Err(ctx.set_error("invalid path: NULL"));
        }
        let path = match CStr::from_ptr(path).to_str() {
            Ok(path) => path,
            Err(_) => return Err(ctx.set_error("invalid path: not UTF-8")),
        };
        ctx.document = None;
        match ctx.settings.open(path, width, height) {
            Ok(document) => {
                let pages = document.page_count();
                ctx.document = Some(document);
                Ok(pages as c_int)
            }
            Err(message) => Err(ctx.set_error(message)),
        }
    })
}

/// Closes the open document and releases all its engraving memory. Calling
/// this twice is harmless.
///
/// # Safety
/// `ctx` must be a live, unfreed context pointer.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_close(ctx: *mut Context) -> c_int {
    guarded!(ctx, ctx, {
        ctx.document = None;
        Ok(OK)
    })
}

/// Returns the page count of the open document (`>= 0`).
///
/// # Safety
/// `ctx` must be a live, unfreed context pointer.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_page_count(ctx: *mut Context) -> c_int {
    guarded!(ctx, ctx, {
        let Some(document) = ctx.document.as_ref() else {
            return Err(ctx.set_error("no document open"));
        };
        Ok(document.page_count() as c_int)
    })
}

/// Returns the number of parts of the open document (`>= 0`), in the order
/// used by [`scoretk_ffi_set_part`].
///
/// # Safety
/// `ctx` must be a live, unfreed context pointer.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_parts_count(ctx: *mut Context) -> c_int {
    guarded!(ctx, ctx, {
        let Some(document) = ctx.document.as_ref() else {
            return Err(ctx.set_error("no document open"));
        };
        Ok(document.parts().len() as c_int)
    })
}

/// Copies the name of part `index` into `name` (truncated to `name_len - 1`
/// bytes and always NUL-terminated when `name_len > 0`). Returns the part's
/// index on success, a negative code otherwise.
///
/// # Safety
/// `ctx` must be a live context; `name` must be NULL or point to at least `name_len` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_part(
    ctx: *mut Context,
    index: c_uint,
    name: *mut c_char,
    name_len: usize,
) -> c_int {
    guarded!(ctx, ctx, {
        if name.is_null() && name_len > 0 {
            return Err(ctx.set_error("invalid part name buffer: NULL"));
        }
        let part = {
            let Some(document) = ctx.document.as_ref() else {
                return Err(ctx.set_error("no document open"));
            };
            document.parts().get(index as usize).cloned()
        };
        let Some(part) = part else {
            return Err(ctx.set_error(format!(
                "part {index} out of range (document has {} parts)",
                ctx.document.as_ref().map_or(0, |doc| doc.parts().len())
            )));
        };
        if name_len > 0 {
            let capacity = name_len - 1;
            let mut length = capacity.min(part.name.len());
            // Never cut a UTF-8 sequence in the middle: shrink to a boundary.
            while length > 0 && !part.name.is_char_boundary(length) {
                length -= 1;
            }
            ptr::copy_nonoverlapping(part.name.as_ptr(), name as *mut u8, length);
            *name.add(length) = 0;
        }
        Ok(part.index as c_int)
    })
}

/// Writes the 1-based first and last measure drawn on `page` and the total
/// number of measures into the three out-parameters. No page is rendered.
///
/// # Safety
/// `ctx` must be a live context; `first`, `last` and `total` must be NULL or point to writable `int`s.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_measures(
    ctx: *mut Context,
    page: c_uint,
    first: *mut c_int,
    last: *mut c_int,
    total: *mut c_int,
) -> c_int {
    guarded!(ctx, ctx, {
        if first.is_null() || last.is_null() || total.is_null() {
            return Err(ctx.set_error("invalid measure output pointer: NULL"));
        }
        // The inner block ends the document borrow before any error write.
        let outcome = {
            let Some(document) = ctx.document.as_ref() else {
                return Err(ctx.set_error("no document open"));
            };
            match document.page_measures(page as usize) {
                Some(values) => Ok(values),
                None => Err(format!(
                    "page {page} out of range (document has {} pages)",
                    document.page_count()
                )),
            }
        };
        let (first_value, last_value, total_value) = match outcome {
            Ok(values) => values,
            Err(message) => return Err(ctx.set_error(message)),
        };
        *first = first_value as c_int;
        *last = last_value as c_int;
        *total = total_value as c_int;
        Ok(OK)
    })
}

/// Returns the engraved pixel height `H` of `page`, without rendering it.
/// `H >= height` given to `open`; the caller allocates `width × H` bytes
/// before calling [`scoretk_ffi_render_page`].
///
/// # Safety
/// `ctx` must be a live, unfreed context pointer.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_page_height(ctx: *mut Context, page: c_uint) -> c_int {
    guarded!(ctx, ctx, {
        let outcome = {
            let Some(document) = ctx.document.as_ref() else {
                return Err(ctx.set_error("no document open"));
            };
            document.page_height(page as usize)
        };
        match outcome {
            Ok(height) => Ok(height as c_int),
            Err(message) => Err(ctx.set_error(message)),
        }
    })
}

/// Renders `page` into `buffer`, a caller-owned grey 8-bit image of
/// `width × H` bytes (0 = black, 255 = white, row pitch `width`). `H` is the
/// value returned by [`scoretk_ffi_page_height`]. Returns `H` on success.
///
/// # Safety
/// `ctx` must be a live context; `buffer` must be NULL or point to at least `buffer_len` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn scoretk_ffi_render_page(
    ctx: *mut Context,
    page: c_uint,
    buffer: *mut u8,
    buffer_len: usize,
) -> c_int {
    guarded!(ctx, ctx, {
        // The inner closure owns the document borrow; its `String` errors are
        // converted to codes and messages only after the borrow has ended.
        let outcome = (|| -> Result<usize, String> {
            let document = ctx
                .document
                .as_mut()
                .ok_or_else(|| "no document open".to_owned())?;
            let (width, _) = document.dimensions();
            let height = document.page_height(page as usize)?;
            let bytes = width
                .checked_mul(height)
                .ok_or_else(|| "page size overflow".to_owned())?;
            if buffer.is_null() || buffer_len < bytes {
                return Err(format!(
                    "invalid page buffer: expected {bytes} bytes, got {buffer_len}"
                ));
            }
            let (image, image_height) = document.page(page as usize)?;
            if image.len() != bytes {
                return Err("page buffer size changed".to_owned());
            }
            ptr::copy_nonoverlapping(image.as_ptr(), buffer, bytes);
            Ok(image_height)
        })();
        match outcome {
            Ok(height) => Ok(height as c_int),
            Err(message) => Err(ctx.set_error(message)),
        }
    })
}
