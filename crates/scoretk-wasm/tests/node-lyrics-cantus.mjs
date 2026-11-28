/* SPDX-License-Identifier: GPL-3.0-only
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

// Regression of the cantus lyric path through the built wasm package.
//
//   nix build .#wasm -o ~/tmp/scoretk/result-lyrcantus
//   SCORETK_PKG_DIR=~/tmp/scoretk/result-lyrcantus \
//     node crates/scoretk-wasm/tests/node-lyrics-cantus.mjs
//
// The fixture is synthetic (14 staves, two voices with two verses of eighth
// notes). It is engraved with the exact option object `renderOptions` of
// cantus' worker.coffee, then relaid out with the same partial option updates
// the worker interface accepts. Two assertions matter: the lyric em measured
// on the SVG must follow Verovio's `lyricSize / 2` staff spaces within 2 %, and
// `lyrics_check.py` must count no same-verse syllable overlap.

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = fileURLToPath(new URL('../../../', import.meta.url));
const pkg = process.env.SCORETK_PKG_DIR ?? join(root, 'result');
const fixture = join(root, 'crates/scoretk-wasm/tests/fixtures/dense-14.musicxml');
const checker = join(root, 'scripts/oracle/engrave/lyrics_check.py');

const wasm = readFileSync(join(pkg, 'esm/scoretk_engrave_bg.wasm'));
const engraveModule = await import(
  pathToFileURL(join(pkg, 'esm/scoretk_engrave.js')).href
);
engraveModule.initSync({ module: new WebAssembly.Module(wasm) });
const engrave = engraveModule.engrave;

// worker.coffee `loadMovement` at 1900 × 1060 px, zoom 35 % and text size
// 110 %: `lyricSize = 4.5 * 110 / 100 == 4.95`, `pageWidth/pageHeight` in
// Verovio 100 % units, `hideEmptyStaves` on, automatic layout.
const cantusOptions = {
  from: 'musicxml',
  pageWidth: Math.round((1900 * 100) / 35),
  pageHeight: Math.round((1060 * 100) / 35),
  scale: 35,
  lyricSize: 4.95,
  adjustPageHeight: true,
  condense: true,
  systemMaxPerPage: 0,
  transpose: 0,
  partSizes: {},
};

/** Lyric em in staff spaces, read from the two verse baselines of the SVG. */
function lyricEm(svg) {
  const staffSpace = 1024; // fixed units: consecutive StaffLines rects
  const ys = [
    ...svg.matchAll(
      /<path class="Lyrics" transform="translate\((-?[\d.]+)[, ]+(-?[\d.]+)\)"/g,
    ),
  ].map((match) => Number(match[2]));
  const baselines = [...new Set(ys)].sort((a, b) => a - b);
  let offset = Infinity;
  for (let index = 1; index < baselines.length; index += 1) {
    const distance = baselines[index] - baselines[index - 1];
    // `lyric_line_offset` is `verse * em * 906 / 1000` fixed units.
    if (distance > staffSpace / 2 && distance < 4 * staffSpace) {
      offset = Math.min(offset, distance);
    }
  }
  assert.ok(Number.isFinite(offset), 'two lyric verse baselines in the SVG');
  return offset / (0.906 * staffSpace);
}

function assertEm(svg, lyricSize, label) {
  const expected = lyricSize / 2; // Verovio: one MEI unit = half a staff space
  const actual = lyricEm(svg);
  const deviation = Math.abs(actual - expected) / expected;
  assert.ok(
    deviation <= 0.02,
    `${label}: lyric em ${actual.toFixed(3)} sp, Verovio ${expected.toFixed(3)} sp ` +
      `(${(deviation * 100).toFixed(1)} % off)`,
  );
  console.log(`node-lyrics-cantus: ${label} em ${actual.toFixed(3)} sp (${(deviation * 100).toFixed(1)} % off)`);
}

const work = mkdtempSync(join(tmpdir(), 'lyrics-cantus-'));
const bytes = new Uint8Array(readFileSync(fixture));
const handle = engrave(bytes, cantusOptions);
assert.ok(handle.pageCount() > 0);

// Cantus switches an automatically laid-out movement to its horizontal mode
// when the first page carries a single system.
handle.relayout({ ...cantusOptions, systemMaxPerPage: 1 });
const first = handle.renderPage(0);
assertEm(first, 4.95, 'cantus initial');

// A text-size change may also be sent as a partial option update: the worker
// interface accepts any subset of EngraveOptions. The new lyricSize must reach
// the page, not stay at the value of the first layout.
handle.relayout({ lyricSize: 7 });
const bigger = handle.renderPage(0);
assertEm(bigger, 7, 'partial relayout to 7');

handle.relayout({ lyricSize: 4.5 });
const defaultSize = handle.renderPage(0);
assertEm(defaultSize, 4.5, 'partial relayout to 4.5');

const pages = [first, bigger, defaultSize].map((svg, index) => {
  const path = join(work, `page-${index}.svg`);
  writeFileSync(path, svg);
  return path;
});
const report = execFileSync('python3', ['-I', checker, ...pages], {
  encoding: 'utf8',
});
console.log(report.trim());
assert.match(report, /TOTAL: overlaps 0;/, 'no same-verse syllable overlap');
handle.free();

console.log('node-lyrics-cantus: ok');
