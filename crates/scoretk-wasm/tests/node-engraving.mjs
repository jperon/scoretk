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

// Node test of the optional engraving module (feature `engrave`).
//
//   nix build .#wasm
//   node crates/scoretk-wasm/tests/node-engraving.mjs
//
// The main package is loaded too: the stable conversion contract must be
// untouched, and every stable note id of `convertWithTimeline` must resolve to
// an element of a rendered page. The classic wrapper is exercised in a stubbed
// Worker context (importScripts + fetch).

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import vm from 'node:vm';

const root = fileURLToPath(new URL('../../../', import.meta.url));
const pkgDir = process.env.SCORETK_PKG_DIR ?? join(root, 'result');
const corpus = process.env.SCORETK_CORPUS ?? join(root, 'tests', 'corpus');
const esmDir = join(pkgDir, 'esm');
const classicDir = join(pkgDir, 'classic');

function load(esmDir, name) {
  const module = readFileSync(join(esmDir, `${name}_bg.wasm`));
  return {
    module: undefined,
    wasm: undefined,
    async init() {
      const wasm = await import(pathToFileURL(join(esmDir, `${name}.js`)).href);
      this.module = wasm;
      this.wasm = wasm.initSync({ module: new WebAssembly.Module(module) });
      return this;
    },
  };
}

const engraveModule = await load(esmDir, 'scoretk_engrave').init();
const mainModule = await load(esmDir, 'scoretk_wasm').init();
const engrave = engraveModule.module;
const main = mainModule.module;
const read = (path) => new Uint8Array(readFileSync(join(corpus, path)));

// 1. The main package has no `engrave` and announces the twelve conversion
// formats (including read-only musx); only the optional module adds svg.
const identity = JSON.parse(readFileSync(join(pkgDir, 'package.json'), 'utf8'));
assert.equal(main.version(), identity.version);
assert.equal(typeof main.engrave, 'undefined', 'main package must not expose engrave');
assert.deepEqual(
  main.formats().map((format) => format.name),
  ['mscz', 'mscx', 'musicxml', 'mxl', 'mei', 'ly', 'abc', 'midi', 'gabc', 'capx', 'mus', 'musx'],
  'main package must announce the twelve conversion formats in facade order',
);
assert.equal(engrave.version(), identity.version);
assert.equal(typeof engrave.engrave, 'function');
const engraveFormats = engrave.formats().map((format) => format.name);
assert.ok(engraveFormats.includes('svg'), 'the engraving module can write SVG');

// 2. Linear memory of the largest score, measured before any other handle
// grows the linear memory. It is reported (not a parity assertion) so a
// Kobo/phone regression is visible; 64 MiB is a generous ceiling.
const memory = () => engraveModule.wasm.memory.buffer.byteLength;
const moonlight = read('v3/moonlight.mscx');
const before = memory();
const big = engrave.engrave(moonlight);
const engravedSvg = big.renderPage(0);
const afterEngraveRender = memory();
big.relayout({ pageWidth: 2100, pageHeight: 2970, scale: 40, transpose: 2 });
big.renderPage(0);
const afterRelayout = memory();
console.log(
  `node-engraving: wasm memory ${before} B (init) → ${afterEngraveRender} B ` +
    `(moonlight engrave + render, ${big.pageCount()} pages, ${engravedSvg.length} B SVG) → ` +
    `${afterRelayout} B (relayout)`,
);
for (const bytes of [afterEngraveRender, afterRelayout]) {
  assert.ok(bytes > 0 && bytes < 64 * 1024 * 1024, `linear memory ${bytes} B`);
}
big.free();

// 3. Handle basics: structured SVG, compact layout JSON and stable ids.
const voiceswitching = read('v4/voiceswitching.mscx');
const handle = engrave.engrave(voiceswitching);
assert.ok(handle.pageCount() >= 1);
const svg = handle.renderPage(0);
assert.ok(svg.startsWith('<?xml') && svg.includes('<svg'), 'an SVG document is returned');
assert.ok(svg.includes('class="system"') && svg.includes('data-system='), 'systems are grouped');
assert.ok(svg.includes('class="measure"') && svg.includes('data-ordinal='), 'measures are grouped');
assert.ok(svg.includes('class="note"') && svg.includes('data-note='), 'notes are grouped');
const layout = JSON.parse(handle.layout(0));
assert.equal(layout.page, 0);
assert.equal(layout.unit, '1/1024 staff space');
assert.equal(layout.size.length, 2);
assert.ok(layout.systems.length > 0 && layout.measures.length > 0 && layout.notes.length > 0);
const allPages = JSON.parse(handle.layout());
assert.equal(allPages.length, handle.pageCount());
assert.deepEqual(allPages[0], layout);
for (const note of layout.notes) {
  assert.equal(typeof note.id, 'string');
  assert.equal(note.bbox.length, 4);
  const page = handle.pageOfElement(note.id);
  assert.ok(Number.isInteger(page) && page >= 0 && page < handle.pageCount());
}
assert.equal(handle.pageOfElement('does-not-exist'), null);
assert.throws(() => handle.renderPage(handle.pageCount()), /hors limites/);

// 4. Every timeline note id is drawn on some page, with the same spelling as
//    the unmodified conversion package.
for (const file of [
  'v4/voiceswitching.mscx',
  'v4/changevisibility.mscx',
  'v3/moonlight.mscx',
]) {
  const bytes = read(file);
  const ids = new Set(main.convertWithTimeline(bytes).timeline.notes.map((note) => note.xmlId));
  assert.ok(ids.size > 0, `${file}: timeline notes`);
  const drawn = new Set();
  const engraving = engrave.engrave(bytes);
  for (let page = 0; page < engraving.pageCount(); page += 1) {
    for (const match of engraving.renderPage(page).matchAll(/id="([^"]+)"/g)) {
      drawn.add(match[1]);
    }
  }
  const missing = [...ids].filter((id) => !drawn.has(id));
  assert.deepEqual(missing, [], `${file}: timeline ids missing from the SVG`);
  engraving.free();
}
handle.free();

// 5. Verovio-style options and relayout, including per-part staff sizes.
const verovioOptions = {
  pageWidth: 3000,
  pageHeight: 2000,
  scale: 40,
  lyricSize: 4.5,
  adjustPageHeight: true,
  condense: 'auto',
  systemMaxPerPage: 1,
  transpose: 0,
  partSizes: { 0: 70 },
};
const original = engrave.engrave(voiceswitching);
const originalPages = original.pageCount();
const originalSvg = original.renderPage(0);
const originalSize = JSON.parse(original.layout(0)).size;
// Verovio `breaks: auto` may collapse several encoded systems into one, so
// the expected horizontal page count is measured, not hard-coded.
const unlimited = engrave.engrave(voiceswitching, {
  ...verovioOptions,
  systemMaxPerPage: 0,
});
const systemCount = JSON.parse(unlimited.layout()).reduce(
  (total, page) => total + page.systems.length,
  0,
);
unlimited.free();
original.relayout(verovioOptions);
assert.equal(original.pageCount(), systemCount, 'systemMaxPerPage: 1 puts one system per page');
assert.notDeepEqual(JSON.parse(original.layout(0)).size, originalSize);
assert.notEqual(original.renderPage(0), originalSvg);
const resized = original.renderPage(0);
original.relayout(); // no argument restores the options of `engrave`
assert.equal(original.pageCount(), originalPages);
assert.equal(original.renderPage(0), originalSvg);
assert.notEqual(resized, originalSvg);
original.free();

// 6. Cantus vertical mode on a multi-page MusicXML. These are the exact
// options `renderOptions` of worker.coffee sends: Verovio page units at
// 1200 × 800 px and zoom 40, `breaks: "auto"` (encoded breaks ignored),
// `adjustPageHeight: true` and `systemMaxPerPage: 0` (unlimited).
const cantusOptions = {
  from: 'musicxml',
  pageWidth: 3000, // innerWidth 1200 * 100 / 40
  pageHeight: 2000, // innerHeight 800 * 100 / 40
  scale: 40,
  lyricSize: 4.5,
  adjustPageHeight: true,
  condense: false,
  systemMaxPerPage: 0,
  transpose: 0,
  partSizes: {},
};
const cantusScore = read('v3/moonlight.ref.musicxml');
const cantusLayout = engrave.engrave(cantusScore, cantusOptions);
assert.ok(cantusLayout.pageCount() >= 3, 'multi-page score in cantus vertical mode');
for (let page = 0; page < 3; page += 1) {
  const svg = cantusLayout.renderPage(page);
  const systems = [...svg.matchAll(/<g\b[^>]*class="system"[^>]*>([\s\S]*?)(?=<g\b[^>]*class="system"|\s*<\/svg>)/g)];
  assert.ok(systems.length >= 2, `page ${page}: ${systems.length} systems (expected >= 2)`);
  for (const [index, system] of systems.entries()) {
    const measures = new Set(
      [...system[1].matchAll(/data-ordinal="(\d+)"/g)].map((match) => match[1]),
    );
    assert.ok(
      measures.size >= 3,
      `page ${page}, system ${index}: ${measures.size} measures (expected >= 3)`,
    );
  }
}
// The same options with `systemMaxPerPage: 1` are cantus' horizontal mode.
cantusLayout.relayout({ ...cantusOptions, systemMaxPerPage: 1 });
const horizontal = cantusLayout.layout();
assert.equal(JSON.parse(horizontal).length, cantusLayout.pageCount());
for (const page of JSON.parse(horizontal)) {
  assert.equal(page.systems.length, 1, 'one system per page in horizontal mode');
}
cantusLayout.free();

// 7. The classic worker wrapper exposes `self.scoretk.engrave`.
const ctx = vm.createContext({
  self: {},
  console,
  WebAssembly,
  Response,
  URL,
  TextEncoder,
  TextDecoder,
  performance,
  fetch: async (url) =>
    new Response(readFileSync(new URL(url)), { headers: { 'Content-Type': 'application/wasm' } }),
  importScripts: (url) => vm.runInContext(readFileSync(new URL(url), 'utf8'), ctx),
});
ctx.self.importScripts = ctx.importScripts;
ctx.self.SCORETK_BASE_URL = pathToFileURL(`${classicDir}/`).href;
vm.runInContext(readFileSync(join(classicDir, 'scoretk-engrave.js'), 'utf8'), ctx);
const workerApi = ctx.self.scoretk;
assert.ok(workerApi && typeof workerApi.engrave === 'function');
await workerApi.ready;
const workerEngraving = workerApi.engrave(voiceswitching);
assert.equal(workerEngraving.pageCount(), 1);
assert.ok(workerEngraving.renderPage(0).includes('class="system"'));
workerEngraving.free();

// 8. `excludeParts` and `measureRange` replace cantus' MusicXML rewrites.
const threePartsXml = `<?xml version="1.0" encoding="utf-8"?>
<score-partwise version="4.0">
  <part-list>
    <score-part id="P1"><part-name>A</part-name></score-part>
    <score-part id="P2"><part-name>B</part-name></score-part>
    <score-part id="P3"><part-name>C</part-name></score-part>
  </part-list>
  ${[1, 2, 3].map((id) => `<part id="P${id}">
    ${[1, 2, 3, 4].map((number) => `<measure number="${number}">
      ${number === 1 ? '<attributes><divisions>1</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>' : ''}
      ${number === 2 ? '<attributes><key><fifths>2</fifths></key><time><beats>3</beats><beat-type>4</beat-type></time><clef><sign>F</sign><line>4</line></clef></attributes>' : ''}
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note>
    </measure>`).join('')}
  </part>`).join('')}
</score-partwise>`;
const source = new TextEncoder().encode(threePartsXml);
const idsOf = (handle) => {
  const ids = new Set();
  for (let page = 0; page < handle.pageCount(); page += 1) {
    for (const match of handle.renderPage(page).matchAll(/<g class="note" id="([^"]+)"/g)) {
      ids.add(match[1]);
    }
  }
  return ids;
};
const partsOf = (handle) => {
  const parts = new Set();
  for (const page of JSON.parse(handle.layout())) {
    for (const measure of page.measures) parts.add(measure.part);
  }
  return [...parts].sort((a, b) => a - b);
};
const ordinalsOf = (handle) => {
  const ordinals = new Set();
  for (const page of JSON.parse(handle.layout())) {
    for (const measure of page.measures) ordinals.add(measure.ordinal);
  }
  return [...ordinals].sort((a, b) => a - b);
};
const full = engrave.engrave(source, { from: 'musicxml' });
assert.deepEqual(partsOf(full), [0, 1, 2]);
assert.deepEqual(ordinalsOf(full), [0, 1, 2, 3]);
full.free();

const withoutMiddle = engrave.engrave(source, { from: 'musicxml', excludeParts: [1] });
assert.deepEqual(partsOf(withoutMiddle), [0, 2], 'the middle part is not engraved');
const middleIds = idsOf(withoutMiddle);
assert.ok([...middleIds].some((id) => id.startsWith('m0-s0-')));
assert.ok([...middleIds].some((id) => id.startsWith('m0-s2-')), 'model staff ids are kept');
assert.ok(![...middleIds].some((id) => id.startsWith('m0-s1-')));
withoutMiddle.free();

const sliced = engrave.engrave(source, {
  from: 'musicxml',
  measureRange: { start: 2, end: 4 },
});
assert.deepEqual(ordinalsOf(sliced), [2, 3], 'source measure numbers are kept');
const slicedSvg = sliced.renderPage(0);
assert.ok(slicedSvg.includes('data-ordinal="2"') && !slicedSvg.includes('data-ordinal="0"'));
for (const id of idsOf(sliced)) assert.ok(/^m[23]-/.test(id), `id ${id} stays in the full score`);
// The key, clef and time signature set in measure 2 are in force at the
// beginning of the excerpt (measure 3), even though it repeats no attributes.
assert.ok(slicedSvg.includes('class="Accidental"'), 'the inherited key is drawn');
assert.ok(slicedSvg.includes('class="TimeSig"'), 'the inherited time signature is drawn');
assert.ok(slicedSvg.includes('class="Clef"'), 'the inherited clef is drawn');
sliced.relayout({ ...cantusOptions, systemMaxPerPage: 0 });
assert.deepEqual(ordinalsOf(sliced), [2, 3], 'a Verovio relayout keeps the range');
sliced.free();

const both = engrave.engrave(source, {
  from: 'musicxml',
  excludeParts: [1],
  measureRange: { start: 1, end: 3 },
});
assert.deepEqual(partsOf(both), [0, 2]);
assert.deepEqual(ordinalsOf(both), [1, 2]);
both.free();
assert.throws(
  () => engrave.engrave(source, { from: 'musicxml', measureRange: { start: 3, end: 1 } }),
  /measureRange/,
);

console.log('node-engraving: ok');
