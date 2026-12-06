/*
 * SPDX-License-Identifier: GPL-3.0-only
 *
 * Copyright (C) 2026 jperon
 *
 * This program is free software: you can redistribute it and/or modify it
 * under the terms of the GNU General Public License version 3 as published by
 * the Free Software Foundation.
 *
 * This program is distributed in the hope that it will be useful, but WITHOUT
 * ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
 * FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for
 * more details.
 *
 * You should have received a copy of the GNU General Public License along with
 * this program. If not, see the LICENSE file at the root of this repository or
 * <https://www.gnu.org/licenses/gpl-3.0.html>.
 */

/*
 * Minimal C ABI of libscoretk_ffi.so (scoretk crate scoretk-ffi).
 *
 * It mirrors the line protocol of `scoretk-engrave-serve`: one context owns
 * the settings and at most one open document. Every operation returns 0 or a
 * positive count/height on success and a negative code on failure; the
 * matching one-line message is read with scoretk_ffi_last_error(). No panic
 * crosses this boundary.
 *
 * Typical sequence:
 *   ctx = scoretk_ffi_context_new();
 *   scoretk_ffi_set_scale(ctx, 1.0);
 *   pages = scoretk_ffi_open(ctx, 600, 800, path);
 *   h = scoretk_ffi_page_height(ctx, 0);
 *   buf = malloc(600 * h);
 *   scoretk_ffi_render_page(ctx, 0, buf, 600 * h);
 *   ...
 *   scoretk_ffi_close(ctx);
 *   scoretk_ffi_context_free(ctx);
 *
 * `open` drops the previous document. Settings apply to every subsequent
 * `open` and only `scoretk_ffi_set_parts_reset` clears part overrides.
 * Rendered images are 8-bit grey, 0 = black and 255 = white, row by row with
 * no padding; H is at least the screen height given to `open`.
 *
 * LuaJIT's ffi.cdef cannot parse preprocessor directives, so paste the
 * following declarations verbatim (constants are literal values):
 *
 *   typedef struct scoretk_ffi_ctx scoretk_ffi_ctx;
 *   const char *scoretk_ffi_version(void);
 *   int scoretk_ffi_serve(int in_fd, int out_fd);
 *   const char *scoretk_ffi_last_error(scoretk_ffi_ctx *ctx);
 *   scoretk_ffi_ctx *scoretk_ffi_context_new(void);
 *   void scoretk_ffi_context_free(scoretk_ffi_ctx *ctx);
 *   int scoretk_ffi_set_scale(scoretk_ffi_ctx *ctx, double scale);
 *   int scoretk_ffi_set_text(scoretk_ffi_ctx *ctx, double text_scale);
 *   int scoretk_ffi_set_part(scoretk_ffi_ctx *ctx, unsigned int index,
 *                            int percent);
 *   int scoretk_ffi_set_parts_reset(scoretk_ffi_ctx *ctx);
 *   int scoretk_ffi_set_overlap(scoretk_ffi_ctx *ctx, unsigned int overlap);
 *   int scoretk_ffi_open(scoretk_ffi_ctx *ctx, uint32_t width,
 *                        uint32_t height, const char *path);
 *   int scoretk_ffi_close(scoretk_ffi_ctx *ctx);
 *   int scoretk_ffi_page_count(scoretk_ffi_ctx *ctx);
 *   int scoretk_ffi_parts_count(scoretk_ffi_ctx *ctx);
 *   int scoretk_ffi_part(scoretk_ffi_ctx *ctx, unsigned int index,
 *                        char *name, size_t name_len);
 *   int scoretk_ffi_measures(scoretk_ffi_ctx *ctx, unsigned int page,
 *                            int *first, int *last, int *total);
 *   int scoretk_ffi_page_height(scoretk_ffi_ctx *ctx, unsigned int page);
 *   int scoretk_ffi_render_page(scoretk_ffi_ctx *ctx, unsigned int page,
 *                               uint8_t *buffer, size_t buffer_len);
 *
 * `ctx` is a single-threaded handle: one forked child process owns one
 * context, as in the Kobo process design. In the Android integration the
 * parent never calls the ABI: the forked child calls scoretk_ffi_serve() on
 * two inherited pipe descriptors (commands in, replies out) and exits on
 * `quit`/EOF. That function does not close the descriptors or touch 0/1/2.
 */

#ifndef SCORETK_H
#define SCORETK_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Error codes (negative); 0 means success. */
#define SCORETK_FFI_OK              0
#define SCORETK_FFI_ERR_NO_DOCUMENT (-1) /* no score is open */
#define SCORETK_FFI_ERR_ARGUMENT    (-2) /* NULL pointer, bad path or buffer */
#define SCORETK_FFI_ERR_RANGE       (-3) /* setting or page index out of range */
#define SCORETK_FFI_ERR_IO          (-4) /* the score file cannot be read */
#define SCORETK_FFI_ERR_FORMAT      (-5) /* unsupported input format */
#define SCORETK_FFI_ERR_RENDER      (-6) /* engraving or rendering failed */
#define SCORETK_FFI_ERR_INTERNAL    (-7) /* a panic was caught */

typedef struct scoretk_ffi_ctx scoretk_ffi_ctx;

/* Library version, e.g. "0.1.0". Static string, do not free. */
const char *scoretk_ffi_version(void);

/* Runs the line protocol (version/set/open/parts/page/measures/close/quit) on
 * two caller-owned descriptors, until `quit` or EOF. Used by a forked child:
 * neither fd is closed, and 0/1/2 are not touched. Returns 0 on a clean exit,
 * a negative error code on I/O failure or a caught panic. */
int scoretk_ffi_serve(int in_fd, int out_fd);

/* Last error of ctx, "" after a success. Valid until ctx is freed. */
const char *scoretk_ffi_last_error(scoretk_ffi_ctx *ctx);

/* Allocates/frees one context. context_free(NULL) is a no-op; passing the
 * same pointer twice is undefined, like free(). */
scoretk_ffi_ctx *scoretk_ffi_context_new(void);
void scoretk_ffi_context_free(scoretk_ffi_ctx *ctx);

/* Runtime settings for every subsequent open(). */
int scoretk_ffi_set_scale(scoretk_ffi_ctx *ctx, double scale);     /* 0.07..3 */
int scoretk_ffi_set_text(scoretk_ffi_ctx *ctx, double text_scale); /* 0.1..3 */
int scoretk_ffi_set_part(scoretk_ffi_ctx *ctx, unsigned int index,
                         int percent);                        /* 10..300, 100 = default */
int scoretk_ffi_set_parts_reset(scoretk_ffi_ctx *ctx);
int scoretk_ffi_set_overlap(scoretk_ffi_ctx *ctx,
                            unsigned int overlap);             /* 0..8 */

/* Reads a score and engraves it for a width x height screen. Replaces any
 * previous document. Returns the number of pages (>= 1). */
int scoretk_ffi_open(scoretk_ffi_ctx *ctx, uint32_t width,
                     uint32_t height, const char *path);
int scoretk_ffi_close(scoretk_ffi_ctx *ctx);

/* Counts and metadata of the open document (negative code on error). */
int scoretk_ffi_page_count(scoretk_ffi_ctx *ctx);
int scoretk_ffi_parts_count(scoretk_ffi_ctx *ctx);
/* Copies a part name, truncated to name_len - 1 bytes, NUL-terminated.
 * Returns the 0-based part index. */
int scoretk_ffi_part(scoretk_ffi_ctx *ctx, unsigned int index,
                     char *name, size_t name_len);
/* 1-based first/last measure drawn on a 0-based page, total measures. */
int scoretk_ffi_measures(scoretk_ffi_ctx *ctx, unsigned int page,
                         int *first, int *last, int *total);

/* Engraved height H of a page, >= the screen height. No rendering. */
int scoretk_ffi_page_height(scoretk_ffi_ctx *ctx, unsigned int page);

/* Renders page into caller memory of width x H bytes; returns H. */
int scoretk_ffi_render_page(scoretk_ffi_ctx *ctx, unsigned int page,
                            uint8_t *buffer, size_t buffer_len);

#ifdef __cplusplus
}
#endif

#endif /* SCORETK_H */
