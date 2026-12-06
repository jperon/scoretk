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
 * Three checks:
 *   1. Direct ABI calls: open the score, render page 0 into our own grey
 *      buffer and print the FNV-1a checksum compared with the host test
 *      `host_checksum_for_device_smoke`.
 *   2. Forked child: the parent owns two pipes and never calls the ABI; the
 *      child calls scoretk_ffi_serve(in, out) and _exit()s after `quit`.
 *   3. Resilience: kill -9 that child in the middle of a page render; the
 *      parent must survive and observe the signal with waitpid().
 */

#include "scoretk.h"

#include <dlfcn.h>
#include <errno.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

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

/* Pipe helpers: the parent speaks the line protocol with plain read/write. */
static int write_all_fd(int fd, const char *text) {
  size_t len = strlen(text);
  while (len > 0) {
    ssize_t written = write(fd, text, len);
    if (written < 0) {
      if (errno == EINTR) {
        continue;
      }
      return -1;
    }
    text += written;
    len -= (size_t)written;
  }
  return 0;
}

static ssize_t read_fd(int fd, void *buffer, size_t len) {
  ssize_t count;
  do {
    count = read(fd, buffer, len);
  } while (count < 0 && errno == EINTR);
  return count;
}

static int read_exact_fd(int fd, void *buffer, size_t len) {
  size_t done = 0;
  while (done < len) {
    ssize_t count = read_fd(fd, (char *)buffer + done, len - done);
    if (count <= 0) {
      return -1;
    }
    done += (size_t)count;
  }
  return 0;
}

static int read_line_fd(int fd, char *line, size_t capacity) {
  size_t used = 0;
  while (used + 1 < capacity) {
    char byte;
    ssize_t count = read_fd(fd, &byte, 1);
    if (count <= 0) {
      return -1;
    }
    if (byte == '\n') {
      line[used] = '\0';
      return 0;
    }
    line[used++] = byte;
  }
  return -1;
}

/* Phase 2: a forked child serves the protocol on two inherited pipe ends. */
static int fork_serve_dialogue(int (*serve)(int, int), uint64_t *checksum_out) {
  int command[2], reply[2];
  if (pipe(command) != 0 || pipe(reply) != 0) {
    return -1;
  }
  fflush(NULL); /* the child must not inherit buffered parent stdout */
  pid_t pid = fork();
  if (pid < 0) {
    close(command[0]);
    close(command[1]);
    close(reply[0]);
    close(reply[1]);
    return -1;
  }
  if (pid == 0) {
    close(command[1]);
    close(reply[0]);
    int status = serve(command[0], reply[1]);
    _exit(status == SCORETK_FFI_OK ? 0 : 2);
  }
  close(command[0]);
  close(reply[1]);

  int result = -1;
  int waited = 0;
  char line[256];
  if (write_all_fd(command[1], "version\n") != 0 ||
      read_line_fd(reply[0], line, sizeof(line)) != 0) {
    goto done;
  }
  if (strncmp(line, "ok ", 3) != 0) {
    goto done;
  }
  printf("fork_version=%s\n", line + 3);

  if (write_all_fd(command[1], "open " "600" " " "800" " " SCORE "\n") != 0 ||
      read_line_fd(reply[0], line, sizeof(line)) != 0) {
    goto done;
  }
  int pages = 0;
  if (sscanf(line, "ok %d", &pages) != 1 || pages <= 0) {
    goto done;
  }
  printf("fork_pages=%d\n", pages);

  if (write_all_fd(command[1], "page 0\n") != 0 ||
      read_line_fd(reply[0], line, sizeof(line)) != 0) {
    goto done;
  }
  size_t count = 0;
  int height = 0;
  if (sscanf(line, "ok %zu %d", &count, &height) != 2 ||
      count != (size_t)WIDTH * (size_t)height) {
    goto done;
  }
  uint8_t *image = malloc(count);
  if (image == NULL || read_exact_fd(reply[0], image, count) != 0) {
    free(image);
    goto done;
  }
  *checksum_out = fnv1a(image, count);
  printf("fork_page=0 height=%d bytes=%zu fnv1a=%016llx\n", height, count,
         (unsigned long long)*checksum_out);
  free(image);

  if (write_all_fd(command[1], "quit\n") != 0) {
    goto done;
  }
  int status = 0;
  if (waitpid(pid, &status, 0) != pid) {
    goto done;
  }
  waited = 1;
  if (WIFEXITED(status) && WEXITSTATUS(status) == 0) {
    result = 0;
  }

done:
  if (!waited) {
    kill(pid, SIGKILL);
    waitpid(pid, NULL, 0);
  }
  close(command[1]);
  close(reply[0]);
  return result;
}

/* Phase 3: SIGKILL the serving child during a render; the parent survives. */
static int fork_serve_kill9(int (*serve)(int, int)) {
  int command[2], reply[2];
  if (pipe(command) != 0 || pipe(reply) != 0) {
    return -1;
  }
  fflush(NULL);
  pid_t pid = fork();
  if (pid < 0) {
    close(command[0]);
    close(command[1]);
    close(reply[0]);
    close(reply[1]);
    return -1;
  }
  if (pid == 0) {
    close(command[1]);
    close(reply[0]);
    serve(command[0], reply[1]);
    _exit(0);
  }
  close(command[0]);
  close(reply[1]);

  int result = -1;
  char line[256];
  if (write_all_fd(command[1], "open " "600" " " "800" " " SCORE "\n") != 0 ||
      read_line_fd(reply[0], line, sizeof(line)) != 0 ||
      strncmp(line, "ok ", 3) != 0 ||
      write_all_fd(command[1], "page 0\n") != 0) {
    goto done;
  }
  /* Let the child enter the render, then kill it without reading the reply. */
  struct timespec delay = {0, 2000000};
  nanosleep(&delay, NULL);
  if (kill(pid, SIGKILL) != 0) {
    goto done;
  }
  int status = 0;
  if (waitpid(pid, &status, 0) != pid) {
    goto done;
  }
  int signaled = WIFSIGNALED(status) && WTERMSIG(status) == SIGKILL;
  printf("kill9_signaled=%d parent_alive=1\n", signaled ? 1 : 0);
  result = signaled ? 0 : -1;

done:
  close(command[1]);
  close(reply[0]);
  return result;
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
  int (*serve)(int, int);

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
  LOAD(handle, scoretk_ffi_serve, serve);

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

  uint64_t fork_checksum = 0;
  if (fork_serve_dialogue(serve, &fork_checksum) != 0) {
    fprintf(stderr, "forked serve dialogue failed\n");
    dlclose(handle);
    return 1;
  }
  /* The script checks that fork_checksum matches the direct render. */
  if (fork_serve_kill9(serve) != 0) {
    fprintf(stderr, "kill -9 resilience check failed\n");
    dlclose(handle);
    return 1;
  }

  dlclose(handle);
  puts("OK");
  return 0;
}
