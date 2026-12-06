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
 * Small dynamically linked smoke test for libscoretk_ffi.so on Android.
 *
 *   clang --target=aarch64-linux-android21 -Iinclude device_smoke.c \
 *     -ldl -o device_smoke
 *   adb push libscoretk_ffi.so /data/local/tmp/
 *   adb push device_smoke /data/local/tmp/
 *   adb push tests/corpus/v3/voices.mscx /data/local/tmp/score.mscx
 *   adb shell 'cd /data/local/tmp && LD_LIBRARY_PATH=. ./device_smoke'
 *
 * It opens the score, renders page 0 into its own grey buffer and prints the
 * FNV-1a checksum compared with the host test `host_checksum_for_device_smoke`.
 */

#include "scoretk.h"

#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define WIDTH 600u
#define HEIGHT 800u
#define SCORE "score.mscx" /* in the current directory (/data/local/tmp/...) */

#define LOAD(handle, symbol, destination)                                     \
  do {                                                                        \
    *(void **)(&(destination)) = dlsym((handle), #symbol);                    \
    if ((destination) == NULL) {                                              \
      fprintf(stderr, "dlsym(%s): %s\n", #symbol, dlerror());                 \
      return 1;                                                               \
    }                                                                         \
  } while (0)

static int64_t now_ms(void) {
  struct timespec ts;
  if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0) {
    return 0;
  }
  return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

static uint64_t fnv1a(const uint8_t *bytes, size_t len) {
  uint64_t hash = UINT64_C(0xcbf29ce484222325);
  for (size_t i = 0; i < len; ++i) {
    hash = (hash ^ bytes[i]) * UINT64_C(0x100000001b3);
  }
  return hash;
}

int main(int argc, char **argv) {
  const char *library = argc > 1 ? argv[1] : "./libscoretk_ffi.so";
  void *handle = dlopen(library, RTLD_NOW);
  if (handle == NULL) {
    fprintf(stderr, "dlopen(%s): %s\n", library, dlerror());
    return 1;
  }

  const char *(*version)(void);
  const char *(*last_error)(scoretk_ffi_ctx *);
  scoretk_ffi_ctx *(*context_new)(void);
  void (*context_free)(scoretk_ffi_ctx *);
  int (*set_scale)(scoretk_ffi_ctx *, double);
  int (*open)(scoretk_ffi_ctx *, uint32_t, uint32_t, const char *);
  int (*close_doc)(scoretk_ffi_ctx *);
  int (*page_count)(scoretk_ffi_ctx *);
  int (*parts_count)(scoretk_ffi_ctx *);
  int (*part)(scoretk_ffi_ctx *, unsigned int, char *, size_t);
  int (*measures)(scoretk_ffi_ctx *, unsigned int, int *, int *, int *);
  int (*page_height)(scoretk_ffi_ctx *, unsigned int);
  int (*render_page)(scoretk_ffi_ctx *, unsigned int, uint8_t *, size_t);

  LOAD(handle, scoretk_ffi_version, version);
  LOAD(handle, scoretk_ffi_last_error, last_error);
  LOAD(handle, scoretk_ffi_context_new, context_new);
  LOAD(handle, scoretk_ffi_context_free, context_free);
  LOAD(handle, scoretk_ffi_set_scale, set_scale);
  LOAD(handle, scoretk_ffi_open, open);
  LOAD(handle, scoretk_ffi_close, close_doc);
  LOAD(handle, scoretk_ffi_page_count, page_count);
  LOAD(handle, scoretk_ffi_parts_count, parts_count);
  LOAD(handle, scoretk_ffi_part, part);
  LOAD(handle, scoretk_ffi_measures, measures);
  LOAD(handle, scoretk_ffi_page_height, page_height);
  LOAD(handle, scoretk_ffi_render_page, render_page);

  printf("version=%s\n", version());

  scoretk_ffi_ctx *ctx = context_new();
  if (ctx == NULL) {
    fprintf(stderr, "context_new returned NULL\n");
    dlclose(handle);
    return 1;
  }
  if (set_scale(ctx, 1.0) != SCORETK_FFI_OK) {
    fprintf(stderr, "set_scale: %s\n", last_error(ctx));
    return 1;
  }

  int64_t started = now_ms();
  int pages = open(ctx, WIDTH, HEIGHT, SCORE);
  int64_t open_ms = now_ms() - started;
  if (pages <= 0) {
    fprintf(stderr, "open: %s\n", last_error(ctx));
    context_free(ctx);
    dlclose(handle);
    return 1;
  }

  int parts = parts_count(ctx);
  if (parts < 0) {
    fprintf(stderr, "parts: %s\n", last_error(ctx));
    return 1;
  }
  printf("pages=%d parts=%d open_ms=%lld\n", pages, parts, (long long)open_ms);
  for (int i = 0; i < parts; ++i) {
    char name[128];
    if (part(ctx, (unsigned int)i, name, sizeof(name)) < 0) {
      fprintf(stderr, "part %d: %s\n", i, last_error(ctx));
      return 1;
    }
    printf("part[%d]=%s\n", i, name);
  }

  int first = 0, last = 0, total = 0;
  if (measures(ctx, 0, &first, &last, &total) != SCORETK_FFI_OK) {
    fprintf(stderr, "measures: %s\n", last_error(ctx));
    return 1;
  }
  printf("measures=%d %d %d\n", first, last, total);

  int height = page_height(ctx, 0);
  if (height <= 0) {
    fprintf(stderr, "page_height: %s\n", last_error(ctx));
    return 1;
  }
  size_t bytes_len = (size_t)WIDTH * (size_t)height;
  uint8_t *buffer = malloc(bytes_len);
  if (buffer == NULL) {
    fprintf(stderr, "malloc(%zu) failed\n", bytes_len);
    return 1;
  }
  memset(buffer, 255, bytes_len);

  started = now_ms();
  int rendered = render_page(ctx, 0, buffer, bytes_len);
  int64_t render_ms = now_ms() - started;
  if (rendered != height) {
    fprintf(stderr, "render_page: %s\n", last_error(ctx));
    free(buffer);
    context_free(ctx);
    dlclose(handle);
    return 1;
  }
  printf("page=0 height=%d bytes=%zu fnv1a=%016llx render_ms=%lld\n",
         height, bytes_len, (unsigned long long)fnv1a(buffer, bytes_len),
         (long long)render_ms);
  for (int band = 0; band < 8; ++band) {
    printf("band[%d]=%016llx\n", band,
           (unsigned long long)fnv1a(buffer + (size_t)band * 100u * WIDTH,
                                     100u * WIDTH));
  }
  free(buffer);
  if (close_doc(ctx) != SCORETK_FFI_OK) {
    fprintf(stderr, "close: %s\n", last_error(ctx));
    return 1;
  }
  context_free(ctx);
  dlclose(handle);
  puts("OK");
  return 0;
}
