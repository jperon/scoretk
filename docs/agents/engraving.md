# Engraving: implementation plan for constrained devices

Status: **plan, not started** (2026-11-27). This document sets the goal, the
measured baseline, the architecture and the phases with their acceptance
gates. Update it as phases land; record measurements here, not in `AGENTS.md`.

## 1. Goal

Engrave (lay out and draw) scores from the pivot model on very constrained
devices, first the **Kobo Mini**, as fast and as beautifully as possible.

| Target device | Value |
| --- | --- |
| SoC | Freescale i.MX507, ARM Cortex-A8 800 MHz, single core, VFPv3 + NEON |
| RAM | 256 MB, **249 MB usable, no swap**, shared with KOReader |
| Screen | 5″ e-ink, 800 × 600, ~200 ppi, 16 grey levels |
| Host | KOReader (LuaJIT, FFI), plugin `score.koplugin` |

Budgets (gates of phase 7, measured on the device):

| Metric | Budget |
| --- | --- |
| Peak heap, 400 KB MusicXML | **≤ 8 MB** (Verovio: 54 MB) |
| Peak heap, 1.7 MB MusicXML (`Minuit.xml`, 88 pages) | ≤ 24 MB (Verovio: 190 MB, refused today) |
| First page on screen, 400 KB input | ≤ 1 s |
| Page turn onto a cached page (normal reading) | ≤ 50 ms + e-ink refresh |
| Page not yet cached (jump) | ≤ 300 ms |
| Page cache (6 rasters at 4 bits + ±8 display lists) | ≤ 2.5 MB, included in the heap budgets above |
| Native library, stripped ARM | ≤ 1.5 MB (Verovio: 2.5 MB + 6.5 MB data) |
| Font data shipped | ≤ 400 KB |
| wasm size increase if the engraver joins the wasm package | to be decided against the features (see `wasm.md`) |

"Beautiful" is measured, not asserted: § 6.

## 2. Measured baseline

From `~/programmes/musique/lomse-eval/` (`measure.sh`, development machine,
x86-64, MusicXML input, all pages):

| File | Lomse time | Lomse peak RSS | Verovio time | Verovio peak RSS |
| --- | ---: | ---: | ---: | ---: |
| OmniDie | 0.12 s | 16.7 MB | 0.07 s | 15.6 MB |
| La_foule | 0.13 s | 17.5 MB | 0.26 s | 21.5 MB |
| gloria | 0.25 s | 19.6 MB | 0.55 s | 30.2 MB |
| k525GTMvt1 | 0.18 s | 25.5 MB | 1.10 s | 72.9 MB |

From `score.koplugin/verovio.lua` (measured by the plugin's author):
Verovio's peak RSS grows by about **0.1 MB per input KB** (40 KB → 17 MB,
400 KB → 54 MB, 1.7 MB → 190 MB). For that reason the plugin refuses inputs
above 256 KB and caps the child at 96 MB of address space. It goes through
SVG files on disk, which KOReader then rasterises: two full passes over every
page.

The memory grows with the whole score because both engines lay out the
**entire** document before drawing page 1. That is the main thing to remove.

## 3. Sources and licences

The project rule is to port MuseScore first (`upstream.md`), and to borrow
from other engines only where MuseScore has nothing for constrained devices.

| Source | Licence | Use |
| --- | --- | --- |
| MuseScore 4.7.4 `src/engraving/rendering/score/` (layout: `HorizontalSpacing`, `SystemLayout`, `PageLayout`, `BeamLayout`, `SlurTieLayout`, `ChordLayout`, `Skyline`…) and `src/engraving/style/` | GPL-3.0 | **Primary port**: spacing, line breaking, beams, slurs, collision, default style values. Missing from the local `ref-musescore/` snapshot: fetch it as `upstream.md` describes |
| Verovio (`src/`, C++) | LGPL-3.0-or-later, GPL-3 compatible | Architecture ideas only: MEI-like view, alignment grid (`HorizontalAligner`), SVG output; ported code is declared in `NOTICE` |
| Lomse (`src/`, C++) | MIT (checked: `lomse-eval/lomse/LICENSE`) | Ideas for a lean engine: "engrouters", incremental per-system layout, the AGG-based raster backend, which is also why Lomse is the leaner engine above |
| SMuFL 1.4 specification | W3C CG, free | Glyph names, anchors (`stemUpSE`, `cutOutNE`…), `engravingDefaults` |
| Bravura / Leland fonts | SIL OFL 1.1 | Glyph outlines and metadata; subset; declared in `NOTICE` and `licences-tierces.md` |
| Gould, *Behind Bars*; Ross, *The Art of Music Engraving* | Books | Rules only, cited in comments when MuseScore has none |

## 4. Architecture

New crates, in line with invariant 3 (new code in new files, by family) and
invariant 1 (portable core, no I/O):

```
crates/
  scoretk-engrave         model → layout → display list; no_std + alloc
  scoretk-render-raster   display list → 8-bit / 4-bit grey buffer
  scoretk-render-svg      display list → SVG (debug, web, oracle diffs)
  scoretk-engrave-serve   persistent process for KOReader, line protocol on stdin/stdout
  scoretk-smufl           generated glyph table: outlines, metrics, anchors
```

Pipeline, each stage keeping only what the next stage needs:

1. **Atoms** (whole score, one pass, O(n)): for every measure, the
   horizontal minimum width and the spring constants of its segments
   (MuseScore `HorizontalSpacing`), computed from glyph metrics without
   building any drawing object. Kept: one compact record per measure
   (~32 bytes), so a 1 000-measure score costs ~32 KB.
2. **Line breaking** (whole score, on atoms only): MuseScore's breaking as the
   default for parity; a Knuth–Plass optimal breaking with a bounded window
   as an option (the "beautiful" mode). Output: system boundaries, then page
   boundaries from a vertical height estimate per system.
3. **Page layout** (**only the requested page**): stems, beams, accidentals,
   dots, ties, slurs, tuplets, texts and lyrics; vertical collision with
   skylines (MuseScore `Skyline`); system and staff distances.
4. **Display list** of that page: glyph id + position, line, filled path,
   allocated in a per-page arena. Memory does not grow with the score: it is
   bounded by the page cache below.
4b. **Page cache window** (for instant page turns): keep the current page
   plus *B* pages before and *A* pages after (defaults B = 2, A = 3,
   tuneable from the RAM left to KOReader). Two levels:
   - rasters (ready to blit: 800 × 600 at 4 bits = 240 KB, at 8 bits =
     480 KB per page);
   - display lists (~20–60 KB per page, to be measured), kept for a wider
     window (e.g. ±8) so a page outside the raster window only needs
     rasterising.
   Eviction: farthest from the current page first; on a jump (table of
   contents, go to page) the window is rebuilt around the target.
   **Prefetch** after each turn, in the reading direction first: the core
   stays single-threaded and clock-free (invariant 1), so it exposes an
   incremental call (`engrave_step(handle, budget)` that does a bounded
   amount of work — a few measures — and returns); the host (KOReader's
   `UIManager` idle scheduling) drives it while the user reads and stops at
   the first input, so prefetch never delays a page turn. A turn onto a
   cached page is a blit only (target ≤ 50 ms, dominated by the e-ink
   refresh).
5. **Backends**: the raster backend draws directly into the caller's buffer
   (KOReader `BlitBuffer8`), with no SVG or PNG in between; the SVG backend
   serves the web, debugging and oracle comparisons.

Optimisation choices, each to be checked by a measurement in phase 0 or 7:

- **Fixed-point geometry** (`i32`, 1/1024 staff space) in layout and
  rasterising: on the Cortex-A8 the VFP is not pipelined, so floats are slow,
  and fixed-point also makes the output reproducible across targets.
- **No whole-score object graph**: layout reads the pivot model directly;
  per-page structures live in the page arena.
- **Glyph cache**: each glyph is rasterised once per staff size into a
  coverage mask; the cache is bounded (LRU, budget ~512 KB). Staff lines,
  stems, ledger lines and barlines are drawn as rectangles snapped to the
  pixel grid, not as paths.
- **Pixel-grid hinting for e-ink**: staff line spacing rounded to whole
  pixels per staff (at 200 ppi a 7 mm staff is ~13.8 px: choose 14 and
  adjust the staff size), line thickness rounded to 1 or 2 px. This counts
  for most of the perceived quality at low resolution. Then gamma and
  quantisation to 16 levels (ordered dithering optional).
- **Font subset**: only the SMuFL glyphs the engraver emits (~300), stored
  as compact quadratic outlines plus SMuFL metadata, generated at build time
  into `scoretk-smufl` (like `instruments.rs`, regenerated, never
  hand-edited).
- **Lazy, cancellable rendering with a page window**: atoms and breaks are
  cached in the handle; pages are engraved on demand and prefetched
  incrementally around the current page (stage 4b), so a normal page turn
  is a blit.
- **No threads, no clock** in the core (invariant 1); the FFI may add a
  deadline check between measures.

## 5. Phases and gates

Each phase is one or more delegated tasks, in a dedicated worktree, merged
only when its gate passes. Measurements go into this document.

| Phase | Content | Gate |
| --- | --- | --- |
| **P0 Survey and spike** | Fetch the MuseScore rendering sources; map their classes to the stages above (table in this doc); read Lomse's and Verovio's layout loops; benchmark rasterisers (own scanline vs `tiny-skia`, BSD-3) on ARM: qemu-arm with `prlimit` 96 MB, then on the Kobo; set up the device benchmark (SSH, `/usr/bin/time` or our own counter) | Written choice of rasteriser and font, with numbers |
| **P1 Skeleton** | One staff: clefs, key and time signatures, notes, rests, barlines, ledger lines; fixed spacing; SVG backend; `scoretk` facade `Format::Svg` | Corpus files with one staff render; oracle harness of § 6 running |
| **P2 Spacing and breaking** | Port MuseScore horizontal spacing and system/page breaking; Knuth–Plass option | Measure widths and system breaks equal to MuseScore 4.7.4 on ≥ 90 % of measures of the corpus |
| **P3 Chords and voices** | Stems, beams (`BeamLayout`), accidental stacking, dots, chords, seconds, multiple voices | Element positions within 0.1 staff space of the oracle on ≥ 90 % of noteheads/stems |
| **P4 Curves and text** | Ties, slurs, tuplets, articulations, dynamics, hairpins, texts, lyrics; skylines | Same tolerance, plus 0 overlaps reported by the collision checker |
| **P5 Systems and pages** | Multiple staves and parts, brackets and braces, instrument names, system and page distances, titles | Page count and page breaks equal to the oracle on ≥ 90 % of files |
| **P6 Raster and KOReader** | Raster backend into `BlitBuffer8`, `scoretk-engrave-serve` (static musl process, line protocol), Lua glue in `score.koplugin` (Verovio kept as a fallback); inputs: every format scoretk reads (`.mscz`, MusicXML, MEI, ABC, LilyPond, MIDI, GABC) | Plugin opens the corpus on the Kobo |
| **P7 Performance** | Profile on the device; meet the budgets of § 1 | All budgets of § 1 met on the device |
| **P8 Extensions** | Gregorian square notation from the GABC L6 payload (Gregorio as oracle, see `gabc.md`), NABC, tablature, percussion | One gate per extension |

Order rationale: P1–P5 are format work on the host and give the SVG output
early (useful for cantus too); P6 brings the device in as soon as the layout
is credible; P7 comes after P6 because only the device tells where time goes.

## 6. Measuring beauty and fidelity

- **Geometric oracle**: MuseScore 4.7.4 exports SVG with one element per
  object; a script extracts noteheads, stems, beams, accidentals, slurs and
  system boxes with their positions, and compares them to ours in staff
  spaces. Main figure: share of elements within tolerance, failures
  included. Same corpus and lots as the other oracles
  (`plan-fiabilite.md`).
- **Visual check**: SSIM of our raster against `mscore -o page.png` at
  the device resolution, as a second signal; never the only one.
- **Collision checker**: built into the engraver's tests; any overlap of
  bounding boxes that the oracle does not have is a defect.
- **Device review**: screenshots of the Kobo rendering are taken from the
  device's framebuffer dump only, never from the user's session.

Performance figures: peak heap (counting allocator in tests, `heaptrack` on
the host, `/proc/self/status` on the device), time to first page, time per
page, library size; for each corpus lot, worst case and median.

## Oracle fonts: forced Leland

MuseScore 4.7.4 engraves files older than 3.6 with Emmentaler: the legacy
defaults of 1.x–3.01 set `musicalSymbolFont` to Emmentaler and
`musicalTextFont` to MScore Text
(`engraving/data/styles/legacy-style-defaults-v3.mss:325-326`,
`legacy-style-defaults-v1.mss:326-327`, `legacy-style-defaults-v2.mss:326-327`;
selected by `engraving/rw/compat/readstyle.cpp:62-85` and
`engraving/style/defaultstyle.cpp:121-160`), whereas 3.02 and later set
Leland (`legacy-style-defaults-v302.mss:352-353`,
`engraving/style/styledef.cpp:590-591`).
We embed only Leland, so part of the gap on 24 of the 57 references measures
the font rather than the algorithm. `scripts/oracle/engrave/lots.sh <out>
--leland` copies every `.mscx` to `<out>/src/` and rewrites only the primary
score's `<Style>` keys (`force_leland.py`), then both MuseScore and scoretk
read the same copies. The two figures are published side by side without
replacing each other; the main figure remains the one with the file's own
font. On 25 December 2026, with Leland forced on both sides: measure widths
within 0.1 sp 283/362 → 309/362; elements within 0.1 sp on both axes
0.4669 → 0.5777; system breaks 55/56 → 54/56. A second known cause, not
removed by this option, is the FreeSerif text faces of the same legacy
defaults (`legacy-style-defaults-v3.mss:39,50,480,532,580,592`), not embedded
either: they affect the `voices` and `barline01` files.

## 7. Risks

| Risk | Mitigation |
| --- | --- |
| MuseScore layout code is large and interdependent (style, `EngravingItem` graph) | Port by stage, behind our own small structures; record each deviation |
| Fixed-point rounding drifts from MuseScore's `double` positions | Tolerance in staff spaces in the oracle; compare float and fixed builds in P2 |
| Page-local layout cannot see cross-page spanners (slurs, ties, hairpins over a page break) | Keep a small "open spanners" record per page boundary in the atoms |
| Glyph rasterising quality at 14 px staff spacing | Spike in P0; hinting of stems/lines; optional pre-rasterised masks per staff size |
| Licence of fonts and borrowed code | `NOTICE`, `licences-tierces.md`, `scripts/check-licences.py` at each phase |
| wasm growth if the engraver is added to the cantus package | Separate wasm feature; size reported at each phase |

## 8. Open decisions

1. **Fidelity vs own style**: copy MuseScore's layout exactly (measurable, the
   project's usual rule), or MuseScore by default plus a "beautiful" mode
   (Knuth–Plass, e-ink hinting) measured separately? Proposed: both, with
   MuseScore as the default.
2. **Font**: Bravura (MuseScore's default for Leland's companion, largest
   coverage), Leland (MuseScore 4's default), or Leipzig (Verovio's, small)?
   Proposed: Leland, for parity with MuseScore 4.7.4.
3. **Targets beyond the Kobo**: also the web (SVG through the wasm package
   for cantus), Android and iOS? This changes the priority of the SVG backend
   and the wasm budget.
4. **First-phase notation scope**: the corpus' common notation only, or
   Gregorian square notation early because of GABC?

## 9. Phase P0: survey and spike (2026-11-27)

Decisions now closed: MuseScore 4.7.4 layout is the default (a "beautiful" mode
is an option measured separately), the font is Leland, the first target is the
Kobo with an SVG backend alongside it (web/wasm later), and Gregorian square
notation is deferred to P8.

Citations below use `$R` = `~/tmp/scoretk/ref-musescore-474/src/engraving/`,
a read-only, unversioned extraction of tag `v4.7.4`
(`7688c005ad963ba09ee715aae53dbc7e8c9d5ef8`, verified with `git rev-parse` and
`git describe --tags --exact-match` in the already-checked-out
`~/programmes/musique/musescore/ref-musescore/.474` clone). The files were
extracted with `git archive v4.7.4 … | tar -xf -`, i.e. data only; nothing was
compiled or executed from the extraction. It holds
`rendering/score/` (105 files), `style/` and, as a transitive dependency of
`SystemLayout`, `infrastructure/skyline.{h,cpp}`: 56 396 lines in total. The
5.0 snapshot `ref-musescore/` has no `src/engraving/rendering/` directory.
The eng7 follow-up measurements (stems, bar lines, voices, lyrics) are in §13.

### 9.1 MuseScore layout classes → our stages

Line counts are `.cpp + .h` of the 4.7.4 files. "Dependency to cut" names the
`EngravingItem`-graph edge that a page-local port must replace by plain data
(model reads, atoms, skyline intervals); it is not a proposal to port the whole
class.

| MuseScore class / file | Lines | Stage | Key dependencies to cut |
| --- | ---: | --- | --- |
| `HorizontalSpacing` — `rendering/score/{horizontalspacing.cpp,.h}` | 2081 | **atoms** (min width + spring constants) | `HorizontalSpacingContext` holds `System*`, `SegmentPosition` holds `Segment*` (`horizontalspacing.h:62-93`); spacing walks `system->measures()` and `Segment`s (`horizontalspacing.cpp:47-89`, `:262-327`); per-item kerning/padding reads `EngravingItem`/`Note`/`Lyrics` pairs (`:1438-1466`, `:1479-1604`), cross-staff beams read `Segment*` pairs (`:836-1011`). Replace with a per-segment width record and margins derived from glyph metrics |
| `SystemLayout` — `rendering/score/{systemlayout.cpp,.h}` | 3516 | **breaking** (system boundaries; vertical distances) then page layout | `collectSystem` mutates `Measure`/`System` via `LayoutContext` (`systemlayout.cpp:95-458`); `getNextSystem` reuses DOM `System*` (`:516-540`); `collectElementsToLayout` walks `measure->el()`, segments and tracks (`:1371-1533`), `collectSpannersToLayout` follows `Spanner`s (`:1534-1608`); `minDistance` reads `VBox*`/`SysStaff` skylines (`:2900-2991`). Replace with atom sequences + an "open spanners" record |
| `PageLayout` — `rendering/score/{pagelayout.cpp,.h}` | 974 | **breaking** (page boundaries) / **page layout** | `getNextPage` owns `dom.pages()` and `Page*`/`System*` (`pagelayout.cpp:72-118`); `collectPage` consumes whole `page->systems()` (`:119-417`); `layoutCrossStaffElements` reaches across staves (`:418-468`); `layoutPage` positions systems (`:524-613`). Replace with a page geometry computed from system heights only |
| `MeasureLayout` — `rendering/score/{measurelayout.cpp,.h}` | 3274 | **atoms** → **page layout** | `getNextMeasure`/`layoutMeasure` mutate `Measure*` and its segments (`measurelayout.cpp:1175-1188`, `:951-1129`); courtesy clefs/keys/timesigs and headers/trailers add or remove DOM segments (`:1811-2812`); multi-measure rests clone annotations (`:194-524`, `:525-839`). Replace with flags on the atom record; no DOM insertion |
| `ChordLayout` — `rendering/score/{chordlayout.cpp,.h}` | 3677 | **page layout** | `layout(Chord*)` and `layoutPitched` read `Chord`/`Note`/`Segment`/`Staff` (`chordlayout.cpp:82-100`, `:101-348`); `layoutSpanners` (`:757-780`), `layoutStem` (`:1234-1275`), chord offsets across `Segment`s (`:1754-1886`), `fillShape` stores shapes on `Chord::LayoutData` (`:3283-3298`, `:3352-3469`). Replace with note-list + staff geometry and plain interval shapes |
| `BeamLayout` — `rendering/score/{beamlayout.cpp,.h}` | 1533 | **page layout** | `layout(Beam*)` (`beamlayout.cpp:59-125`) and `createBeams` (`:624-809`) build `Beam*` from `ChordRest*`; cross-measure beams break over `Measure*` (`:475-554`); `layoutNonCrossBeams` reads `ChordRest*` stems (`:810-845`). Replace with beam groups from model durations/dots/tuplets and atom ticks |
| `SlurTieLayout` — `rendering/score/{slurtielayout.cpp,.h}` | 3364 | **page layout** (+ open-spanner atoms at page breaks) | `layoutSystem(Slur*, System*)` (`slurtielayout.cpp:58-327`), `slurPos` (`:356-829`), `layoutTieFor`/`layoutTieBack` (`:1527-1660`) read `Spanner`, `ChordRest*`, `Note*`, `Segment*`; collision shapes are built from `ChordRest*` (`:1124-1321`), `fillShape` writes on `SlurTieSegment` (`:3206-3231`). Replace with a boundary record (start/end tick, staff, anchor) and local bezier geometry |
| `Skyline` — `infrastructure/{skyline.cpp,.h}` | 459 | **page layout** (vertical collision) | `SkylineLine::add(const RectF&, EngravingItem*)` and `Skyline::add` keep an item pointer (`skyline.h:50-52`, `:102-128`); `SystemLayout::createSkylines` reads `e->shape()` on every item (`systemlayout.cpp:1609-1725`), `updateSkylineForElement` compares item identities (`:3003-3018`). Replace by x-intervals + y-extents with no item pointer |
| `StemLayout`, `AccidentalsLayout`, `LyricsLayout`, `TupletLayout` — `rendering/score/{stemlayout,accidentalslayout,lyricslayout,tupletlayout}.*` | 609 + 1341 + 957 + 848 | **page layout** | Each takes typed `EngravingItem*`s: `StemLayout::calcDefaultStemLength(Chord*)` (`stemlayout.cpp:42-161`) is reached from `ChordLayout::layoutStem` (`chordlayout.cpp:1234-1275`); `AccidentalsLayout::layoutAccidentals(const std::vector<Chord*>& …)` (`accidentalslayout.cpp:75-109`) operates on `Accidental*`s; lyrics placement consults `SkylineLine` (`lyricslayout.h:33`, `systemlayout.cpp:918-951`); tuplets read `ChordRest*` (`systemlayout.cpp:1745-1760`). Replace with local stem/accidental/lyric/tuplet records |
| `ScorePageViewLayout`, `ScoreLayout`, `ScoreRenderer` — `rendering/score/{scorepageviewlayout,scorelayout,scorerenderer}.*` | 330 + 139 + 205 | orchestration of **breaking / page layout** (to be replaced, not ported) | `ScoreLayout::layoutRange` creates a `LayoutContext(Score*)` and dispatches by view mode (`scorelayout.cpp:47-99`); `prepareScore` deletes all `System*`/`Page*` (`:133-166` of `scorepageviewlayout.cpp`), `doLayout` loops `PageLayout::getNextPage/collectPage` (`:199-229`); `ScoreRenderer::layoutScore` delegates to it (`scorerenderer.cpp:49-52`). Our handle never owns the whole DOM layout |
| `TLayout::layoutItem` / `TDraw::drawItem` / `Paint::paintScore` — `rendering/score/{tlayout.cpp,.h,tdraw.cpp,.h,paint.cpp,.h}` | 7182 + 3656 + 295 | **display list** | `TLayout::layoutItem` dispatches on every `EngravingItem` type (`tlayout.cpp:191`); `TDraw::drawItem` dispatches on typed pointers into `muse::draw::Painter` (`tdraw.cpp:177`, `tdraw.h:191-330`); `Paint::paintScore` traverses all `score->pages()` (`paint.cpp:38-70`). Replace by one display-list item type (glyph id, line, filled path) and the two backends |
| `MStyle`, `StyleDef`, `DefaultStyle`, `PageStyle` — `style/{style,styledef,defaultstyle,pagestyle}.*` | 909 + 4415 + 216 + 305 | all stages (constants) | `MStyle::styleV/styleD/styleMM` (`style.h:40-65`) and the `StyleDef::styleValues` table (`styledef.cpp:40-57`: A4 210×297 mm, printable 180 mm, 15 mm margins, 6.5 sp staff distance, 8.5 sp minimum system distance) give the values to freeze; `DefaultStyle::init` loads `.mss` files from disk (`defaultstyle.cpp:37-41`, `:57-86`) and `pagestyle.cpp:26-41` lists the page keys. A generated constant table replaces `MStyle` and all file I/O |

The fetched `rendering/score/` tree also contains the per-element layout
families that P3–P5 will consult family by family (e.g.
`headerfooterlayout.cpp` 527, `boxlayout.cpp` 362, `arpeggiolayout.cpp` 375,
`tupletlayout.cpp` 792, `dynamicslayout.cpp` 239, `textlayout.cpp` 414,
`autoplace.cpp` 461, `verticalgapdata.cpp` 257), plus the debug/dump helpers
(`debugpaint.cpp` 321, `paintdebugger.cpp` 240, `dumplayoutdata.cpp` 45) which
are not part of the port. The full 4.7.4 `tlayout.cpp` (6 781 lines) is the
measure of the work to avoid: our stage 4 emits a small display list instead of
an `EngravingItem`-typed draw dispatch.

### 9.2 Lomse and Verovio: layout loops and output backends

Sources read only (nothing built or run): `$L` =
`~/programmes/musique/lomse-eval/lomse/` (MIT, `LICENSE:1-21`) and `$V` =
`~/programmes/liseuse/koreader/plugins/score.koplugin/vendor/verovio/`
(LGPL-3.0-or-later, `COPYING.LESSER:1-6`).

| Idea worth taking | Source, with lines | How it maps to our stages | What not to copy |
| --- | --- | --- | --- |
| **Incremental page layout**: per-page entry point that keeps its cursor and resumes; when the page is full it returns "not finished" and the parent allocates a new page | `$L/src/graphic_model/layouters/lomse_score_layouter.cpp:181-268` (the comment at `:183-187` says `layout_in_box()` is invoked once per page, must not reinitialise and must continue from the current state; `:252-256` returns `k_layout_not_finished`) | Stage 3/4b: the `engrave_step(handle, budget)` call engraves one page from cached atoms; the host drives it between page turns | `$L/src/graphic_model/layouters/lomse_document_layouter.cpp:58-77` retries up to 30 times and `:80-98` deletes the whole `GraphicModel` on each failed trial. We never restart from the score |
| **Two-phase "measure then create" atoms** (Lomse's *engrouters*) | `$L/include/lomse_engrouters.h:70-120` (`Engrouter::measure()` and `create_gm_object()`); `$L/src/graphic_model/engravers/lomse_engrouters.cpp:57-126` measures an engrouter, compares its width with the available space, and saves a pending one for the next line | Stage 1: compute width/spring per atom first; stage 4 emits geometry only after the break is known | Each engrouter keeps `ImoContentObj*`, `ImoStyle*` and a six-field `LineReferences` (`lomse_engrouters.h:72-81`); our atom stores plain numbers, no model pointers |
| **Line breaks once, then per-system engraving** | `$L/src/graphic_model/layouters/lomse_score_layouter.cpp:157-179` splits the content into columns and runs the spacing algorithm; `:504-527` decides line breaks only on the first page; `:708-720` still exposes all columns; `$L/src/graphic_model/layouters/lomse_system_layouter.cpp:156-187` fills a system with columns, justifies and resolves collisions | Stages 1–2: whole-score atoms and breaks, then each system is engraved independently | `ScoreLayouter`/`SystemLayouter` keep all columns, boxes and layouters alive (`lomse_score_layouter.cpp:150-154`, `:730-760`; `lomse_system_layouter.cpp:238-260`); keep only compact atoms across pages |
| **Vertical profile / skyline collisions** | `$L/src/graphic_model/layouters/lomse_system_layouter.cpp:213-237` builds the profile, `:695-767` moves staves apart, `:904-926` sets up the auxiliary-shape aligner | Stage 3: vertical collision from skyline intervals, no object graph | In Lomse the profile shapes are `GmoShape`s tied to `Imo` objects; ours are intervals in a page arena |
| **AGG-style integer-coverage scanline raster into a caller buffer** | `$L/include/lomse_renderer.h:168-182` attaches `renderer_base`/`renderer_scanline_aa_solid` to a user buffer, `:229-247` runs `agg::rasterizer_scanline_aa<>` + `agg::scanline_p8` with gamma; `$L/src/agg/include/agg_rasterizer_scanline_aa.h:203-241` sweeps cells one scanline at a time | Stage 5: one scanline buffer reused across glyphs, writing directly into `BlitBuffer8`, no intermediate full-page image | `$L/src/agg/include/agg_rasterizer_cells_aa.h:467-490` grows cell blocks per rasteriser and `:648-655` allocates sorted cells and sorted Y arrays; do not rasterise a whole page as one path — cache bounded per-glyph masks (§ 4) |
| **One SVG element per object, with glyph definitions emitted once** | `$L/src/render/lomse_svg_drawer.cpp:51-63`, `:135-157`, `:190-208` (paths, quadratic/cubic segments, fill/stroke), `$L/src/mvc/lomse_graphic_view.cpp:775-786` renders one page; `$V/src/svgdevicecontext.cpp:103-128` deduplicates SMuFL glyph refs, `$V/src/toolkit.cpp:1731-1783` builds the SVG for one page | SVG backend for debugging/oracle diffs and later web; geometry oracle of § 6 needs element-level output | `$V/src/toolkit.cpp:1670-1722` + `$V/src/view_page.cpp:66-99` walk the whole page DOM again for each render; the KOReader plugin writes every page to SVG files on disk and rasterises them in a second pass (`~/programmes/liseuse/koreader/plugins/score.koplugin/verovio.lua:376`, `:413-424`). Our SVG backend emits from the display list; the raster backend never goes through SVG |
| **One alignment position per tick, shared by all elements** (*HorizontalAligner*, *VerticalAligner*) | `$V/include/vrv/horizontalaligner.h:77-105` (`Alignment` = time + `xRel`) and `:298-335` (`AlignmentReference` per element); `$V/src/horizontalaligner.cpp:154-177` creates an `Alignment` per distinct time/type; `$V/include/vrv/verticalaligner.h:33-75`, `:180` (`SystemAligner`/`StaffAlignment`) | Atoms keyed by segment/tick; one x per segment, one y per staff; no per-element alignment objects | Verovio attaches `AlignmentReference`s to elements and caches layout coordinates on every `LayerElement`, `Arpeg` and `Measure` (`$V/src/cachehorizontallayoutfunctor.cpp:27-48`; `include/vrv/horizontalaligner.h:298-335`): memory proportional to the score, unlike our page arena |
| **Horizontal layout, cast-off, then per-page vertical layout** | `$V/src/doc.cpp:1046-1110` lays out the whole score on one page then casts off into systems/pages; `$V/src/page.cpp:221-245`, `:396-420`, `:499-506`, `:509-530` lays out and justifies a page, with a cached horizontal pass | Stages 1–2 spread the one-off horizontal work, stage 3 stays page-local | `Doc::UnCastOffDoc` (`$V/src/doc.cpp:1155-1185`) rebuilds all pages when the cache is reset; `MeasureAligner::Reset` (`$V/src/horizontalaligner.cpp:132-146`) allocates four `Alignment`s per measure plus one per time/type. Our atoms keep one compact record per measure instead |

Net conclusion for P0: take the *resumable page loop*, the *measure-first atom*
pattern, a *bounded scanline rasteriser* and a *display-list-driven SVG output*;
reject whole-document retries, per-element alignment/cache objects, per-page DOM
traversals and SVG files on disk. These are architectural choices, not ports of
Lomse or Verovio code; no source from either engine is distributed.

### 9.3 Rasteriser spike: in-house scanlines vs `tiny-skia`

New crate `crates/scoretk-render-raster` (GPL-3.0-only, `#![no_std]` + `alloc`,
no dependency): `Point`/`Path` in fixed point 1/256 px, `Gray8` caller-owned 8-bit
buffer, `fill_rect` for pixel-snapped lines and `fill_path` for quadratic outlines.
`fill_path` computes exact x-crossings of lines and quadratics (integer quadratic
solver, no `libm`) on four subrows per pixel and accumulates horizontal coverage
in 1/256 px units. `tiny-skia` 0.11.4 is a **dev-dependency of `benches/spike.rs`
only** (declared in `docs/licences-tierces.md`), never linked into a delivered
crate.

The scene is one dense synthetic page, 800 × 600: 5 systems × 2 staves,
**600 quadratic noteheads** (four quadratic edges each) from one hardcoded
outline, plus 660 pixel-snapped rectangles (staff lines, stems, barlines). Both
rasterisers draw the same scene, and both allocate their output buffer inside
the measured region (480 152 B grey for ours, 1 982 895 B RGBA for tiny-skia).
The benchmark uses a counting global allocator and reports the median of N
iterations. Commands: `cargo bench -p scoretk-render-raster --bench spike -- 20`
(host) and the cross-built binary run through `qemu-arm`.

| Environment | Scanline, median per page | tiny-skia, median per page | Peak heap (ours / tiny-skia) |
| --- | --- | --- | --- |
| Host x86-64, 3 batches of 20 iterations | 1.8–3.5 ms | 13.2–27.5 ms (≈ 7.9× slower in each batch) | 480 152 B / 1 982 895 B |
| `qemu-arm`, ARMv7, 4 batches of 10 iterations | 62–133 ms | 153–276 ms (1.3–4.1× slower per batch) | same heap figures |

Cross-building **was possible**: the dev shell's Rust 1.100.0 has no ARMv7
`std`, so `rust-overlay` was used outside the repository to produce a matching
1.100.0 toolchain with the `armv7-unknown-linux-gnueabihf` target; linking used
the Nixpkgs `armv7l-unknown-linux-gnueabihf-gcc` wrapper, and execution used
`qemu-arm -L <glibc-armv7l-store-path>`. Nothing was added to `flake.nix` and
no cross toolchain is needed to build the workspace.

**Choice: keep the in-house scanline rasteriser**, and keep `tiny-skia` only in
the benchmark as a reference. Reasons: ≈ 8× faster on the host, faster in every
ARM batch, 4× less peak heap, no third-party dependency, direct write into the
caller's grey buffer, fixed-point output reproducible across targets. Its cost
is that it is not yet a complete engraving rasteriser: no cubic segments, no
font outlines, no stroke joins, no glyph cache and no gamma/dithering to 16
grey levels yet; P1–P6 will add what the display list actually needs.

What is **not** proved by this spike: visual parity with MuseScore 4.7.4 (no
SSIM or oracle comparison yet), behaviour on a real display list with text and
beams, quality at a 14 px staff, and real device time (QEMU timings above vary
by up to 2× between batches and are not a Kobo measurement). The `prlimit`/SSH
device benchmark of the P0 gate remains to be done on the Kobo.

### 9.4 Leland subset feasibility (no crate generated yet)

Data inspected locally, nothing downloaded and no script from a font package
executed. `$FL` = `~/programmes/liseuse/koreader/plugins/score.koplugin/vendor/verovio/fonts/Leland/`
(and `$VD` = the sibling `data/`): `Leland.otf` 89 132 B (CFF, cubic),
`Leland.svg` 280 307 B (`FontForge`/copyright header at `:5-7`, 488 glyphs with
path data, first glyph at `:28`), `leland_metadata.json` 150 602 B (30
`engravingDefaults` at `:2`, `fontVersion` 0.80 at `:38`, 489 bounding boxes
from `:39`, anchors from `:5225`), and `$VD/Leland.xml` 45 013 B / 792 lines
(bounding boxes and anchors in staff spaces). Licence: all Verovio fonts are
SIL OFL (`fonts/README.md:13` of the Verovio source tree); the SVG itself names
MuseScore BVBA and Klaus Rettinghaus (`Leland.svg:5-7`). The OFL text is not
present next to these files, so it will have to be shipped with the generated
crate, and `NOTICE`/`licences-tierces.md` updated at that time.

Measured subset: the 293 glyph names in the SVG that start with a notation
family the engraver will emit (notehead, clef, accidental, rest, flag, beam,
dot, dynamic, artic, slur, tie, fermata, trill, turn, breath, caesura, timeSig,
barline, bracket, brace, pedal, hairpin, ornament, fingering, harmonic, mordent,
arpeggio, glissando, repeat), all 293 present in the OTF. The SVG path text for
those glyphs contains 9 608 cubic `c` plus 874 smooth-cubic `s` commands
(≈ 21.7 cubic segments/glyph) and 4 394 line commands (≈ 9.7/glyph), averaging
460 B of path text per glyph. Converting the OTF with fontTools 4.61.1
`Cu2QuPen` (measurement only; fontTools is not a project dependency) gives:

| Cubic→quadratic error (font units, upem 1000) | Quadratic segments | Line segments | Outline bytes at 8 B/quad + 4 B/line |
| --- | ---: | ---: | ---: |
| 0.5 | 14 539 | 2 589 | 126 668 B |
| **1.0 (proposed)** | **11 614** | **2 589** | **103 268 B** |
| 2.0 | 10 020 | 2 589 | 90 516 B |

The proposed binary layout per glyph is a u16 glyph id/codepoint, i16 advance
width, four i16 bbox values and a contour/segment count (≈ 17 B/glyph), then
quadratics as four i16 coordinates (control + endpoint) and lines as two i16
coordinates. Metadata from the JSON subset: 293 bboxes, 283 anchors over 109
glyphs, 10 distinct SMuFL anchor names (`stemUpSE`, `cutOutNE`, …), 30
`engravingDefaults`.

| Component | Estimate |
| --- | ---: |
| Quadratic + line outlines (error 1.0, above) | 103 268 B |
| Per-glyph headers (293 × 17 B) | 4 981 B |
| Advance, bbox, codepoint (293 × 12 B) | 3 516 B |
| Anchors (283 × 5 B) + 10 names | ≈ 1 535 B |
| 30 engraving defaults, i16 fixed point | ≈ 120 B |
| **Total, raw generated constants** | **≈ 113 KB (≈ 111 KiB)** |
| With ≈ 10 % alignment/padding margin | ≈ 125 KB |

This is well inside the 400 KB font-data budget of § 1; even the stricter
error-0.5 conversion stays near 137 KB. Alternates (30), ligatures (7),
optional glyphs (1) and text fonts are excluded.

### 9.5 P1 font generation (2026-11-27)

**Done (P1).** The font bundled in MuseScore 4.7.4 (`git archive v4.7.4
fonts/leland`, nothing compiled or executed) is byte-identical to the Verovio
0.80 copy for `Leland.otf` (SHA-256 `293788a4…`) and `leland_metadata.json`
(`41a3dcd4…`); the MuseScore originals are vendored in
`crates/scoretk-smufl/fonts/leland/` with the OFL-1.1 text, FAQ and font log.
`scripts/gen-smufl-subset.py` is a **dependency-free** `python3 -I` script: it
parses the CFF/Type2 charstrings, `cmap` and `hmtx` with the Python standard
library and converts cubics to quadratics at a stricter tolerance of 0.5 font
units. Regeneration command (the generated file is never hand-edited):

```sh
python3 -I scripts/gen-smufl-subset.py \
  crates/scoretk-smufl/fonts/leland crates/scoretk-smufl/src/glyphs.rs
```

Measured output at P1: **308 glyphs, 10 468 quadratic and 3 281 line segments
(14 386 edges), 339 anchors over 10 anchor names, 29 numeric
`engravingDefaults`**. In eng5 the CFF interpreter was fixed to include the
first segment of every contour (which the old reader treated as a starting
point), so the regenerated tables contain **11 365 quadratics and 3 309 lines
for the SMuFL subset**; the Edwin subset contains 12 312 edges for 167
codepoints per style. The generated constants occupy about 107 KB of binary
data (the Rust source is ~500 KB of text); the font and metadata vendored as
generation input are 239 KB, with the OFL documents 313 KB in total, still
inside the 400 KB font-data budget. The remaining gates are a perceptual check
of the Cu2Qu tolerance at a 14 px staff and the geometric oracle of § 6.

### 9.6 P1 geometric oracle (2026-11-27)

`scripts/oracle/engrave/` exports the SVG of the 44 **single-staff** corpus
files with MuseScore 4.7.4 (`refs.sh`, `xargs -P 2`) and with our CLI
(`ours.sh`, `xargs -P 2`, `timeout 10 prlimit --as=2000000000`). `compare.py`
reads both SVGs as data, derives the staff scale from each document's own
staff lines, extracts notehead centres, stem extents and bar lines, and
matches them one-to-one (nearest first). Unmatched elements and failures are
counted in the denominator. Baseline results, 44 files, 0 failures, 1 319
elements:

| Metric | Value |
| --- | ---: |
| Within 0.1 sp, both axes | 0.0030 (4 / 1 319) |
| Within 0.1 sp, x only | 0.0106 |
| Within 0.1 sp, y only | 0.2600 |
| Vertical pitch / ledger agreement | 0.5138 (508 matched noteheads) |
| Stem-length agreement | 0.1053 (380 matched stems) |

Horizontal agreement is expected to stay low until P2 (fixed proportional
spacing by construction). The vertical figures are the meaningful P1 signal;
they are limited by clef/transposition handling (only the written pitch and
5-line staves are modelled), by accidental placement and by the remaining
stem-shortening cases. Reproduce with
`scripts/oracle/engrave/mesure.sh <out> <scoretk-binary>`; raw per-file rows
are in `<out>/raw.jsonl` and the summary in `<out>/resume.md`.

### 9.7 Oracle correction and P1 debt (2026-11-27)

`compare.py` originally converted every element to coordinates relative to
the **first** staff system of the page. With several systems per page, the
nearest-y matcher paired a note on system 4 of the reference with a note on
system 1 of ours: the reported pitch figure measured the system distance,
not the pitch. `staff_systems()` now groups staff lines into five-line
systems and each note, stem and bar line is localised to its own system
before matching. Noteheads are compared at their bounding-box centre in both
SVGs (scoretk's SMuFL outline has its origin at the head's left edge).
`worst.py <out> [count] [kind]` dumps the worst element-level differences.

Re-running the **unchanged** P1 SVGs with the corrected oracle gives:

| Metric | Original | Corrected |
| --- | ---: | ---: |
| Within 0.1 sp, both axes | 0.0030 | 0.0083 |
| Within 0.1 sp, x only | 0.0106 | 0.0159 |
| Within 0.1 sp, y only | 0.2600 | 0.4898 |
| Vertical pitch / ledger agreement | 0.5138 | **0.9547** (508 noteheads) |
| Stem-length agreement | 0.1053 | **0.0711** (380 stems) |

So the pitch debt was mostly a measurement artefact; the remaining pitch
differences are 23 noteheads (worst: 4.5 sp in `testMultiInstrumentPart3`,
from clef handling). Stem length is a real defect: `copypaste_parts` has
stems of 6.83/5.83 sp in MuseScore against 3.50 sp in ours, because
`StemLayout::calcDefaultStemLength`'s final "extend to the middle line" step
(`stemlayout.cpp:122-159`) is not ported yet.

Fix applied in step 0: the middle-line extension, the drawn stem anchor
(`tdraw.cpp:2602-2614`, calibrated to 0.235 sp against the 4.7.4 SVG),
multi-voice stem directions by track parity (`chordlayout.cpp:1584-1588`),
all voices of a segment instead of only the first, and an upright-glyph fix
in both backends (SMuFL y is up-positive, the canvas y is down-positive).

| Metric | P1 before | After step 0 |
| --- | ---: | ---: |
| Within 0.1 sp, both axes | 0.0083 | 0.0083 |
| Within 0.1 sp, y only | 0.4898 | 0.5246 |
| Vertical pitch / ledger agreement | 0.9547 | **0.9652** (517 noteheads) |
| Stem-length agreement | 0.0711 | **0.6967** (389 stems) |

The pitch target (≥ 95 %) is met. The stem-length target (≥ 90 %) is **not**:
the remaining deficits are special noteheads (`testNoteheads2`: 9/26),
beams/tuplets (`testTuplets8`: 9/21, `Beam-CrossM1`: 3/9) and multi-voice
overlaps (`voiceswitching`: 24/62), all belonging to P3's beam/voice work.
`worst.py /tmp/oracle-engrave 20 Stem` lists the worst cases.

### 9.8 Header segment (step 1, 2026-11-27)

The first measure's x positions are now derived from SMuFL outline widths and
the 4.7.4 style defaults (`horizontalspacing.cpp:1183-1214`,
`styledef.cpp:174-190`, `:220`, `:241`): clef at `clefLeftMargin` 0.75 sp,
width + `clefKeyRightMargin` 0.8 sp before the key, one accidental width +
`keysigAccidentalDistance` 0.3 sp between key accidentals,
`keyTimesigDistance` 1.0 sp before the time signature, and
`barNoteDistance` 1.25 sp before the first chord. `DisplayItem::bbox` gives
each emitted item's box and a unit test asserts that clef, key, time and
notehead boxes do not intersect.

| Metric | After step 0 | After step 1 |
| --- | ---: | ---: |
| Within 0.1 sp, both axes | 0.0083 | **0.0174** (23/1319) |
| Within 0.1 sp, x only | 0.0159 | **0.0273** |
| Within 0.1 sp, y only | 0.5246 | 0.5269 |
| Vertical pitch / ledger agreement | 0.9652 | 0.9652 |
| Stem-length agreement | 0.6967 | 0.6967 |

### 9.9 Horizontal springs (step 2, 2026-11-27)

Each chord/rest atom now carries the spring of `HorizontalSpacing`: natural
width `3.5 sp * measureSpacing^log2(ticks / quarter)` (`horizontalspacing.cpp:
730-812`), bounded below by notehead + accidental + dot widths plus
`minNoteDistance` 0.35 sp (`:1216-1276`, `styledef.cpp:219`). The slope-1.5
values are precomputed in 1/1024 so the `no_std` crate needs no `libm`;
`MeasureAtom::spring` is the sum of segment stretches (spring constant
`1 / stretch`, `horizontalspacing.cpp:204`).

The oracle's x figures do not improve yet: MuseScore **justifies** a system
by stretching its springs to the printable width, which arrives in step 3.
For `measure-4`, reference quarters are 6.8 sp apart against our unstretched
3.5 sp.

| Metric | After step 1 | After step 2 |
| --- | ---: | ---: |
| Within 0.1 sp, both axes | 0.0174 | 0.0175 (23/1318) |
| Within 0.1 sp, x only | 0.0273 | 0.0273 |
| Within 0.1 sp, y only | 0.5269 | 0.5303 |
| Vertical pitch / ledger agreement | 0.9652 | 0.9571 (513 noteheads) |
| Stem-length agreement | 0.6967 | 0.7013 (385 stems) |

### 9.10 Systems and pages (step 3, 2026-11-27)

`breaking.rs` collects measures into systems from atom widths only
(`systemlayout.cpp:95-225`) and assigns systems to pages using
`minSystemDistance` 8.5 sp and the A4 printable height
(`pagelayout.cpp:140-265`, `systemlayout.cpp:2900-2991`). Systems are
justified with the spring force of `stretchSegmentsToWidth`
(`horizontalspacing.cpp:1087-1111`): chord/rest widths become
`force * stretch` while header segments keep their style widths. The last
system is left unstretched when it fills less than `lastSystemFillLimit`
0.3 and nothing follows (`systemlayout.cpp:459-489`). `Engraver::page(n)`
reads only the systems assigned to page `n`; no `Score` is touched.

For `measure-4`, quarters are now 6.9 sp apart against MuseScore's 6.8 sp
(3.5 sp before justification). The residual offset of the first notehead
(6.3 sp vs 8.6 sp) comes from measures without explicit key/time segments.

| Metric | After step 2 | After step 3 |
| --- | ---: | ---: |
| Within 0.1 sp, both axes | 0.0175 | 0.0061 (8/1312) |
| Within 0.1 sp, x only | 0.0273 | 0.0244 |
| Within 0.1 sp, y only | 0.5303 | 0.5755 |
| Vertical pitch / ledger agreement | 0.9571 | 0.9652 (517 noteheads) |
| Stem-length agreement | 0.7013 | 0.6967 (389 stems) |

### 9.11 P2 gate (step 4, 2026-11-27) — **not met**

`compare.py` now derives measure widths from consecutive bar lines of each
system and compares them elementwise (unmatched measures count in the
denominator); it also reports files whose per-system measure counts match.
A layout bug was fixed on the way: a stretched measure was drawn with
scaled segment widths but the next measure was advanced by its natural
width.

| Metric | Before P2 | After P2 | Gate |
| --- | ---: | ---: | ---: |
| Measure widths within 0.1 sp | — | **0.0178** (5/281) | ≥ 0.90 — **failed** |
| Files with identical system breaks | — | **17/44** | ≥ 0.90 — **failed** |
| Within 0.1 sp, both axes | 0.0083 | 0.0115 (15/1307) | — |
| Within 0.1 sp, y only | 0.4898 | 0.6205 | — |

The remaining causes are the first-note offset in measures without explicit
key/time segments (6.3 sp vs 8.6 sp in `measure-4`), per-measure user
stretch and courtesy headers/trailers that change a system's natural width
before justification (`measurelayout.cpp:1811-2812`). P2 is therefore not
closed: the atoms and breaking plan are in place, but their width parity is
not yet at the acceptance threshold. See §9.12-§9.15 for the subsequent
steps and the final measured state; the gate remains **not met**.

### 9.12 Accidentals before their notehead (step 5, 2026-11-27)

`place_chord` used a fixed `x - 3.5 sp` offset for every accidental. With a
stretched system that offset landed on the *preceding* notehead: in
`copypaste_parts` measure 1 the G was drawn, then the ♯ of the following G♯
appeared 1.6 sp to its right. The offset is now derived from the glyph's own
bbox plus `accidentalDistance` 0.25 sp (`accidentalslayout.cpp:286-305`,
`:745-767`, `styledef.cpp:243`); a bbox unit test asserts that the accidental's
right edge is exactly 0.25 sp to the left of the head's left edge and that it
is emitted first in the display list. Before/after PNGs:
`/tmp/copypaste_parts-before.png`, `/tmp/copypaste_parts-after-accidental.png`,
with `/tmp/copypaste_parts-ref.png` as the oracle.

| Metric | Before | After |
| --- | ---: | ---: |
| Measure widths within 0.1 sp | 0.0178 (5/281) | 0.0178 (5/281) |
| Files with identical system breaks | 17/44 | 17/44 |
| Stem-length agreement | 0.6967 | 0.6967 |
| Vertical pitch/ledger agreement | 0.9652 | 0.9652 |

No horizontal metric changes: the accidental's *x* influences collision
spacing in MuseScore but our atom widths ignore it (P3 work).

### 9.13 Oracle correction for bar lines (step 6, 2026-11-27)

`compare.py` grouped bar lines by their **system-local** y, which is the
same on every system: all systems of a page were merged into one sequence
and consecutive widths could be negative. It also counted the two strokes
of a MuseScore double/final bar line (0.6-1.1 sp apart) as two successive
measure boundaries. Grouping is now by absolute y, double strokes within
1.5 sp merge into one boundary, and a plain start bar line is no longer
drawn by our engraver (the 4.7.4 SVG has none). The published 5/281 and
17/44 P2 figures were measured with the old grouping; on the *unchanged*
SVGs the corrected oracle gives:

| Metric | Old oracle | Corrected oracle |
| --- | ---: | ---: |
| Measure widths within 0.1 sp | 0.0178 (5/281) | 0.0148 (3/203) |
| Files with identical system breaks | 17/44 | 27/44 |
| Stem-length agreement | 0.6967 | 0.6967 |

The 203 vs 281 denominator is the count of real measure boundaries after
merging doubles; failures remain in the denominator. The corrected figures
are the baseline for the remaining P2 steps.

### 9.14 Style-aware spacing and breaking (step 7, 2026-11-27)

The engraver now derives its page geometry from the score's `<Style>`
instead of the 4.x defaults: `pagePrintableWidth`, page margins, `Spatium`,
`barNoteDistance` (0.6 sp in `measure-4`), `systemHeaderTimeSigDistance`
2 sp and `enableIndentationOnFirstSystem` (4.x indents the first system by
5 sp, 3.x does not; `styledef.cpp:43,143,186,225,539-540`). The first note
now sits at its own header x, the bar line at the last segment's right edge
(`horizontalspacing.cpp:1148-1152`), and the generated final double bar line
(reserved as `endBarWidth + endBarDistance`, `styledef.cpp:147,149`) is no
longer counted as a spring. The clef and a non-C key signature are generated
at every system start (`measurelayout.cpp:2530-2660`) and multi-measure rests
fold their source measures with `durationStretchForMMRests`
(`horizontalspacing.cpp:773-803`). A short last system is justified as long
as it contains a measure (`systemlayout.cpp:459-489`).

| Metric | Corrected baseline | After step 7 | Gate |
| --- | ---: | ---: | --- |
| Measure widths within 0.1 sp | 0.0148 (3/203) | **0.3750 (72/192)** | ≥ 0.90 — failed |
| Files with identical system breaks | 27/44 | **34/44** | ≥ 0.90 — failed |
| Stem-length agreement | 0.6967 | 0.6967 | ≥ 0.90 — failed |
| Within 0.1 sp, x only | 0.0207 | 0.2883 | — |

The denominator drops from 203 to 192 because multi-measure rests are now
folded like MuseScore's displayed measures. `userStretch` is not a cause in
this corpus: no `.mscx` contains `<stretch>`; the remaining deficits are
text/harmony-driven segment widths (P4), multi-voice stems (P3) and a few
courtesy-header cases.

### 9.15 Stem anchors per notehead (step 8, 2026-11-27)

Special noteheads no longer all render as `noteheadBlack`: `NoteHeadGroup`
is mapped to the corresponding SMuFL head, and each head's `stemUpSE` /
`stemDownNW` anchor shifts the drawn stem end and `shortestStem`
(`stemlayout.cpp:60-63, 220-228, 345-373`; `tlayout.cpp:5180-5201`). The
shortening cap for traditional flags was widened to two quarter spaces to
match the measured 4.7.4 lengths.

| Metric | Before | After | Gate |
| --- | ---: | ---: | --- |
| Stem-length agreement (389 matched stems) | 0.6967 | **0.7404** | ≥ 0.90 — failed |
| Stem length excluding the three beam-heavy files (352 stems) | — | 0.7727 | reported for context only |
| Measure widths within 0.1 sp | 0.3750 | 0.3750 | ≥ 0.90 — failed |
| Files with identical system breaks | 34/44 | 34/44 | ≥ 0.90 — failed |

Beams and grace notes are P3 work (`Beam-CrossM1`, `testTuplets8`,
`copypaste_tuplet_01`); the second figure above is reported alongside the
first, never in place of it. The remaining non-beam deficits are mostly
0.25–0.5 sp shortening differences in multi-voice and lyric-bearing scores.

### 9.16 Regression from eng2b: short last system (step 0, 2026-11-27)

Step 7 justified every system, including a final system holding one measure.
`SystemLayout::shouldBeJustified` (`systemlayout.cpp:459-489`) actually leaves
a system unstretched when `curSysWidth / targetSystemWidth < lastSystemFillLimit`
(0.3) **and no measure follows**. The eng3 breaking plan now applies that
exact rule using each score's own `lastSystemFillLimit`; a short last system
with a following measure is still justified. Complementary check over the six
corpus files whose reference ends with a single short system: the bar line of
that system is at the oracle x (within 0.1 sp) in 1/6 files after the fix
against 0/6 before (the other five are 0.19–0.94 sp off from unrelated
header offsets, down from 74–93 sp). Before/after/reference PNGs of
`copypaste_parts`: `/tmp/copypaste_parts-p3-before.png`,
`/tmp/copypaste_parts-p3-step0.png`, `/tmp/copypaste_parts-p3-ref.png`.

| Metric | Before step 0 | After step 0 | Gate |
| --- | ---: | ---: | --- |
| Measure widths within 0.1 sp | 0.3750 (72/192) | 0.3594 (69/192) | ≥ 0.90 — failed |
| Files with identical system breaks | 34/44 | 34/44 | ≥ 0.90 — failed |
| Stem-length agreement | 0.7404 (288/389) | 0.7404 (288/389) | ≥ 0.90 — failed |
| Short last-system x within 0.1 sp | 0/6 | 1/6 | complementary |

The headline width figure drops by three measures: they were counted as
matching only because a wrongly justified system pushed a bar line onto a
reference boundary by coincidence. Fidelity of the last system is the
regression being repaired; the width metric remains the primary P2 figure.

### 9.17 Beams, grace notes and stem direction (steps 1–2, 2026-11-27)

Beam groups now come from `BeamMode`, `<Beam>` starts and measure boundaries
(`beamlayout.cpp:546-809`, `:622-809`); the model carries a new
`ChordRestEngraving::beam_start` flag so an empty 4.x `<Beam>` still starts a
group. The slab, slant and stem extension follow `createBeamSegment`
(`beamlayout.cpp:1215-1307`) and `calculateAnchors`
(`beamtremololayout.cpp:591-770`): max slope by interval and beam width,
quarter-space anchors, and stems ending at the beam centre
(`tdraw.cpp:920-936`). Automatically grouped beams (tuplets) still use the
default stems — their slant depends on tuplet grouping not yet ported; the
main figure below includes them, no file is excluded. Grace notes before a
chord are emitted at `graceNoteMag` (`chordlayout.cpp:631-645`) with their
own stems. Finally, `computeAutoStemDirection` (`chordlayout.cpp:1626-1642`)
returns 0 when the notes cancel, so a middle-line note gets a **down** stem;
the old `true` default put those stems on the wrong side of the head.

| Metric | After step 0 | After steps 1–2 | Gate |
| --- | ---: | ---: | --- |
| Stem-length agreement (389 → 395 stems) | 0.7404 (288/389) | **0.8000** (316/395) | ≥ 0.90 — failed |
| Within 0.1 sp, both axes | 0.2887 (364/1261) | 0.2871 (362/1261) | — |
| Vertical pitch/ledger agreement | 0.9613 (517) | 0.9618 (523) | ≥ 0.95 — met |
| Measure widths within 0.1 sp | 0.3594 (69/192) | 0.3594 (69/192) | ≥ 0.90 — failed |
| Files with identical system breaks | 34/44 | 34/44 | ≥ 0.90 — failed |

The 395-stem denominator includes the six grace stems newly drawn (they
were unmatched before); 316 agree, against 288 before. The slight fall of
the both-axes share is those grace noteheads/stems, whose x is still
approximate. Before/after/reference PNGs of `Beam-CrossM1`:
`/tmp/beam-before.png`, `/tmp/beam-after.png`, `/tmp/beam-ref.png`.

### 9.18 Voices, chords and key cancellations (steps 3–4, 2026-11-27)

The remaining P3 items are ported as follows:
- voice-2 rests move one line space down (`restlayout.cpp:694-765`);
- noteheads of colliding voices shift right by a head width + 0.15 sp
  (`chordlayout.cpp:2060-2140`);
- seconds mirror the head on the stem side (`chordlayout.cpp:2309-2410`);
- key changes cancel the previous key's accidentals with naturals before
  drawing the new ones (`measurelayout.cpp:2597-2660`):
  `copypaste_parts` measure 3 now shows the four naturals missing before
  this step (9 accidentals instead of 5 in the page SVG).

An attempt to estimate lyrics/harmony/tempo text widths from character
counts made 17/44 systems break like the oracle instead of 34/44: the
rough estimate inflated atoms enough to move breaks. It was reverted. A
faithful port needs real text glyph metrics (P4), so attached-element
spacing remains debt here. Courtesy clefs/keys at system ends are not
triggered by any single-staff corpus file and are likewise deferred.

| Metric | Before steps 3–4 | After | Gate |
| --- | ---: | ---: | --- |
| Stem-length agreement | 0.8000 (316/395) | 0.8000 (316/395) | ≥ 0.90 — failed |
| Within 0.1 sp, both axes | 0.2871 (362/1261) | 0.2895 (365/1261) | — |
| Vertical pitch/ledger agreement | 0.9618 (523) | 0.9618 (523) | ≥ 0.95 — met |
| Measure widths within 0.1 sp | 0.3594 (69/192) | 0.3594 (69/192) | ≥ 0.90 — failed |
| Files with identical system breaks | 34/44 | 34/44 | ≥ 0.90 — failed |

Before/after/reference PNGs of `copypaste_parts`:
`/tmp/copypaste_parts-p3-before.png`, `/tmp/copypaste_parts-after.png`,
`/tmp/copypaste_parts-ref.png`.

### 9.19 Beam anchors and stem ends (eng3b, step 1, 2026-11-27)

Review of `/tmp/beam-after.png` against `/tmp/beam-ref.png` (`Beam-CrossM1`)
showed the beam slab stopping short of the outer stems by one notehead
width: `plan_beams` used each chord's notehead x, while `place_chord` draws
the stem at the head's right edge (`StemLayout::stemPosX`). The slab now
runs between the stem positions (`beamtremololayout.cpp:1293-1328`), the
height comes from the stem's own anchor line (`chordBeamAnchorY`,
`:1368-1375`), and the slant is flattened when an inner note is more
extreme than both ends (`getSlopeConstraint`, `:1157-1178`). The flat-beam
anchor shift follows `offsetBeamWithAnchorShortening` (`:213-286`),
calibrated against the second group of `Beam-CrossM1` (1.25 sp above the
staff, stems 3.5/2.5/3/4 sp). The slab remains symmetric around its segment
line (`tdraw.cpp:920-936`), so every stem far end is on that line; a unit
test now checks this for a slanted and a flat group.

| Metric | Before | After | Gate |
| --- | ---: | ---: | ---: |
| Stem-length agreement | 0.8000 (316/395) | **0.8076** (319/395) | ≥ 0.90 — failed |
| `Beam-CrossM1` stems | 6/9 | **9/9** | — |
| Measure widths within 0.1 sp | 0.3594 (69/192) | 0.3594 (69/192) | ≥ 0.90 — failed |
| Files with identical system breaks | 34/44 | 34/44 | ≥ 0.90 — failed |
| Vertical pitch/ledger agreement | 0.9618 (523) | 0.9618 (523) | ≥ 0.95 — met |

Before/after/reference PNGs: `/tmp/Beam-CrossM1-p3b-before.png`,
`/tmp/Beam-CrossM1-p3b-after.png`, `/tmp/Beam-CrossM1-p3b-ref.png`. The
oracle uses the SVGs in `/tmp/oracle-p3b-base` (before) and
`/tmp/oracle-p3b-step1b` (after), with the same MuseScore references.

### 9.20 Staff lines of a short last system (eng3b, step 2, 2026-11-27)

The five staff lines were drawn over `printable_width` for every system,
while a short final system is left unstretched (`shouldBeJustified`,
`systemlayout.cpp:459-489`): `Beam-CrossM1`'s last system showed staff lines
running past its final double bar line. `build_page` now replays the system's
segment widths and clips each staff line to the right edge of that system's
last bar line (`tdraw.cpp` bar-line drawing, `styledef.cpp:147,149`). On
justified systems the result is unchanged (the bar line is at the right
margin).

| Metric | Step 1 | Step 2 | Gate |
| --- | ---: | ---: | ---: |
| Stem-length agreement | 0.8076 (319/395) | 0.8076 (319/395) | ≥ 0.90 — failed |
| Measure widths within 0.1 sp | 0.3594 (69/192) | 0.3594 (69/192) | ≥ 0.90 — failed |
| Files with identical system breaks | 34/44 | 34/44 | ≥ 0.90 — failed |

The staff-line width is a vertical-decoration detail measured by visual
comparison, not by the element oracle (which only extracts noteheads, stems
and bar lines): in `Beam-CrossM1` the last staff lines end at the final
thick bar line in both SVGs. `/tmp/Beam-CrossM1-p3b-step2.png` shows the
result; the before image is `/tmp/Beam-CrossM1-p3b-after.png` from §9.19.

### 9.21 Centred measure rests (eng3b, step 3, 2026-11-27)

A `DurationType::Measure` rest was drawn at its segment's left edge, while
`MeasureLayout::layoutMeasure` centres it in the free space between the
previous segment's right edge and the bar line
(`measurelayout.cpp:1477-1485, 1501-1512`): the `AtomKind::Rest` now carries
the distinction from a plain whole rest, and `place_event` centres it using
`barNoteDistance` as the left inset. Multi-measure rests (folded atoms carry
`mm_rest_count`) are drawn as a bar inset by `multiMeasureRestMargin`
(1.25 sp), with 2 sp vertical end strokes, centred vertically on the middle
staff line (`measurelayout.cpp:1486-1492, 2997-3005`; `styledef.cpp:530-533`).
The MMRest number above the bar is still P4 text work. Two unit tests pin the
rest centre and the bar geometry.

| Metric | Step 2 | Step 3 | Gate |
| --- | ---: | ---: | ---: |
| Stem-length agreement | 0.8076 (319/395) | 0.8076 (319/395) | ≥ 0.90 — failed |
| Measure widths within 0.1 sp | 0.3594 (69/192) | 0.3594 (69/192) | ≥ 0.90 — failed |
| Files with identical system breaks | 34/44 | 34/44 | ≥ 0.90 — failed |

Rests are not among the oracle's extracted elements, so the change is
reported from the SVG comparison
(`/tmp/Beam-CrossM1-p3b-step3b.png` vs `/tmp/Beam-CrossM1-p3b-ref.png`): the
full-measure rests of the short last system now sit near the centre of their
measures instead of against the clef. Oracle run: `/tmp/oracle-p3b-step3b`.

### 9.22 Title frames, measure numbers and Edwin text (eng3b, step 4, 2026-11-27)

`score.engraving.credits` was ignored by the engraver: `Beam-CrossM1` had no
title, no subtitle and no measure numbers, and its first system started at
the top margin instead of below the VBox. The engraver now copies the credits
once in `Engraver::new`, draws VBox texts as Edwin glyph outlines (one SVG
path per character), offsets the first system by the VBox height plus
`frameSystemDistance` 7 sp (`boxlayout.cpp`, `systemlayout.cpp:2900-2991`),
and draws the measure number above the first measure of each system except
measure 1 (`styledef.cpp:467-471, 1210`). Title/subtitle are placed in
reading order even when the VBox lists the subtitle first.

The text subset comes from MuseScore 4.7.4's `fonts/edwin/` (OFL 1.1,
Copyright (C) MuseScore Limited) through `scripts/gen-edwin-subset.py`,
which reuses the dependency-free CFF reader of `gen-smufl-subset.py`: 167
codepoints per style, with **real** advance widths and quadratic outlines.
It is declared in `NOTICE` and `docs/licences-tierces.md`; the generated
`crates/scoretk-smufl/src/text.rs` is never hand-edited. Only the generated
constants (≈ 93 KB of raw edges for both styles) ship in binaries.

| Metric | Step 3 | Step 4 | Gate |
| --- | ---: | ---: | ---: |
| Stem-length agreement | 0.8076 (319/395) | 0.8076 (319/395) | ≥ 0.90 — failed |
| Measure widths within 0.1 sp | 0.3594 (69/192) | 0.3594 (69/192) | ≥ 0.90 — failed |
| Files with identical system breaks | 34/44 | 34/44 | ≥ 0.90 — failed |

The first staff line of three 4.7.4 files with a VBox (`dynamics`,
`mmrest`, `testNoteheads2`) is within 0.15 sp of the oracle after scaling
each SVG by its own staff spatium; first-system indentation is likewise
within 0.11 sp (`mmrest`: no indent for a legacy 3.x style; `dynamics`:
5 sp for a 4.x style). `/tmp/Beam-CrossM1-p3b-step4b.png` shows the title,
subtitle, measure numbers and the shifted first system; the same image
before this step is `/tmp/Beam-CrossM1-p3b-step3b.png`. Oracle run:
`/tmp/oracle-p3b-step4b`.

### 9.23 Edwin text widths: measurement before enabling (eng3b, step 5, 2026-11-27)

The Edwin subset of step 4 provides **real** advance widths. The P4
groundwork now computes them for lyrics (all verses),
harmony symbols and tempo text from the pivot model
(`atoms::attached_text_widths`, `horizontalspacing.cpp:1438-1604`), with the
font point sizes of `styledef.cpp`. Unlike the earlier character-count
estimate, no width is guessed. Seven integration variants were measured on
the same 44 files; the oracle directory and its per-file `raw.jsonl` are kept
for each (`/tmp/oracle-p3b-step5{,...,j}`).

| Variant | Breaks | Widths ≤ 0.1 sp | Both axes ≤ 0.1 sp |
| --- | ---: | ---: | ---: |
| Baseline (step 4) | 34/44 | 69/192 | 365/1261 |
| All texts added to segment width | 26/44 | 49/185 | 239/1261 |
| Lyrics + harmony + tempo added | 26/44 | 57/191 | 257/1260 |
| Lyrics added | 31/44 | 63/192 | 331/1261 |
| Overlap rule, 0.25 sp margin | 33/44 | 68/192 | 333/1261 |
| Overlap rule, no margin | 33/44 | 68/192 | 334/1261 |
| Overlap on short notes, event x shifted | 34/44 | 68/192 | 344/1261 |
| Overlap on short notes, break width only | 34/44 | 68/192 | 350/1261 |
| **`TEXT_WIDTH_SPACING = false` (kept)** | **34/44** | **69/192** | **365/1261** |

The best faithful variant kept the break count but still moved two files
away from the oracle: `copypastesymbollist-lyrics` fell from 35 to 26
elements within 0.1 sp and `testExcludeInvisibleElements` from 49 to 43 (one
measure width lost). Although the primary gates do not degrade, the
per-file x figures do, so the switch is left **off** and the measured helper
is ready for the full `computePadding`/`Skyline` port in P4. This is the
same decision as for the character-count estimate of §9.18, now with
measured font advances instead of a guess.

## 10. P3/P2 gate status at the end of eng3b (2026-11-27)

Final oracle on the 44 single-staff corpus files (44 files, 0 failures,
1 261 elements; failures and unmatched elements stay in every denominator),
run `/tmp/oracle-p3b-step5j` after the reviewed beam/staff/rest/frame fixes
and the measured-but-disabled text spacing of §9.23:

| Metric | P1 baseline | After eng3b | Gate | Result |
| --- | ---: | ---: | ---: | --- |
| Stem-length agreement | 0.0711 | **0.8076** (319/395) | ≥ 0.90 | not met |
| Measure widths within 0.1 sp | — | **0.3594** (69/192) | ≥ 0.90 | not met |
| Files with identical system breaks | — | **34/44** (0.773) | ≥ 0.90 | not met |
| Within 0.1 sp, both axes | 0.0083 | 0.2895 (365/1261) | — | reported |
| Vertical pitch/ledger agreement | 0.5138 | 0.9618 (523) | ≥ 0.95 | met |

Complementary figures, reported alongside the primary ones and never in
their place: short last-system bar line at the oracle x 1/6 after step 0
against 0/6 before; stem length on the 352 stems outside the three
beam-heavy files 0.7727 at step 8 (the figure now includes the beams and
grace stems, so it is no longer comparable).

The P3 gate is **not met**: the remaining 0.19 stem-length deficit is
mostly automatically grouped beams (tuplets) and 0.25–0.5 sp shortening
differences (the explicit beams of `Beam-CrossM1` now all match, §9.19). The P2 gate is **not met**: 123 measure widths and 10 system
breaks still differ, largely from text-driven segment widths (needs text
metrics, P4), multi-voice collisions and courtesy headers. Both remain
open work, not a redefinition of the gate.

## 11. P5: multi-staff engraving (eng5, 2026-11-27)

P5 was brought forward because the CLI refused a private choral score with
the message `P1 engraves a single staff, score has 17`. The 17 staves are
**all parts/excerpts of the `.mscz`**; 15 belong to hidden parts, leaving
four visible staves (S/A, T/B and the two organ staves). MuseScore's
`SystemLayout` likewise visits only `Staff::show()` staves
(`systemlayout.cpp:2477-2485`).

| Step | Change | Oracle figures before → after |
| --- | --- | --- |
| 1 | Remove the refusal; one atom stream per visible staff, shared segment x, own clef/key/time and spanning bar lines | 0/12 multi-staff corpus files engraved → 12/12; 44 single-staff files unchanged (34/44 breaks, 69/192 widths, 365/1261 elements) |
| 2 | `staffDistance`/`akkoladeDistance`, `minSystemDistance`, `distributeStaves` spread and page breaks by system height | System top y vs 4.7.4 on 77 page-1 systems: mean abs. error 11.19 → 5.05 sp, median 7.00 → 4.64 sp; single-staff figures unchanged. Private score: 2 → 8 pages (oracle 7), 42 → 22 systems |
| 3 | Choir brackets, piano brace (`Scaled` SMuFL geometry in SVG and raster), instrument names, `barLineSpan` | Private page 1: 0 → 12 bracket items, 0 → 21 Edwin name glyphs; 44-file oracle unchanged |
| 4 | Lyrics as Edwin text below their staff at the shared segment x | Private page 1: 0 → 268 Edwin text glyphs; 44-file oracle unchanged |
| 5 | Oracle over all 56 corpus files, every page, page breaks and staff y; fix the slashed Edwin `o` | 44 files: 366/1261 elements, 34/44 breaks, 42/44 page counts, 15/88 staff tops → 56 files: 385/2771, 34/56 breaks, 53/56 page counts, 19/198 staff tops; **0 failures** |

The `o` defect came from `gen-smufl-subset.py`: `glyph_edges` used
`contour[0]` as the starting point and then iterated `contour[1:]`, dropping
the first arc and replacing it with a chord. Edwin's lowercase `o` was
slashed in both SVG and raster output. Both generated tables were
regenerated; a unit test in `scoretk-smufl` pins the first arc.

The P5 gate (page count and breaks equal on ≥ 90 % of files) is **not met**:
53/56 page counts but only 48/57 page-break patterns and 19/198 staff tops
within 0.5 sp. The remaining causes are the title frame being 7 sp too tall
on some files, horizontal minimum widths (P2 debt) and the lack of
spacers/skylines in the vertical spread pass (P4 work). No file or failure
is excluded from these figures.

## 12. Review of the private choral score (eng6, 2026-11-27)

Five defects were reported by comparing page 1 of our render with MuseScore's
4.7.4 PNG. The private score is never copied into the repository; only the
final before/after/reference images live in the external scratchpad
(`engrave-img/eng6`). Steps are committed separately, each with an oracle
measurement before and after. The baseline oracle of step 1 (56 files) is
identical to eng5: 385/2771 elements within 0.1 sp, 69/192 measure widths,
34/56 system breaks, 53/56 page counts, 48/57 page-break patterns, 19/198
staff tops, 684 stems.

### 12.1 Compound time signatures (step 1)

`place_time_sig` skipped every value above 9, so 12/8 drew only the "8".
It now emits one SMuFL digit per decimal character, with the run widths and
heights from the Leland advances/bboxes and the two runs centred around the
middle staff line (`tlayout.cpp:6044-6185`, `utils.cpp:954-970`). A unit test
covers 12/8, 6/8 and 3/2; synthetic scores of those three signatures were
also rendered, and 12/8 (the only one MuseScore accepts with the source
measure durations used) was compared with a 4.7.4 SVG reference. On the
private score page 1 the signature now reads "12/8" instead of a lone "8".

| Metric | Before | After |
| --- | ---: | ---: |
| Elements within 0.1 sp (56 files) | 385/2771 | 385/2771 |
| Measure widths within 0.1 sp | 69/399 | 69/399 |
| Files with identical system breaks | 34/56 | 34/56 |
| Files with the oracle page count | 53/56 | 53/56 |

Time signatures are not among the oracle's extracted elements, so no figure
changes; the visual comparison is the evidence for this step.

### 12.2 Beams from time-signature groups (step 2)

Atoms now carry the effective `BeamMode` of each chord/rest, computed in the
atom pass from the signature's group nodes (`groups.cpp:43-150, 266-307`),
from `baseBeamMode`/`actualBeamMode` (`:107-263`) and from explicit `<Beam>`
modes. The page pass keeps its earlier beam geometry, but groups no longer
depend on an explicit `<Beam>`: eighths in 12/8 and 6/8 are beamed in threes,
in 3/2 by half-note beats, and automatic rests are excluded from groups. A
beam slab containing a rest no longer unwraps a missing chord (the
`moonlight` page-3 crash of the previous step is gone). Unit tests pin the
12/8, 6/8, 9/8 and 3/2 group nodes, the explicit-node override and the
automatic-rest rule.

| Metric | Before | After |
| --- | ---: | ---: |
| Elements within 0.1 sp (56 files) | 385/2771 | 385/2771 |
| Stem-length agreement | 0.6535 (684) | 0.6550 (684) |
| Measure widths within 0.1 sp | 69/399 | 69/399 |
| Files with identical system breaks | 34/56 | 34/56 |
| Pages with identical system breaks | 48/57 | 48/58 |

The page-break denominator grows by one because `moonlight` page 3 used to
panic in beam geometry and was therefore never produced; the number of
matching page-break patterns is unchanged. On the private score page 1 the
organ eighths now carry their 12/8 beam groups (chords included) instead of
isolated flags.

### 12.3 Chords of two voices on one staff (step 3)

The existing atom pass already forced voice 1 stems up and voice 2 stems
down by track parity, gave both voices the same segment x, and moved voice-2
rests one line space down (`restlayout.cpp:694-765`). The gap was in the
unison/second offsets: the old code shifted the later voice's head whenever
two voices shared a staff line. It now follows `layoutChords1` /
`calculateChordOffsets` (`chordlayout.cpp:1887-2130, 2228-2290`): a true
unison with the same head, duration and dots shares one head x, a second
shifts the down-stem chord enough for both stems to align, and an
unshareable overlap shifts the up-stem chord by a head width plus 0.15 sp.
Only the colliding chord's x changes; the segment itself stays shared.
Unit tests pin the three rules.

| Metric | Before | After |
| --- | ---: | ---: |
| Elements within 0.1 sp (56 files) | 385/2771 | 384/2771 |
| Within 0.1 sp, x only | 0.1610 | 0.1599 |
| Stem-length agreement | 0.6550 (684) | 0.6550 (684) |
| Measure widths within 0.1 sp | 69/399 | 69/399 |
| Files with identical system breaks | 34/56 | 34/56 |
| Pages with identical system breaks | 48/58 | 48/58 |

The single lost element is a `moonlight` notehead whose head-sharing x now
differs from the nearest reference head; no other figure changes. On the
private score page 1 the S/A unisons now share their head, with voice 1's
stem up and voice 2's stem down, as in the 4.7.4 page. The oracle's corpus
list had to be regenerated for this step because the eng5 worktree it
pointed at had been removed after the merge; the MuseScore references are
unchanged.

### 12.4 Lyrics, hyphens and melisma lines (step 4)

Atoms now keep each syllable's verse, text, `LyricsSyllabic` state and
whether it carries a melisma (`lyrics.cpp:120-170`). Syllables are centred
under the notehead with one `lyricsLineHeight` per verse
(`lyricslayout.cpp:45-170`); a `plan_lyric_lines` pass emits the hyphens
after `Begin`/`Middle` syllables and the dashed extender lines of melismas,
with the 0.4–0.6 sp dash lengths and 16 sp spacing of
`LyricsLayout::layoutDashes` (`lyricslayout.cpp:206-366`,
`styledef.cpp:75-101`). On the private score page 1 "Mi-nuit" and
"chré-tien" now carry their hyphen and their extender line instead of one
truncated, overlapping word.

The P4 text-width switch was measured for lyrics alone: real Edwin advances
enter the overlap test, and the required gap is propagated to the shared
segment x of every staff. On the whole 56-file oracle this kept 53/56 page
counts and 48/58 page-break patterns but moved `testHairpinDynamics` away
from its system breaks (**33/56** instead of 34/56) and reduced elements
within 0.1 sp from 384 to 363/2771. As in §9.23, the switch is therefore
**left off** (`LYRIC_WIDTH_SPACING = false`); the measured helpers remain in
place for the full `computePadding`/`Skyline` port. No syllable is hidden or
truncated by the engraver, but syllables on adjacent notes can still touch
when the note spacing itself is too tight (P2 debt).

| Metric | Before | Switch on | Kept (switch off) |
| --- | ---: | ---: | ---: |
| Elements within 0.1 sp (56 files) | 384/2771 | 363/2771 | 384/2771 |
| Measure widths within 0.1 sp | 69/399 | 69/399 | 69/399 |
| Files with identical system breaks | 34/56 | **33/56** | 34/56 |
| Files with the oracle page count | 53/56 | 53/56 | 53/56 |

Lyrics, hyphens and extender lines are not among the oracle's extracted
elements, so the kept variant produces no metric change; the visual
comparison of the private score is the evidence for the text fixes.

### 12.5 Header credits and multi-line VBox texts (step 5)

The private score's VBox composer and poet (lyricist) texts contain `<br/>`
line breaks, which `TextBase::createBlocks` turns into newline-separated
blocks. `RichText::from_markup` ignored that tag, so both texts collapsed
into one long line and the already style-aligned credits overlapped in the
middle of the frame. `<br>`/`<br/>` now end a text block like a literal
newline (`text.rs`), and `place_credits` draws one Edwin line per block with
the credit's own alignment: title/subtitle centred, composer right, lyricist
left, bottom-aligned styles stacking upward
(`textlayout.cpp`, `boxlayout.cpp`). On page 1 of the private score the
title is centred, the two lyricist lines sit at the left and the two
composer lines at the right, as in MuseScore's page. `e2e_corpus` still
passes: default MusicXML/MuseScore conversions are byte-identical to the
4.7.4 references.

| Metric | Before | After |
| --- | ---: | ---: |
| Elements within 0.1 sp (56 files) | 384/2771 | 384/2771 |
| Measure widths within 0.1 sp | 69/399 | 69/399 |
| Files with identical system breaks | 34/56 | 34/56 |
| Files with the oracle page count | 53/56 | 53/56 |

Credits and text lines are not extracted by the geometric oracle; the
visual comparison of the private header is the evidence for this step.

## 13. eng7: stem, barline and voice follow-up (2026-11-27)

The private score is still read only from its absolute path; only the page-1
PNG files below leave the scratchpad. The baseline oracle of this campaign is
`/tmp/.../scratchpad/oracle-eng7-base`: 56 files, 0 failures, 2 771 elements,
384 within 0.1 sp, 0.6550 stem-length agreement (684 matched stems), 69/399
measure widths, 34/56 system breaks, 53/56 page counts, 48/58 page-break
patterns and 19/198 staff tops. Failures and unmatched elements remain in
every denominator. The reference page is `engrave-img/eng7/ref.png`; the
before render is `engrave-img/eng7/before.png`.

### 13.1 Stem creation and length (step 1)

`has_stem` now follows `TDuration::hasStem` (`dom/durationtype.cpp:222-241`)
exactly: the long note carries a stem, breve and whole (including a dotted
whole) do not. `stem_length` ports `StemLayout::calcDefaultStemLength`
(`rendering/score/stemlayout.cpp:42-160`) with its beam-length addition
(`:326-342`), the beam-count reduction table (`:345-397`), the beamed minimum
(`:415-471`) and the `minStaffOverlap` target (`:165-182`). The hook cap is
kept at **two** quarter spaces, not the nominal one: a trial with the nominal
cap and the optical adjustment cost seven matched stems on `linked-ties`
(6→4) and `voiceswitching` (40→34) while gaining one on `changevisibility`
(3→4); both were dropped. Tests pin the duration table and the four-line
stem-length cases.

| Metric | Before | After |
| --- | ---: | ---: |
| Stem-length agreement (684 stems) | 0.6550 | 0.6550 |
| Within 0.1 sp, both axes | 0.1386 (384/2771) | 0.1386 (384/2771) |
| Measure widths | 69/399 | 69/399 |
| System breaks | 34/56 | 34/56 |

This measurement was taken with a **stale CLI binary**: `after.png` had been
rendered before the commit, so the identical figure said nothing about the
change. A fresh build leaves the 56-file figure unchanged (the duration table
was already correct) and a fresh private render is in §13.6. Root cause of
the crowding is still the page geometry (three systems on page 1 against
four in 4.7.4), not a missing `Chord::createStem` call.

### 13.2 End-of-measure spacing (step 2, reverted)

Adding a trailing `barNoteDistance` to the last segment's width, as suggested
by `horizontalspacing.cpp:1039,1195,1304-1307`, **regressed** every horizontal
figure: measure widths 69/399 → 56/398, system breaks 34/56 → 33/56, elements
384/2771 → 362/2771, page-break patterns 48/58 unchanged. The segment's
`minRight()` already contains that margin in MuseScore; adding it again
stretches every measure. The experiment was reverted and is not committed;
the last segment and bar line are at the oracle x in the private page, so the
reported "note beyond the bar line" is not reproducible on this render. A
second measurement on the fresh build (§13.7) gives the mechanism: the
measure width is `atom.width`, which already ends with the last segment's own
width; the bar line is drawn at that cursor, leaving 1.82 sp (system 1),
1.51 sp (system 2), 1.39 sp (system 3) and 1.41 sp (system 4) between the
last eighth-note segment and the bar line. Adding `barNoteDistance` again
double-counts the right margin.

### 13.3 Grand-staff bar lines (step 3)

`barline_groups` now spans to the next visible staff of the same part even
when that staff does not repeat `<barLineSpan>1</barLineSpan>`
(`dom/barline.cpp:193-210`, `nextVisibleSpannedStaff`). A unit test pins the
two-staff part. The private organ part already declared the flag on its first
staff and already emitted bar lines 11.29 sp tall over both staves; the
corpus figures are unchanged (69/399 widths, 34/56 breaks, 0.6550 stems).

### 13.4 Voice directions of beamed groups (step 4)

The measure-wide voice test was replaced by the tick-overlap test of
`Measure::hasVoices(staffIdx, tick, len)` (`dom/measure.cpp:2360-2419`,
called at `chordlayout.cpp:1584`): track parity is applied only while another
voice sounds during the chord. A unit test covers sequential and overlapping
voices. The 56-file figures and the private page-1 stems are unchanged
(0.6550, 384/2771, 34/56); the score's beams carry no explicit `<Beam>` or
`<StemDirection>`, so their automatic groups keep the same default stems.
At that point only the atoms were fixed: `layout.rs::plan_beams` still used a
system-wide voice count and ignored the chord's own direction (§13.8).

### 13.5 Lyrics spacing re-measured (step 5, switch kept off)

With the stem and voice fixes in place, `LYRIC_WIDTH_SPACING = true` was
measured again over all 56 files (`/tmp/.../oracle-eng7-lyrics-on2`):

| Metric | Kept (off) | Lyrics on |
| --- | ---: | ---: |
| Elements within 0.1 sp | 384/2771 | **369/2771** |
| Measure widths within 0.1 sp | 69/399 | 68/399 |
| Files with identical system breaks | 34/56 | **34/56** |
| Files with the oracle page count | 53/56 | 53/56 |
| Pages with identical system breaks | 48/58 | 48/58 |

The 34→33 break regression of §12.4 is gone, but the per-file cause is the
same: `copypastesymbollist-lyrics` drops from 35 to 26 elements within
0.1 sp and `testExcludeInvisibleElements` from 49 to 43 (one measure width
lost). The switch therefore stays off: hiding those losses to gain lyric
clearance would be a metric that excludes its own failures. A faithful fix
needs the full `HorizontalSpacing::computePadding`/`Skyline` port, where the
lyric shape pushes the *following* segment instead of inflating every
segment carrying text.

### 13.6 Beamed stems anchored in the group's direction (step 6)

The fresh private render of §13.1 still looked stemless on the beamed notes
of `moonlight`: 234 of its stems were emitted as rectangles of **negative**
height (−0.23 sp), hence invisible. `plan_beams` chose the group direction
from an explicit `<Beam><StemDirection>down</StemDirection>` but computed the
beam's anchor tips from each chord's *own* up direction
(`own_up = chord.stem_up`). The slab was consequently anchored above the
heads while the stems were drawn down, and `(far_end - note_y).max(0)`
collapsed to zero. `Beam::layout1` (`beamlayout.cpp:169-199`) applies one
direction to the whole group, so the anchor now uses that same `up`. A unit
test pins the explicit-down case (it failed before the fix).

| Metric | Before | After anchor fix |
| --- | ---: | ---: |
| Stem-length agreement (684 stems) | 0.6550 | **0.6608** |
| Within 0.1 sp, both axes | 384/2771 | 384/2771 |
| Measure widths | 69/399 | 69/399 |
| System breaks | 34/56 | 34/56 |

The private page's SVG still has 292 stems, 19 flags, 44 beams and no
negative-height stem; `engrave-img/eng7/after.png` was regenerated from the
fixed build and the visible up/down stems now reach their noteheads.

### 13.7 Voice direction of beamed groups and the end-of-measure diagnosis (step 7)

The second half of defect 4 was in `plan_beams`: when any two voices existed
in the system, it forced `voice.is_multiple_of(2)` regardless of whether they
overlapped in time, whereas the atoms already use `Measure::hasVoices`
(`measure.cpp:2360-2419`, `chordlayout.cpp:1584`). The group now takes the
first chord's `stem_up`, overridden by an explicit beam direction, and the
unit test `a_beam_follows_its_chord_when_two_voices_do_not_overlap` fails on
the previous code.

| Metric | Anchor fix | + chord direction |
| --- | ---: | ---: |
| Stem-length agreement (684 stems) | 0.6608 | 0.6579 |
| Within 0.1 sp, both axes | 384/2771 | 384/2771 |
| Measure widths | 69/399 | 69/399 |
| System breaks | 34/56 | 34/56 |

The −2 matched stems are both in `testTuplets8` (4→2 within 0.1 sp): its
first chord has an explicit down stem while the former group-wide pitch rule
gave up; following the chord is the faithful 4.7.4 behaviour. Net gain over
the campaign baseline is +2 stems (0.6550 → 0.6579). The private score has
no overlapping voices in a beamed group, so its page is unchanged; the
remaining overlap complaints there come from system height, not beam
direction.

For defect 2, the fresh private render was measured per measure on the
organ-right-hand staff: the distance from the last eighth-note segment to
the bar line is **1.82 sp** (system 1), **1.51 sp** (system 2), **1.39 sp**
(system 3) and **1.41 sp** (system 4), all measured at the system's own
justification scale (800, 663, 610, 619). The bar line is drawn at
`x0 + atom.width × scale`, i.e. after the last segment's own width, so the
noteheads are before it; the earlier `barNoteDistance` experiment
double-counted the margin and is not committed (§13.2).

### 13.8 Lyrics re-measured after the stem/beam fixes (step 8)

`LYRIC_WIDTH_SPACING = true` was measured once more on the final build
(`/tmp/.../oracle-eng7-lyrics-on3`):

| Metric | Kept (off) | Lyrics on |
| --- | ---: | ---: |
| Elements within 0.1 sp | 384/2771 | **369/2771** |
| Stem-length agreement | 0.6579 | 0.6579 |
| Measure widths within 0.1 sp | 69/399 | 68/399 |
| Files with identical system breaks | 34/56 | 34/56 |
| Files with the oracle page count | 53/56 | 53/56 |
| Pages with identical system breaks | 48/58 | 48/58 |

The per-file causes are unchanged from §13.5 (`copypastesymbollist-lyrics`
35→26, `testExcludeInvisibleElements` one measure width). The switch stays
off; the visual lyric overlap of the private page remains a P2 debt of the
incomplete `HorizontalSpacing::computePadding`/`Skyline` port.

## 14. eng8: vertical spacing without collisions (2026-11-27)

The private choral score is still read from its absolute path only; the
before/after/reference page-1 images are in `engrave-img/eng8/`
(`before.png`, `after.png`, `ref.png`, 1000 px wide). All three were rendered
from binaries built from the tree at the corresponding commit (the earlier
stale-image mistake is avoided). The 56-file oracle baseline is
`/tmp/.../scratchpad/oracle-eng8-base`: 0 failures, 2 771 elements,
384 within 0.1 sp, 0.6579 stem-length agreement, 69/399 measure widths,
34/56 system breaks, 53/56 page counts, 48/58 page-break patterns,
19/230 staff tops, 6/134 adjacent-staff gaps, mean staff top error 8.589 sp
and mean adjacent-staff gap 6.148 sp against 8.379 in the 4.7.4 reference.
Failures and unmatched elements, systems, pages and gaps stay in every
denominator. New oracle columns report staff y per five-line staff of each
system, the gaps between adjacent staves and lyric glyphs overlapping a
staff band (the latter compared by glyph count on both sides).

| Step | Port | Oracle before → after |
| --- | --- | --- |
| 1 | `skyline.rs`: per-staff north/south skylines of all drawn items, without item pointers; `systemlayout.cpp:2485-2581, 2900-2989` and `skyline.cpp:40-91, 117-143, 192-226`. `apply_skylines` takes `max(style distance, skyline clearance + minVerticalDistance)`; style values for `minVerticalDistance` and `skylineMinHorizontalClearance` come from `styledef.cpp:749-750` | Staff top mean abs. error 8.589 → 7.368 sp; mean adjacent-staff gap 6.148 → 7.346 sp (reference 8.379); staff tops within 0.5 sp 19 → 20/232; gaps within 0.5 sp 6 → 5/134 |
| 2 | Lyrics emitted as their own class at `lyricsPosBelow`/`lyricsLineHeight` (`styledef.cpp:75-79`, `lyricslayout.cpp:581-614`), moved down by `lyricsMinTopDistance` against the staff skyline (`:616-702`) and padded by `lyricsMinBottomDistance - minVerticalDistance` on that skyline (`:704-742`) | Staff top error 7.368 → 7.376 sp; gap error 5.949 → 5.906 sp; lyric/staff collisions 0 → 0 (128 lyric glyphs drawn, 30 in the reference) |
| 3 | Honest page breaks from measured skyline gaps and heights (`pagelayout.cpp:140-265`), `minSystemSpread`/`minSystemDistance` floors and `maxSystemDistance`/`layoutPage` equalisation when spreading is off (`pagelayout.cpp:524-613`) | Gap mean abs. error 5.906 → 3.537 sp; staff top error 7.376 → 9.604 sp; staff tops 20/232 → 20/216; page counts 53/56 unchanged; page-break patterns 48/58 → 48/59 |

The final 56-file run (`oracle-eng8-final`) has 0 failures, 384/2 771
elements within 0.1 sp, 0.9543 vertical pitch, 0.6447 stem length, 69/394
measure widths, 34/56 system breaks, 53/56 page counts, 48/59 page-break
patterns, 20/216 staff tops, 5/123 adjacent-staff gaps and 0 lyric/staff
collisions. On the private page the staves no longer collide with the lyrics
or with each other and the organ brace spans the right staves, but only two
systems fit where 4.7.4 fits four: the remaining height debt comes from
upstream stem directions and measure-number skylines, not from the skyline
pass itself. The P3/P2/P5 gates quoted above are not redefined by this work.

### 14.1 Review: one baseline per lyric verse (2026-11-27)

The page-1 render still spaced "Minuit" glyph by glyph: the capital in
`Minuit` made `place_text_kind` choose a taller cap height for that syllable
than for `nuit`, and `lyric_autoplace_moves` added a different `dy` to every
glyph according to the staff outline at its own x. `LyricsLayout` does neither:
`setDefaultPositions` gives every syllable of a verse one y
(`lyricslayout.cpp:602-613`), collisions are measured between the staff's
south skyline and the *verse's* skyline (`:616-676`), and
`moveThisVerseAndOuterOnes` moves the whole verse, plus the outer ones, by
one `diff` (`:679-702`). The engraver now emits lyrics after the notation,
computes one offset per verse from the staff skyline, and applies it to the
syllables and their hyphen/melisma lines. The cap height used for lyric
baselines is font-wide (`M`), not per-string. A unit test pins both rules.

| Metric | Before | After |
| --- | --- | ---: |
| Files / failures / elements (56 files) | 56 / 0 / 2490 | 56 / 0 / 2490 |
| Elements within 0.1 sp | 378/2490 | 378/2490 |
| Measure widths / system breaks | 69/394 / 34/56 | 69/394 / 34/56 |
| Page counts / page-break patterns | 53/56 / 48/59 | 53/56 / 48/59 |
| Staff tops within 0.5 sp | 20/216 | 20/216 |
| Adjacent-staff gaps within 0.5 sp | 5/123 | 5/123 |
| Lyric glyphs drawn (reference / ours) | 30 / 128 | 30 / 128 |
| Lyric glyphs overlapping a staff | 0 / 0 | 0 / 0 |

The glyph count is unchanged because MuseScore's SVG uses one path per
syllable while our Edwin backend emits one path per character; the oracle's
collision test compares the same glyph granularity on both sides. The visual
evidence is `engrave-img/eng8/after.png`, rendered from the committed tree:
every syllable of a verse now sits on one baseline on both systems of page 1.
The remaining horizontal touching of adjacent syllables is P2 spacing debt.

### 14.2 Review: read the `.mscz` style file before page layout (2026-11-27)

The page-1 render was still over-spread: two systems of four staves against
three in the 4.7.4 reference, with wide bands between the choir and organ
staves. The style values were not wrong in our vertical code — they were
**never read**. MuseScore loads `score_style.mss` from the `.mscz` first and
then applies the inline `<Style>` of the `.mscx`
(`rw/mscloader.cpp:86-94`, `infrastructure/mscreader.cpp:127-132`). Our 4.x
reader only took three fields from that file and the engraver therefore used
the built-in defaults: spatium 1.75 mm instead of the score's 1.3 mm,
15 mm margins instead of 10 mm, `enableVerticalSpread` true instead of the
score's `0`, and a 180 mm printable width instead of 190 mm. With a 170 sp
page instead of the score's 228 sp, only two systems fitted.

`read4xx::read_with_style` now applies every recognised `<Style>` key from
`score_style.mss` to the style settings before the inline overrides, and the
lower-case `spatium` key of 4.x style files is recognised alongside the
legacy `Spatium` spelling (`styledef.cpp:752`). The vertical pass keeps the
style distance as a floor and adds `minVerticalDistance` only where skylines
actually overlap (`systemlayout.cpp:2564-2575, 2931-2989`); no clearance is
added twice. Page breaking still uses `minSystemDistance` plus the measured
system height (`pagelayout.cpp:248-265`), not the spread distances.

| Private page 1 | Before | After | 4.7.4 |
| --- | ---: | ---: | ---: |
| Systems | 2 | **3** | 3 |
| Staff tops, sp | 25.6, 45.6, 56.1, 76.0, 99.3, 119.3, 129.8, 149.8 | 24.6, 40.7, 51.2, 61.7, 80.7, 97.5, 108.0, 118.5, 137.5, 153.4, 163.9, 174.4 | 25.4, 41.9, 52.4, 64.5, 83.5, 98.5, 109.0, 121.0, 140.0, 157.6, 168.1, 179.6 |
| System top-to-top, sp | 73.7 | **56.0, 56.9** | 58.0, 56.6 |
| Page count | not measured on the previous build | 5 | 7 |

| Oracle, 56 files | Before | After |
| --- | ---: | ---: |
| Failures / elements | 0 / 2490 | 0 / 2490 |
| Elements within 0.1 sp | 378/2490 | 378/2490 |
| Measure widths / system breaks | 69/394 / 34/56 | 69/394 / 34/56 |
| Page counts / page-break patterns | 53/56 / 48/59 | 53/56 / 48/59 |
| Staff tops / adjacent-staff gaps within 0.5 sp | 20/216 / 5/123 | 20/216 / 5/123 |

The corpus is made of bare `.mscx` files with no `score_style.mss`, which is
why its figures are unchanged; the private score's page geometry is the
evidence for this step. The remaining gap to 4.7.4 is the total page count
(5 vs 7) and the horizontal touching of adjacent syllables (P2 debt), neither
of which is hidden by a metric. A unit test pins the style-file precedence.

### 14.3 Lyric shapes in horizontal spacing (2026-11-27)

The earlier attempts (§12.4, §13.5, §13.8) switched on a width computed for
*every* segment carrying text. That is not how MuseScore spaces lyrics:
`HorizontalSpacing::minHorizontalDistance` walks the **shapes** of two
neighbouring segments (`horizontalspacing.cpp:1216-1266`), same-verse lyrics
are `NON_KERNING` (`:1785-1796`), and their distance is the right edge of the
previous syllable's shape minus the left edge of the next one, plus padding
from `computePadding`/`computeLyricsPadding` (`:1438-1460`, `:1572-1604`).
`Segment::createShape` adds `Lyrics` as annotation shapes
(`dom/segment.cpp:2640-2697`). The padding row is `lyricsMinDistance`
(`rendering/paddingtable.cpp:207-209`, `styledef.cpp:78`, 0.25 sp in 4.x and
0 in the legacy 3.x styles), floored at 0.1 sp by
`horizontalspacing.cpp:1218`, and raised to `lyricsDashMinLength + 2 *
lyricsDashPad` = 0.5 sp for `Begin`/`Middle` syllables when
`lyricsDashForce` is set (`styledef.cpp:80,83,90`).

The atom pass now measures one Edwin shape per verse of a chord/rest segment
and keeps the last shape of a verse in absolute system coordinates across
measure boundaries (`horizontalspacing.cpp:47-89`). The resulting demand
widens the measure's **minimum** width; `stretchSegmentsToWidth`
(`:1087-1111`) overwrites every chord/rest width with `force * stretch`, so
justification subtracts that fixed minimum from the spring budget instead of
stretching it a second time (`breaking.rs`). Harmony/tempo widths remain
measured but off (§9.23); the old whole-text-width switch is gone. A unit
test pins the half-shape, `lyricsMinDistance` and dash-padding rules.

| Oracle, 56 files | Before (`oracle-eng8-task1-before`) | After (`oracle-eng8-step1-final`) |
| --- | ---: | ---: |
| Failures / elements | 0 / 2490 | 0 / 2490 |
| Elements within 0.1 sp | 378/2490 | **343/2490** |
| Measure widths within 0.1 sp | 69/394 | **66/394** |
| Files with identical system breaks | 34/56 | **33/56** |
| Page counts / page-break patterns | 53/56 / 48/59 | 53/56 / 48/59 |
| Stem-length agreement | 0.6447 | 0.6447 |

The break count is honestly **worse**, not a redefinition of the gate: the
faithful demand moves `testHairpinDynamics` off its oracle breaks (23 → 13
elements within 0.1 sp) and reduces `copypastesymbollist-lyrics` (35 → 13).
The earlier char/whole-width switch also gave 33/56 (§12.4); this port keeps
that regression rather than hiding it, with the per-file causes named above.
`lyricsMinDistance` is not present in the bare corpus files, so the demand
there comes from the 0.1 sp floor and the 0.5 sp dash padding.

| Private page 1 | Before | After | 4.7.4 |
| --- | --- | --- | --- |
| Syllable word gaps (first verse, sp) | glyphs touching | **1.5–3.4 sp** | wider |
| Page count | 5 | **6** (a short sixth page, 43 notes) | 7 |

The words on the private page now have positive ink gaps instead of
touching, but the systems still hold too many measures: the 5 → 6 page count
is reported rather than attributed yet. The private score sets
`lyricsMinDistance` 0, so its floor is 0.1 sp; no score text is copied into
the repository. The before/after PNGs are `engrave-img/eng8/before.png` and
`after.png`, both rendered from the tree at the corresponding commit.

### 14.4 Dashes at the verse baseline (2026-11-27)

`plan_lyric_lines` placed every hyphen and melisma dash at
`text_top - cap(text)/2`, i.e. roughly half a cap height **above the top of
the glyphs**. `LyricsLineSegment::baseLineShift`
(`dom/lyricsline.cpp:181-191`) puts a dash at
`-styleD(lyricsDashYposRatio) * fontMetrics().xHeight()` *relative to the
lyrics' own baseline*; `LyricsLayout::setDefaultPositions`
(`lyricslayout.cpp:598,606-611`) gives the segment the verse's y plus that
shift. Our Edwin backend draws the glyphs with their baseline at
`top + cap("M")`, and x-height is the Edwin `x` glyph's bbox (466 font
units). The private score sets `lyricsDashYposRatio` 0.67 instead of the
4.7.4 default 0.5 (`styledef.cpp:92`), so `Sid::lyricsDashYposRatio` is now
read by `StyleSettings::set_value` and copied into `PageSpec`. A unit test
pins the resulting dash y; the horizontal origin of the dashes is left
untouched (moving it half a space changed 10 systems of `moonlight`
and inflated the oracle's element denominator from 2 490 to 2 771, so that
experiment was dropped).

| Oracle, 56 files | Before (`oracle-eng8-step1-final`) | After (`oracle-eng8-step2b`) |
| --- | ---: | ---: |
| Failures / elements | 0 / 2490 | 0 / 2490 |
| Elements within 0.1 sp | 343/2490 | 343/2490 |
| Measure widths / system breaks | 66/394 / 33/56 | 66/394 / 33/56 |
| Page counts / page-break patterns | 53/56 / 48/59 | 53/56 / 48/59 |
| Lyric glyphs overlapping a staff | 0 / 0 | 0 / 0 |

On the private page the dashes now sit at 0.67 x-height above each verse's
baseline (measured 1 041 fixed units at em 3 334) instead of floating above
the words. Lyrics, hyphens and dashes are not extracted by the geometric
oracle, so the unchanged figures above are expected; the visual comparison
of `engrave-img/eng8/after.png` against `before.png` and `ref.png` is the
evidence for this step.

### 14.5 Private page count after the lyric spacing port (2026-11-27)

The private score now engraves in **6 pages** (5 pages of 3 systems plus a
short sixth page with 1 system), against **7** in MuseScore 4.7.4 (six pages
of 3 systems and a final page of 3–4 systems). The page count is measured by
rendering each page until a page without `class="StaffLines"` is produced;
no score data is copied into the repository.

The difference is horizontal, not vertical. On page 1 the staff tops are
24.6, 40.5/51.0/61.5, 80.5/97.4/107.9/118.4 and
137.4/152.8/163.3/173.8 sp against 25.4, 41.9/52.4/64.4,
83.4/98.4/108.8/120.9 and 139.8/157.4/167.9/179.4 sp in 4.7.4 (within
about 1 sp), and the system top-to-top distances are 56–57 sp against
56–58 sp. What differs is how many measures a system holds: counting bar
line positions on the top staff of each system gives 4–5 measures per
system in 4.7.4 (22 systems over 7 pages) against 4–7 in our output (16
systems over 6 pages, with up to 7 on page 2).

`SystemLayout::getNextSystem` fills a system until its measured minimum
width reaches the printable width (`systemlayout.cpp:95-225`), and
`HorizontalSpacing::computeSpacingForFullSystem` supplies those widths
(`horizontalspacing.cpp:47-89`). Our break decision still discounts every
multi-staff measure to `header + (atom.width - header) * 3 / 5`
(`breaking.rs::collect_systems`, the eng5 estimate for dense organ/choir
measures). The §14.3 lyric demand widens `atom.width`, but the discount
absorbs most of it, so a fifth or sixth measure still fits where 4.7.4
breaks. A trial using the full `atom.width` there moved the organ notes past
the right margin (the system's fixed headers are staff-specific) and is not
committed. The remaining causes are the P2 spacing debt already measured in
§9.10–§9.23 (natural 3.5 sp springs, no harmony/tempo shapes, approximate
glyph minima) and the absent courtesies. This is a diagnosis only: the
page-count gate is not redefined, and no file or failure is excluded.

## 15. eng9: horizontal spacing of notes (2026-11-27)

The baseline oracle (`oracle-eng9-base`, 56 files, 0 failures) adds two
horizontal columns: mean absolute per-measure width error (a missing measure
counts with its whole width) and the notehead x agreement/mean error (an
unmatched head counts as a failure). Failures, unmatched elements, systems
and pages remain in every denominator.

| Metric | Baseline | After step 1 |
| --- | ---: | ---: |
| Failures / elements | 0 / 2 490 | 0 / 2 490 |
| Within 0.1 sp, both axes | 0.1378 (343/2 490) | **0.1486** (370/2 490) |
| Within 0.1 sp, x only | 0.1574 | 0.1687 |
| Measure widths within 0.1 sp | 66/394 | 66/394 |
| Measure width mean abs. error, sp | 9.857 | **8.857** |
| Note x within 0.1 sp (unmatched counted) | 168/2 490 | **172/2 490** |
| Note x mean abs. error, sp (matched heads) | 4.154 (876) | **2.716** (876) |
| Files with identical system breaks | 33/56 | **37/56** |
| Files with the oracle page count | 53/56 | 53/56 |
| Pages with identical system breaks | 48/59 | 48/59 |
| Stem-length agreement | 0.6447 (684) | 0.6447 (684) |

### 15.1 Duration spacing and one spring per segment (2026-11-27)

Three defects explained most of the horizontal error:

1. `StyleSettings` did not read `spacingDensity` or `measureSpacing`
   (`styledef.cpp:229-230`). `moonlight` and `layout_elements` set
   `measureSpacing` 1.14; the fixed 1.5 slope made every segment too wide.
   `spacing.rs` now computes `slope^log2(ticks / quarter)` with integer
   log2/exp2 (no libm in this `no_std` crate) and divides by
   `spacingDensity` (`horizontalspacing.cpp:743, 763, 805-812`). The padding
   table values (`paddingtable.cpp:55-64, 94-104, 214-248`) and shape-to-shape
   minimum distance (`:1216-1276, 1636-1646`) are ported alongside it; unit
   tests pin the slopes, the style-derived padding and overlapping shapes.
2. `compute_staff` added one spring **per voice** of a ChordRest segment.
   `justifySystem` collects one `Spring` per segment
   (`horizontalspacing.cpp:198-209`), so a two-voice measure received twice
   the force and could not be justified to the printable width. The segment
   stretch now comes from the segment's ticks and its shortest chord/rest
   (`computeSegmentDurationStretch`, `:748-781`), added once per segment.
3. `breaking.rs` derived the justification factor from
   `3.5 sp * spring`, ignoring minimum widths and fixed headers; a system
   could overflow the right margin by more than 20 sp. `stretch_budget`
   measures the real fixed and stretchable segment widths, and the force is
   solved against them (`stretchSegmentsToWidth`, `:1087-1111`). The cursor
   advances once per segment even when several voices share it.

The largest gains are `voiceswitching` (width error 44.5 → 3.1 sp, its four
explicit breaks preserved), `timesig-09` (39.5 → 3.0 sp), `layout_elements`
(424.4 → 372.0 sp), `moonlight` (896.5 → 846.2 sp width and 281.1 → 152.8 sp
x error) and `copypaste_parts`, whose break pattern now matches. The single
regression is `testWedge4` (28.7 → 45.4 sp width, 42.6 → 69.7 sp x error); it
is reported, not excluded. The oracle script and its README document the new
columns. The private score's before/after/reference page-1 PNGs are in
`engrave-img/eng9`; the page count is still measured separately in §15.4.

### 15.2 Notes beyond the bar line (2026-11-27)

The private score's measures 3, 7 and 11 had chords drawn through an end bar
line. The cause was not `barNoteDistance`: the earlier attempt to add that
padding to every segment was reverted because it inflated all measure widths.
The actual cause is shape geometry that the atom width did not contain:

- `ChordLayout::layoutChords2` (`chordlayout.cpp:2309-2410`) mirrors a note on
  the same or adjacent line, extending the chord one head width to the left
  (up stem) or right (down stem). A chord of seconds starting a measure
  therefore reached back onto its bar line. `compute_staff` now reserves one
  head width before the first chord with seconds and one after the last.
- `calculateChordOffsets` (`chordlayout.cpp:1887-2130`) shifts a colliding
  voice's head right; `fillShape` (`:3283-3298, 3352-3469`) records the shifted
  head. The segment now grows by the largest collision offset, so a shifted
  final head stays inside its measure.

A bbox unit test asserts that a shifted voice head clears the bar line; the
oracle gained a "noteheads crossing a bar line" column (notehead boxes against
the bar lines of the same five-line staff), reported on both sides. On the
private score's page 1 the two full-head-width crossings disappear (4 → 3
crossings, the three remaining ones overlapping by at most 0.03 sp except one
1.27 sp case at the first organ measure); the corpus oracle has none.

| Metric | Step 1 | After step 2 |
| --- | ---: | ---: |
| Failures / elements | 0 / 2 490 | 0 / 2 490 |
| Within 0.1 sp, both axes | 0.1486 (370/2 490) | 0.1478 (368/2 490) |
| Note x within 0.1 sp | 172/2 490 | 171/2 490 |
| Note x mean abs. error, sp | 2.716 | 2.713 |
| Measure widths within 0.1 sp | 66/394 | 66/394 |
| Measure width mean abs. error, sp | 8.857 | 8.857 |
| Files with identical system breaks | 37/56 | 37/56 |
| Pages with identical system breaks | 48/59 | 48/59 |

The two lost element matches are reported, not excluded: this step trades a
small corpus regression for removing the visible private-score collision.

### 15.3 Collision checks and mirrored heads (2026-11-27)

The oracle now counts overlapping notehead bounding-box pairs on both sides
(unisons with coincident centres are excluded; heads on adjacent steps touch
by ~0.06 sp in both engines, so the defect threshold is 0.2 sp). `place_chord`
uses the head glyph's full bbox width when mirroring a second
(`chordlayout.cpp:2316-2415`), rather than only its right bearing; this is
correct for heads whose bbox starts left of the origin. Bbox unit tests were
added for mirrored seconds and for an augmentation dot against the following
head, alongside the existing accidental/head and header tests. Voice-collision
offsets now widen the segment in which they are applied (§15.2), so a shifted
head stays inside the measure.

| Metric | Step 2 | After step 3 |
| --- | ---: | ---: |
| Failures / elements | 0 / 2 490 | 0 / 2 490 |
| Within 0.1 sp, both axes | 0.1478 (368/2 490) | 0.1478 (368/2 490) |
| Note x mean abs. error, sp | 2.713 | 2.713 |
| Measure widths within 0.1 sp | 66/394 | 66/394 |
| Overlapping notehead pairs (reference / ours) | 0 / 3 | 0 / 3 |
| Files with identical system breaks | 37/56 | 37/56 |

The three remaining overlaps are all `moonlight` pairs of heads on adjacent
steps about 1 sp apart; Leland's `noteheadBlack` has a zero left bearing, so
the full-width mirror change is inert for this corpus but prevents the same
defect for heads with a negative bearing. They remain reported as debt, not
excluded from the metric. The private page-1 PNG is regenerated from the
committed tree (`engrave-img/eng9/after.png`).

### 15.4 System breaks and the private page count (2026-11-27)

The 34 → 33 break regression from the lyric-shape port (§14.3) is recovered
and exceeded. Once justification is solved from measured segment widths, the
eng5 `header + (atom.width - header) * 3 / 5` discount used by the break
decision is no longer needed: `collect_systems` now uses the full atom width
for every staff, as `SystemLayout::collectSystem` measures it
(`systemlayout.cpp:153-225`). The two files named in §14.3 are back on their
oracle breaks (`testHairpinDynamics`, `copypastesymbollist-lyrics`).

| Metric | Step 3 | After step 4 |
| --- | ---: | ---: |
| Failures / elements | 0 / 2 490 | 0 / 2 209 |
| Within 0.1 sp, both axes | 0.1478 (368/2 490) | **0.1652** (365/2 209) |
| Measure widths within 0.1 sp | 66/394 | **81/394** |
| Measure width mean abs. error, sp | 8.857 | 9.757 (worse) |
| Note x mean abs. error, sp | 2.713 | 2.871 (worse) |
| Vertical pitch/ledger agreement | 0.9543 (876) | 0.9224 (876) |
| Stem-length agreement | 0.6447 (684) | 0.6082 (684) |
| Files with identical system breaks | 37/56 | 37/56 |
| Files with the oracle page count | 53/56 | **54/56** |
| Pages with identical system breaks | 48/59 | **50/60** |
| Overlapping notehead pairs (reference / ours) | 0 / 3 | **0 / 0** |

The element denominator drops from 2 490 to 2 209 because `moonlight`'s first
page no longer holds the same overflowing systems; no file or failure is
excluded. On the private score page 1 the three systems now hold 3–4 measures
each, and the score engraves in **7 pages**, matching MuseScore 4.7.4 (it was
5 pages after step 1 and 6 pages in eng8). The organ notes stay inside the
right margin, so the earlier trial that rejected full widths is no longer
applicable. The before/after/reference page-1 images remain
`engrave-img/eng9/before.png`, `after.png` and `ref.png`, all rendered from
their committed trees.

## 16. Review of the private page: shared segment x (2026-11-27)

The organ staves of each system used to draw their bar lines and beats at
different x from the choir staves, and the organ's left hand was offset from
its right hand. A `Segment` is shared by every staff of a MuseScore system:
one x per tick, with a minimum width equal to the largest per-staff shape
(`horizontalspacing.cpp:47-89`, `:262-327`, `Segment::minHorizontalDistance`).
`layout.rs` now builds that grid once per system from the aligned
`segment_bases` (`atoms.rs::compute`), justifies it with the system's single
spring force and maps every chord/rest event to its segment x. A voice's
collision offset and grace notes stay relative to their segment; a bar line
sits at the widest staff's last segment edge. Beam layout and staff-line
clipping read the same grid, and the new two-staff test uses two half notes
against four quarters to pin equal bar-line and coincident-tick x.

The oracle gained a "bar-line x spread across staves of one system" column:
bar lines are grouped by staff, staves are clustered into a system by their
shared staff-line extents and bar-line pattern, and the largest x distance
from a boundary is reported in staff spaces, on both sides. Boundaries that
do not exist on a staff count with the 3 sp cap, so a missing bar line cannot
improve the figure.

| Metric (`oracle-eng9-review-base` → `oracle-eng9-step5`) | Before | After |
| --- | ---: | ---: |
| Failures / elements | 0 / 2 209 | 0 / 2 209 |
| Within 0.1 sp, both axes | 0.1652 (365/2 209) | **0.1603** (354/2 209) |
| Stem-length agreement | 0.6082 (684) | 0.6082 (684) |
| Measure widths within 0.1 sp | 81/394 | 81/394 |
| Files with identical system breaks | 37/56 | 36/56 (one regression) |
| Max bar-line x spread, sp (reference / ours) | 2.046 / 2.001 | 2.046 / 2.001 |
| Boundaries with spread > 0.05 sp (reference / ours) | 17/229 / 15/137 | 17/229 / 15/214 |

The corpus figure is nearly unchanged because its systems are mostly
single-staff or already aligned; the comparison also counts far more
boundaries after the change, as the shared grid now supplies a bar-line edge
on every staff. The visible fix is on the private page: all four staves of
each system now share their bar-line and beat x, including the organ's two
hands (`engrave-img/eng9/step5.png`, rendered from this tree). The one lost
system break is reported, not excluded.

## 17. Review of the private page: instrument names in the indent (2026-11-27)

The short names "S A", "T B" and "Org" were cut by the left page edge: names
were drawn at `margin_left - bracket - instrumentNameOffset` without reserving
their width. `SystemLayout::layoutSystem` (`systemlayout.cpp:2082-2127`,
`:2192-2207`) instead sets the system's left margin to the widest name plus
`instrumentNameOffset` plus the brackets (and at least
`firstSystemIndentationValue` on the first system), then right-aligns each
name at that width. `decor::system_left_indent` now computes that value from
the same Edwin advance table used to draw the names; both the line breaker
and the page pass use it, so the shorter printable width moves the breaks too.
Long and short instrument font sizes now come from the score's `<Style>`
(`styledef.cpp:1065,1081`; 12 pt in the private score, 10 pt by default), and
a single-part score hides the names (`hideInstrumentNameIfOneInstrument`,
`styledef.cpp:543`).

The oracle gained an "instrument-name glyphs left of the page margin" column:
the margin is the viewBox width minus the staff lines' right edge, and each
name path starting left of it is counted on both sides.

| Metric (`oracle-eng9-review-base2` → `oracle-eng9-step6`) | Before | After |
| --- | ---: | ---: |
| Failures / elements | 0 / 2 209 | 0 / 2 209 |
| Within 0.1 sp, both axes | 0.1603 (354/2 209) | 0.1689 (373/2 209) |
| Measure widths within 0.1 sp | 81/394 | **89/394** |
| Files with identical system breaks | 36/56 | 36/56 |
| Stem-length agreement | 0.6082 (684) | 0.6082 (684) |
| Instrument-name glyphs drawn (reference / ours) | 23 / 476 | 23 / **123** |
| Instrument-name glyphs left of the page margin (reference / ours) | 2 / 418 | 2 / **12** |
| Max bar-line x spread, sp (reference / ours) | 2.046 / 2.001 | 2.046 / 2.001 |

On the private page all names are now fully inside the margin
(`engrave-img/eng9/step6.png`). The page count grows from 7 to **8** because
the faithful name/bracket indent removes printable width from every system;
this is reported as a regression, not hidden by a metric. The 12 remaining
clipped glyphs are all from corpus files whose long names still exceed the
style-derived width; they stay in the denominator.

## 18. Review of the private page: one line per lyric verse (2026-11-27)

The reader already keeps the verse number: `read4xx::read_lyrics`
(`read/read4xx/mod.rs:2425-2430`) reads `<no>` into `Lyrics::verse`, and the
private `.mscz` writes `<no>1</no>` for the second verse (`read302/chord.rs:
430-449` does the same for 3.x). The defect was in the vertical placement:
`place_lyrics` used `verse * spatium`, while MuseScore's
`LyricsLayout::setDefaultPositions` (`lyricslayout.cpp:602-613`) uses
`verse * lyrics->lineSpacing() * lyricsLineHeight`. Edwin's line spacing is
about 0.906 em (cap `M` 722 + descender 184 font units), which the 4.7.4 SVG
confirms: 10 pt at spatium 1.3 mm gives 2.46 sp between the two verses.
`text_line_height(em)` now supplies that value to `place_lyrics`,
`lyric_verse_moves` and `plan_lyric_lines`, so a hyphen and a melisma dash
follow their own verse's line. A two-verse unit test pins the baseline and
dash positions. The oracle gained a "overlapping lyric verse lines" column:
glyphs are grouped by their baseline, and two verse bands whose baselines
are more than 0.6 sp apart but whose vertical extents overlap count as one
defect (both sides).

| Metric (`oracle-eng9-review-base3` → `oracle-eng9-step7`) | Before | After |
| --- | ---: | ---: |
| Failures / elements | 0 / 2 209 | 0 / 2 209 |
| Within 0.1 sp, both axes | 0.1689 (373/2 209) | 0.1689 (373/2 209) |
| Measure widths within 0.1 sp | 89/394 | 89/394 |
| Stem-length agreement | 0.6082 (684) | 0.6082 (684) |
| Files with identical system breaks | 36/56 | 36/56 |
| Max bar-line x spread, sp (reference / ours) | 2.046 / 2.001 | 2.046 / 2.001 |
| Overlapping lyric verse lines (reference / ours) | 0 / 0 | 0 / 0 |

The corpus files carry only one verse, so their figure stays at zero on both
sides; the private score is the evidence: its first-system verse lines
overlapped once before the port and **0 times** after, with baselines 2.46 sp
apart instead of 1 sp. The page-1 PNG rendered from this tree
(`engrave-img/eng9/step7.png`) shows "Ou" on its own line below "Mi-nuit". The
lyrics now push the following staff further down, so the staff y positions
change, but the stem-length and bar-line-spread figures above are unchanged:
the shared-segment-x port did not worsen them.

## 19. Review of the private page: lyric collisions (2026-11-27)

The former oracle column "overlapping lyric verse lines" grouped *all* glyphs
of a page by absolute baseline, required two bands more than 0.6 sp apart and
counted only their vertical extents. It reported 0 on the private score while
four systems visibly piled syllables on top of one another. It has been
replaced by two columns, computed per system and per staff. Neither SVG
carries the source `<no>` of a lyric, so a verse is reconstructed from the
rendered baseline: syllables whose baselines are within 0.7 sp are one line
(a descender moves a MuseScore path's bbox bottom by up to 0.5 sp), and the
lines are numbered downwards from the staff. MuseScore writes one path per
syllable and scoretk one Edwin path per glyph, so each glyph is attached to
the nearest notehead x of its staff (within 3 sp); a simple left-to-right
word gap would merge overlapped syllables and hide the defect. A collision
is a pair of syllable bboxes overlapping by more than 0.1 sp in x and y,
reported separately for different verses and for adjacent syllables of the
same verse. The corpus files carry one verse and no collisions on either
side, so the private page is the evidence: **9 same-verse collisions before,
0 after, 0 in the 4.7.4 reference**, on the same fixed metric.

The previous verse-line port had placed each syllable on its verse's line,
but the horizontal demand was added to `MeasureAtom::min_extra`, i.e. to the
bar line at the end of the measure. Two neighbouring syllables therefore
kept their old x while the empty space grew after the last note.
`HorizontalSpacing::minHorizontalDistance` (`horizontalspacing.cpp:1216-1266`)
instead puts that demand in the width of the *preceding segment*, and
`stretchSegmentsToWidth` (`:1087-1111`) only grows the springs. The deficit
now shifts the current segment base (and everything after it in the
measure), so the pair is separated in the drawn grid; `min_extra` stays zero.
A unit test checks the resulting segment gap. The page now holds three
systems instead of four, and the remaining words have clear ink gaps.

A melisma with `<ticks_f>` but no later syllable of the same verse was
drawn as spaced dashes running to the system's right edge, under unrelated
words. `LyricsAtom::melisma_end` records the segment at `Lyrics::endTick()`
(`lyricslayout.cpp:395-480`), and `plan_lyric_lines` draws one continuous
`LyricsLayout::layoutMelismaLine` up to that segment, only falling back to
the next same-verse syllable or the system edge when the source gives no
tick count. The two-verse unit test also pins the line's end x.

| Metric (`oracle-eng9-step7` → `oracle-eng9-final`) | Before | After |
| --- | ---: | ---: |
| Failures / elements | 0 / 2 209 | 0 / 2 209 |
| Within 0.1 sp, both axes | 0.1689 (373/2 209) | **0.1698** (375/2 209) |
| Measure widths within 0.1 sp | 89/394 | **92/394** |
| Files with identical system breaks | 36/56 | 36/56 |
| Files with the oracle page count | 54/56 | 54/56 |
| Stem-length agreement | 0.6082 (684) | 0.6082 (684) |
| Max bar-line x spread, sp (reference / ours) | 2.046 / 2.001 | 2.046 / 2.001 |
| Boundaries with spread > 0.05 sp (reference / ours) | 17/229 / 14/214 | 17/229 / 14/214 |
| Overlapping lyric syllables, different verses (reference / ours) | 0 / 0 | 0 / 0 |
| Overlapping lyric syllables, same verse (reference / ours) | 0 / 0 | 0 / 0 |

On the private page the verse separation from §18 is unchanged: verse 0 is
the top line below the staff, verse 1 (`Ou`) the lower one; no syllable is
placed per measure or per word. `engrave-img/eng9/after.png` is rendered
from the committed tree.
## 19b. End-of-measure note-to-barline spacing (2026-12-05)

The bass staff of `R-P-Morandi-Courons-à-la-fête.ly` drew its eighth notes
and dotted notes through the end bar line: `compute_staff` only reserved the
head width, accidentals, dots and `minNoteDistance` for the last chord, and
never the stem/flag width nor the `noteBarDistance` padding of the
`(Note, BarLine)` row of the padding table (`spacing.rs::padding`,
`styledef.cpp` `barNoteDistance`). The atom's `segment_width` is now the
maximum over the voices of the segment, plus the flag width when the chord
carries a traditional flag, and `bar_note_distance` is added to the last
chord/rest segment of a measure so the bar line sits at least that far past
the rightmost drawn ink. A unit test
(`end_of_measure_note_clears_the_barline`) pins the gap to `>= 1280`
(1/1024 sp) on a dense two-voice measure and fails on the previous code.

## 20. Resource budget (Kobo Mini)

### 20.1 Method

`scripts/measure-engrave-memory.sh [--build] [--out DIR] FILE…` builds the CLI
with the **feature-gated** `memory-report` dependency (`dhat` 0.3.3, never in
a default build or a distributed binary), then runs
`scoretk <file> -o out.svg` once per file in a throwaway directory. dhat gives
total allocations, heap at peak (`t-gmax`) and its `dhat-heap.json` backtraces;
GNU `time` gives wall time and max RSS. The SVG and the JSON are written
outside the repository; the private score is read from its absolute path and
never copied into the worktree. Host: the shared Intel U300 machine of
`performance.md` §2, `release` profile (`opt-level = 1`, no LTO).

### 20.2 Measured baseline

The three corpus files are the largest by `<Note>` count in `tests/corpus`
(1 180, 63 and 56 notes). All figures are for one engraved page (page 0);
"heap" is dhat's `t-gmax`, not RSS.

| File | Input | Wall | Max RSS | Total allocated | Heap at peak | Allocations |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Private `.mscz` (4 871 notes, 2.05 MB `.mscx` in ZIP) | 348 KB | 1.06 s | 76.1 MB | 109.9 MB | **63.1 MB** | 577 053 |
| `v3/moonlight.mscx` | 410 KB | 0.11 s | 15.6 MB | 13.1 MB | 6.77 MB | 50 300 |
| `v4/voiceswitching.mscx` | 31 KB | 0.02 s | 10.4 MB | 1.43 MB | 0.64 MB | 9 372 |
| `v4/testExcludeInvisibleElements.mscx` | 29 KB | 0.03 s | 10.4 MB | 1.50 MB | 0.71 MB | 9 657 |

The RSS floor of ~10 MB is binary, static glyph/Edwin tables and libc, not
heap. Repeats of the private measurement gave 1.06–1.25 s wall and the same
dhat figures to within 0.01 %; the corpus wall times vary by ±0.02 s.

### 20.3 Breakdown at peak

Cumulative bytes per subsystem from the dhat backtraces (a single allocation
belongs to one family; the "peak live" column is the largest live set seen in
that family and is not additive across families). Raster is not used by the
SVG path; glyph tables are static and therefore absent from dhat.

| Family | Private: cumulative / peak live | `moonlight`: cumulative / peak live |
| --- | ---: | ---: |
| Parse (4.x DOM / 3.x XML tree, ZIP, input bytes) | 35.4 / 20.9 MB | 5.11 / 4.25 MB |
| Pivot model construction (`Reader`, `Score::add_note`) | 12.3 / 12.1 MB | 0.02 / 0.02 MB |
| Layout, skylines, display list, SVG string | 11.0 / 10.5 MB | 0.64 / 0.34 MB |
| Atoms (per-measure/per-event POD) | 1.47 / 1.23 MB | 0.69 / 0.63 MB |

Top 10 inclusive allocation frames on the private score (shares overlap; the
deepest useful frame is named): `read4xx::read_with_style` 57.7 MB,
`read::read_score` 45.5 MB, `hooks::read_musescore` 34.1 MB,
`read4xx::dom::parse` 31.8 MB, `Reader::read_score` 25.9 MB,
`Engraver::new` 23.6 MB, `build_page_with_skylines` 22.3 MB,
`Reader::read_voice` 20.9 MB, `dom::escape_into` 20.9 MB (51 753 blocks,
the intermediate XML text), `Reader::read_voice` (second site) 13.7 MB. On
`moonlight`: `read302::read_with_origin` 5.68 MB,
`read302::xml::parse` 4.33 MB, `xml::push_text` 4.25 MB (10 217 blocks),
`measure::read_measure` 1.26 MB, `MeasureAtom::with_system_header` /
`Segment::new` 0.69 MB. Interpretation: reading the source dominates, then
the model; the engraver itself is ≤ 11 MB even on the 88-page score, and no
glyph data is allocated per page.

### 20.4 ARMv7 build and size

Cross-compilation to `armv7-unknown-linux-gnueabihf` **works** with the
std artifact present in `/nix/store` (1.100.0) and the Nixpkgs GCC wrapper as
linker:

```sh
CC=/nix/store/…/armv7l-unknown-linux-gnueabihf-gcc \
CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABIHF_LINKER=$CC \
RUSTFLAGS='--sysroot=/nix/store/…-rust-std-1.100.0-armv7-unknown-linux-gnueabihf' \
  cargo build --target armv7-unknown-linux-gnueabihf \
  -p scoretk-engrave -p scoretk-render-svg
```

Both engraving crates compile for that target. The whole CLI in the stripped
`dist` profile builds as a 32-bit ARM ELF of **5 217 408 B** (5.0 MiB),
including all twelve conversion directions; this is above the 1.5 MiB
library budget of §1, which applies to the engraving library/FFI, not to the
kitchen-sink CLI. No Kobo device measurement was made: the numbers above are
host measurements. The QEMU batches of §9.3 measured 35–75× slower than the
host for a raster-only loop; on real ARMv7 hardware a conservative
extrapolation factor of **10×** is used here (it is an estimate, not a device
measurement). The private score's 1.06 s host pass would therefore take
roughly 10 s for page 1 on the Kobo, and its 63 MB peak leaves no margin in
249 MB shared with KOReader.

### 20.5 Proposed budget and rule for agents

Target budgets for the 1.7 MB / 88-page class of score, to be verified on the
device (P7 gate), **not met by the current baseline**:

| Metric | Budget | Current host figure |
| --- | --- | --- |
| Peak heap, full engraving of a page | ≤ 32 MB | baseline 63.1 MB → **29.5 MB** after §15.6 (private); 6.8 MB (moonlight) |
| Time to first page on ARMv7 | ≤ 1 s | baseline ≈ 10 s → ≈ 8 s extrapolated (0.79 s × 10); **not met** |
| Heap of one engraved page once the score is loaded | ≤ 2 MB | ≤ 11 MB today (with the whole score live) |

**Rule for agents.** Port algorithms faithfully, choose compact data: no
per-element boxing when a `Vec` of POD works, layout system by system and
emit pages incrementally where upstream allows, only used glyphs. Measure
with `scripts/measure-engrave-memory.sh` before and after any change
claiming a memory gain; check SVG byte identity on the oracle corpus and the
private score. Leads, with ceilings from §20.3 and `performance.md` §4/6:
(a) stream/parse the 4.x DOM instead of materialising it (up to 21 MB, the
largest single item); (b) share text bytes instead of copying per XML node
(20.9 MB cumulative on the private score; 3.x `push_text` is the known lead
6 there); (c) drop the pivot model before engraving page > 0 (12 MB);
(d) re-use the per-page display-list and skyline arenas (10 MB). Leads (a)
and (b) are reader work; (c) and (d) touch the engraver but not the layout
algorithms.

### 20.6 Quick wins applied (2026-11-27)

Two reader-side changes clear the ≥ 10 % peak-heap gate; neither touches a
layout file. Each was measured with the script above and checked byte for byte
against the same 121 SVGs (all engraved pages of the 56 corpus files plus the
6 pages of the private score): SHA-256 manifests identical after each commit.

| Step | Peak heap | Allocations | Max RSS | Wall (private) |
| --- | ---: | ---: | ---: | ---: |
| Baseline (§15.2) | 63.06 MB | 577 053 | 76.1 MB | 1.06 s |
| (b) `read4xx::dom`: rebuild `raw_inner` only for elements whose mixed content is read as markup (`text`, `beginText`, `endText`, `name`, `shortName`, `longName`) and their descendants | 41.79 MB (−33.7 %) | 349 998 (−39.3 %) | 58.7 MB | 0.85 s |
| (b′) `resolve_ties`: precompute the compact `Vec<Tick>` of measure starts instead of cloning the whole `Vec<Measure>` (12.6 MB in one call) | **29.47 MB (−29.5 %)** | 336 812 (−3.8 %) | 46.7 MB | 0.79 s |

The corpus numbers are unchanged (dhat 6.77 MB peak on `moonlight` before and
after), because the 4.x-only paths are not exercised by the bare `.mscx`
files. The heap budget of §15.5 is now met on the host for the private score;
the time budget is not (≈ 8 s extrapolated for page 1), and the next step is
lead (a): incremental parsing/engraving rather than a whole-score pass.

## 21. Review of the private page: hyphens vs melisma extenders (2026-11-27)

The page still showed extender lines between syllables ("Mi nuit——",
"chré tien——", "ef fa cer——"). `LyricsLayout::createOrRemoveLyricsLine`
(`lyricslayout.cpp:383-504`) creates **one** `LyricsLine` per syllable when
the syllable has melisma ticks *or* is `Begin`/`Middle`, and
`LyricsLine::isEndMelisma()` (`dom/lyricsline.h:144`) is
`lyrics()->ticks().isNotZero()`: a syllable with `<ticks>`/`<ticks_f>` gets
the continuous extender of `layoutMelismaLine` (`lyricslayout.cpp:228-259`),
all other `Begin`/`Middle` syllables get the short dashes of `layoutDashes`
(`:261-360`). The 4.x reader already keeps both the `<syllabic>` type and the
`<ticks_f>` duration (`read4xx::read_lyrics`); the engraver collapsed them
into one rule and drew a dash *and* an extender for a melisma.

`plan_lyric_lines` now ports that split. A nonzero melisma draws one
continuous line from the syllable's right edge plus `lyricsMelismaPad` to its
`endTick`, and suppresses the hyphen; a dash-only `Begin`/`Middle` syllable
draws `ceil(gap / lyricsDashMaxDistance)` dashes (one per 16 sp, half gaps at
both ends), each capped at `lyricsDashMaxLength` and widened to
`lyricsDashMinLength` when `lyricsDashForce` is set (`:310-359`). A dash with
no following same-verse syllable emits no line (`:283-285`). The seven
`lyricsDash*`/`lyricsMelismaPad` style keys are read from `score_style.mss`
into `StyleSettings` and `PageSpec`, so the private score's 0.8 sp maximum
dash length and 0.15 sp dash thickness are used instead of the 4.7.4 defaults
(`styledef.cpp:80-83,89-91`). The atom pass treats `<ticks>` of zero as no
melisma, as `isEndMelisma()` does. Unit tests pin dash versus extender, the
melisma-overrides-hyphen rule, the style dash length and the dash count over a
34 sp gap.

| Metric (`oracle-eng9-review-base` → `oracle-eng9-review-step1`) | Before | After |
| --- | --- | ---: |
| Failures / elements | 0 / 2 209 | 0 / 2 209 |
| Within 0.1 sp, both axes | 0.1698 (375/2 209) | 0.1698 (375/2 209) |
| Measure widths / system breaks | 92/394 / 36/56 | 92/394 / 36/56 |
| Stem-length agreement | 0.6082 (684) | 0.6082 (684) |
| Overlapping lyric syllables, same verse | 0 / 0 | 0 / 0 |

Lyrics lines are not among the oracle's extracted elements, so the unchanged
figures are expected. On the private page page 1 (`engrave-img/eng9/step1.png`,
rendered from this tree) the hyphens are now 0.8 sp dashes exactly where the
4.7.4 page has them, and the long lines remain only on syllables carrying
`<ticks_f>` ("nuit", "tien", "Ou", "cer"), as in the reference.

## 22. Review of the private page: spacing between words (2026-11-27)

The page still read "latacheo ri gi nel" and "etdesonPère": the syllable
shapes were separated only by the 0.1 sp absolute floor of
`HorizontalSpacing::minHorizontalDistance` (`horizontalspacing.cpp:1218`)
because the private score sets `lyricsMinDistance` to 0, so the lyric row of
the padding table is zero (`paddingtable.cpp:207-209`). Per syllable pair on
page 1, our median gap was 1.74 sp against 2.61 sp in the 4.7.4 SVG, with
**14** pairs below 0.5 sp against **3** in the reference (the reference's
smallest gaps are 0.13–0.6 sp, mostly occupied by a hyphen inside a word).

`lyric_pair_distance` now applies `computeLyricsPadding`'s dash room
(`horizontalspacing.cpp:1594-1601`) to `Begin`/`Middle` syllables and, at a
word boundary (`Single`/`End`), reserves at least `LYRIC_WORD_SPACE` = 0.6 sp
above `lyricsMinDistance` and the 0.1 sp floor. That value is the smallest
word gap measured on the 4.7.4 private page, not a new style knob. The demand
still goes into the preceding segment's base (§19), so the shared system grid
separates the two syllables instead of widening only the bar line. Unit tests
pin the word, dash and style-padding cases and the segment demand.

| Metric (`oracle-eng9-review-step1` → `oracle-eng9-review-step2`) | Before | After |
| --- | ---: | ---: |
| Failures / elements | 0 / 2 209 | 0 / 2 209 |
| Within 0.1 sp, both axes | 0.1698 (375/2 209) | 0.1711 (378/2 209) |
| Measure widths within 0.1 sp | 92/394 | 90/394 |
| Measure width mean abs. error, sp | 9.779 | 9.661 |
| Note x within 0.1 sp | 174/2 209 | 173/2 209 |
| Note x mean abs. error, sp | 2.573 | 2.493 |
| Files with identical system breaks | 36/56 | 36/56 |
| Files with the oracle page count | 54/56 | 54/56 |
| Stem-length agreement | 0.6082 (684) | 0.6082 (684) |
| Private page 1: syllable pairs < 0.5 sp (4.7.4 / ours) | 3 / 14 | 3 / 8 |
| Private page 1: median syllable gap, sp (4.7.4 / ours) | 2.61 / 1.74 | 2.61 / 2.65 |

The two lost measure widths are reported, not excluded. On the private page
(`engrave-img/eng9/step2.png`, the whole page inspected) "la tache",
"o-ri-gi-nel" and "et de son" now have visible spaces, while the hyphens of
"Mi-nuit" and "l'heu-re" still occupy their intra-word gaps.

## 23. Review of the private page: measure rests after the header (2026-11-27)

In measure 1 the whole-measure rests were drawn at their segment x, which
sits immediately after the clef/key/12-8 header, so the T B rest touched the
time signature and the S A dotted whole rest sat on it.
`MeasureLayout::getMeasureStartEndPos` (`measurelayout.cpp:1396-1443`) instead
takes `x1` as the largest `s1->x() + s1->minRight()` of the visible segments
before the chord/rest segment and `x2` as the measure end (or the next header
segment); `layoutMeasureElements` centres the rest in that free space
(`:1473-1482, :1501-1514`). `place_measure` now computes the header's right
edge from the clef/key/time events and passes it together with the measure end
to `place_event`; a full-measure rest is centred in `[header_end, measure_end]`,
while the MMRest branch keeps upstream's header exception
(`:1435-1440`). The S A rest is written as a dotted whole in 12/8: its
duration fills the measure and the 4.7.4 SVG centres it too, so the atom pass
treats a measure-filling rest like `<durationType>measure</durationType>`.
Unit tests pin the headerless centre, the 12/8 header case and the dotted
whole atom.

| Metric (`oracle-eng9-review-step2` → `oracle-eng9-review-step3`) | Before | After |
| --- | --- | ---: |
| Failures / elements | 0 / 2 209 | 0 / 2 209 |
| Within 0.1 sp, both axes | 0.1711 (378/2 209) | 0.1711 (378/2 209) |
| Measure widths / system breaks | 90/394 / 36/56 | 90/394 / 36/56 |
| Files with the oracle page count | 54/56 | 54/56 |
| Stem-length agreement | 0.6082 (684) | 0.6082 (684) |
| Private page 1, rest x sp (S A / T B) | 30.6 / 30.7 | **46.3 / 46.3** |

Rests are not extracted by the geometric oracle, so its figures are unchanged
by construction. On the private page (`engrave-img/eng9/after.png`, the whole
page inspected) both measure-1 rests now sit in the middle of their measure,
clear of the 12/8 signature, as in the 4.7.4 reference.

## 24. Review of the private page 2: lyric collision at the source (2026-11-27)

Page 2 still showed "le Ré dem pteur" with the "é" of "Ré" on top of the "d"
of "dem" (m.22, 26) and "Noël" without a visible hyphen (m.20–21, 25). Two
root causes were measured on the SVG, not guessed from the picture.

`HorizontalSpacing` splits a segment's width into a spring and a fixed
`widthOffset` (`horizontalspacing.cpp:1073-1082`); `stretchSegmentsToWidth`
scales only `width - widthOffset` (`:1087-1111`). §19 put the lyric padding
into `segment_bases`, i.e. into the spring, so a system justification force
below 1 shrank the reserved gap again: the "Ré"→"dem" centre distance was
3.7 sp where `computeLyricsPadding` (`:1583-1601`) demands 5.7 sp. `MeasureAtom`
now carries `segment_offsets`, the fixed part of each segment's distance to
the next one, and `shared_measures` adds it back **after** scaling. The fixed
budget of `stretch_budget` includes it, so the system's total width is still
the justification target; only the distribution between spring and padding
changed. A unit test pins the offset to `needed - plain_gap`.

The hyphen was planned from `text_run_width` (an advance) while the glyphs
are centred by the same advance, but `place_lyrics` added `SP / 2` a second
time on top of the caller's `event_x + SP / 2`. Every syllable therefore sat
half a space right of the segment that `plan_lyric_lines` used: "No-ël"'s dash
landed on the "o". The page pass now hands the plain segment x to
`place_lyrics`; the half-space centring happens once, as in
`LyricsLayout::setDefaultPositions`. Dash ends additionally use
`text_ink_bounds` (Edwin glyph boxes, 250 units per sp) for
`LyricsLayout::lyricsLineStartX`/`EndX` (`lyricslayout.cpp:745-830`), so the
dash starts at the syllable's shape edge rather than at its advance edge.
A unit test checks that the dash lies between the rendered ink of "No" and
"ël".

## 25. Review of the private page 2: low verses push the next staff (2026-11-27)

The T B verses of m.23–24 ("No - ël No", "ël") and m.30–31 ("En cet-te nuit …")
were drawn immediately on top of the organ staff instead of in the gap below
their own staff. Their own autoplace was correct: `lyric_verse_moves` kept one
baseline per verse and cleared the T B outline. The defect was one staff
lower. MuseScore's `SysStaff` skylines are in **system** coordinates —
`SystemLayout::createSkylines` translates every shape by `item->pos() + p +
item->staffOffset()` (`systemlayout.cpp:1609-1724`) — so the
`minDistance` used by `layoutSystem` (`:2564-2574`) already contains the
offsets of all preceding staves. Our skylines are staff-local; adding only
`minVerticalDistance` ignored the 19.35 sp already consumed by S A and T B,
and the style distance (10.5 sp) won over the 12.65 sp lyric demand.

`apply_skylines` now adds the accumulated `top` to the measured distance
before comparing it with the style base. On page 2 the organ staff of the
first system drops by 2.65 sp and all three T B verse lines sit in clear air
below their staff; the three-system pagination is unchanged. A three-staff
unit test pins the system-coordinate rule.

| Metric (`oracle-eng9-p2-step6b` → `oracle-eng9-p2-step8`) | Before | After |
| --- | ---: | ---: |
| Failures / elements | 0 / 2 209 | 0 / 2 209 |
| Within 0.1 sp, both axes | 0.1747 (386/2 209) | 0.1747 (386/2 209) |
| Measure widths / system breaks | 91/394 / 35/56 | 91/394 / 35/56 |
| Staff system tops within 0.5 sp | 19/202 | 19/202 |
| Adjacent-staff gaps within 0.5 sp | 6/111 | 6/111 |

The corpus has no verse low enough to become the binding constraint, so its
figures are unchanged by construction. The private page is the evidence:
`engrave-img/eng9/step8-p2.png` (whole page inspected) shows the T B lyrics
below the T B staff with a clear gap, and `step8-p1.png` keeps page 1 intact.

## 26. Review of the private page 2: final bar line past the staff (2026-11-27)

The right-hand end of systems 1 and 2 carried isolated bar-line strokes in
the margin: the staff lines were clipped at `staff_width` while the end bar
line was drawn at `left + grid.end()`, which overflowed by 1.0 and 6.2 sp.
The justification budget and the grid it drives were solving two different
problems:

* `stretch_budget` summed `segment_span` over the *events* of one staff, but
  `shared_measures` advances the widest base of every segment over **all**
  staves. A segment with an event only on another staff was fixed in the
  budget and a spring in the grid.
* `merged_measure` kept staff 0's `segment_bases` even when it adopted
  another staff's events and width.

`stretch_budget` now walks `segment_bases` (the same table `shared_measures`
uses), with `Spring::widthOffset` as fixed width; `merged_measure` keeps the
union of the staves' events for the spring flags and the maximum base/offset
of every segment. The justified bar line then coincides with the staff line
end (within 0.07 sp) and spans exactly its group: 4 sp for S A and T B, 16–17
sp for the organ brace, as in `barline.cpp:193-210` (`spanFrom`/`spanTo`).
Two unit tests pin the budget/grid identity and the lyric offset.

| Metric (`oracle-eng9-p2-step8` → `oracle-eng9-p2-step11`) | Before | After |
| --- | ---: | ---: |
| Failures / elements | 0 / 2 209 | 0 / 2 209 |
| Within 0.1 sp, both axes | 0.1747 (386/2 209) | **0.1802** (398/2 209) |
| Measure widths within 0.1 sp | 91/394 | 90/394 |
| Measure width mean abs. error, sp | 9.779 | **9.542** |
| Note x within 0.1 sp | 178/2 209 | 177/2 209 |
| Note x mean abs. error, sp | 2.499 | **2.466** |
| Files with identical system breaks | 35/56 | **37/56** |
| Adjacent-staff gap mean abs. error, sp | 4.708 | **3.491** |

`engrave-img/eng9/step11-p2.png` (whole page inspected) has no stroke outside
the last measure of a system, and `step11-p1.png` keeps page 1 correct.

## 27. Review of the private page 2: multi-voice rests (2026-11-27)

The organ's two-voice measures (m.27–28) drew rests on the same line as the
other voice's noteheads. `RestLayout::computeVoiceOffset`
(`restlayout.cpp:694-765`) offsets a rest only when the measure actually has
overlapping voices, and moves voices 0/2 one line **up** (`upSign = -1`) and
voices 1/3 one line down. The engraver left voice 0 on its natural line and
pushed voice 1 down onto the first voice's notes.

`place_event` now receives the staff's `multi_voice` flag from
`build_page_with_skylines`: a monophonic measure keeps every rest at its
natural line, a polyphonic one moves voice 0/2 up by one sp and voice 1/3 down
by one sp. The voice-2 rests in the organ treble of m.27–28 are now a full line
apart from the voice-1 notes; a unit test pins both directions and the
monophonic case. Rests are not extracted by the geometric oracle, so its 56
files report identical figures before and after (`oracle-eng9-p2-step14`).

Still visible on the inspected page, and out of scope of this fix: the "Ah"
extender of m.31 stays open at the system edge (as in the 4.7.4 page), the
accidental stacks of the organ chord at m.27 remain tighter than the
reference, and the private score's measures 20–31 fall on page 2 while 4.7.4
starts that page at measure 13 — a pre-existing pagination difference. The
final full-page renders are `engrave-img/eng9/final-p2.png` and
`final-p1.png`.

| Metric (`oracle-eng9-review-step3` → `oracle-eng9-p2-step6b`) | Before | After |
| --- | ---: | ---: |
| Failures / elements | 0 / 2 209 | 0 / 2 209 |
| Within 0.1 sp, both axes | 0.1711 (378/2 209) | **0.1747** (386/2 209) |
| Measure widths within 0.1 sp | 90/394 | **91/394** |
| Note x within 0.1 sp | 173/2 209 | **178/2 209** |
| Stem-length agreement | 0.6082 (684) | 0.6082 (684) |
| Files with identical system breaks | 36/56 | **35/56** |
| Files with the oracle page count | 54/56 | 54/56 |

The one lost system-break file is `testHairpinDynamics`: its per-page
`breaks_equal` stays 1, but the count of bar lines per system in the SVG
changes after the horizontal redistribution, so the element-level metric
drops it. It is reported, not excluded. On the private page both renders
(`engrave-img/eng9/step7-p2.png`, `step7-p1.png`, whole pages inspected) keep
the same three systems per page: the collisions are gone and "No-ël" now has
its hyphen, while page 1 is unchanged.

## 28. Review of the private page 2: lyric demand lost in cross-stave alignment (2026-11-27)

The "Ré" of m.25 was still drawn on top of "dem": the two syllable centres
were 3.48 sp apart where `computeLyricsPadding`
(`horizontalspacing.cpp:1583-1601`) and the half shapes demand 5.68 sp
(`minHorizontalDistance`, `:1216-1266`). The per-staff atom pass had recorded
the whole deficit (2.18 sp) as `Spring::widthOffset`
(`horizontalspacing.cpp:1073-1082`), but `align_staves` then took the widest
**absolute** x of each segment independently: the S A segment holding "Ré"
started 2.28 sp left of the other staves', so raising both segments to the
shared grid compressed the pair again. `spaceAgainstPreviousSegments`
(`:343-417`) instead walks one segment at a time and keeps the largest span
at each tick. `align_staves` now keeps, for a segment carrying a nonzero
offset, at least the staff's own previous span ending at that segment. A
unit test with "Ré" on a short note followed by "dem" pins the shared grid.

| Metric (`oracle-eng9-p3-base` → `oracle-eng9-p3-fix1`) | Before | After |
| --- | --- | ---: |
| Failures / elements | 0 / 2 209 | 0 / 2 209 |
| Within 0.1 sp, both axes | 0.1802 (398/2 209) | 0.1802 (398/2 209) |
| Measure widths / system breaks | 90/394 / 37/56 | 90/394 / 37/56 |
| Files with the oracle page count | 54/56 | 54/56 |

No corpus file exercises the cross-stave lyric case, so the figures are
unchanged by construction. On the private score (`engrave-img/eng9/fix1-p3.png`,
whole page inspected) "Ré" and "dem" no longer overlap; the added widths also
move the private page 2 start from measure 20 to measure 13, as in the 4.7.4
reference page 2 (`eng9-ref/private-2.svg`). The affected words now lie on
page 3 (`fix1-p3.png`), which is what the following fixes inspect.

## 29. Review of the private page 3: hyphen geometry and literal hyphens (2026-11-27)

Two hyphen defects remained after §28. The forced dash was widened to
`lyricsDashMinLength` and drawn from the first syllable's ink edge, so a short
gap left it touching that syllable; upstream instead extends the dash
symmetrically around the gap centre (`startX -= 0.5 * diff`,
`endX += 0.5 * diff` in `LyricsLayout::layoutDashes`,
`lyricslayout.cpp:326-339`) and places every dash at the centre of its step
(`:341-359`). `plan_lyric_lines` now computes the dash centre from both ink
shapes and keeps it inside the gap. Separately, the T B verse 2 of m.24
already carries a printed "-" in its text; its predecessor "No" received an
automatic dash, producing "No - -ël". The next-syllable lookup now follows
`findNextLyrics` (same track, later chord/rest, `:365-379`) and suppresses the
automatic dash when that syllable already begins with a hyphen, as on the
4.7.4 page. Two unit tests pin the centred geometry and the no-duplication
rule.

| Metric (`oracle-eng9-p3-fix1` → `oracle-eng9-p3-fix2`) | Before | After |
| --- | --- | ---: |
| Failures / elements | 0 / 2 209 | 0 / 2 209 |
| Within 0.1 sp, both axes | 0.1802 (398/2 209) | 0.1802 (398/2 209) |
| Measure widths / system breaks | 90/394 / 37/56 | 90/394 / 37/56 |
| Overlapping lyric syllables, same verse | 0 / 0 | 0 / 0 |

Lyrics lines are not extracted by the geometric oracle, so the unchanged
figures are expected. `engrave-img/eng9/fix2-p3.png` (whole page inspected)
shows "le Ré-dem-pteur." with centred hyphens and one separator in
"No - ël … No -ël".

## 30. Review of the private page 3: rest/chord collisions (2026-11-27)

The organ's two-voice measures still drew a voice-2 rest on the voice-1
noteheads: §27 only ported `RestLayout::computeVoiceOffset`
(`restlayout.cpp:694-765`), not the collision pass that follows it.
`RestLayout::resolveVerticalRestConflicts` (`:178-199`) first calls
`resolveRestVSChord` (`:201-270`) and then `resolveRestVSRest` (`:278-362`).
`plan_rest_offsets` now reproduces both passes with the display-list geometry:
a rest's shape is its glyph bounding box (`fillShape`, `:145-149`), a chord's
shape its noteheads plus stem, and a rest moves away from another voice's
chord by `ceil(margin / lineDistance)` staff spaces (half spaces when it
leaves the staff), with `minRestToChordClearance` 0.35 sp (0.55 sp for whole
and half rests). Two rests of one segment are then pushed apart by 0.55 sp,
splitting the steps between them. A test pins the chord case and the
monophonic no-op.

| Metric (`oracle-eng9-p3-fix2` → `oracle-eng9-p3-fix3`) | Before | After |
| --- | --- | ---: |
| Failures / elements | 0 / 2 209 | 0 / 2 209 |
| Within 0.1 sp, both axes | 0.1802 (398/2 209) | 0.1802 (398/2 209) |
| Measure widths / system breaks | 90/394 / 37/56 | 90/394 / 37/56 |
| Staff top mean abs. error, sp | 11.288 | 11.366 |

The single changed figure is the staff-top mean: a rest moved outside a staff
changes its skyline and therefore a system distance by 0.08 sp on average.
Rests are not extracted by the geometric oracle. The private page
(`engrave-img/eng9/fix3-p3.png`, whole page inspected) now separates the two
eighth rests of the organ treble at m.27 start and clears the voice-2 rests
from the voice-1 notes at m.26/28.

## 31. Review of the private page 3: merged full-measure rests (2026-11-27)

The choir staves of m.28–30 still drew two stacked whole-measure rests, one
per voice. The private score sets `<mergeMatchingRests>on</mergeMatchingRests>`
on the Women and Men staves; `RestLayout::computeVoiceOffset`
(`restlayout.cpp:724-753`) then cancels the voice offset when every other
voice holds the same rest, and only one rest is drawn. The 4.x reader now
keeps the per-staff property on `model::Staff`, `StaffInfo` carries it to the
page pass, and `plan_rest_merges` clears the voice offset and skips the
duplicate glyph for matching rests of one segment. A test pins a matching
pair and a non-matching third rest.

| Metric (`oracle-eng9-p3-fix3` → `oracle-eng9-p3-fix4`) | Before | After |
| --- | --- | ---: |
| Failures / elements | 0 / 2 209 | 0 / 2 209 |
| Within 0.1 sp, both axes | 0.1802 (398/2 209) | 0.1802 (398/2 209) |
| Measure widths / system breaks | 90/394 / 37/56 | 90/394 / 37/56 |

No corpus file sets the property, so the oracle figures are unchanged. The
property is consumed by the engraver only: the MuseScore writer keeps its
byte-for-byte 4.7.4 output. `engrave-img/eng9/final2-p3.png` (whole page
inspected) shows one centred whole rest per measure in S A and T B at
m.28–30, as in the 4.7.4 page 3 (`eng9-ref/private-3.svg`).

## P6: `scoretk-engrave-serve` (2026-11-27)

The KOReader plugin no longer loads a C shared library. A measurement on the
target Kobo Mini gives **glibc 2.11.1, kernel 2.6.35**: a glibc-linked Rust
`cdylib` cannot be loaded there, even though the same tree cross-compiles.
An already-tested alternative on the device is a **static musl executable**
(the conversion CLI reaches page 1 of `moonlight.mscx` in ~1 s with a 5.2 MB
peak). `score.koplugin` therefore starts one persistent helper process and
hands it pages through a pipe. Closing the process returns every layout byte
to the system, which also solves the "whole score stays resident" problem of
a long-lived library handle.

### Architecture

```
crates/scoretk-engrave-serve/
  src/main.rs      stdin/stdout loop; stdout is a BufWriter, flushed per reply
  src/server.rs    line protocol, catch_unwind, one-line error formatting
  src/document.rs  Engraver + one reusable grey buffer (screen height, grown
                   per page when the content is taller); page rendering
  src/reader.rs    the CLI's format detection and LilyPond include resolver
  examples/heap_cycle.rs  dhat measurement (feature `memory-report`)
  tests/serve.rs   dialog tests driving the real binary
```

The crate depends on the import-only facade (seven `<format>-import`
features), `scoretk-engrave` and `scoretk-render-raster`: no writer, no MIDI
playback and no SVG backend. `reader::read_score` returns a `Score` which is
dropped at the end of `Document::open`, together with the source bytes; only
compact atoms, breaks and staves remain in the `Engraver`. Each `page` call
builds a display list, draws it through `draw_display_list` and drops it: no
page is cached, and the single page buffer is allocated once per document.

Two additive APIs were needed without touching existing layout algorithms:
`PageSpec::for_screen(width, height)` and `screen_staff_px` in a new
`scoretk-engrave/src/screen.rs` (integer pixels per staff space, screen aspect
ratio, a few pixels of margin), and `Gray8::new_with_stride` in a new
`scoretk-render-raster/src/stride.rs` (row pitch; `new` is unchanged and still
produces a tightly packed image). The line protocol itself has no padding, so
the document uses a stride equal to `width`.

### Protocol

Commands are UTF-8 lines ending in `\n` on stdin. Replies go to stdout,
buffered and flushed after each reply; stdout carries nothing else. Log
output, if any, goes to stderr.

| Command | Reply |
| --- | --- |
| `version` | `ok <version>` |
| `set <key> <value>` | `ok`, or `err <message>`; applies to the next `open` calls |
| `open <width> <height> <path>` | `ok <page_count>` or `err <message>` |
| `page <n>` | `ok <bytes> <height>` then exactly `<bytes> = width × height` raw grey bytes (0 black, 255 white, row by row, no stride), or `err <message>` |
| `measures <n>` | `ok <first> <last> <total>` (1-based ordinals drawn on page `n`), or `err <message>` |
| `close` | `ok` (releases the document) |
| `quit` | process exits 0, no reply |
| EOF on stdin | process exits 0 |
| unknown command | `err unknown command` |

`page` renders the **whole** page, never a viewport: scoretk knows neither a
view nor scrolling. `height` is the exact row count of this page's image and
`bytes` is `width × height`. It is the screen height given to `open` when the
page's content fits it; a page whose content is taller (a system that does not
fit the screen is laid out whole on a page of its own, `breaking::repaginate`)
grows to the bottom of the lowest drawn item plus the page's bottom margin,
rounded up to the next pixel. Nothing is ever clipped at the screen height, and
there is no offset or scroll parameter.

`measures <n>` uses the same 0-based page numbering as `page`; an overlap
repeats a measure on the next page, so the next page can start before the
previous one ends. It reads `Engraver::page_measures` (page ranges and atoms)
without rendering a page; errors are `err no document open`, `err invalid page
index` and the same out-of-range message as `page`.

`set scale` and `set text` are multipliers, both defaulting to 1.0 and bounded
to 3.0 above (out-of-range, non-finite or unknown values are `err` and leave
the current setting unchanged). The lower bound depends on the setting:
`set scale` accepts down to 0.07 (a 10 % zoom-out is a common request, so the
floor leaves headroom below it), `set text` down to 0.1.

- `set scale <f>`: staff-size multiplier, i.e. the size of the notes. It
  multiplies `screen_staff_px`; the rasteriser still uses a whole number of
  pixels per staff space (`screen_staff_px_at`), and the stored `staff_px` is
  that effective value. At 0.07 on the reference 600 × 800 screen the result
  is 1 px per staff space: `14 × 0.07` rounds down, then the 1 px floor of
  `screen_staff_px_at` applies. That is the smallest grid the renderer
  accepts; going lower would round to 0 and divide by a zero staff size. The
  document still opens and every page is drawn.
- `set text <f>`: multiplier of every text style (titles/credits, lyrics,
  measure numbers, instrument names). It is applied on top of the automatic
  credit fit of `PageSpec::text_scale` and never changes the staff size.
- `set hide-empty on|off`: hides staves with no note from the second system
  on, like wasm's `hideEmptyStaves` (`EngraveOptions::hide_empty_staves`).
  Off by default; any other value is `err invalid set value` and leaves the
  setting unchanged. Like `overlap`, it applies to later `open` commands only.

A `set` only affects later `open` commands, not the document already open.
`version` replies with the crate version (`CARGO_PKG_VERSION`); the line
protocol has no separate version number, so this additive command leaves the
reply unchanged.

`open` replaces (frees) the previous document first; the path is the rest of
the line and may contain spaces. A panic during `open` or `page` is caught and
reported as `err internal error: …` without killing the process. Errors are
collapsed to one line. `page` without a document, a negative or out-of-range
index, and a failed read are all `err` replies, after which the process
remains usable.

### Commands

```sh
# Host tests (targeted, never --workspace); corpus tests spawn the real binary.
timeout 10 prlimit --as=2000000000 \
  nix develop -c cargo test -j 2 -p scoretk-engrave-serve
nix develop -c cargo clippy -j 2 -p scoretk-engrave-serve -- -D warnings
nix develop -c cargo fmt --all -- --check

# Peak heap of open + 3 page renders + close (dhat behind `memory-report`).
mkdir -p tmp/serve-memory && cd tmp/serve-memory
timeout 10 prlimit --as=2000000000 \
  ../../target/debug/examples/heap_cycle ../../tests/corpus/v3/moonlight.mscx

# Static musl executables for the four Linux architectures (one at a time).
nice -n 19 ionice -c3 scripts/build-engrave-serve-linux.sh all
# The Kobo case alone (compatibility wrapper of the script above):
nice -n 19 ionice -c3 scripts/build-engrave-serve-kobo.sh
```

### Measurements

Peak heap on the host, `600 × 800`, debug build with `memory-report` (the
page buffer is now owned by the helper, unlike the earlier FFI measurement
where KOReader owned it):

| File | Total allocated | Heap at `t-gmax` | Blocks at peak |
| --- | ---: | ---: | ---: |
| `tests/corpus/v3/moonlight.mscx` | 15,297,913 B | **6,774,229 B** | 12,996 |
| `tests/corpus/v4/voiceswitching.mscx` | 1,207,755 B | **503,448 B** | 125 |

The `moonlight` figure is at the CLI SVG baseline of §20.2 (6.77 MB; the
same-tree CLI measured 6,774,185 B): source parsing still dominates the peak.
The gain is that the memory is held by a short-lived process rather than by
KOReader, and that no SVG passes through the disk. On the private 1.7 MB
score the device measurement is 5.2 MB for the conversion CLI; the helper's
own device figure remains to be measured by the orchestrator.

`scripts/build-engrave-serve-linux.sh` now produces a **statically linked,
stripped 32-bit ARM EABI5 executable of 4,163,416 B** (3.97 MiB) for the Kobo,
plus aarch64, i686 and x86_64 static musl executables; see `docs/agents/ffi.md`
for the four targets, sizes and verifications. The `kobo` script is only a
compatibility wrapper. This is above the 1.5 MB library budget of §1, which
was written for a `cdylib`; the static process carries its own libc and Rust
runtime. No Kobo run was performed here: the device test belongs to the
orchestrator.

### Zoom and page breaks (2026-11-28)

`set scale` above 1 multiplied the page count far more than the staff size
(600 × 800, `ode_to_joy.abc`, 16 measures: 3 pages at 1.0, 8 at 1.2, 15 at
1.5, 16 at 2.0; at 1.5 most pages held a single system above a large void).
Two constant vertical reservations were the cause, and both are a fixed
number of staff spaces, so they only became fatal when the page shrank with
the zoom:

- `breaking::assign_pages`/`repaginate` added `minSystemDistance` **above**
  the first system of every new page, on top of the top border. The distance
  only separates systems that share a page.
- `PageSpec::for_px` added the print page's `staffUpperBorder` and
  `staffLowerBorder` (7 sp each, `styledef.cpp`) on top of its own 4 sp
  screen margins. On a screen the margins already keep tall clefs inside the
  buffer, so the screen spec keeps the borders at zero.

Measured after the fix, on the same file: 1 page at 0.7, 2 at 1.0, 6 at 1.5,
8 at 2.0, every page filled (three systems per page at 1.5, two at 2.0) and
systems justified to the right margin. `tests/serve.rs` pins the page-count
bounds (0.7 ≤ 1.0, 1.5 ≤ 2 × 1.0, 2.0 ≤ 3 × 1.0) and rejects blank pages.

### Full-height pages (2026-11-28)

A page was always rasterised into the fixed `width × height` screen buffer, so
anything below the screen height was silently cut. The engraver itself never
clips: `breaking::repaginate` gives a system that does not fit the page a page
of its own and keeps its full `height` (`a_system_taller_than_the_page_is_kept_whole_on_its_own_page`
pins this). The server now reports the real page height instead of assuming
the screen's.

`Document::page` scans the display list, takes the bottom of the lowest drawn
item (glyph and path boxes included, not only bars and stems) and converts it
to pixels. `H = height` when that bottom is at most the screen height; the
screen height already contains its bottom margin. Otherwise
`H = ceil(bottom + margin_top)`, rounded up so the lowest row is inside the
image. `H` is returned in the new `page` reply (`ok <bytes> <H>`); the buffer
grows once to the tallest page seen and is reused, so memory still does not
grow with the number of pages. No layout coordinate changes: a fitting page is
byte-identical to the previous output.

Measurements at 600 × 800 (`screen_staff_px` 14, margins 56 px):

| File and page | Lowest dark row | `H` | Note |
| --- | ---: | ---: | --- |
| `v3/voices.mscx` page 0 (3 staves, the corpus maximum) | 760 px | 800 | fits: the 3-staff system is ~450 px |
| `ode_to_joy.abc` pages 0–1 (1 staff, 4 systems) | 764 px | **800** | fits; the screen height already holds the margin |
| `v3/layout_elements.mscx` page 1 (2 staves, 2 systems, lyrics) | 811 px | **868** | content taller than the screen |
| `v3/voices.mscx` page 0 at `set scale 2.0` | 1 299 px | **1435** | 3-staff system taller than the screen |

The corpus has at most three staves (`voices`, `barline01`), so at the screen's
14 px per staff space no corpus system exceeds 800 px: the 1.0 page that does
grow is `layout_elements` page 1, whose *content* (lyrics of the second system)
passes the screen. `tests/serve.rs` covers all cases:
`a_page_whose_content_fits_keeps_the_screen_height` checks `v3/voices.mscx`,
`v3/layout_elements.mscx` page 0 and every page of `ode_to_joy.abc` at
`H == 800`; `a_page_whose_content_is_taller_than_the_screen_grows` checks
`layout_elements` page 1 (`H > 800`, ink below row 800);
`a_system_taller_than_the_screen_is_delivered_whole` opens `v3/voices.mscx` at
`set scale 2.0` (`H > 800`, ink below row 800, and the third staff's five lines
at rows 1174–1288, so the system is whole and not clipped). `Peer::page`
parses and checks the new reply in every dialog test.

## 32. Element identity and structured output (engid, 2026-11-27)

Goal: let cantus link a drawn element to the pivot score **and** to a playback
tick, without keeping a string per drawn item. No wasm wiring in this step;
the facade and CLI expose the data, step 4 will decide the JS surface.

### 32.1 Identity in the display list

`crates/scoretk-engrave/src/identity.rs` defines two integer-only records:

- `NoteIdentity` (atom side) holds `measure` (0-based index in
  `Score::measures`, i.e. `timeline.measures[].ordinal`), `staff`
  (`StaffId::raw()`), `voice`, `chord` (rank of the `ChordRest` in its voice,
  rests included), `note` (index in `Chord::notes`) and the optional grace
  fields (`index`, `note`, `before`) and textual-source offsets. It is filled
  in `atoms::compute_staff` using the same rank traversal as
  `writeMeasureTracks` in the MusicXML exporter; no string is built there.
- `SourceRef` (display side) is two `u64` words: placement = system (10 bits),
  measure (20), staff (10), part (8); identity = kind (2), voice (2), chord
  (14), note (10), grace index (10), before (1) and an index (11) into a
  page-local, de-duplicated table of source ranges. Every `DisplayItem`
  inherits the placement from `DisplayList::push` and optionally one note
  identity set by `layout::place_chord`, `place_event` and the lyric pass.
  The string id is derived **only** by `SourceRef::xml_id` when a backend
  serialises: exactly `stable_note_id` / `stable_grace_note_id` from
  `scoretk_core::model::stable_ids` (with the additive `-o/-e` suffix when
  the source is textual). No new Cargo dependency.

`crates/scoretk/tests/engrave_identity.rs` reads three corpus files, engraves
all their pages and checks that every `ItemKind::Notehead` id is a `<note id>`
of `write_playback`'s MusicXML and that every timemap attack has a notehead.
Unit tests cover the packing/unpacking and the GABC-style source suffix.

After rebasing onto the page-2 fixes of §§28–31, the same test file also
pins the identities of the new code paths: rests merged by
`plan_rest_merges` and moved by `plan_rest_offsets` keep the surviving note
id, and every centred hyphen/melisma line carries the starting syllable's
measure, staff and note id. Two gaps were found and closed: `place_event`
left a skipped rest's identity on the following bar line, and lyrics drawn
after the measure loop inherited the staff's last measure instead of their
own source measure. Geometry is untouched: removing the `<g>` tags from all
116 oracle pages of the rebased tree gives the SVGs of `dev` byte for byte,
and the oracle of §6 stays at 0 failures / 0.1802 within 0.1 sp.

### 32.2 Structured SVG

`scoretk-render-svg` now wraps the unchanged item stream in:

```xml
<g class="system" data-system="i">
  <g class="measure" id="p{part}-m{ordinal}" data-ordinal="n">
    <g class="staff" data-staff="s">
      <g class="note" id="m{m}-s{s}-v{v}-c{c}-n{n}" data-note="…">…</g>
```

Rests use `class="rest"`, lyrics `class="lyric"` (both with the same stable
`id`), and hyphen/melisma lines stay plain items in their staff group.
Groups are opened/closed **around** items in display-list order: no path,
rect, coordinate or painter order changes. When a measure or a note group
reopens (a second staff of a part, a stem after another head, a later lyric
verse), only the first group carries the XML `id`; every group carries
`data-ordinal` / `data-note`. The old item classes (`Note`, `StaffLines`, …)
are unchanged, so the geometric oracle and raster output are unaffected.

Check: for all 728 generated corpus pages (56 files × up to 13 pages),
removing the `<g>` tags leaves the previous SVG **byte for byte**, element
order included; all groups are balanced. Default size growth is **+7.2 %** on
the 56 page-0 files (1 867 200 → 2 002 438 bytes) and **+8.2 %** over all 728
pages (2 871 007 → 3 106 696 bytes); the extra bytes are the group tags and
attributes only. The geometric oracle of §6 was rerun once at the end: 56
files, 0 failures, 0.1802 within 0.1 sp (398/2 209). These figures describe the
current branch's layout; the byte-for-byte element comparison above is the
evidence that the grouping did not change any drawn geometry.

### 32.3 Layout JSON and `getPageWithElement`

`crates/scoretk-engrave/src/layout_data.rs` builds `PageLayout` (plain Rust
structs, `no_std` + `alloc`) from one page's display list and serialises it
to compact JSON with a hand-written formatter:

```json
{"page":0,"unit":"1/1024 staff space","size":[122880,173744],
 "systems":[{"index":0,"bbox":[x,y,w,h]}],
 "measures":[{"ordinal":0,"part":0,"bbox":[x,y,w,h]}],
 "notes":[{"id":"m0-s0-v0-c0-n0","bbox":[x,y,w,h],"page":0,"system":0,"staff":0}]}
```

Boxes are `[x, y, width, height]` in 1/1024 staff space with the SVG
viewBox origin; measure `ordinal` and note `id` are the timemap keys.
`Engraver::page_layout(page)`, `Engraver::page_of_element(id)` (equivalent of
Verovio's `getPageWithElement`) and the facade's `write_layout(score, page)`
/ `page_of_element(score, id)` expose them under the existing `engrave`
feature. CLI: `scoretk in.mscx -o out.json --layout-json [--page N]`.

### 32.4 Resource budget (same method as §20)

`scripts/measure-engrave-memory.sh`, feature-gated `memory-report` build,
release profile, one engraved page, host x86-64. "Peak heap" is dhat's
`t-gmax`; RSS includes the ~10 MB static/libc floor.

| File | Before: peak heap / RSS / total alloc. | After: peak heap / RSS / total alloc. |
| --- | ---: | ---: |
| `v3/moonlight.mscx` | 6.774 MB / 15.63 MB / 14.18 MB | **6.774 MB** / 15.76 MB / 16.09 MB |
| `v4/voiceswitching.mscx` | 0.297 MB / 10.36 MB / 0.72 MB | **0.297 MB** / 10.28 MB / 0.91 MB |
| `v4/testExcludeInvisibleElements.mscx` | 0.375 MB / 10.23 MB / 0.89 MB | **0.375 MB** / 10.41 MB / 0.98 MB |

Peak heap is unchanged to the byte on all three files, so the 16 extra bytes
per `DisplayItem` and the compact atom identities fit inside the existing
peak allocations. Total allocations grow by 1.91 MB on `moonlight` (larger
atom vectors, +1 004 blocks) and RSS moves by at most 0.18 MB, i.e. within
run-to-run noise. The SVG grouping adds no allocation: ids are formatted
into the output string only. The Kobo budget of §20 is therefore not
regressed by this step; no device measurement was made.

## 33. Cantus rendering options (engopt, 2026-11-28)

Goal: replace the options cantus sends to Verovio today
(`~/programmes/musique/cantus/src/worker.coffee:168-194`: `pageWidth`,
`pageHeight`, `scale`, `adjustPageHeight`, `lyricSize`, `condense`,
`condenseFirstPage: false`, `systemMaxPerPage`, `transpose`) with a single
`EngraveOptions` in `scoretk-engrave`, plus relayout at a new width. Defaults
are a no-op: the print oracle of § 6 and every default SVG stay byte-identical.
No wasm wiring in this step (the stable contract of `AGENTS.md` § 5 is kept).

### 33.1 Per-staff size (step 1)

`Staff::user_mag_percent` was already filled by the 3.x/4.x and MEI readers
but ignored by the engraver. `StaffInfo::from_score_with_options` now converts
it to a fixed magnitude — `(isSmall ? smallStaffMag : 1) * userMag`
(`ref-musescore-474` clone `src/engraving/dom/staff.cpp:977-1004`, tag v4.7.4;
`EngravingItem::mag`, `dom/engravingitem.cpp:2911-2918`) — and applies a
runtime `part_mag_percent` override. `Geometry::Glyph`/`Path` carry that mag,
so noteheads, clefs, accidentals, rests and flags scale; `DisplayItem::
scale_staff` also scales stems, ledger lines, bar lines, lyric text and beam
width around the staff's top line, and `staffs::system_geometry` scales staff
heights and inter-staff distances. The shared segment x is never scaled: all
staves of a system still align on one segment grid
(`horizontalspacing.cpp:47-89`). A `mag == 1024` is a no-op, so no byte changes
in the default path and no per-item memory is added.

`read_staff_details` in `scoretk-musicxml-import` now reads MusicXML 4.0
`staff-details/staff-size` (a percentage of the default staff size) into
`user_mag_percent`, before its early return on missing `staff-lines`, which is
how cantus feeds small staves today. Tests: a two-staff score with one staff at
70 % has noteheads 0.7×; an option override changes only that part and leaves
the model untouched; the MusicXML reader maps 70 and 55.5.

### 33.2 Zoom, page pixels and page modes (step 2)

`PageSpec::for_px(width_px, height_px, scale)` generalises `for_screen`: the
pixels per staff space are `screen_staff_px(short side) * scale`, so the same
displayed page holds fewer staff spaces when the user zooms in. `scale` is
`verovio_scale / 40` (1.0 at cantus' 40 % default); the caller passes the
*displayed* pixel size, since cantus computes `pageWidth = innerWidth * 100 /
scale`. With no pixel size, `scale` alone divides the page's fixed dimensions
and multiplies its spatium, keeping the physical print page. `from_score_with_options`
additionally copies the score's title frame and fits frame text to the new
printable width. `EngraveOptions::from_verovio` performs the conversion from
cantus' four option values in one call.

`one_system_per_page` reassigns one page per system after the vertical pass,
the equivalent of `systemMaxPerPage: 1`; `adjust_page_height` shrinks the page
viewBox to `content_height = max(system.y + system.height) + margin_top`,
clamped to the original height. Neither moves a drawn item. Tests cover the
pixel/zoom round trip, one page per system and the shortened page height;
both flags default to `false`, so the print SVG is untouched.

### 33.3 Lyric size (step 3)

`lyric_size` uses Verovio's MEI unit (4.5 by default), mapped onto our 10 pt
lyricist style by `font_size = 10 * lyric_size / 4.5`. It changes only
`PageSpec::lyric_font_size`, hence the Edwin em of lyric glyphs and their
verse baselines; note and staff magnitudes are untouched. A test checks that
9.0 doubles the lyric em while every staff mag stays 1.0.

### 33.4 Hide empty staves (step 4)

`hide_empty_staves` follows MuseScore's style behaviour and cantus'
`condense: "auto"`, with `condenseFirstPage: false`: a staff whose system
contains no note is skipped on later systems, but the first system keeps every
staff. `atoms::staff_has_notes` decides from the compact atoms; the page pass
remaps bar-line groups, brackets, instrument names, skylines and staff offsets
onto the remaining staves (`SystemLayout::layoutSystem`,
`systemlayout.cpp:2477-2582`), and the breaking pass estimates each system's
height from its sounding staves. The option is explicit: scores carrying
`hideEmptyStaves` in their `<Style>` keep the previous rendering by default,
so the compliance corpus stays byte-identical. The test score has two staves
and two systems; the second system keeps one staff instead of two.

### 33.5 Transposition (step 5)

`transpose_semitones` shifts the written pitch and spelling in the atom pass
with the model's own `transpose_tpc` (`model/part.rs:159-181`, port of
`src/engraving/editing/transpose.cpp:718-741`): the diatonic interval is the
closest letter change (seven steps per twelve semitones), the chromatic part
moves the MIDI pitch, and the displayed accidental is derived from the new
tpc. Key signatures move by the same number of fifths
(`transpose.cpp:514-527`). The pivot model is never mutated, and a zero
semitone value takes the exact original path. Test: +2 semitones on a G-major
score moves each note one staff step up and the key to D major while the
untransposed atoms are unchanged.

### 33.6 Relayout and facade/CLI exposure (step 6)

`Engraver::owned(Score, options)` takes the parsed score by value — no clone —
and `relayout(&mut options)` drops the previous atoms/systems before rebuilding
them from the same score. A borrowed-score `Engraver` still has no score field,
so the per-page memory budget of §20 is unchanged. The facade re-exports
`EngraveOptions` and `Engraver` under `engrave` and adds
`write_svg_with_options`, `write_layout_with_options`, `engrave`,
`engrave_page_svg`; the old `write_svg`/`write_layout`/`page_of_element`
signatures are untouched. The CLI exposes `--engrave-scale`, `--page-width-px`,
`--page-height-px`, `--adjust-page-height`, `--one-system-per-page`,
`--lyric-size`, `--hide-empty-staves`, `--transpose-semitones`,
`--part-mag INDEX=PERCENT` and `--relayout-width-px`. No wasm surface changed.

Facade tests check default SVG/layout byte identity with `write_svg`/
`write_layout`, that a relayout of `moonlight.mscx` from 800 to 420 px changes
the SVG and that a second relayout restores it, and that a MusicXML
`staff-size` of 70 reaches the SVG as a 0.7 glyph scale. Debug-build relayout
of `moonlight.mscx` took 14.2 ms; host peak heap/RSS of the default and
relayout CLI paths are recorded in §33.7.

### 33.7 Resource budget and final checks (2026-11-28)

`scripts/measure-engrave-memory.sh --build --out …` before (`d53e70ef`) and
after (`f5312644`) the campaign, release profile, host x86-64, one engraved
page; "heap" is dhat's `t-gmax`, RSS includes the ~10 MB static/libc floor.

| File | Before: peak heap / max RSS | After: peak heap / max RSS |
| --- | ---: | ---: |
| `v3/moonlight.mscx` | 6,774,316 B / 15,928 KB | **6,774,342 B** / 16,308 KB |
| `v4/voiceswitching.mscx` | 296,710 B / 10,312 KB | **296,736 B** / 10,572 KB |
| `v4/testExcludeInvisibleElements.mscx` | 374,953 B / 10,312 KB | **374,979 B** / 10,700 KB |

Peak heap grows by **26 B** on every file (three new CLI option strings kept
alive at exit); RSS moves by 0.26–0.39 MB, within run-to-run noise. The Kobo
budget of §20 is therefore not regressed. The relayout CLI path
(`--page-width-px 800 --relayout-width-px 420` on `moonlight.mscx`) reports a
peak heap of **6,774,241 B** and max RSS **15,752 KB**: one layout at a time,
not two, with 23.7 MB total allocations (two passes) and 0.24 s wall against
0.15 s for a single pass. The debug-build facade relayout measured 14.2 ms.

Final checks: `cargo fmt --all -- --check`, clippy `-D warnings` on all touched
crates, their tests and the targeted facade test file all pass. The engraving
oracle was run once at the end: 56 files, 0 failures, 398/2 346 elements
within 0.1 sp. More directly, all 56 page-0 SVGs of the corpus are
**byte-identical** to the pre-change binary built from `d53e70ef`, which is
the proof that the default output did not move.

## 34. WebAssembly exposure for cantus (engwasm, 2026-11-28)

Goal: step 4 of replacing Verovio in the cantus PWA (Gregorian excluded):
`loadData`/`setOptions`/`getPageCount`/`renderToSVG`/`redoLayout`/
`getPageWithElement` become `engrave`/`relayout`/`pageCount`/`renderPage`/
`pageOfElement`; `g.system` in the SVG is the data wrapper of § 32.2. The
stable contract of `AGENTS.md` § 5 and `docs/agents/wasm.md` § 5 is untouched.

### 34.1 API and handle

`crates/scoretk-wasm/src/engrave.rs` (behind the cargo feature `engrave`)
exports `engrave(bytes, options?) -> Engraving`, a wasm-bindgen class backed by
`scoretk::engrave` → `Engraver::owned`: the parsed score is moved once into the
handle and is never cloned. Methods: `pageCount()`, `renderPage(n)` (SVG
string), `layout(n?)` (JSON of one page, or an array of every page when `n` is
absent), `pageOfElement(id)` (0-based page or `null`), `relayout(options?)`
(rebuild atoms and systems from the owned score) and `free()` (generated by
wasm-bindgen). `relayout()` without argument restores the options of the
initial `engrave` call; a partial options object updates only the supplied
fields. Out-of-range pages raise a JavaScript `Error`.

`EngraveOptions` accepts scoretk names (`scale` as a zoom ratio,
`pageWidthPx`, `pageHeightPx`, `lyricSize`, `adjustPageHeight`,
`oneSystemPerPage`, `hideEmptyStaves`, `transposeSemitones`,
`partSizes: { "partIndex": percent }`) and the Verovio names cantus sends
today (`pageWidth`, `pageHeight`, `scale` in percent, `condense: "auto"`,
`systemMaxPerPage: 1`, `transpose`). When a Verovio name is present,
`EngraveOptions::from_verovio` (§ 33.2) converts the 100 % page units to
displayed pixels and the percentage to our zoom ratio; scoretk names are
applied afterwards. `condenseFirstPage` is not meaningful here: as in § 33.4
the first system always keeps every staff. The facade adds three thin wrappers
for an existing handle — `engrave_page_layout`, `engrave_page_of_element` and
`relayout` — next to the existing `engrave_page_svg`; the previous signatures
are unchanged.

### 34.2 Identities and tests

`crates/scoretk-wasm/tests/node-engraving.mjs` engraves
`v4/voiceswitching.mscx`, `v4/changevisibility.mscx` and `v3/moonlight.mscx`
and checks that **every** `timeline.notes[].xmlId` of the unmodified
`convertWithTimeline` appears as an `id` on some rendered page. It also checks
the SVG groups, the layout JSON, `pageOfElement`, option round trips, and the
classic worker wrapper (`self.scoretk.engrave`) in a stubbed `importScripts`
context. `node-smoke.mjs` is unchanged and passes.

### 34.3 Size and memory: separate optional module

Compiling engraving into the main wasm adds **+465 220 raw (+15.7 %)**,
**+156 846 gzip (+13.6 %)** and **+119 508 brotli (+13.8 %)** over the
2 958 092-byte conversion package (3 423 312 raw, 1 311 345 gzip, 988 903
brotli for the optional module); it also adds `svg` to `formats()` and
breaks the nine-format smoke test. Engraving is therefore **off by default**:
`nix build .#wasm` ships the unchanged main `scoretk_wasm*` files byte for
byte plus a second, prefixed module `esm/scoretk_engrave*`,
`classic/scoretk_engrave*` and the wrapper `classic/scoretk-engrave.js`.
Cantus loads that module only when engraving is enabled; the extra download is
≈ 465 kB raw / ≈ 156 kB gzip. No font binary is shipped: only the generated
subset (308 Leland glyphs in `glyphs.rs`, 528 710 B; 2 × 167 Edwin glyphs and
12 312 edges in `text.rs`, 410 662 B) is compiled in. The full figures and the
recommendation are in `docs/agents/wasm.md` § 2.

Linear memory of the engraving module (Node, `memory.buffer.byteLength`):
**6 488 064 bytes** after both modules are instantiated, and still
**6 488 064 bytes** after `engrave` + `renderPage(0)` on `v3/moonlight.mscx`
(68 pages) and after a `relayout` with new page width, height, zoom and
transposition. One layout at a time keeps the same bracket as conversion alone
(§ 20 and § 33.7): the Kobo/phone budget is not regressed.

Final checks of this step: `cargo fmt --all -- --check`, clippy `-D warnings`
on `scoretk-wasm` (with and without the feature), `scoretk` and
`scoretk-engrave`, `cargo build -p scoretk-wasm --target wasm32-unknown-unknown`,
`nix build .#wasm`, both Node scripts.

## 35. Cantus pagination fix: Verovio page units and auto breaks (2026-11-28)

Cantus' `renderOptions` (`worker.coffee:291-312`) sends Verovio-style values:
`pageWidth = innerWidth * 100 / scale`, `pageHeight`, `scale` in percent,
`adjustPageHeight: true`, `breaks: "auto"`, `systemMaxPerPage: 0` in vertical
mode, and `condense`. The Telemann sonata used by its tests
(`tests/lib.js`, `telemann-sonatas-for-two-recorders.xml`, 32 `<print
new-system>` and 4 `<print new-page>`) was laid out one system at a time.

### 35.1 Reproduction (built wasm, exact cantus options)

| Viewport (zoom 40) | Before: pages | Before: systems/page | Before: measures/system | Verovio 4.5.1: pages | Verovio: systems/page |
| --- | ---: | --- | --- | ---: | --- |
| 500 × 900 | 26 | 2 | 2 | 6 | 5 |
| 1200 × 800 | 37 | 1 | 2–4 | 3 | 4 |

(The SVG emits one `<g class="measure">` per part, so the two-part sonata
counts two groups per displayed measure; Verovio's figures below are per
part.)

### 35.2 Root causes

1. `EngraveOptions::from_verovio` kept the encoded line breaks imported from
   `<print new-system>`/`new-page`. Verovio's default `breaks: "auto"`
   **discards** them and fills each system to the printable width.
   This remains true in `breaks: "auto"` mode (both `line_break` and
   `page_break` are ignored there). In MuseScore's default mode, however,
   `Measure::page_break` now forces a new page after the system that carries
   it (`breaking.rs::assign_pages`/`repaginate`, port of
   `pagelayout.cpp:246,266`): a line break alone never does.
2. `PageSpec::for_px` derives the staff size from `screen_staff_px` (12 px at a
   500 px short side, 19 px at 800 px) and multiplies it by the zoom ratio.
   Verovio's page units give a staff space of 18 units at 100 %, i.e.
   **7.2 px at 40 %**, independent of the screen's short side. Our page held
   about half as many staff spaces in each direction, so tall two-staff
   systems could no longer stack and wide measures were split.
3. `systemMaxPerPage` was reduced to a boolean: `0` was already unlimited,
   but values above 1 were silently treated as unlimited as well.

### 35.3 Fix

`EngraveOptions` gains `page_units` (`Score` by default, `Verovio` from
`from_verovio`), `ignore_encoded_breaks` (true from `from_verovio`, Verovio's
default `auto`) and `max_systems_per_page` (0 = unlimited). `PageSpec::
for_verovio_px` uses 7.2 px per staff space at 40 % zoom; scoretk's e-ink
`for_px` is unchanged. The breaking pass skips encoded breaks when asked and
`limit_systems_per_page` honours limits above 1. The wasm wrapper accepts
`breaks: "auto" | "encoded" | "none"` and any `systemMaxPerPage` value; the
CLI gains `--verovio-units` and `--auto-breaks` for the same layout. All new
fields default to a no-op (§ 33.2): a call without options takes the exact
previous path.

### 35.4 Result and CLI parity

| Viewport (zoom 40) | After: pages | After: systems/page | After: measures/system (per part) |
| --- | ---: | --- | --- |
| 500 × 900 | 7 | 4 | 2 (Verovio: 2) |
| 1200 × 800 | 3 | 3 | 6 (Verovio: 5.75) |

The CLI on the same file with `--page-width-px 1200 --page-height-px 800
--engrave-scale 1 --verovio-units --auto-breaks --adjust-page-height` emits
page 0 with the same `viewBox="0 0 170666 106607"`, 3 systems and 37 measure
groups as the wasm handle with `pageWidth: 3000, pageHeight: 2000, scale: 40`.
`systemMaxPerPage: 1` still gives one system per page in both directions.

### 35.5 Tests and budget

Rust tests cover the option translation (100 % units → displayed pixels,
Verovio zoom, auto breaks, unlimited systems), the Verovio page geometry and
both new breaking modes. `node-engraving.mjs` now engraves
`v3/moonlight.ref.musicxml` with cantus' exact options and asserts at least
two systems and three measures per system on each of the first three pages at
1200 px, plus the horizontal relayout. With `systemMaxPerPage: 1` the hard-coded
page count was replaced by the measured number of systems because auto breaks
can merge encoded systems.

The geometric oracle was run once at the end: 56 files, 0 failures,
398/2 346 elements within 0.1 sp — the same figures as § 33.7. Every default
page-0 SVG of the 56 corpus files is byte-identical to the parent commit, and
so are all pages of `moonlight.mscx` and `voiceswitching.mscx`. Linear memory
of the engraving module (fresh Node instance, `moonlight.mscx`) is
6 422 528 B after engrave + render and after a relayout, against 6 488 064 B
before this fix: no increase. The conversion package is byte-identical
(2 958 092 raw bytes); the optional engraving module grows by 780 raw bytes
(3 424 092, 1 312 098 gzip).

## 36. Lyrics spacing at independent note and text scales (2026-11-28)

The Kobo renderer showed overlapping syllables with `set scale 0.35` (notes)
and `set text 0.7` (text): the last syllable of a word overlapped the first
one of the next word. Reproduction: `paroles.abc` (two 4/4 measures of eight
eighth notes, "Glo-ri-a in ex-cel-sis De-o et in ter-ra pax ho-mi-ni-bus
bo-nae") through `scoretk-engrave-serve`, `open 600 800`, page 0. The note
zoom and the text zoom are independent on purpose: the notes fit more music
per screen while the lyrics stay readable.

### 36.1 Causes

1. **The atom pass measured text with the print spatium.** `atoms.rs`
   converted the 10 pt lyric style into staff spaces with
   `score.engraving.style.spatium_mm` (1.75 mm), while the page pass derives
   its em from `PageSpec::spatium_mm`, i.e. the screen's staff space
   (`screen_staff_px × 0.127 mm`): 0.635 mm at `scale 0.35`. The measured
   lyric em was 1.41 sp where 3.89 sp were drawn, a factor of 2.76; the
   pair distance `(previous_width + width) / 2 + padding`
   (`horizontalspacing.cpp:1216-1266`) therefore reserved a fraction of the
   printed syllables and the shapes overlapped. At `scale 1` the two
   spatiums are 1.75 and 1.778 mm (1.6 %), which hid the defect.
2. **Justification could shrink a spring below its natural width.**
   `breaking.rs::collect_systems` applied `available / stretch_sum` even when
   it was below 1. MuseScore only stretches (`if (force > spring2.preTension)`,
   `horizontalspacing.cpp:1107-1110`) and returns early when the target width
   is not positive (`:1089-1092`). At 1.5 zoom with text 1.0 the single
   measure overflowed the page, the force fell to 0.72 and squeezed the
   lyric gap to 0.2 sp, too short for the 0.4 sp hyphen.

### 36.2 Fix

`atoms::TextMetrics` carries the lyric/harmony/tempo ems of the page;
`TextMetrics::from_page(&PageSpec)` uses `spec.spatium_mm` and
`spec.lyric_font_size`, exactly the values `layout::text_em` draws with.
`Engraver::build` passes it to `atoms::compute_with_metrics`; the public
`compute_with_options` keeps the print path through
`TextMetrics::from_style` (score spatium, style font size), so a default
`Engraver::from_score` measures the same widths as before. `collect_systems`
clamps the spring force at 1024: an overfull system keeps its natural width
and overflows instead of compressing lyric minima.

### 36.3 Test and measurements

`crates/scoretk-engrave/tests/lyrics_spacing.rs` engraves the reproduction
scene at 600 × 800 for (scale, text) = (0.35, 0.7), (1, 1) and (1.5, 1). It
groups the lyric glyphs by the stable note id of their chord, checks that
consecutive syllable ink boxes are in reading order and at least 0.1 sp apart
(`horizontalspacing.cpp:1218`), and that every `Begin`/`Middle` pair carries a
hyphen at least 0.25 sp long strictly between the two boxes. On the
unfixed tree the first pair fails at (0.35, 0.7): "Glo" and "ri" overlap by
2 073 fixed units (−2.02 sp). After the fix the same gap is +9 780 fixed
units (9.55 sp); every pair of the three settings keeps at least 0.76 sp, and
the hyphens are 0.6 sp long inside their pair.

The real `paroles.abc` was rendered through `scoretk-engrave-serve` with the
reported protocol: page 0 draws "Glo-ri-a in ex-cel-sis De-o et in ter-ra
pax" on its first system and "ho-mi-ni-bus bo-nae" on the second, with visible
hyphens and word gaps. The print path keeps the score's own spatium, so its
default geometry is unchanged; the force clamp can only affect a system whose
natural width exceeds the printable width, which MuseScore likewise leaves
overflowing. The 56-file oracle was not re-run for this fix (only the
`scoretk-engrave` tests were required and run).

## 37. Brace height in the raster backend (2026-11-28)

### 37.1 Reproduction

On the Kobo, via `scoretk-engrave-serve`, a choir + organ score showed the
organ's brace tiny and next to the bass staff alone, while the choir's square
bracket was correct. The supplied ABC `%%score [A S] {RH LH}` does not
reproduce: the ABC reader has no `%%score` grouping yet (it produced three
parts and five staves, no bracket at all), so the defect was reproduced on
`tests/corpus/v3/voices.mscx` (Piano, two braced staves, plus a Trombone) with
`open 600 800` / `page 0`: the brace covered only the lower quarter of the
pair, ending at the bass staff.

### 37.2 Root cause

`Geometry::Scaled`'s `sx`/`sy` are computed in `decor::place_brackets` from
`units_to_fixed(...)`, i.e. they scale **fixed-point staff spaces** (1/1024
sp). The SVG backend multiplies the fixed outline by them (correct); the
raster backend multiplied the **raw CFF font units** (upem 1000) by the same
factors, 4.096× too small. `DisplayItem::bbox` made the same mistake, so the
box (used by tests and by the serve content height) also reported a quarter of
the brace. Removing the `± SP/2` margin from the brace is a separate fidelity
fix: `layoutBracketsVertical` (`systemlayout.cpp:2736-2744`) spans the first
staff's top line to the last staff's bottom line, and `tdraw.cpp:1096-1112`
scales the glyph to exactly that height; only the square bracket adds
`bd = 0.5 sp` (`tdraw.cpp:1118`). The bottom also uses the end staff's own
`height()` (small staves), not the default `STAFF_HEIGHT`.

### 37.3 Fix and tests

`scoretk-render-raster` converts each edge with `units_to_fixed` before
`scale`, and `display::DisplayItem::bbox` does the same for `Scaled`.
`decor::tests::a_brace_covers_the_first_to_last_staff_of_its_group` asserts
the box from the group's top line to the last staff's bottom line, at `mag`
1024 and 512; `scoretk-render-raster/tests/brace.rs` rasterises the real
`place_brackets` output at 5, 14 and 28 px per staff space (`set scale` 0.35
to 2) and asserts the ink height covers at least 90 % of the group. Both fail
on the parent commit (brace top at 20108 instead of 9216; first ink row 64 for
a group starting at 10) and pass after. `voices.mscx` was re-rendered through
the serve at scales 1.0, 0.35 and 2.0: the brace spans both piano staves in
each. The square bracket of `barline01.mscx` (three Flutes) is unchanged.

## 38. Title-frame credits at independent note and text scales (2026-11-28)

The private "Minuit chrétien" header drew its composer and lyricist credits on
top of each other: "Strophe 1 : Placide Cappeau", "Adolphe Adam",
"Arrangement : John Rutter" and "Strophes 2 et 3 : …" all crossed on one
line. The reproduction is `Minuit.xml` through `scoretk-engrave-serve` with
`set scale 0.35`, `set text 0.7`, `open 600 800`, `page 0`.

### 38.1 Causes

The MusicXML `<credit>` positions are not the cause. The file holds
`default-y="1511.01"` for **both** the composer and the lyricist (only their
`default-x` differs, `1114.62` right and `85.71` left), and both carry
`valign="bottom"`; honouring those tenths on a page would still put the two
runs on the same baseline. `default-x`/`default-y` are print-page hints and
the pivot model deliberately does not keep them (the engraver derives the
same anchors from `justify`/`valign` and the style, as `boxlayout.cpp` and
`textlayout.cpp` do).

Two layout facts combined instead:

1. **No width check.** `place_credits` drew every credit as one run at its
   style anchor. A right-aligned composer and a left-aligned lyricist can
   share the bottom line only while their combined width fits the printable
   width. In the private score the texts are longer than the page at
   `text 0.7` (and at `1.0`), so the left run overflowed into the right one.
   No wrapping and no collision test existed.
2. **A print-size frame at a user text scale.** `title_frame_height` is
   `vbox_height` (10 sp in the file) plus `frameSystemDistance` (7 sp), both
   fixed in staff spaces, while the drawn em carries `set text`. At
   `text 0.7` the 22 pt title reached 8.55 sp and the 10 pt credits 3.89 sp:
   the title's ink already touched the credit line inside the 10 sp VBox, and
   larger values overlapped it outright.

### 38.2 Fix

The new `crates/scoretk-engrave/src/credits.rs` owns the whole title-frame
layout, used both by the drawing pass (`place_credits`) and by the height
reservation in `Engraver::build`:

- every logical line (separated by `<br/>`/newline) is word-wrapped at
  `printable_width`, falling back to a character break for a single word
  longer than the page;
- `justify` still selects the left margin, page centre or right margin;
- top-aligned credits stack downward from their style anchors, each one after
  the previous block's real height; bottom-aligned credits keep their common
  bottom edge **only if their horizontal ranges do not intersect**. When the
  composer and lyricist would cross, they are stacked on successive lines
  (reverse source order, upward from the frame bottom), like wrapped lines of
  one credit;
- the required frame height is recomputed from the laid-out boxes, so the
  first system moves down instead of receiving the credits. It never shrinks
  below the style's own `vbox_height` + `frameSystemDistance`, so scores whose
  credits already fit keep their previous geometry.

The private page grows from `H = 976` to `H = 1032` pixels at scale 0.35 /
text 0.7: the title stays centred, "Adolphe AdamArrangement : John Rutter"
is right-aligned on its own line, and the two wrapped lyricist lines sit
below it, left-aligned, with no crossing. At `text 2.0` the title wraps into
two centred lines and the credits into five right/left lines, still disjoint.

### 38.3 Test

`crates/scoretk/tests/fixtures/credits_minuit.xml` is a one-part, one-measure
reduction of the private header with the same three credits and their
`justify`/`valign`/`font-size`. `crates/scoretk/tests/credits_layout.rs`
engraves it at (scale, text) = (0.35, 0.7), (1, 1) and (1, 2), splits the text
glyphs of the title frame into one box per drawn line (new baseline or a pen
moving back to the left), requires at least three runs, keeps every box inside
the printable width and asserts every pair disjoint. On the parent commit it
fails at (0.35, 0.7): the title box `(28789, 4096, 94125, 10683)` overlaps the
first credit box `(39799, 10355, 120796, 14096)`; after the fix all three
settings pass.

```sh
nix develop -c cargo test -j 2 -p scoretk-engrave
nix develop -c cargo test -j 2 -p scoretk --test credits_layout --features engrave
```

### 38.4 Minimum clearance between credits on one line (2026-11-28)

Section 38.2 accepted two bottom-aligned credits as soon as their ink boxes
were disjoint, so a composer whose last glyph ended exactly where the
lyricist's first glyph began still shared the line: disjoint is not the same
as legible. `layout_credits` now requires one em of horizontal clearance
(the larger of the two credit font sizes) and stacks the pair like an
overlap when it is not available. The reserved frame height follows from the
same layout, so nothing else changes.

The reduced fixture crosses that boundary at scale 1 / text 0.69: the
composer ink box ends at `x = 31087` and the lyricist box starts at
`x = 31063`, 24 units apart against an em of 529. The parent commit keeps
both runs on the bottom line; the fix stacks them. `credits_layout` now
asserts the em clearance for every pair of runs sharing a page row and adds
that near-fit setting, so it fails on the parent commit (24 < 529) and
passes after. The `H` values at (0.35, 0.7), (1, 1) and (1, 2) are unchanged.

The private header's remaining concatenation is a different defect and is
**not** caused by the layout: `Minuit.xml` holds
`Adolphe AdamArrangement : John Rutter` as a single `<credit-words>`. The
`.mscz` source has `Adolphe Adam<br/>Arrangement : John Rutter<br/>` and
`Strophe 1 : …<br/>Strophes 2 et 3 : …`; MuseScore 4.7.4's MusicXML export
writes the blocks of one `Text` as one fragment with no separator, so the
break is gone before the engraver runs. `scoretk`'s own writer emits one
`<credit-words>` per line and its reader keeps the `\n`: converting the same
`.mscz` through `scoretk` yields the four expected credit lines. The
clearance rule protects genuinely distinct credits (the composer and
lyricist of `layout_elements.ref.musicxml` share a line with a wide gap); it
cannot recreate a break absent from the input.

## 39. Review of the private score: one instrument-name line per voice (2026-11-28)

The choir staves showed "S   A" and "T   B" as single lines in front of the
first staff of each part, instead of the stacked names MuseScore draws. The
input was not two merged parts: in `Minuit.xml`, P13 (Women) and P14 (Men) are
**one staff each** holding two voices, and MuseScore's MusicXML writer puts
the name of each voice on its own line of the part name:

```xml
<score-part id="P13">
  <part-name>S 
A</part-name>
  <part-abbreviation>S
A</part-abbreviation>
</score-part>
```

`read_musicxml` keeps that `\n` in `Part::long_name`/`short_name`, which is
correct; `place_instrument_names` then handed the whole string to one
`place_text_kind` run, and `text_advance` gives an unknown character half an em
(`scoretk-smufl/src/lib.rs:74-78`): the newline became the visible gap of
"S   A". MuseScore instead treats the string as a `RichText` block
(`TextBase::createBlocks`), one line per block.

The oracle is MuseScore 4.7.4 itself, rendered headless on the same file
(`mscore -o page-%n.png -r 300`). Its SVG puts the two name glyphs of P13 at
y 2209.4–2334.9 and 2409.9–2532.8, i.e. **exactly 200 units apart**, for an em
of 200 (12 pt at spatium 1.75 mm = 2.42 sp; one staff space is 82.68 units).
The block is centred on the part, as `longInstrumentAlign`
`Align(RIGHT, VCENTER)` and `layoutInstrumentNames`
(`systemlayout.cpp:2770-2793`, `styledef.cpp:1070`) prescribe; a test render
with `<part-name>S</part-name>` alone puts the single line at the staff
centre, which confirms the single-line offset the engraver already used.

The engraver now splits the name into lines: `decor::name_lines` drops
trailing blanks (invisible, but they would shift a right-aligned line), the
left indent is the widest line (as `instrumentNamesWidth`,
`systemlayout.cpp:2192-2210`, reads the text item's width) instead of the
sum of the lines, and `place_instrument_names` emits one line per block,
right-aligned at the same x and spread symmetrically around the existing
single-line vertical position. All lines share the font-wide cap height `M`
rather than their own tallest glyph (`TextBase::baseLine`,
`dom/textbase.cpp:1903-1906`), so consecutive lines are exactly one em apart.
`StaffInfo::from_score_with_options` also turns `<br/>` into a line break
instead of a space, matching the `.mscx` spelling of the same `RichText`
block; no corpus file carries a multi-line name.

Tests: `decor::tests::a_multi_line_instrument_name_is_one_line_per_voice`
asserts the one-em baseline distance, the right-aligned edge and the widest
line indent; `scoretk/tests/engrave_svg.rs` (fixture reduced from the private
score: P13 with `S \nA`, plus one other part so names are visible) reads the
MusicXML through the facade and asserts that the S and A baselines are more
than two staff spaces apart. Both fail on the parent commit (A and S on the
same baseline, 11521) and pass after. `cargo test -p scoretk-engrave`,
`cargo test -p scoretk --features engrave --test engrave_svg`,
`cargo clippy` and `cargo fmt --check` pass on the two touched crates.

The 56-file geometric oracle was not re-run: it does not extract instrument
names, and no corpus file has a multi-line part name, so no figure of §9–§15
is affected. On the private score through `scoretk-engrave-serve`
(`set scale 0.35`, `set text 0.7`, `open 600 800`, `page 0`) the page count
stays 40 and page 1 now shows "S" over "A" and "T" over "B", each pair
centred on its staff as in the 4.7.4 page. Images: `m-choeur.png` (before),
`m-choeur-after.png`, `m-choeur-ref.png` (4.7.4) in the external scratchpad.

## 40. Independent collision check for dense cantus lyrics (2026-11-28)

Section 36 already ports the page-spec lyric em into horizontal spacing. This
section records an independent reproduction of the same cantus report ("est
char-mant qu'il…" and "Jouez haut-bois résonnez" unreadable) and the
measurements added after that fix landed. It was reproduced with a synthetic
four-staff, two-verse score of eighth notes and long syllables (`/tmp/scoretk-englyr-test/dense-lyrics.musicxml`,
built locally from no score material), rendered in cantus' 600 × 800 Verovio
geometry with `lyricSize` 7 (1.56 × the 4.7.4 default). In that geometry
**65 same-verse syllable overlaps** were counted on page 1 by the new
`scripts/oracle/engrave/lyrics_check.py`, which reuses the oracle's per-system,
per-staff, per-verse syllable reconstruction (`compare.py::lyric_syllables`,
`::lyric_collision_pairs`) and ignores glyph pairs less than 2 sp apart (the
ink of one long word can be split across two note keys by that helper).

§36 keeps the same upstream mechanism; the citations below are the ones the
checker and the test verify (no new switch is introduced):

* `HorizontalSpacing::minHorizontalDistance` walks the **shapes** of two
  neighbouring segments, floors `computePadding` at 0.1 sp and keeps
  same-verse lyrics `NON_KERNING` (`horizontalspacing.cpp:1216-1266,
  1785-1796`). The pitch-dependent `lyricsMinDistance` row of the padding
  table and the note/melisma entry are at `paddingtable.cpp:207-213`.
* `computeLyricsPadding` reserves `lyricsDashMinLength + 2 *
  lyricsDashPad` for a `Begin`/`Middle` syllable when `lyricsDashForce`
  is set, and the melisma equivalent when `lyricsMelismaForce` is set
  (`horizontalspacing.cpp:1583-1601`; `styledef.cpp:78,80,83,89,90,95-96`).
  All these style values are read from the score into `StyleSettings`.
* `Segment::createShape` adds lyrics to the staff's shape even when
  `addToSkyline()` is false (`segment.cpp:2569-2608`), which is why an
  annotation cannot be used as a substitute for the lyric shape.
* The demand belongs to the preceding segment and survives justification as
  `Spring::widthOffset` (`:1073-1111`); `spaceAgainstPreviousSegments`
  (`:343-417`) keeps the largest span at a tick, and `align_staves` /
  `shared_measures` give that width to **every staff** of the system.

`TextMetrics::from_page` (§36.2) supplies the lyric em actually drawn;
`layout::text_em` is the same helper used by `place_lyrics`. The new unit test
`lyric_shapes_use_the_page_spec_font_size` pins that a 7/4.5 `lyricSize`
widens the reserved segment gap and covers the pair distance computed with
the larger em. The font advances are the real Edwin ones already in use;
`LYRIC_SHAPE_SPACING` stays on, `TEXT_WIDTH_SPACING` stays off (§9.23).

| Check (4 staves, 2 verses, eighth notes, `lyricSize` 7) | Pre-§36 tree | dev 66947571 | this branch |
| --- | ---: | ---: | ---: |
| Same-verse overlaps, 600 × 800 Verovio px, page 1 | 65 | 0 | **0** |
| Word gaps < 0.25 sp, page 1 | 0/8 (merged) | 0/56 | 0/56 |
| Default print geometry | 0 | 0 | 0 |
| `copypastesymbollist-lyrics.mscx`, default size | 0 | 0 | 0 (SVG SHA-256 unchanged) |

Dev and this branch produce byte-identical page SVGs on all six rendered
pages of that score: the rebased commits add the checker and a regression
test, not a second spacing implementation. The word-gap column is a
diagnostic only: before §36 the colliding words were merged into 8 ink
clusters, after it the same staff/verse has 56 separated clusters. The
residual tight spacing of the synthetic score's second verse at large
`lyricSize` (ink gaps ≈ 0.2 sp between words while
`LYRIC_WORD_SPACE` reserves 0.6 sp of *advance*) remains reported as debt.

| Geometric oracle, 56 files | dev 66947571 (`oracle-rebase-dev`) | This branch (`oracle-rebase-englyr`) |
| --- | ---: | ---: |
| Files / failures / elements | 56 / 0 / 2 346 | 56 / 0 / 2 346 |
| Within 0.1 sp, both axes | 396/2 346 | 396/2 346 |
| Measure widths within 0.1 sp | 90/394 | 90/394 |
| Files with identical system breaks | 37/56 | 37/56 |
| Files with the oracle page count | 53/56 | 53/56 |
| Pages with identical system breaks | 51/59 | 51/59 |
| Overlapping lyric syllables (reference / ours) | 0 / 0 | 0 / 0 |

Every page-0 SVG of the 56 corpus files and every SVG of the two lyric corpus
files is byte-identical to dev 66947571: with default options the spec's lyric
em equals the style's, so no non-lyric output moves. `cargo test -p
scoretk-engrave` after the rebase: 102 unit tests, the one
`lyrics_spacing.rs` integration test and the doc test pass. Headless before/after PNGs of the synthetic
score are `~/tmp/scoretk/shots/englyr-before.png` and `englyr-after.png` (1400 px).
## 41. Runtime part sizes shared by cantus and the KOReader helper (2026-11-28)

The per-part size has exactly **one** mechanism: `EngraveOptions::part_mag_percent:
Vec<(usize, i32)>` (§ 33.1). Both consumers fill that field and nothing else:

| Consumer | Surface | Field |
| --- | --- | --- |
| cantus (wasm) | `partSizes: { "<index>": percent }` | `EngraveOptions::part_mag_percent` (`crates/scoretk-wasm/src/engrave.rs`, `part_sizes`) |
| liseuse (`scoretk-engrave-serve`) | `set part <index> <percent>`, `set parts reset` | same field (`Document::open_with`) |

### 41.1 Key and semantics

The key is the **0-based position in `Score::parts`**. Verified in the wasm
wrapper: `part_sizes` parses each JS object key as `usize` and the engraver
compares it with `Staff::part.index()`, itself an index into `Score::parts`
(`staffs.rs::from_score_with_options`). Both examples of `docs/agents/wasm.md`
(`{ "1": 70 }` and `{ 0: 70 }`) are therefore 0-based: `1` is the second part.
The listing helper `scoretk_engrave::part_infos(&Score)` (new file
`crates/scoretk-engrave/src/parts.rs`) returns that same index with the part's
long name, else its abbreviation, else `Part <index>`; `RichText` line breaks
(`<br/>` in `.mscx`, `\n` in MusicXML) are collapsed to spaces because the
serve protocol is line-based. It lives in `scoretk-engrave`, not in a
consumer, so the wasm module can expose the same names later.

The value is a percentage of the part's model size (`100` = unchanged,
`mag_fixed` clamps 1–400). The serve protocol accepts 10–300 and treats `100`
as "no override" (the entry is removed, like an absent `partSizes` key); an
unknown part index is accepted and has no effect, exactly as in wasm. Like
`set scale` and `set text`, the sizes in force apply to every `open`, whatever
its path — the first one included, since the reader sends `set parts reset`,
its `set part` lines and only then the `open`; never to the document already
open. Only `set parts reset` clears them (a failed `open` keeps them).

### 41.2 Engine fixes when `set scale` meets a reduced part

`set scale` changes the page's staff space (`PageSpec::spatium_mm`) while a
part keeps its own magnitude. Five places assumed a full-size staff and were
wrong once the two combined; all are no-ops at `mag == 1024`, so the default
output is byte-identical (checked on page 0 of `v3/voices.mscx` and
`v3/lyricsline01.mscx`):

1. **Vertical layout.** `vertical.rs` (`apply_skylines`, `page_gaps`,
   `spread_page`, `distribute_without_spread`, `system_gap`) used the constant
   `STAFF_HEIGHT` to find a staff's bottom line and the unscaled
   `akkoladeDistance`/`staffDistance`. They now use `StaffInfo::height()`
   (`staffHeight × staffMag`) and the new `staffs::staff_gap`: inside a part
   `akkoladeDistance × upper staff mag`, between parts the unscaled
   `staffDistance` (`systemlayout.cpp:2506-2513`); `system_gap` subtracts the
   real height of the upper system's last staff (`:2954-2955`).
2. **Instrument names** (noms de partie). An instrument name is a system
   child whose font size is `style size × largestStaffSpatium /
   defaultSpatium` (`dom/instrumentname.cpp:86-106`,
   `TextFragment::font` in `dom/textbase.cpp:868-873`), i.e. the largest
   `staffMag` of its part. `decor::part_mag` supplies it: the drawn em and the
   indent (`system_left_indent`) follow it, and the name block is centred on
   the part's real last bottom line instead of `STAFF_HEIGHT`. On
   `voices.mscx` with part 0 (Piano) at 50 %, the Piano name glyphs halve
   (974/1002/… fixed units → 485/500/…) and their baseline moves from
   `31410` to `30058`, the Trombone staying at `53024`; the initial bar line
   of a bracketed group uses the same real bottom.
3. **Square-bracket overhang.** `tdraw.cpp:1119` makes `bd = spatium × .5`,
   and a bracket's `spatium()` is its staff's (magnitude-scaled). The
   `SP / 2` constant is now multiplied by the first staff's mag. The piano
   brace was already correct: its height is the group's real staff range
   (§ 37) and its width does not depend on the staff magnitude
   (`Bracket::magx`, span-based).
4. **Lyrics (paroles).** A lyric syllable is a staff item, so its point size
   carries the staff magnitude (`TextFragment::font`, `dom/textbase.cpp:
   859-925`) and its shape width does too. The atom pass measured every
   kicker with the page em, so a 50 % part reserved full-size syllables on
   the shared segment grid. `TextMetrics::with_lyric_mag` scales only
   `lyric_em` per staff (`compute_with_metrics`); `align_staves` then takes
   the widest staff's demand as before. Harmony and tempo widths are left at
   the page em because they are system objects.
5. **Credits** (crédits, § 36–39) need no change: the title frame and its
   texts are page-level, independent of any part, and § 38's wrapping,
   em clearance and frame height therefore hold whatever the part sizes are.

Known limit, unchanged: horizontal distances *inside* one staff (a second
interval between noteheads, a lyric dash length) are not scaled, because the
display list only knows the segment x it shares with the other staves. The
staff pitch, notehead outlines, stems, beams, ledgers, lyrics and vertical
distances are scaled.

### 41.3 Tests

`crates/scoretk-engrave-serve/tests/serve.rs`:

- `parts_lists_the_part_names_with_the_part_sizes_index`: `ok 2` then
  `0\tPiano`, `1\tTrombone` on `v3/voices.mscx`, and `err no document open`
  without an `open`;
- `a_part_size_at_fifty_halves_only_that_parts_staff_pitch`: page-0 staff
  pitches measured from the raster (staff-line rows grouped into five-line
  staves) — both Piano staves halve, the Trombone is unchanged; `set part 0
  100` and `set parts reset` restore the plain page;
- `a_part_size_set_before_the_first_open_applies_to_it_and_later_opens`: a
  `set part 0 50` sent before any `open` already halves the Piano in the first
  `open` of `v3/voices.mscx`, still halves part 0 of
  `v3/lyricsline01.mscx` after a change of file, and `set parts reset` alone
  restores the model size;
- `invalid_part_settings_are_rejected_without_changing_the_size`
  (`9`, `301`, a non-index, a non-number, a third field, bare `set parts`).

`crates/scoretk-engrave`: `parts::tests` (long name → abbreviation →
`Part <index>`, multi-line names), `decor::tests::
a_reduced_part_gets_a_smaller_name_centred_on_its_staves` (half em and part
centre), `atoms::tests::a_reduced_part_reserves_its_lyrics_at_its_own_size`
(half-width measurement, identical through `user_mag_percent` and
`part_mag_percent`), and the existing vertical/skyline tests. Commands:

```sh
nix develop -c cargo test -p scoretk-engrave
nix develop -c cargo test -p scoretk-engrave-serve
```

## 42. Verovio `lyricSize` in staff spaces (lyrsize, 2026-11-28)

Cantus passes the same `lyricSize` (4.5 by default) to both engines. Verovio's
option is documented as "The lyrics size in MEI units"
(`src/options.cpp:1382-1384`, default 4.5, range 2–8), and its `unit` option as
"The MEI unit (1⁄2 of the distance between the staff lines)"
(`src/options.cpp:1375-1378`; `DEFAULT_UNIT` 9 × `DEFINITION_FACTOR` 10 =
90 internal units, staff space = 2 × 90 = 180 units; Verovio 4.5.1 sources:
<https://github.com/rism-digital/verovio/tree/version-4.5.1>). The font size is
`m_drawingLyricFontSize = m_options->m_unit.GetValue() *
m_options->m_lyricSize.GetValue()` (`src/doc.cpp:2213`), and
`Doc::GetDrawingLyricFont(staffSize)` multiplies it by `staffSize / 100`
(`src/doc.cpp:1952-1955`) just as `GetDrawingUnit` does (`:1849-1852`): the
lyric font em is therefore **`lyricSize / 2` staff spaces at every staff size,
zoom and spatium** (2.25 sp at the 4.5 default).

Section 33.3 mapped 4.5 onto our 10 pt MuseScore style by
`10 * lyric_size / 4.5`. That is not the Verovio ratio: on a Verovio-sized
page (`for_verovio_px`, 7.2 px/sp, screen pitch 0.127 mm/px) our 10 pt style
gives an em of 3.86 sp, 71 % larger than Verovio's 2.25 sp. The fix is
additive and confined to the Verovio path: `EngraveOptions::from_verovio`
records the explicit MEI value in `lyric_size_mei`, and `PageSpec`
stores `lyric_em_override = 512 * lyricSize` fixed units (1/1024 sp).
`lyric_em(spec)` uses it for glyphs, baselines, dashes and atom widths;
with no option the 10 pt style and every default SVG are unchanged.
The legacy `--lyric-size` path still scales 10 pt by `lyric_size / 4.5`;
`--verovio-lyric-size` selects the MEI-unit path.

Measurement: identical options (pageWidth 3000 × 2000 100 % units, `scale` 40,
`lyricSize` 4.5, `breaks: auto`, displayed 1200 × 800 px) through the Verovio
4.5.1 Node toolkit and our CLI (`--page-width-px 1200 --page-height-px 800
--verovio-units --engrave-scale 1`), headless Inkscape rasterisation, staff
space from the staff lines, ink bbox of the first "Gloria" at a 160/255
threshold. Same input: one staff with eight syllables, and three staves at
100/70/130 % (`<staff-details><staff-size>`).

| Single staff, scale 40, `lyricSize` 4.5 | Verovio | scoretk before | scoretk after |
| --- | ---: | ---: | ---: |
| Font size / staff space | **2.250** | 3.86 | **2.250** |
| "Gloria" ink height / staff space | 1.79 | 2.90 | 1.66 |
| "Gloria" ink width / staff space | 5.79 | 8.83 | 6.35 |

The font-size ratio now matches exactly (0 % difference, well inside 2 % and
linear in `lyricSize`: 9.0 gives 4.5 sp). Ink boxes keep a residual difference
because Verovio renders lyrics as Times text while we draw Edwin outlines:
height is 7 % smaller and width 10 % larger after the fix, against +62 % / +25 %
before. SVG outline boxes (which avoid raster rounding) give 6.41 sp wide ×
1.69 sp high after the fix.

Staff sizes: Verovio emits lyric `font-size` 405 / 283.5 / 526.5 SVG units
against staff spaces 180 / 126 / 234 for 100 / 70 / 130 % — the same 2.25
ratio, and its "Gloria" ink is 5.79 sp wide on all three. Our em scales with
the staff magnitude too (ink height 1.69 sp for all three), but the glyph
*advances* stay on the shared segment grid (`DisplayItem::scale_staff` scales
`y` and `size`, not `x`, §33.1): the ink width is 6.41 / 8.68 / 5.19 sp
respectively. That width difference at part sizes ≠ 100 % is known and
unchanged by this fix; matching it would require scaling syllable x positions
around each staff's origin, which would break the shared tick alignment.

Default output is byte-identical: the pre-fix and post-fix SVGs made with
`--lyric-size 4.5` (no MEI override) compare equal, and a CLI test pins that
identity. Tests: 103 `scoretk-engrave` unit tests plus its integration/doc
test, and 28 `scoretk-cli` tests. Headless side-by-side PNGs (Verovio / before
/ after) are `~/tmp/scoretk/shots/lyric-size-single-verovio-before-after.png`
and `~/tmp/scoretk/shots/lyric-size-multistaff-verovio-before-after.png`.

## 43. Verovio lyric size through the cantus wasm path (2026-11-28)

A report of oversized, touching syllables in cantus (Rutter, 14 staves, zoom
35 %, text size 110 % → `lyricSize` 4.95, automatic layout, empty staves
hidden) was measured through the real consumer instead of the CLI. The exact
`renderOptions`/`loadMovement` object of `worker.coffee` was sent to the built
`esm/scoretk_engrave.js` of `nix build .#wasm`: 1900 × 1060 px, `pageWidth`
5429 and `pageHeight` 3029 (100 % units), `scale` 35, `lyricSize` 4.95,
`adjustPageHeight`, `condense` and `partSizes`. The fixture
`crates/scoretk-wasm/tests/fixtures/dense-14.musicxml` is synthetic: 14 staves,
SATB on two staves with two voices and two verses of eighth notes, no score
material. `scripts/oracle/engrave/lyrics_check.py` finds 0 same-verse overlaps
on all three pages; the em read from the SVG's verse baselines is 2.474 sp,
against Verovio 4.5.1's `font-size` 445 / staff space 180 = 2.472 sp on the
same input (0.1 % difference). The §36 and §42 fixes therefore do reach the
initial wasm layout.

The defect is on the **option-update path**. `engrave_options` wrote
`options.lyric_size` when JS sent `lyricSize`, but left `lyric_size_mei`
untouched when an option object did not carry a Verovio name. Since
`PageSpec::from_score_with_options` only derives `lyric_em_override` from
`lyric_size_mei`, a partial `relayout({lyricSize})` — which the worker API
allows (`EngraveOptions` fields are all optional) — kept the em of the first
layout. Starting at `lyricSize` 7 and updating to 4.95 drew a 3.500 sp em
(41.4 % too large) while the atoms and every page kept that stale size.
`set_lyric_size` now updates both fields; the value is declared in Verovio MEI
units in the TypeScript contract, so both the initial and the partial paths
derive the same em. After the fix the same update draws 2.474 sp, i.e. 0.04 %
from Verovio's 2.475 sp.

`crates/scoretk-wasm/tests/node-lyrics-cantus.mjs` engraves the fixture with
the exact cantus options, applies the horizontal-mode relayout and two partial
`lyricSize` updates, asserts that the SVG em follows `lyricSize / 2` within 2 %
at 4.95, 7 and 4.5, and checks all rendered pages with `lyrics_check.py`
(0 same-verse overlaps, 0 word gaps below 0.25 sp). It fails before the fix at
the first partial update (2.474 sp instead of 3.500 sp, 29.3 % off) and passes
after. A unit test pins `set_lyric_size` itself. Only `scoretk-wasm` was
tested (`cargo test -p scoretk-wasm --features engrave`, `cargo fmt`); no
workspace or e2e run. Headless PNGs of the cantus path before and after the
partial update are `~/tmp/scoretk/shots/lyrcantus-before.png` and
`lyrcantus-after.png` (1900 × 1060 px).

## 44. Secondary beams on the notehead side (2026-11-28)

A cantus report on `~/tmp/scoretk/shots/beam-side.ly` showed the 16th-level
beam outside the primary one: above it with up stems, below it with down
stems, with the stems lengthened past the primary beam to reach it.
`BeamLayout::createBeamSegment` keeps level 0 on the stem tips and offsets
higher levels *toward the noteheads* by `beamDist * level`
(`beamlayout.cpp:1218-1248`: `upValue = up ? -1 : 1` followed by
`startY -= verticalOffset * grow`). Page y grows downward in both engines, so
the offset is `+level * beamDist` for up stems and `-` for down stems;
`plan_beams` had the sign reversed. For level > 0 with `frenchStyleBeams`
off, `computeStemLengthAdjustmentSteps` returns 0 (`:1262-1307`), so a stem
stops on the primary beam: the old code overwrote it at every level.

`crates/scoretk-engrave/tests/beamside.rs` builds explicit up/down beam
groups (mixed eighths/sixteenths, all sixteenths, dotted eighth + sixteenths)
and checks that every level-1 slab lies between the primary beam and the
noteheads and that every stem ends on the primary beam. The five tests fail
on the parent commit (e.g. `primary 9728 < 16th 8960 < noteheads 13313`, the
reverse of the required order) and pass after the fix; the crate's 107 unit,
one `lyrics_spacing` integration and one doc test still pass. `cargo fmt -p
scoretk-engrave -- --check` passes; no workspace or e2e run.

`scripts/oracle/engrave` extracts noteheads, stems and bar lines but **not**
beams, so it yields no beam figure. A direct geometric check of the same SVG
repro (wasm `engrave(bytes, { from: 'ly', pageWidth: 2100, pageHeight: 800,
scale: 100 })`, page 0) counts secondary beams between the primary beam and
the noteheads: **0/7 before, 7/7 after**. Headless PNGs rendered from the
pre-fix and rebuilt wasm packages are `~/tmp/scoretk/shots/beamside-before.png`
and `beamside-after.png` (1600 × 610 px); `nix build .#wasm` succeeds.

## 45. Beamlets on isolated sixteenths (2026-11-28)

In bar 3 of `~/tmp/scoretk/shots/beam-side.ly`
(`e8. e16 e8 e8 c8. d16 e4`) each sixteenth after a dotted eighth showed
only the primary beam: the level-1 *beamlet* was missing. The loss is in the
engraver, not in the LilyPond import. Re-reading that file through the CLI
and exporting it back to MusicXML preserves both the dots and the upstream
hook labels: `<type>eighth</type><dot/>` followed by `<type>16th</type>` with
`<beam number="1">end</beam>` and `<beam number="2">backward hook</beam>`
(twice, once per dotted eighth). Feeding equivalent hand-written MusicXML
showed the same defect: `e8 e16 e8` drew its primary beam only, and the
two-note groups `e8. e16` / `e16 e8.` with explicit `<Beam>` begin/end drew
**no beam at all**, because `beam_groups` dropped the `End` chord.

`plan_beams` kept only maximal runs of chords carrying a beam level and
discarded runs of one chord. Upstream `BeamLayout::createBeamSegments`
(`beamlayout.cpp:947-1057`) turns such a run into a beamlet via
`createBeamletSegment` (`:1316-1325`): a slab of `beamMinLen` = 1.1 sp
(`styledef.cpp:258`, 1126 fixed units at 1024/sp) starting at the stem and
following the beam slope. Its side comes from `calcIsBeamletBefore`
(`:1059-1145`): first chord → forward, last chord → backward, a following
beam break or a neighbour with fewer strokes → that neighbour, otherwise a
subdivision test on the next chord's tick. We port the level breaks of
`Beam::calcBeamBreaks` (`beam.cpp:186-231` in the 4.7.4 sources; the local
`ref-musescore-474` snapshot has no `src/engraving/dom/`), and
add `tick`/`ticks` to `Atom` for the subdivision test. The hook uses the
same notehead-side offset as other level-1 beams (§44), so it stays inside
the primary beam. Following `createBeams` (`:753-770`), an `End` chord now
joins the open group before it is laid out.

`crates/scoretk-engrave/tests/beamlet.rs` pins dotted-8th + 16th (backward),
16th + dotted-8th (forward), 8th + 16th + 8th (forward, the upstream
subdivision default) and the third bar of `beam-side.ly`, for up and down
stems and for both automatic (LilyPond-like) and explicit (MusicXML-like)
beam modes. It checks one hook per case, length 1126 ± 1, the touching stem
end, and placement between primary beam and noteheads. All seven tests fail
on the parent commit (`0` hooks, or no primary beam for two-note explicit
groups) and pass after the port; the 107 `scoretk-engrave` unit tests, five
`beamside` tests, one `lyrics_spacing` test and the doc test still pass.
`cargo fmt -p scoretk-engrave -- --check` passes; no workspace or e2e run.

Geometric check on `beam-side.ly` (CLI, page 0, 1600 × 610 px): the SVG has
**13 slabs / 0 beamlets before, 15 slabs / 2 beamlets after**, each hook
1126 units long and ending on the sixteenth's stem. For the MusicXML
fixtures the before/after counts are 0/1 per two-note group and 0/1 for
`e8 e16 e8`, with the hook on the expected side. Headless PNGs are
`~/tmp/scoretk/shots/hook16-before.png` and `hook16-after.png` (1600 × 610
px); the cost is one extra beam slab per isolated sixteenth, with no new
allocation beyond the existing per-page display list.

## 14. Page overlap for the reader (2026-11-29)

`EngraveOptions::overlap` (default 0) repeats systems on consecutive pages so
a turn on the Kobo shows familiar material at the top of the new page. The
canonical `SystemPlan` still carries one `page`: the drawn pages are now
`breaking::PageRange`s — a range of system indices with one y per drawn
system — built **after** the normal breaking, skyline, spread and repagination
passes. Page k+1 starts with the last `min(n, s_k - 1)` systems of page k,
redrawn from the top border; following systems are added while they fit under
the same bottom-margin rule as `repaginate`. A one-system page repeats
nothing, so the cursor advances and no trailing page of pure repeats is
emitted. Credits and instrument names stay on page 0, and `page_count`
reflects the new pagination. `n = 0` keeps the canonical ranges and the exact
same bytes as before.

`scoretk-engrave-serve` exposes this as `set overlap <n>` (0..=8, integers
only); like `set scale`/`set text`, a rejected value is an `err` reply that
leaves the setting unchanged, and the accepted value applies to subsequent
`open` calls only. `Document::open_with` forwards it through
`EngraveOptions::overlap`.

With `hide-empty` also on, the repeated system may be condensed to one staff
while its lyrics hang far below it (`SystemPlan::min_bottom`). Packing the
next system at `minSystemDistance` from the staff alone drew those lyrics
over the next staff. `breaking::drawn_system_gap` now floors every gap on an
overlap page by the ink rule of `SystemLayout::minDistance`: the upper
system's `min_bottom` + the lower system's `min_top` + `minVerticalDistance`
(the exact skyline extents when the inks overlap horizontally, never less).
The canonical gap is kept when larger. Test:
`crates/scoretk-engrave/tests/overlap_hide_empty_lyrics.rs`.

## 46. Repeat marks in the engraver (engrave-jumps, 2026-12-04)

`Measure::repeat_marks` was exported but never drawn: a score with a segno,
`Fine` or `D.S. al Fine` showed nothing above the staff. The atom pass now
copies the top visible staff's markers and jumps into `RepeatMarkAtom`s
(`Marker::symbolString()`, `dom/marker.cpp:245-265`), and the page pass draws
them once per system, after notation and lyrics:

- **symbol markers** (segno, coda) use the SMuFL `segno`, `segnoSerpent1`,
  `coda` and `codaSquare` outlines at `repeatLeft/RightMusicalSymbolSize`
  18 pt, centred on the measure start/end;
- **text markers and jumps** (`Fine`, `To Coda`, `D.S. al Fine`…) are Edwin
  at `repeatLeft/RightFontSize` 10 pt with the 4.7.4 alignments
  (`repeatLeftAlign` left, `repeatRightAlign` right) and
  `markerPosAbove`/`jumpPosAbove` = 2 sp above the staff;
- both use the existing skyline/autoplace rule: a mark is pushed away from
  the staff's north (or south) outline before the final skyline is built, so
  it also pushes the next staff or system.

The generated SMuFL subset gained the five marker glyphs through
`scripts/gen-smufl-subset.py` (313 glyphs, never hand-edited). SVG items use
`class="Marker"` and `class="Jump"`; a corpus `repeat11.mscx` render now
contains 8 `Marker` and 10 `Jump` paths, and the LilyPond segno case
`tmp/engrave-jumps-segno.ly` 5 `Marker` and 10 `Jump` paths for one segno,
one `Fine` and one `D.S. al Fine`. A unit test pins double bar lines (two
thin strokes) against the final bar line (thin + thick); no bar-line change
was needed. New tests: `crates/scoretk-engrave/tests/repeat_marks.rs`.

The LilyPond reader appends one `RepeatMark` per voice carrying the repeat:
on `R-P-Morandi-Courons-à-la-fête.ly` (two staves, four voices) the same
segno and `Fine` appear four times in their measure, and the jump four times.
The atom pass now keeps the first occurrence of each visual mark, so page 0
shows one segno plus the single `Fine` run and page 1 the single
`D.S. al Fine` run instead of four copies. The jump is on page 1 because the
default CLI page is 0; `--page 1` is needed to see it.

## 47. Mid-measure bar lines and repeat-text autoplace (engrave-jumps, 2026-12-04)

The LilyPond reader keeps `\bar "||"` inside a measure as a
`SegmentType::BarLine` (`Measure` segment, `SegmentItem::BarLine`). The
engraver only drew `Measure::end_bar_line`, so the double bar lines at
measures 9 and 17 of `R-P-Morandi-Courons-à-la-fête.ly` were missing (the
file also has a mid-measure `light-heavy` at measure 25).

The atom pass now records each BarLine segment as `(segment, BarCode)` in
`MeasureAtom::mid_bars` and reserves `barNoteDistance` before the following
chord, the padding of `ElementType::BAR_LINE` to `ElementType::NOTE`
(`rendering/paddingtable.cpp`). The page pass draws it at the justified
segment x with the same group span as an end bar line
(`MeasureLayout::barLinesSetSpan`, `rendering/score/measurelayout.cpp:
1552-1583`; `TDraw::draw(const BarLine*)`, `rendering/score/tdraw.cpp:
706-900`). A unit test pins the two thin strokes of a mid-measure double bar
and their `barlineSeparation`.

Repeat text used `SkylineLine::max_at` for both sides. That returns the
**lowest** edge, which is right for lyrics placed below a staff but wrong
above: a tall up stem or rest starts near the staff and reaches above the
default 2 sp marker position, so its bottom edge hid its top. The new
`SkylineLine::min_at` returns the highest top edge; `place_repeat_marks` uses
it for north skylines (`Autoplace::autoplaceMeasureElement`,
`rendering/score/autoplace.cpp:128-200`; `Skyline::minDistance`,
`infrastructure/skyline.cpp:198-206`). A test with a top-line note and an up
stem fails on the old `max_at` (`Fine` bottom 7198 > stem top 6656) and
passes after the fix. On Morandi page 0 the `Fine` of measure 17 no longer
touches the upper-voice rest; measures 9 and 17 each show their mid-measure
double bar (42 BarLine rects on page 0 instead of 38).

## 48. Note-bar clearance on multi-staff systems and lyric-sized markers (engrave-flags-text, 2026-12-05)

1. **Note-bar gap.** `align_staves` now preserves every staff's segment span
   (not only lyric-offset ones), so a note pushed right by cross-staff
   alignment carries the following bar segment with it; `noteBarDistance`
   (1.5 sp, distinct from `barNoteDistance` 1.25 sp) is added to the style and
   used for `(Note, BarLine)` padding and the last-chord reserve. On Morandi
   page 0 the smallest bar-note gap goes from 773 to 2015 fixed units
   (threshold 1536) across the tested page widths.
2. **Markers/Jumps.** `place_repeat_marks` now uses `lyric_em(spec)` for the
   text and scales the segno/coda symbol by the same factor, so `Fine`,
   `D.S. al Fine` and segno/coda follow `lyric_size_mei`. Tempo, titles and
   credits keep their own style sizes (no Verovio mapping for those).

## Lyric horizontal spacing (fix)

Lyric syllables are spaced by `lyric_pair_distance` in `atoms.rs`
(`horizontalspacing.cpp:1216-1266`, `computeLyricsPadding` `:1583-1601`,
`lyricslayout.cpp`): the syllable shape is measured with the page's `lyric_em`
(including `lyric_em_override`) through `text_ink_bounds`, and
`place_text_kind` centres lyrics on their ink bbox. The distance is measured
between the **drawn event x** of the two notes (a voice collision offset moves
a syllable away from its segment base); the shortfall shifts the segment base,
the events of that segment and everything after them by the same amount. The
maximum over the verses of one segment is applied once, so a segment's natural
width is `max(note shapes, lyric demand)` — one width, shared by the atom, the
breaking budget and the drawn grid. Using the segment base alone left syllables
and hyphens touching even though the measure width looked correct.
`lyrics_audit::collisions` lists every default pair (text, measure, gap in sp)
and a two-voice regression test in `lyric_collision.rs` pins it. The earlier
`min_extra`/`segment_offsets` copies
counted that demand twice: systems stopped at ~72 % of the printable width
and packed 2–3 measures instead of 4–5. Both fields are gone; justification
stretches the whole (single) segment width and never shrinks it (force ≥ 1),
which keeps the collision fix and fills the right margin. Morandi page 0:
size 6 systems m0–3, m4–7, m8–12, final bars x 113468/113467/113495 for a
right margin of 113629 (fixed units); size 4.5: m0–4, m5–9, m10–14, bars
113508/113485/113525. `lyrics_audit::collisions` reports 0 pairs at both
sizes, and New tests in `lyric_collision.rs` pin the right margin, the measure
count and the two-voice case.

## 49. LilyPond `\set stanza` labels vs lyric verses (lyrics-gap, 2026-12-05)

`LaMouetteGrise_EtBerceDansLaBrise.ly` puts four `\set stanza` labels **in one
`\addlyrics` block**. LilyPond prints them in front of successive words of the
*same* lyric line (`lily/stanza-number-engraver.cc:59-66`: the property only
changes the number); a new verse is another `Lyrics` context
(`ly/lyrics-tkit.ly:26-68`, one `\new Lyrics` per stanza). Our reader instead
took the **last** label (`"4."`) as the block's `Lyrics::verse`, so the sole
line was placed at `verse = 3`: `LyricsLayout::setDefaultPositions`
(`lyricslayout.cpp:602-613`) adds `3 * lyricsLineHeight * lineSpacing` ≈ 5.5 sp,
on top of the ≈ 4.4–5.4 sp baseline given by `lyricsPosBelow` 3 sp
(`styledef.cpp:75`) and the low-note skyline clearance
(`lyricslayout.cpp:616-702`).

| Page 0, system 0 | Staff bottom → lyric baseline | Lowest note → baseline | Lyric ink → next staff |
| --- | ---: | ---: | ---: |
| LilyPond 2.23.9 PDF reference (5 pt spatium) | 4.74 sp | — | — |
| scoretk before, A4 | 9.88 sp | 6.90 sp | 4.44 sp |
| scoretk after, A4 | 5.43 sp | 2.46 sp | 10.45 sp |
| scoretk before, 1072×1448 px | 7.72 sp | 5.25 sp | 5.59 sp |
| scoretk after, 1072×1448 px | 4.48 sp | 2.00 sp | 10.20 sp |

On the small page the smallest ink-to-next-system gap over both engraved
pages is 4.63 sp after the fix. `R-P-Morandi-Courons-à-la-fête.ly` uses one
`\new Lyrics` per verse: its page-0 SVG is byte-identical before and after
(SHA-256 `b2117d08…`). The reader now keeps the first stanza label of a block
as its verse number (our writer emits one label per `\new Lyrics`) and keeps
later labels only as text; `tests/lyrics_gap.rs` pins the 3–7 sp baseline for
a low melody, and `read_lilypond.rs` pins the verse and the four labels.

## 50. Chord symbols follow `lyricSize` (harmony-text-size, 2026-12-05)

Cantus' "Taille du texte" knob reaches `engrave` as `lyricSize` (Verovio MEI
units, default 4.5). It moved lyrics, dynamics, tempo and repeat marks, but
`Annotation::Harmony` was still drawn at an em derived from `lyric_em / 10 pt
em`: at the default 4.5 that gave 0.58 × the 12 pt `harmonyFontSize` style on
a Verovio-sized page. `PageSpec` keeps the MEI value next to the lyric em so
the symbol can track that knob. The first scaling rule was
`12 pt * lyricSize / 4.5`, linear in `lyricSize` but wrong against the drawn
syllables: on the 1200 × 800 Verovio page it gave a 4740 chord em for a 2304
lyric em at 4.5 (2.06 ×) and 7373 against 3584 at 7. `layout::harmony_em` now
keeps the MuseScore style ratio `harmonyFontSize / lyricsOddFontSize` = 12/10
(`style.rs:133,136`: 10 pt and 12 pt) against the *effective* lyric em:
`lyric_em(spec) * 12 / 10`, i.e. 2765 at 4.5 and 4301 at 7. Without the
option (print / MuseScore) the 12 pt style em is kept byte for byte. The same
em feeds `atoms::TextMetrics::harmony_em`, the skyline (the display-list boxes
carry the drawn size) and collision autoplace.

Because `TEXT_WIDTH_SPACING` is off on the print path, chord symbols need
their own horizontal demand at **every** size: the atom pass reserves each
label's Edwin *ink* box (left-aligned `harmonyAlign`, not the centred-text
half-sum and not the sum of advances, which let 'm' overhang) and shifts the
segment base, its events and annotations by the deficit, as the lyric pass
does. The reserve must be applied **after** a segment has advanced `x`
(clef/key/header widths): applying it at the segment's entry x made the next
label's distance look larger than the drawn one and left `DmEm` / `DmEmAm`
touching on La Mouette. This runs on **all** segments, not only ChordRests: LilyPond's
`ChordNames` grid attaches labels to header/bar-line segments too, and the
reader keeps the printed label in `Harmony::name` when `text` is empty.
The gap between two consecutive labels is `harmonyHarmonyDistance` 0.5 sp
(`styledef.cpp:357-358`), the value of the (Harmony, Harmony) entry of the
padding table (`paddingtable.cpp:184`) and the default of `minHarmonyDistance`
used by Harmony autoplace (`style.cpp:675`, `dom/harmony.cpp:317`,
`tlayout.cpp:2519-2527`). Being a written distance, it is scaled by the same
`lyricSize / 4.5` as the font: 512 fixed units at 4.5, 796 at 7. It is kept
across measure boundaries until a real system break.

Measured on `LaMouetteGrise_EtBerceDansLaBrise.ly` (26 harmony glyphs,
1200 × 800 Verovio page): the first chord-symbol outline now spans 2035 fixed
units at 4.5 and 3165 at 7, down from 3488 and 5426 with the old 12 pt
style-at-spatium em, while the syllable outlines are unchanged. The reduced
SVG test draws the *same* Edwin `C` as a chord and as a syllable: the ink
ratio is 1.1994 at 4.5 (2075/1730 = em 2765/2304) and 1.2002 at 7
(3231/2692 = em 4301/3584). The smallest gap between two chord *labels* on
page 0 is 4381 fixed units at 4.5 (minimum 512) and 5457 at 7 (minimum 796),
against touching/overlapping labels before the spacing fix; on the last
system at 7 the successive two-glyph gaps are 5835, 6109, 77886, 5457 and
19739 fixed units (the smaller symbols leave more room, and page 0 now holds
three systems instead of two). Reduced tests in
`crates/scoretk/tests/engrave_harmony_size.rs` read the *drawn SVG glyph boxes*
of a LilyPond `Dm`/`Em` grid on 32nd notes and check every consecutive pair;
they fail before the fix and pass after. PNG/SVG regenerated at both sizes in
`~/tmp/scoretk/harm-png/` (`rsvg-convert -w 1200 -h 800`).

### 50.1 Generalisation: one text-em rule for every written indication (text-size-all, 2026-12-05)

§ 50 fixed the chord symbol; the same cantus "Taille du texte" knob now moves
**all** engraved text, not only the lyric syllable. `layout::text_font_em(spec,
style_size)` is the single calculation point: with `lyric_size_mei` (or a
page-local `lyric_em_override`) it returns
`lyric_em(spec) * style_size / lyricsOddFontSize`, rounded; without it returns
the point style at the page's spatium (`text_em`), byte for byte. The style
sizes are the 4.7.4 defaults cited in `style.rs`: 10 pt for `lyricsOddFontSize`
(`styledef.cpp:104`), `staffTextFontSize` (`:1311`), `dynamicsFontSize`
(`:1114`), `repeatLeftFontSize` (`:1401`) and the long/short instrument names
(`:1065,1081`); 12 pt for `tempoFontSize` (`:1149`) and the chord-symbol
style (`style.rs:136`); 14 pt for `rehearsalMarkFontSize` (`:1363`); 11 pt for
`voltaFontSize` (`:620`); 8 pt for `measureNumberFontSize` (`:1210`); 18 pt for
the segno/coda musical-symbol size (`:2059,2061`). `harmony_em`, the repeat
text/symbol, dynamics, staff text, tempo (and its reserved width in
`atoms::TextMetrics`), measure numbers and instrument names all call that one
helper: the former `lyric_em_override / default_lyric_em` factors in
`place_repeat_marks`, `place_directions` and `decor.rs` are gone.

Two families were previously absent from the engraver and are now emitted
with the same em: rehearsal marks (`Annotation::RehearsalMark` →
`ItemKind::RehearsalMark`, 14 pt bold centred, `tlayout.cpp:3462`) and volta
labels (`SpannerType::Volta` text → `ItemKind::Volta`, 11 pt left aligned,
`tlayout.cpp:6498`). Both are attached once per system (volta on the top
staff, like a repeat mark); both go through the same skyline/autoplace run as
the other directions, so their boxes and the boxes they push follow the
scaled em. Stanza labels already used the lyric em (10/10); titles,
composers and other page credits still use `credits::frame_text_em` and are
unchanged.

Reduced test `crates/scoretk/tests/engrave_text_size_all.rs` engraves all
these classes on one page (two parts, so the instrument names are visible, a
system break so a measure number is drawn) at `lyricSize` 4.5 and 9. It
asserts that every SVG text outline doubles its ink (ratio 9/4.5 = 2 within
1 %) and that each drawn em equals `lyric_em × style_size / 10` at both sizes;
a companion assertion checks the print path keeps the 8 pt measure number and
10 pt staff text. The test failed before the change on the missing
`RehearsalMark` class (and on the unscaled measure number/tempo ink). The
unit test `layout::tests::every_text_style_keeps_its_ratio_to_the_effective_lyric_em`
pins the nine style ratios and the print path. The former
`lyric_size_scales_only_the_lyric_text` is now
`legacy_lyric_size_scales_only_the_lyric_style`: it exercises the *legacy*
`lyric_size` field (a multiplier of the MuseScore 10 pt style) with no
`lyric_size_mei`, i.e. not the cantus knob; it still holds and its name now
says why the global rule does not apply there.

Real score: `R-P-Morandi-Courons-à-la-fête.ly` (read-only), engraved with
`--verovio-lyric-size 4.5` and `7`, 5429 × 3029 Verovio units at 35 % zoom,
page 0; SVG and PNG kept in `~/tmp/scoretk/txt-png/`
(`rsvg-convert -w 1600`, plus 2× crops of the top 180 px). The tempo figure,
`Fine`, `D.S.`, segno, stanza labels and syllables are all visibly larger at
7; the title and composer stay put. `lyrics_check.py` reports 0 word gaps
below the scaled `lyricsMinDistance` at both sizes (0.25 sp at 4.5 over 175
words, 0.39 sp at 7 over 182). It reports one same-verse lyric overlap at 7
(`dx = -0.22 sp`, boxes `68600..70082` and `69854..71398` fixed units); the
identical overlap, same boxes and same 574 text glyphs are present in the
baseline SVG rendered from `HEAD` with the same options, so it predates this
change. A cross-family bbox check on the same SVGs reports 0 text collisions
at 4.5 and only those two glyphs of the pre-existing lyric pair at 7.

## 51. Lyric width reserve at large text sizes (lyric-width, 2026-12-05)

The same rendering of `LaMouetteGrise_EtBerceDansLaBrise.ly` at `lyricSize 7`
on unmodified `dev` (`d9275780`, SVG SHA-256 `a89d61c1…`) already showed
`3. Tiensbon` and the last word of the first system overflowing the staff:
both defects predate the chord-symbol work.

`breaking::compute_with_atoms` ignores encoded breaks when the caller sets
`breaks: auto`, but the atom pass still cleared `prev_lyrics` (and the harmony
pair state) at each `<print new-system>`: the last syllable of the preceding
measure was never compared with the first of the next, although both were on
the same system. `compute_staff` now receives `ignore_encoded_breaks` and only
resets the pair state at a break that is actually honoured.

A long last syllable also overran the bar line: `paddingtable.cpp:207-211`
fills the Lyrics row and column with `lyricsMinDistance` (0.25 sp,
`styledef.cpp:78`), including (Lyrics, BarLine). The last chord segment now
reserves `SP / 2 + width / 2 + lyricsMinDistance` for a syllable centred on
its notehead (`lyricslayout.cpp`, `place_text_kind`). On page 0 the rightmost
lyric ink moves from 169290 to 168124 fixed units, inside the staff's 168675.
The reduced test `crates/scoretk-engrave/tests/lyric_width_reserve.rs` fails
before the reserve (44881 > 36723) and passes after.

## 52. One combined spacing pass (spacing-pass, 2026-12-05)

Moving the chord reserve to the *final* segment x fixed the chord gaps but
introduced three lyric regressions on La Mouette (`ve-nusdu`, `condui-ra,mon`,
`deton`): the lyric demand was applied first, then the harmony demand shifted
the segment again, leaving `prev_lyrics` stale by the harmony shift. The atom
pass now computes both demands from the same pre-shift x, takes their maximum,
applies **one** shift to the segment base, events, directions and the cursor,
and records both pair states at the final x (`harmony_reserve_deficit`,
`apply_segment_reserve`). This also keeps the noteheads of a segment ordered
and spaced.

`lyricsMinDistance` and the word space are written distances too: they are
scaled by `lyricSize / 4.5` like the glyphs. At 7 the minimum word gap is 398
fixed units (0.39 sp) instead of 256; the `lyrics_check.py` figure on page 0
goes from 1 same-verse overlap and a 0.88 sp median gap to 0 overlaps and a
1.42 sp median gap. The SVG test
`tight_chords_lyrics_and_notes_share_one_reserved_grid` checks chord ink gaps,
syllable ink gaps and notehead order on a reduced LilyPond chord/lyric grid.

### 50.2 Last chord before the bar line (lyric-size-7 audit, 2026-12-05)

The five sizes 3, 4.5, 6, 7 and 9 were re-measured on the two real scores with
a temporary SVG oracle (`tmp/col-measure/measure.py`, removed afterwards):
0 neighbouring-syllable ink overlaps and 0 chord symbols crossing the *closing*
bar line (an internal double bar must not be mistaken for it). The `-0.22 sp`
pair quoted in §50 at 7 is two Edwin glyphs of one syllable (`m2-s0-v0-c0-n0`
of Morandi), ordinary intra-word kerning: it is present identically before and
after the spacing fixes and is not a syllable collision. The remaining defect
was the *last* chord symbol: only consecutive labels reserved a gap, so a
left-aligned `Am` on the final note could cross the bar line once its em grew
(the reduced case fails at 9: ink right 18894 > bar 18074). The last chord/rest
segment now also demands `harmony_width + scaled harmonyHarmonyDistance`,
measured with the same drawn em as the label. Reduced facade tests live in
`crates/scoretk/tests/lyric_width_reserve.rs` (fails on the pre-fix `d9275780`)
and `engrave_harmony_size.rs` (fails before this reserve); both need
`--features engrave` to run. The print-path SVGs stay byte for byte identical
(Morandi SHA-256 `b2117d08…`, Mouette `8881f8f0…`).

## 53. Negative SVG rectangle on a Finale beam (rect-negatif, 2026-12-06)

`scoretk 1grave.musx -o page.svg` (Corelli, music21 corpus) emitted exactly one
invalid `<rect class="Stem" x="95005" y="148073" width="102" height="-240"/>`
in the group `m15-s2-v0-c2-n0` (part 2, staff 2, measure 15, chord 2): a note
on the top staff line inside an eight-note beam whose first and last notes are
on the bottom line. Chromium rejects the negative height. The Finale input is
legitimate: the atoms hold the line sequence `8, 1, 0, 3, 2, 4, 1, 8`, all
eighths with `beam_mode = Begin/Mid`, so the group is genuinely anchored at its
first and last chords.

`plan_beams` (`layout.rs`) derived the beam's y only from those two end chords.
The `flat` rule flattened it when an inner note was more extreme, and the
one-beam-width `flat_offset` was not enough to clear a note seven staff steps
away: the beam centre landed on the inner notehead (`y = 148073`). The level-0
stem override then gave that chord `(note_y - beam_y).max(0) = 0`, and
`place_chord` drew the stem from its SMuFL anchor (`note_y - 240`) *backwards*
to `note_y`, hence `-240`. No `abs()` or clamp is involved in the fix.

The source fix ports `BeamTremoloLayout::offsetBeamToRemoveCollisions`
(`beamtremololayout.cpp:102-212`) and `minStemLength` (`:88-100`): after the
flat-beam offset is applied to the anchors, every inner chord is checked in x
order; the beam is moved away one quarter space at a time until it clears the
stem anchor and the stem reaches 11 quarter spaces (minus the upstream
same-line exception). The flat offset now moves `dictator`/`pointer`
themselves, so slabs and stems share one line. On `1grave.musx` the slab
`M89357,147817 … 148329` becomes `M89357,145001 … 145513` and the offending
stem becomes `y=145257 height=2576`; the whole page still has one negative
rectangle before and none after.

`crates/scoretk-engrave/tests/beam_inner_clearance.rs` reduces the case to a
bass-clef group `G2, A3, G3, G2` with an explicit up beam: it fails on the
parent commit with `height -240` and passes after. The new facade guard
`crates/scoretk/tests/engrave_positive_geometry.rs` renders every page of all
56 `.mscx` corpus files and asserts that every `<rect>` has positive width
and height (0.19 s, 60 pages). `cargo test -p scoretk-engrave`,
`cargo test -p scoretk --features engrave`, clippy `-D warnings` and
`cargo fmt --all -- --check` pass.

## 54. Note placement under ottava clefs (cle-octaviee, 2026-12-06)

The tenor staff of Bach's *Magnificat* (cantus test data, `01- Magnificat.mscz`
and `Magnificat_Bach.xml`) carries a G8vb clef. Its first tenor note in measure
32 is F#3 (MIDI 54). MuseScore 4.7.4 engraves that concert pitch at the **F#4**
position (first space, 7 half-steps below the top line); the pivot stores the
concert pitch, but `atoms.rs::bottom_line_note` used the *written* reference
note G4 for `G8Vb`, so scoretk engraved it at F3 (14 half-steps below the top
line). The clef glyph was correct, the notehead one octave too low.

MuseScore's rule is `relStep = ClefInfo::pitchOffset(clef) - absStep(tpc, pitch)`
(`utils.cpp:705-724`); `pOff` in `clef.cpp:49-80` drops by 7 steps for `G8_VB`
(45 → 38), by 14 for `G15_MB`, and rises by 7 for `G8_VA`. The port adds
`7 * ClefType::octave_change()` to the clef's concert reference in
`bottom_line_note`, which covers G/F 8va/8vb/15ma/15mb. It is a localised fix:
the MusicXML (`<clef-octave-change>-1</clef-octave-change>`), MEI
(`dis="8" dis.place="below"`) and their Verovio renderings were already
correct and are byte-identical before and after.

Reduced tests in `crates/scoretk-engrave/tests/clef_octave.rs` failed first
(G8vb `14, 13, 12, 9` instead of `7, 6, 5, 2` for F#3/G3/A3/D4) and pass after;
F8vb and G8va are covered. On the real score, the F#3 notehead moves from
`y=45939` to `y=43865` (staff top 38715 → 40225 after reflow), i.e. from 14 to
7 half-steps below the top line. `cargo test -p scoretk-engrave`, clippy
`-D warnings` and `cargo fmt --all -- --check` pass.

## 55. Stems detached from noteheads on reduced staves (staff-mag-stems, 2026-12-06)

Cantus can give each part its own `part_mag_percent` while the systems keep a
single horizontal segment grid (§ 41). `DisplayItem::scale_staff` scaled a
staff's outline and y around the staff top line but left every x alone: the
notehead outline shrank around its segment x while its stem, flag, dot,
accidental and ledger line stayed at the full-size offset. On Bach's
*Magnificat* (`01- Magnificat.mscz`, S1/S2/A at 60 %, T at 100 %) the measured
SVG gap between an up stem and its head went from **−51** fixed units (half a
stem width of overlap) at 100 %, to **+215** at 80 % and **+482** at 60 % —
about half a staff space of visible air between head and stem.

`Staff::staffMag` (`staff.cpp:977-1004`) changes the staff's spatium, so
`Chord::layoutStem` (`chordlayout.cpp`) works in that smaller spatium: *all* of
a chord's local offsets must follow the magnitude, not only its outline. The
port keeps the shared segment x untouched and scales only the offsets inside
one staff, with `staff_x(anchor, value, mag) = anchor + (value - anchor) × mag`
in `layout.rs`: the mirrored-second head displacement, the accidental-to-head
distance, dot spacing, the stem side, the ledger attachment, rest dots and
beam ends (including beamlets). Beam and rest geometry is still computed in
unscaled staff spaces, so slant and collision decisions do not change. As in
`scale_staff`, `mag == 1024` is exact and the default output is byte-identical.

The red test `crates/scoretk-engrave/tests/stem_staff_mag.rs` compares each
note's local head offsets at 100/80/60 %, plus beam ends and rest widths; the
headline assertion failed before the fix (`stem: got 1280, expected 767` at
60 %) and passes now. Cantus covers the actual user flow in
`tests/s25-taille-hampes.js`. Headless captures:
`/tmp/cantus-staff-mag/before/staff-mag-{100,80,60}.png` and
`/tmp/cantus-staff-mag/after/staff-mag-{100,80,60}.png`.

## 56. Text advances on reduced staves (lyrics-staff-mag, 2026-12-06)

The same reduced staves then exposed a second half of the same bug: syllables
were drawn letter by letter ("M a g n i f i c a t") while the tenor at 100 %
was normal. `scale_staff` shrank each `Geometry::Text` outline and its y, but
Edwin pen advances had been computed at the unscaled page em and stayed put.

MuseScore scales the whole text: `Staff::spatium` is `style().spatium() *
staffMag` (`src/engraving/dom/staff.cpp:792-799`), and
`TextFragment::calculatedFontSize` multiplies the style size by
`spatiumScaling()` and `mag()` (`src/engraving/dom/textbase.cpp:935-947`);
`spatiumScaling()` is `spatium()/defaultSpatium()` for a lyric, or the part's
largest staff spatium for an instrument name (`:3421-3431`). Text items are
spatium dependent by default (`src/engraving/dom/engravingobject.h:312`),
so a 60 % staff gets 60 % lyrics — including 60 % advances. The Cantus
"Taille du texte" knob is a separate em from `PageSpec` and is untouched.

`place_text_kind` now takes the staff magnitude and uses
`advance_em = staff_len(em, mag)` for the ink bounds, centring and pen
increments, while the item's `size` stays the page em so `scale_staff` scales
the outline exactly once. The magnitude is threaded through lyrics, stanza
labels, hyphen/melisma dashes, staff text, tempo (including the metronome
symbol's pen), harmony, rehearsal marks, voltas, repeat text and the
dynamics/breath glyph offsets. Instrument names already carry their pre-scaled
part magnitude (§ 41.2) and pass 1024.

The red test `crates/scoretk-engrave/tests/lyrics_staff_mag.rs` measured an
unchanged "Magnificat" advance at 60 % (`1057 → 1057`, expected 633); Cantus'
`tests/s26-paroles-taille.js` measured an advance/height ratio ×1.67 on S1
versus the tenor. Both pass after the fix. Headless captures:
`/tmp/cantus-lyrics-mag/before/staff-mag-60.png` and
`/tmp/cantus-lyrics-mag/after/staff-mag-60.png`.
## 57. Number of the multi-measure rest (multirest-chiffre, 2026-12-06)

Cantus reported that the multi-measure rest of `01- Magnificat.mscz`
(cantus test data, 30 silent measures on the five choral staves) was drawn as
a bar with **no number**. All three causes were checked on the generated SVG
of page 0: five wide `<rect class="Rest">` bars were present but no digit
glyph was emitted; `timeSig0..9` are in the embedded Leland subset
(`crates/scoretk-smufl/src/glyphs.rs:374-383`) and were already drawn for the
score's 3/4 signature, so neither a missing font nor a missing glyph is
involved; the bar and its intended number are well inside the page viewBox
and inside the raster height reported by the server, so nothing is clipped.
The cause was the debt recorded in §9.21: the number was never emitted.

Port: `TLayout::layoutMMRest` (`rendering/score/tlayout.cpp:3950-4031`,
number at `:3981-3988`, item origin at `:4022-4028`) fills one SMuFL digit
per decimal character via `timeSigSymIdsFromString`
(`dom/utils.cpp:954-970`). `MMRest::numberPos` / `numberRect` / `yNumberPos`
(`src/engraving/dom/mmrest.cpp:82-98`, tag v4.7.4) put the number run at
`x = (restWidth - numberWidth) / 2` and
`y = -pos().y() + yNumberPos - numberHeight / 2`, i.e. its ink centre is
`mmRestNumberPos` (-0.5 sp by default, `styledef.cpp:527`) above the rest's
middle-line origin; `TDraw::draw(MMRest*)` (`tdraw.cpp:2247-2310`) draws it
before the bar and interrupts the bar when `mmRestNumberMaskHBar` is set
(`styledef.cpp:529`). The engraver now reads the two signed/bool style keys,
emits the digits with the same `timeSig0..9` advance table as a time
signature, and splits the bar only when the number's ink overlaps it.
`StyleSettings::set_number` rejected negative values, so the style reader
gained a signed parser.

Red test first: `layout::tests::mmrest_number_is_drawn_centred_above_the_bar`
failed with 0 digit glyphs, then passed after the port; it pins the digit
names, the centring on the bar and the ink centre's y. A second test pins the
bar split when `mmRestNumberPos` is moved onto the bar; a core test pins the
style defaults and the negative override. On the private score the drawn
geometry matches the 4.7.4 reference: the reference bar spans SVG x
1731.18–2620.36 with digit origins y=2012.33 at spatium 67.09, i.e. 3.52 sp
above the middle line; our number sits 3.52 sp above it and 0.06 sp right of
the bar centre. Changing only `score_style.mss` to `<mmRestNumberPos>-2</…>`
in a throwaway copy moved the digits up by exactly 1.5 sp (y 29155 →
27619 at the same staff top 30653), which checks the style plumbing end to
end. Before/after SVG renders (1000 px, viewed) are
`/tmp/mr-out/before-p0.png` and `after-p0.png`; the MuseScore 4.7.4 reference
is `mscore-p1.png`. With `--part-mag 0=60` the number scales with its staff,
stays inside the page and remains legible, though the pre-existing tempo text
above it is closer (autoplace is not ported). The same check through
`scoretk-engrave-serve` at 600 × 800 gave a visibly numbered page in the
Kobo preview (`before.png` → `after.png`, both viewed); the server reports
height 1017 px for that page, so the number is not cut by the screen buffer.

Remaining debt: `MMRest::shouldShowNumberByDefault`
(`dom/mmrest.cpp:57-73`) suppresses the number on the top staff of a
multi-staff part when `mmRestBetweenStaves` is active (MuseScore draws a
number between the staves instead); the engraver still draws one per staff,
which is correct for this five-part score and for the single-staff corpus.
The `systemlayout.cpp:3286-3291` autoplace of `yNumberPos` against elements
above, old-style multi-measure rests drawn as stacked whole rests rather
than a bar, and the "1" label of a single-measure MMRest are also left for
later work (the atom's `mm_rest_count` is 1 for every ordinary measure, so
that case needs the derived-run flag rather than the count).
## 58. Written text as real SVG text in the embedded Edwin font (po, 2026-12-06)

### 55.1 What was actually rendered

Captured headless in Cantus with the same engraving package before and after
(`paroles.xml`, `accords-taille.xml`, `morandi-courons.ly`):

| Engine | Written text in the SVG | Font actually rasterised |
| --- | --- | --- |
| scoretk, before | one `<path class="Lyrics|Text|Tempo|Harmony|…" transform="translate(x,y)" d="…">` per Edwin glyph, **no `font-family` anywhere** in the SVG | Edwin 0.54 outlines converted to quadratics and then rasterised by the browser as an ordinary path, without font hinting. No browser font fallback was involved |
| Verovio, before and after | `<tspan font-family="Times, serif" font-size="405px">Ky</tspan>` | the attribute is overridden by Cantus' `.scroll-page svg.definition-scale { font-family: "Cantus Serif", … }`, i.e. Liberation Serif 2.1.5 (OFL, metric-compatible with Times) |
| MuseScore 4.7.4 oracle | `<path class="Text|Lyrics|InstrumentName" d="…">` with cubic outlines | Edwin, straight from the OTF, with the rasteriser's hinting |

So scoretk was already drawing the *right glyphs* (the generated Edwin subset
from `fonts/edwin/`, OFL-1.1), but it gave the browser a scaled outline instead
of a font: at reading size the thin strokes and serifs were softer than either
MuseScore's or Verovio's hinted text. The SVG had no `font-family`, so the
question "which font does the browser fall back to" had no answer for scoretk.

### 55.2 Decision

The SVG backend now emits one `<text class="…" font-family="Edwin"
font-size="…" font-weight="400|700" x="…" y="…">c</text>` per display-list
text glyph. The raster backend, the Kobo display list and the geometric oracle
still use the generated outlines; only the web SVG changed. One element per
glyph keeps the exact pen positions of the display list, so no kerning or
ligature changes the spacing the layout reserved.

The em, the x positions and the width of a syllable continue to come from
`scoretk_smufl::text_advance` on the *same* Edwin 0.54 OTF; `font-size` is the
display-list em in SVG units. No layout metric was touched: on the three
captures above the viewBox and every non-text SVG element are byte-identical
before and after; the text paths are replaced by text runs and the SMuFL
metronome note remains a path. At
`lyricSize` 4.5 → 9 the text em and the bbox ink double; `s14` measures
em 2304 → 3456 SVG units from 100 % to 150 %.

Licence: MuseScore 4.7.4's `fonts/edwin/` is Edwin 0.54, Copyright (C) 2021
MuseScore Limited, **SIL OFL 1.1 with reserved font name « Edwin »**, verified
in the vendored `LICENSE.txt`/`README.md`/`FONTLOG.txt`. The wasm package now
ships those unmodified OTFs plus the licence in `fonts/`; a consumer serves
them with `@font-face` (Cantus inlines them as data URIs). No modified font is
distributed, so the reserved name is kept. `NOTICE` and
`docs/licences-tierces.md` already record the OFL data used to generate the
advance table.

### 55.3 Verification

- Red first: `text_items_are_drawn_with_the_embedded_edwin_font` in
  `crates/scoretk-render-svg` failed while text was a path, and Cantus
  `s25-scoretk-font.js` failed with 30 `path.Lyrics` and 0 `<text>`.
- `nix develop -c cargo test --workspace`, `cargo clippy --workspace
  --all-targets -- -D warnings`, `cargo fmt --all -- --check` and `nix flake
  check`: all pass. The SVG witness in `chordnames_sans_lignes.rs` was updated
  for the new text representation; `engrave_harmony_size.rs` and
  `engrave_text_size_all.rs` now measure Edwin text runs with the same bboxes
  the generator exports instead of parsing path coordinates.
- Headless before/after captures (Cantus `index.html`, 3× device scale):
  `/tmp/nix-shell.OAQNvb/nix-shell-853072-714642353/opencode/po-shots/`
  (`before-scoretk-*`, `after-scoretk-*`, plus `before-verovio-*` as reference).

## 59. Tempo metronome symbol and file-driven text styles (marksize, 2026-12-10)

The `<sym>` of a tempo text is drawn with `musicalTextFont`, i.e.
`Leland Text` in a 4.7.4 default score (`styledef.cpp:591`), at the tempo
style's `MUSIC_SYMBOL_SIZE` (`tempoMusicalSymbolSize`, 20 pt by default,
`dom/textbase.cpp:900-902`). The engraver used the notation `Leland` outline
for it, which is about 1.66x taller at the same point size: on Douce nuit the
eighth-note ink went from 4.32 sp to 2.60 sp against 2.51 sp in the MuseScore
PDF, and on Il est né from 4.17 sp to 2.51 sp against 2.40 sp. `LelandText.otf`
is now converted by `scripts/gen-smufl-subset.py` into the same generated
`GLYPHS`/`EDGES` tables under the `text.` prefix (`scoretk_smufl::text_symbol`,
`text_symbol_index`), so no second font table or renderer branch was needed.
Adeste fideles is saved with `musicalSymbolFont` Emmentaler and
`musicalTextFont` MScore Text: its metronome glyph is a Bravura Text outline
we do not carry, so the engraver falls back to the notation Leland glyph
(4.17 sp against 3.47 sp in its PDF) instead of silently pretending to use
Leland Text.

The tempo and rehearsal-mark styles are still read from the score
(`tempoFontStyle`, `tempoMusicalSymbolSize`, `rehearsalMarkFontStyle`,
`rehearsalMarkFrameType`…), but **their text size is now the lyric em**
(`layout::lyric_em`), not `tempoFontSize` / `rehearsalMarkFontSize` expressed
as a ratio to `lyricsOddFontSize`. This is a **deliberate departure from
MuseScore 4.7.4, decided by the user for e-reader readability**: when « Taille
du texte » is enlarged, the syllables grow and the marks (14 pt, 1.4×) and
tempo text (12 pt, 1.2×) became disproportionate to the staff on a small
screen. A rehearsal mark keeps its bold weight and its frame, with the frame
padding and pen scaled to the new em; a tempo text keeps its bold weight, and
its metronome figure stays the `Leland Text` outline at the style ratio
`tempoMusicalSymbolSize / tempoFontSize` (20/12) to the tempo text. Both go
through the same `lyric_em` as the syllables, so `lyricSize` and the serve's
`set text` scale them exactly like the lyrics: one code path, no new setting.
On the Douce nuit witness (824×1648 px page 0, default 1.75 mm spatium) the
text em goes from 2064 (lyrics) / 2889 (mark) / 2477 (tempo, symbol magnitude
1032) to 2064 / 2064 / 2064 (symbol magnitude 860).

A second deliberate departure fixes the mark placement after a multi-measure
rest: a tempo anchored on the compressed rest can run past its notational
width, under the next measure's rehearsal mark, and MuseScore's autoplace then
stacks the mark above it. On the same witness with automatic breaks,
« Strophe 1 » (measure 5) was drawn above « Intro ♪ = 80 » (measure 1). When
the mark fits beside the tempo's ink, it is now slid right with the usual half
a spatium gap instead of being stacked; otherwise the MuseScore behaviour is
kept. This is limited to a tempo anchored on a multi-measure rest, so the
ordinary stacking of a mark over a pickup tempo is unchanged
(`rehearsal_marks::tempo_of_the_pickup_stacks_below_the_mark_of_the_next_measure`).

What also made the mark look "massive" was the absolute page scale:
`PageSpec::fixed_to_mm` writes every SVG page at 1.75 mm per staff space, while
Douce nuit's own spatium is 1.45 mm, so the whole SVG page is 1.2x the A4 PDF
at 100 %; the standalone SVG also has no embedded Edwin, only
`font-family="Edwin"`, so a viewer without that font substitutes its own
(often sans-serif) face. Both are outside the text-style fix and left
unchanged here.

Targeted tests: `directions_tempo::the_metronome_note_uses_the_text_font_outline`
(text-font ink about 2.1 sp, not 3.4), `tempo_symbol_and_rehearsal_mark_follow_the_text_size`
(4.5 → 9 doubles the symbol magnitude and the mark em, and `set text` 2.0
doubles both), `a_mark_after_an_mmrest_tempo_sits_beside_it` (side by side, not
stacked), `tempo_metronome` (text-font indices for eighth, quarter and
augmentation dot) and `style::tests::tempo_and_rehearsal_mark_styles_are_read`.

## 59. N-olet number follows its staff, not the text size (tuplet3, 2026-12-10)

On the Kobo (serve engine, `set scale 0.49`, `set text 0.90`, 1072 × 1448)
the triplet "3" of the tenor staff of `12- Gloria Patri.mscz` was measured at
**23 px of ink on a 10 px staff space = 2.30 sp**, against **1.26 sp** in the
MuseScore PDF next to the file (300 dpi, 23 px of ink over an 18.25 px staff
space; all 45 "3" glyphs of page 1 have the same height). The CLI A4 render
(no setting) was already at **1.30 sp** (`Tuplet` text at 1857/1024 sp em,
Edwin "3" ink 719/1000 em).

Cause: the n-olet number took the `layout::text_font_em` path, the single
scaling point of cantus' "Taille du texte" setting, so it received
`user_text_scale` (`set text`), the viewer's zoom compensation
`notation_text_scale` (staff zoomed out, text kept at its pixel size) and the
`lyricSize` override. In MuseScore the number is a `Text` child of the
`Tuplet` at `tupletFontSize` (`TupletLayout::createNumber`,
`tupletlayout.cpp:151-211`, `styledef.cpp:727`): only `smallNoteMag` and
`Staff::staffMag` scale it, with the staff around it. The staff magnitude
already contains the part size (`set part`), and `DisplayItem::scale_staff`
applies it exactly once, so there is no mag × part mag × text double scaling
left.

Fix: `layout::notation_symbol_em` converts a style point size like a
spatium-dependent text style but ignores every text setting; `tuplet.rs` uses
it for the number. Targeted test
`tuplet::tests::tuplet_number_follows_the_staff_and_ignores_text_settings`:
the em stays 1857 with `user_text_scale` 0.5, `notation_text_scale` 2 and a
`lyricSize` override (3686 before the fix), and halves when the staff
magnitude is halved.

Measured after the fix: **13 px = 1.30 sp** on the same tenor staff, and
still 13 px with `set text 0.45` or `set text 1.00` (the system moves, the
digit does not change size). The 9 pt constant is the 4.7.4 default;
`tupletUseSymbols` and reading `tupletFontSize` from the score style remain
out of scope, as noted in `tuplet.rs`.

## 60. Elements the engraving does not draw (engrave-omitted, 2026-12-23)

`omitted_elements(score, options)` (`scoretk-engrave/src/omitted.rs`) returns a
`ConversionReport` with one `Loss` per visible sign that is read into the model
and not drawn, or only drawn approximately (other head glyph, plain bar, missing
rehearsal frame). Hidden elements, empty texts and excluded staves, parts and
measures are not listed. It is computed on demand: `Engraver` keeps nothing.
The facade re-exports it; the CLI prints one summary line on stderr for SVG and
`--layout-json` outputs.

**When you make the engraver draw something, remove its line in `omitted.rs`**
(and adjust `tests/omitted.rs`). The `match`es there are exhaustive, so a new
model variant does not compile until it is classified; a new *field* is not
caught that way and must be added by hand.

The file mirrors engraver rules that have no shared function: the dynamic glyph
table, fermata and breath glyphs, head groups, the clefs and bar lines drawn,
the placement of tempo marks (top staff only), multi-measure-rest folding and
slur anchoring. Change them together.

Not covered: a tuplet broken across two systems (depends on the layout).
Gregorian rubrics, texts above and signs carry no tick and ignore the measure
range, since the modern view they are drawn from has no link back to them.
`write_with_report(score, Format::Svg, …)` does not include these losses.

## 61. Signs in the geometric oracle (oracle-signes, 2026-12-23)

`scripts/oracle/engrave/compare.py` measures the signs class by class
(articulations, ornaments, fingerings, fermatas, arpeggios, tremolos,
glissandos, hairpins, ottavas, pedals, trills, dynamics): expected, drawn,
matched, height and position errors, and collisions with noteheads or other
signs. The synthetic scores `scripts/oracle/engrave/signes/` feed it and are
totalled apart from the corpus. **The engraver must write MuseScore's class
names** (`ItemKind::as_str`) for a new sign to be measured. Grouping and
pairing rules: the oracle's `README.md`.

## 62. SVG for a host that composes the page (svg-options, 2026-12-23)

SILE's SVG reader ignores `<text>`, so lyrics and titles disappeared.
`scoretk-render-svg/src/options.rs`:

- `render_page_with(list, spec, &SvgOptions { text_outlines, background })`.
  `render_page` uses the defaults (`false`, `true`); its output did not change.
- The `width`/`height` millimetres come from `PageSpec::display_spatium_mm`
  (the score's spatium on the print page, so the paper keeps its size at any
  staff size; screen and pixel pages keep the scale they had), not from
  `spatium_mm`, which follows the zoom.
- `text_outlines`: each character is a `<path>` of the Edwin subset
  (`TEXT_EDGES`), same class, origin and size, scaled as the raster backend
  does. Italic stays upright (no italic face in the subset). A character
  missing from the subset draws nothing, as in the raster: white space writes
  no element, anything else an empty `<path data-missing="U+XXXX">`.
- `render_systems(list, spec, &options) -> Vec<SystemSvg>`: one drawing per
  system of the page, `viewBox` cropped to its ink in page coordinates, size in
  mm at page scale. `x`, `y`, `width`, `height` give the box in the page (also
  the `viewBox`); `staff_top` (`data-staff-top`) is the centre of the topmost
  staff line drawn, so a staff without lines is skipped. A system without ink
  gives nothing.
- The box is computed from the outlines: slurs and ties are sampled (their
  control hull is much taller than the ink). With `<text>`, an italic run gets
  a slant margin, but a viewer using another font than Edwin may overflow.

Title frame: its items are pushed before any placement and carry
`SourceRef::none()`, which **reads as system 0** (`system_index()` returns
`Some(0)`, so `render_page` writes them inside the system 0 group).
`render_systems` drops the leading run of such `ItemKind::Text` items.

Facade: `write_svg_with_render_options`, `engrave_page_svg_with`,
`engrave_page_system_svgs`. CLI: `docs/agents/scoretk.md` § 4. The wasm and FFI
contracts are unchanged.

## 63. Rest placement (restlayout port, 2026-12-23)

`crates/scoretk-engrave/src/rests.rs` now owns the vertical placement of
rests, ported from `RestLayout` (`rendering/score/restlayout.cpp`): the
natural line is the middle line of a five-line staff and a whole rest (or a
measure rest shorter than 2/1) moves one line above it, except when the
voice offset is already +1 (`computeWholeOrBreveRestOffset`); the voice
offset is decided per rest from `voice() > 0 || Measure::hasVoices` over the
rest's **own** measure, with tuplet-aware durations and measure identity
rather than raw ticks (`computeVoiceOffset`, `measure.cpp:2360-2419`);
matching rests merge only under the staff's `mergeMatchingRests` property,
and only when every other voice of the segment matches (the LilyPond
importer sets it only on staves whose source loads `Merge_rests_engraver`);
collisions follow `resolveRestVSChord`/`resolveRestVSRest`, including chords
of earlier segments that still overlap, the `verticalClearance` limits and
whole-line-only moves for whole and half rests. Glyph boxes invert the SMuFL
bbox (y up) onto the staff (y down), ledger-line variants are re-derived from
the final line (`Rest::getSymbol`, `updateSymbol`), and dots use
`Rest::getDotline` and `symWidthNoLedgerLines + dotNoteDistance`
(`restlayout.cpp:167-176`).

Collisions are resolved in staff coordinates (the staff limits decide the
half-space moves and the ledger-line variants). The rests of a voice that
follow each other are then aligned on the outermost one (`alignRests`,
`computeRestGroups`), and a full-measure rest is moved by whole lines away
from the other voices (`checkFullMeasureRestCollisions`); its glyph box, not
its origin, is centred (`measurelayout.cpp:1501-1514`). The measure shape used
there holds chords and rests only (no hooks, ledger lines, clefs or
signatures). Not ported: the beam branch of `resolveRestVSRest` (rests are
never beamed in this model).

Known differences on `voices`, `moonlight` and `layout_elements`: our Leland
rest glyphs are not the size of the 4.7.4 ones; system breaks differ, so
`scripts/oracle/engrave/compare.py` mispairs rests of `moonlight`; the two
extra rests of `layout_elements` are a repeated measure whose content is drawn
in place of the measure-repeat sign (see section 60).
`computeVoiceOffset`'s cancellation for an invisible matching rest in voice
2 and the slash-notation exception need visibility/slash flags the atom does
not carry, and the `measure` flag approximates `Rest::isFullMeasureRest()`
(it also marks a plain rest whose duration equals the measure).

## 64. Chord articulations (engrave-artic, 2026-12-23)

`crates/scoretk-engrave/src/articulations.rs` ports, from MuseScore 4.7.4,
`ChordLayout::layoutArticulations` (staccato and tenuto next to the note),
`layoutArticulations2` (the others, outside the staff, with the accent wedge
shape and `Autoplace::autoplaceSegmentElement`), `layoutArticulations3` (outer
signs move away from a slur ending on their chord) and
`SlurTieLayout::fixArticulations` (a slur end starts beyond the close signs).
Slurs also arch 0.2 sp over the signs of the chords they cover. On a staff
with articulations the order is ties, articulations, slurs
(`systemlayout.cpp:1225-1250`); otherwise curves are drawn in one pass and the
output is what it was. The signs enter the skylines, so dynamics and lyrics
clear them. Items are `ItemKind::Articulation`.

Rules worth knowing:

- Direction: forced anchor; else the stem side when a voice 2-4 sounds during
  the chord; else the head side, except marcatos (above). Bows, harmonics,
  mutes and snap pizzicato go above (`articulationAnchorOther` = TOP).
- MuseScore 4.1+ draws accent+staccato, tenuto+accent, tenuto+staccato and
  marcato+staccato/tenuto as **one** glyph, but the MuseScore reader keeps the
  two halves in the model. For a file of version 4.10 or later the reader
  sets `Articulation::joined` on the second half, and the engraver draws the
  pair as one glyph, unless the first half is hidden. Older files are split on
  load (`compatutils.cpp:166`) and keep two signs. Only `scoretk-engrave`
  reads the flag.

Limits:

- The `.mscx` writer writes the two halves as two `<Articulation>` elements,
  as before: a combined symbol becomes two signs after a MuseScore round trip.
- Slur ends keep the engraver's 0.5 sp head anchor instead of MuseScore's
  0.9 sp (`slurtielayout.cpp:570`), so a sign that `layoutArticulations3`
  moves away from a slur can stop short by about 0.4 sp.
- Not drawn, and reported by `omitted_elements`: soft accents and spiccato (no
  Leland glyph), fermatas, breaths and caesuras carried by a chord, unknown
  symbols.
- Not ported: `hasArticulationAbove` in slur end adjustment, the slur start
  moved along a hook, tablature stem rules, `userMag` and the offset of an
  individual sign.
- `avoidCollisions` is the engraver's simplified slur pass, so a slur's shape
  over signs differs from MuseScore's.

Measured (`scripts/oracle/engrave`, `Articulation` row):

| Set | Expected | Drawn | Matched | Within 0.1 sp vertically |
|---|---|---|---|---|
| corpus, before | 28 | 0 | 0 | 0 |
| corpus, after | 28 | 28 | 26 | 20 |
| `signe-*`, before | 50 | 0 | 0 | 0 |
| `signe-*`, after | 50 | 50 | 50 | 41 |

- The corpus misses come from 3.x scores, which MuseScore draws with
  Emmentaler (`legacy-style-defaults-v3.mss`) and the engraver with Leland:
  six tenutos of `timesig-05` are 0.10 sp off (taller dot), and the two
  accents of `voices` are not paired (glyph 1.80 x 1.01 against 1.45 x 0.94).
- On `signe-articulations` the oracle pairs by x, which the fixed horizontal
  spacing crosses. Paired in score order, 49 of the 50 signs are within
  0.1 sp; the other is an accent 0.35 sp off under a slur end.

## 65. The "several voices" test (engrave-voices, 2026-12-23)

`Measure::hasVoices(staffIdx, tick, len)` (`measure.cpp:2360-2419`) is not
"another voice than mine sounds": it scans voices 2 to 4 only, never the first,
the querying chord's own voice included, so a lone second-voice chord already
has voices. Gap and invisible rests do not count. `src/voices.rs` holds the
test, used for chord and grace stems, slur direction
(`slurtielayout.cpp:2609-2618`), tie direction (`:3025-3029`, stem side) and
rest n-olets (`tupletlayout.cpp:231-241`, whole-measure `MStaff` flag).
Articulations, rests and beams already applied it.

Limits:

- The model has no stem, hook or beam visibility: a stemmed chord always
  counts.
- The whole-measure rule of tablature staves is not ported.
- The beam and articulation tests still compare nominal durations, ignoring
  n-olet ratios.

Without voices, `src/tie_direction.rs` ports the rest of
`SlurTieLayout::calculateDirection(Tie*)` (`slurtielayout.cpp:3005-3125`):
mixed stems curve a single-note tie up, and in a chord the only second or
unison, else the counts of notes and ties on each side, pick each note's side.

- Simple tablature staves and the string comparison of `compareNotesPos`
  (`utils.cpp:922-931`) are not ported.
Ties and slurs read `chord->up()` after the beams: `createBeams` runs in
measure layout (`measurelayout.cpp:1041`) and `layout1` sets the direction of
every chord of the group (`beamlayout.cpp:230-270`, `:315-328`), before any
tie or slur direction is computed. `layout::drawn_beams`, shared by
`plan_beams` and `curves::attach`, gives that direction over the whole staff,
before systems exist; `ChordAtom::stem_up` itself is unchanged. `isOverBeams`
(`slurtielayout.cpp:1451`) reads the drawn stem too. On `tests/corpus/{v3,v4}`
(56 files) this turns 2 of 64 slurs and 2 of 31 ties, all in `moonlight`.

- Only the beams we draw turn stems (groups anchored by a `beam_mode` or a
  `<Beam>`).
- A beam crossing a barline that is also a system break is drawn per system by
  `plan_beams`, while the curves take the direction of the whole group.

`src/slur_direction.rs` ports `SlurTieLayout::computeUp(Slur*)` and
`isDirectionMixture` (`slurtielayout.cpp:2566-2636`, `:2902-2943`), replacing
the stem majority: a slur opposes the stem of its first chord or rest (an
unbeamed rest counts as up, `chordlayout.cpp:1620`); with voices, any voice
after the first goes below, voice 3 included; else it goes above when the
stems of its voice differ between its ends. A cross-staff beam at the start
puts it above. On the same corpus this turns one slur, `v3/moonlight` bar 33,
now above like the 4.7.4 SVG.

- A slur cannot end on a grace note: `SpannerAnchor` has a tick and a track
  only, and the 4.x reader drops `<grace>` in `<location>`. The grace rules
  are ported and unit-tested, unreachable from a document.
- The drum staff and cross-system `computeUp` calls are not needed.

## 66. Hairpin wedges

`hairpins.rs` ports `TLayout::layoutHairpinSegment`,
`manageHairpinSnapping`, `layoutSystemSLine` and
`autoplaceSpannerSegment` (MuseScore 4.7.4). Hairpins are placed per system
after its dynamics and expressions and before tempo and rehearsal marks, and
join the staff skyline.

Rules:

- `hairpinPosBelow`/`Above` 1.75 sp, opening 1.15 sp, `hairpinContHeight`
  0.5 sp at a system break, line 0.12 sp, 0.7 sp from the skyline.
- The start is the first chord or rest at the start tick, the end one spatium
  before the end segment (the bar line for a measure boundary).
- A dynamic or expression at an end tick, on the same side, makes room 0.5 sp
  wide. The end is pulled onto it, or stretched up to it if the gap exceeds
  3 sp.
- Across systems the wedge stops 0.25 sp before the bar line and resumes 1 sp
  after the header, at most at the first note.
- `niente` draws a circle of radius 0.3 sp on the pointed end, as four half
  rings (the display list has no circle). The two strokes of a wedge are two
  `Beam` items, not MuseScore's joined polyline.
- A vocal part places hairpins above, with the same test as dynamics.

Not done:

- Line forms (`line`, `begin_text`, `end_text`) need `TextLineBase`; they stay
  in `omitted_elements`.
- The model has no hairpin style values (3.x legacy defaults: `hairpinPosBelow`
  3.5 sp, height 1.2 sp), segment offsets, `voiceAssignment` or snapping flags.
  An explicit "below" cannot be told from the default. The 2.x and 3.x readers
  ignore a hairpin's `<visible>`.

Known differences:

- A chain takes its outermost member, so a dynamic autoplaced too low drags its
  hairpins with it: the `mf` of `hairpin_dynamic_inside` is 0.6 sp lower than
  in MuseScore, which the alignment now passes on to the wedge.
- The skyline follows the curve of a slur or a tie as MuseScore does
  (`curve_shape.rs`, port of `SlurTieLayout::fillShape`: 20 to 50 boxes along
  the middle curve, at least `2 · midThickness` thick in the middle). Our slurs
  are still deeper than MuseScore's on `moonlight`, so a hairpin under one
  stays lower than in the reference. The signs-versus-slur pass
  (`articulations.rs::curve_boxes`) keeps its own cut of both edges in 16
  slices, not this shape.
- 3.x scores whose instrument has no `id` attribute are not vocal for
  MuseScore, while the engraver's vocal test is true: dynamics and hairpins go
  above (`testWedge4`, `testHairpinDynamics`).
- The `n` dynamic is not drawn, so a hairpin does not make room for it
  (`dynamics_niente`).
- `scripts/oracle/engrave` counts each stroke as a sign: its hairpin matching
  and collision columns are not meaningful for this class.

## 67. Grace note beams (engrave-grace-beams, 2026-12-23)

`crates/scoretk-engrave/src/grace_beams.rs` ports the grace beams of 4.7.4.
`beam_groups` now skips grace notes, so a main beam continues over them.

Rules ported:

- `beamlayout.cpp:555-623, 718-723` (`beamGraceNotes`): each side of a main
  chord beams its own grace notes; a quarter or longer ends the beam; two notes
  at least. A beamed grace note has no hook, and `grace.rs` reserves none.
- `beamlayout.cpp:225-300`: stem up, unless the measure has several voices
  (voice parity). The stem directions of the chords are ignored.
- `beamlayout.cpp:338-340`: beam width and distance times `graceNoteMag` 0.7.
  `beamlayout.cpp:1323`: beamlets 1.1 sp times 0.7.
- `stemlayout.cpp:42-182`: default stem of a grace chord without hook.
- `beamtremololayout.cpp`, `isGrace` paths of `calculateAnchors`: target line
  the second from the far side, `setSmallInnerBeamPos`, collision minimum
  lengths times 0.7, `addMiddleLineSlant`, `add8thSpaceSlant`; neither
  `offsetBeamWithAnchorShortening` nor `setValidBeamPositions`.

Fixed on the way: the atoms of the grace notes of a chord were pushed last
note first, so they were drawn mirrored.

Measured against the 4.7.4 SVG of `v4/changevisibility.mscx` (read through its
reference MusicXML), three grace eighths: beam ends, beam height, thickness
(0.35 sp) and stem spacing (1.21 sp) within 0.01 sp; last grace to main note
1.36 sp in both. The foot of a grace stem sits 0.05 sp further from the note
than upstream (`place_chord` does not scale the stem anchor; unchanged here).

Not ported: the beam mode and beam direction of a grace note (the model has
none), cross-staff grace beams, `calc4BeamsException`, the acciaccatura slash,
the placement of the grace notes written after their main note (still
provisional, so their beam follows that stacking).

## 68. Vocal instruments (engrave-vocal, 2026-12-23)

The dynamics of a vocal staff go above it (`dom/engravingitem.cpp`
`setPlacementBasedOnVoiceAssignment`). Vocal means `Instrument::isVocalInstrument`
(`dom/instrument.cpp:792`): family `voices` or `voice-groups` of the template
named by the `id` attribute of `<Instrument>`, not by the MusicXML
`<instrumentId>`. The readers keep that attribute in `Instrument::musescore_id`
and the engraver looks it up in `instruments::VOCAL_TEMPLATE_IDS` (generated
from the 4.7.4 `instruments.xml`). `None` (MusicXML, LilyPond…) keeps the
`voice*` sound test.

The rule only holds for files of version 4.40 or later: MuseScore 4.7.4 fixes
the direction of the dynamics and hairpins of an older file when reading it, so
`read_score` clears `dynamics_above_vocal_staves` below 4.40, whatever the style
says; an explicit `<placement>` is kept. Measured with `mscore` 4.7.4 (the C++
line doing it was not found): `testHairpinDynamics` (3.x) keeps 11 directions
below with no `id`, `voice`, `soprano` or `piano`, and gets 11 above with
`voice` and the version set to 4.60; `copypaste_parts` with `voice` behaves as a
flute in 4.00-4.20 (3 above, 5 below) and as vocal in 4.40-4.60 (6 above, 2
below); a resaved 3.5 file has `<direction>down</direction>` on the dynamic.

Not ported: `Instrument::updateInstrumentId`, which deduces a missing `id` from
`<instrumentId>`; a 4.40+ file without the attribute is taken as not vocal
(unmeasured). The MSCX writer puts `musescore_id` back in the `id` attribute, so
the template id survives a round trip.

## 69. Centring between staves (engrave-center)

`centering.rs` ports `centerElementsBetweenStaves`
(`systemlayout.cpp:3019-3272`) and `alignStaffCenteredItems`
(`alignmentlayout.cpp:127-160`): dynamics, expressions and hairpins move to the
middle of the free space between two staves of a grand staff.

Rule:

- The part is a keyboard, organ, keyboard percussion, harp or accordion
  (`Instrument::isNormallyMultiStaveInstrument`), looked up in
  `instruments::MULTI_STAFF_TEMPLATE_IDS`. Without a template identifier (the
  3.x and 4.x readers keep a missing `id` as an empty string), the sound decides
  (`Instrument::updateInstrumentId`, `dom/instrument.cpp:1246`).
- The neighbour staff on the element's side is visible and belongs to the same
  part; an element above the first staff or below the last one stays.
- An element moved by hand stays: its offset differs from the style position
  (dynamics -1 sp above and 2 sp below, expressions -1.5 and 2.5 sp).
- It stays too when something of its own staff lies further out (lyrics, for
  instance). Otherwise half the difference between the two free spaces is
  applied, keeping 0.5 sp (text) or 0.7 sp (hairpin); accidentals of its own
  staff are ignored.
- A snapping chain then takes the average height of its members, each bounded
  by its room.

It runs after the staff skylines of `build_page_with_skylines`, so it changes
neither staff distances nor pagination.

Measures against MuseScore 4.7.4 (y of dynamics and hairpins relative to the
middle of the two staves, since the staff distance may already differ):

- `signes/signe-centrage.mscx` (4.60, `id="piano"`): all eight dynamics and
  both hairpins, the expression too, are within 0.01 sp, including the pair
  under staff 2 which does not move. Without the centring the elements between
  the staves are off by up to 2 sp.
- `moonlight` (3.01, no `id`): nine dynamics, mean error 1.68 -> 0.74 sp;
  twenty hairpins, 1.35 -> 1.33 sp. What remains comes from earlier
  differences, which change the space to share: cross-staff notes (`<move>`)
  are drawn on their own staff (mm. 31 and 59-60, 2.5 to 5 sp), and in
  mm. 16-18 our slurs go deeper and the staff distance is 14.9 sp against
  11.9 sp, leaving the hairpins 0.5 to 2.1 sp from MuseScore's.

Limits:

- The weighted template search by name of the MusicXML import is not ported:
  with neither template identifier nor sound, only a track name containing
  "piano" and not "drum" is centred.
- The style `dynamicsHairpinsAutoCenterOnGrandStaff` is not in the model (taken
  as true, its default), nor are `voiceAssignment` and `centerBetweenStaves`
  (defaults assumed).
- Hairpins carry no offset in the model, so a hairpin moved by hand is centred.
- Mid-score instrument changes are ignored.
- Bar lines are left out of both staff skylines.
- Multimeasure rests and whammy bar segments are not centred.

## 70. Ottava, pedal and trill lines (engrave-lines)

`lines.rs` draws them as MuseScore 4.7.4 does (`TLayout::layoutOttavaSegment`,
`layoutPedalSegment`, `layoutTrillSegment`, `layoutTextLineBaseSegment`,
`layoutSystemSLine`; `linePos` and `symbolLine` of `ottava.cpp`, `pedal.cpp`,
`trill.cpp`). Hooks, text continuation and line breaking are shared.

Rules:

- Order (`SystemLayout::layoutSystemElements`): trills first, before the
  dynamics and hairpins (`systemlayout.cpp:1261`), then ottavas and pedals after
  the hairpins (`systemlayout.cpp:1294-1295`). Each is autoplaced against the
  staff skyline and added to it.
- Pedal segments of a system are aligned on the outermost one, per side.
- Ottava: 8va, 8vb, 15ma and 15mb symbols; above or below from the type; the
  end hook points to the staff; a continued segment repeats the symbol.
- Pedal: `Ped` and star symbols, plain line and hooks; a continued segment of a
  `Ped` pedal shows `(Ped)`.
- Trill: `tr` or a wiggle from the start, repeated wiggle up to one spatium
  before the end, the accidental at 0.6 over the first symbol; below for the
  second and fourth voices. `trill` and `prallprall` kinds only.
- The staff's `mag` scales the vertical values and glyphs, and the horizontal
  lengths of the lines.
- What is not drawn stays in the `omitted` report: arrow ends and written-out
  texts of pedals, `upprall` and `downprall` lines, a trill kind that draws
  nothing.

Measures against MuseScore 4.7.4, y of the line segments (tolerance 0.1 sp):

| Set | Ottava | Pedal | Trill |
|---|---|---|---|
| `signe-*` (witnesses) | 5 of 5 | 7 of 7 | 4 of 4 |
| corpus | 2 of 4 | 0 of 3 | 0 of 1 |

No new colliding pair. In x the measure widths still differ from MuseScore's.
The corpus misses:

- `layout_elements` (3.01), ottava and pedal: MuseScore applies the 3.x style
  defaults (`data/styles/legacy-style-defaults-v3.mss`: ottava -3/3 sp, pedal
  -4/4 sp); the engraver uses the 4.x ones.
- `copypaste_parts` (4.40), pedal (0.77 sp): from version 4.20 a pedal without
  `<beginText>` shows `Ped` (`read410/tread.cpp`, `TRead::read(Pedal*)`); the 4.x
  reader leaves the text empty.
- `copypaste_parts`, trill (0.93 sp): the accidental under `<Ornament>` and the
  cue note are not read, so the trill sits lower.
- `testExcludeInvisibleElements`, pedal (0.53 sp): the slur above it is 0.49 sp
  shallower than MuseScore's.
- `partExclusion`, ottava (0.70 sp): the first stem meets the symbol by 0.03 sp
  in MuseScore and misses it by 0.02 sp here (horizontal spacing).

Limits:

- Not in the model: explicit ottava placement, invisible ottava line, ottava and
  pedal continuation texts, 22ma.
- Score style overrides and the `Ornament` anchor of a trill are ignored.
- A trill does not stop before a clef or grace notes.
- Staff texts are placed before these lines; MuseScore places them after ottavas
  and pedals.
- An `<Expression>` without `<style>` keeps upright fragment bits in the
  model (the engraver applies its style face through `style_italic`, § 132),
  and a style override of `expressionPlacement` is not applied.

## 71. Cross-staff chords (engrave-cross)

`cross_staff.rs` draws a chord whose `ChordRest::staffMove()` is not zero on
the staff `staffIdx + staffMove` of its part (`vStaffIdx`). Before, the model
and the atoms kept the move and the drawing ignored it. The atom stays in the
list of its own staff, so voices, beams, curves, identifiers and `data-staff`
are unchanged; a score without `staffMove` engraves byte for byte as before.

Rules:

- Heads take the clef of the destination staff at their tick, its accidental
  state (`note.cpp`, `updateRelLine`; `chord.cpp`, `cmdUpdateNotes`), its
  ledger lines and its magnification.
- Stem direction (`ChordLayout::computeUp`): a chord of a beam drawn on two
  staves points to the beam (`computeUpBeamCase`,
  `chordlayout.cpp:1276-1279`); a moved chord otherwise follows the voice and
  collision rules of the destination staff, and collides with its voices
  (`layoutChords1`).
- A move to a missing staff, a hidden one or one of another part is cancelled
  (the chord stays on its staff). A staff receiving moved chords is not hidden
  as empty (`systemlayout.cpp`).
- A beam on two staves (`BeamBase::cross`) is placed once the staves have their
  final position: primary beam from `calculateAnchorsCross`
  (`beamtremololayout.cpp:784-1100`), other beams and beamlets from
  `createBeamSegment` and `createBeamletSegment` (`beamlayout.cpp:1165-1345`).
  These beams are left out of the skylines, as in MuseScore.
- The two staves keep room for the stems of such a beam
  (`minVertSpaceForCrossStaffBeams`, `systemlayout.cpp:2601-2680`), as a floor
  on the staff distance.
- The other ink of a moved chord counts in the skyline of the destination
  staff.
- A slur with both ends on its own staff ignores the chords moved off it
  (`Slur::isCrossStaff`, `slur.cpp:535-540`; `slurtielayout.cpp:1198`).
- A tuplet whose ends are on two staves has no bracket when it holds its whole
  beam (`Tuplet::calcHasBracket`, `tuplet.cpp:228-231`).
- Articulations, ties, slurs, grace notes and tuplet numbers follow the chord.

Measures against MuseScore 4.7.4:

- `signes/signe-portees-croisees.mscx` (vertical spread disabled, see below):
  28 of 28 noteheads, 24 of 28 stems and 2 of 3 beams within 0.1 sp in y,
  positions taken from the staff top of each system. The other four stems and
  their beam are 0.25 sp off; the same notes written directly on the lower
  staff differ by 0.25 sp too, so this comes from the single-staff beam code.
  Staff distances within a system are identical. The distance between the two
  systems differs (19 against 12.5 sp), with or without the moves.
- Three probes with staves pushed apart by a cross-staff beam: staff distances
  18.0, 18.25 and 18.0 sp, identical to MuseScore.
- `moonlight`: all 1180 noteheads are on MuseScore's staff and line (read in
  order over the whole piece, a few chords permuted horizontally), against
  1064 aligned before. It still has 4 pages for MuseScore's 5, so the
  page-based metrics of `mesure.sh` barely move and some are slightly lower.
- The other files of the oracle are byte for byte unchanged.

Limits:

- `computeCrossBeamSpacing` (horizontal correction between up and down stems)
  is not ported; segment widths are reserved on the staff the chord belongs
  to, including those of accidentals changed by the move.
- Respelled accidentals ignore mid-measure key changes and ties; transposed
  rendering of moved chords is not verified.
- When a chord moves up, the base skyline of the destination staff, processed
  before the source, lacks its ink.
- Beam properties set by the user (`BEAM_CROSS_STAFF_MOVE`, `noSlope`) are not
  read, the `yMid` correction ignores the slope, the beam floor scales the
  distance between beams by the staff magnification, and grace note beams on
  two staves are not handled.
- The stem direction stored in the atom is not updated for chords of a beam on
  two staves.
- Cross-staff tuplets: only the bracket test is ported, not the `outOfStaff`
  adjustments of `tupletlayout.cpp:259-268`.
- The vertical spread of the staves differs from MuseScore's independently of
  cross-staff notation, hence its removal from the witness.

## 72. Bounds of the host page options (ly-justify, 2026-12-24)

No `page_width_px`, `page_height_px` or `scale` may panic. The music width has a
floor of one staff space (`options::MIN_PRINTABLE_WIDTH`: a narrow zoomed page
can be narrower than its print margins), a ceiling of 2000 sp (breaking computes
`width * 1024` in `i32`), the zoom is clamped to [1/1024, 64] (NaN = 1) and the
pixel sizes to 2^18. A system indent wider than the page leaves empty staff
lines. Test: `crates/scoretk-engrave/tests/host_page_options.rs`.

With a single pixel dimension (fixed in ly-title), that one is converted at the
pixels per staff space of `for_px` / `for_verovio_px` (zoom included); with
`for_px` the absent dimension counts as unknown, hence 14 px at zoom 1. The
other keeps the score's physical page size.

## 73. LilyPond line justification (ly-justify, 2026-12-24)

`StyleSettings::ragged_lines` (`PageSpec::ragged_lines`) is `Some` only for a
LilyPond source and then replaces `shouldBeJustified` /
`lastSystemFillLimit`: every system, the last one included, is justified unless
`RaggedLines::is_ragged`; a ragged system is only squeezed when overfull. Note
spacing stays MuseScore's. `None` (all other sources) is unchanged. The screen
paths carry it too, but not `indent` nor `line-width`: their geometry is the
screen's, as for every source. Page width is `printable + 2 * margin_left`, so
unequal LilyPond margins are not representable. Test:
`crates/scoretk-engrave/tests/lilypond_line_geometry.rs`.

## 74. LilyPond time signs and title (ly-title, 2026-12-24)

- A `.ly` source follows `TimeSignature.style` (C and cut C by default,
  `lilypond.md` § 71) and sizes its `\header` texts as `titling-init.ly`
  (§ 72). Title + composer: ink height 30.2 pt here, 30.6 pt in LilyPond
  2.27.0 (47.3 pt before). The frame still ends with `frameSystemDistance`
  (7 sp), farther from the first staff than LilyPond.
- `PageSpec::credit_bold_runs` draws bold frame lines; only LilyPond sets it.
- `scoretk::engrave_title_svg` / `scoretk_render_svg::render_title` return the
  title frame apart from the systems, cropped to the ink of its Edwin outlines
  (with `<text>`, another font may overflow the box). Not in wasm nor FFI.

## 75. Chord ornaments and fingerings (engrave-ornaments, 2026-12-24)

Paths below are under `.474/src/engraving/`. Code: `ornaments.rs` (glyphs and
accidentals, placed in the stack of `articulations.rs`) and `fingerings.rs`;
classes `Ornament` and `Fingering`.

Ornament rules:

- An ornament is an articulation: same stack (`chordlayout.cpp:781-1176`),
  listed after the chord's articulations. Automatic side: the chord's with
  several voices, else above except in voices 2 and 4 (`:825-842`).
- Accidentals at 60 %, 0.35 sp above and below the sign
  (`tlayout.cpp:4180-4214`); they are in the sign's shape, not its height.
- The staff lines are in the skyline (`systemlayout.cpp:1617`): a sign with an
  accidental below is pushed off them.

Fingering rules:

- Edwin 8 pt at the staff's spatium, not the chord's magnitude
  (`chordlayout.cpp:3058`); the ink box is centred on the position
  (`textlayout.cpp:60-135`).
- Every fingering is laid out as the chord-relative `FINGERING` style
  (`dom/fingering.cpp`): x = chord + half the notehead's right edge, also for a
  mirrored head.
- Side: the explicit placement; else the chord's with several voices; else below
  on the last staff of a part with several staves, above elsewhere
  (`Fingering::calculatePlacement`).
- `tight` (several voices, one note, no beam): 1.5 sp from the note, 0.8 sp
  against the stem, no skyline (`tlayout.cpp:2239-2393`).
- Otherwise: a quarter of its height off the staff's skyline, and at least
  `fingeringMinDistance` 0.5 sp (`styledef.cpp:1961`) off staff and head, or
  off the stem tip of a beamed chord.
- After the articulations, before tuplets and slurs; dynamics and other
  directions come later and avoid them (`systemlayout.cpp:1225-1250`). Notes
  from the bottom one, those placed below taken backwards, grace notes first;
  each fingering enters the skyline of the next
  (`chordlayout.cpp:3028-3065`).

Measured (`scripts/oracle/engrave`, y error against the 4.7.4 SVG): on
`signe-ornements` the 12 ornaments and 16 fingerings are all within 0.02 sp,
compared in staff order (the tool's nearest-position pairing is misled by the
different measure widths). Corpus: `testExcludeInvisibleElements` within 0.02
sp. Residuals: `voices` +4.67 sp (the `<offset>` of its fingerings is not
read), `changevisibility` second sign +0.48 sp (the cue note of a trill is not
drawn), `layout_elements` 0.05-0.13 sp (3.x style: FreeSerif, drawn in Edwin;
its `RepeatMeasure` is expanded, so three more fingerings). No new collision;
the witness's mean staff error goes from 4.63 to 4.44 sp.

Limits:

- The model keeps articulations and ornaments apart: their order in the file is
  lost.
- The model has no fingering text style (LH/RH guitar, string number, circled
  digits, italics) nor offset.
- A fingering with markup (`<sym>`, `<font>`) is not drawn and stays in
  `omitted`; the MSCX reader keeps only the element's own text.
- Cross-beam fingerings are not laid out again (`pagelayout.cpp:500`); slurs
  and tuplets do not avoid fingerings.
- Not drawn: ornaments without a Leland glyph here (prall variants, slides),
  the cue note of an ornament, brackets of its accidentals. `<anchor>` of
  `<Ornament>` is not read.

## 76. Hairpin placement and line hairpins (hairpin-read)

Rules and their sources (4.7.4):

- `<placement>` of a hairpin is read by the 2.x, 3.x and 4.x readers, not only
  `<direction>`.
- `cresc.`/`dim.` lines (subtypes 2 and 3) are drawn as `TextLineBase`
  (`layoutTextLineBaseSegment`, `dom/hairpin.cpp`, `styledef.cpp`): italic text
  centred on the axis, dashes of 6 line widths with gaps of about 9, text in
  parentheses on a continued segment, end text. They share the placement of
  the wedges (dynamics line, alignment). A file without `<beginText>` gets the
  style text; the writer writes only another text. Code: `hairpin_lines.rs`.
- Height follows the file version (`styleDefaultByMscVersion`), wedge / line:
  up to 3.01, -3.5 and +3.5 / -3 and +4 sp; 3.02 to 3.99, -2 and +2 / -3 and
  +4; from 4.00, -1.75 and +1.75 / -1 and +2.
- From version 4.20 a pedal without `<beginText>` shows `Ped` (empty with a
  begin hook) and, without a line, ends with the star; older files have no text
  (`read400`, `read410`: `TRead::read(Pedal*)`). The MusicXML export takes the
  start type and `sign` from that text (`ExportMusicXml::pedal`), and the
  MusicXML import sets it from `sign` (`MusicXmlParserDirection::pedal`).
- Each line of a frame text takes the font size in effect at its start.

Measures (oracle, 56 files, before / after): hairpins within 0.1 sp in y
15 / 22 of 28 matched (71 in total), pedals 0 / 1 of 3, signs colliding
unchanged (hairpins 3 / 7, reference / ours); staff top mean error 5.121 /
5.167 sp and adjacent-staff gap error 2.604 / 2.633 sp. Both come from
`testHairpinDynamics` alone: its hairpins are now at MuseScore's height below
the staff, and our system spacing adds them to the distance (17.75 sp of gap
against 15 in MuseScore).

A 3.01 four-voice witness (not in the repository): hairpins and lines at
MuseScore's height for 35 of 38 segments of page 1; mean staff gap error on
page 1 3.6 / 3.4 sp. The 1 sp target is not met: our pages give the voices of
a system about 14 sp of gap and the systems 15, MuseScore 10 to 12 and 20
(vertical spread, a difference that predates this work).

Limits:

- A wedge with a text, and a line whose text has markup, are still not drawn
  (reported as omitted). `continueText` and `<Segment>` offsets are not read.
- Hairpins of one staff that overlap do not move apart.
- The style keys of the file (`hairpinPos*`, `pedalText`, `defaultsVersion`)
  are not read; wedge height and width do not follow the version.
- Texts are drawn in Edwin, whatever the face asked for.
- `ExportMusicXml::pedal`'s `change` type and the import's hooks and stop text
  are not ported.
- A font size changed in the middle of a line is not drawn.

## 77. Arpeggios, tremolos and glissandos (engrave-arpeggio, 2026-12-24)

One file each in `scoretk-engrave/src`: `arpeggios.rs`, `tremolos.rs`,
`glissandos.rs`. C++ references are MuseScore 4.7.4, `rendering/score/`.

Layout order and what takes room:

- Arpeggios are sized per chord (`tlayout.cpp:763`) and placed before it, so
  they count in the measure width; those spanning staves are stretched once
  the staves are placed (`pagelayout.cpp:342`,
  `arpeggiolayout.cpp:39`). They enter the skyline.
- Tremolos are laid out with their chords and change the stem length before
  articulations, dynamics and beams see it (`tremololayout.cpp:41-157`); the
  strokes between two chords are beams (`beamtremololayout.cpp`,
  `tremololayout.cpp:327`).
- Glissandos are lines between notes (`tlayout.cpp:2571`, `4666`, `4756`),
  drawn after everything else: no skyline.

Glissando rules: the line joins the head centres (a quarter space of slant on
one staff line), is cut back to the chord's edge at the height of the head
(only the half facing the line at its end) plus 0.25 sp; across a system break
the rise is shared in proportion to the widths. Line 0.15 sp, dashes and gaps
of five line widths. The text (`gliss.`, Edwin italic 8 pt) is left out when
longer than its segment, else sits 0.1 sp (straight) or 0.4 sp (wavy) above
the line (`tdraw.cpp:1549`, `styledef.cpp:1487-1510`).

Measured (`scripts/oracle/engrave`, against `dev` 91af0952): signs drawn
147 -> 169 of 180 in the corpus, 109 -> 127 of 127 in `signe-*`, colliding
signs unchanged (5/9 and 0/0); stem-length agreement 0.6433 -> 0.6491 and
0.8220 -> 0.8796. `signe-arpeges`: arpeggios 4/4 and tremolos 11/11 matched;
glissando ends at MuseScore's distance from the heads and ledger lines (within
0.05 sp, also across a system break). Its oracle y figures for glissandos are
0/3: the measures are narrower than MuseScore's and the system breaks differ,
so the lines are shorter and steeper and their text does not fit.
`signe-*` `x only` drops 0.1970 -> 0.1884: the arpeggios widen the first measure
of `signe-arpeges`, whose note x error stays about 117 sp either way.

Limits:

- The model has no arpeggio span, user length or straight variants; grace
  arpeggios are not drawn and the spacing ignores them; `clearAccidentals`
  is not ported.
- The model has no tremolo visibility. Grace tremolos and pairs with their own
  beams or across staves are not drawn. The spacing ignores the left extent of
  down-stem tremolos and the tremolo padding. The MSCX reader does not read
  buzz rolls. Beamed stems already differed from MuseScore, which shows on
  beamed single-chord tremolos (0.25 sp).
- The model has no note index for a glissando: the first note of each chord is
  joined. The minimum glissando length is not in the spacing
  (`horizontalspacing.cpp:1523-1556`), so lines between close notes are very
  short. Cross-staff, cross-page and grace-note glissandos are not drawn.
- Wavy glissandos use Leland's `wiggleTrill` (`wiggleGlissando` is not in
  Leland), so the number of wiggles may differ. The text characters stay
  upright on the slanted baseline.
- The reader expands repeat measures, hence extra signs against MuseScore
  (`layout_elements`, `testExcludeInvisibleElements`).

## 78. Vertical spacing of 1.x–3.x files (legacy-vspace)

Rules (MuseScore 4.7.4):

- A file takes the style defaults of the version that wrote it, then its own
  `<Style>` wins (`rw/compat/readstyle.cpp`, `legacy-style-defaults-v*.mss`):
  `StyleSettings::for_msc_version` (`model/style_legacy.rs`). They turn
  `enableVerticalSpread` off before 4.0. 2.x page layout and `lyricsDistance`
  are read by `read302/style_206.rs`.
- `musicalTextFont` "MScore Text" is not ported: the engraver does not embed it
  and its Leland Text fallback is closer in size than the notation glyph.
- Without spread, `layoutPage` also justifies the last page
  (`pagelayout.cpp:227-275`, `:524-613`).
- `dynamicsPosAbove/Below`: (-3, 4) up to 3.01, (-1.5, 2.5) in 3.02–3.x.
- `score_style.mss` of a file older than 4.0 is not read further: MuseScore
  replaces the style at the version tag, which discards it.

Witness (3.01 score, 8 staves a page): gaps between staves of page 1 go from
about 14 sp (15.2 between systems) to within 0.5 sp of MuseScore, except one
at 0.9 sp.

Oracle: only the SVGs of 3.01 files change. Staff gaps within 0.5 sp go from
20/119 to 38/118 (mean error 2.63 to 1.72 sp), staff tops mean error from 5.14
to 4.43 sp; pages with identical system breaks from 54 to 53 of 60
(`moonlight`, whose lines now follow the version's horizontal defaults).

Limits:

- Lyrics are FreeSerif there and Edwin here (wider): the third system takes 6
  measures instead of 7, so 8 systems instead of 7. With `lyricsOddFontSize`
  lowered to 10 the breaks match and the staff gaps of pages 2–4 are within
  0.6 sp on pages 2–4, except one at 1.2 sp.
- The first staff stays 3.4 sp lower: the tempo is stacked above the first
  dynamic where MuseScore puts it to its left.
- A `VBox`'s `bottomGap`, spacers and fixed down distances are not modelled.

## 79. Figured bass

Figured bass (`Annotation::FiguredBass`) is drawn in the bundled MScoreBC
font (OFL 1.1), generated under the `fb.` prefix in `crates/scoretk-smufl/src/glyphs.rs`.

Rules (port of `TLayout::layoutFiguredBass*` and `TDraw::draw(FiguredBassItem*)`):

- The chain of signs for one item is: parenthesis 1, prefix, parenthesis 2,
  digit (combined with a cross/backslash/slash when the digit is below 10 and
  there is no parenthesis 3), parenthesis 3, non-combining suffix, parenthesis 4.
- The `[x1, x2]` interval (the digit alone, or the prefix when there is no
  digit) is centred on `noteheadBlack/2` relative to the segment x.
- Items stack vertically with an interline of exactly 1 em; the baseline sits
  820/1024 em below the top of each line.
- Vertical base position is 6 sp below the top line (or above, when
  `place_above`); autoplace moves the whole figured bass by one box per item,
  as wide as its text or its duration (`layoutFiguredBassItem`).
- It is placed after trill lines and before dynamics and hairpins
  (`systemlayout.cpp:1261-1276`). Only figured basses ignore each other.
- A continuation line starts after the text (plus 0.1875 sp) and ends 1.5 sp
  into the last chord or rest of the duration, also across bar lines.
- An extended line without parenthesis 5, followed by a contiguous figured
  bass, runs 0.125 sp into the line of that one which has no sign and sits at
  the same height, else to the next segment less 4 raster units. As in
  `tdraw.cpp:1301`, the joined end is shifted left by the item's own text
  offset. Lines are drawn once every figured bass of the system is placed.
- On a small staff the offsets and widths follow the staff magnitude, but not
  the half notehead used to centre the text (measured in MuseScore 4.7.4).
- A figured bass with no readable signs (empty items and no line) stays omitted.

Limits:
- A line reaching into the next system stops in the current one, and a
  contiguous figured bass of the next system is not looked for.
- A figured bass on a tick without a chord or rest on its staff takes its
  duration from that tick, but only the staff's own segments are searched for
  the end of the line.
- The engraver draws the expanded content of a measure repeat instead of the
  repeat sign, so its figured bass is drawn too and may widen the staff
  distance where MuseScore does not (`layout_elements`).
- The note spacing of a small staff is not MuseScore's, so only positions
  relative to the notes agree there.

Measured against MuseScore 4.7.4, relative to the notes: the three line ends of
the 4-measure witness, the line of a "12" on a small staff (start and end) and
a dynamic under a figure are within 0.05 sp; line heights within 0.1 sp.

## 80. Measure widths and system breaks (engrave-widths, 2026-12-24)

Method: justification hides causes, so inputs were also compared at their
natural width (copies with a 200 in page, `lastSystemFillLimit` 1 and no
layout breaks, references drawn by MuseScore 4.7.4). Adding a `<Style>` to a
styleless 4.50 file changes its density (see 2 below). `ours.sh` keeps the SVGs
already present: **measure into an empty `ours/`** or the figures are stale.

Causes fixed, one commit each:

1. Bar line width missing from the measure (`rendering/score/tlayout.cpp:979-1020`,
   `barline_width.rs`). Every measure; justified corpus 104 to 125 of 474 (old
   measurement, see below).
2. 4.50 files with a style: `spacingDensity` is forced to 1.30
   (`style/style.cpp:678-681`). Only when a style is read; readers only.
3. Multi-measure rest stretch from the reduced time signature (4/4 read as
   1/1; `horizontalspacing.cpp:773-803`, `mmrest_timesig.rs`). `mmrest` 4/5.
4. Written duration used instead of `actualTicks()` in
   `shortestChordRest` (`dom/segment.cpp:2905-2921`): a triplet eighth was
   spaced as a sixteenth. All tuplets and two-chord tremolos (`moonlight`,
   69 measures at natural width, 15 within 0.1 sp).

Measurement fix: MuseScore draws a grand-staff bar line as one stroke a staff
and `compare.py` counted every such measure twice (`barline_system_keys`).
"Old" keeps that defect, so that the engraving changes are compared alone.

| Justified corpus | before, old | after, old | before, fixed | after, fixed |
| --- | ---: | ---: | ---: | ---: |
| Measure widths within 0.1 sp | 104/474 | 126/474 | 112/369 | 132/368 |
| Measure width mean error, sp | 8.037 | 7.663 | 4.211 | 3.860 |
| Files with identical system breaks | 41/56 | 43/56 | 48/56 | 50/56 |

Unaffected by the tool: note x mean error 2.328 to 2.121 sp, pages with
identical system breaks 53/60 to 57/61, staff top mean error 4.426 to 4.033 sp,
adjacent-staff gap mean error 1.718 to 1.471 sp.

Natural widths after all four (fixed tool): 192/427. The 90 % target is far
from reached.

Per-file losses against the start (old tool), all in measures with other open
causes: `repeat11` 1 to 0 of 10, `layout_elements` 1 to 0 of 16, `dynamics`
5 to 4 of 5, `undoResequenceMeasure` 10 to 9 of 16, `signe-articulations` 2 to
1 of 12. Vertical pitch agreement 0.9680 to 0.9658 comes from `moonlight` (2 of
180 matched notes, pairing not checked). The bar-line spread rows (2.266 to
5.167 sp) are another artifact of `compare.barline_spread`, not fixed here: it
merges neighbouring systems with similar bar positions; the staves of each
system share their bar lines.

Open, not ported or not explained, by natural-width measures still off:

- `moonlight` (54), then `undoResequenceMeasure` (15), `timesig-09` (10),
  `repeat11` (9), `barline01`, `repeat20` (8), `layout_elements`,
  `voiceswitching` (7): not classified.
- 3.01 files: MuseScore 4.7.4 draws other noteheads than Leland (whole note
  1.98 sp against 1.494), about 0.3 sp a measure (`barline01`). Where that
  default font comes from is not verified.
- Chord centring (`chordlayout.cpp:1826-1884`, about 0.1 sp).
- `minMeasureWidth` (`horizontalspacing.cpp:1012-1046`, `:1066-1085`), minimum
  glissando length (`:1523-1556`), two-chord tremolo distance, polyrhythm
  branch of `computeSegmentDurationStretch` (`:767-772`). `minMMRestWidth`
  (`:1376-1382`) not checked.
- Very large errors on `keysig_78216`, `testBreaksPage`, `testTboxWords1`:
  engraving or pairing, not examined.

## 81. Custom dynamics

The `.mscx` readers now keep the `<subtype>` tag and the raw `<text>` markup on
`Dynamic` (`markup`, `subtype`): 4.x re-reads `Element::raw_inner`, 3.x/2.x
read `Node::inner_markup`. The flat `text` is unchanged, so exports keep their
bytes. `dynamic_text.rs` ports `TextBase::createBlocks` (`textbase.cpp:1659-
1765`), `TextFragment::font` (`:852-927`) and `computeCustomTextOffset`
(`dynamicslayout.cpp:99-131`):

- `<sym>name</sym>` fragments are SMuFL notation glyphs at the default 4 sp
  em times `dynamicsSize`; ordinary runs are Edwin italic 10 pt
  (`dynamicsFontSize`, spatium-dependent, `styledef.cpp:1113-1119`). Spaces
  use Edwin's 278-unit advance, absent from the outline-less generated table.
- A block is centred on the notehead width (`layoutWidth =
  symWidth(noteheadBlack)`, `textlayout.cpp:200-217`). For a known subtype
  (`p`, `mf`…), the fragment matching `Dynamic::DYN_LIST[type].text`
  (`dom/dynamic.cpp:52-100`) is placed where the plain dynamic's glyph sits
  (`head_centre - opticalCenter`); `other-dynamics` or no subtype stays
  centred as a block. The plain-dynamic branch is untouched.
- Dynamics and hairpins ignore each other in autoplace
  (`autoplace.cpp:394-412`): a separate skyline keeps previous dynamics from
  pushing later ones down. The omissions inventory uses the same
  `classify` predicate, so drawn custom dynamics leave it while a missing
  glyph (for example `n`) stays listed.

Witness `dyn.mscx` against MuseScore 4.7.4 `ref-1.svg` (ink centres in staff
spaces relative to the staff top line; 1 sp = quarter staff height):

| Nuance | ref x | our x | dx (sp) | ref y | our y | dy (sp) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| p | 21.904 | 21.812 | -0.093 | 5.800 | 5.785 | -0.015 |
| dolce | 30.542 | 30.543 | 0.001 | 6.803 | 6.787 | -0.016 |
| p dolce | 42.519 | 42.452 | -0.067 | 5.637 | 5.613 | -0.024 |
| mf cantabile | 52.946 | 52.995 | 0.049 | 7.260 | 7.250 | -0.010 |
| più f | 58.321 | 58.235 | -0.086 | 5.792 | 5.774 | -0.018 |
| rall. | 66.624 | 66.628 | 0.004 | -1.729 | -1.730 | -0.001 |
| p sub. | 78.045 | 78.067 | 0.022 | -1.625 | -1.634 | -0.009 |
| f | 84.249 | 84.261 | 0.012 | 7.260 | 7.250 | -0.010 |
| (p) | 94.401 | 94.321 | -0.081 | 5.626 | 5.612 | -0.013 |
| sempre pp | 102.707 | 102.722 | 0.015 | 6.787 | 6.785 | -0.003 |

All ten nuances are drawn (the witness used to draw only p and f); every
coordinate is within 0.1 sp. Absolute SVG y differs by a constant -4.31 sp
from the reference (first-system page placement, outside this change); x
differences come from notehead spacing. Tests: `dynamic_markup.rs` (3.x/4.x
reading), `dynamic_text.rs` (p dolce alignment, dolce centring, sempre pp two
glyphs after the text, omissions).

Limits: the generated Edwin subset carries no italic face, so SVG outlines
stay upright and advances are Roman; `<font>`, sub/sup, underline and strike
tags are not applied; a custom dynamic imported without markup is drawn as
one plain text block. Only single-line dynamic text is modelled.

## 82. Décalage `<offset>` des directions (engrave-offset)

Règle portée de MuseScore 4.7.4 (`dom/textbase.cpp:2970-2982`,
`rendering/score/textlayout.cpp:34-46`, `rw/read400/tread.cpp:329-334`,
`rendering/score/autoplace.cpp:76-120`, `style/styledef.cpp`) :

- Pour un texte, `<offset x y/>` remplace la position de style
  (`dynamicsPos*`, `staffTextPos*`, `expressionPos*`, `systemTextPos*`,
  `tempoPos*`, `rehearsalMarkPos*`, constantes `HARMONY_POS_*`) au lieu de s'y
  ajouter. `x` part de zéro ; le lecteur d'un attribut absent vaut `0`
  (`XmlReader::readPoint`, jamais la valeur du style).
- Le décalage entre dans la forme mesurée par l'autoplace : il est appliqué
  avant `autoplace_direction_run`, qui ne corrige `y` que si la forme décalée
  touche encore la skyline.
- `y` au-dessus se compte depuis la ligne du haut. La mesure contredit la
  consigne pour les éléments dessous : `TextLayout::layoutBaseTextBase` pose
  d'abord la base à `staffHeight` (4 sp), donc `<offset y="6"/>` sous la
  portée donne une ligne de base à 10 sp (encres MuseScore 8,263..10,835 sp),
  et non à 6 sp. C'est cette règle mesurée qui est portée.
- Un tempo sur le premier chordrest d'une mesure se déplace au-dessus de la
  time signature précédente (`TLayout::layoutTempoText`,
  `tlayout.cpp:5565-5576`) ; sans ce pas, le témoin Byrd plaçait « noire = 72 »
  sur la note. L'avance d'espace d'Edwin manquait aussi dans le texte général
  (`text_advance` retombait sur un demi-em), ce qui élargissait le tempo
  jusqu'au premier `p` ; elle vaut maintenant 278 unités en Edwin-Roman et
  287 en Edwin-Bold (les deux `hmtx` de `scoretk-smufl/fonts/edwin`).
- Pour une basse chiffrée, `<offset>` s'ajoute à sa position
  (`FiguredBass::getPropertyStyle`, `figuredbass.cpp:692`, n'emploie pas la
  règle des textes) avant l'autoplace, traits de prolongation compris en y.

Témoin `off.mscx` (3 mesures, encres en sp depuis la ligne du haut ; x pour le
tempo) — `avant` = ancien code, `après` = ce commit, `MuseScore` = rendu 4.7.4
`refcheck-1.svg` :

| Élément (décalage) | Avant | Après | MuseScore | Écart après |
| --- | --- | --- | --- | --- |
| Dynamic `mf` dessous, sans décalage | y 5,454..8,025 | 5,423..7,994 | 4,748..7,320 | +0,675 (autoplace/stem préexistant) |
| Dynamic `p` dessus, `y=-4` | y -6,285..-4,572 | -5,117..-3,317 | -5,111..-3,311 | -0,006 |
| Dynamic `f` dessous, `y=6` | y 11,453..14,024 | 8,251..10,822 | 8,263..10,835 | -0,012 |
| Dynamic `pp` dessus, `y=1.5`, note touchée | y -1,315..0,484 | -2,803..-1,003 | -2,797..-0,996 | -0,006 (autoplace voit le décalage) |
| Tempo `x=-3.5, y=-3.2` | x 34,514..41,029 ; y -8,085..-5,943 | x 34,514..40,086 ; y -5,117..-2,974 | x 34,526..41,214 ; y -5,540..-2,968 | y bas -0,006 ; haut +0,423 (symbole Leland Text), largeur -1,128 (em lyrique, §50/59) |
| StaffText `x=1.5, y=-3.5` | y -6,114..-4,400 | -5,031..-3,403 | -5,026..-3,397 | -0,005 |
| Expression `x=1, y=-4.5` | y -7,057..-5,429 | -6,059..-4,431 | -6,054..-4,426 | -0,005 |
| SystemText `x=1, y=-5` | y -7,571..-5,943 | -6,574..-4,945 | -6,483..-4,940 | haut -0,091, bas -0,005 |
| RehearsalMark `A`, `x=1.5, y=-4` | y -13,398..-10,913 | -5,974..-3,489 | -6,740..-3,311 | ligne de base -4 ; cadre plus petit (em lyrique) |
| RehearsalMark `B`, `x=-1, y=-3` | y -6,971..-4,486 | -4,945..-2,460 | -5,712..-2,282 | cadre plus petit ; centre x +1,13 (espacement) |
| Tempo `B`, même segment `y=-3` | x 69,743..77,543 ; y -6,971..-4,743 | x 68,714..75,572 ; y -4,945..-2,803 | x 68,134..76,194 ; y -5,283..-2,711 | x gauche +0,58, droite -0,62 (largeur) ; à droite du repère |
| Byrd, « noire = 72 » `(-3.55, -3.27)` | x 4,514..12,263 ; y -10,338..-8,054 | x 0,759..7,434 ; y -5,559..-3,051 | x 0,792..7,082 ; y -5,977..-3,274 | à gauche du premier `p` (7,564..9,195) de 0,13 sp et sur sa ligne ; largeur +0,35 |

Limites / ce qui reste faux :

- Une nuance dessous sans décalage reste 0,67 sp plus bas qu'en 4.7.4
  (`mf` du témoin) : écart préexistant d'autoplace/skyline des hampes, non
  touché par ce changement ; le `p` dessus sans décalage a encore 0,09 sp de
  bas d'encre.
- Tempo et repères sont dessinés à l'em lyrique et le symbole de métronome
  avec le contour « Leland Text » (départ délibéré, §50.1/§59) : leur largeur
  et leur hauteur diffèrent du style 4.7.4, pas leur ligne de base ni leur x
  de référence. Le repère `B` reste 1,1 sp à droite du repère MuseScore
  (espacement horizontal antérieur).
- `skylineMinHorizontalClearance` (0,25 sp) n'est toujours appliquée qu'aux
  repères dans `autoplace_direction_run` : une sonde avec un SystemText voisin
  montre MuseScore empilant un tempo au-dessus alors que le nôtre le laisse
  sur la ligne. Hors décalage, non corrigé.
- L'« harmonie » de grille LilyPond reste inchangée (aucun décalage dans ces
  entrées) ; seule la résolution d'un `<offset>` explicite d'Harmony utilise
  le même remplacement.
- Dans `directions_tempo.rs`, le témoin « repère à offset négatif au-dessus
  d'un silence multi-mesures » portait `y=0` ; comme `readPoint` donne 0 pour
  un `y` absent et que 0 remplace désormais `rehearsalMarkPosAbove` (-2 sp),
  le repère quitte la ligne du tempo. Le test fixe maintenant `y=-2` (valeur
  du style) pour isoler le décalage x ; les valeurs attendues sont inchangées.

## 83. One-measure repeats and the repeat sign (engrave-measure-repeat)

Port of MuseScore 4.7.4 `TLayout::layoutMeasureRepeat`
(`tlayout.cpp:3818-3903`, `:3890-3900`) and
`MeasureLayout::layoutMeasureElements` (`measurelayout.cpp:1473-1514`).

- When `Measure::measure_repeat` has `count == 1` for an engraved staff, the
  copied chords/rests of that staff are not engraved in that measure
  (`read/measure_repeat.rs:80-102` keeps them in the model for exports). One
  `repeat1Bar` glyph replaces them (`crates/scoretk-engrave/src/measure_repeat.rs`).
- The sign is centred horizontally like a full-measure rest: from the right
  edge of the measure header to the measure end
  (`measurelayout.cpp:1473-1479, 1501-1514`, `rests::full_rest_x`). Vertically
  its origin is `floor(middleLine / 2) * lineDistance * spatium + offset`,
  `offset = (-bbox.top - bbox.bottom) / 2` (`tlayout.cpp:3888-3898`,
  `StaffType::middleLine()` in `stafftype.cpp:159-162`): on a five-line staff
  the glyph is centred on the middle line. Its size follows `staff_mag` like a
  rest (`measurelayout.cpp:1502`, `tlayout.cpp:3898`). The default style has no
  number (`mrNumberSeries` and `oneMeasureRepeatShow1` both false,
  `style/styledef.cpp:232,235`).
- Copied annotations are dropped when they equal (`PartialEq`) an
  annotation of the same staff at the same offset in the previous measure;
  an annotation of the repeated measure itself (rehearsal mark, tempo) stays.
  Copied spanners (entirely inside the repeated measure with a twin shifted by
  the measure length in the previous measure) are dropped from the curve,
  hairpin, line, glissando and volta passes. Skipped notes leave no tie,
  beam, tuplet, lyric or accidental (`read/measure_repeat.rs:104-153`).
- `omitted_elements` no longer reports `measure-repeat` for `count == 1` and
  does not list the content replaced by the sign as omitted.
- Limit: `count` 2 and 4 (`repeat2Bars`/`repeat4Bars`, centred on the
  following bar line, `measurelayout.cpp:1493-1499`) are not handled; they keep
  the previous behaviour (copied content engraved and `measure-repeat` listed
  as omitted).

## 84. Saut de section : fin de système et premier système (engrave-section)

Règles portées de MuseScore 4.7.4 :

- `collectSystem` (`rendering/score/systemlayout.cpp:252-262`) :
  `lineBreak = pageBreak || lineBreak || sectionBreak`. Le modèle stocke le
  saut sur la mesure qui suit (`Measure::section_break_before`) ; l'atome de
  la mesure couverte (ou du dernier sous-mesure d'un MMRest,
  `measurelayout.cpp:277`) porte donc `section_break` vrai quand la mesure
  suivante a `section_break_before`. `ignore_encoded_breaks` ignore aussi la
  section, comme les sauts de ligne/page.
- `shouldBeJustified` (`systemlayout.cpp:459-489`, surtout `:469-471`) :
  sous `lastSystemFillLimit`, un système dont la dernière mesure porte un
  saut de section n'est pas justifié même si une mesure suit.
- « Premier système » : `LayoutContext::firstSystem()` (`layoutcontext.h:293`)
  est posé à chaque `collectSystem` depuis le `sectionBreak()` de la mesure
  précédente (`systemlayout.cpp:113,122`) ; il pilote les noms longs et le
  retrait (`:115-119, :133, :169, :398, :2115`), et l'exemption
  `dontHideStavesInFirstSystem` (`:385`, `:690-691`). `SystemPlan::first_system`
  porte cette information. Les propriétés du `LayoutBreak` valent `true` par
  défaut (`dom/layoutbreak.cpp:60-64` appelle `resetProperty`, puis
  `propertyDefault` renvoie `true` pour `startWithLongNames` et
  `firstSystemIndentation`, `:203-216`) ; le modèle ne les conserve pas par
  saut : on prend ces défauts, limite à lever si les fichiers en portent.
- Restent sur « début de la partition » : le cadre de titre et le premier
  système de page (`pagelayout.cpp:170-173` utilise le système précédent de la
  page, pas `firstSystem()`), et le `ragged` LilyPond (`breaking.rs`, reste
  `first == 0`).
- Numéros gravés (`MeasureLayout::adjustMeasureNo`,
  `rendering/score/measurelayout.cpp:1189-1203`) : `measureNo += m->noOffset()`,
  puis `m->setNo(measureNo)`, puis `++measureNo` sauf mesure irrégulière
  (`exclude_from_numbering`), puis remise à `0` si le saut de section porte
  `startWithMeasureOne` (vrai par défaut : `resetProperty` à
  `dom/layoutbreak.cpp:62`, `propertyDefault` à `:212-213`). Le modèle porte le saut sur la mesure suivante
  (`section_break_before` / `section_keeps_numbering`) : le reset s'applique
  avant l'`number_offset` de cette mesure. `MeasureAtom::numbering` est un
  `i32` (`Measure::no()`, 0-based, peut être négatif) ; `ordinal` et les
  identifiants stables ne changent pas. La plage des silences multiples et le
  libellé de système emploient `numbering.saturating_add`, et le libellé
  négatif est dessiné (`no()+1`).

Contrôle `tests/corpus/v4/repeat66.mscx` (saut de section sur la 5e mesure) :
deux systèmes de 5 mesures. Largeurs en sp (nous / référence MuseScore
4.7.4) :

| Système | Largeurs nous | Largeurs référence |
| --- | --- | --- |
| 1 | 23.69 18.91 17.20 17.99 18.12 | 24.0 18.7 17.2 18.0 18.1 |
| 2 | 21.72 19.40 17.69 18.48 18.61 | 22.2 19.2 17.7 18.4 18.6 |

La mesure qui suit le saut porte maintenant `numbering = 0` (numéro 1),
comme la référence (`repeat66.ref.musicxml:222`, `<measure number="1">`). Le
style `showMeasureNumberOne=1` de `repeat66.mscx` et le choix des mesures
numérotées sont portés depuis § 87 (les règles de numérotation ci-dessus ne
changent pas).

Tests : `breaking::tests::a_section_break_ends_the_system`,
`::a_short_system_ended_by_a_section_is_not_justified`,
`::ignored_encoded_breaks_ignore_the_section_break`,
`atoms::tests::measure_number_restarts_at_one_after_a_section_break`,
`::a_section_break_can_keep_the_measure_numbering`,
`::measure_number_offset_is_added_and_can_be_negative`,
`layout::tests::negative_measure_number_is_drawn_with_its_sign`, et
`tests::a_system_after_a_section_break_uses_long_instrument_names` (lib.rs).

## 85. Signes de rappel en fin de système, armure non redoublée

Règles portées (MuseScore 4.7.4, `src/engraving/`) :

- **En-tête** (`measurelayout.cpp:2597-2685`, `addHeaderKeySig`) : l'armure
  placée au début de la mesure qui ouvre un système *devient* celle de
  l'en-tête, elle n'est plus redessinée dans la mesure (`system_header.rs`).
  La métrique n'est pas générée en en-tête, donc pas de doublement pour elle.
- **Rappel d'armure et de métrique** (`measurelayout.cpp:1591-1749`,
  `2774-2810`, module `courtesy.rs`) : après la barre de la dernière mesure du
  système, armure puis métrique de la mesure suivante. Conditions :
  `genCourtesyKeysig` / `genCourtesyTimesig`, `showCourtesy` du signe
  (`<showCourtesySig>`), pas de saut de section (`LayoutBreak::showCourtesy`
  faux par défaut, `layoutbreak.cpp:55`), une mesure suivante. Barre double
  selon `keySigCourtesyBarlineMode` (défaut : double avant un rappel) et
  `timeSigCourtesyBarlineMode` (défaut : simple), seulement à la place d'une
  barre simple. Marge finale `systemTrailerRightMargin` 0,5 sp
  (`styledef.cpp:188`).
- **Bécarres** (`tlayout.cpp:3503-3606`, `key_naturals.rs`) : affichés si
  `keySigNaturals != NONE` ou si la nouvelle armure est do majeur / la mineur
  (`t1 == 0`), et si l'ancienne armure n'est pas vide et que les deux armures
  gardent le même signe ou que `keySigShowNaturalsChangingSharpsFlats` est
  vrai. Ce sont les altérations de l'ancienne armure moins celles déjà
  employées par la nouvelle du même signe (`key2accidentals`). Ordre : avant
  la nouvelle armure si `BEFORE` ou changement de signe, après si `AFTER` et
  même signe. La règle vaut pour l'armure de mesure, l'en-tête et le rappel ;
  l'en-tête ne dessine des bécarres que si aucun rappel ne les a annoncés
  (`prevTrailerCourtesy`). `keySigNaturals` vaut NONE par défaut
  (`styledef.cpp:711`, enum `types.h:1013-1017`),
  `keySigShowNaturalsChangingSharpsFlats` vrai (`styledef.cpp:712`) ; les
  fichiers 1.x reçoivent BEFORE (`legacy-style-defaults-v1.mss:418`), les
  suivants NONE. Dessin et largeurs (mesure, en-tête, rappel) passent par
  `key_naturals::Rule::plan` et `key_naturals::key_width`.
  Témoins : `voices` mesure 7 (un dièse vers trois bémols) ne dessine plus que
  trois bémols comme la référence ; `copypaste_parts` mesure 3 garde ses
  quatre bécarres ; `keysig_78216` aucun bécarre ; `layout_elements` garde
  son rappel d'armure.
- **Clefs** (`segmentlayout.cpp:42-48`, `clef.cpp:110-117`) : tout changement
  de clef est à `smallClefMag` 0,8 ; la clef de fin de système est retirée
  sans `genCourtesyClef` / `<showCourtesyClef>`, et toujours après la dernière
  mesure ou avant un saut de section (`setClefSegVisibility`,
  `measurelayout.cpp:1751-1809`).

La largeur du rappel (ou la place rendue par une clef retirée) entre dans le
choix de la coupure pour la seule mesure candidate à terminer le système
(`systemlayout.cpp:176-190, 225-240, 400-408`).

`keysig_78216` n'a aucun rappel en référence : les sauts de section sont portés
par les `<HBox>` qui suivent, et `Measure::sectionBreakElement()`
(`dom/measure.cpp:2082-2095`) les inclut.

Limites :

- une métrique identique à celle en vigueur n'est pas regravée par le
  graveur, donc pas rappelée non plus ;
- une clef placée au tick 0 de la mesure suivante (et non à la fin de la
  précédente) n'est pas traitée comme rappel (`clefSeg` de repli,
  `measurelayout.cpp:1762-1764`) ;
- `clef-1` : MuseScore dessine la clef d'en-tête puis la petite clef placée au
  tick 0 ; nous ne dessinons que la seconde, en en-tête et en grand
  (`initial_clef`, antérieur à ce lot) ;
- la lecture 3.x (`read302`, armure) traite une balise `showCourtesy` comme
  `isCourtesy`, que 4.7.4 ne lit pas ; non modifié ;
- les armures personnalisées (`KeySig::isCustom`, `tlayout.cpp:3494-3600`)
  ne sont pas portées par le graveur ; seuls les bécarres des armures
  tonales suivent la règle.

## 86. Cadres horizontaux (`<HBox>`, engrave-hbox)

Règle (C++ 4.7.4) :

- largeur d'un cadre = `boxWidth + topGap + bottomGap` en spatium de la
  partition (`box.cpp:71-74`) ; largeur par défaut 5 sp, 0 pour les fichiers
  2.x (`read206.cpp:3157-3165`) ; il n'est jamais étiré par la justification
  (`horizontalspacing.cpp:60-135`) ;
- les portées, rattachées aux mesures, ne sont pas tracées sous le cadre : en
  tête de système, portées, crochets et barre initiale sont décalés, les noms
  d'instruments non ;
- un cadre portant un saut de ligne, de page ou de section clôt le système de
  la mesure précédente (`systemlayout.cpp:165-263`) ; un cadre sans saut est
  placé par la coupure comme une mesure ;
- après un cadre au milieu d'un système : barre initiale
  (`systemlayout.cpp:2186`) ; en-tête de système (clef, armure) et crochets
  seulement si `createSystemHeader`, vrai par défaut
  (`systemlayout.cpp:165-200, 420-442`) ;
- un cadre qui suit directement un `VBox`/`TBox` n'entre pas dans le système
  précédent (`systemlayout.cpp:199-204, 308`) ; s'il porte un saut, il n'ajoute
  aucune largeur, seuls ses sauts sont gardés.

Modèle : `Engraving::horizontal_frames` (`model/frames.rs`), chaque cadre
donnant l'indice de la mesure qui le suit ; pas de fausse mesure, exports
MusicXML/MIDI inchangés. Lecture 2.x, 3.x, 4.x ; l'export `.mscx` réécrit les
cadres. Graveur : `scoretk-engrave/src/frames.rs`.

Mesures (abscisses des portées, référence MuseScore 4.7.4 en largeur 9924) :
`moonlight` p. 1-2 et `keysig_78216` p. 1 concordent à une unité près ;
`layout_elements` : le décalage de tête (842) concorde ; `partExclusion` :
largeur du cadre exacte (414), position 115 unités plus à gauche, écart de
répartition des mesures présent aussi sans le cadre. Les 102 rendus (pages 1
et 2) des fichiers du corpus sans `HBox` sont identiques à l'octet à ceux de
`8acdcd14`.

Limites : les sauts de page portés par un `VBox` ne sont pas appliqués
(`testBreaksPage` : 3 pages contre 5) ; `sizeSpatiumDependent = 0` ignoré ;
cadres à l'intérieur d'un silence multimesure ignorés ; un cadre ne forme
jamais seul un système ; un cadre à saut qui déborde reste dans le système ;
`FBox` non traité.

Tests : `crates/scoretk-engrave/tests/frames.rs`,
`crates/scoretk-musescore-export/tests/hbox.rs`.

## 87. Numéros de mesure selon le style (engrave-measure-numbers)

Règles portées de MuseScore 4.7.4 :

- **Style** (`style/styledef.cpp:467-471, 1215-1231`) :
  `showMeasureNumber` (vrai), `showMeasureNumberOne` (faux),
  `measureNumberInterval` (5), `measureNumberSystem` (vrai),
  `measureNumberPlacementMode` (`ABOVE_SYSTEM`, noms XML `above-system`,
  `below-system`, `on-so-staves`, `on-all-staves`, `types/typesconv.cpp:
  3382-3397`), `measureNumberHPlacement` (`LEFT`, `AlignH` en 4.6+),
  `measureNumberVPlacement` (`ABOVE`), `measureNumberAlignToBarline` (vrai),
  `measureNumberPosAbove` `(0,-2 sp)`, `measureNumberPosBelow` `(0,2 sp)` et
  `measureNumberMinDistance` (0.5 sp). Lues dans `StyleSettings::set_value`,
  écrites par `stylewrite.rs`, couvertes par `style_round_trip.rs`. Lecture
  des clés héritées (`style/style.cpp:461-464, 601-612, 620-622, 656-664`) :
  `measureNumberOffset` (avant 4.4) = `measureNumberPosAbove`,
  `measureNumberAllStaves`/`measureNumberAllStaffs` = `ON_ALL_STAVES` ou
  `ABOVE_SYSTEM`, `measureNumberHPlacement` entier avant 4.6 (0 gauche,
  1 centre, 2 droite ; non-gauche désactive `alignToBarline`).
  **Alignement horizontal avant 4.60** : `measureNumberAlign`
  (`center,baseline` dans v1/v2/v3, `left,baseline` dans v302/v450 et
  `styledef.cpp:1221`) devient `measureNumberPosition` par
  `compat::CompatUtils::setPositionStylesFromAlign`
  (`rw/compat/compatutils.cpp:970-983`) puis, si cette position est
  `HCENTER`, `measureNumberHPlacement` devient `HCENTER`
  (`style/style.cpp:656-664`), **après** toutes les clés et sans toucher
  `measureNumberAlignToBarline`. D'où les défauts hérités HCenter pour les
  versions qui emploient `legacy-style-defaults-v1/v2/v3` (≤ 3.01) et Left
  pour v302 et au-delà ; `style_legacy.rs` porte `measureNumberAlign`
  `center,baseline` dans `UP_TO_301`. À partir de 4.60 `measureNumberAlign`
  et `measureNumberPosition` n'ont plus d'effet sur le placement. Un fichier
  3.01 relu puis écrit en 4.x garde `measureNumberHPlacement` centré.
- **Mode propre à la mesure** (`dom/measure.cpp:615-625`) :
  `<measureNumberMode>` (0 `AUTO`, 1 `SHOW`, 2 `HIDE`, lu par
  `read460/measureread.cpp:122-123`, `read400/measurerw.cpp:131-132`, écrit
  par `write/measurewrite.cpp:70` seulement s'il diffère d'`AUTO`). Le champ
  `Measure::measure_number_mode` est recopié dans `MeasureAtom` ; le
  calculateur MusicXML n'en dépend pas.
- **Sélection** (`Measure::showMeasureNumberInAutoMode`,
  `dom/measure.cpp:556-599`, `showMeasureNumber`, `:615-625`) :
  `SHOW` affiche toujours, `HIDE` jamais ; `AUTO` donne faux si
  `showMeasureNumber` est faux ou si la mesure est irrégulière
  (`exclude_from_numbering`, `<irregular>`), puis :
  première mesure de section (`isFirstInSection`) → `showMeasureNumberOne` ;
  si `measureNumberSystem`, première mesure du système (ou mesure après une
  mesure irrégulière en tête de système) ; sinon intervalle : toutes si 1,
  sinon `(no()+1) % interval == (showOne ? 1 : 0)`. Le calcul de
  `numbering` reste celui de § 84 (saut de section, `noOffset`, mesures
  exclues) ; rien n'est refait ici. Dans le graveur à atomes,
  `section_break` d'un atome porte le saut de la mesure suivante, et
  `MeasureAtom::measure_number_mode` porte le mode.
  Limite de représentation : un extrait d'un seul atome non numéroté
  (`numbering != 0`) est traité comme appartenant à un système ultérieur (les
  tests historiques du graveur passent un atome isolé), et la suppression
  `prevMeasure->irregular() && prevMeasure->isFirstInSection() && interval != 1`
  n'est appliquée que hors `measureNumberSystem` pour conserver le défaut
  « numéro en tête de chaque système sauf la mesure 1 » (un anacrouse en tête
  de partition ne fait pas disparaître le numéro du système suivant).
- **Portée porteuse** (`MeasureLayout::layoutMeasureNumber`,
  `rendering/score/measurelayout.cpp:1323-1353` et
  `Staff::shouldShowMeasureNumbers`, `dom/staff.cpp:235-253`,
  `MeasureNumber::isSystemObjectBelowBottomStaff`, `dom/measurenumber.cpp:
  62-66`) : `ABOVE_SYSTEM` pose le numéro sur la première portée visible,
  `BELOW_SYSTEM` sur la dernière visible, en dessous,
  `ON_SYSTEM_OBJECT_STAVES` comme `ABOVE_SYSTEM` (le drapeau par portée
  `m_showMeasureNumbers` n'est pas dans le modèle), `ON_ALL_STAVES` sur chaque
  portée visible avec `measureNumberVPlacement` (au-dessus ou au-dessous).
- **Position** (`MeasureNumberLayout::layoutMeasureNumber`,
  `rendering/score/measurenumberlayout.cpp:33-154`) : ancrage horizontal
  `LEFT`/`HCENTER`/`RIGHT` sur l'origine de la mesure quand
  `alignToBarline` est vrai (la barre de début explicite n'étant pas un
  segment de l'atome, on prend le repli C++ `setPosX(0)`), sinon gauche =
  début du premier accord/silence (après l'en-tête de système), centre =
  milieu de `getMeasureStartEndPos`, droite = fin de la zone avant la barre.
  Verticalement : au-dessus, ancre calée pour que le défaut historique
  (`measureNumberPosAbove` = -2 sp → haut d'encre à `staff_y - 3 sp`, soit une
  base ~1.82 sp au lieu de -2 sp dans la référence) reste **identique**, les
  autres valeurs décalant de `posAbove - (-2 sp)` ; au-dessous,
  `staff_top + staff_height + posBelow`, plus 2 sp sur une portée à une ligne.
  Le test `measureNumberHPlacement=1`/`center` avec
  `alignToBarline=false` et le test `(on-all-staves, v=1)` confrontés à
  MuseScore 4.7.4 donnent les mêmes abscisses/oronnées à 0.1 sp près.
- **Limites** : `refBarlineSegment` (barre de début de mesure) et
  `checkBarlineCollisions` ne sont pas modélisés (pas d'atome de barre de
  début) ; `Autoplace::autoplaceMeasureElement` (collision verticale avec la
  notation et les voltes, `measureNumberMinDistance`) n'est pas porté : la
  référence de `repeat66`/`repeat65` relève de 0.72 sp le dernier numéro de
  système qui chevauche une volte ; notre numéro reste à la position par
  défaut. `measureNumberMinDistance` est lu/écrit mais inutilisé.

Mesures sur les témoins (page 0, coordonnées en espaces par rapport au bord
de portée ; nous vs MuseScore 4.7.4) :

| Fichier | Numéros (nous / réf.) | Abscisses des débuts de mesure (nous / réf.) |
| --- | --- | --- |
| `v4/repeat66.mscx` | 10 / 10 (`1..5` par système) | 1er système 0, 23.69, 42.78, 59.98, 78.89 / 0.01, 23.71, 42.64, 59.86, 77.07 |
| `v4/repeat65.mscx` | 5 / 5 (`1..5`) | 0, 23.69, 42.78, 59.98, 78.89 / 0.01, 23.71, 42.64, 59.86, 77.07 |
| `v3/repeat01.mscx` | 6 / 6 (`1..6`) | 0, 22.82, 40.78, 58.56, 74.63, 90.71 / -0.22, 23.37, 40.43, 57.37, 74.42, 90.24 |

Écarts restants : largeurs cumulées de mesures déjà connues (§ 84, ~0.1 à
1.8 sp sur le 5e numéro), base verticale par défaut à -1.82 sp au lieu de
-2 sp (calage historique conservé), autoplace des collisions non porté.

Tests : `crates/scoretk-engrave/tests/measure_number_style.rs`
(`default_draws_each_system_start_except_measure_one`,
`interval_one_without_system_numbers_every_measure`,
`interval_five_without_system_numbers_every_fifth_measure`,
`show_measure_number_zero_hides_automatic_numbers_only`,
`show_measure_number_one_prints_the_first_measure`,
`measure_mode_show_and_hide_override_the_style`),
`style_legacy.rs::measure_number_rules_match_the_legacy_defaults`,
`read4xx::style::tests::measure_number_align_before_460_centres_the_placement`,
`read302::credits::tests::measure_number_align_des_fichiers_3x`,
`style_round_trip.rs::le_mode_de_numero_de_mesure_survit_a_l_aller_retour` et
`style_round_trip.rs::un_fichier_301_relu_puis_ecrit_en_4x_garde_le_numero_centre`.
Contrôle rendu : moonlight/timesig-05/voices centrés comme
`oracle-base10/ours/<nom>-<page>.svg`, signe-trilles et repeat66 à gauche
comme les références 4.7.4.

## 88. Volta brackets

Port of MuseScore 4.7.4 `Volta::linePos` (`dom/volta.cpp:343-422`),
`TLayout::layoutVoltaSegment`, `layoutTextLineBaseSegment`,
`layoutSystemSLine`, `voltaMidEndSegmentStartX` (`tlayout.cpp:6498-6525,
6676-6780, 5735-5975`), `SystemLayout::layoutVoltas` (`systemlayout.cpp:952-983`)
and `Autoplace::autoplaceSpannerSegment` (`autoplace.cpp:202-272`) in
`crates/scoretk-engrave/src/volta.rs` (`attach`, `place_system`). `layout.rs`
only calls `volta::place_system`.

Rules:

- A volta is a system decoration attached once, on the top visible staff, in
  every measure it spans. Each system draws one segment: `SINGLE`, `BEGIN`,
  `END` or `MIDDLE`. Consecutive voltas of one staff whose end/start ticks
  meet share the outermost y (`AlignmentLayout::alignItemsGroup`), after
  individual autoplace.
- Horizontal ends follow `Volta::linePos`: a start on a bar line after the
  previous measure is the bar's right edge minus half `voltaLineWidth`;
  after an end-repeat bar the start is its right edge (minus `endBarWidth`
  when `voltaAlignEndLeftOfBarline` is set); at a system start without a
  repeat it is the first chord/rest segment minus `barNoteDistance` plus half
  a line width; a start on a repeat sign at a system start is the bar left
  edge plus half a line width; `voltaAlignStartBeforeKeySig` moves a
  non-bar-line start to the key-signature segment plus its first symbol's
  `cutOutNW`. An end on a normal bar is its left edge plus half a line width,
  on an end-repeat bar adds the repeat-dot width and
  `repeatBarlineDotSeparation`; at a system end it stops half a line width
  before the bar right edge. A segment continuing on the next system stops at
  `endingXForOpenEndedLines` (last bar line left edge minus
  `lineEndToBarlineDistance`). `voltaMidEndSegmentStartX` starts continuation
  segments after the first measure's repeat/key header or one spatium after
  its last header segment.
- The line axis starts at `voltaPosAbove` (0,-3 sp) and autoplaces against
  the staff horizon with `voltaMinDistance` (1 sp). Voltas are laid out before
  rehearsal marks and tempo texts (`systemlayout.cpp:1328-1337`), so those are
  left out of the volta skyline. Hooks point down by `voltaHook` (2.2 sp, 1.9
  sp in 1.x–3.x), the line is `voltaLineWidth` (0.11 sp, 0.1 sp legacy); the
  begin hook exists only on `SINGLE`/`BEGIN` segments, the end hook only on
  `SINGLE`/`END` when closed.
- `layout.rs` splits the direction pass into `DirectionPhase::BeforeVolta`
  (dynamics, text, harmony, figured bass, hairpins, lines) and
  `DirectionPhase::AfterVolta` (rehearsal marks and tempo texts, after
  `volta::place_system`). The second pass builds its skyline from the items
  already drawn, voltas and lyrics included, so a tempo or rehearsal mark
  autoplaces above the bracket (`repeat68`: tempo fully above the volta; test
  `repeat68_tempo_clears_the_volta_bracket`). Repeat markers/jumps (`D.C.`,
  `Segno`) follow the voltas too (`systemlayout.cpp:1360`). On a system without
  a volta `DirectionPhase::All` keeps the previous single pass, byte for byte
  (`moonlight` unchanged); on lower staves of a system whose top staff carries
  a volta the same single pass is kept, the voltas living only on the top
  staff's skyline.
- The label is bold (`voltaFontStyle` bit 0), `voltaFontSize` 11 pt, left
  aligned at `voltaOffset.x` (0.6 sp, 0.5 legacy), baseline at
  `voltaOffset.y` (2.2 sp, 1.9 legacy) below the axis; it is drawn only on the
  segment where the volta starts.
- Style keys: `voltaPosAbove`, `voltaHook`, `voltaLineWidth`,
  `voltaFontSize`, `voltaFontStyle`, `voltaOffset` (x and y),
  `voltaAlignStartBeforeKeySig`, `voltaAlignEndLeftOfBarline`,
  `voltaMinDistance`; read/written in `scoretk-core/src/model/style.rs`,
  `scoretk-musescore-import/src/read/read4xx/style.rs`,
  `scoretk-musescore-import/src/read/read302/credits.rs`,
  `scoretk-musescore-export/src/write/stylewrite.rs` and the
  `style_round_trip` test. Legacy 1.x–3.x defaults (`voltaHook` 1.9,
  `voltaLineWidth` 0.1, `voltaOffset` 0.5,1.9) are in `style_legacy.rs`.

Measured against the 4.7.4 SVG references, relative to our own bar lines:

| File | Left offset | Right offset | Hook | Line | Axis vs reference |
| --- | --- | --- | --- | --- | --- |
| `repeat06` | half line width | -0.05 sp at repeat / -0.04 sp normal | 1.9 sp | 0.1 sp | -5.901 vs -6.016 sp |
| `repeat66` | half line width | -0.035 sp repeat / -0.055 sp system end | 2.2 sp | 0.11 sp | -6.230 vs -7.071 sp |
| `repeat68` | -1.195 sp from first note (ref -1.099) | bar right - half line width | 2.2 sp | 0.11 sp | -3.702 vs -3.711 sp |

The measure numbers now join the horizon (dev merge), lifting the axes from
-3 sp to the values above. `repeat06` is within 0.115 sp; `repeat66` still
differs by 0.84 sp because in the reference the `3x` TextLine (`TextLineSegment`,
not drawn here) pushes measure number 5 up, and the aligned volta group follows
the higher axis. In `repeat66` the `D.C.` jump sits above the second bracket
with the same clearance as the reference (0.53 sp against 0.56 sp).
`voltaAlignStartBeforeKeySig` accounts for the first key-signature glyph
without cancellations; it is covered by the style round trip but not by a
visible witness.

Limits: invisible spanners are not drawn, an empty label still draws its
bracket (without text), below-placement voltas are not modelled (`Volta` is
always above), dashed/dotted volta lines are not implemented, and the `3x`
TextLine horizon in `repeat66` is missing until the TextLine port lands. Files
without a volta keep their byte-identical render.

## 89. Beam direction before voice collisions

Why measures 4-6 of `moonlight` did not fit on one system: measure 5 was
2.57 sp wider than in MuseScore 4.7.4 (39.45 against 36.89, natural width).
Neither minimum widths nor polyrhythm: the whole chord of voice 1 was shifted
by head + 0.15 sp against the beamed triplet of voice 2, taken as down-stem
by voice parity although its `<Beam>` says `up`.

Rule: a beamed chord takes its beam's direction (`computeUp`,
`chordlayout.cpp:1564-1599`; `computeUpBeamCase`, `:1276-1285`;
`beamlayout.cpp:247-248`), and beams are built (`measurelayout.cpp:1041`)
before `layoutChords1` (`:1070`) compares the voices. Code:
`scoretk-engrave/src/beam_up.rs`, read by the atom stage. Test:
`scoretk-engrave/tests/beam_up.rs`.

Measures (oracle, 56 files): page 1 of `moonlight` breaks as MuseScore does
(1-2, 3, 4-6, 7, 8-10, 11); measure width mean error 2.100 → 1.728 sp, within
0.1 sp 148 → 150 of 365; pages with identical breaks 59/62 before and after.

Exposed by the change (the spurious shift hid them):

- No horizontal room is reserved for accidentals: in `moonlight` they are
  drawn on the bar line, and measures 6, 11, 12, 24, 25 are now 0.5-1.5 sp
  narrower than MuseScore's. So page 2 takes measure 25 on the system of
  23-24, which MuseScore does not: one page goes from identical breaks to
  different (page 1 goes the other way). Not ported
  (`accidentalslayout.cpp`).
- A shifted head widens its segment by the whole offset, even before a head
  that does not collide with it: measures 63 and 65 are 1.2 sp wider than
  before (3.0 sp off MuseScore).

Limits: only a written beam direction, within one measure; a beam without one
keeps the per-chord direction, and cross-measure beams are not resolved.

## 90. Vertical and text frames (engrave-vframe)

`<VBox>` and `<TBox>` are recorded in `Engraving::vertical_frames` (readers
3.x and 4.x/5.x) and laid out by `scoretk-engrave/src/vertical_frames.rs`.
`credits` and `tbox_texts` are unchanged: the other formats read those.

Rules and sources (MuseScore 4.7.4, `engraving/`):

- A frame is a system of its own (`systemlayout.cpp:199-204`); the atom
  before it gets a line break. An `HBox` left alone between two frames is a
  system without measures, with its page break.
- Default gaps: `topGap = systemFrameDistance`,
  `bottomGap = frameSystemDistance` (`dom/box.cpp:51-52`); frame padding 2 sp
  (`style/styledef.cpp:141-142`).
- Distances (`systemlayout.cpp:2900-2930`): frame to system
  `max(bottomGap, minTop + 2 sp)`, system to frame
  `max(topGap, minBottom + 2 sp)`.
- Frame to frame: the sum of the two gaps. The .474 C++ reads as a `max`, but
  the 4.7.4 binary measurably adds them (probes); the binary prevails.
- Pagination as for systems (`pagelayout.cpp:139-290`), no vertical stretch
  next to a frame (`pagelayout.cpp:535-541`, `verticalgapdata.cpp:87-93`); the
  space below a system without measures still stretches.
- `TBox` height: text height plus margins (`boxlayout.cpp:337-362`); an empty
  line is one ascent high (`textlayout.cpp:308-310`). Edwin: ascent 737,
  descent 263, line spacing 1.2025 em. `frameFontSize` is 10 pt since 4.0
  (`styledef.cpp:1433`), 12 pt in the legacy defaults.
- Measured, not found in the C++: a tempo or a volta above a system does not
  push it away from the frame above (`ignored_below_frame`).

Not laid out (title frame of the frameless layout kept, `TBox` reported as
`tbox-text` where it applies): screen mode (`scorehorizontalviewlayout.cpp:270-299`),
host page sizes, measure ranges, one system per page, and a lone leading
`VBox`.

Limits:

- `repeat65`/`repeat66`: MuseScore keeps the first system 2.16 sp lower, a
  distance that depends on the volta, jump and text line together; no rule
  derived.
- `VBox` autosize (3.02 and later), the `<offset>` of a frame text and line
  wrapping to the frame width are not applied.
- Before 3.02 MuseScore draws frame texts in FreeSerif; with Edwin the
  descenders differ by about 0.25 sp.
- Frameless pages still put their first system above `staffUpperBorder`
  (unchanged).

Measures (top staff line in sp, MuseScore / ours): `repeat01` 26.81/26.93,
`repeat06` 27.31/27.43, `repeat07` 26.81/27.06, `repeat11` 26.81/27.08,
`repeat20` 28.78/28.58, `repeat39` 26.81/26.93, `repeat68` 33.58/33.57,
`repeat65` 32.66/30.50; `testBreaksPage` 5 pages of 12.67 (both);
`testTboxWords1` 38.35, 38.35, 38.17 / 38.47, 38.47, 38.17; `keysig_78216`
12.67, 31.67, 51.59, 90.51 / 12.67, 31.67, 51.44, 90.20.

Tests: `crates/scoretk-engrave/tests/vertical_frames.rs`, and the unit tests of
`read302/vframe.rs` and `read4xx/vframe.rs`.

## 91. Text lines

Port of MuseScore 4.7.4 `TLayout::layoutLine` (`tlayout.cpp:4666-4754`),
`layoutTextLineSegment` / `layoutTextLineBaseSegment` (`:5643-6036`),
`TDraw::drawTextLineBaseSegment` (`tdraw.cpp:1769-1900`),
`SLine::linePos` (`dom/line.cpp:905-950`), `TextLine` (`dom/textline.cpp`),
`TextLineBase` (`dom/textlinebase.cpp`),
`CompatUtils::setTextLineTextPositionFromAlign`
(`rw/compat/compatutils.cpp:986-1000`), the text layout
(`rendering/score/textlayout.cpp:34-245`),
`SystemLayout::layoutSystemElements` / `processLines`
(`systemlayout.cpp:1272-1298, 1822-1910`) and the style `textLine*` /
`systemTextLine*` (`style/styledef.cpp:771-801, 1448-1464, 1968-1969`) in
`crates/scoretk-engrave/src/text_lines.rs` (`attach`, `place_system`).

Rules:

- Endpoints follow `SLine::linePos`: the start is the chord/rest segment at
  the start tick, the end is that segment minus one spatium, or on a measure
  boundary the end bar line's left edge minus one spatium. A boundary on a
  folded multi-measure rest maps to the visual measure covering it
  (`mmrest`). A line split by systems stops at `endingXForOpenEndedLines` on
  the beginning/middle segments and starts at the first chord/rest x on the
  continuation segments.
- `<Segment>` offsets (`offset`, `off2`) are read by read4xx (`TextLine` in
  `read4xx/textlines.rs`), stored in `TextLineInfo::segment_offsets` and
  written back by `twrite.rs`; `offset` replaces the styled offset (`(0,-1)`
  above, `(0,1)` below) and `off2.x` shifts the end (`mmrest`: 0.1064 sp).
  `<beginTextAlign>`/`<endTextAlign>` are parsed as `horizontal,vertical`
  (`Align`), default `left,center`; the horizontal alignment is also the text
  position (`setTextLineTextPositionFromAlign`).
- Texts are Edwin (10 pt style size, bold/italic from the end font). Tight
  ink bounds place them: horizontal `left`/`center`/`right`; vertical
  `center` centres the ink on the axis, `top`/`bottom`/`baseline` follow
  `layoutBaseTextBase1`. `gapBetweenTextAndLine` is 0.5 sp; the begin text
  shortens the line by its width (half for centre), the end text starts at
  `max(end, begin right + gap)` (offset by half its width when centred).
- The line is `textLineLineWidth` 0.15 sp, hooks `textLineHookHeight`
  1.5 sp; a straight hook is vertical, a 45 degree hook (`HookType` value 2,
  mapped to the model's `Hook90T`) is slanted 0.4 of its height, down above
  and up below. `lineVisible=0` draws only the texts. Solid and distributed
  dashed/dotted lines use `distributedDashPattern` (dash/gap 4 line widths).
- Placement: `textLinePosAbove` (0,-1) or `textLinePosBelow` (4 sp + (0,1)
  below the staff), then autoplace against the staff skyline with
  `textLineMinDistance` 0.7 sp. The skyline is the staff ink plus trills,
  dynamics, expressions and hairpins, **without** measure numbers, voltas or
  tempo marks (MuseScore lays text lines in `allOtherSpanners` before them);
  files without text lines keep the old path byte for byte.
- `repeat65`/`repeat66`: `lineVisible=0` with `endText` « 3x » and
  `endTextAlign center,center`; the text centre sits 1.880 sp left of the
  repeat bar's thin stroke and 1.486 sp above the staff line.
- `mmrest`: the text line spans the 3-measure MMRest to the system bar; its
  end is `bar left - 1 sp + 0.1064 sp`, its axis -3.227 sp from the staff top
  (0.7 sp above the MMRest number).
- `part-textlines`: three lines (`Staff/1`, `System`, `Staff/2`) with
  `endHookType 1`; the line ends 1 sp before the measure bar, the hook hangs
  1.5 sp down and the axis is -2.255 sp (1.5 hook + 0.7 distance + 0.055
  staff line).

Measured against the 4.7.4 SVG references, relative to our own bar lines
(tolerance 0.2 sp): `repeat65`/`repeat66` « 3x » centre -0.004..-0.005 sp
from the reference offset to the repeat bar, vertical 0.009 sp; `mmrest`
line end 0.001 sp, axis 0.002 sp, start 0.075 sp; `part-textlines` ends and
hooks within 0.01 sp of their bars, axis 0.002 sp, text gaps 0.5 sp.

Limits:

- Arrow hooks (`HookType` 4/5) are not drawn and stay in the `omitted`
  report; the T hook (value 3) is not distinguished from the model's
  `Arrow`; `diagonal` is not read (no witness draws a visible diagonal).
- Inline rich-text markup of begin/end texts is flattened to `plain()`;
  underline/strike and the font family (only Edwin) are ignored. Legacy
  1.x–3.x `textLineFontSize` 12 pt (10 pt from 3.02) and `textLineTextAlign`
  are not read from legacy styles.
- Dotted lines use the same distributed pattern with the tiny dash but are
  drawn as flat dashes (no round caps); hooks of dashed lines are solid.
- Text lines are laid out after all dynamics/expression directions of the
  system (including harmony/staff text, whereas MuseScore lays them later);
  the carried `chordChanges` label is excluded from their skyline.
- Existing horizontal spacing differences remain: on `part-textlines` our
  measures are 0.16 sp wider than the reference, so a start point spanning
  two measures is 0.37 sp from the reference relative to the *end* bar
  (0.13 sp relative to its own start bar).

## 92. Slur collision avoidance

Port complet de l'évitement de collisions des liaisons d'expression
(`SlurTieLayout::computeBezier(SlurSegment*)`, `avoidCollisions` et leurs
auxiliaires) dans `crates/scoretk-engrave/src/slur_collisions.rs`.

- **Source** (`rendering/score/slurtielayout.cpp:888-1476, 2723-2887`) :
  `adjustEndPoints` (recadrage des extrémités hors des marges de lignes de
  portée) avant et après la boucle ; repère tourné, `computeShoulderHeight`,
  points de contrôle par défaut ; `avoidCollisions` : 20 points le long de la
  Bézier de dégagement (`computeArcClearance`), 19 rectangles en sections
  gauche/milieu/droite, 30 itérations au plus, itérations paires qui
  déplacent les points de contrôle (`SHAPE_PREFER_CENTER_FACTOR` 2),
  impaires qui déplacent les extrémités (`computeAdjustmentBalance`,
  `computeAdjustmentStep`, réduction d'inclinaison à 5° au-delà de 8 sp),
  puis les deux règles « non-ugliness » (hauteur relative et tangente).
  `getSegmentShapes`/`getSegmentShape` : segments de la liaison (premier
  `ChordRest` du système si l'extrémité est coupée par un saut de système,
  dernier segment sinon), exclusions (éléments du `startCR`, articulations du
  `endCR`, autres voix au même tick, voix intérieures, altérations
  d'ornement des extrémités, éléments déplacés sur une autre portée),
  `addMinClearanceToShapes` (note 0,4 sp, articulation/ornement 0,2 sp, reste
  0,1 sp, sans marge sur les éléments dont le parent est le `ChordRest`
  d'extrémité) et `hasArticulationAbove` (signe non proche ou ornement du
  côté de la liaison). L'arithmétique est en `f64` avec seulement
  `+ - × ÷` (racine par Newton), donc identique sur toutes les plateformes.
- **Ancres** (`slurPos`, `slurtielayout.cpp:568, 704`) : le curseur de
  `resolve` (`curves.rs`) plaçait les extrémités côté tête au bord du
  glyphe (`head_right`/`head_left`) et à 0,5 sp du centre ; il les place
  maintenant au centre de la tête (`hw / 2 + bboxXShift`,
  `dom/note.cpp:1102-1106`) et à 0,9 sp, comme la référence 4.7.4. Les
  liaisons de prolongation gardent leur code (bords et 0 sp) et restent
  inchangées à l'octet.
- **Obstacles** : les boîtes viennent des `DisplayItem` déjà posés pour le
  système (têtes, altérations, points, hampes à leur largeur, crochets,
  silences, trémolos) et des signes déjà placés (`EventSigns`, articulations
  et ornements) ; les hampes déplacées sur une autre portée sont ignorées
  comme dans `Segment::createShape(staffIdx)`. Les ligatures ne sont pas
  dans `Segment::staffShape` en 4.7.4 : elles ne sont volontairement pas
  ajoutées. Quand la liste d'affichage est vide (tests unitaires directs de
  `place_system`), têtes et hampes sont reconstruites depuis les atomes.
  Le résultat est rendu dans le `DisplayItem::Curve` de la liaison : la
  ligne d'horizon, le dégagement des articulations (`clear_slurs`) et
  `PlacedSlur` voient donc les extrémités déplacées.
- **Limites** : les liaisons (formes de `Tie` de `getSegmentShape`), la
  seconde portée des liaisons croisées (`crossStaffSlur`), les boîtes des
  clefs/chiffres de mesure/armures et la magnitude de portée ne sont pas
  prises en compte ; `stemFloated` et `isEndPointsEdited` sont supposés
  faux (pas de poignées éditées dans le modèle). L'inclinaison des hampes
  est celle du graveur : sur les arpèges cross-staff des mesures 31, 32 et 34
  de `moonlight`, nos hampes/ligatures sont plus hautes que celles de
  MuseScore 4.7.4, ce qui décale un peu la courbe.
- **Mesures** (`arcs.py`, témoins moonlight pages 1-5, signe-articulations,
  timesig-05) : médiane d'écart de profondeur 0,09 sp (contre 0,73 avant) ;
  sur les liaisons de longueur concordante à 2 sp près, il reste trois
  écarts > 0,5 sp : mesures 31 et 32 de `moonlight-3` (1,00 et 0,78 sp) et
  la longue liaison de la mesure 34 (0,68 sp), tous dus aux hampes/ligatures
  plus hautes ci-dessus ; `signe-articulations` 1,09/1,06 et -1,32/-1,33 sp,
  `timesig-05` 2,70/2,79 sp. Les `Tie` sont inchangées à l'octet.
- **Tests** : `crates/scoretk-engrave/tests/slur_collisions.rs` (liaison
  sans obstacle à l'octet, obstacle au milieu qui approfondit la courbe,
  obstacle à gauche qui relève l'extrémité, liaison vers le bas symétrique) ;
  `curves.rs` : ancres côté tête et dégagement d'une hampe intermédiaire
  adaptés aux règles citées.

## 93. Accidental stacking and spacing (engrave-accidentals)

Rule, in two parts (MuseScore 4.7.4):

- Stacking (`src/accidentals.rs`, `rendering/score/accidentalslayout.cpp`): the
  accidentals of all chords of one tick on a staff are ordered and stacked into
  columns, kerning on the SMuFL cut-outs. `accidentalDistance` is read from the
  style (0.25 sp, 0.22 in legacy defaults).
- Spacing (`src/side_shapes.rs`, `horizontalspacing.cpp:1216-1283`,
  `paddingtable.cpp:57-152, 246`): accidentals are on the left side of their
  segment and count only against what precedes at the same height (0.1 sp
  vertical clearance). Their width is no longer added to the right of the head.
  A measure opening on a sign puts its left edge `barAccidentalDistance` after
  the bar line (`horizontalspacing.cpp:1185-1215`). A head offset by a voice
  collision widens its own shape instead of the whole segment. Minimum and drawn
  widths go through the same atoms.

Measures on `moonlight` (sp): page 1 system widths are all within 0.3 of the
reference; page 2 measures 1-10 within 0.5 (they were up to 1.5 off). Witness
oracle (3 files), before stacking/after spacing: measure widths within 0.1 sp
5/27 → 7/27, mean error 1.108 → 1.071 sp, note x mean error 1.022 → 0.981 sp.
The staff-gap figures of `compare.py` moved (2.1 → 6.4 sp) although the staff
tops are identical outside page 2: it groups systems by their right end rounded
to 0.1 sp, and ours vary by up to 0.1 sp from one system to another.

Remaining gaps and limits:

- Measure 25 of `moonlight` still shares the system of 23-24: the three natural
  widths sum to about 119.9 sp for 121.5 printable, so MuseScore's are larger.
  Cause not identified.
- Measures 38, 63 and 65 are still 2.3-2.5 sp too wide: the excess is around
  their mid-measure clef change, not their accidentals or offset head.
- Not ported: the style branches `accidentalOrderFollowsNoteDisplacement`,
  `alignAccidentalOctavesAcrossSubChords`, `keepAccidentalSecondsTogether` and
  `alignOffsetOctaveAccidentals`; microtones; user stacking offsets; clef, key
  and time signature → accidental paddings. Parentheses and brackets are drawn
  since section 94.
- Approximations: stem length taken as 3.5 sp and rests at their default line
  in the shapes. Chords moved to another staff take no part in the spacing.
  Offset heads on the left side are not compared by height.

### Exact width of justified systems

`justifySystem` (`horizontalspacing.cpp:185-212`) shares
`targetSystemWidth - curSysWidth` among the springs in floating point
(`stretchSegmentsToWidth`, `:1087-1111`): every justified system ends at the
same x. Here the truncated scale and the per-segment truncation lost up to
120/1024 sp, different from one system to the next, which split the systems
`compare.py` groups by their right end (the staff-gap jump noted above).
`src/justify.rs` now hands out the remainder from running totals, up to
`SystemPlan::justify_to` (printable width less trailing frames); systems left
natural or overflowing are unchanged. On the six pages of `moonlight` every
staff ends at x + width = 130984 (before: 130861 to 130981). The springs
keep their proportional stretch: MuseScore's pre-tension ordering is still not
ported.

## 94. Composite accidentals, brackets and parentheses

- **Glyphes** : `accidentalNaturalFlat`, `accidentalNaturalSharp`,
  `accidentalTripleFlat`, `accidentalTripleSharp`, `accidentalParensLeft/Right`
  et `accidentalBracketLeft/Right` sont dans le sous-ensemble SMuFL (sélection
  par la famille `accidental`, cités expressément dans
  `scripts/gen-smufl-subset.py`). Noms vérifiés dans `dom/accidental.cpp:58-61`
  et `rendering/score/tlayout.cpp:553-558` ; les huit glyphes existent dans
  Leland 4.7.4. Les variantes composées `accidentalFlatParens` &c. sont des
  ligatures de la police, absentes de la table CFF autonome : MuseScore ne les
  trouve pas et passe lui aussi par trois glyphes.
- **Empilement** (`src/accidentals.rs`) : `accidental_name` rend désormais les
  types composés et triples ; `Kind` distingue les neuf types dessinés et chaque
  règle de `rendering/score/accidentalslayout.cpp` compare le type exact
  (`FLAT`/`FLAT2` pour les biseaux de bémol `:779-786`, `SHARP` seul pour le
  dégagement des lignes supplémentaires `:789-793`, `NATURAL`/`SHARP` pour
  `kerningLimitationsIntoChord` `:775-782`, `SHARP`/`SHARP` pour
  `verticalPadding` `:1153-1157`, etc.). `isExceptionOfFourth` renonce au
  kerning de quarte si l'un des signes est un crochet carré à taille pleine
  (`:883-886`) ; `additionalPaddingForVerticals` exige un bécarre sans
  parenthèse ni crochet (`:930-936`).
- **Parenthèses et crochets** (`src/accidental_glyph.rs`, portage de
  `TLayout::layoutAccidental`, `rendering/score/tlayout.cpp:521-618`) : un
  accidentale devient jusqu'à trois glyphes, crochet gauche à x=0, signe à
  `advance(gauche) + bracketedAccidentalPadding`, crochet droit à
  `advance(signe) + bracketedAccidentalPadding` (`:575-615`). La forme de
  collision réserve le signe avec ses découpes et les crochets par leur boîte
  (`:585, 600-604`), donc la largeur réservée en découpe (placements, gravures
  `side_shapes.rs`, `grace.rs`, `arpeggios.rs` et `PageSpec`) inclut les
  parenthèses. `bracketedAccidentalPadding` (0.175 sp, `styledef.cpp:245`,
  0 dans les défauts hérités v1–v301, 0.175 dès v302) est lu, écrit et testé
  dans `StyleSettings`, `stylewrite.rs` et `style_round_trip.rs`. Le modèle
  sépare `bracket` et `parentheses` là où MuseScore a un seul
  `AccidentalBracket` (`dom/accidental.h:218-223`) ; `<bracket>` du `.mscx`
  est relu selon l'énumération (1 = parenthèses, 2 = crochets,
  `rw/read410/tread.cpp:1742-1746`) et réécrit de même.
- **`omitted.rs`** : les altérations composées, triples et leurs
  parenthèses/crochets ne sont plus déclarés perdus ; `Other(_)` reste perdu et
  signalé, avec ses crochets.
- **Limites** : `AccidentalBracket::BRACE` (déprécié en amont) n'est pas
  représenté ; les parenthèses autour de la tête de note ne sont pas dessinées
  et n'éteignent donc pas les crochets de l'altération
  (`parentNoteHasParentheses`, `tlayout.cpp:580`) ; les altérations des
  ornements et des trilles gardent le seul glyphe principal ; les microtones
  restent hors sous-ensemble.
- **Contrôles** : `tests/accidentals.rs` couvre les quatre genres composés et
  triples, les parenthèses et crochets (trois glyphes ordonnés) et un
  empilement de bémols à la quarte entre parenthèses ; les tests unitaires de
  `accidental_glyph.rs` vérifient que sans crochet la forme et la boîte des
  neuf signes sont identiques à l'octet près (`glyph_shape`/`glyph_box`), ce qui
  conserve l'empilement des autres altérations de `moonlight`. Rendu comparé à
  `moonlight-3.svg` (mesure 35, premier `accidentalNaturalSharp` visible, même
  empilement) et à un fichier d'essai parenthèses/crochets rendu par `mscore`
  4.7.4.

## 95. Open ends of slurs and ties

Port of the two system-boundary abscissas used by lines cut at a system
break: `System::firstNoteRestSegmentX(leading)` and
`Measure::firstNoteRestSegmentX(leading)` (`dom/system.cpp:1035-1047`,
`dom/measure.cpp:3325-3381`) and
`System::endingXForOpenEndedLines()` / `Measure::endingXForOpenEndedLines()`
(`dom/system.cpp:1055-1066`, `dom/measure.cpp:3383-3400`) in the new
`crates/scoretk-engrave/src/open_ends.rs`.

Rules:

- **Re-entry after a system break** (`firstNoteRestSegmentX(true)`): find the
  first chord/rest segment of the system's first measure, take its active
  preceding segment, and use the largest right ink edge of that segment's
  element over the visible staves, plus `headerToLineStartDistance` (1 sp),
  capped by the first chord/rest position. A system header contributes a
  clef, a key signature or a time signature; a start-repeat bar line
  contributes its bar line ink and uses `lineEndToBarlineDistance` (0.25 sp)
  instead. With no preceding active segment the first chord/rest position is
  kept (the system's first measure is first in its system). `leading = false`
  returns the first chord/rest position directly. The header element widths
  come from `open_ends::header_element_width`, shared with
  `layout.rs::measure_header_end`: the key signature uses
  `key_naturals::key_width(fifths, naturals)` (the naturals are the
  `AtomKind::KeySig` resolved by `courtesy::prepare`, not recomputed from
  `prev_fifths`), and a small header clef (`AtomKind::Clef { small: true }`)
  is scaled by `courtesy::clef_mag` (`smallClefMag` 0.8). `measure_header_end`
  adds `KEYSIG_ACCIDENTAL_DISTANCE` explicitly after a non-empty key
  signature; open ends use the ink edge only, as
  `e->ldata()->bbox().right()` does (`dom/measure.cpp:3350-3354`).
- **Exit before a system break** (`endingXForOpenEndedLines`): the left edge
  of the last measure's `BarLineType` segment minus `lineEndToBarlineDistance`.
  A courtesy trailer at the end of the system comes after that bar line
  (`Measure::endingXForOpenEndedLines` scans back to the bar line,
  `dom/measure.cpp:3390-3398`); `layout.rs` draws the bar at
  `grid.end() - trailer_size` and `SharedMeasure::bar` includes the trailer,
  so the bar's left edge is that x minus the end bar width. The same
  `layout::trailer_width` maximum over the staves is used to recover it.
- **Style**: `headerToLineStartDistance`, `lineEndToBarlineDistance`
  (renamed from `lineEndToSystemEndDistance` in 4.5,
  `style/style.cpp:559-560`) and `barlineToLineStartDistance` are now in
  `StyleSettings` (`style.rs`), read by `set_value` (both names accepted),
  written by `stylewrite.rs` and covered by `style_round_trip.rs`. Only the
  first two reach `PageSpec`; `barlineToLineStartDistance` is read and kept
  in the model style but has no caller in the engraver yet. The legacy
  default files `legacy-style-defaults-v{1,2,3,302}.mss` do not write them,
  so the 4.7.4 defaults (1, 0.25, 0.65 sp, `styledef.cpp:576-578`) apply to
  every generation; `style_legacy.rs` asserts this.
- **Shared use**: `curves.rs` (`place_system`/`place_curve`) passes the two
  abscissas to `resolve` for slurs and ties; `hairpins.rs`/`lines.rs`
  (hairpins, ottavas, pedals, trills), `glissandos.rs`, `text_lines.rs` and
  `volta.rs` (`voltaMidEndSegmentStartX` fallback and open segment ends)
  consume the same precomputed `OpenEnds` instead of their former per-staff
  duplicates. The start-repeat bar line's left edge is computed once by
  `layout.rs` through `crate::start_repeat::start_repeat_x` and passed to
  `open_ends::Context::start_repeat_left` (the same x that is drawn), so
  re-entry after a repeat starts at the drawn repeat bar's right edge, without
  a second calculation. `header_element_width` is shared with
  `measure_header_end`. The former glissando
  open end (`end_x - thin/2 - 0.25 sp`) was wrong by half a thin bar line
  and now uses the last bar line's left edge.
- **Half-tie ordinate checked** (`slurtielayout.cpp:1557-1560, 1623-1627,
  2009-2011`): `layoutTieFor`, `layoutTieBack` and `setPartialTieEndPos`
  give the clipped end the y of the drawn end (`p2.y = p1.y` /
  `p1.y = p2.y`). `place_curve` already copies the inside end's `line` and
  `dy` to the clipped end, so no ordinate change was needed. Partial ties
  are not modelled by the pivot model; only full ties and slurs use the
  shared abscissas.

Measured on the witnesses (offset from the system's left staff edge, in sp;
MuseScore 4.7.4 SVG reference):

| Witness | Reference | This port | Note |
| --- | --- | --- | --- |
| `moonlight.mscx` page 1, system 5, measure 8 slur re-entry | 9.97 | 10.11 | 0.13 sp residual: the existing system header draws the bass key signature 0.10 sp right of the treble one, while the reference aligns both; `firstNoteRestSegmentX` takes the widest visible staff. |
| `moonlight.mscx` page 3, last system, measure 36 two bass tie re-entries | 9.97 | 10.11 | same header offset; both ties start at the same abscissa as the reference. |

Whole curves within one system keep their endpoints: `curves.rs` only
changes the clipped ends, `slur_collisions.rs` tests are unchanged, and the
same-system slur/tie tests pass. Tests: `open_ends.rs` unit tests (large key
signature, cap at first note, start repeat, open end with and without a
courtesy trailer, small header clef), integration `tests/open_ends.rs` (slur
re-entry after a 4-sharp key signature, tie re-entry after a start repeat,
open end before the closing bar line), `tests/text_lines.rs` (text lines use
both ends), and `tests/curves.rs` (half arcs now end at the bar line left
edge minus `lineEndToBarlineDistance` and start after the header clef plus
`headerToLineStartDistance`). Limits: the atom model has no separate
invisible/above-staves time-signature segment (so the `allElementsInvisible`
/ `hasTimeSigAboveStaves` skips reduce to the latest drawn header event before
the first chord/rest), the non-first-in-system fallback through the previous
measure's bar line is not exercised because all callers ask for a system's
first measure, and the bass-staff header key offset noted above predates this
port.

## 96. Lignes des clefs de fa 3e, fa 5e et sol 1re (engrave-clef-lines)

`ClefInfo::clefTable` (`engraving/dom/clef.cpp:50-91`) porte, pour chaque
`ClefType`, la ligne du glyphe (`line`), `pOff` et les quatorze lignes d'armure
(`lines`). `src/clef.rs` réunit maintenant ces trois colonnes dans `ClefInfo`,
une entrée par variante du modèle (`G8Vb`, `G15Ma`, `F8Vb`, `FBaritone`,
`FSubbass`, etc. ont leur propre `p_off`), et `atoms.rs::bottom_line_note` en
dérive `p_off - 15` : `pOff` est le degré diatonique de la ligne du haut dans
la numérotation `absStep` de MuseScore (do4 = 35, `utils.cpp:685-724`), notre
`diatonic` cote do0 = 0 (do4 = 28), et la ligne du bas est 8 demi-temps plus
bas, donc `p_off - 7 - 8`. Il n'y a plus de seconde table de références par
famille.

Auparavant `bottom_line_note` groupait `FBaritone` et `FSubbass` avec `F`
(pOff 33) et `G1` avec `G` (pOff 45) : la clef était dessinée sur la bonne
ligne (`origin_line`), mais les notes étaient posées comme en clef de fa 4e
(ou sol 2e). Témoin `tests/corpus/v3/layout_elements.mscx`, mesure 7 (ordinal 6),
clef `F3` : le do2 (pitch 48) était en 3e interligne (ligne 5, 2,5 sp sous la
ligne du haut) et passe au premier interligne au-dessus de la ligne du bas
(ligne 7, 3,5 sp) ; dans `layout_elements-1.svg` de MuseScore 4.7.4 la tête est
à y = 4543,39 pour une ligne du haut à 4284,77 et un espace de 73,89, soit
258,62 / 73,89 = 3,5 sp. Les clefs d'ut, G, F et leurs variantes d'octave
gardent exactement leurs `pOff` précédents (31 à 59 dans la table). Percussion,
tablature et `Invalid` gardent pOff 45 (toujours la ligne du bas mi4) et les
lignes d'armure G ; `origin_line` centre toujours leur glyphe sur la ligne 3
(`tlayout.cpp:1705-1717`).

Tests (`crates/scoretk-engrave/tests/clef_lines.rs`) : les 25 variantes de
`ClefType` sont vérifiées contre les `pOff` du C++ (un do4 gravé donne la ligne
`pOff - 35`) ; la mesure 7 de `layout_elements` est vérifiée dans les atomes
(`do` à la ligne 7) et dans la liste d'affichage (centre de la tête à 3,5 sp
sous la ligne du haut à un 1/1024 sp près de l'arrondi d'empreinte).
`clef_octave.rs` reste vert.

Vérifié sans changement : `rests.rs` place les silences sur la ligne médiane
de la portée (`natural_line`), sans dépendre de la clef ; `grace.rs` reçoit les
lignes déjà calculées par `atoms.rs` avec le `bottom` courant (changement de
clef en cours de mesure compris) ; `cross_staff.rs` passe par
`bottom_line_note(clef_at(...))` et donc par la table corrigée ; les rappels de
clef (en-tête de système, fin de mesure à mesure multiple, changement en cours
de mesure) recalculent tous `bottom` par `bottom_line_note` ; les ottavas
(`lines.rs`) et le mode écran (`screen.rs`, marges en espaces) ne supposent
aucune ligne de clef.

Limites : le modèle ne porte pas les variantes exotiques de `clefTable`
(`G8_VB_O`, `C_19C`, `C4_8VB`, …) ; `Invalid` n'a pas de ligne C++ et garde le
repli historique sur la ligne G. Hors périmètre, `scoretk-musicxml-export/src/
stems.rs:303-326` garde une copie de `pOff` (valeurs justes, dont G1 47, `F_B`
35, `F_C` 31). Exporteurs vérifiés sur un fichier à clef G1, F3 puis F5 :
MusicXML écrit `<line>1</line>`, `<line>3</line>`, `<line>5</line>` ; MEI écrit
`line="1"`, `line="3"`, `line="5"` ; LilyPond et ABC n'écrivent pas de `line`
numérique mais les noms `french`, `varbaritone`, `subbass` (respectivement),
conformes à leurs tables.

## 97. Real Edwin italic faces

**Source.** `Edwin-Italic.otf` and `Edwin-BdIta.otf`, tag v4.7.4, OFL 1.1;
`scripts/gen-edwin-subset.py` emits one `const` table per face into
`scoretk-smufl/src/text.rs` (same code points, shared edge table).

**Rule.** Text lookup takes `(bold, italic)`: a text drawn in italic is
measured in italic, and the raster backend and SVG outlines draw that face.
Italic defaults come from `style/styledef.cpp`: hairpin `:293`, tuplet `:731`,
dynamics text `:1117`, expression `:1132`, measure number `:1213`, multimeasure
rest range `:1256`, glissando `:1491`. A segment text takes the style face
(`StaffText::style_italic`, `expressionFontStyle` italic, `staffTextFontStyle`
normal `:1314`), then each fragment's `<i>`/`</i>` decides (`TextFormat::
italic_explicit`, `rich_text::split_lines`) : `expression-1` measure 4 has
italic « expr » and upright underlined « text » (`expression-1.ref.musicxml:
166-167`).
Text lines take italic from their font or from a wholly italic markup
(`textLineFontStyle` is normal, `:1452`), and the texts of wedge hairpins from
their markup fragments (italic by default) or the hairpin's own font; both are
measured with the face they are drawn in.

The cap height turning a top anchor into a baseline stays on the upright face:
italic digits are a few units taller, which gave neighbouring measure numbers
different baselines.

**Limits.** Mixed rich text follows each fragment's `<i>`/`</i>` when the
reader has filled `StaffText::style_italic`; file overrides of
`expressionFontStyle`, and the italic bit of the volta, tempo, rehearsal and
staff text styles, are not applied; no kerning.

**Expression size.** `StyleSettings::expression_font_size` is 10 pt
(`styledef.cpp:1129`), 11 pt for files older than 3.02
(`legacy-style-defaults-v{1,2,3}.mss`); `<expressionFontSize>` wins.

## 98. Soufflets en coin portant un texte (engrave-hairpin-text)

`crates/scoretk-engrave/src/hairpin_text.rs` ; test
`tests/hairpin_text.rs`.

Règles (MuseScore 4.7.4) :

- texte de début à gauche, de fin à droite, centrés verticalement sur l'axe ;
  le coin va de `largeur(début) + 0,5 sp` à `pos2.x - (largeur(fin) + 0,5 sp)`,
  avec un minimum de 1 sp ; cercle niente décalé d'autant
  (`rendering/score/tlayout.cpp:2895-2977`) ;
- le texte de fin se termine au bout du soufflet, ou après le texte de début
  s'ils se chevauchent (`tlayout.cpp:5869-5894`) ;
- la largeur est celle de l'encre (`rendering/score/textlayout.cpp`,
  `textHorizontalLayout`, `layoutTextBlock`) ;
- les `<sym>` sont dessinés avec `musicalTextFont` à 10 pt
  (`dom/textbase.cpp:875-906`, `:3425-3434`) : les glyphes `dynamic*` de
  Leland Text sont ajoutés au sous-ensemble SMuFL
  (`scripts/gen-smufl-subset.py`).

Mesures, mesure 3 de `v3/layout_elements.mscx` avec `musicalTextFont` = Leland
Text (export 4.7.4) : « mf » 2,75 sp (nous 2,81), début du coin à 3,25 sp du
« m » (nous 3,31) ; fin du coin inchangée.

Limites :

- pas de crénage (GPOS) entre glyphes, d'où l'écart de 0,06 sp ci-dessus ;
- « MScore Text » (fichiers 1.x à 3.0x) n'est pas embarquée : Leland Text la
  remplace (« mf » 2,81 sp au lieu de 2,65) ;
- la police de texte demandée n'est pas embarquée (Edwin la remplace) ;
- pas de texte de continuation sur un soufflet coupé : le modèle ne porte pas
  `continueText` pour un coin ;
- un balisage autre que `sym`, `b`, `i` reste non gravé et déclaré ;
- témoin : le texte de portée de style « Expression » est désormais converti
  en expression à la lecture (§ 132), le soufflet s'y accroche donc comme
  dans MuseScore.

## 99. Hauteur écrite des instruments transpositeurs (engrave-written-tpc)

**Règle** (`dom/note.cpp`, 4.7.4) : en hauteur écrite, la ligne vient de
`absStep(tpc(), epitch())` (`:2140`), où `tpc()` est `tpc2` (`:825-828`) et
`epitch()` la hauteur moins l'intervalle chromatique de l'instrument
(`:1606-1610`, `:2618-2621`). Le graveur prenait le tpc de concert avec la
hauteur écrite. `written_pitch.rs` est désormais le seul lieu de cette règle :
têtes (`note_atoms`), sens de hampe de la passe d'espacement
(`chord_stem_up`), lignes de l'espacement et des liaisons de tenue.
`transpose_semitones` s'applique à la note écrite. Un `tpc_transposed`
invalide retombe sur `tpc`, comme l'export MusicXML.

**Limites constatées**

- L'armure écrite des portées transpositrices est traitée au § 103.
- La transposition suit désormais l'instrument en vigueur au tick de la note
  et du système (§107) ; l'armure écrite reste celle portée par la `KeySig`.
- La correction d'espacement entre hampes opposées (`STEM_SPACING_CORRECTION`,
  issue de LilyPond, retirée en §102) suivait les hampes écrites ; sur
  `hairpin_dynamic_jump` l'écart moyen en x à la référence passait de 1,7 à
  3,0 px (largeur 1100 px), sur `hairpin_dynamic_inside` de 1,95 à 0,56 px.

## 100. Espace entre l'en-tête du système et la barre de reprise initiale (engrave-start-repeat)

Règle (`src/start_repeat.rs`) : quand une mesure ouvre le système (ou suit
un HBox) et que la barre de reprise initiale suit un élément d'en-tête
(clef, armure ou chiffrage au temps 0), `HorizontalSpacing::
minHorizontalDistance(const Segment*, const Segment*, double)`
(`horizontalspacing.cpp:1320-1371`, cas `needsHeaderSpacingExceptions`,
`:1404-1417`) pose :
- `w = max(w, f->minRight() + dist)`, `dist` = `systemHeaderTimeSigDistance`
  pour un chiffrage, `systemHeaderDistance` sinon (`:1348-1354`) ; le terme
  de forme (`:1330`, `paddingtable.cpp:145,156`) est plus petit pour les
  trois en-têtes (`keyBarlineDistance` 1 sp, `clefBarlineDistance` et
  `timesigBarlineDistance` 0,5 sp, `styledef.cpp:184,190-191`) ;
- `w -= endBarWidth + endBarDistance` : la barre fine du `|:` s'aligne sur
  l'en-tête (`:1355-1358`) ;
- si `diff = w - f->minRight() - ns->minLeft()` (0 pour une barre de reprise,
  son bord gauche est son x de segment, `tlayout.cpp:1070-1101`) est sous
  `1,5 sp` (`absoluteMinHeaderDist`, `:1346`), relever `w` à ce minimum
  (`:1359-1362`).
Le bord gauche de la barre est donc `header_right + max(dist - (endBarWidth
+ endBarDistance), 1,5 sp)`. La première note reste à `bar_left + width(|:)
+ barNoteDistance` (`paddingtable.cpp:127-131`), la barre étant le segment
`StartRepeatBarLine` posé par `measurelayout.cpp:1102-1117`.

Mise en œuvre :
- `src/start_repeat.rs` : `start_repeat_x` (règle unique), `header_end` /
  `header_end_of_events` (largeur via `open_ends::header_element_width`,
  partagée avec `measure_header_end`), `StartRepeatStyle` (valeurs de style).
  `layout.rs` calcule une fois le bord gauche de la reprise initiale et le
  transmet à `open_ends::Context::start_repeat_left` ; `open_ends` et `volta.rs`
  (`start_x`, `mid_end_start_x`) emploient cette valeur sans second calcul.
  Les trois valeurs manquantes de `StyleSettings` (`systemHeaderDistance` 2,5 sp,
  `endBarWidth` 0,55 sp, `endBarDistance` 0,37 sp) sont lues
  (`style.rs::set_value`), écrites (`stylewrite.rs`) et testées
  (`style_round_trip.rs`) ; `style_legacy.rs` porte les valeurs 1.x–3.01
  (`endBarWidth` 0,5 ; `endBarDistance` 0,73, 0,63 en 2.x) et 3.02
  (`endBarDistance` 0,7).
- Réservation : au premier système, `atoms.rs` place le premier
  accord/silence avec `start_repeat_x` ; pour les systèmes suivants et les
  en-têtes générés après un cadre, `breaking.rs` calcule la largeur d'ouverture
  (`opening_width`) puis décale le contenu après l'en-tête
  (`adjust_system_opening`, `with_system_header` + `align_headers`). La
  position est commune aux portées (plus grand `minRight` d'en-tête).
- Dessin : `layout.rs` calcule une fois `common_start_repeat` avec la même
  fonction et passe son bord gauche à `place_barline` ; `volta.rs`
  (`start_x`, `mid_end_start_x`) l'emploie aussi. Les noms
  `measure_header_end` et `start_repeat_x` sont conservés.
- Une barre au milieu d'un système garde son ancien calcul (`after_repeat_x`).

Mesures sur les témoins, en espaces depuis le bord gauche du système
(barre épaisse / barre fine / points / première note après la reprise) :

| témoin | référence | avant | après |
| --- | --- | --- | --- |
| `part-textlines` | 10,525 / 11,445 / 11,995 / 13,661 | 9,197 / 10,116 / 10,666 / 12,242 | 10,972 / 11,891 / 12,440 / 14,107 |
| `repeat65` | 23,712 / 24,632 / 25,182 / 26,848 | 23,699 / 24,618 / 25,168 / 26,835 | 23,699 / 24,618 / 25,168 / 26,835 |
| `repeat66` (1er système) | 23,712 / 24,632 / 25,182 / 26,848 | 23,699 / 24,618 / 25,168 / 26,835 | 23,699 / 24,618 / 25,168 / 26,835 |
| `repeat66` (2e système) | 21,942 / 22,862 / 23,412 / 25,078 | 21,730 / 22,649 / 23,199 / 24,866 | 21,730 / 22,649 / 23,199 / 24,866 |
| `hairpins_and_repeats` | 35,646 / 36,568 / 37,121 / 38,776 | 35,442 / 36,361 / 36,911 / 38,578 | 35,442 / 36,361 / 36,911 / 38,578 |
| `repeat01` | 22,496 / 23,726 / 24,516 / 25,968 | 22,822 / 23,741 / 24,291 / 25,708 | 22,822 / 23,741 / 24,291 / 25,708 |
| `repeat06` | 22,496 / 23,726 / 24,516 / 25,968 | 22,822 / 23,741 / 24,291 / 25,708 | 22,822 / 23,741 / 24,291 / 25,708 |
| `repeat11` | 18,502 / 19,732 / 20,522 / 21,974 | 18,918 / 19,837 / 20,387 / 21,804 | 18,918 / 19,837 / 20,387 / 21,804 |
| `repeat39` | 22,110 / 23,340 / 24,130 / 25,582 | 22,539 / 23,458 / 24,008 / 25,425 | 22,539 / 23,458 / 24,008 / 25,425 |

Sur `part-textlines`, l'écart barre–en-tête passe de −0,274 sp (recouvrement)
à +1,50 sp (référence 1,50 sp), et la note est à `largeur(|:) +
barNoteDistance` = 3,136 sp du bord gauche de la barre (référence 3,136 sp).
L'écart absolu restant de +0,447 sp vient de l'en-tête lui-même : notre
chiffrage est déjà tracé 0,447 sp à droite de la référence (armure et marge
clef→armure préexistantes, hors de ce lot). Les reprises au milieu d'un
système et la mesure initiale sans reprise sont identiques à l'octet avant et
après.

Tests : `crates/scoretk-engrave/tests/start_repeat.rs` (reprise après
chiffrage, système suivant avec en-tête clef ou armure généré, reprise au
milieu d'un système, mesure initiale sans reprise, valeurs du style, liaison
coupée entrant sur une reprise initiale) et `start_repeat.rs` (`start_repeat_x`,
défauts 4.x et 3.02) ; `open_ends.rs` unitaire et `tests/open_ends.rs` pour le
même bord de liaison. Limites : les
armures personnalisées et les en-têtes `StartRepeatAnnounce` ne sont pas
portés ; le dessin des traits de barre garde les largeurs SMuFL alors que le
calcul de position lit `endBarWidth`/`endBarDistance` du style (écarts
préexistants sur les fichiers 3.x).

## 101. Silences multi-mesures : volta, nombre « 1 » et barre finale (engrave-mmrest-one, 2026-12-24)

- **Crochet de fin de volta sur un silence replié.** `MeasureAtom` d'un
  multi-repos porte l'ordinal de sa **première** mesure source et
  `mm_rest_count` mesures (`Measure::mmRestCount`, `measurelayout.cpp:196-208,
  238`). `volta::attach` retient donc un atome si
  `[ordinal, ordinal + mm_rest_count - 1]` rencontre `[start_measure,
  end_measure]`, et `volta::place_system` retrouve l'atome qui contient la
  mesure de début et celle de fin au lieu de soustraire des ordinaux
  (`atom_containing`) : une mesure repliée n'a pas d'atome à son ordinal et un
  repli précédent décalerait tous les indices suivants. Limite signalée : les
  mêmes comparaisons `atom.ordinal >= start.measure && atom.ordinal <=
  end.measure` et `ordinal - first.ordinal` subsistent dans `text_lines.rs`,
  `hairpins.rs` et `lines.rs` (fonctions distinctes, non modifiées ici).
- **Nombre « 1 » d'un multi-repos d'une mesure.** La mesure 1 de
  `v4/mmrest.mscx` n'a pas de marqueur `<multiMeasureRest>` dans le fichier ;
  le lecteur la marque `Some(1)` (partition entièrement silencieuse), et
  `atoms.rs` préfère toujours `Measure::multi_measure_rest` puis retombe sur
  `derived_mmrest_runs`. Un booléen `MeasureAtom::mm_rest_one` distingue ce
  multi-repos de une mesure d'une mesure ordinaire (`mm_rest_count` vaut 1
  dans les deux cas). Il n'est vrai que sous `createMultiMeasureRests`, avec
  `minEmptyMeasures <= 1`, et si `validMMRestMeasure` (`measurelayout.cpp:
  580-641`, rendu public dans `scoretk-core`) confirme une mesure réduite à
  un silence : jamais de « 1 » sans le style, sur une mesure contenant autre
  chose qu'un silence, ou quand le nombre est masqué. `TLayout::layoutMMRest`
  (`tlayout.cpp:3990-4031`) et `TDraw::draw(const MMRest*)`
  (`tdraw.cpp:2268-2276`) dessinent alors `restWhole` à
  `y = -spatium` sous l'origine médiane ; le placement centré dans l'espace
  libre avec `multiMeasureRestMargin` est celui de `measurelayout.cpp:
  1477-1492` (la pause n'est pas laissée à sa place de mesure ordinaire :
  elle se décale de 384 unités dans le témoin, à 0,08 sp de la référence).
  `singleMeasureMMRestUseNormalRest` (vrai) et `singleMeasureMMRestShowNumber`
  (vrai) sont ajoutés à `StyleSettings`/`PageSpec` (`styledef.cpp:521-522` ;
  absents des `.mss` hérités v1–v302, donc défaut vrai par `MStyle::value`,
  écrits à 1 dans `legacy-style-defaults-v450.mss:412-413`), lus/écrits par
  `style.rs`/`stylewrite.rs` et couverts par `style_round_trip.rs`. Avec
  `singleMeasureMMRestUseNormalRest = false`, la mesure suit la barre épaisse
  moderne et garde son nombre ; `mmRestBetweenStaves` masque le nombre sur la
  première portée et le centre entre les portées (`dom/mmrest.cpp:57-80`).
- **Barre finale après un repli.** `MeasureLayout::createMMRest`
  (`measurelayout.cpp:243-275`) copie la barre de fin de la **dernière**
  mesure repliée et hérite `repeatStart`/`repeatEnd` du premier **ou** du
  dernier (`:303-304`) ; `createEndBarLines` (`:1591-1730`, `:1673`) génère en
  outre la barre finale sur la dernière mesure affichée. La condition
  `atoms.rs` comparait le numéro de l'atome au numéro de la dernière mesure
  du modèle, faux pour un multi-repos (ordinal de la première mesure) : elle
  teste désormais la fin de la plage source consommée (`position >=
  indices.len()`), ce qui couvre aussi les extraits. `end_bar` d'un multi-repos
  vient de `measure_end_bar` de la dernière mesure, `start_bar`/`end_bar`
  appliquent le OU des reprises, et `SharedMeasure.bar` suit
  automatiquement (`barline_width.rs`) : largeur finale 1126 (0,55 + 0,37 +
  0,18 sp), double 747 (2 × 0,18 + 0,37 sp).

Mesures sur `v4/mmrest.mscx` page 1 (SVG avant/après, référence 4.7.4 à
l'échelle 12,28797) : la volta fermée a deux crochets au lieu d'un et finit à
`bar_right - half`, soit 116051 contre 116050,4 de référence ; le « 1 » et sa
pause sont à 78–80 unités (0,08 sp) de la référence, écart de largeur de
système préexistant ; la barre finale fine/épaisse tombe à 0,6 unité près.
La barre du dernier multi-repos et son « 4 » reculent de 471 unités (demi-
largeur de barre finale ajoutée) comme dans la référence (470,6) ; les nombres
« 3 » et les « 4 » des systèmes précédents et leurs barres épaisses sont
inchangés. Seuls `v4/mmrest.mscx` et `v3/testTboxWords1.mscx` portent
`createMultiMeasureRests` : le second (3.01, minimum 2, groupe marqué de 2)
n'affiche aucun « 1 », conforme à sa référence (`multiple-rest 2` seulement).

Limites : pas de multi-repos ancien empilé (`oldStyleMultiMeasureRests`,
`mmRestOldStyleMaxMeasures`) ni de `numberVisible` de portée/modèle ; les
marqueurs/sauts copiés par `createMMRest` (`measurelayout.cpp:310-316`) restent
lus sur la première mesure seule ; un fichier 4.x à marqueurs explicites dont
une mesure vide isolée n'est pas marquée par le lecteur (partition non
entièrement silencieuse) n'est pas complété par `derived_mmrest_runs` ; enfin
les lignes et soufflets cités ci-dessus gardent leur recherche par ordinal.

## 102. Correction d'espacement des hampes opposées retirée (engrave-stem-spacing, 2026-12-24)

**Règle** (MuseScore 4.7.4) : l'espacement horizontal entre deux segments
`ChordRest` successifs ne dépend pas du sens de leurs hampes.
`rendering/score/horizontalspacing.cpp` calcule la largeur d'un segment par
`chordRestSegmentNaturalWidth` (`:730-745`) et `spaceAgainstPreviousSegments`
(`:343-417`) ne lit que les formes (`minHorizontalDistance`) ; aucun décalage
n'est ajouté selon `up()`. Dans `rendering/score/chordlayout.cpp`,
`ChordLayout::computeUp` (`:1536-1606`) ne détermine le sens que par la
hauteur, la voix, la ligature, le tremolo ou `staffMove` ; l'état du segment
précédent n'y entre pas. La seule règle dépendant de sens opposés est
`HorizontalSpacing::computeCrossBeamSpacing`
(`horizontalspacing.cpp:918-1010`, comparaison `thisCR->up() == nextCR->up()`
à `:986`, `upDown`/`downUp` à `:989-997`) : elle exige que les deux accords
appartiennent à la **même ligature** (`nextCR->beam() == beam`, `:983`), donc
elle ne concerne pas deux accords successifs non ligaturés. Elle reste non
portée (limite déjà notée au §71).

`crates/scoretk-engrave/src/atoms.rs` ne porte donc plus
`STEM_SPACING_CORRECTION` (`SP / 4`), ni `first_chord_stem_up`,
`last_stem_up` et `last_beamed`, qui n'existaient que pour elle. Les trois
tests voisins de `stem_gap` vérifient désormais que les écarts sont égaux pour
des hampes de même sens et de sens opposés (deux d'entre eux testaient
l'ancienne correction en attendant l'inégalité ; ce sont les seuls tests
modifiés).

**Mesures** (écart moyen |x| des têtes appariées à la référence,
`scripts/oracle/engrave/compare.py`, largeur 1100 px) :

- `hairpin_dynamic_jump` : 0,1847 sp (1,693 px) → 0,0467 sp (0,428 px) ;
  têtes à moins de 0,1 sp en x : 3/10 → 9/10 ;
- `hairpin_dynamic_inside` : 0,0768 sp (0,704 px), inchangé ;
- `voiceswitching` (croches isolées) : 1,6042 sp (14,702 px) → 1,3456 sp
  (12,332 px) ;
- `changevisibility` (12 croches isolées) : 5,0194 sp (46,000 px), inchangé ;
- `linked-ties` (2 croches isolées) : 2,0535 sp (18,820 px), inchangé.

**Limites** : `computeCrossBeamSpacing` reste non portée (§71) ; les écarts
des deux derniers témoins viennent d'autres causes d'espacement, que ce
changement ne touche pas.

## 103. Armure écrite des instruments transpositeurs (engrave-written-key)

**Règle** (4.7.4) : le graveur dessine `KeySigEvent::key()`, l'armure écrite.
`TLayout::layoutKeySig` prend `t1 = item->key()` (`tlayout.cpp:3442`) et annule
`prevKsEvent.key()` (`:3536`, `:3542` au rappel) ; l'en-tête de système répète
`staff->keySigEvent(tick)` (`measurelayout.cpp:2606-2648`). Dans le modèle
c'est `transposed_key`. `written_key.rs::written_fifths` est le seul lecteur de
cette valeur dans le graveur : armures de mesure, rappels, bécarres, en-têtes,
volta, et point de départ de `transpose_semitones`.

**Contenu des deux champs par lecteur**, comparé au C++ (`rw/read400`,
`read410`, `read460` `/tread.cpp`, choisis par `rw/rwregister.cpp:48-56` ;
`dom/keysig.cpp:109-133`, `dom/key.cpp:195-210`)

| Lecteur | `concert_key` | `transposed_key` (écrite) | Écart au C++ |
|---|---|---|---|
| `read302` (et `read206`, qui passe par lui) | `<accidental>` décalée de l'intervalle chromatique | `<accidental>` | partition en sons réels : le C++ garde concert = `<accidental>` (`read400/tread.cpp:1225-1235`) |
| `read4xx`, `<accidental>` seule (< 4.10 et fichiers 4.10) | `<accidental>` | `<accidental>` | **`concert_key` faux** sur portée transpositrice (`read400/tread.cpp:1225-1235`, `read410/tread.cpp:1343-1353`) |
| `read4xx`, `<concertKey>` / `<actualKey>` | `<concertKey>` | `<actualKey>`, sinon concert (omise si égale, `twrite.cpp:2157-2160`) | aucun |
| MusicXML | `<fifths>` décalée par `<transpose>` | `<fifths>` | aucun constaté |
| MIDI | armure du fichier | la même | pas de transposition à l'import |
| ABC, MEI, LilyPond, Capella, Finale | armure lue | la même | non comparé |

**Limites**

- Le lecteur 4.x n'est pas corrigé : changer `concert_key` des fichiers à
  `<accidental>` seule modifierait les sorties qui l'emploient (`.mscx`, MIDI,
  LilyPond, MEI, Capella, MusicXML en sons réels ou sans perte). Le graveur
  n'en dépend pas.
- Comme pour les notes (§ 99), le style `concertPitch` est ignoré : on grave
  toujours l'armure écrite du modèle.
- Une armure explicite identique à celle en vigueur est désormais redessinée,
  sans bécarres et sans rappel de courtoisie (§107) : c'est le cas de
  `testMultiInstrumentPart3`, mesure 3.
- L'intervalle de `transpose_semitones`, unique pour la partition, est choisi
  d'après la première armure écrite rencontrée.

## 104. Annotations à un instant sans note (engrave-timetick-annotations)

`crates/scoretk-engrave/src/timetick.rs` ; tests `tests/timetick.rs`.

Constat : `tests/corpus/v3/timesig-05.mscx`, mesure 10 (ordinal 9), blanche
pointée au temps 1 et accord `G7` à `<location><fractions>-1/4</fractions>`
(tick 1/2, soit les 2/3 de la mesure 3/4), sans note ni silence à ce tick.
Le lecteur est juste (`<offset>2</offset>` en MusicXML) ; la perte venait de
`atoms.rs` : le segment `ChordRest` vide portant `G7` existait dans la grille,
mais le filtre `next_tick` ne regardait que les segments avec un accord/silence,
si bien que le segment du début courait jusqu'à la fin de mesure et que la base
de `G7` valait la fin de mesure (le symbole se dessinait sur la barre).

Règle portée du C++ 4.7.4 (`timetick.rs`) :

- **Segment `ChordRest` vide portant des annotations** (ce que créent les
  lecteurs 3.x/4.x à `<location>` avant une annotation) : c'est un segment
  actif pour MuseScore (`Measure::computeTicks`,
  `dom/measure.cpp:3423-3429` ; `Segment::isActive`, `dom/segment.h:135` ;
  `Segment::allElementsInvisible` renvoie toujours faux pour un `ChordRest`,
  `dom/segment.cpp:1360-1368`). `HorizontalSpacing` le garde
  (`horizontalspacing.cpp:262-331`) et lui donne une durée : il coupe la durée
  du segment précédent, ce qui distribue la largeur de la mesure par ticks
  (pas de changement de largeur totale) ; un tel segment sans élément est un
  ressort (`shared_measures`, `stretch_budget`) et sa largeur suit
  `computeSegmentDurationStretch` (`horizontalspacing.cpp:748-781`, y compris
  la branche « polyrythmie » `prevShortestCR < shortestCR` avec
  `Segment::shortestChordRest`, `dom/segment.cpp:2905-2922`).
- **Segment `TimeTick`** (Capella/Finale, `capella-import/src/convert.rs:952`,
  `finale-import/src/reader.rs:1024`) : non actif (`dom/segment.h:135`),
  `HorizontalSpacing::ignoreSegmentForSpacing` l'ignore
  (`horizontalspacing.cpp:328-331`) ; `MeasureLayout::layoutTimeTickAnchors`
  (`measurelayout.cpp:3038-3082`) le place dans le segment `ChordRest` de
  référence : `ref.x + width * (relativeTick / refSegDuration)`, `width` étant
  `nextSeg.x - ref.x` (prochain `ChordRest` actif, sinon barline, sinon la
  largeur du segment de référence). `SharedMeasure::xs` ayant déjà subi la
  justification, `timetick::shared_x` applique la même fraction aux `xs`
  justifiés (`reference` et `next`).
- **Soufflets et lignes** : `Spanner::startSegment`/`endSegment`
  (`dom/spanner.cpp:1073-1124`) crée un `TimeTick` à un tick sans
  `ChordRest` ; `start_anchor`/`end_anchor` de `hairpins.rs` calculent donc un
  `Anchor` pour un tick situé dans une durée (et `HairpinPage::x` passe par
  `timetick::shared_x`). Les mêmes ancres servent aux ottavas, pédales et
  trilles (`lines.rs`), et aux directions (`DirectionAtom::time` dans
  `layout.rs`).

Câblage : `MeasureAtom::timing` (`SegmentTiming`: indices des `TimeTick` et des
`ChordRest` à annotations seuls), `DirectionAtom::time`, `HairpinAnchor::time`,
`start_anchor` (`hairpins.rs`), `shared_measures`/`stretch_budget`
(`layout.rs`), `inject_system_directions` (`atoms.rs`). Les segments sans
annotation gardent exactement leur ancienne règle : une mesure sans annotation
n'a ni `time_ticks` ni `annotation_chords` et sa largeur ne change pas.

Tests (`tests/timetick.rs`, 4 tests) : accord `G7` au milieu d'une blanche
pointée en 3/4 (X = 2/3 du segment, largeur égale à la mesure sans
annotation) ; nuance `mf` au milieu d'une ronde (X = milieu, largeur égale) ;
`TimeTick` + nuance au milieu d'une ronde (même X dessiné que le segment
`ChordRest` vide) ; soufflet `1/2 -> 3/4` dans une ronde (deux ancres
temporelles, trait dans la mesure). Vérifiés : `cargo test -p
scoretk-engrave --lib` (331), `timetick` (4), `hairpins` (23), `lines` (22),
`justification` (1), `text_lines` (5), `directions_dynamics` (6),
`squeeze_system` (4).

Témoin `timesig-05` face à `timesig-05-1.svg` (rendu 1100 px, 9,24 px/sp,
écart d'encre mesuré entre les symboles `C` et `G7`) : avant 25,44 sp contre
16,78 sp dans la référence (+8,66 sp) ; après 17,00 sp (+0,22 sp). Les
positions de barres de la mesure 10 sont identiques avant/après (x SVG 45410
et 72680) : aucune largeur de mesure n'a changé.

Corpus : seuls deux fichiers `.mscx` v3/v4 ont une annotation précédée d'un
`<location>` (`layout_elements.mscx` et `timesig-05.mscx`) ; aucun fichier du
corpus ne porte `<timeTick>`. `layout_elements` : le `RehearsalMark` B de la
mesure 7 (au milieu d'un silence) passe de la fin de mesure à 0,844 de la
mesure, contre 0,838 dans la référence ; l'accord (`Harmony`) de la mesure 8
passe aussi dans la mesure (0,37 contre 0,235 dans la référence, écart dû au
modèle importé de cette mesure multi-portées qui mélange les segments des
deux portées, hors de ce correctif).

Limites : `text_lines.rs` choisit encore le premier `ChordRest` à partir du
tick (pas d'ancre `TimeTick` pour les lignes de texte) ; les ancres
temporelles de `timetick.rs` résolvent le tick dans les segments du modèle, pas
pour un éventuel `TimeTick` virtuel d'un tick situé après le dernier segment.

## 105. En-têtes et pieds de page (engrave-header-footer)

**Règle** (`engraving/rendering/score/headerfooterlayout.cpp`, 4.7.4) :
la page a trois zones (gauche, centre, droite) et un en-tête et un pied
distincts ; `showHeader`/`showFooter`, `headerFirstPage`/`footerFirstPage`
et `headerOddEven`/`footerOddEven` choisissent les chaînes
`oddHeaderL/C/R`, `evenHeaderL/C/R`, `oddFooterL/C/R`,
`evenFooterL/C/R` pour `n = page + 1 + pageNumberOffset`
(`:44-67`) ; la première page n'a d'en-tête/pied que si
`…FirstPage` est vrai. Chaque zone est un texte aligné à gauche, centré ou
à droite dans la largeur imprimable (`:76-148`, `textlayout.cpp:174-232`) et
accroché au haut du bloc de texte de page (`page.tm()`), ou à son bas
(`page.height - page.bm()`), puis décalé de `headerOffset`/`footerOffset`
(en millimètres, multipliés par DPMM dans `styleValue` ; `offset` y est en
millimètres bruts dans `headerExtension`/`footerExtension`, `:445-490`).
Les macros sont remplacées bloc par bloc (`replaceTextMacros`,
`:246-408`) : `$p` (numéro sauf première page), `$P` (toutes pages), `$N`
(numéro si plusieurs pages), `$n` (nombre de pages), `$i`/`$I` (nom de
partie), `$c`/`$C` (copyright, `$C` seulement page 1), `$D` (date de
création), `$d`, `$m`, `$M`, `$f`, `$F`, `$v`, `$r`, `$$` et `$:tag:`
(les champs `ScoreMetadata` : `copyright`, `creationDate`, `workNumber`,
`workTitle`, `movementNumber`, `movementTitle`, `composer`, `lyricist`,
`poet`, `translator`, `arranger`, `source`, `platform`, `subtitle`,
`mscVersion`). `$c`/`$C`/`$:copyright:` prennent le style `copyright*` et
`$p`/`$P`/`$n`/`$N` le style `pageNumber*` (`formatForMacro`, `:411-425`) ;
le reste garde le style de l'en-tête ou du pied. Les chaînes vides après
expansion suppriment la zone, sauf lignes vides quand une autre ligne est
non vide (`:150-195`). `headerExtension`/`footerExtension` réservent
`max(0, hauteur du texte - offset y)` en plus de
`staffHeaderFooterPadding` (1 sp) : le premier système d'une page descend
de `headerExtension + padding` (`pagelayout.cpp:177,199-201`) et le test de
saut de page, la justification et `distributeStaves` retirent
`footerExtension + padding` du bas de page (`:136-138,253-275,702`). La
fraction réservée est refaite après connaître le nombre de pages pour
`$n`/`$N` (`scorepageviewlayout.cpp:256-262`).

**Styles et héritage** (`styledef.cpp:464-466,593-611,1547-1611`,
`rw/compat/compatutils.cpp:773-818`, `legacy-style-defaults-v{1,2,3,302}.mss`) :
les champs ajoutés à `StyleSettings` (booléens, six chaînes par en-tête/pied,
tailles/styles/interlignes/dépendance au spatium/offsets des quatre styles
`header*`, `footer*`, `copyright*`, `pageNumber*`, `staffHeaderFooterPadding`)
sont lus par `style.rs`/`style_header_footer.rs`, écrits par
`write/style_header_footer.rs`, testés dans `style_round_trip.rs`. Les
défauts 4.7.4 ont l'en-tête `$p` aux bords et le copyright `$C` au pied ;
v1–v3 ont `showHeader=0`, `$p` dans `evenFooterL`/`oddFooterR`, le copyright
`$:copyright:` au centre et 8 pt à 5 mm du bas ; v302 a le `$p` dans
l'en-tête (11 pt gras) et le copyright au pied (9 pt, 5 mm). Pour
`mscVersion < 440`, `map_header_footer_styles` recopie les styles
header/footer dans copyright/pageNumber selon la présence de `$[cC]` et
`$[pPnN]` ; pour `<= 114`, `showPageNumberOne` transforme les bords du pied
en `$P` (`read114.cpp:3105-3108`). `showPageNumber` et
`pageNumberOddEven` sont lus/écrits mais, en 4.7.4, seuls les booléens
`header*/footer*` et les macros pilotent la mise en page.

**Option** : `EngraveOptions::header_footer` (faux par défaut, inactif en
géométrie écran et en mode horizontal `one_system_per_page`) ; façade
`EngraveOptions`, CLI `--svg-header-footer`, wasm `headerFooter?` (ajout
facultatif) et `scripts/oracle/engrave/ours.sh`. Options absentes ou fausses :
SVG identique octet pour octet (tests `engrave_header_footer.rs`,
`header_footer.rs`).

**Limites** :

- valeurs hors modèle : `$f`/`$F` (chemin), `$d` (date du jour), `$m`/`$M`
  (date de fichier), `$i`/`$I` (`partName` d'excerpt), `$v`/`$r`
  (`programVersion`/`programRevision`) et tout tag inconnu donnent une chaîne
  vide ; `$t`/`$T` ne sont pas dans le C++ 4.7.4 et restent donc littéraux
  (`$t`), comme la branche par défaut ;
- pas d'horloge ni de chemin de fichier (bibliothèque portable) ;
- les polices de texte demandées ne sont pas embarquées : Edwin remplace
  FreeSerif/les faces absentes ; les attributs de cadre, couleur, alignement et le balisage riche
  de l'en-tête ne sont pas gravés ;
- `<page-offset>` (`Score::pageNumberOffset`) n'est pas porté par le modèle
  (`pageNumberOffset` reste 0) ;
- les offsets `copyrightOffset`/`pageNumberOffset` sont modélisés et écrits
  mais, comme dans `HeaderFooterLayout::formatForMacro`, ne décalent pas les
  fragments de macro ;
- `PageSpec` ne porte que les marges impaires : un style à marges paires
  différentes ne décale pas le texte du pied de page indépendamment du
  système.

**Mesures** (rendu 1100 px de large, boîtes d'encre du bas de page en pixels,
notre / référence MuseScore 4.7.4) : `moonlight` page 4 (notre page 3)
`(53,1465,60,1475)` / `(52,1466,58,1475)`, page 3 `(1041,1465,1048,1475)` /
`(1042,1466,1047,1475)` — le « 4 » manquant est à gauche, le « 3 » à droite ;
`testTboxWords1` pages 1–3 : copyright centré seul puis numéros « 2 » à
gauche et « 3 » à droite, `(53,1462,583,1476)` / `(53,1463,577,1476)` pour la
page 2 (largeur d'Edwin environ 6 px plus large que FreeSerif à cette
échelle). Notre gravure de `moonlight` compte 6 pages (« 2 » à « 6 ») contre
5 références dans `oracle-base17` (écart de pagination antérieur à l'option ;
la répartition ne change pas avec `header_footer` sur ces témoins, extension
nulle car l'offset v3 de 5 mm dépasse la hauteur du texte de 8 pt). L'effet
de la réservation est vérifié synthétiquement : un score 4.x à deux systèmes
qui tient avec 64 unités de marge passe de 1 à 2 pages quand le copyright
de pied (extension + 1 sp de padding) est activé.

## 106. Largeur de l'armure et marges de l'en-tête (engrave-key-width, 2026-12-24)

Règle (`src/key_layout.rs`, `src/header_layout.rs`) : les signes d'une armure
sont calculés une seule fois par `key_layout::layout(fifths, previous,
naturals, clef, distances)` et cette liste de `(glyphe, ligne, x)` sert à
réserver la place, à mesurer l'en-tête et les rappels et à dessiner. Chaque
signe suit `keySigAddLayout` (`tlayout.cpp:3367-3397`) : écart
`keysigAccidentalDistance` 0,3 sp, doublé quand deux signes diffèrent,
`keysigNaturalDistance` 0,4 sp entre deux bécarres, puis découpe SMuFL
(`cutOutSW`/`cutOutNW` contre `cutOutNE`/`cutOutSE`, lue comme dans
`accidentals.rs`). L'ordre bécarres/altérations vient de
`keySigNaturals`/`keySigShowNaturalsChangingSharpsFlats`
(`tlayout.cpp:3503-3606`) ; la largeur est le bord droit du dernier glyphe
(`tlayout.cpp:3599-3606`), sans écart final après l'armure.

Les distances de l'en-tête sont lues dans `StyleSettings` (et `PageSpec` côté
mise en page) : `barWidth`, `clefLeftMargin`, `keysigLeftMargin`,
`timesigLeftMargin`, `clefKeyRightMargin`, `clefKeyDistance`,
`clefTimesigDistance`, `keyTimesigDistance`, `keysigAccidentalDistance`,
`keysigNaturalDistance`, avec les valeurs des styles hérités 1.x–3.02 dans
`style_legacy.rs`. Après une barre initiale (`createSystemBeginBarLine`,
`measurelayout.cpp:2843-2884`) la clef commence à `barWidth +
clefLeftMargin` ; clef → armure `clefKeyDistance` (0,75), clef → chiffrage
`clefTimesigDistance` (1,0), armure → chiffrage `keyTimesigDistance` (1,0)
(`paddingtable.cpp:116-160`). Après le dernier en-tête d'un début de système,
`needsHeaderSpacingExceptions` (`horizontalspacing.cpp:1346-1362,
1404-1417`) applique `systemHeaderDistance` 2,5 sp (ou
`systemHeaderTimeSigDistance` 2,0 après un chiffrage), plancher 1,5 sp ; la
forme du premier accord/silence (altérations à sa gauche) est prise en compte
avec les paddings armure → altération 1,6 / clef → altération 0,6 /
chiffrage → altération 0,8 (`paddingtable.cpp:118,146,153`). Dans un système,
une armure ou un chiffrage placé au début d'une mesure suit
`keysigLeftMargin`/`timesigLeftMargin` et les paddings table → suivant
(armure → note 1,75, → altération 1,6, → clef/chiffrage 1,0 ; chiffrage →
note 1,35). Le chiffrage reste commun à toutes les portées (la position la
plus large l'emporte, via le segment partagé) et l'armure d'un en-tête
généré est alignée sur la plus large clef des portées. Le chiffrage est
décalé de son roulement gauche (`posX = -shape.left`, `tlayout.cpp:6205`).

Mesures, en espaces depuis le bord gauche du système (origine des glyphes ;
référence / avant / après) :

| témoin | référence | avant | après |
| --- | --- | --- | --- |
| `part-textlines` clef (portée avec armure) | 0,930 | 0,750 | 0,930 |
| `part-textlines` armure (2 dièses) | 4,240 / 5,336 | 4,209 / 5,484 | 4,239 / 5,335 |
| `part-textlines` chiffrage | 7,257 | 7,760 | 7,255 |
| `part-textlines` première note | 13,661 | 14,107 | 13,658 |
| `moonlight` p.1 s.1 armure (4 dièses) | 4,644 / 5,756 / 6,868 / 7,981 | (fait consigné : fin d'armure basse +0,10 à +0,13) | 4,616 / 5,712 / 6,808 / 7,903 |
| `moonlight` p.1 s.1 chiffrage | 9,973 | — | 9,879 |
| `moonlight` p.1 s.2 armure (les deux portées) | 4,645 / 5,757 / 6,869 / 7,981 | — | 4,616 / 5,712 / 6,808 / 7,903 |
| `copypaste_parts` mesure 3 bécarres, relatifs au 1er signe | 0 / 1,084 / 1,612 / 2,696 | 0 / 0,983 / 1,966 / 2,950 | 0 / 1,084 / 1,612 / 2,696 |
| `copypaste_parts` mesure 3 bécarres, absolus | 50,369 / 51,453 / 51,981 / 53,065 | 51,390 / 52,373 / 53,356 / 54,340 | 46,046 / 47,130 / 47,658 / 48,742 |

Les positions absolues de `copypaste_parts` restent décalées de plusieurs
espaces par l'espacement préexistant des mesures (largeur des mesures voisines
avant justification), pas par l'armure : les écarts entre signes et les
distances armure → chiffrage → première note sont identiques à la référence
(à la largeur de glyphe MScore près). Sur `moonlight` (fichier 3.x rendu avec
la police MScore dont les glyphes sont légèrement plus larges que Leland),
la fin de l'armure reste à environ −0,08 sp de la référence ; la première
note des systèmes générés est elle aussi à quelques centièmes (écart de
largeur de glyphe et de noteheads).

Tests : `key_layout.rs` (dièses/bémols en clef de sol et de fa, bécarres
seuls, bécarres puis bémols, armure de rappel, changement d'armure en cours de
système, découpes) ; `header_layout.rs` ; `layout.rs`
(`header_segments_and_first_note_do_not_overlap` mis à jour avec les
distances du tableau de padding) ; `tests/start_repeat.rs` (la largeur d'une
armure n'a plus l'écart final de 0,3 sp : 1 311 au lieu de 1 618 unités après
un en-tête à armure généré, justifié par `layoutKeySig` sans écart final).

Limites : les armures personnalisées/atonales ne sont pas portées ; dans
l'exception d'en-tête vers le premier accord, seule l'extension gauche des
altérations déjà posées est prise en compte (pas les lignes supplémentaires,
arpèges, grappes de notes) ; les polices MScore des fichiers 3.x ne sont pas
embarquées (les glyphes restent ceux de Leland) ; les largeurs de barre et de
crochets gardent les constantes SMuFL existantes.

## 107. Changement d'instrument : texte, armure répétée, hauteur écrite (engrave-instrument-change, 2026-12-24)

Règles portées (MuseScore 4.7.4, `src/engraving/`), code neuf dans
`crates/scoretk-engrave/src/instrument_change.rs` :

- **Texte du changement d'instrument.** `Annotation::InstrumentChange` est un
  `TextBase` de segment, posé par `TLayout::layoutInstrumentChange`
  (`rendering/score/tlayout.cpp:3295-3310`), après les textes de portée
  (`systemlayout.cpp:1308-1314`). Style : Edwin, gras, aligné gauche/ligne de
  base (`styledef.cpp:1613-1631`) ; taille 10 pt en 4.7.4 (`:1614`) et en 3.02+
  (`legacy-style-defaults-v302.mss:994`), 12 pt dans les styles 3.x hérités
  v1/v2/v3 (`legacy-style-defaults-v{1,2,3}.mss:864`), portée par
  `StyleSettings::instrument_change_font_size` (lu, écrit, aller-retour dans
  `style_round_trip.rs`). Le texte est dessiné en `ItemKind::InstrumentChange`
  (classe SVG `InstrumentChange`, `omitted.rs` ne le signale plus que replié
  dans un multi-repos). Position verticale : `TextBase::offsetSid`
  (`dom/textbase.cpp:2820-2854`) n'a pas de cas `INSTRUMENT_CHANGE`, donc
  `Pid::OFFSET` résout vers `instrumentChangeOffset` 0 (`style/textstyle.cpp:
  1212`, `styledef.cpp:1620`), et non vers `instrumentChangePosAbove/Below` ;
  `TextLayout::layoutBaseTextBase` (`rendering/score/textlayout.cpp:34-46`)
  part du haut (ou bas si dessous) de la portée, puis
  `Autoplace::autoplaceSegmentElement` (`autoplace.cpp:39-124`) dégage la
  forme de `instrumentChangeMinDistance` 0,5 sp (`styledef.cpp:1624`), soit
  une ligne de base vers -0,5 sp pour un texte au-dessus.
- **Armure explicite répétée.** `TLayout::layoutKeySig` dessine toujours
  `item->key()` (`tlayout.cpp:3442`) ; `MeasureLayout::addSystemHeader` garde
  un `KeySig` non généré au début du système (`measurelayout.cpp:2639-2651`)
  et l'en-tête généré le reprend. `atoms.rs` émet donc l'événement `KeySig`
  même si `fifths == prev_fifths`, avec `naturals = Rule::plan` (aucun bécarre
  pour une armure égale) et `start_key` pour que l'en-tête de système le
  prenne en charge sans doublon. Rappel de fin de système : `createEndBarLines`
  compare les événements en vigueur avant et au tick et saute s'ils sont égaux
  (`measurelayout.cpp:1627-1629`: `if (key1 == key2) continue;`), car
  `KeySigEvent::operator==` (`dom/key.cpp:229-246`) compare clés et drapeaux,
  pas les ticks ; `courtesy.rs::StartKey::is_change` ne rappelle donc pas une
  armure répétée (`start_key` reste posé pour l'en-tête).
- **Armure de l'en-tête retirée et barre de reprise.** `atoms.rs` garde dans
  `MeasureAtom::start_repeat_chord_x` le x du premier accord d'une mesure à
  reprise (`start_bar.0 == 4`) tel qu'il serait sans armure écrite au début
  (réservation `after_repeat_x`, `atoms.rs:2145`, et réserve de la barre au
  bord gauche de la mesure) ; `align_staves` l'aligne sur la portée la plus
  large comme les `segment_bases` et `merged_measure` le propage à la passe de
  coupure. `system_header::drop_start_key` ne l'emploie que lorsque le segment
  suivant est le premier `ChordRest` : les segments suivants vont à ce x au lieu
  de `next - base` (`close_room` garde son effet pour la clef de fin de système,
  `courtesy.rs:118-177`). Si un chiffrage s'interpose (`KeySig` puis `TimeSig`
  puis accord), `close_room` déplace le chiffrage à la place de l'armure et
  l'écart chiffrage → accord ne change pas. Source : MuseScore garde la
  `StartRepeatBarLine` comme segment propre (`measurelayout.cpp:1102-1117`) et
  l'armure dans l'en-tête (`measurelayout.cpp:2597-2685`) ; la barre et son
  `barNoteDistance` restent donc réservés après le retrait de l'armure
  (`horizontalspacing.cpp:1348-1362`, `paddingtable.cpp:127,131`). Tests :
  `tests/start_repeat.rs`
  (`later_system_changed_key_and_repeat_keep_the_repeat_bar_spacing`,
  `later_system_key_and_time_header_keeps_the_time_signature_in_the_key_place`,
  `repeated_key_header_and_generated_key_header_put_the_repeat_chord_at_the_same_x`).
  Limites : seule l'armure au début d'une mesure à reprise est couverte ; le cas
  d'un chiffrage entre l'armure et l'accord reste le déplacement de
  `close_room`, sans cible dédiée.
- **Hauteur écrite par tick.** `Note::transposition()` lit
  `part()->instrument(chord()->tick())->transpose()` (`dom/note.cpp:1604-1610`)
  via `Part::instrument(Fraction)` (`dom/part.cpp:395-406`).
  `instrument_change::staff_inverse(score, staff, tick)` remplace l'ancien
  `part.instrument.transpose` : `written_pitch.rs::staff_inverse` prend le
  tick, `atoms.rs` le calcule par segment (têtes, altérations, sens de hampe,
  lignes d'espacement, accidentales du rendu transposé) et `curves.rs::
  tie_notes` le calcule par note liée (tick de son accord). Les noms de portée
  par système suivent `SystemLayout::setInstrumentNames` appelé avec
  `lcmTick = curMeasure()->tick()` (`systemlayout.cpp:132-134,2820-2895`) :
  `StaffInfo` garde les changements de noms par mesure (`Part::instrument_at`)
  et `decor.rs` les lit à la première mesure du système (indentation et
  dessin).
- **Texte de portée formaté.** En 3.x, `<size>12</size><bold>1</bold>` d'un
  `StaffText` est conservé dans le format de base des fragments `RichText`
  (`read302/annotations.rs`, port de `TRead::readProperties(TextBase*)`,
  `rw/read400/tread.cpp:4482-4512`) ; le graveur ne lisait que le style
  (10 pt normal). `instrument_change::text_format` résout taille (centièmes de
  point) et gras du premier fragment, utilisés par `place_text` (largeur de
  césure comprise). La position héritée des `StaffText` 3.x vient des anciens
  noms `staffPosAbove/Below` (`style/style.cpp:518-525`) : -2/3,5 sp en
  v1/v3, -4/3,5 en v2, -1/2,5 en v302 et 4.7.4 (`styledef.cpp:1319-1320`) ;
  `StyleSettings::staff_text_pos_above_sp`/`below_sp` (lus, écrits,
  aller-retour) passent dans `PageSpec` et `staff_text_style_y`.

**Contrôle des lecteurs pour l'armure répétée** (non modifiés) : le lecteur
ABC crée une `KeySig` explicite pour chaque champ `K:` même inchangé
(`abc-import/src/reader/build.rs:154-164`, témoin
`abc_import_key_repetee.rs`) ; le lecteur MusicXML en crée une par
`<attributes><key>` (`musicxml-import/src/pass2.rs:1096-1129`) ; LilyPond par
commande `\key` (`lilypond-import/src/builder.rs:3613-3620`, écrasée dans la
même mesure au même tick) ; MEI n'émet les signatures qu'au premier `scoreDef`
suivant (`mei-import/src/reader.rs:346-406`). Avec cette règle, ces armures
explicites répétées sont désormais dessinées comme par MuseScore, sans
bécarres ni rappels.

**Mesures sur les témoins** (`tests/corpus/v3`, SVG 4.7.4 de référence) :

- `change` : « Instrument » présent en gras 12 pt (`ItemKind::InstrumentChange`) ;
  base à -0,591 sp du haut de portée contre -0,588 sp déduite de la référence
  (bas d'encre -0,559 contre -0,542 sp, écart 0,017 sp) ; haut d'encre 0,124 sp
  plus haut (Edwin embarqué contre FreeSerif hérité).
- `testMultiInstrumentPart3` : « A Clarinet » en gras 12 pt, base à -2,000 sp
  contre -2,000 sp (style hérité `staffPosAbove` -2 sp ; bas d'encre -1,954 sp
  en référence) ; « B♭ Clarinet » présent, base à -1,250 sp contre environ
  -1,055 sp : Edwin gras est large (~14,0 sp contre ~12,0 sp en FreeSerif) et
  l'espacement des mesures (autre lot) place la 4e hampe sous le texte, ce qui
  pousse l'autoplace 0,25 sp plus haut ; les 16 têtes ont exactement les mêmes
  lignes que la référence (0,5 à 4,0 sp) ; l'armure -3 de la mesure 3 est
  dessinée (6 bémols = mesures 1 et 3, sans bécarres ; la référence en a 9
  avec l'en-tête du 2e système).
- `layout_elements` : « Change Instr. » présent sur la page.
- `omitted_elements` : plus aucun `instrument-change` pour les trois fichiers
  (les autres éléments non dessinés restent listés).

**Limites** : la police 3.x FreeSerif n'étant pas embarquée, les textes 3.x
sont tracés en Edwin (mêmes positions de base, largeurs et hauteurs
différentes) ; `instrumentChangeOffset` et `instrumentChangeMinDistance` du
`<Style>` ne sont pas modélisés (valeur par défaut 0 / 0,5 sp, seul
`<offset>` de l'annotation est lu) ; les fragments `RichText` mixtes prennent
le format du premier fragment ; l'italique et le formatage explicite des
fragments ne sont pas appliqués aux annotations hors textes libres
(`StaffText`/`Expression`/`SystemText`) ; les largeurs de mesure de `change` et
`testMultiInstrumentPart3` (donc l'x absolu des textes et les coupures de
système) dépendent d'autres lots et n'ont pas été touchées ici.

## 108. Types de barre, repères et répétition de mesure (engrave-barline-types, 2026-12-24)

**Types de barre** — `crates/scoretk-engrave/src/barline_types.rs`, tests
`crates/scoretk-engrave/tests/barline_types.rs`.

- `TDraw::draw(const BarLine*)` (`tdraw.cpp:706-900`, 4.7.4) : la barre
  simple, `BROKEN`/`DASHED` (alias dans `types.h:414-415`) est un trait fin
  en tirets `DashLine` à bout plat (motif Qt `{4, 2}` largeurs de plume :
  la référence SVG de `barlinedelete` montre `53.3334,26.6667` pour une
  plume de 13,33) et `DOTTED` un trait fin pointillé `DotLine`, motif
  `{1, 2}` (vérifié sur le rendu 4.7.4 : `13.3333,26.6667`). Chaque tiret
  ou point est un `Rect` de largeur `barWidth` (aucune primitive nouvelle).
- Largeur : `barLineWidth` (`tlayout.cpp:979-1020`) donne `barWidth` à
  `NORMAL`/`BROKEN`/`DOTTED` ; `barline_width.rs` ajoute les codes 7 et 8.
- Étendue verticale (`tlayout.cpp:1060-1062`) : pour une barre d'une seule
  portée `y1 = 0,5 sp × spanFrom`, `y2 = 0,5 sp × (8 + spanTo)`, avec les
  `spanFromOffset`/`spanToOffset` du `BarLine` de segment ou, pour les types
  du modèle absents de 4.7.4, les préréglages `dom/barline.h:41-48` :
  `Tick` = `BARLINE_SPAN_TICK1` (-1, -7), `Short` = `BARLINE_SPAN_SHORT1`
  (2, -2) (`importmusicxmlpass2.cpp:2055-2061`). Les barres qui relient
  plusieurs portées gardent l'étendue du groupe. `MeasureAtom` porte
  `start_bar_span`/`end_bar_span` et `mid_bars` porte le `BarSpan`.
- `DoubleDotted` et `DoubleShort` n'ont pas d'équivalent 4.7.4 : ils gardent
  la barre double actuelle et restent signalés approximatifs par
  `omitted.rs`. `Tick`, `Short`, `Dotted`, `Broken`, `Dashed` ne sont plus
  signalés (`omitted.rs::bar_drawn`).

**Repères** — `crates/scoretk-engrave/src/rehearsal_mark.rs`, tests
`crates/scoretk-engrave/tests/rehearsal_marks.rs`.

- Abscisse : `TLayout::layoutRehearsalMark` (`tlayout.cpp:4436-4510`). Un
  repère sur un segment à `rtick != 0` reste à l'x du segment. Sur le
  premier segment de la mesure : au début de la mesure (barre) si la mesure
  ne commence pas le système, commence par une reprise, ou n'a pas d'en-tête ;
  au début d'un système avec en-tête sans reprise, à droite du dernier
  élément d'en-tête avant le premier accord/silence (largeur de l'élément
  pour la piste). `DirectionAtom` porte le tick du segment. Le décalage
  `<offset>` et le bornage à la page restent appliqués après.
- Cadre : `TextBase::layoutFrame` (`dom/textbase.cpp:1837-1869`) et
  `TDraw::drawTextBase` (`tdraw.cpp:1701-1725`). Champs de style lus/écrits/
  testés : `rehearsalMarkFramePadding`, `rehearsalMarkFrameWidth`,
  `rehearsalMarkFrameRound` (`styledef.cpp:1369-1379`, valeurs 4.7.4 0,5 /
  0,16 / 0 sp). Héritage : `legacy-style-defaults-v{1,2,3}.mss:735-738`
  écrivent `frameWidth` 0,2 et `frameRound` 20 en unités raster pré-4.70 ;
  `CompatUtils::convertPre470FrameRadius` (`rw/compat/compatutils.cpp:1079-
  1083`, DPI 1200 sur base 360, spatium de base 1,75 mm) donne 0,4031746 sp ;
  `v302.mss:838-841` écrit 0. Les lecteurs convertissent aussi un
  `*FrameRound` explicite d'un fichier antérieur à 4.70. Le carré est au
  moins aussi large que haut (`textbase.cpp:1849-1853`). Les coins arrondis
  sont tracés par quatre `Geometry::Curve` (chemin rempli cubique existant
  des liaisons) et quatre `Rect` de côté ; un rayon nul garde les quatre
  `Rect`. `RehearsalFrame::Circle` est dessiné (anneau d'arcs cubiques) et
  n'est plus signalé par `omitted.rs`. Le cadre reste proportionné à l'em
  de texte effectivement dessiné (départ délibéré du § 59 : le texte des
  repères suit l'em des paroles, pas les 14 pt du style) ; la largeur de
  cadre diffère donc de la référence 4.7.4 comme le texte, mais son centre
  tombe sur l'ancre voulue (0,08 sp sur `barlinedelete`).
- Limites : `checkRehearsalMarkVSBigTimeSig` (timeSigPlacement ABOVE_STAVES
  absent du modèle) et l'alignement à droite (`rehearsalMarkAlign` non
  porté, le modèle aligne toujours au centre) ne sont pas modélisés ; les
  coins arrondis sont une approximation cubique du quart d'anneau.

**Répétition de mesure à côté d'une portée rythmée** — `atoms.rs`.

- `MeasureRepeat` est un signe centré ensuite dans la mesure
  (`MeasureLayout::layoutMeasureElements`, `measurelayout.cpp:1473-1514`) et
  ne réserve que la largeur de son segment : `Segment::ticks()` jusqu'au
  segment actif suivant et `computeSegmentDurationStretch`
  (`horizontalspacing.cpp:748-781`) avec le plus court accord/silence du
  segment. La branche `repeat_one_bar` d'`atoms.rs` n'utilise plus la durée
  totale de la mesure mais ces deux valeurs.
- Le modèle recopie le contenu de la mesure source sur la portée répétée
  (`read/measure_repeat.rs`), ce que MuseScore ne fait pas dans la liste des
  segments : les segments `ChordRest` dont tous les accords/silences et
  annotations appartiennent à une portée répétée sont des fantômes ignorés
  pour l'espacement de toutes les portées (ils gardent un emplacement de
  base de largeur nulle pour que les indices de segment restent alignés),
  et leurs accords/silences sont exclus de `shortestChordRest`. Une mesure
  où toutes les portées sont répétées garde exactement sa largeur de mesure
  entière (branche de repli).
- Mesures : `layout_elements` mesure 8, écart ronde → demi-pause sur la
  largeur de mesure : 0,499 avant/après contre 0,499 dans la référence
  (avant correctif : 0,647) ; largeur de la mesure 33,13 sp contre 33,53 sp
  (écart de justification préexistant). Sur `barlinedelete` : trait court
  y = 1..3 sp contre 0,96..3,04 sp (0,04 sp), barre en tirets centrée à
  0,09 sp de la référence, centre du cadre « 1 » à 0,08 sp. Tests unitaires
  `measure_repeat::tests` : portée répétée devant une portée rythmique et
  mesure entièrement répétée.

## 109. Première portée sans cadre, textes de cadre et mise en forme partielle (engrave-rich-text)

**Première portée sans cadre** (`scoretk-engrave/src/breaking.rs`, test
`tests/first_staff.rs`). Règle : `PageLayout::collectPage`
(`pagelayout.cpp:186-203`) place le premier système d'une page sans cadre à
`margin_top + max(staffUpperBorder, minTop [+ headerExtension +
headerPadding])` ; c'était déjà le cas des pages suivantes, la page 0 partait
sans le plancher `staffUpperBorder`. `assign_pages` applique le plancher avec
`minTop = 0` (avant les skylines), `repaginate` avec le `minTop` mesuré ; pour
`header_footer` l'en-tête n'est ajouté qu'au `minTop` avant le `max`
(`max(staffUpperBorder, minTop + header_extra)`), jamais au plancher. Rien ne
change avec un cadre de titre (`title_frame_height > 0`), en géométrie écran
(`spec.screen`, plancher déjà nul) ni en mode horizontal
(`one_system_per_page`, qui réécrit ensuite `margin_top + max(titleFrame,
minTop)` pour le contrat client). Mesures (première ligne de portée, sp) :
`timesig-05` 12,669 (réf 12,67), `barlinedelete` 12,669 (12,67),
`expression-1` 15,572 (15,57). SVG changés : le premier système de toute page
0 imprimée sans cadre de titre descend au plancher `staffUpperBorder` (les
témoins `timesig-05`, `barlinedelete`, `expression-1`, `moonlight`, `repeat*`,
etc. remontaient jusqu'ici de 7 − `minTop` sp) ; aucun changement avec un
cadre, en écran ou en mode horizontal.

**Texte de cadre** (`credits.rs`). `TextLayout::layoutBaseTextBase1`
(`textlayout.cpp:88-97,111-119`) aligne chaque `Text` enfant d'un `VBox`
indépendamment depuis le haut du cadre (`yoff = topMargin - bb.top()` pour
`AlignV::TOP`) : les styles `Frame` et `instrument_excerpt` ont leur propre
sommet et ne sont plus empilés sous un titre. Sur `testTboxWords1` page 2,
« Text on page 2 » (style `Frame`) et le titre commencent tous deux à
5,67 sp (réf 5,68) ; page 3 le texte `instrument_excerpt` a le même sommet que
le titre ; `layout_elements` place `instrument_excerpt` en haut et, faute de
fausse collision avec ce texte, les crédits bas (compositeur/parolier)
reviennent au bas du cadre (plus proches de la référence). Les autres crédits
ne reculent pas.

**Mise en forme partielle** (`scoretk-engrave/src/rich_text.rs`, test
`tests/rich_text.rs`). Un module unique transforme les fragments `RichText`
(face, taille explicite, souligné, barré) et le style de base en lignes de
runs positionnés, avec avance, boîte d'encre (`ink_left/right`, `top/bottom`,
`ink_width`, `ink_height`, `ink_box`) et `cap`/`descent` pour les ancrages et
hauteurs existants. Il emploie les mêmes tables et fonctions que le texte
simple (`text_glyph(cp, bold, italic)`, `text_run_width`, `text_ink_bounds`,
`text_cap_height`, `text_descent`) : un texte sans balisage émet exactement
les mêmes glyphes, aux mêmes x/y/taille, sans item supplémentaire.
`TDraw::draw(const TextFragment&, ...)` (`tdraw.cpp:1732-1766`) peint le texte
avec les attributs de police (`TextFragment::font`, `dom/textbase.cpp:
859-927`, `font.setUnderline/setStrike`) : le souligné et le barré couvrent
l'avance du run ; sur `expression-1` mesure 4 (`<u>text</u>`), la référence
SVG donne un centre à 21,688 sp, une épaisseur de 0,1233 sp (em = 2,016 sp),
notre rendu 21,684 sp et 0,1221 sp, x = avance exacte du run. Les décalages et
épaisseurs en 1/1000 em, mesurés sur `expression-1` et sur un témoin 4.7.4
synthétique des quatre faces, sont : souligné 109/109/111/123 (Roman/Italique/
Gras/Gras-italique) et épaisseur 61/61/90/90 ; barré 246 au-dessus de la ligne
de base et même épaisseur (tables `post`/`OS/2` Edwin). Le module est employé
par les textes de portée, système et expression (`layout.rs`), les crédits et
les `TBox` (`credits.rs`, `vertical_frames.rs`) et les textes de ligne
(`text_lines.rs`) ; `header_footer.rs` partage `Run` et `run_metrics`. Les
tailles explicites des fragments sont désormais appliquées (`layout_elements`
`Expression` 11 pt hérité, `moonlight` texte de portée 10,1503 pt).

Limites : les tempos gardent leur chemin `<sym>`/Leland Text (texte déjà
gras par le style ; un gras/italique partiel dans des mots de tempo n'est pas
gravé) et les dynamiques personnalisées gardent `dynamic_text.rs` ; pas de
crénage, seule Edwin est embarquée, `<sub>`/`<sup>` restent ignorés ; les
filets sont des rectangles remplis (`Geometry::Beam`) et non des polylignes
tracées ; dans un crédit, la hauteur de ligne d'un fragment de taille mixte
suit le plus grand em de la ligne ; `credit_bold_runs` ne gate plus le gras
des crédits (les fragments `bold` de LilyPond le portent déjà).

## 110. Écran : pas de retrait d'ouverture, et système trop plein sans place

Sur un écran (`PageSpec::screen`), sans nom d'instrument, un premier système
n'a pas de retrait (`PageSpec::drops_opening_indent`, `screen.rs`) : ni
`first_system_indent`, ni la place d'un cadre horizontal (`HBox`) qui ouvre le
système. C'est un choix de scoretk pour les lecteurs à l'écran, pas une règle
de MuseScore ; la page imprimée et les noms d'instruments sont inchangés.
Sur `moonlight`, les 5 sp observés venaient d'un `<HBox>` de largeur 5, pas de
`firstSystemIndentationValue`.

`breaking.rs` : un système `overfull` dont les parties fixes remplissent déjà
la largeur (`available == 0`) est maintenant comprimé au maximum, comme les
autres systèmes trop pleins, au lieu de garder sa largeur naturelle. Les
systèmes sans segment élastique et les silences multi-mesures ne changent pas.
Si l'en-tête seul dépasse l'écran, les notes restent hors champ.

## 111. Lignes et soufflets dans les silences multi-mesures repliés (engrave-mmrest-spans, 2026-12-24)

- **Ancres des lignes dans un silence replié.** Un silence multi-mesures
  replié est un atome `MeasureAtom` d'ordinal = première mesure source et de
  `mm_rest_count` mesures ; les helpers communs sont dans
  `crates/scoretk-engrave/src/folded_measures.rs` (`atom_last_measure`,
  `atom_containing`, `atom_span`, `atom_at_tick`, `atom_ending_at_tick`,
  `atom_covers_span`, `begins_on_system`, `ends_on_system`) et servent à
  `volta.rs`, `text_lines.rs`, `hairpins.rs` et `lines.rs`. Une ancre dont le
  tick tombe dans une mesure source repliée (y compris sur une frontière
  intérieure) se résout comme dans le C++ au segment de la mesure repliée :
  `Spanner::startSegment` / `endSegment` (`dom/spanner.cpp:1062-1130`) via
  `Score::tick2segmentMM` (`dom/utils.cpp:143-171`, qui force le tick au début
  de la mesure MMRest sauf à sa fin) et `Score::tick2measureMM` (`:101-119`) ;
  une fin sur la frontière de fin réelle de l'atome (dernière mesure source
  couverte) reste la barre de mesure de l'atome. `SLine::linePos`
  (`dom/line.cpp:908-940`) et `Score::findChordRestEndingBeforeTickInStaff`
  (`dom/score.cpp:4588-4648`, `tick - eps`, repli sur le premier silence du
  MMRest) donnent la même règle pour l'ottava. Les listes d'atomes portées
  (`atom_covers_span`) et les comparaisons de système (`begins_on_system`,
  `ends_on_system` sur la dernière mesure couverte, pas le seul ordinal)
  emploient ces helpers.
- **Rupture des séries par les lignes.** `scoretk_core::model::derived_mmrest_runs`
  applique `MeasureLayout::breakMultiMeasureRest`
  (`rendering/score/measurelayout.cpp:662-712`) : une volta, un changement
  graduel de tempo ou une ligne de texte **visible** qui commence ou finit
  dans la mesure (`début ∈ [mesure, fin[` ou `fin ∈ [mesure, fin[`), ou
  strictement à l'intérieur de la mesure précédente, ouvre un nouveau
  silence. Le changement graduel de tempo n'a pas encore de variante dédiée
  dans `SpannerType` ; il est reconnu sous `SpannerType::Other("GradualTempoChange")`
  (nom MuseScore conservé par le lecteur 3.x ; le lecteur 4.x ignore encore
  les spanners inconnus). Appelants de `derived_mmrest_runs` : `atoms.rs`
  (graveur) et `scoretk-musicxml-export` (`exportmusicxml.rs`, `measureStyle`)
  ; les tests ciblés `scoretk-musicxml-export --test noyau_export` passent
  (l'export peut désormais scinder un `<multiple-rest>` là où MuseScore le
  fait).
- **Tests.** `crates/scoretk-engrave/tests/mmrest_spans.rs` (partition
  1 mesure de notes + 4 mesures vides repliées + 1 mesure de notes) : fin à la
  fin de la 3e mesure vide, début à la 3e, traversée complète pour soufflet,
  pédale et ottava, et coupure de système après le silence ; la même partition
  sans repliement garde le rendu des tests existants (`hairpins`, `lines`,
  `text_lines`, `voltas`, `mmrest_*`, `timetick`). Tests unitaires
  `scoretk-core` (`model::mmrest::tests`) : volta, tempo graduel, ligne de
  texte, ligne invisible sans effet, soufflet sans effet.
- **Limites.** `text_lines.rs` garde son absence d'ancre `TimeTick` (premier
  `ChordRest` de la mesure) ; la résolution ne distingue pas les spanners
  par voix. `GradualTempoChange` n'est pas encore lu en 4.x ni dessiné,
  seule la rupture de série est portée.

## 112. Dernier système et segments sans élément visible (engrave-last-system, 2026-12-24)

**Remplissage du dernier système** — `crates/scoretk-engrave/src/breaking.rs`.
`SystemLayout::shouldBeJustified` (`systemlayout.cpp:459-489`) compare
`curSysWidth` à `targetSystemWidth` : `HorizontalSpacing::
computeSpacingForFullSystem` (`horizontalspacing.cpp:47-89`) démarre le
curseur à `system->leftMargin()`, donc `curSysWidth` inclut l'indentation
gauche, tandis que `targetSystemWidth` est toute la largeur imprimable
(`systemlayout.cpp:136-138`). Le rapport de `breaking.rs` est désormais
`(width + indent) * 1024 / spec.printable_width` ; le choix des mesures du
système reste `width > printable` (les deux formes sont équivalentes) et les
sources LilyPond (`ragged_lines`) ne passent toujours pas par ce rapport.
Test unitaire : `a_last_system_whose_fill_including_indent_passes_the_limit_is_justified`.
`testTempoPrecision` (largeurs de mesures [51,8 ; 45,1] sp dans la référence)
passe de [16,0 ; 9,3] sp à [51,7 ; 45,1] sp : le système est étiré comme chez
MuseScore.

**Segments sans élément visible** — nouveau fichier
`crates/scoretk-engrave/src/inactive_segments.rs`, câblé depuis `atoms.rs` et
`timetick.rs`. `Segment::createShape` (`dom/segment.cpp:2571-2670`) met le
segment visible dès qu'il a un élément sur une portée montrée, même un silence
invisible ou « gap » ; `Segment::allElementsInvisible`
(`dom/segment.cpp:1360-1382`) renvoie toujours `false` pour `ChordRest` ;
`Segment::isActive` (`dom/segment.h:135`) reste donc vrai,
`Measure::computeTicks` (`dom/measure.cpp:3423-3429`) garde ces segments comme
bornes de durée et `HorizontalSpacing::ignoreSegmentForSpacing`
(`horizontalspacing.cpp:328-331`) ne les ignore pas : ils gardent leur ressort
de durée. Seul `Segment::shortestChordRest` (`dom/segment.cpp:2905-2922`)
change : il saute les silences « gap » et, quand
`Measure::hasVoices(staff, tick, ticks, /*considerInvisible*/ true)`
(`dom/measure.cpp:2360-2415`) trouve un élément en voix 2..4 sur la portée,
saute aussi les accords/silences invisibles. Un `Chord` ne peut pas être
invisible (`Chord::getProperty(Pid::VISIBLE)`, `dom/chord.cpp:1670`) : un
accord aux notes invisibles compte donc. Pour un segment sans accord/silence
compté, `computeSegmentDurationStretch` (`horizontalspacing.cpp:748-781`)
prend la branche polyrythmique avec le plus court du segment précédent, ce qui
donne à chaque noire d'un segment invisible la moitié de l'étirement d'une
blanche ; un segment avec un accord/silence compté gardait alors la règle
ordinaire existante (restriction levée au § 144 : la branche polyrythmique
s'applique désormais à tous les segments). Vérifié avec `mscore` sur
`testWedge4` à page doublée (non justifié) : silences invisibles en voix 2
sous des blanches = [18,51 ; 11,66] sp, sans les soufflets = [18,51 ; 11,66]
sp (les soufflets ne changent rien), silences visibles = [18,51 ; 15,25] sp.
Accord aux notes invisibles seul (demi-silence et accord invisibles, voix 2
présente) : [18,51 ; 9,19] sp, soit le calcul où l'accord compte. Sur
`testWedge4`, les largeurs rendues passent de [62,4 ; 44,3] sp (système étiré)
à [18,6 ; 11,7] sp contre [18,5 ; 11,7] sp dans la référence ; les trois
soufflets restent ancrés aux segments des silences invisibles (abscisses
relatives comparées à ±0,15 sp de la référence). Tests unitaires :
`invisible_voice_two_rests_under_half_notes_are_skipped`,
`an_invisible_rest_alone_in_voice_one_is_counted`,
`gap_rests_are_skipped_even_alone_in_voice_one`,
`a_chord_with_invisible_notes_still_counts`,
`segment_duration_stretch_matches_compute_segment_duration_stretch`.

Limites : le modèle ne porte pas de `<visible>` au niveau du `Chord` (MuseScore
ne peut l'écrire, seuls notes et tiges le portent) ; `Measure::hasVoices` est
évalué sur les éléments du modèle hors contenu copié d'une répétition de
mesure ; `copypaste_parts` reste chez nous un système unique où la dernière
mesure est comprimée (départ assumé de `breaking.rs` sur le dernier système,
antérieur à ce lot), alors que la référence la place seule sur un système
court non étiré.

## 113. Têtes de note : table complète et repli Bravura (engrave-noteheads, 2026-12-24)

**Table** — `crates/scoretk-engrave/src/notehead.rs`.

- `NOTE_HEADS` porte la table `noteHeads[2][int(NoteHeadGroup::HEAD_GROUPS) - 1]
  [int(NoteHeadType::HEAD_TYPES)]` de `dom/note.cpp:89-318` (4.7.4), soit
  2 directions × 74 groupes × 4 colonnes (ronde, blanche, noire, brève). Les
  148 lignes ont été comparées à la source C++ ; les 592 cellules non vides
  pointent vers un glyphe du sous-ensemble SMuFL.
- `head_name(head, group, duration, stem_up)` suit `Note::noteHead`
  (`dom/note.cpp:916-979`) : `Auto` prend la colonne de `duration.head_type()`
  (`TDuration::headType`), une cellule vide (`noSym`) retombe sur la tête
  normale de la même colonne (`:972-976`), et les variantes historiques de
  `NoteHeadType` dessinent une noire tout en restant signalées par
  `omitted.rs` (`head_drawn` ne classe plus comme omis les groupes qui ont
  désormais leur glyphe).
- Les groupes absents de l'énumération du pivot (Walker, Funk, noms de note,
  rudiments suisses) arrivent par `NoteHeadGroup::Other(nom)` et sont rangés
  par leur nom XML `TConv::fromXml` (`types/typesconv.cpp:1145-1235`) ; les
  autres valeurs retombent sur `Normal`. `Fa` change de sens avec la hampe
  (`noteShapeTriangleRight*` hampe en bas, `noteShapeTriangleLeft*` en haut) ;
  `BrevisAlt` en noire donne `noteheadBlack`. Le lecteur 3.x lit désormais
  `<head>` comme un `NoteHeadGroup` (nom ou entier de compatibilité
  `TConv::fromXml`, `:1252-1270`) et non comme un `NoteHeadType`
  (`read302/chord.rs`, `notation_names::note_head_group`) ; le lecteur 4.x
  partage la même conversion.

**Glyphes** — `scoretk-smufl` / `scripts/gen-smufl-subset.py` (jalon A,
`b0c7c77b`).

- La commande reste `python3 -I scripts/gen-smufl-subset.py
  crates/scoretk-smufl/fonts/leland crates/scoretk-smufl/src/glyphs.rs` ; le
  script lit en voisin `../bravura` (`Bravura.otf`, `bravura_metadata.json`)
  pour les 213 glyphes de têtes absents de Leland (mappage explicite des noms
  SMuFL, les contours CFF de Bravura étant nommés `uniXXXX`). Les 420
  enregistrements Leland précédents sont conservés à l'identique ; le
  générateur produit 633 glyphes, 32 686 arêtes et 631 ancres, dont
  `noteheadOrigin`.
- `glyphs.rs` passe de 811 763 à 1 114 586 octets (+302 823) ; les fichiers
  Bravura livrés sous `crates/scoretk-smufl/fonts/bravura/` pèsent 1 251 536
  octets. La police n'est pas embarquée dans le binaire, seuls les glyphes
  générés le sont. `Bravura.otf`, `bravura_metadata.json`, `OFL.txt` et
  `README.md` sont déclarés dans `NOTICE` et `docs/licences-tierces.md` ; le
  nom réservé « Bravura » n'est employé dans aucun identifiant.

**Géométrie** — `atoms.rs`, `layout.rs` et consommateurs.

- Les atomes normalisent `event.x` sur le bord gauche de l'encre de la tête
  (`place_chord` recule l'origine du glyphe de `bbox.left`) ; la largeur vient
  du glyphe réel et non plus de `noteheadBlack`. La hampe suit l'ancre SMuFL
  `stemUpSE` / `stemDownNW` (`stem_anchor_x`), les lignes supplémentaires et
  les points utilisent la boîte d'encre et `headBodyWidth = bbox.right +
  bbox.left` (`dom/note.cpp:988-998`, `chordlayout.cpp:1363-1419,
  2754`). `head_shape_left` / `segment_shape_left` reproduisent le centrage
  `centreChords` (`chordlayout.cpp:1839-1868`) : une tête plus large que la
  noire nominale est centrée (décalage de la moitié de l'excédent) et une tête
  plus étroite est décalée à droite ; les cellules `Normal` gardent leurs noms
  et, Leland ayant un bord gauche nul, la sortie d'une noire normale reste
  inchangée. Pour une blanche/ronde de Leland (largeur 373 contre 325 pour la
  noire), l'extension vaut 0,096 sp, d'où la mise à jour des tests
  `a_measure_rest_in_12_8_lasts_the_whole_measure` et
  `an_empty_staff_advances_by_the_shared_segment_width`.
- `align_staves` conserve la portée des segments par portée en utilisant la
  base commune alignée du segment précédent (et non plus la base du seul
  premier segment de la première portée, qui disparaissait quand une portée
  avait moins de segments).
- `segment_bases` porte l'origine de l'accord (encre moins
  `segment_shape_left`) ; `start_repeat_chord_x`, que
  `system_header::drop_start_key` compare à ces bases, suit la même
  convention.
- Les consommateurs de largeur/boîte de tête ont été alignés sur la nouvelle
  convention : accidentales (`chords_shape`, dièses/altérations empilées),
  collisions de silences (`rests::chord_ink`), liaisons et slurs
  (`curves.rs` : centre, bords, hampe), têtes couchées/arpèges, liasses
  (`layout::beam_stem_x`, `tuplet.rs`), trémolos, doigtés et collisions de
  slurs. Les tests unitaires de la caisse passent (359 tests) ainsi que
  `tests/omitted.rs`, `tests/noteheads.rs` et les tests d'import
  `note_head_group.rs` / `note_head_type.rs`.

**Mesure** sur `tests/corpus/v4/testNoteheads2.mscx` :

- Les 26 mesures de têtes (systèmes 1 et 2) ont la bonne géométrie de glyphe
  (largeur/hauteur à 0,001–0,011 sp de la référence SVG, écart d'arrondi de
  la mesure des contours), les premières notes sont à 1,340–1,347 sp de la
  barre contre 1,340 sp, et les secondes notes des mesures 2 à 10 sont à
  0,007 sp près de la référence.
- Les largeurs des mesures 2 à 10 sont `[9.076, 8.933, 8.945, 9.274, 8.937,
  9.135, 9.076, 9.486, 9.147]` sp contre `[9.080, 8.936, 8.948, 9.278, 8.940,
  9.138, 9.080, 9.490, 9.150]` sp (écart ≤ 0,004 sp).
- Le dernier système (mesures 11–13) garde l'écart préexistant de largeur
  (`breaking.rs`, remplissage du dernier système) : les têtes y sont à
  ±0,071 sp ; il n'est pas corrigé ici.
- `crates/scoretk-engrave/tests/noteheads.rs` vérifie les 8 cellules des 26
  groupes du modèle, les 48 noms `Other`, les replis de colonne vide, `Fa` et
  `BrevisAlt`, et l'existence de chaque glyphe dans `scoretk_smufl`.

Limites : les têtes de batterie (`HEAD_CUSTOM` du `Drumset`), les schémas de
têtes (`NoteHeadScheme`) et les têtes de tablature ne sont pas modélisés ; le
`NoteHeadType` historique hors Auto/Ronde/Blanche/Noire/Brève reste signalé
omis même s'il dessine une noire ; les réserves de grâces et certains
espacements de secondes gardent la largeur nominale noire comme approximation
préexistante.

## 114. Éléments `<visible>0</visible>` : point d'orgue, armure, métrique, tête de note

Logique dans `invisible_items.rs`, tests dans `tests/invisible_items.rs`.

- **Point d'orgue** : `Annotation::visible` répond `true` (les exports s'en
  servent) ; le graveur et le relevé des omissions lisent `Fermata::visible`
  (`engravingitem.cpp:273`).
- **Armure et métrique** : restent en vigueur (altérations, ligatures, en-têtes
  suivants). Un segment dont toutes les signatures sur les portées affichées
  sont invisibles ne prend aucune place (`dom/segment.cpp:1360-1398`,
  `horizontalspacing.cpp:330`). L'en-tête de système réutilise l'élément caché
  et n'en dessine donc pas (`measurelayout.cpp:2630-2700`). Le rappel en fin de
  système est un élément neuf, qui ne copie pas le drapeau (`:1811-2040`) : il
  reste dessiné. Vérifié avec MuseScore 4.7.4, en milieu et en tête de système.
- **Note** : plus de tête ni de points (`dom/note.cpp:2092`) ; la hampe, le
  crochet et la ligature restent. L'altération lue garde sa visibilité, une
  altération calculée prend celle de la note (`:2193`). Lignes supplémentaires
  selon `chordlayout.cpp:1310-1430` ; pas de conflit de seconde avec une note
  cachée (`:2367`) ; à l'unisson, une seule tête cachée force le partage
  (`:1997-2006`).

Limites : `<Stem>`/`<Hook>` `<visible>0` ne sont pas lus par les importeurs
(TODO dans `read4xx/mod.rs` et `read302/chord.rs`). La forme d'une tête cachée
compte encore dans l'espacement et la skyline. Repéré à la lecture, non
corrigé : `mirrored_heads` garde le côté opposé après une seconde, alors que
`chordlayout.cpp:2367-2380` y ramène la note suivante non conflictuelle.

## 115. Loi des ressorts à la justification (engrave-spring-law)

Règle : un système justifié étire chaque segment selon son ressort, et non au
prorata de la largeur naturelle. Largeur finale = `max(plancher, F × stretch)`,
où `stretch` est l'étirement de durée du segment et `F` la force commune qui
remplit exactement le système ; la constante du ressort est `1/stretch`, la
prétension `plancher × (1/stretch)` (`horizontalspacing.cpp:185-227`
`justifySystem`, `:1087-1115` `stretchSegmentsToWidth`). Sur un système
comprimé, le plancher est `max(minimum, naturel réduit)` avec
`stretchReduction` 0,67 puis 0,34, 0,01, 0 (`:135-182`
`squeezeSystemToFit`, `systemlayout.cpp:415-421`).

Clef au milieu d'une mesure (`:634-680` `moveRightAlignedSegments`, `:1109`,
`dom/segment.h:325`) : le ressort de l'accord précédent couvre toute la
distance jusqu'à l'accord suivant, clef comprise ; la largeur de la clef est
retirée après l'étirement (`justify::right_aligned_width`). Le calcul reste en
entiers, avec un tri stable, et le système finit exactement à la largeur visée.
Tests : `tests/spring_law.rs`.

Mesures (largeurs en sp, référence → avant → après) :

- testTuplets8 : [40,0 33,2 33,2] → [41,4 32,7 32,7] → [40,2 33,3 33,3] ;
- copypaste_tuplet_01 : [55,1 51,3] → [55,8 50,9] → [55,4 51,4] ;
- barline01 (quatre premières) : [52,8 46,1 52,9 48,3] → [52,4 45,3 52,8 47,9]
  après, plus loin de la référence d'au plus 0,8 sp ;
- clef-1 : [28,0 16,0 12,5] → [26,7 16,4 12,7], inchangé par la règle de clef ;
- moonlight, mesures autour d'une clef : 42 à 65,8 en référence, 67,3 → 66,6 ;
  63 (65,9 ; 66,0) et 64 (55,6 ; 55,4) inchangées ; 65 à 49,1, 50,3 → 50,3 ;
- partExclusion-1 : [33,6 36,4 26,9] en référence, [32,3 38,9 25,6] sans la
  règle de clef, [33,3 37,0 26,6] avec ; copypaste_parts-1, mesures 2 et 3,
  s'écarte de 0,4 et 0,3 sp de plus.

Limites :

- la réduction des marges de forme par `squeezeFactor` n'est pas modélisée ;
- le modèle ne porte pas `userStretch` ;
- dans notre largeur naturelle, la clef s'ajoute à l'accord précédent, alors
  que MuseScore la loge dans sa largeur quand il y a la place (`:262-430`) ;
- les segments de respiration, eux aussi alignés à droite, suivent désormais le même calage (§ 142) ;
- la seconde boucle de compression (`min_scale < 1024`) est inchangée ;
- `extraLeadingSpace` et `applyCrossBeamSpacingCorrection` sont hors périmètre.

## 116. N-olets imbriqués : décalages manuels et placement automatique (engrave-tuplet-autoplace, 2026-12-25)

- **Modèle et `.mscx`.** `Tuplet` (`crates/scoretk-core/src/model/layers/metric.rs`)
  porte `user_p1`/`user_p2` (`UserOffset`, espaces) et `autoplace` (vrai par
  défaut). Les lecteurs 3.x (`read302/chord.rs`) et 4.x (`read4xx/mod.rs`) lisent
  `<p1>`/`<p2>` (`TRead::read(Tuplet*)`, `read400/tread.cpp:1469-1472`,
  `read410:1609-1612`, `read460:1554-1557`) et `<autoplace>`
  (`read410/tread.cpp:531`). `scoretk-musescore-export` les réécrit seulement
  s'ils diffèrent du défaut (`write/twrite.cpp:557-560, 3328-3329` : point nul
  à 1e-4 près) ; aller-retour testé par `tuplet_offsets.rs`. Les exports
  MusicXML/MIDI/LilyPond sont inchangés.
- **Ordre et décalages (`tuplet.rs`, `tuplet_autoplace.rs`).**
  `layoutTupletAndNestedTuplets` (`tupletlayout.cpp:94-109`) pose les n-olets
  intérieurs avant leur parent, les frères en ordre inverse et les n-olets de
  premier niveau en ordre inverse d'apparition (`systemlayout.cpp:1745-1759`) ;
  `TupletAtom` porte `user_p1`/`user_p2`/`autoplace`. Les décalages sont ajoutés
  après les cas de silence et les pentes, avant `l2l`/`l2r` et le calcul du
  numéro (`tupletlayout.cpp:533-534`), en 1/1024 sp (`sp * 1024`).
- **Horizon et placement automatique (`tuplet_autoplace.rs`, câblage
  `layout.rs`).** À l'appel de `layoutTuplets` (`systemlayout.cpp:1221-1236`),
  l'horizon contient lignes de portée, barres, métriques, accords/silences
  (têtes, hampes, ligatures, ornements de grâce, trémolos, arpèges), liaisons
  (`layoutTiesAndBends`), articulations proches (`chordlayout.cpp:1166`) et
  doigtés ; les traits de phrase ne sont pas encore posés (`:1242`) et sont
  exclus. Les ligatures entrent avec leur forme en escalier (`BeamSegment::shape`,
  `beam.cpp:819-865`), pas leur boîte englobante (qui surélevait les numéros des
  ligatures pentues). La forme d'un n-olet est celle de `fillTupletShape`
  (`tlayout.cpp:6402-6437`) : escalier des lignes de crochet à
  `tupletBracketHookHeight` + boîte du numéro. `Autoplace::autoplaceMeasureElement`
  (`autoplace.cpp:128-202`) dégage la forme de `tupletMinDistance` = 0,5 sp
  (`styledef.cpp:1974`, `dom/tuplet.cpp:58`) multiplié par l'échelle de portée,
  puis l'ajoute au côté choisi de la skyline. `itemsShouldIgnoreEachOther`
  (`autoplace.cpp:394-443`) n'écarte que l'élément lui-même ; avec
  `tupletOutOfStaff` vrai (défaut `styledef.cpp:715`, seul cas porté) les
  n-olets évitent aussi les lignes de portée et les autres n-olets.
  `<autoplace>0` ne bouge pas et n'entre pas dans l'horizon.
- **Mesures.** `testTuplets8` : le crochet extérieur de chaque mesure est
  remonté par `<p1>`/`<p2>` et ne traverse plus le « 5 » intérieur ; la ligne de
  crochet et son point p1 relatifs à la portée coïncident avec la référence
  (±3 unités), le crochet vertical restant à 0,75 sp au lieu de 1 sp (style
  hérité 3.x non modélisé). Les collisions des éléments intermédiaires
  n'examinent plus que les éléments directs (`Tuplet::elements()`,
  `tupletlayout.cpp:395-417, 455-490`) : les hampes du n-olet imbriqué ne
  surélèvent plus le crochet parent. Les « 5 » intérieurs (autoplace vrai)
  remontent de 0,185–0,217 sp pour atteindre 0,5 sp sous la ligature, soit
  ~0,55 sp dans la référence (l'écart absolu venant de la ligature elle-même,
  déjà ~0,2 sp plus haute chez nous). `copypaste_tuplet_01`
  et les quatre triplets de `moonlight` page 1 montent de 0,151 sp (0,35 sp →
  0,50 sp sous la ligature ; ~0,55 sp en référence). `voiceswitching` : les
  crochets imbriqués s'empilent comme dans la référence (déplacements > 0,1 sp
  attendus, avant ils se chevauchaient). `voices` : aucun n-olet dans le fichier.
- **Fact 4, `voices.mscx` page 1.** Le « 2 » n'est pas un numéro de n-olet mais
  un `Fingering` portant `<offset x="1.05809" y="-4.67501"/>` ; le modèle
  `Fingering` n'a pas de champ décalage et `read_fingering` l'ignore, d'où le
  placement sous la portée par la règle par défaut. Ce n'est pas le placement
  des n-olets ; non corrigé ici.
- **Limites.** `tupletOutOfStaff` < 0,5 sp n'est pas lu (branche fausse de
  `itemsShouldIgnoreEachOther` non portée) ; la hauteur de crochet des styles
  hérités 3.x (`tupletBracketHookHeight` = 1 sp dans
  `legacy-style-defaults-v3.mss:435`, 0,75 sp en 4.7.4) n'est pas modélisée ;
  les n-olets traversant un système restent non dessinés (`tuplet.rs`) ; les
  liaisons de phrase, les doigtés décalés par `<offset>` et les ligatures
  déplacées entre portées restent hors de cet horizon (`merge_moved` garde la
  boîte des éléments déplacés). Dans `voiceswitching`, le numéro des n-olets
  4:4 reste « 1 » (ratio réduit) au lieu de « 4 » : écart antérieur, sans
  rapport avec ce lot.

## 117. Secondes : les têtes du bon côté de la hampe (engrave-seconds)

Règle, source `chordlayout.cpp` 4.7.4 ; code dans
`crates/scoretk-engrave/src/seconds.rs`, seule source du x d'une tête
(`head_shifts`).

- Côté (`layoutChords2`, `:2316-2430`) : parcours du bas vers le haut hampe
  montante, du haut vers le bas hampe descendante ; un conflit (lignes égales
  ou voisines, deux notes visibles) change de côté, et la première note sans
  conflit après une tête renversée revient.
- Position (`:2710-2741`) : tête renversée à DROITE d'une hampe montante
  (`stemPosX - largeur de hampe`), à GAUCHE d'une descendante
  (`-headBodyWidth + largeur de hampe`). Recouvrement : l'épaisseur de hampe,
  aussi pour une ronde, nul pour une carrée.
- Points : une seule colonne par accord, après la tête la plus à droite
  (`:2754-2759`).
- Espacement : les têtes renversées font partie de la forme de l'accord, à
  droite hampe montante, à gauche hampe descendante, sur chaque segment et
  non plus seulement aux bords de la mesure.
- Extrémités des liaisons sans hampe : décalées avec la tête
  (`slurtielayout.cpp:438-441`).

Limites :

- un accord à la fois : les voix de même sens ne sont pas fusionnées
  (`Chord::combineVoice`), et `userMirror` (`<mirror>`) n'est pas lu ;
- la direction imposée par une ligature n'est pas connue à l'espacement ni
  des altérations, des petites notes et des mélismes (direction de l'accord) ;
- la hampe des grandes notes reste centrée sur le bord de la tête, alors que
  MuseScore la loge dans la tête (`tlayout.cpp:5143-5215`) : écart d'une
  demi-épaisseur, antérieur à ce lot.

## 118. Remplissage vertical : compter les cadres (engrave-page-fill)

Règle : `PageLayout::distributeStaves` pousse dans `vgdl` une entrée fixe par
système-cadre (`if (system->vbox())`, `pagelayout.cpp:628-634`) en plus des
entrées par portée visible, y compris la portée qui suit un cadre
(`addSpaceAroundVBox(false)`, `:686-688`). Le plafond du remplissage est
`maxPageFillSpread × vgdl.size()` (`pagelayout.cpp:761`) : chaque cadre compte
donc comme une entrée de plus, sans facteur d'étirement ni espace reçu
(`addSpaceAroundVBox` met `m_fixedHeight`, `verticalgapdata.cpp:83-91`).
Un `TBox` compte comme un `VBox` (`box.h:242`, `engravingobject.h:476`
`isVBoxBase`, `system.cpp:217-222`), et deux cadres successifs donnent deux
systèmes donc deux entrées (`systemlayout.cpp:195-204` : le système d'un
`VBox` est rendu seul).

Dans `vertical.rs`, `spread` reçoit `frame_entries` et ne s'en sert que pour
`gaps.len() + frame_entries` dans le plafond ci-dessus. `frame_entries` compte
le cadre de titre gardé dans `title_frame_height` (page 0) et les cadres de
`spec.vertical_frames` placés sur la page par `vertical_frames::frames_on_page`
(`place`), cadre après le dernier système compris. Le titre n'est pas compté
deux fois : `prepare` met les cadres dans `vertical_frames`, et `lib.rs`
remet alors `title_frame_height` à zéro. Les pages écran gardent leur mise en
page antérieure (pas d'entrée de titre), hors de la règle MuseScore.

Limites :

- un `HBox` seul après un cadre vertical (`FrameBox` vide) est compté comme une
  entrée de cadre ; MuseScore en ferait un système à portées (`isVBoxBase`
  faux, `systemlayout.cpp:518-533`) : cas rare, non mesuré ;
- les cadres ne déplacent que le plafond : leurs propres distances restent
  fixées par `vertical_frames.rs`.

Mesures (écarts entre bas d'une portée et haut de la suivante, en sp,
référence / avant / après) : `testExcludeInvisibleElements` p. 1
18,5 18,5 18,5 / 16,5 16,5 16,5 / 18,5 18,5 18,5 ; `voiceswitching` p. 1
19,1 19,1 19,1 / 16,5 16,5 16,5 / 18,5 18,5 18,5 (le 0,6 restant est attendu
d'une autre tâche) ; `signe-articulations` p. 1 17,5 17,5 / 17,5 17,5 /
17,5 17,5 ; `barline01` p. 1 sans cadre inchangé. Tests :
`crates/scoretk-engrave/tests/page_fill.rs`.

### Écart normalisé (complément)

Règle : `VerticalGapData` tient un écart **normalisé**, divisé par le facteur
d'étirement (`updateFactor`, `verticalgapdata.cpp:61-69` : le plus grand
facteur gagne). `spacing`, `smallest`, `isFixedHeight` et `addSpacing`
comparent ces valeurs au maximum ; la distance réelle est la distance mesurée
plus l'ajout multiplié par le facteur (`:145-148`). Le plafond
`maxPageFillSpread` porte sur l'ajout normalisé (`:196-205`) : sous un système,
l'écart peut gagner `maxPageFillSpread × spreadSystem`.
`testNoteheads2` : 8,5 + 6 × 2,5 = 23,5 sp (référence 23,5 ; avant 19,2).

Porté dans `vertical_gap.rs` (`vertical.rs` garde `distributeStaves`) :

- maximum : `maxStaffSpread` non divisé ; `maxSystemSpread / facteur` pour le
  premier écart d'un système (`:75-81`) ; `maxAkkoladeDistance / facteur` à
  l'intérieur d'une accolade (`:117-120`) ;
- crochets (`pagelayout.cpp:649-684`) : seuls `NORMAL` et `BRACE` comptent
  (avant, `LINE` comptait), visibles ou non ; l'espace « autour » va à l'entrée
  d'un crochet et à la portée qui le suit, même à travers une portée masquée ;
- report au système suivant dès que le système porte un crochet de ce type
  (`:696-697`), annulé par un cadre (`:635-636`) ;
- un écart au-dessus de son maximum n'est pas « fixe » (égalité seulement,
  `verticalgapdata.cpp:177-180`) : il est ramené au maximum dans la valeur
  normalisée et ne reçoit rien, sans que la distance réelle diminue ;
- `smallest` arrondit à l'unité de mise en page MuseScore (1/360 pouce), pas
  au sp ; 19 passes au plus (`pagelayout.cpp:714-716`).

Limites : les `Spacer` ne sont pas portés (`verticalgapdata.cpp:48-57`,
`pagelayout.cpp:701-703`) ; les crochets portés par une portée exclue de la
mise en page (partie masquée) sont perdus, car elle n'entre pas dans
`StaffInfo`. Mesures inchangées : `testExcludeInvisibleElements` 18,5,
`voiceswitching` 18,5 (réf. 19,1), `signe-articulations` 17,5, `barline01` et
`moonlight` (mêmes positions qu'avant). Tests : `vertical_gap_tests.rs`,
`tests/page_fill.rs`.

## 119. Largeurs des mesures simples et coupure des systèmes

Trois causes corrigées (références MuseScore 4.7.4, largeurs de barre à barre).

- **Barres de mesure selon le style du fichier** (`bar_style.rs`) :
  `barLineWidth` (`tlayout.cpp:979-1020`), `tdraw.cpp:715-870` et, pour les
  voltas, `volta.cpp:343-422` lisent épaisseurs et écarts dans le style, dont
  les défauts 3.x diffèrent (`legacy-style-defaults-v*.mss`). C'était le
  demi-interligne en trop de la première mesure de `repeatNN`.
- **Clef après la signature au premier tick** : un segment `Clef` distinct du
  `HeaderClef` (`read400/measurerw.cpp:360-382`) n'était pas dessiné
  (`clef-1` : largeurs désormais égales à la référence).
- **Clef en cours de mesure** (`clef_spacing.rs`) : elle ne s'ajoute pas à la
  durée ; la note suivante est à `max(position naturelle, bord droit du
  dernier accord + NOTE_CLEF + clef + CLEF_NOTE)`
  (`horizontalspacing.cpp:327-410, 634-678`, `paddingtable.cpp:60, 116`), la
  clef étant calée à droite contre elle. `moonlight` m. 42 : 66,6 → 65,9 sp
  (référence 65,8).

Limites :

- La clef en cours de mesure ne se compare qu'à la forme droite des derniers
  accords (sans test de recouvrement vertical) ; le cas d'une clef en fin de
  mesure garde le placement séquentiel.
- Coupure des systèmes (`change`, `testMultiInstrumentPart3`) : les largeurs
  naturelles concordent, la cause est l'écart **volontaire** de `breaking.rs`
  (`squeezable` : la dernière mesure rejoint le système par compression, tests
  `a_final_measure_*`), là où MuseScore coupe dès que la largeur dépasse
  (`systemlayout.cpp:206`). Non modifié.
- `repeat01` : il reste 0,2 à 0,3 sp par mesure en largeur naturelle (ronde
  jusqu'à la barre), inexpliqué.
- Les autres usages de `THIN_BARLINE_WIDTH` (demi-décalages, décor) restent
  constants.

## 120. N-olets 4:4 bruts et décalage `<offset>` des doigtés (fingoff, 2026-12-25)

Règle (A) : le numéro d'un n-olet affiche les nombres bruts
`<actualNotes>`/`<normalNotes>`, non réduits. `Tuplet::ratio()` est `m_ratio`
rempli tel quel par `setNumerator`/`setDenominator`
(`dom/tuplet.cpp:590-592,626-630` ; `types/fraction.h:54-60` ne réduit pas), et
`TupletLayout::createNumber` écrit `ratio().numerator()` ou
`numerator:denominator()` (`rendering/score/tupletlayout.cpp:186-188`). Le
modèle porte déjà les nombres bruts (`Tuplet::actual_notes`/`normal_notes`) ;
`atoms.rs::tuplet_atom` les recopie dans `TupletAtom::ratio_num`/`ratio_den`
au lieu du ratio réduit. `voices.rs` n'en prend que le quotient pour
`actualTicks`, inchangé. Source : `tlayout`/`tupletlayout.cpp` ci-dessus.
Mesure : dans `voiceswitching` page 1, les quatre nombres 4:4 passent de « 1 »
à « 4 » (les onze nombres 3:2 restent « 3 »). Tests :
`atoms::tests::a_tuplet_atom_keeps_the_raw_actual_and_normal_notes`,
`tuplet::tests::a_4_4_tuplet_shows_the_raw_numbers` ; `SHOW_RELATION` donne
« 4:4 ».

Règle (B) : le `<offset>` et `<autoplace>` d'un doigté sont lus, écrits et
appliqués comme `TLayout::layoutFingering` (`rendering/score/tlayout.cpp:2239-2397`).
Le modèle `Fingering` porte `offset: Option<UserOffset>` et `autoplace`
(vrai par défaut) ; les lecteurs 3.x (`read302/notations.rs`, `read_fingering`
portant `TRead::read(Fingering*)`, `rw/read400/tread.cpp:2595-2602` puis
`readProperties(TextBase*)` `:4283-4349` et `readItemProperties` `:352-354`)
et 4.x (`read4xx/notations.rs`, `rw/read410/tread.cpp:2788-2795`, `:4482-4551`,
`:529-531`) réutilisent `read_offset`/`annotation_offset` et lisent
`<autoplace>`. Aucune conversion 3.x propre au doigté dans `rw/read302/` ni
`rw/compat/compatutils.cpp` (seuls les styles `fingeringAlign`/
`fingeringPosition` y sont migrés). L'écriture (`write_fingering`,
`rw/write/twrite.cpp:1428-1436,1320-1351,550-576`) écrit `<autoplace>0` s'il
est faux et `<offset>` via `point_if_set` seulement s'il est présent et
diffère du défaut nul (`writeProperty`, `:415-436`).

Gravure (`fingerings.rs::place`) : en autoplace, la boîte comparée à la
skyline est translatée par `item->pos()` = `ldata->pos() + m_offset`
(`dom/engravingitem.h:680`), donc contient le décalage de l'utilisateur
(`tlayout.cpp:2313-2316,2349-2352`), tandis que `diff` (`top`/`bottom`) emploie
`ldata->pos().y()` sans le décalage (`:2330,2366`) ; le décalage
s'ajoute enfin à la position dessinée. L'unité est l'espace de la portée
(lecture `TRead::readProperty` multipliant par le spatium,
`rw/read410/tread.cpp:475-489`) : `x` est mis à l'échelle du `mag` de la
portée comme les autres décalages (`staff_len`), `y` est ajouté avant
`scale_staff_range`. Avec `autoplace` faux, `ldata->pos()` reste à l'origine
(`tlayout.cpp:2255-2256,2258,2392-2394`) : position de base = origine de la note +
décalage, sans centrage `headWidth`, sans `tight` ni skyline. Les branches
`offsetChanged`/`rebaseOffset`/`rebaseMinDistance` sont omises : elles ne
servent qu'au glisser interactif (`dom/engravingitem.h:504`, remis à `NONE`
en fin de layout, `tlayout.cpp:2396`).

Mesures `voices.mscx` page 1, boîte d'encre du « 2 » relative à la première
ligne de sa portée (en sp) : référence `voices-1.svg` haut +0,2855, bas
+1,3711, centre +0,8283 ; nous avant +5,5031 au centre, après haut +0,2612,
bas +1,3950, centre +0,8281 (écart de centre 0,0002 sp, soit bien moins que
0,1 sp). Contrôle sans `<offset>` : SVG de `layout_elements` et de
`testExcludeInvisibleElements` page 1 identiques octet pour octet avant/après.
Tests : `crates/scoretk-engrave/tests/fingerings.rs` (dont
`a_user_offset_moves_the_fingering_by_staff_spaces`,
`without_autoplace_a_fingering_uses_the_note_origin_and_its_offset`),
`crates/scoretk-musescore-export/tests/fingering_offsets.rs`.

Limites : les styles `LH_GUITAR_FINGERING`/`STRING_NUMBER` et leurs
placements particuliers (`tlayout.cpp:2379-2387`) ne sont pas modélisés ;
le décalage glissé à la souris (`offsetChanged`) n'est pas porté pas plus
que `rebaseMinDistance` ; `<offset>` des doigtés n'est pas exporté en
MusicXML/MIDI/LilyPond (inchangés par ce lot).

## 121. Numéros de mesure : barre de référence, encre et hauteur (engrave-number-barline)

Règle (`src/measure_number_barline.rs`, `src/measure_number.rs`) :

- **Barre de référence** (`MeasureNumberLayout::refBarlineSegment`,
  `measurenumberlayout.cpp:156-179`). Avec `measureNumberAlignToBarline` ou
  `measureNumberHPlacement == LEFT` (recherche arrière, `:160-167`) : la
  `BeginBarLine` active (générée au début d'un système ou après un cadre par
  `createSystemBeginBarLine`, `measurelayout.cpp:2843-2884`, ou explicite dans
  la mesure), sinon la `StartRepeatBarLine` de la mesure si elle est le premier
  segment (pas d'en-tête de clef/armure/chiffrage avant elle), sinon la barre
  finale de la mesure précédente **du même système** ; une barre finale
  remplacée par la reprise initiale de la mesure suivante est désactivée
  (`createEndBarLines`, `measurelayout.cpp:1654-1680`) et ne compte pas.
  Sans `alignToBarline`, `HCENTER`/`RIGHT` recherchent vers l'avant depuis le
  premier `ChordRest` (`:168-175`) : une barre interne de la mesure, sinon la
  barre finale, ou la reprise initiale de la mesure suivante au même tick
  quand la barre finale est désactivée. `BeginBarLine` et reprises sont à
  l'origine de la mesure ; la barre finale précédente est à
  `-(cadre avant + SharedMeasure.bar)` (elle inclut les points, vérifié par
  `barline_width::width`). Les largeurs de `SharedMeasure.bar` sont celles du
  dessin ; les fichiers 3.x gardent donc l'écart de largeur de barre déjà
  connu (§100).
- **Ancrage horizontal sur l'encre** (`measurenumberlayout.cpp:46-92`) : avec
  `alignToBarline`, `posX = barre.pageX - mesure.pageX + (0, 1/2 ou 1) ×
  largeur` ; sans barre de référence, `0`. Sans `alignToBarline`, `LEFT` avec
  en-tête garde `firstNoteRestSegmentX` (approximé par le premier
  accord/silence ou la fin d'en-tête, comme avant), sinon la barre de référence
  ou `0` ; `HCENTER` garde `0.5 × (x1 + x2)` de `getMeasureStartEndPos` ;
  `RIGHT` prend le bord droit de la barre de référence avant, sinon `x2`.
  Ensuite le bord **d'encre** est décalé (`moveX(-bbox.left)`,
  `-0.5 × (bbox.right + bbox.left)`, `-bbox.right`) : `ink_pen_x` calcule les
  bornes d'encre Edwin avec la même fonte italique que le dessin. Les nombres
  de mesure ne portent plus le décalage d'origine du texte ; les autres textes
  ne changent pas.
- **Collision avec une barre qui traverse les portées**
  (`checkBarlineCollisions`, `measurenumberlayout.cpp:181-223`) : sauté pour
  `HCENTER` ; pour un nombre au-dessus d'une portée, la barre considérée est
  celle de la portée visible précédente, en dessous celle de sa portée ; la
  condition exige une `BeginBarLine` ou `Staff::barLineSpan()` ; marge
  `0.25 sp` (`:201`) : bord gauche de l'encre au moins à
  `barre.pageX + largeur + 0.25 sp` (`LEFT`), bord droit au plus à
  `barre.pageX - 0.25 sp` (sinon). Vérifié sur `on-all-staves` (piano) :
  les numéros de la portée inférieure s'écartent de 0,43 sp.
- **Hauteur** (`measurenumberlayout.cpp:119-154`, `style/textstyle.cpp:565-585`,
  `textbase.cpp:2817-2860`) : `measureNumberPosAbove/Below` sont des
  `Pid::OFFSET` de style, appliqués à la **ligne de base** du texte
  (`TextStyleType::MEASURE_NUMBER`, `TextLayout::layoutBaseTextBase1` avec
  `AlignV::BASELINE`). Au-dessus, la ligne de base est à
  `staff_top + measureNumberPosAbove` (-2 sp par défaut, y compris en
  3.02 où `legacy-style-defaults-v302.mss:769` `measureNumberPosAbove` est en
  fait l'ancien `mmRestRangePosAbove` avant 4.4, `style/style.cpp:463-464` ;
  le décalage mesure vient de `measureNumberOffset`, ligne 750) et la portée à
  une ligne ajoute −2 sp. En dessous, le haut de l'encre reste à `staff_top +
  staff_height + measureNumberPosBelow` (2 sp en v1–v3, 1 sp en v302
  `legacy-style-defaults-v302.mss:770`, porté par `style_legacy.rs`), comme
  avant. La constante
  « calibrée » `-3 sp` de §87 est supprimée : la ligne de base de la
  référence est bien à −2,000 sp (et le haut d'encre à ≈ −3,13 sp avec
  l'italique Edwin).
- **Limites** : `Autoplace::autoplaceMeasureElement`
  (`systemlayout.cpp:1280-1287`, `autoplace.cpp:128-200`) n'est pas encore
  porté dans ce lot : le numéro 5 de `repeat66` reste 0,72 sp trop bas, et il
  ne chevauche pas une volta mais le « 3x », `<endText>` d'une
  `<Spanner type="TextLine">` invisible (`lineVisible` 0), cause corrigée au
  § 124. Les polices de texte historiques (FreeSerif des styles
  1.x–3.01) ne sont pas embarquées : les nombres restent en Edwin, d'où
  l'écart de largeur des nombres à deux chiffres (`moonlight` « 11 ») et le
  demi-écart correspondant. Les largeurs de barres 3.x gardent les constantes
  SMuFL du dessin (§100) ; l'écart de position des reprises 3.x se reporte
  sur le numéro centré (repeat01 mesure 2 : 0,18 sp). Une barre `BeginBarLine`
  générée est modélisée par `decor::initial_barline_drawn` ; une barre
  `BeginBarLine` explicite est portée par `MeasureAtom::begin_bar`.

Mesures (sp, depuis le début de la portée et la première ligne ; x = bord
gauche de l'encre ; y haut = haut de l'encre, y base = bas de l'encre/ligne de
base ; référence 4.7.4 / avant / après) :

| Fichier | N° | x réf / av / apr | y haut réf / av / apr | y base réf / av / apr |
| --- | --- | --- | --- | --- |
| repeat66 | 1 | 0.008 / 0.086 / 0.007 | -3.130 / -3.011 / -3.137 | -2.000 / -1.881 / -2.007 |
| repeat66 | 2 | 23.715 / 23.762 / 23.816 | -3.124 / -2.995 / -3.121 | -2.000 / -1.874 / -2.000 |
| repeat66 | 3 | 42.640 / 42.832 / 42.654 | -3.124 / -2.999 / -3.125 | -1.976 / -1.853 / -1.979 |
| repeat66 | 4 | 59.857 / 60.050 / 59.882 | -3.130 / -3.007 / -3.133 | -2.000 / -1.878 / -2.004 |
| repeat66 | 5 | 77.067 / 79.003 / 77.111 | -3.867 / -3.001 / -3.127 | -2.719 / -1.854 / -1.980 |
| repeat66 (2e système) | 1 | 0.008 / 0.086 / 0.007 | -3.130 / -3.011 / -3.137 | -2.000 / -1.881 / -2.007 |
| repeat66 (2e système) | 2 | 21.945 / 21.954 / 22.009 | -3.124 / -2.995 / -3.121 | -2.000 / -1.874 / -2.000 |
| repeat66 (2e système) | 3 | 41.313 / 41.524 / 41.347 | -3.124 / -2.999 / -3.125 | -1.976 / -1.853 / -1.979 |
| repeat66 (2e système) | 4 | 58.972 / 59.146 / 58.978 | -3.130 / -3.007 / -3.133 | -2.000 / -1.878 / -2.004 |
| repeat66 (2e système) | 5 | 76.624 / 78.503 / 76.611 | -3.867 / -3.001 / -3.127 | -2.719 / -1.854 / -1.980 |
| repeat01 | 1 | -0.223 / -0.284 / -0.317 | -3.087 / -3.001 / -3.136 | -2.000 / -1.872 / -2.006 |
| repeat01 | 2 | 23.369 / 22.593 / 23.548 | -3.085 / -2.997 / -3.131 | -2.000 / -1.863 / -1.998 |
| repeat01 | 3 | 40.423 / 40.576 / 40.499 | -3.087 / -2.999 / -3.133 | -1.977 / -1.834 / -1.969 |
| repeat01 | 4 | 57.364 / 58.346 / 57.402 | -3.087 / -2.998 / -3.132 | -2.000 / -1.870 / -2.004 |
| repeat01 | 5 | 74.411 / 74.367 / 74.284 | -3.106 / -3.000 / -3.134 | -1.977 / -1.838 / -1.973 |
| repeat01 | 6 | 90.237 / 90.449 / 90.357 | -3.100 / -2.999 / -3.133 | -1.977 / -1.842 / -1.977 |
| beamStemDir | 9 | 0.011 / 0.015 / 0.004 | -3.133 / -2.998 / -3.132 | -1.976 / -1.841 / -1.976 |
| beamStemDir | 19 | 0.008 / 0.088 / 0.008 | -3.139 / -3.012 / -3.147 | -1.976 / -1.841 / -1.976 |
| beamStemDir | 29 | 0.004 / -0.060 / -0.004 | -3.132 / -2.998 / -3.132 | -1.975 / -1.841 / -1.976 |
| testNoteheads2 | 11 | 0.008 / 0.088 / 0.008 | -3.139 / -3.012 / -3.147 | -2.000 / -1.874 / -2.008 |
| moonlight | 3 | -0.237 / -0.378 / -0.275 | -3.089 / -2.999 / -3.133 | -1.977 / -1.834 / -1.969 |
| moonlight | 4 | -0.293 / -0.402 / -0.312 | -3.089 / -2.998 / -3.132 | -2.000 / -1.870 / -2.004 |
| moonlight | 7 | -0.267 / -0.355 / -0.274 | -3.066 / -3.000 / -3.134 | -1.987 / -1.848 / -1.983 |
| moonlight | 8 | -0.229 / -0.383 / -0.291 | -3.092 / -2.999 / -3.133 | -1.977 / -1.844 / -1.979 |
| moonlight | 11 | -0.553 / -0.732 / -0.675 | -3.089 / -3.001 / -3.136 | -2.001 / -1.872 / -2.006 |

Écarts résiduels après (x, en sp) : ≤ 0,07 sur tous les témoins sauf
repeat66 mesure 2 (+0,101, position de la reprise initiale préexistante),
repeat01 mesure 2 (+0,179, largeur/position de reprise 3.x préexistante) et
moonlight « 11 » (−0,122, largeur de deux chiffres FreeSerif vs Edwin). En
hauteur, tous les nombres sans autoplace sont à ±0,008 sp ; repeat66 « 5 »
restait à +0,74 sp (texte `3x` d'une TextLine invisible, autoplace non porté
dans ce lot ; voir § 124). Tests unitaires :
`measure_number_barline.rs` (barre de référence arrière/avant, ancrage
d'encre, collision sur portée à barre traversante) ; `measure_number_style.rs`
et les tests de `layout.rs` inchangés.

## 122. Cadre de titre : distances, marges et dernière mesure (engrave-title-box)

### A. Distance entre un cadre et le système suivant

Règle (`SystemLayout::minDistance`, `systemlayout.cpp:2900-2930`) :
système → cadre `max(topGap, minBottom + paddingToNotationAbove)`
(`:2915`), cadre → système `max(bottomGap, minTop + paddingToNotationBelow)`
(`:2912`), cadre → cadre somme des gaps (`:2917-2924`). `paddingToNotationAbove`
et `paddingToNotationBelow` sont deux champs de `StyleSettings`
(`padding_to_notation_above_sp`, `padding_to_notation_below_sp`,
`styledef.cpp:141-142`, 2 sp par défaut), lus/écrits par `style.rs` /
`stylewrite.rs` et dans `style_round_trip.rs`. Mesuré avec MuseScore 4.7.4 :
2 sp si la version du fichier est ≥ 4.60, **0 avant** (3.01, 4.00, 4.20, 4.40,
4.50) ; une source sans version MuseScore (MusicXML, LilyPond…) garde 2 sp.
Le C++ lu ne montre pas l'origine de ce 0 : `for_msc_version` le pose pour
`version < 460` (`style_legacy.rs`), `read4xx` utilise désormais
`for_msc_version(version)` et non `for_version(major)`. Les fichiers
`legacy-style-defaults-v{1,2,3,302}.mss` ne portent pas les clés. Sonde
`paddingToNotationAbove` : petit score deux mesures, note grave dans la
première, `VBox` de 5 sp (`topGap` 1) après elle : distance système → cadre
+1,98 sp entre 3.01 et 4.60, soit le même seuil. Sonde `volta` : une volta
au-dessus du premier système l'éloigne du cadre de 1,385 sp comme un tempo
(`x_tempo`).

`vertical_frames.rs` emploie `spec.padding_to_notation_above` (système →
cadre) et `spec.padding_to_notation_below` (cadre → système) ; le cadre de
titre unique (`vertical.rs`) emploie `spec.padding_to_notation_below`, et son
`bottomGap` (`spec.title_frame_bottom_gap`, lu sur le `VBox` ou
`frameSystemDistance` par défaut) remplace le style `frameSystemDistance`
pour la distance au premier système (`minDistance`, `:2912`). La protection
`descended_credits` garde ses 2 sp fixes (`style::PADDING_TO_NOTATION_BELOW`).
`ignored_below_frame` (tempo et volta ignorés) était une mauvaise lecture de
la marge nulle : supprimé avec `PageSpec::frame_skyline` et `set_min_tops`.

Un n-olet `<autoplace>0` n'entre dans aucune skyline
(`Autoplace::autoplaceMeasureElement`, `autoplace.cpp:136-198` : l'ajout est
dans `if (item->autoplace())`) : `DisplayItem::skyline_ignored` est posé sur
la plage d'items d'un n-olet non automatique (`tuplet.rs`) et
`layout::skyline_from_items` la saute, donc pour les écarts entre portées,
systèmes et le cadre. `testTuplets8` page 1 : première portée à 22,669 sp =
5,669 (marge 10 mm) + 10 (`VBox`) + 7 (`bottomGap`) sp, soit 7 sp exactement
sous le cadre ; `min_top` retombe sous 6 sp (le crochet manuel à ~6,5 sp est
ignoré). Limites : la règle autoplace n'est portée que pour les n-olets
(seul item du modèle qui porte ce champ) ; écrans et tailles d'hôte
héritent des paddings de la partition via `from_score_with_options`.

### B. Marges du cadre de titre unique

Règle (`TextLayout::layoutBaseTextBase1`, `textlayout.cpp:80-135`) : chaque
texte d'un `VBox` est placé seul ; `yoff = topMargin` et
`h = height - topMargin - bottomMargin`, aligné en bas il finit à
`yoff + h` (`:88-97,111-119`), en haut à `yoff - bb.top()` (`:118-120`).
Horizontalement `textHorizontalLayout` retire `leftMargin + rightMargin` de
la largeur utile et décale de `leftMargin` (`:181-188`), le cadre ayant la
largeur du système (`BoxLayout::layoutVBox`, `boxlayout.cpp:112-114`). Le
décalage de style du sous-titre est `(0, 10 mm)` (`subTitleOffset`,
`styledef.cpp:850-851`, `textstyle.cpp:78`) ; `styleValue` le multiplie par
`DPMM` car le texte de cadre n'est pas spatium-dépendant
(`engravingobject.cpp:791-793`).

`credits/paper.rs` applique ces règles quand `PageSpec::title_frame_margins`
est `Some` (cadre `VBox` de tête unique d'une page papier, renseigné par
`PageSpec::from_score_plain`) : contenu entre marges, ancrage haut ou bas,
centrage/alignement sur la largeur utile, décalage du sous-titre 10 mm.
`credits.rs` garde l'ancien chemin pour l'écran (`spec.screen`), les tailles
d'hôte (`options.page_width_px`/`height_px`/`measure_range`/
`one_system_per_page`) et les cadres multiples. Mesures : `moonlight` et
`layout_elements` (marges 5 mm) — titre 5 mm plus bas, compositeur 5 mm plus
à gauche et 5 mm plus haut, parolier 5 mm plus à droite et plus haut,
sous-titre 10 mm sous le haut du contenu ; `testTuplets8` sous-titre à
19,99 mm de la page contre 20,013 mm en référence (l'ancien
`title_em + 0,5 sp` le mettait à 18,64 mm). L'évitement de collision reste
une protection à nous : sur papier il ne se déclenche que si les encres
s'intersectent réellement (un écart positif, même < 0,5 em, ne pile plus) ;
avec marges nulles et sans recouvrement le rendu papier est identique à
l'ancien (hors décalage du sous-titre). Les textes à ancre propre (`Frame`,
`instrument_excerpt`) restent à leur position de style.

Limites : la police 3.x FreeSerif n'est pas embarquée ; les textes restent
en Edwin et aux tailles de crédit par défaut 4.x (`CreditStyle` : titre
22 pt au lieu de 24 pt avant 3.02, compositeur/parolier 10 pt au lieu de
12 pt ; `StyleSettings::credit_font_size` n'est pas employé par le graveur),
d'où les largeurs/hauteurs différentes (`testTuplets8` : haut du titre
inchangé à 0,014 mm près, ligne de base et bas d'encre ~0,35–0,4 mm plus
hauts, largeur du titre en Edwin). Le C++ `yoff = -bb.top()` aligne bien le
haut d'encre comme ici : l'écart restant est une métrique de police. Les
marges ne s'appliquent pas aux crédits des cadres multiples (chemin
`vertical_frames.rs`), ni écran/tailles d'hôte.
`boxAutoSize` et les autres `<offset>` de texte de cadre ne sont pas portés.

### C. Dernière mesure serrée

`breaking.rs` (`squeezable`) ne laisse la dernière mesure rejoindre le
système par compression que si `PageSpec::squeeze_last_measure` est vrai :
l'écran et une taille d'hôte (`page_width_px`/`page_height_px`,
`one_system_per_page`) gardent l'écart historique, tandis que
`PageSpec::from_score_plain` (papier) le met à faux pour suivre MuseScore
(`SystemLayout::collectSystem` coupe dès que `curSysWidth > targetSystemWidth`,
`systemlayout.cpp:206`) ; une `measure_range`, qui ne change pas le format de
la page, suit la règle papier. Tests
`a_final_measure_*` conservés pour l'écran, nouveau test papier :
`change` page 1 coupe 7 mesures puis 1 (`tests/last_measure_squeeze.rs`).
Limites : les deux passes de `squeezeSystemToFit` sur un système trop large
restent inchangées ; seule la dernière mesure ne rejoint plus le système
précédent sur papier.

## 123. Lignes d'accord : chutes, montées, plops et scoops (engrave-chord-lines)

Règle, source `tlayout.cpp:1511-1620` (`TLayout::layoutChordLine`),
`tdraw.cpp:1161-1179` (`TDraw::draw(const ChordLine*)`), `dom/chordline.h:97-98`
(`isToTheLeft`, `isBelow`), `chordlayout.cpp:299-310, 682-692`,
`horizontalspacing.cpp:1685-1687` et `paddingtable.cpp:190-195` ; code dans
`crates/scoretk-engrave/src/chord_lines.rs`, géométrie `Geometry::Stroke`
(`display.rs`), câblage `atoms.rs`, `layout.rs`, `side_shapes.rs` et
`omitted.rs` (le signe n'est plus listé comme non gravé).

- **Tracé.** Longueur de base `spatium × intrinsicMag` (échelle de portée et
  de grâce), horizontale `1,2 ×` cette longueur, verticale `±1 ×`. Courbe
  cubique : à droite `cubicTo(x2/2, 0, x2, y2/2, x2, y2)`, à gauche
  `cubicTo(0, y2/2, x2/2, y2, x2, y2)` (`tlayout.cpp:1546-1559`). Le côté et
  le sens viennent de `dom/chordline.h:97-98` : Fall = droite/bas, Doit =
  droite/haut, Plop = gauche/haut, Scoop = gauche/bas. Le trait est un
  chemin ouvert de largeur `chordlineThickness` 0,16 sp
  (`styledef.cpp:2013`) × `mag`, bouts carrés et jointure biseau
  (`tdraw.cpp:1169-1172`). Aucun champ `StyleSettings` n'est ajouté : le
  style historique < 4.1 ignore cette clé (`style.cpp:413-415`), et les
  défauts hérités examinés (`legacy-style-defaults-v{1,2,3,302}.mss`) ne la
  portent pas ; seule v450 la fixe à 0,16.
- **Placement.** Le signe part du bord gauche ou droit de la forme de
  l'accord à la hauteur de la courbe : `y = note.y ± 0,25 sp`, intervalle
  vertical `[y, y + hauteur du chemin]`, puis `0,33 sp` de marge
  (`tlayout.cpp:1562-1612`). La forme de l'accord est celle de
  `ChordLayout::fillShape` (`chordlayout.cpp:3352-3469`) sans la ligne
  d'accord, les harmonies ni les paroles : têtes, altérations, points,
  lignes supplémentaires et arpège ; les têtes, lignes supplémentaires et
  altérations sont celles déjà dessinées par le graveur (`side_shapes`,
  `accidentals`, `glyph_box`). À droite la ligne reste toujours après le
  point le plus à droite (`xMin`, `tlayout.cpp:1588-1598`). Les lignes
  supplémentaires comptent : sur un accord C4–E4, la chute ancrée sur E4
  part après la ligne de C4 (écart 0,66 sp = 0,33 + 0,33, mesuré sur la
  référence 4.7.4).
- **Note d'ancrage.** `layoutChordLine` cherche `findNote(item->note()->pitch())`
  puis retombe sur `upNote()` (`tlayout.cpp:1519-1526`). Le modèle pivot ne
  garde que `Chord::chord_line: Option<ChordLineType>` sur l'accord : la note
  porteuse d'origine est perdue. On suit donc toujours `upNote()` (note la
  plus aiguë, `chord.notes.first()` après tri par ligne) ; un signe posé sur
  une autre note de l'accord s'ancre sur la note supérieure.
- **Troncature de `setBbox`.** `TLayout::layoutChordLine` affecte le rectangle
  local à des `int` (unités internes MuseScore, 1200 dpi, `DPMM = DPI/INCH`,
  `dom/mscore.h:70-71`) avant `setBbox(int x1, int y1, int width, int
  height)` (`tlayout.cpp:1598-1608`). À 1,75 mm par sp (82,68 unités
  internes), la largeur passe de 1,2 sp à 1,1977 sp et la hauteur de 1 sp à
  0,9918 sp : moins de 0,01 sp. La boîte tronquée sert à la place prise dans
  l'espacement (`chordlayout.cpp:299-310, 682-692`) ; la skyline utilise la
  boîte du chemin. L'écart est trop petit pour déplacer un espacement
  visible, mais la troncature est reproduite dans `Metrics::shape`.
- **Espacement.** La ligne d'accord est dans la forme du segment
  (`segment.cpp:2583-2720`) : à droite elle fournit une `Part` à
  `side_shapes` (padding 0,35 sp, table `CHORDLINE` à 0,35 sp et
  `BAR_LINE` 0,65 sp, `paddingtable.cpp:190-195`), à gauche un rectangle de
  `lefts` ; les paires mêlant une ligne d'accord emploient
  `distance_chordline` (même mécanisme `Part`/`Rect`/distance, mêmes-voix
  `NON_KERNING` sans test de hauteur, `horizontalspacing.cpp:1614-1631`). Au
  bord gauche d'une mesure, la barre de mesure utilise le padding 0,65 sp de
  `BAR_LINE → CHORDLINE`, et l'en-tête de système le plancher
  `absoluteMinHeaderDist` 1,5 sp (`horizontalspacing.cpp:1346-1362`) avec la
  colonne `CHORDLINE` à 0,35 sp. Mesure sur un plop en tête de portée :
  +1,027 sp exactement comme MuseScore ; après une barre de mesure :
  +0,927 sp. Une chute ou une montée à droite est en `ALLOW_COLLISION` avec
  la barre (`horizontalspacing.cpp:1703`), donc n'élargit pas la mesure.
- **Skyline.** Oui : `ChordLayout::fillShape` ajoute chaque élément de
  `Chord::el()` dont `addToSkyline()` est vrai (`chordlayout.cpp:3429-3432`),
  `ChordLine` étant un `EngravingItem` visible (`engravingitem.h:427`), puis
  `SystemLayout::createSkylines` ajoute la forme de l'accord
  (`systemlayout.cpp:1710-1713`). Le `Geometry::Stroke` émis avant la
  construction des skylines y entre donc par son contour.
- **Mesures.** Sonde à quatre signes sur note seule, accord C4–E4 et note
  pointée : coordonnées des `<path class="ChordLine">` relatives à la tête
  ancre concordantes avec MuseScore 4.7.4 à 0,004 sp près (forme, côté,
  sens, écart 0,66 sp sur la ligne supplémentaire, 0,33 sp après le point
  extrême) ; première note de `copypaste_parts.mscx` : 0,0012 sp en x et
  0,0004 sp en y. `moonlight`, `voices` et `signe-arpeges` (sans
  `<ChordLine>`) rendent un SVG identique octet pour octet.

Limites :

- Seules les quatre lignes courbes ordinaires sont portées. `<straight>`,
  `<wavy>` et un `<Path>` modifié à la main ne sont pas dans le modèle et
  n'ont pas été ajoutés ; un fichier qui les porte est lu comme la courbe
  ordinaire de son sous-type.
- La note d'ancrage n'est pas conservée (voir ci-dessus) ; `<visible>0`
  n'est pas porté par `ChordLine` dans le modèle ; les accords en petites
  notes (`Chord::small`, `smallNoteMag`) ne sont pas distingués dans
  `ChordAtom`, seul le facteur de grâce l'est.
- La forme de l'accord utilisée pour le placement omet hampe et crochet,
  qui restent dans la largeur de la tête ou hors de la bande de hauteur de
  la ligne ; un accord avec arpège utilise l'extension gauche de l'arpège.
- Les tests sont dans `crates/scoretk-engrave/tests/chord_lines.rs` (quatre
  directions, écart avec le point, ligne supplémentaire, place prise).

## 124. Numéros de mesure : autoplace vertical et ordre de placement (engrave-number-autoplace)

Règle (`src/measure_number_placement.rs`, câblage dans `layout.rs` et
`measure_number.rs`) :

- **Ordre** (`SystemLayout::layoutSystemElements`, `systemlayout.cpp:1231-1362`) :
  articulations, n-olets, liaisons, trilles, doigtés, points d'orgue, basse
  chiffrée, nuances/expressions/soufflets, `allOtherSpanners` (lignes de texte),
  PUIS les numéros de mesure (`:1280-1287`), puis `mmrRanges`, ottavas,
  pédales, paroles, accords, textes de portée, changements d'instrument, textes
  de système, voltas, repères, tempos, marques/sauts. Dans `place_directions`,
  la passe 0 garde nuances, expressions (`FreeTextStyle::Expression`), points
  d'orgue et soufflets avant les lignes de texte ; le numéro est placé juste
  après `text_lines::place_system` et avant `lines::place_system`
  (ottavas/pédales). Les accords, textes de portée/système et changements
  d'instrument (passe 1) viennent après le numéro et les ottavas ; repères et
  tempos restent en dernier (`:1328-1338`).
- **Autoplace** (`Autoplace::autoplaceMeasureElement`, `autoplace.cpp:128-200`) :
  la forme du numéro est sa boîte d'encre de bloc de texte
  (`TextLayout::layoutTextBlock` / `TextBlock::shape`, `textlayout.cpp:370-373`),
  comparée à la skyline nord (au-dessus) ou sud (au-dessous) de sa portée. Avec
  `d` la distance de `Skyline::minDistance` (`skyline.cpp:198-206`), si
  `d > -minDistance` le numéro bouge de `d + minDistance`, négatif au-dessus ;
  `minDistance = measureNumberMinDistance` (0,5 sp, `styledef.cpp:1220`,
  `dom/measurenumber.cpp:37`, `autoplace.cpp:188`) `× staffMag`. Ici la forme et
  la position sont encore non réduites par `staffMag` : `scale_staff_range`
  multiplie la position et l'encre une seule fois en fin de portée, donc
  `measure_number_min_distance` s'emploie non multiplié (ne pas réduire deux
  fois). Comme dans `systemlayout.cpp:1285-1286`, la boîte du numéro entre dans
  la skyline de sa portée pour les passes suivantes ; les numéros s'ignorent
  entre eux (`itemsShouldIgnoreEachOther`, `autoplace.cpp:416-425`), donc ils
  sont tous mesurés contre la skyline sans numéro puis ajoutés après la boucle.
- **Lignes de texte** : `TLayout::layoutTextLineBaseSegment` ajoute chaque
  texte comme la boîte serrée entière de son bloc (`tlayout.cpp:6034-6043`),
  pas glyphe par glyphe ; `merge_text_line_runs` regroupe les glyphes de la
  liste d'affichage en une boîte par ligne de texte pour la skyline de
  mesure du numéro.
- **Portées multiples** : chaque portée visible cible (`target_for_staff` :
  première portée au-dessus, dernière au-dessous, toutes pour
  `OnAllStaves`, au-dessous pour `measureNumberBelow`) place ses numéros
  pendant sa propre passe ; chacun entre dans la skyline de **sa** portée, et
  compte une seule fois dans `all_skylines`/`vertical.rs` (plus de report de
  tout le préfixe système sur la première portée). La source reste
  `SourceRef::system` (`DisplayList::set_system` sur une liste temporaire)
  pour que le SVG garde les mêmes attributs.

**État antérieur** (établi avant ce changement) : `measure_number::place_system`
émettait tous les numéros dans le préfixe du système, avant `staff_start`. Les
passes suivantes ne les voyaient **que** par `if position == 0 { base.merge(
skyline_from_items(&out.items[system_start..staff_start])) }` : la première
portée les voyait tous dès le début des directions (y compris les numéros
sous-portée ou destinés à une autre portée), les autres portées jamais, et
`ink_base` (lignes de texte) ne les voyait pas. Les skylines finales
n'ajoutaient ce préfixe qu'à la première portée : les numéros d'une autre
portée ou au-dessous étaient comptés sur la portée 1 pour l'espacement
vertical.

Mesures (sp, depuis le début de la portée et la première ligne ; référence
4.7.4 / avant / après, `repeat66` page 1, les deux systèmes) : numéros 1 à 4
inchangés (ex. n° 1 : x 0,007 / -3,137 / -2,007 en haut et bas ; n° 2 x
23,816, etc.) ; numéro 5 : x 77,111 inchangé, haut −3,867 / −3,127 / −3,853,
base −2,719 / −1,980 / −2,705 (ligne de base du texte −2,726 ; écart d'encre
résiduel 0,014 sp dû à la position de la ligne de texte, 0,009 sp plus basse
que la référence). Témoins sans obstacle (`repeat01`, `beamStemDir`,
`moonlight`, `testNoteheads2`) : lignes de base à −2,000 sp relatives à la
portée, positions inchangées ; `barline01` et `testExcludeInvisibleElements`
ont le même multiset d'éléments SVG avant/après (seul l'ordre change : les
numéros sont émis pendant la passe de leur portée au lieu du préfixe système).
Contrôles : `measure_number_style` (6), `mmrest_number_between_staves` (1),
`rehearsal_marks` (16) passent ; nouveaux tests
`crates/scoretk-engrave/tests/measure_number_autoplace.rs` (numéro repoussé
par une ligne de texte, numéro sans obstacle sur sa ligne de base, texte de
portée placé après qui évite le numéro).

Limites : les accords et textes de portée/système restent placés avant les
paroles dans notre flux (MuseScore les place après `layoutLyrics`) ; les
repères/voltas gardent la passe tardive déjà en place. `itemsShouldIgnoreEachOther`
n'est appliquée que par l'équivalence « numéros sans numéro dans la skyline »
(pas de chaîne de snapping pour un numéro, aucun autre type ignoré).

## 125. Note auxiliaire des trilles (`engrave-trill-cue-note`)

Règle, sources `dom/ornament.cpp:242-249,367-435` (`showCueNote`,
`updateCueNote`), `rendering/score/tlayout.cpp:4230-4268`
(`TLayout::layoutOrnamentCueNote`), `parenthesislayout.cpp:89-172,280-334,
420-475` (`layoutParentheses`, `createPathAndShape`, `setChordValues`),
`chordlayout.cpp:1287-1360,3352-3469` (`updateLedgerLines`, `fillShape`),
`restlayout.cpp:157-170,652-672` (`fillShape` du silence),
`horizontalspacing.cpp:1216-1283,1438-1465,1614-1648`
(`minHorizontalDistance`, `computePadding`, `computeKerning`),
`paddingtable.cpp:300-343`, `dom/segment.cpp:2741-2756`,
`systemlayout.cpp:1669-1724` et `rw/read460/tread.cpp:1907-1940,4642-4648`,
`rw/write/twrite.cpp:725-748` de MuseScore Studio 4.7.4 (tag v4.7.4). Code :
`crates/scoretk-engrave/src/trill_cue_note.rs` (nouveau), câblage
`atoms.rs`, `layout.rs`, `display.rs` (`ItemKind::Parenthesis`), `omitted.rs`,
`lib.rs` ; modèle et lecture/écriture dans le commit précédent
(`Trill::ornament`, `TrillCueNote`, `StyleSettings::trill_always_show_cue_note`).
Tests : `crates/scoretk-engrave/tests/trill_cue_note.rs`.

- **Affichage.** `Trill::shows_cue_note(style.trill_always_show_cue_note)`
  reproduit `Ornament::showCueNote()` : en `Auto`, la note auxiliaire n'est
  montrée que si l'intervalle n'est pas une seconde, ou si le style
  `trillAlwaysShowCueNote` et le choix complet d'intervalle sont réunis ; `On`
  l'impose, `Off` la cache. Seuls les trilles réellement tracés
  (`TrillLine`, `PrallPrallLine`) et visibles sont concernés. La note
  auxiliaire n'est jamais inventée : le modèle ne la garde que si le fichier
  porte `<Ornament><Chord>` ; sans ce `<Chord>`, rien n'est dessiné et
  `omitted_elements` reporte `trill-cue-note` si l'ornement demande pourtant
  son affichage.
- **Tracé de la note auxiliaire.** Tête noire de quarter à
  `smallNoteMag` 0,7 (`717/1024`), sans hampe ni drapeau ; son altération
  éventuelle (visible) est placée par `Accidentals::positions` comme une
  altération seule de cette petite note ; ses lignes supplémentaires suivent
  `ChordLayout::updateLedgerLines` (largeur `headWidth + 2 ×
  ledgerLineLength`, épaisseur `ledgerLineWidth`, échelle 0,7). Si elle est
  parenthésée, `ParenthesisLayout::setChordValues` donne `startY = top −
  0,25 sp × mag`, `height = height(head) + 0,5 sp × mag`,
  `midPointThickness = min(0,2 sp, H^0,33 (sp/sp0)^0,67 mag)` et
  `shoulderWidth = max(0,25 sp mag, 0,2 H^0,95 mag^0,1)` (en unités internes
  1200 dpi, `sp0 = 1,75 mm × DPMM`, `sp = spatium_mm × DPMM`). Le chemin est
  la cubique `M start C c1 c2 end C back2 back1 start` avec les contrôles
  décalés de `shoulder ± mid` ; la forme d'espacement est celle de
  `createPathAndShape` : `round(2 H_sp)` boîtes (bornées 3 à 10), paramètre
  `sin²(π/2 · i/nb)` (via le `sin_cos` partagé de `rehearsal_mark.rs`),
  épaisseur `(1 − 2|0,5 − p|) · 2 mid` lorsque la boîte est plus étroite.
  Les deux parenthèses sont placées par
  `minHorizontalDistance` contre la forme de la tête, de l'altération et des
  lignes supplémentaires, puis la droite contre la gauche.
- **Placement et espacement.** La note auxiliaire est attachée à l'événement
  du début du trille (même tick et même piste) ; sa forme est comparée à
  chaque accord du segment (`layoutOrnamentCueNote`) puis ajoutée à la forme
  du segment (`segment_profile`) pour que `minHorizontalDistance` pousse le
  segment suivant. Le segment suivant peut être un accord, un **silence**
  dont la boîte réelle est celle de `RestLayout::fillShape` (glyphe et points,
  décalage de voix et de silence de mesure, `rests::shape_boxes`), ou, en fin
  de mesure, un **signe de fin** (clef, armure, chiffrage) ou la **barre de
  fin**. Les signes de fin sont comparés au premier segment visible qui suit
  la note auxiliaire, avec la forme du glyphe pour la clef et la boîte de la
  suite de signes pour l'armure et le chiffrage ; s'il n'y a pas de signe
  visible, la forme de la note auxiliaire est comparée à la barre de fin
  (`TLayout::updateBarlineShape`, hauteur de portée, bord gauche à la fin du
  contenu), et le déficit éventuel décale les signes/barres suivants ou la
  largeur de la mesure. Les paires note/note, note/hampe, hampe/hampe,
  note/silence, etc. de même voix sont `NON_KERNING` ; les paires avec
  `BAR_LINE`, `KEYSIG` ou `TIMESIG` sont `NON_KERNING` par
  `isNeverKernable`, la note contre une clef de fin est
  `KERN_UNTIL_RIGHT_EDGE`, et les parenthèses utilisent
  `NoteParenPaddingTable` (`parenBefore`/`parenAfter`) et les paires
  ordinaires la table `PaddingTable` (0,35 sp note/accident, 0,5 sp
  note/silence, `noteBarDistance` note/barre, 0,8 sp note/clef, 0,75 sp
  note/armure ou chiffrage, 1,65 sp silence/barre, `barAccidentalDistance`
  parenthèse/barre avant, etc.), avec moyenne des magnitudes et plancher
  0,1 sp. L'accord de la note auxiliaire n'ayant pas de hampe, seule sa tête,
  son altération, ses parenthèses et ses lignes supplémentaires entrent dans
  la forme.
- **Skyline.** La parenthèse émise avant la construction des skylines utilise
  `curve_shape::boxes` (comme les liaisons) pour son empreinte verticale,
  au lieu de la boîte des contrôles ; la tête, l'altération et les lignes
  supplémentaires y entrent par leurs `DisplayItem`. Sur
  `copypaste_parts.mscx`, la ligne supérieure de portée tombe ainsi à
  0,00004 sp près de la référence 4.7.4.
- **Mesures sur `copypaste_parts.mscx`, mesure 2 (page 1).** Origine de la
  tête principale = 0 ; positions x en sp, référence MuseScore 4.7.4 entre
  parenthèses et nous :

  | élément | référence | nous | écart |
  |---|---|---:|---:|
  | tête auxiliaire | 2,9464 | 2,9424 | −0,0040 |
  | altération auxiliaire | 1,9061 | 1,9043 | −0,0018 |
  | parenthèse gauche (départ) | 1,6961 | 1,6953 | −0,0008 |
  | parenthèse droite (départ) | 4,2178 | 4,2129 | −0,0049 |
  | ligne supplémentaire gauche | 2,7154 | 2,7119 | −0,0035 |
  | ligne supplémentaire droite | 4,0876 | 4,0840 | −0,0036 |
  | note suivante (bord gauche) | 4,6300 | 4,6260 | −0,0041 |

  Tous les écarts x sont ≤ 0,005 sp (seuil demandé 0,1 sp). En y, la tête
  auxiliaire est à −5,0005 sp (référence −5,0000), le haut et le bas des
  parenthèses à −5,5444 et −4,5522 sp (référence −5,5444 et −4,5522), et les
  lignes supplémentaires sont centrées sur leur ligne à 0,0001 sp près.
  `copypaste_parts` avant/après change bien la mesure (la note suivante est
  poussée de 0,853 sp par rapport à notre sortie sans note auxiliaire) ;
  `layout_elements`, `moonlight`, `signe-ornements` et `changevisibility`
  (page 1, SVG par défaut) restent identiques octet pour octet avant/après.
- **Variantes de fin de mesure.** Deux variantes temporaires de
  `copypaste_parts.mscx` (trille sur la dernière note d'une mesure dont la clef de fin
  est retirée pour que la barre suive immédiatement ; trille suivi d'un
  silence) donnent, en
  positions relatives à la tête principale et en sp :

  | variante | élément | MuseScore 4.7.4 | nous | écart |
  |---|---|---:|---:|---:|
  | dernière note | tête auxiliaire | 2,1371 | 2,1348 | −0,0023 |
  | dernière note | parenthèse droite (départ) | 3,4883 | 3,4854 | −0,0029 |
  | dernière note | barre de fin (gauche) | 4,8804 | 4,8770 | −0,0035 |
  | silence suivant | tête auxiliaire | 2,9464 | 2,9424 | −0,0040 |
  | silence suivant | parenthèse droite (départ) | 4,2177 | 4,2129 | −0,0048 |
  | silence suivant | silence (encre gauche) | 4,3456 | 4,2910 | −0,0546 |

  Tous les écarts sont ≤ 0,055 sp (seuil 0,1 sp) ; la barre de fin n'est plus
  chevauchée par la parenthèse et le silence suivant est repoussé.

Limites :

- La note auxiliaire est une seule note (`<Chord><Note>` du fichier) ; les
  accords auxiliaires à plusieurs notes, `<upperNote>` et
  `<ornamentShowCueNote>` hors des trois modes lus ne sont pas étendus. Un
  trille sans `<Ornament>` ne montre rien et n'est pas reporté ; un ornement
  présent qui demande la note sans `<Chord>` est reporté `trill-cue-note`.
- La parenthèse est dessinée comme un chemin rempli (`Geometry::Curve`) sans
  le trait arrondi de largeur 2,89 unités page que MuseScore ajoute autour
  du chemin ; la silhouette d'espacement et de skyline est en revanche celle
  des boîtes échantillonnées.
- Le recentrage des deux parenthèses lorsque la forme entourée est plus
  étroite que `parenthesis → parenthesis` (`parenthesislayout.cpp:142-170`)
  n'est pas porté ; pour une note auxiliaire, la tête seule (≈ 0,91 sp) est
  déjà plus large que le padding interne (0,70 sp), donc le cas ne se
  présente pas sur les têtes prises en charge.
- L'espacement exact de la forme de la note auxiliaire s'applique aux accords
  et silences du segment suivant (`staff_move == 0`, hors grâces) et au
  premier signe de fin ou à la barre de fin ; les accords déplacés sur une
  autre portée ne sont pas comparés à cette forme comme le ferait
  `Segment::staffShape`, et le placement contre les autres accords du même
  segment reprend les formes locales des accords sans leurs décalages de
  collision. Pour un signe de fin déjà placé par le layout courant, la forme
  de la note auxiliaire ne peut que l'éloigner davantage (`deficit > 0`) :
  un signe déjà plus loin que le minimum C++ n'est pas rapproché, et
  l'armure/le chiffrage de fin sont approchés par une boîte englobante.
- La boîte du silence suit `RestLayout::fillShape` et son décalage de voix
  naturel, mais ignore le déplacement vertical de collision, les silences
  fusionnés et les silences `gap`/invisibles ; le décalage de voix est
  estimé sur les événements connus au moment de l'espacement.
- Les tests de `crates/scoretk-engrave/tests/trill_cue_note.rs` couvrent la
  tierce dessinée et la note suivante poussée, la seconde cachée en `Auto`,
  `Off`, `On` sur une seconde, la barre de fin qui ne chevauche pas la
  parenthèse, le silence suivant repoussé et le signalement d'une note
  auxiliaire absente.

## 126. Fins de lignes sur un silence de plusieurs mesures (engrave-mmrest-line-ends, 2026-12-25)

Résolution des fins de soufflet, pédale, trille et ottava quand le tick de
fin tombe dans un silence multi-mesures replié ou exactement à sa fin. Code
dans `crates/scoretk-engrave/src/folded_line_ends.rs` (nouveau fichier,
portage de `dom/spanner.cpp:1101-1130`, `dom/utils.cpp:158-190`,
`dom/hairpin.cpp:802-825`, `dom/pedal.cpp:299-318`, `dom/trill.cpp:266-335`,
`dom/ottava.cpp:430-462`), câblage dans `hairpins.rs` et `lines.rs` ;
`end_anchor_in` ne sert plus qu'aux replis des familles.

- **Règle commune.** `Spanner::endSegment` passe par
  `Score::tick2segment` (`dom/utils.cpp:158-190`) : avec un silence replié,
  un tick intérieur (ou sur sa borne de début) est forcé au tick de début du
  MMRest (`if (m && m->isMMRest() && tick != m->endTick()) tick = m->tick()`),
  tandis que le tick de fin de l'atome replié reste la mesure suivante.
- **Soufflet** (`dom/hairpin.cpp:802-825`). `prev1(SegmentType::EndBarLine)`
  n'est retenu que s'il est au même tick, puis −1 sp.
  - Fin intérieure au silence replié (ou à sa borne de début) : le segment
    forcé au début du silence est le silence lui-même, `prev1` retient la
    barre de fin de l'atome précédent (`bar_before_atom`).
  - Fin au tick de fin du silence replié : `endSegment` est le premier
    accord/silence de l'atome suivant ; `prev1` (et non `prev1MM`) parcourt
    les mesures sous-jacentes dont la dernière barre a été déplacée dans le
    silence replié (`measurelayout.cpp:243-275`) : aucune barre à ce tick,
    le segment reste l'accord suivant, d'où `x = accord suivant − 1 sp`.
    Ancre = premier segment `ChordRest` de l'atome suivant.
- **Pédale** (`dom/pedal.cpp:299-318`). Quand le segment de fin a
  `rtick() == 0`, `prev1(EndBarLine)` est retenu sans test de tick. Fin
  intérieure et fin au tick de fin du silence replié tombent toutes deux sur
  un début de mesure et remontent à la barre qui précède le silence (même
  ancre que le cas intérieur). Le cas crochet 45° + pédale suivante
  (`:287-297`), qui reste sur le segment de fin sans remontée, n'est pas
  touché ; les reculs 0,75 / 1,25 sp existants s'appliquent tels quels.
- **Trille** (`dom/trill.cpp:266-335`). `prev1MM()` est suivi tant que les
  segments partagent le tick. Fin intérieure : depuis le premier silence du
  MMRest, `prev1MM()` atteint la barre de la mesure affichée précédente au
  même tick (barre de fin de l'atome précédent). Fin au tick de fin du
  silence replié : `prev1MM()` atteint la barre de fin du silence replié
  lui-même (comportement déjà juste, conservé).
- **Ottava** (`dom/ottava.cpp:430-462`). `endElement()` est
  `Score::findChordRestEndingBeforeTickInStaff` (`dom/score.cpp:4588-4648`),
  qui renvoie le silence replié quand le tick est strictement après son
  début et au plus son tick de fin (`:4610-4619`). Si le dernier
  accord/silence couvert par l'ottava est ce silence replié, le segment de
  fin ne dessine que le texte : ni ligne ni crochet. Le test final
  `from <= end` existant omet déjà la ligne quand le texte laisse trop peu
  de place ; `LineAtom::text_only` force cette omission, uniquement sur le
  segment où l'ottava se termine (les segments ouverts antérieurs gardent
  leur ligne). Pourquoi la coordonnée `x` de fin tombe avant le texte n'est
  pas établi : la lecture de `Ottava::linePos` et de
  `layoutTextLineBaseSegment` (`tlayout.cpp:5921-5924`, garde « don't draw
  backwards lines (or hooks) ») ne permet pas de conclure, la règle
  « dernier accord/silence = silence replié → texte seul » est donc
  **mesurée, non prouvée** sur les références MuseScore 4.7.4.
- **Ligne commençant dans le silence replié (`fromMM`).** Quand la fin
  recalculée précède le début (même atome replié), la résolution retombe
  sur l'ancre actuelle ; le rendu mesuré juste est conservé. S'il n'y a pas
  d'atome précédent, même repli.
- **Système.** Une fin intérieure ancrée sur la barre de l'atome précédent
  n'attache plus la ligne aux atomes du système suivant : elle se termine
  sur le système de l'atome précédent et rien n'est dessiné sur le suivant
  pour soufflet, pédale et trille. Pour un soufflet finissant à la fin du
  silence replié alors que l'atome suivant est sur un autre système,
  MuseScore 4.7.4 mesure un seul segment d'un spatium sur le système du
  silence replié et rien sur le suivant : `layoutSystemSLine`
  (`tlayout.cpp:6599-6670`) garde un segment `SINGLE` quand
  `tick2() == etick` et le segment `END` suivant a une longueur nulle. Le
  soufflet est marqué `folded_mmrest_end` et suit ce rendu mesuré.
- **Mesures sur les témoins** (`v_{h,p,o,w,t}_*.mscx`, N N R R R R R N N avec
  les cinq silences repliés, x de fin en sp depuis le bord gauche de portée,
  réf MuseScore 4.7.4 / sortie avant / après) :
  - soufflet : noteEnd 39,27 / 39,27 / 39,27 ; inside 39,27 / 40,70 /
    39,27 ; mmEnd 63,54 / 62,08 / 63,51 ; after 78,9 / 78,92 / 78,92 ;
    fromMM 41,7→42,7 et fromMMout 41,7→78,9 inchangés ;
  - pédale : noteEnd 39,52 / 39,52 / 39,52 ; inside 39,52 / 40,95 /
    39,52 ; mmEnd 39,52 / 62,33 / 39,52 ; after 79,15 / 79,17 / 79,17 ;
    fromMM et fromMMout inchangés ;
  - trille : noteEnd 39,77 / 39,75 / 39,75 ; inside 39,77 / 40,63 /
    39,75 ; mmEnd 61,78 / 61,75 / 61,75 ; after 79,4 / 79,34 / 79,34 ;
    fromMM et fromMMout inchangés ;
  - ottava : noteEnd 27,31 / 27,35 / 27,35 ; inside texte seul (fin 9,25)
    / ligne jusqu'à 27,35 / texte seul (fin 9,25) ; mmEnd texte seul (9,25)
    / ligne jusqu'à 62,83 / texte seul (9,25) ; after 66,93 / 67,0 / 67,0 ;
    fromMM et fromMMout inchangés ;
  - ligne de texte : inchangée (contrôle, `visual_end_anchor`).
- **Non-régression.** SVG identique octet pour octet avant/après sur
  `tests/corpus/v3/{moonlight,layout_elements,testHairpinDynamics}.mscx` et
  `tests/corpus/v4/{copypaste_parts,repeat66}.mscx` (toutes les pages).
  Tests : nouveaux `crates/scoretk-engrave/tests/mmrest_line_ends.rs`
  (inside, mmEnd et contrôle noteEnd/after pour les quatre familles,
  `fromMM`, changement de système avant le silence et fin du soufflet sur un
  autre système) ; `mmrest_spans.rs` mis à jour pour la règle intérieure.

Limites :

- La règle ottava « dernier accord/silence = silence replié → texte seul »
  est mesurée sur 4.7.4, la cause exacte de `x` avant le texte n'est pas
  prouvée (voir ci-dessus).
- Un saut de ligne forcé avant le silence fait diverger le rendu mesuré de
  `mscore` 4.7.4 pour soufflet, pédale et trille : la référence prolonge la
  ligne sur le système suivant (coordonnées de fin d'un autre système
  réutilisées par `layoutSystemSLine`), alors que nous suivons la règle
  d'ancrage demandée (fin sur le système précédent, rien sur le suivant).
  L'ottava garde son texte seul sur le dernier système, comme la référence.
- Le soufflet finissant à la fin d'un silence replié suivi d'un autre
  système reproduit le segment d'un spatium mesuré sur 4.7.4 ; le cas d'une
  ligne commençant avant le système du silence replié n'est pas mesuré.
- Les familles non citées (lignes de texte, volta) gardent leur résolution
  existante ; `text_lines.rs` conserve son absence d'ancre `TimeTick`.

## 127. Forme d'un texte : un cadre par fragment (engrave-text-fragment-shape, 2026-12-25)

**Règle** (`crates/scoretk-engrave/src/text_shape.rs`, test
`crates/scoretk-engrave/tests/text_fragment_shape.rs`) : la forme mesurée par
l'autoplace est celle de `TextLayout::layoutTextBlock`
(`textlayout.cpp:300-373`) : **un rectangle par `TextFragment`** (suite de
caractères de même format), espaces intérieures comprises, `tightBoundingRect`
du fragment entier. `computeTextHighResShape` (`textlayout.cpp:139-172`), une
boîte par caractère, ne sert qu'aux paroles
(`lyricslayout.cpp:665,716,732`) et au masquage. `text_shape` rend donc un
cadre réuni par fragment pour `Geometry::Text` hors `ItemKind::Lyrics`, et la
`bbox` ordinaire de l'item pour le reste.

- **Début de fragment sûr.** `DisplayItem::text_fragment_start` (à côté de
  `skyline_ignored`, sans agrandir la structure : `size_of::<DisplayItem>()`
  est inchangé, test `the_fragment_flag_does_not_grow_display_item`) est posé
  par chaque émetteur sur le **premier glyphe réellement poussé** de chaque
  run : `rich_text::emit_at_baseline` (donc textes de portée/système,
  changements d'instrument, lignes de texte, tempo, crédits, cadres),
  `layout::place_text_kind_styled` (numéros de mesure, volta, paroles,
  noms d'instrument, étendue de multi-repos), `dynamic_text` par
  `Fragment::Text`, `fingerings`, `glissandos`, `hairpin_lines`,
  `hairpin_text` par `Fragment::Text`, `header_footer` par `run`, `tuplet`
  par numéro. Deux textes distincts dessinés à la suite sur la même ligne de
  base ne sont jamais réunis.
- **Symboles.** Un symbole de métronome ou une dynamique en symbole reste un
  item non-texte à part ; `symShapeWithCutouts` des dynamiques est inchangé.
  Les fragments texte d'une dynamique personnalisée suivent la règle
  commune.

**Points câblés** (citant le C++ qui mesure une `TextBase` ou son bloc) :

- `layout.rs::autoplace_direction_run` lit désormais les cadres de
  `text_shape::boxes` au lieu de la boîte de chaque `DisplayItem` (c'est le
  chemin des dynamiques, expressions, textes de portée/système, changements
  d'instrument, tempos, repères, harmonies et marques de reprise) ;
- `layout.rs::skyline_from_items` additionne les cadres de `text_shape` (avec
  les cas particuliers conservés pour les courbes de liaison et les lignes de
  portée) : bénéficient donc aussi `volta.rs` (skyline de base),
  `lines.rs:463`, `hairpins.rs:491`, `centering.rs`, `vertical.rs`,
  `tuplet_autoplace.rs::horizon`, `cross_staff.rs` ;
- `volta.rs::place_system` : les boîtes du segment de volta viennent de
  `text_shape::boxes` (la forme de `layoutTextLineBaseSegment`,
  `tlayout.cpp:5869,5888`) ;
- `measure_number_placement.rs::place_staff` (boîte du numéro) et
  `merge_text_line_runs` (fusion des glyphes d'une ligne de texte) passent par
  `text_shape` ; l'ancienne heuristique de fusion par police/écart est retirée ;
- `tuplet_autoplace.rs::tuplet_shape` prend les cadres texte du n-olet via
  `text_shape` (un seul fragment, même boîte qu'avant) ;
- `text_lines.rs::build_segment` mesure les boîtes du segment via
  `text_shape` ;
- `instrument_change.rs` n'a pas de mesure locale : son texte est mesuré par
  `autoplace_direction_run` et `skyline_from_items`, et son émission par
  `rich_text::emit_at_baseline` pose le drapeau de fragment.

**Non changés, par choix** : les paroles (`ItemKind::Lyrics`) gardent leur
boîte par caractère ; les symboles de lignes (ottava, pédale, trille) ne sont
pas des `Geometry::Text` ; l'autoplace d'un soufflet en coin
(`hairpins.rs`, `autoplaceSpannerSegment`, `autoplace.cpp:202-290`) mesure la
boîte entière du segment, pas des fragments ; les textes de la liaison et des
dynamiques en symbole restent dans leur chemin actuel. La skyline de
`hairpin_text` bénéficie en revanche du cadre par fragment pour les éléments
placeés après.

**minDistance vérifiées** (aucune constante « réglée à l'œil » trouvée à
retirer) : dans `autoplace_direction_run`, `minVerticalDistance` 0,5 sp
(`styledef.cpp:749`) est la valeur par défaut de `dynamicsMinDistance`,
`expressionMinDistance`, `staffTextMinDistance`, `systemTextMinDistance`,
`tempoMinDistance`, `instrumentChangeMinDistance`, `minHarmonyDistance` et
`repeatMinDistance` (`styledef.cpp:769,1145,1159,1301,1321,1624,357`),
`rehearsalMarkMinDistance` 0,5 sp (`:1379`) est lu dans le style et
`fermataMinDistance` 0,4 sp (`:1956`) est la constante existante ; les autres
appels gardent `measureNumberMinDistance` 0,5 sp (`:1220`, lu dans le style),
`voltaMinDistance` 1,0 sp (`:1972`, lu dans le style), `tupletMinDistance`
0,5 sp (`:1974`), `textLineMinDistance` 0,7 sp (`:1968`), `hairpinMinDistance`
/ `ottavaMinDistance` / `pedalMinDistance` 0,7 sp (`:1962-1966`),
`trillMinDistance` 0,5 sp (`:1970`) et `dynamicsMinDistance` /
`expressionMinDistance` 0,5 sp pour le centrage. Contrôle direct : dans
`testMultiInstrumentPart3`, le texte de changement d'instrument s'arrête
maintenant exactement à 0,500 sp du haut de la hampe qu'il recouvre
(`21,420` contre `21,918` sp) ; au 2e système de `voiceswitching`, le « 3 »
du n-olet commence à −3,152 sp pour un bas de texte à −3,651 sp, soit
0,499 sp.

**Mesures** (sp, y depuis la ligne du haut de la portée ; référence 4.7.4,
avant, après) :

| Témoin | Référence | Avant | Après |
| --- | ---: | ---: | ---: |
| `voiceswitching` « No tuplets: » (bas) | −1,753 | −1,371 | −1,750 |
| `voiceswitching` « Tuplets in voice 1: » (bas) | −3,662 | −3,245 | −3,651 |
| `voiceswitching` « Tuplets in voice 2: » (bas) | −1,753 | −1,343 | −1,750 |
| `voiceswitching` « … voices 1 and 2: » (bas) | −6,352 | −5,928 | −6,335 |
| `moonlight` p. 1 tempo « Adagio sostenuto » (bas) | −4,820 | −4,025 | −4,822 |
| `moonlight` p. 1 staff text (haut / bas) | −4,312 / −2,456 | −3,940 / −2,019 | −4,323 / −2,402 |

Les quatre textes de `voiceswitching` sont à ≤ 0,021 sp de la référence. Sur
`moonlight`, le bas du tempo est à 0,002 sp de la référence ; le staff text a
son haut à 0,011 sp mais son bas à 0,054 sp (hauteur d'encre Edwin 1,921 sp
contre 1,856 sp dans la référence).

**SVG changés** (gravation de toutes les pages des 56 fichiers de
`tests/corpus/{v3,v4}` avant/après dans
`/home/jacques/tmp/scoretk/textshape/{base,after}`) : 5 pages sur 66, les
autres sont identiques octet pour octet. Aucune classe `Lyrics` n'est
touchée et aucune partition dont seules les paroles sont en jeu ne change.

| Page | Mouvement | Effet contre la référence |
| --- | --- | --- |
| `v4/voiceswitching` p. 1 | 4 `StaffText` remontés de 0,38–0,42 sp ; le 4e système et ses items suivent de 1/1024 sp (espacement vertical) | rapprochés |
| `v3/moonlight` p. 1 | `Tempo` remonté de 0,797 sp, `StaffText` de 0,383 sp | rapprochés |
| `v4/copypaste_parts` p. 1 | volta « 1. » et ses traits remontés de 0,033 sp | rapprochés (texte −3,939…−2,336 contre −3,939…−2,339) |
| `v3/layout_elements` p. 1 | `StaffText` remonté de 0,029 sp ; `InstrumentChange` de 0,452 sp | `InstrumentChange` rapproché (écart bas 0,894 → 0,442 sp) ; `StaffText` reste dans 0,05 sp (léger éloignement 0,029 < 0,05, hauteur d'encre Edwin 0,106 sp plus haute) |
| `v3/testMultiInstrumentPart3` p. 1 | `InstrumentChange` « B♭ Clarinet » remonté de 0,074 sp | éloigné de 0,075 sp : cause mesurée = largeur Edwin 14,0 sp contre 12,0 sp référence ; la dernière hampe (x 67,96 sp) tombe dans le fragment chez nous (rectangle désormais continu, dégagé de 0,500 sp) alors que le texte référence s'arrête à 67,41 sp avant elle |

**Limites** : `text_shape` modèle un cadre par `TextFragment` ; un
`TextBase` multi-ligne garde un cadre par ligne de fragments, et les symboles
musicaux d'un fragment `<sym>` restent des items séparés dans la skyline (la
forme `symShapeWithCutouts` des dynamiques est conservée). Les champs de style
`dynamicsMinDistance`, `staffTextMinDistance`, etc. ne sont pas encore lus
dans `StyleSettings` : leurs défauts 4.7.4 valent tous 0,5 sp et sont portés
par les constantes ci-dessus.

## 128. Points d'augmentation : la voix et les notes voisines décident du côté (engrave-dot-direction)

Règle (`crates/scoretk-engrave/src/dot_position.rs`, câblage dans
`atoms.rs`, lecture dans `layout.rs`, `side_shapes.rs` et `chord_lines.rs`) :

- **Direction** (`ChordLayout::layoutChords3`, `chordlayout.cpp:2634-2703`) :
  pour chaque note d'un accord pointé, sur la liste triée de toutes les notes
  de la portée au même tick, une note sur une ligne a son point déplacé de
  `-1` si la seconde au-dessus est présente sans seconde au-dessous, `+1` si
  la seconde au-dessous est présente sans seconde au-dessus, et reste `AUTO`
  sur un unisson ; sur un interligne, un unisson avec la note au-dessus donne
  `UP` à la voix paire, fait passer la note au-dessus à `UP` si celle-ci est
  paire, sinon `DOWN`. La résolution ne s'applique qu'à une note elle-même
  visible et aux points non masqués, quand `nNotes > 1` (`:2655`) ; un voisin
  ne compte que s'il est visible, a des points non masqués et un accord pointé
  (`combineVoice`, cf. limites). Un `AUTO` restant prend la parité de la voix :
  voix impaire (`voice() & 1`, donc 2 et 4) `DOWN`, voix paire `UP`.
  `placeDots` (`chordlayout.cpp:2468-2564`) traite ensuite les notes triées
  comme MuseScore (`Chord::notes` décroissant par ligne,
  `dom/utils.cpp:1945-1972`), en haut/en bas selon la voix
  (`getNoteListForDots`, `:2794-2894`), avec les places déjà prises
  (`anchoredDots`) et l'alternative opposée ; sa table `alreadyAdded` est une
  table ordinaire (`alreadyAdded[clé] = note` remplace la note précédente,
  `:2513, 2539`, portée par `BTreeMap::insert`) ; sur un interligne le point
  reste à la hauteur de la note (décalage 0), sauf unisson dans le même
  accord (`±2`, `:2549-2560`). `Measure::hasVoices`
  (`dom/measure.cpp:2360-2419`) est consultée comme en C++, avec
  `considerInvisible = true`. Le décalage final, en demi-espaces
  (`Note::setDotRelativeLine`, `dom/note.cpp:2054-2105`), est stocké dans
  `NoteAtom::dot_offset` (`-1`, `0`, `+1`, `±2`).
- **Calcul et lecture** : le module est appelé une fois par segment
  ChordRest, quand toutes les voix de la portée à ce tick sont connues, après
  `shared_head` et avant `AccidentalsLayout::layoutAccidentals`
  (`chordlayout.cpp:1814, 2262-2295`). `layout.rs` et `chord_lines.rs` lisent
  `note.dot_offset` ; plus de règle « hampe en haut −1, sinon +1 ».
- **Boîte du point** (`side_shapes.rs::right_parts`) : c'est le glyphe
  `augmentationDot` à la hauteur réelle `(line + dot_offset) * HALF_SP`,
  largeur du glyphe, et non la bande `y ± HALF_SP` de la tête
  (`TLayout::fillNoteShape`, `tlayout.cpp:4110-4125`). Elle n'est ajoutée que
  si les points sont dessinés (`chord.dots > 0`, ni `shared_head` ni note
  cachée), comme au tracé et aux lignes d'accord. Marge avant l'altération
  suivante : `NOTEDOT` de `rendering/paddingtable.cpp:93-104` (ligne 98,
  0,35 sp). Les distances horizontales `dotNoteDistance` et `dotDotDistance`
  sont celles du style de la partition (`StyleSettings::dot_note_distance_sp`
  / `dot_dot_distance_sp`, portées dans
  `PageSpec::dot_note_distance` / `dot_dot_distance` en espaces fixes) et non
  plus des constantes : `ChordLayout` (`chordlayout.cpp:266-267, 621-622,
  3146-3147`), `RestLayout` (`restlayout.cpp:139-140`) et `TDraw`
  (`tdraw.cpp:2581-2582`) lisent le style ; elles valent 0,35/0,5 sp en v3
  legacy (`style_legacy.rs`) et 0,5/0,65 sp en 4.x. `layout.rs`, `rests.rs`,
  `chord_lines.rs` et `side_shapes.rs` les emploient partout avec la réduction
  de taille existante (`staff_len` / `staff_x`), et les constantes
  `DOT_NOTE_DISTANCE` / `DOT_DOT_DISTANCE` ont disparu.
- **Limites** : `<dotPosition>` (`userDotPosition`) n'est pas dans le modèle
  ni dans les lecteurs, donc il n'est pas appliqué (on reste toujours à
  `AUTO`, sans l'ajouter) ; `combineVoice` n'est pas dans le modèle, les
  accords sont considérés combinés par défaut (`styledef.cpp:222`). Le calcul
  ne voit pas les notes d'une autre portée déplacées sur celle-ci
  (`staffMove`) : les accords croisés de la portée sont écartés du côté source
  et ceux venus d'une portée voisine manquent ; un accord de grâce est traité
  seul sans `hasVoices` (son tick n'est pas la mesure). Les portées de
  tablature ne sont pas traitées spécialement.
- **Mesures** : sur `moonlight.mscx`, après le second passage (style lu),
  les 42 `NoteDot` sont tous à 1,6494 sp de l'origine de leur tête, contre
  1,65 sp dans la référence Leland `r_sysL-1.svg` (1 sp = 73,89), écart
  0,0006 sp (tolérance 0,01) ; leurs hauteurs relatives aux lignes restent
  celles du premier lot et concordent avec `oracle-base17` (6/6, 7/7, 4/4,
  9/9, 16/16 par page). Mesure 12 : le point reste à y 3,5 sp sous la ligne
  du haut ; l'altération naturelle suivante (y 5,0 sp) est à 2,399 sp de la
  note pointée, contre 2,400 sp dans `r_sysL` (0,001 sp), avec un écart
  point-altération de 0,750 sp identique à la référence ; sa position passe
  de 14,222 à 14,071 sp relatives à la gauche de la portée et la largeur de
  la mesure de 48,247 à 48,141 sp (la référence Leland sur son système non
  justifié mesure 47,244 sp ; `oracle-base17` 48,387 sp, l'écart de
  justification antérieur reste). Sur les 56 fichiers `.mscx` de
  `tests/corpus/{v3,v4}` (67 pages SVG) gravés avant/après ce second
  passage, 8 SVG changent, tous en 3.x : `layout_elements-1`,
  `moonlight-1..5`, `testChordSymbols-1`, `timesig-05-1` ; chacun a ses
  points à 1,6494 sp de leur tête (contre 1,80/1,804 avant), hauteurs
  verticales inchangées et concordantes avec l'oracle ; `changevisibility-1`
  (4.x, notes pointées) et les 59 autres SVG sont identiques octet pour
  octet. Tests `crates/scoretk-engrave/tests/dot_position.rs` (12) : les huit
  cas de direction/colonne ci-dessus, un fichier 3.x et un fichier 4.x pour
  les distances simple et double point (notes et silences), une tête
  partagée dont les points masqués n'élargissent pas la forme ; `cargo test -p scoretk-engrave --lib`
  (385 tests), `--test dot_position`, `--test chord_lines`, `clippy -D
  warnings` de `scoretk-engrave` et `cargo fmt --all` passent.

## 129. Clef en milieu de mesure : crénage contre les pièces avant et après (engrave-mid-clef-kerning)

Règle (`src/clef_spacing.rs`, câblage différé dans `atoms.rs`) :

- **Boîte réelle de la petite clef** (`ClefBox::new`) : les rectangles de
  `EngravingFont::constructShapeWithCutouts` (`engravingfont.cpp:973-1045`),
  via `glyph_shape`, sont mis à l'échelle `smallClefMag` (819/1024) et
  descendus de `origin_offset(clef, SP)` (`tlayout.cpp:1696-1732`) ; la
  droite du glyphe est ramenée à l'origine du segment (`x = -shape.right()`,
  `tlayout.cpp:1727-1732`). Pour un fichier 1.x–3.01 qui n'écrit pas
  `musicalSymbolFont`, MuseScore utilise la police par défaut Emmentaler,
  sans ancres SMuFL : `shapeWithCutouts` y retombe sur la boîte englobante
  (`:993-995`). Le champ `StyleSettings::musical_symbol_font_is_leland`
  distingue les deux cas (Leland : v302 explicite ou 4.x ; l'écriture reste
  Leland dans les deux cas). La longueur de ligne supplémentaire vient du
  style (`ledger_line_length_sp`, 0,38 sp en 1.x–3.01, 0,35 sp en 3.02–3.x,
  0,33 sp en 4.x ; `styledef.cpp:239`, `legacy-style-defaults-v{1,2,3}.mss:116`,
  `legacy-style-defaults-v302.mss:129`).
- **Avant la clef** (`from_previous`, `spaceAgainstPreviousSegments` /
  `minHorizontalDistance(prevShape, clefShape)`, `horizontalspacing.cpp:
  1216-1283, 327-412`) : pour chaque rectangle de la clef et chaque pièce de
  la forme précédente (`ShapeKind` : tête, hampe, crochet, point, ligne
  supplémentaire, silence, altération, ligne d'accord), la règle est
  `part.right - rect.left` ; le padding de la table (`computePadding`, `:1438-
  1460`, table `paddingtable.cpp:48-246`, multiplié par la moyenne des
  magnitudes et plancher `absoluteMinPadding` 0,1 sp, `:1218`) n'est ajouté
  que si les formes se chevauchent verticalement (clearance 0,2 sp,
  `computeVerticalClearance`, `:1636-1646`). Exception `computeNoteKerningType
  (note, clef)` → `KERN_UNTIL_RIGHT_EDGE` (`:1728-1731`) : sans intersection la
  tête ne prend pas de padding et borne la clef par sa seule largeur
  (`:1272-1274`). La ligne supplémentaire → CLEF vaut
  `max(0,8 sp - ledger / 2, 0,25 sp)` (`paddingtable.cpp:66-74`) ;
  accident → CLEF garde le défaut 0,1 sp (`:44-45, 116-118`). Le maximum sur
  les paires et les segments précédents donne `FromPrevious { right, segment,
  x }`.
- **Après la clef** (`following_left_parts` / `to_following`,
  `minHorizontalDistance(clefShape, followingShape)`, `:1216-1283`) : boîtes
  gauches des silences, altérations, têtes, lignes supplémentaires et hampes
  du segment suivant. Les petites notes écrites avant l'accord principal en
  font partie (`ChordLayout::appendGraceNotes`, `chordlayout.cpp:2902-2917` ;
  `Segment::createShape`, `segment.cpp:2701-2713` ;
  `GraceNotesGroup::addToShape`, `chord.cpp:2801-2816` ; éléments de
  `ChordLayout::fillShape`, `chordlayout.cpp:3352-3444`) : `grace_sides.rs`
  ajoute leurs têtes, altérations, lignes supplémentaires et hampes à partir
  de `grace::chord_shapes`, et `to_following` emploie leur magnitude
  `graceNoteMag` (0,70) dans la moyenne de `padded` (`computePadding`, `:1447-
  1449`, `chord.cpp:2053-2077`, `segmentlayout.cpp:100-112`). Clearance 0,1 sp
  devant une altération, 0,2 sp sinon ; paddings CLEF → NOTE/REST =
  `clefKeyRightMargin` (0,8 sp, 0,72 sp après échelle 0,9 pour la petite clef
  à 0,8 et la note à 1,0), CLEF → ALTÉRATION 0,6 sp, CLEF →
  LIGNE_SUPPLÉMENTAIRE = `max(clefKeyRightMargin - ledger / 2, 0,25 sp)`,
  CLEF → HAMPE 0,75 sp, CLEF → LIGNE_ACCORD 0,35 sp, CLEF → CROCHET/POINT
  0,1 sp. `KERN_UNTIL_RIGHT_EDGE` pour une tête (`:1715-1716`), `KERNING` pour
  les autres (`:1694-1724`) : hors intersection, rien n'est imposé aux
  non-têtes et la tête garde `rect.right - part.left` sans padding.
- **Placement différé** (`atoms.rs`, `PendingClef`) : la clef de milieu de
  mesure borne d'abord son segment à `max(x, previous.right)` ; au premier
  segment `ChordRest` suivant, `d = to_following(...)` est réservé par
  `reserve_minimum` et la clef est calée à droite contre lui
  (`event.x = s_final - d - clef.right`, segment de clef posé sur `s_final`),
  comme `moveRightAlignedSegments` (`:634-678`) après que le curseur a été
  relevé par la borne précédente (`spaceAgainstPreviousSegments`, `:391-412`).
  Un segment non-`ChordRest` ou la fin de mesure retombe sur
  `after_clef_gap` (`finish_pending_clef_fallback`).

Mesures (`sysL.mscx`, page 0 ; largeurs en sp, référence 4.7.4 / ancien / nouveau) :
mesure 37 : 36,6789 / 37,611 / **36,7314** (+0,0525) ; mesure 42 :
47,9630 / 49,361 / **47,9131** (−0,0499) ; mesure 64 : 37,8797 / 38,374 /
**37,8838** (+0,0041). Pas de régression : mesure 63 : 48,4137 / 48,573 /
**48,3682** (−0,0455) ; mesures 38 et 43 : +0,0053 et −0,0455. Les trois
mesures demandées sont dans ±0,1 sp.

Contrôles de non-régression (56 fichiers `.mscx` du corpus, 86 pages rendues
avec l'ancien et le nouveau binaire) : seuls `moonlight-3`, `moonlight-4`,
`moonlight-5` et `partExclusion-1` changent d'octets, tous porteurs d'une
clef en milieu de mesure ; tous les autres fichiers sans clef en milieu de
mesure sont identiques octet pour octet (`clef-1`, `change` et
`layout_elements`, `copypaste_parts` inchangés compris). Sur `moonlight-4`,
la règle restaure les coupures de système de la référence (mêmes groupes
`[3, 2, 3, 3, 3, 1]`), les largeurs des mesures 42/43 passent de
65,94/55,50 à 65,79/55,65 contre 65,82/55,62 en référence, et le nombre de
mesures hors ±0,1 sp de la page baisse de 6 à 4 ; `partExclusion` conserve ses
largeurs (erreur maximale 0,011 sp). Les pages 1, 2 et 6 de `moonlight` sont
inchangées ; les pages 3 et 5 ne changent que par le placement de la clef,
leurs largeurs de mesure restant identiques.

Tests (`crates/scoretk-engrave/tests/mid_clef_kerning.rs`) : note haute avant
la clef sans marge, note à la hauteur de la clef avec le padding NOTE→CLEF
(0,72 sp), clef suivie d'une altération en dehors de sa hauteur et d'une tête
basse, silence avant la clef avec marge REST→CLEF, note pointée avant la clef
avec marge NOTEDOT→CLEF (0,9 sp), et une noire précédée de deux petites
croches avant la clef de fa : la bbox de la clef ne chevauche ni une petite
tête ni une hampe de petite note et l'ordre est note, clef, petites notes,
note (ce test échouait avant `grace_sides.rs`, la clef recouvrant la hampe de
petite note).

Limites : la forme gauche d'un accord inclut silences, altérations, têtes,
lignes supplémentaires et hampes (y compris celles des petites notes avant),
mais pas les crochets, points ni lignes d'accord du segment suivant ; les
éléments hors portée sont ignorés. Les petites notes **après** l'accord
(`graceNotesAfter`, `GraceType::Grace8After`… `Grace32After`) sont portées
par le modèle (`GraceChord`), mais leur placement après la note principale
reste provisoire avant celle-ci (`atoms.rs:4844-4846`, § 67) ; le cas où
elles se trouveraient entre un accord et une clef suivante n'est donc pas
traité. La longueur **dessinée** des lignes supplémentaires reste
`LEDGER_EXTENSION` (0,33 sp) dans `layout.rs` pour ne pas modifier les SVG
sans clef en milieu de mesure ; seule la boîte d'espacement et le padding
CLEF → LIGNE_SUPPLÉMENTAIRE emploient la valeur de style par version. Enfin
`musicalSymbolFont` n'est pas réécrit par l'export MuseScore (perte antérieure
à ce lot) ; seul `musical_symbol_font_is_leland` est lu pour l'espacement.

## 130. Espacement des ligatures à cheval sur deux portées (engrave-cross-beam-spacing, 2026-12-25)

**Règle** (`src/cross_beam_spacing.rs`, câblage dans `atoms.rs` à la fin de
`compute_with_metrics`, après `align_staves` ; `cross_staff.rs` partage le
calcul des directions) : les quatre fonctions de
`rendering/score/horizontalspacing.cpp` sont portées telles quelles, relevés
C++ en commentaire :

- `computeCrossBeamSpacing` (`:913-1010`) : `preventCrossStaffKerning` et
  `ensureMinStemDistance` depuis les `staffMove` des accords de même piste
  entre deux segments voisins, puis `upDown` / `downUp`, `canBeAdjusted`
  (absence d'accord/silence non ligaturé dont `actualTicks <= segmentTicks`),
  `hasOpposingBeamlets` ; les retours anticipés de `:987` et `:999` gardent
  les seuls drapeaux déjà renseignés, comme en C++.
- `applyCrossBeamSpacingCorrection` (`:836-870`) : `displacement =
  noteHeadWidth - stemWidth` (1,3 − 0,1 sp), `width ± displacement` selon
  `upDown`/`downUp` et `canBeAdjusted`, planchers `2 * displacement` ou
  `displacement + 2 * beamMinLen + BEAM/BEAM` pour les beamlets opposés,
  `noteHeadWidth + padding` / `STEM/STEM` (0,85 sp) sinon.
- `minStemDistOnNonAdjacentCross` (`:872-911`) : distance
  `x_hampe_précédente - x_hampe_suivante + STEM/STEM` entre deux accords
  voisins dans une ligature croisée, le premier en hampe haute et le suivant
  en hampe basse.
- `checkCollisionsWithCrossStaffStems` (`:682-728`) : forme de la hampe
  précédente étendue verticalement à l'infini contre la forme du segment
  suivant sur la portée visée (`minHorizontalDistance`), avec les retours
  anticipés de `:706-714`.

Les directions de hampe des accords déplacés sont établies **avant**
l'espacement : `ChordLayout::computeUpBeamCase` / `isBelowCrossBeam`
(`chordlayout.cpp:1276-1279`, `chordrest.cpp:1297-1299`) et
`BeamLayout::layout1` (`beamlayout.cpp:237-287`) sont factorisés dans
`cross_staff.rs` (`cross_index_bounds`, `cross_beam_chord_up`,
`beam_up_for_moved`) et employés par le calcul d'atomes ; `move_chord` ne
réécrit plus la direction d'un accord ligaturé. Le minimum entre boîtes reste
calculé par le passage d'espacement ; la correction de largeur s'ajoute
ensuite à la largeur naturelle du segment (`chordRestSegWidth`) et avance donc
le segment suivant et l'étirement ; les minima croisés passeront par
`reserve_minimum` dans l'étirement et la compression. Le fichier sans
`staffMove` non nul sort immédiatement : son espacement est inchangé.

**Mesures** (`sysL.mscx`, largeur naturelle en sp, référence / avant / après) :

- mes. 23 : 48,00 / 46,93 / 48,13 (correction `upDown` +1,20 ; reliquat +0,13
  dû à l'écart préexistant de début de système : première tête à +0,09 sp
  dans notre gravure, plus ~0,02 sp de largeur de portée de hampe) ;
- mes. 30 : 36,54 / 35,38 / 36,58 (+1,20, reliquat +0,04) ;
- mes. 21 : 35,88 / 35,49 / 35,49 inchangée : ses groupes sont entièrement
  déplacés (`staffMove = 1` partout, donc `Beam::cross()` faux) ; l'écart
  −0,39 sp vient de l'accidental de l'accord déplacé (pitch 63, dièse), qui
  n'entre pas encore dans l'espacement `side_shapes` des accords déplacés
  (`event.staff_move == 0`), hors de ces quatre règles. Même cause pour la
  mes. 12 (−0,75 sp, inchangée) ; aucune autre mesure du fichier ne varie.
- `tests/corpus/{v3,v4}` (56 `.mscx`, page 0, le seul fichier avec
  `staffMove` étant `v3/moonlight.mscx`) : SVG identiques octet pour octet.

Nouveaux tests : `crates/scoretk-engrave/tests/cross_beam_spacing.rs` (hampe
haute puis basse, basse puis haute, même sens sur deux portées, groupe non
croisé inchangé, distance minimale des hampes) et test unitaire de
`minStemDistOnNonAdjacentCross` dans `src/cross_beam_spacing.rs`.

**Limites** : les groupes de ligature sont reconstitués par mesure (une
ligature croisée qui traverse la barre de mesure n'est pas vue) ; la forme du
segment suivante est réduite aux têtes, accidentales, lignes supplémentaires,
hampes et silences (points et crochets omis, sans effet sur le bord gauche
contre une hampe de hauteur infinie) ; `widthOffset` n'est pas un champ
séparé, la part de correction entre dans la largeur naturelle étirée ; les
directions ne sont recalculées avant espacement que pour les groupes
contenant un accord déplacé, afin de laisser intact tout fichier sans
`staffMove`.

## 131. Respirations absentes de Leland : repli Bravura (engrave-breath-fallback, 2026-12-25)

**Règle et source** — `Breath::BREATH_LIST` (`dom/breath.cpp:39-50`) liste neuf
types avec le drapeau `isCaesura` : quatre respirations (`breathMarkComma`,
`breathMarkTick`, `breathMarkSalzedo`, `breathMarkUpbow`, drapeau faux) et cinq
césures (`caesuraCurved`, `caesura`, `caesuraShort`, `caesuraThick`,
`caesuraSingleStroke`, drapeau vrai), plus `chantCaesura`. `TLayout::layoutBreath`
(`rendering/score/tlayout.cpp:1475-1503`) fixe `y = symHeight/2 + voiceOffset`
pour une césure, `-0.5 sp` au-dessus ou `+0.5 sp + symHeight` au-dessous pour
une respiration (`voiceOffset = staffHeight` si `placeBelow`), et
`x = -bbox.right` ; le cas spécial `chantCaesura` à `1.5 sp` (`:1486-1488`)
n'est pas modélisé, le pivot lisant `chantCaesura` comme
`BreathType::CaesuraSingle` (`musescore-import/src/read/notation_names.rs:285`)
qui garde `caesuraSingleStroke`.

**Glyphes** — `scripts/gen-smufl-subset.py` ajoute à `BRAVURA_GLYPHS` les
quatre signes absents de Leland, avec les codepoints SMuFL
(`fonts/smufl/glyphnames.json`) : `breathMarkTick` `0xE4CF`,
`breathMarkUpbow` `0xE4D0`, `caesuraThick` `0xE4D2`, `breathMarkSalzedo`
`0xE4D5`. `chantCaesura` (`0xE8F8`) n'est pas ajouté (pas de variante dans le
modèle). Le fichier généré est régénéré par la commande de `CLAUDE.md` :
637 glyphes (`+4`), 32 789 arêtes (`+103`), 631 ancres inchangées ; les
quatre glyphes sont ajoutés et les entrées existantes gardent leurs contours,
codepoint, avance et bbox, seuls les indices de début d'arêtes des entrées
qui suivent l'insertion étant renumérotés par le générateur. `NOTICE` et
`docs/licences-tierces.md` mentionnent aussi `dom/breath.cpp:39-50`.
`atoms.rs::breath_glyph` devient exhaustif et renvoie les neuf noms SMuFL ;
`omitted.rs` ne signale plus aucune respiration non gravée (`tests/omitted.rs`
retire son témoin `Tick`).

**Placement, skyline** — aucune règle nouvelle hors C++ : `layout.rs` place
`DirectionKind::Breath` avec la formule de `layoutBreath`, choisit `isCaesura`
par le préfixe `caesura` (vrai pour les cinq césures du modèle, faux pour les
quatre respirations), et la forme/skyline passe par la bbox du glyphe puis
`autoplace_direction_run`, comme les autres directions. Le placement
`Placement::Above/Below` du modèle et la voix 2 (`Placement::Below` par défaut
des lecteurs 3.x et 4.x) s'appliquent tels quels. `tests/directions_breath_fallback.rs`
vérifie, pour chacun des quatre signes, le glyphe présent et le côté
au-dessus/au-dessous.

**Mesures** sur `tests/corpus/v3/layout_elements.mscx`, mesure 5 (ordinal 4) :

- le signe `breathMarkTick` est présent (`class="Breath"`,
  `translate(109255,23387)` en 1/1024 sp) ; la note qui précède
  (`m4-s0-v0-c2-n0`) est à `translate(107265,23443)` ; son bord droit est à
  `108596`, celui du signe à `111303` (largeur Bravura 2,004 sp) ;
- écart du bord droit du signe depuis le bord droit de la note : 2,643 sp,
  contre 2,701 sp dans `layout_elements-1.svg` de MuseScore 4.7.4, soit
  0,057 sp (< 0,1 sp) ; `y` du signe à −0,055 sp de la note, contre 0,000 sp,
  soit 0,055 sp (< 0,1 sp) ; depuis l'origine gauche de la note jusqu'au bord
  droit du signe : 3,943 sp contre 4,017 sp (0,074 sp) ;
- la page ne gagne que l'élément `Breath` (et son enveloppe de mesure dans le
  SVG) ; `moonlight` (3 pages) et `copypaste_parts` (`caesuraCurved`, 3 pages)
  sont identiques octet pour octet avant/après.

**Limites** — le glyphe Bravura embarqué pour `breathMarkTick` a une largeur
d'encre de 2,004 sp alors que le tracé de la référence MuseScore mesure
1,701 sp ; l'ancre C++ `posX = -bbox.right()` garde le bord droit à sa place
(écart 0,057 sp) mais le bord gauche du glyphe est 0,37 sp plus à gauche que
dans la référence. `chantCaesura` n'a pas de variante dédiée dans le modèle et
sa règle verticale particulière (`1.5 sp`) n'est donc pas appliquée.

## 132. Anciennes expressions : conversion dans les lecteurs (engrave-old-expressions, 2026-12-25)

**Règle et source.** `CompatUtils::doCompatibilityConversions`
(`rw/compat/compatutils.cpp:166-168`) appelle `replaceOldWithNewExpressions`
(`:370-412`) quand `mscVersion() < 410` : tout `StaffText` dont
`textStyleType() == EXPRESSION` (`:377`) devient une `Expression`. L'ancien
texte est retiré et la nouvelle expression est **ajoutée en fin** de la liste
des annotations du segment (`parentSegment->add` `:408` avant
`removeAnnotation` `:409`). `Expression::mapPropertiesFromOldExpressions`
(`dom/expression.cpp:148-170`) reprend le placement (`:154-157`) et l'offset
quand il diffère du décalage par défaut de l'expression (`expressionPosAbove`
−1,5 sp, `expressionPosBelow` 2,5 sp, `style/styledef.cpp:1137-1138`) ; dans
ce cas seulement il coupe l'aimantation aux nuances
(`setSnapToDynamics(false)`, `dom/expression.cpp:160`). Un `<offset>`
explicite égal au défaut n'est donc pas copié et l'expression reste aimantée :
vérifié avec `mscore` 4.7.4, un ancien `<StaffText><style>Expression</style>`
avec `<offset x="0" y="2.5"/>` sous la portée (ou `-1.5` au-dessus) ressort en
`<Expression>` sans `<offset>` ni `<snapToDynamics>`, alors qu'un offset
différent (5,1) donne `<snapToDynamics>0</snapToDynamics>` et conserve
l'offset. `snapToDynamics` vaut `true` par défaut
(`style/styledef.cpp:767`) et se lit dans `<snapToDynamics>`
(`rw/read400/tread.cpp:597-598`, `rw/read410/tread.cpp:797-798`,
`rw/read460/tread.cpp:798-799`). Les fichiers 4.10 et plus gardent leurs
`StaffText` tels quels.

Le portage est dans `crates/scoretk-musescore-import/src/read/expression_compat.rs`
(`PendingExpression`, `flush`) : les lecteurs 3.x/2.x (`read302`) et 4.x
(`read4xx`, versions `< 410`) défèrent les anciennes expressions et les
ajoutent après la lecture, avant la copie des mesures répétées, dans l'ordre
du fichier (le C++ les traite via un `std::set<StaffText*>`, ordre de pointeurs
non reproductible). Le segment `ChordRest` du tick est créé dès la lecture,
avec la même fonction que pour les autres annotations (`segment_mut` en 3.x,
`segment_index` en 4.x ; `Measure::getSegment` côté C++), pour qu'une
expression posée à un tick sans accord ni silence ne soit pas perdue ; `flush`
ne fait plus que l'ajout en fin de liste et un `debug_assert!` signale un
segment manquant. Le placement et l'offset sont portés par le modèle déjà
existant ; `snap_to_dynamics` est ajouté à `StaffText`
(`scoretk-core/src/model/annotation.rs`) et `DirectionKind::StaffText`
(`scoretk-engrave/src/atoms.rs`), lu/écrit en `.mscx`
(`write/twrite.rs:write_text_base`).

**Placement : déjà porté, rien de neuf.** La règle horizontale de
`TLayout::layoutExpression` (`tlayout.cpp:1876-1881`) et l'aimantation
verticale conditionnée par `snapToDynamics` (`:1883-1884`) étaient déjà dans
`snapping.rs::place_beside` et `layout.rs` ; seul le drapeau manquait. Le
départ du soufflet vient de `findStartDynamicOrExpression`
(`dom/hairpin.cpp:361-413`), `findElementToSnapBefore` (`:313-342`) et
`manageHairpinSnapping` (`tlayout.cpp:3043-3109`), déjà portés dans
`hairpins.rs` : le « mf » de `layout_elements` est le `<beginText>` du
soufflet, pas une `<Dynamic>` ; c'est l'expression du même segment qui sert
d'élément d'accroche avant le soufflet.

**Visage italique des fragments (correction du test `rich_text`).** Pour
l'ancien `StaffText` de `expression-1` mesure 4,
`replaceOldWithNewExpressions` crée une `Expression`, copie seulement le
balisage (`newExpression->setXmlText(oldExpression->xmlText())`,
`rw/compat/compatutils.cpp:399`), et `mapPropertiesFromOldExpressions`
(`dom/expression.cpp:148-170`) ne recopie ni `FONT_STYLE` ni `<italic>`.
`expressionFontStyle` est italique (`style/styledef.cpp:1132`) : la nouvelle
`Expression` part donc italique (`TextCursor::init`, `dom/textbase.cpp:
166-179` ; `createBlocks`, `:1659-1765`). Dans
`<text><i>expr </i><u>text</u></text>`, `prepareFormat("i")` met l'italique
puis `prepareFormat("/i")` le retire (`:1771-1785`) : « text » reste droit et
souligné, ce que confirme la référence (`expression-1.ref.musicxml:166-167` :
`font-style="italic"` pour « expr », `font-style="normal" underline="1"` pour
« text »). Vérifié avec `mscore` 4.7.4 : un ancien `StaffText` de style
Expression portant `<italic>0</italic><text>plain</text>` ressort en
`<words font-style="italic">plain</words>` — la propriété n'est pas copiée ;
le droit vient du `</i>` du balisage.

Correction dans le graveur : `TextFormat::italic_explicit`
(`scoretk-core/src/model/text.rs`) marque l'italique fixé par une balise
`<i>`/`</i>` ; l'égalité des formats l'ignore, donc ni la fusion des fragments
ni les exports ne changent. `StaffText::style_italic`
(`model/annotation.rs`, `Option<bool>`) porte le visage du style après la
propriété `<italic>` mais avant le balisage : les lecteurs le calculent
(`expressionFontStyle` italique pour une `<Expression>` sans `<style>`,
`staffTextFontStyle` droit, `style/styledef.cpp:1132,1314`), et la conversion
`< 410` le force à `true` pour une ancienne expression (la nouvelle
`Expression` du C++ ne recopie pas `<italic>`). `rich_text::split_lines` décide
fragment par fragment : `italic_explicit` donne le format du fragment, sinon
`format.italic || base.italic` ; `italic_text::drawn_italic` lit
`style_italic` au lieu de forcer toute `Expression` en italique.

Cas vérifiés (`crates/scoretk-engrave/tests/expression_faces.rs`) :

- `<Expression>` 4.10+ sans `<style>` : fragments inchangés (`italic=false`,
  export identique), `style_italic=Some(true)` → rendu italique comme
  MuseScore ;
- `<Expression><italic>0</italic>` : `style_italic=Some(false)`, fragments
  droits → rendu droit (auparavant italique à tort ; sonde `mscore` : `<words>`
  sans `font-style`) ; avec `<i>ital </i><u>upright</u>`, chaque fragment suit
  son balisage ;
- ancien `StaffText` de style Expression avec `<italic>0>` : converti en
  `Expression` italique comme `mscore` ; `</i>` clôt l'italique ;
- expression venue du MusicXML : `StaffText` sans `style_italic` ; le markup
  `<i>` produit par `font-style="italic"` donne l'italique, l'absence
  d'attribut le droit — inchangé.

**Exports et témoins (visage italique).** Octets identiques avant/après sur
`layout_elements`, `expression-1`, `moonlight` et une sonde `<Expression>`
sans `<style>` / `<italic>0>` pour MusicXML, MIDI, LilyPond, ABC, MEI et
`.mscx` : la correction reste dans le graveur et un champ de modèle non
exporté. SVG : `layout_elements` et `moonlight` identiques octet pour octet ;
`expression-1` ne change qu'à la mesure 4 (« text » droit et souligné, comme
la référence). Limite conservée : les fragments d'une `<Expression>` sans
`<style>` restent droits dans le modèle, donc son export MusicXML ne porte
pas encore `font-style="italic"` (écart antérieur, laissé tel quel pour ne
pas changer un octet d'export).

**Mesure sur `v3/layout_elements.mscx`, mesure 3** (sp dans la page, rendu
SVG haute résolution ; référence MuseScore 4.7.4, avant/après) :

| Élément | Référence | Avant | Après |
| --- | ---: | ---: | ---: |
| `Expression` ligne de base | ~31,31 | 34,18 | 31,30 |
| `Expression` encre (haut / bas) | 29,93 / 31,84 | — | 29,67 / 31,75 |
| `mf` du soufflet (haut / bas) | 29,87 / 31,91 | 29,70 / 32,08 | 29,59 / 31,96 |
| soufflet, centre y | 30,89 | 30,89 | 30,78 |

L'expression est maintenant sur la même ligne que « mf » et à gauche : son
encre s'arrête à 76,77 sp, « mf » commence à 77,29 sp (0,52 sp d'écart, aucun
chevauchement) et le soufflet part à 80,58 sp (référence 80,60). Les centres
verticaux sont à ≤ 0,18 sp de la référence (le haut du `E` Edwin dépasse de
0,24 sp celui de FreeSerif : lettre plus haute, comme la largeur : encre de
`Expression` 11,0 sp contre 9,1 sp, son bord droit reste à 0,15 sp de celui de
la référence). Le soufflet finit à 82,07 sp contre 84,76 sp : écart antérieur
de largeur de mesure/espacement horizontal, hors de cette conversion.

**Exports et témoins.** Sur `layout_elements`, les sorties MusicXML, MIDI,
LilyPond, ABC et MEI sont identiques octet pour octet avant/après (l'export
MusicXML écrit `<words>` pour `StaffText` comme pour `Expression` et place
cette direction avant celle de nuance/soufflet, conforme à
`layout_elements.ref.musicxml:451-456`). Les SVG de `moonlight` et
`testHairpinDynamics` page 0 sont identiques octet pour octet.

**Limites.** Les objets liés (`LinkedObjects`) ne sont pas dans le modèle
courant : la conversion ne les suit pas. `minDistance` et le cadre d'une
ancienne expression ne sont pas portés par `StaffText` (ils ne le sont pas
pour les expressions natives non plus). Les expressions natives portant
`<snapToDynamics>0</snapToDynamics>` sont lues et écrites, mais les autres
propriétés non stylées du nœud ne le sont pas. Les mesures répétées copient
l'annotation convertie sans son offset (limite antérieure de la copie des
annotations). Un ancien `StaffText` placé au-dessus sans `<offset>` explicite
reste aimanté chez nous alors que MuseScore 4.7.4 le détache (son décalage de
style d'origine, `expressionOffset` 2,5 sp, diffère de `expressionPosAbove`
−1,5 sp) ; non traité ici.

## 133. Épaisseurs de trait lues dans le style (engrave-style-strokes, 2026-12-25)

**Règle** (`crates/scoretk-engrave/src/strokes.rs`, câblage dans
`style.rs`, `layout.rs`, `atoms.rs`, `curves.rs`, `hairpins.rs`,
`curves::shape` et `PageSpec`) : chaque épaisseur et longueur de trait est
lue dans le style de la partition, jamais dans une constante 4.x. Les champs
de `StyleSettings` (`scoretk-core/src/model/style.rs`) sont :

- `stemWidth` (`styledef.cpp:217`), `staffLineWidth` (`:237`),
  `ledgerLineWidth` (`:238`), `ledgerLineLength` (`:239`), `beamWidth`
  (`:225`), `beamMinLen` (`:258`) ;
- `hairpinLineWidth` (`:288`, lu aussi sous l'ancien nom `hairpinWidth`,
  `style/style.cpp:393-394`) ;
- `slurEndWidth` (`:562`) et `slurMidWidth` (`:563`), distincts : le premier
  est le contour tracé autour de l'enveloppe remplie (`dom/slur.cpp:347-350`,
  `tdraw.cpp:2666`), le second l'épaisseur du milieu (remplissage
  `midWidth - endWidth`, `slurtielayout.cpp:3178-3185`).

Les défauts 4.7.4 valent 0,10 / 0,11 / 0,16 / 0,33 / 0,50 / 1,10 / 0,12 /
0,05 / 0,21 sp. Les fichiers hérités `legacy-style-defaults-v{1,2,3,302}.mss`
les remplacent : `stemWidth` 0,13/0,13/0,13/0,11 ; `staffLineWidth`
0,08/0,08/0,08/0,11 ; `ledgerLineWidth` 0,12/0,16/0,16/0,16 ;
`ledgerLineLength` 0,38/0,38/0,38/0,35 ; `beamWidth` 0,48/0,50/0,50/0,50 ;
`beamMinLen` 1,25/1,32/1,32/1,30 ; `hairpinWidth` 0,13/0,13/0,13/0,12 ;
`slurEndWidth` 0,07 partout ; `slurMidWidth` 0,15/0,15/0,15/0,21.
`style_legacy.rs` porte ces valeurs ; `set_value`, `stylewrite.rs` et
`style_round_trip.rs` lisent, écrivent et couvrent les neuf clés.

`Strokes` (copiable, en 1/1024 sp) est construit par
`Strokes::from_style` et porté par `PageSpec::strokes` ; la passe des atomes
le construit de la même façon depuis le style de la partition et le transmet
aux modules (`grace`, `rests`, `accidentals`, `side_shapes`, `chord_lines`,
`arpeggios`, `curves`, `slur_collisions`, `articulations`, `tremolos`,
`tuplet`, `cross_staff`, `cross_beam_spacing`, `glissandos`). Aucune variable
globale ni valeur cachée.

**Sources C++ par famille** :

- tête et hampe : `Stem::lineWidthMag` (`dom/stem.cpp:39,69-71`),
  `TLayout::layoutNote` (`tlayout.cpp:4570-4578`), `TLayout::layoutStem`
  (`tlayout.cpp:5143-5215`) : une hampe montante occupe
  `[ancre - stemWidth, ancre]`, une descendante `[ancre, ancre + stemWidth]`,
  donc le bord droit d'une hampe montante est le bord droit de la tête ;
- crochet/drapeau : bord de la hampe au même ancrage (`tlayout.cpp:4576`,
  `tdraw.cpp:2557`, `stemlayout.cpp:187-198`) ;
- ligature : `BeamTremoloLayout::chordBeamAnchorX`
  (`beamtremololayout.cpp:1309-1335`), `Beam::setBeamWidth`
  (`beamlayout.cpp:333`), `createBeamletSegment` (`beamlayout.cpp:1323`,
  `beamMinLen`) ; `CrossBeamParams::from_style` lit `stemWidth` et
  `beamMinLen` (`horizontalspacing.cpp:844,856`) ;
- espacement : `HorizontalSpacing::applyCrossBeamSpacingCorrection`
  (`horizontalspacing.cpp:844`), `ChordLayout` collisions
  (`chordlayout.cpp:1920`) et têtes renversées (`:2721`), `minStemDist`
  (`horizontalspacing.cpp:904-905`) ;
- lignes supplémentaires : `ChordLayout::updateLedgerLines` /
  `layoutLedgerLines` (`chordlayout.cpp:1318,1363-1419`,
  `tlayout.cpp:4592-4605`) : `ledgerLineLength` est l'extension ajoutée de
  chaque côté de la boîte d'encre de la tête, pas une longueur totale ni un
  multiplicateur ; `ledgerLineWidth` est l'épaisseur (`tdraw.cpp:2108,2625`,
  `tlayout.cpp:4598`). Les formes (altérations, silences, lignes d'accord,
  arpèges, glissandos, ligatures croisées) emploient les mêmes valeurs ;
- soufflets : `Hairpin::lineWidth` (`dom/hairpin.cpp:68`, `tlayout.cpp:3017`)
  pour les coins, les lignes et le cercle `niente` ;
- liaisons : `TDraw::draw(SlurSegment*)` / `draw(TieSegment*)`
  (`tdraw.cpp:2666,3112`) trace le remplissage avec un contour arrondi de
  `slurEndWidth` ; `CurvePath::stroke` porte cette largeur, rendue en SVG
  (`stroke-width`, `stroke-linecap="round"`) et approchée en raster par des
  bandes le long des deux cubiques. `mid_thickness` reste
  `slurMidWidth - slurEndWidth`, avec la pente `0,15 sp - endWidth` sous
  4 sp (`slurtielayout.cpp:3180-3197`) ;
- parenthèses de tête (§§ 127 et 135) : contour `endPointThickness` 0,05 sp,
  multiplié par la grandeur propre de l'accord (`parenthesislayout.cpp:475`,
  `tdraw.cpp:2459`), par le même `CurvePath::stroke`.

**Mesures** (références SVG MuseScore 4.7.4, en espaces de portée ; 1 sp =
73,89 unités sur `moonlight`/`layout_elements`, 83,33 sur
`testHairpinDynamics`, 82,68 sur `changevisibility`/`voiceswitching`) :

| Fichier | ligne de portée | hampe | ligne suppl. | soufflet | liaison |
|---|---|---|---|---|---|
| `moonlight` 3.01 | 0,0799 → 0,0801 | 0,1301 → 0,1299 | 0,1600 → 0,1602 | — | contour 0,0700 → 0,0703, milieu 0,1598 → 0,1582 |
| `layout_elements` 3.01 | 0,0799 → 0,0801 | 0,1301 / 0,0909 → 0,1299 / 0,0908 | 0,1600 → 0,1602 | 0,1301 → 0,1299 | contour 0,0700 → 0,0703, milieu 0,1600 → 0,1602 |
| `testHairpinDynamics` 3.01 | 0,0800 → 0,0801 | 0,1300 → 0,1299 | — | 0,1300 → 0,1299 | — |
| `changevisibility` 4.00 | 0,1099 → 0,1104 | 0,1000 / 0,0700 → 0,0996 / 0,0693 | — | — | (référence 0,0500 ; notre fichier ne dessine pas cette liaison, antérieur) |
| `voiceswitching` 4.50 | 0,1099 → 0,1104 | 0,1000 → 0,0996 | — | — | — |

La longueur des lignes supplémentaires est exacte : sur `moonlight`, la
largeur totale de la ligne (tête 1,300 sp + 2 × 0,380 sp) mesure 2109/1024
= 2,060 sp, la référence 153,4/73,89 = 2,076 sp, l'écart venant de la
largeur de tête Leland (1,317 sp dans la référence). Une hampe montante a
maintenant son bord droit sur le bord droit de la tête.

- Extrémités des ligatures : `BeamTremoloLayout::chordBeamAnchorX`
  (`beamtremololayout.cpp:1293-1342`) distingue `Start` (bord gauche de la
  hampe : `stemPosX - w` en montante, `stemPosX` en descendante) et `End`
  (bord droit : `stemPosX` en montante, `stemPosX + w` en descendante) ; un
  silence ou un accord sans hampe n'ajoute aucune largeur (`:1298-1305`).
  `layout::beam_anchor_x` porte cette règle unique pour le début et la fin
  des segments (`plan_beams`, `cross_staff::plan_between`) et pour
  `createBeamletSegment` (`beamlayout.cpp:1316-1325`, un beamlet arrière
  part de `End`). Les ligatures de petites notes (`grace_beams.rs`) et les
  trémolos à deux accords (`tremolos::anchor_x`) distinguaient déjà les
  deux bords.

- Liaisons de prolongation : `tieEndWidth` et `tieMidWidth`
  (`styledef.cpp:566-567`, lus par `dom/tie.cpp:209-217`) sont distincts de
  `slurEndWidth`/`slurMidWidth` à partir de la version 430 ; avant, les clés
  de liaison d'expression s'appliquent aux deux (`style/style.cpp:438-453`,
  `read4xx/style.rs` et `read302/credits.rs`). Défauts 4.7.4 0,05/0,21 sp ;
  hérités v1-v3 0,07/0,15 sp et v302 0,07/0,21 sp. `curves::curve_widths`
  choisit le couple selon `CurveKind`, utilisé par `shape`,
  `mid_thickness` et `slur_collisions`.

**Limites et garde-fou** : le fixe de l'alignement des hampes
(`tlayout.cpp:5143-5215`, signalé comme limite au § 117) change
nécessairement les SVG des fichiers 4.x `changevisibility` et
`voiceswitching` : les différences avec la sortie antérieure sont les 13
hampes et crochets décalés d'une demi-épaisseur, les ligatures qui en
découlent, une altération de `changevisibility` et 59 nœuds `Tuplet` de
`voiceswitching` (positions centrées sur la hampe) ; leurs épaisseurs de
trait, elles, restent exactement celles de 4.7.4. La constante
`EXPECTED_PAGE0_FNV1A` est caduque pour la même raison (non modifiée ici).
Les valeurs sont arrondies au 1/1024 sp le plus proche (0,12 sp → 123).
`EXPECTED_PAGE0_FNV1A` et les références ne sont pas touchées. Tests :
`style_strokes.rs` (fichier 3.x, fichier 4.x, `<Style>` explicite, portée
réduite, lignes supplémentaires, ligatures, soufflet, liaison) ;
`hairpins.rs` et `slur_collisions.rs` mis à jour pour le 1/1024 de
`hairpinLineWidth` et le champ `stroke`.

## 134. Clef répétée dessinée (engrave-repeated-clef, 2026-12-25)

**Règle** (`src/atoms.rs`, branche `SegmentItem::Clef` de `compute_staff`,
décision dans `src/repeated_clef.rs::draws_repeated_clef`) : une clef répétée
est dessinée quand son segment est de type `SegmentType::Clef`, que son tick
est strictement après le début de la mesure (`segment.tick >
measure.start_tick`, donc à l'intérieur ou à la fin de la mesure) et que
`score.engraving.draw_repeated_clefs` est vrai. Ce booléen de la couche de
gravure (`crates/scoretk-core/src/model/layers.rs`) vaut `false` par défaut ;
seuls les lecteurs MuseScore (`read206`, `read302/mod.rs`, `read4xx`, au même
endroit que l'affectation du style, donc pour toute entrée y compris une
partie ou un extrait) le mettent à `true`. Aucune règle C++ ne compare une clef à
la précédente : `MeasureLayout::setClefSegVisibility`
(`measurelayout.cpp:1751-1809`) ne cache la clef de fin de mesure qu'à la
dernière mesure, avant un saut de section ou quand le rappel est refusé ;
`SegmentLayout::layoutItem` (`segmentlayout.cpp:42-47`) dessine tout segment
`SegmentType::Clef` à `smallClefMag`. Le saut pour clef inchangée reste pour
`HeaderClef`, pour un segment `Clef` au tick de début de mesure et pour une
partition importée d'un autre format qu'un `.mscx`/`.mscz` MuseScore.

La clef répétée à la fin de la mesure enregistre `end_clef` et passe par
`courtesy.rs::prepare_clefs` (`setClefSegVisibility`) comme les autres : elle
disparaît à la fin de la partition, devant un saut de section, ou à la fin
d'un système si `genCourtesyClef` est faux ou que `<showCourtesyClef>` est
faux.

**Écart volontaire avec MuseScore** : un MusicXML qui réécrit `<attributes>`
à chaque mesure fait dessiner par MuseScore 4.7.4 de petites clefs redondantes
(`MusicXmlParserPass2::clef`, `importmusicxmlpass2.cpp:6259-6269`, place la
clef au tick de la mesure dans la mesure précédente ; vérifié avec `mscore -f`
sur trois mesures : une clef d'en-tête et deux petites clefs aux fins des
mesures 1 et 2). Le projet supprime volontairement ces répétitions à l'écran
depuis le commit `fed070f8` (`tests/empty_staff_headers.rs`) ; cette décision
est maintenue. Une vraie clef différente (par exemple G puis F) reste
dessinée en fin de mesure précédente. `scoretk-musicxml-import/src/pass2.rs:
1258-1264` garde le placement MuseScore (le changer modifierait les exports).

**Provenance** : les lecteurs MuseScore ne remplissent `metadata.msc_version`
que depuis un `<metaTag name="mscVersion">` optionnel (54 des 56 `.mscx` du
corpus n'en ont pas, dont `moonlight.mscx`) ; le lecteur Capella le remplit
avec `encodingSoftware` et le lecteur MusicXML avec un
`miscellaneous-field mscVersion`. Le champ explicite
`Engraving::draw_repeated_clefs` remplace donc toute heuristique sur les
métadonnées : les autres lecteurs le laissent à `false`. Aucune copie ou
transformation de `Score` ne le perd : le graveur emprunte la partition
(`parts.rs` ne copie que les noms de parties, les plages et la transposition
s'appliquent aux mêmes atomes), et `read206` passe par `read302`.

**Témoin `moonlight.mscx`** : la clef G répétée de la mesure 22 est toujours
dessinée (page 2 inchangée par rapport à l'état de la branche) en petite
taille (0,8). Écart à la référence `moonlight-2.svg` : 0,063 sp en x au bord
gauche de l'encre (125,225 sp contre 125,288 sp depuis le bord de page, soit
118,83 contre 118,89 sp depuis le bord de portée) ; en y, elle est sur la
même ligne de portée que la clef d'en-tête du même système et que la petite
clef de référence (les origines de glyphe coïncident au centième de sp près).
Largeurs des mesures 20 à 22 (JSON de mise en page, page 1, avant / après) :

| Mesure | avant (sp) | après (sp) |
| --- | --- | --- |
| 20 | 46,7881 | 45,6836 |
| 21 | 36,6875 | 35,5830 |
| 22 | 36,1152 | 38,3242 |

La somme reste constante (119,5908 sp) : la largeur de la clef ajoutée à la
mesure 22 est reprise sur les ressorts des mesures 20 et 21 par la
justification. La référence MuseScore, qui aligne la clef à droite dans
`moveRightAlignedSegments` (`horizontalspacing.cpp:634-678`), garde à peu près
les bornes d'avant (largeurs de barres à barres 47,62 / 37,09 / 36,65 sp) :
l'espacement de la clef de fin de mesure est hors de ce lot (§ 129).

**Fichiers du corpus** : sur les 67 pages SVG des 56 fichiers
`tests/corpus/{v3,v4}`, un seul change par rapport à avant la règle :
`v3/moonlight.mscx` page 2 (`moonlight-2.svg`) ; les 66 autres pages sont
identiques octet pour octet. Ce changement est justifié par la référence
`moonlight-2.svg`, qui porte bien la petite clef G en fin de mesure 22 sur la
portée du haut.

Nouveaux tests : `crates/scoretk-engrave/tests/repeated_clef.rs` (clef
répétée en fin de mesure, au milieu, au début non dessinée, fin de partition,
saut de section, rappel refusé, MusicXML répétant `<clef>` : aucune clef
redondante, mais un vrai changement G→F dessiné ; métadonnées seules sans le
champ : rien de dessiné ; lecteurs MuseScore 3.x et 4.x : champ vrai ;
LilyPond avec `\clef` répété : rien de dessiné) ; `empty_staff_headers.rs`
reste inchangé.

**Limites** : l'espacement des clefs au milieu d'une mesure et l'alignement à
droite d'une clef de fin de mesure ne sont pas modifiés (§ 129) ; le rendu
d'une clef répétée en fin de mesure suit le placement séquentiel existant,
d'où la redistribution des largeurs ci-dessus par rapport à la référence ;
le champ `Engraving::draw_repeated_clefs` n'est mis à `true` que par les
lecteurs MuseScore (un MusicXML tenant lieu de source MuseScore reste donc
traité comme un import MusicXML) ; un MusicXML répétant `<clef>` reste sans
clef redondante à l'écran, en écart volontaire avec MuseScore 4.7.4.

## 135. Têtes de note entre parenthèses (`engrave-note-parentheses`, 2026-12-25)

**Règle et sources** (`src/engraving/rendering/score/parenthesislayout.cpp:65-87, 89-172, 280-334, 443-475, 546-572`, `rendering/paddingtable.cpp:300-345`, `rendering/score/horizontalspacing.cpp:1216-1283, 1614-1648, 1700-1724`, `engraving/dom/chord.cpp:81-104, 1301-1325`, `editing/editchord.cpp:37-56, 187-224`, `rw/read410/tread.cpp:3369-3374`, `rw/read400/tread.cpp:3125-3130`, `rw/read206/read206.cpp:1136-1141` de MuseScore Studio 4.7.4). Code : nouveau `crates/scoretk-engrave/src/parenthesis.rs` (commun avec la note auxiliaire des trilles déplacé depuis `trill_cue_note.rs`, sans copie ni changement de son rendu), câblage `atoms.rs`, `layout.rs`, `side_shapes.rs`, `omitted.rs` ; tests `crates/scoretk-engrave/tests/note_parentheses.rs`. — Lecture : les quatre lecteurs remplissent `Note::parentheses` (`read302/chord.rs` pour 2.x via `read206` et 3.x, `read4xx/mod.rs:1929-1934` pour 4.x, `scoretk-musicxml-import/src/pass2.rs:1438-1445` pour `<notehead parentheses="yes">`) et un seul des deux `<Symbol>` suffit (`starts_with("noteheadParenthesis")`), vérifié sur fichiers synthétiques 2.x, 3.x, 4.x et MusicXML. Lecteur 4.6+ incomplet signalé, non corrigé : `<NoteParenGroup>` (`rw/read460/tread.cpp:2560-2561, 3837-3940`) n'est pas lu par `read4xx` ; et la note auxiliaire dans `<Ornament><Chord>` d'un ornement d'accord (témoin `changevisibility.mscx:336`, `rw/read460/tread.cpp:1907-1940` / `tlayout.cpp:4230-4268`) n'est ni lue par `read4xx/notations.rs:108-175` ni portée par `model::Ornament` (seul le trille en `Spanner` l'est) : les exports en dépendent.

- **Groupement.** `Chord::noteParentheses()` contient un `NoteParenthesisInfo` par groupe ; chaque `<Symbol> noteheadParenthesisLeft/Right` d'une note appelle `setParenthesesMode(BOTH)` puis `EditChord::addChordParentheses(chord, {note})`, soit **une paire par note parenthésée**, pas une paire commune aux notes voisines. `mscore` 4.7.4 sur un accord de deux notes voisines à `<Symbol>` (C4–E4 ou C5–E5) trace bien quatre chemins `Parenthesis` (deux paires) ; la paire de la note à ligne supplémentaire s'élargit d'elle-même car la forme parente contient la ligne supplémentaire, et celle de l'autre note reste étroite (`getParentShape` retire les hampes/crochets/arpegès/accords entre crochets/parenthèses mais garde notes, points, altérations et lignes supplémentaires ; `getNoteShape` retire altération, points, parenthèses et laissez-vibrer pour la hauteur). Le pivot ne porte pas le groupement `<NoteParenGroup>`, donc une seule paire par note.
- **Géométrie et tracé.** Pour chaque note visible parenthésée : `startY = haut de la tête − 0,25 sp × mag`, `height = hauteur de la tête + 0,5 sp × mag` (`setChordValues`), `midPointThickness = min(0,2 sp, H^0,33 (sp/sp0)^0,67 mag)` en unités page 1200 dpi et `shoulderWidth = max(0,25 sp mag, 0,2 H^0,95 mag^0,1)` (`createPathAndShape`) ; parenthèse gauche posée par `minHorizontalDistance` contre la forme parente, ajoutée à cette forme, puis parenthèse droite contre l'ensemble ; recentrage des deux lorsque la largeur de la forme parente est inférieure à l'écart interne parenthèse→parenthèse (`paddingtable.cpp:300-345`, double facteur `mag` de `parenthesislayout.cpp:143-146`). Les courbes sont émises comme `ItemKind::Parenthesis` (`Geometry::Curve`) et entrent dans la skyline par `curve_shape::boxes`. Une note cachée (`NoteAtom::hidden`) ne dessine ni ne réserve ses parenthèses (`Note::setVisible` les rend invisibles ; `addToSkyline` faux).
- **Espacement.** À droite, les boîtes de la parenthèse droite entrent dans `side_shapes::right_parts` (nouveau `Part.kind = Parenthesis`, padding `NoteParenPaddingTable` parenthèse→altération) et dans `ink_right`/`max_ink_right` ; à gauche, `parenthesis::left_rects` est comparé aux formes droites du segment précédent par `side_shapes::distance_paren_left` (padding `m_parenBefore` selon le type précédent, table `NoteParenPaddingTable`), avec la formule `barAccidentalDistance` après barre de mesure hors en-tête. La forme de droite repousse ainsi la note suivante et la barre de fin.
- **Mesures.** Sur les témoins (sp, origine x = gauche de portée, y = ligne supérieure ; conversion de la référence par l'espacement des lignes) :

  | témoin | élément | référence | nous | écart |
  |---|---|---:|---:|---:|
  | `layout_elements` (mesure 4) | parenthèse gauche (x, y) | 85,5692 ; −0,3021 | 85,1719 ; −0,2788 | −0,3973 ; +0,0233 |
  | | parenthèse droite (x, y) | 87,4853 ; −0,3021 | 87,0713 ; −0,2788 | −0,4140 ; +0,0233 |
  | | écart parenthèse/tête | 0,2999 / 0,2991 | 0,2969 / 0,2998 | ≤ 0,0030 |
  | | largeur de la mesure avant/après | 18,7309 | 16,9326 / 16,9326 | −1,7983 (préexistant) |
  | `copypaste_parts` (page 1) | parenthèses (gauche/droite, x) | 59,5070 / 62,0287 | 59,0859 / 61,6035 | −0,4211 / −0,4252 |
  | | y | −5,5445 | −5,5444 | +0,0001 |
  | | écart à la tête auxiliaire | 1,2500 / 0,3610 | 1,2454 / 0,3608 | ≤ 0,005 |
  | `changevisibility` (page 1) | parenthèses | 2 tracés | 0 | signalé ci-dessus |

  Les écarts x absolus de `layout_elements` et `copypaste_parts` sont le décalage préexistant de notre grille de mesures (tête principale également à −0,40 sp ou −0,42 sp) ; à l'intérieur de la mesure/accord, les parenthèses sont à ≤ 0,08 sp de la référence (position relative à la barre pour `layout_elements`, à la tête auxiliaire pour `copypaste_parts`). `layout_elements` gagne ses deux parenthèses (mesure 4, avant/après : largeur identique, seuls les deux tracés sont ajoutés) ; `moonlight`, `voiceswitching`, `signe-ornements` et `copypaste_parts` restent identiques octet pour octet avec le layout des parenthèses de têtes désactivé.
- **Tests.** `note_parentheses.rs` (9) : note seule, une note parenthésée dans un accord, deux notes voisines dans un accord (deux paires), deux notes consécutives, altération (dans la paire mais hors hauteur), note pointée (le point reste à l'intérieur), portée réduite à 60 %, note invisible (aucune parenthèse, même page), segment serré repoussé par la parenthèse droite ; `trill_cue_note.rs` (7) et `omitted.rs` (8) passent aussi.

**Limites** : le groupe `<NoteParenGroup>` 4.6+ n'est pas lu et deux notes parenthésées d'un même accord sous ce format seraient traitées comme deux paires si le champ était rempli ; la note auxiliaire dans `<Ornament><Chord>` (témoin `changevisibility`) reste absente faute de champ dans le modèle et de lecture (signalé, non corrigé ici) ; le tracé reste un chemin rempli sans le trait arrondi de largeur 2,89 unités page de MuseScore (même limite que § 125) ; la forme parente réduite aux têtes, points, altérations et lignes supplémentaires omet les paroles, articulations et doigtés ; le recentrage n'est déclenché par aucun témoin (têtes prises en charge plus larges que l'écart interne) ; la formule de barre de mesure n'est appliquée aux parenthèses qu'en l'absence d'en-tête, pour ne pas doubler le décalage préexistant des altérations après en-tête ; les portées réduites gardent la grille x partagée du graveur (les parenthèses suivent l'échelle du staff en largeur/hauteur, mesuré à 0,6).

## 136. Barre des acciaccatures (`engrave-stem-slash`, 2026-12-25)

**Règle et sources** (`src/engraving/rendering/score/chordlayout.cpp:1262-1275, 2712, 3366-3397`, `rendering/score/tlayout.cpp:5214-5285`, `rendering/score/tdraw.cpp:2866-2872`, `rendering/score/horizontalspacing.cpp:1767-1790`, `rendering/paddingtable.cpp:40-53`, `dom/chord.cpp:294`, `style/styledef.cpp:216,240-242,474` de MuseScore Studio 4.7.4). Code : nouveau `crates/scoretk-engrave/src/stem_slash.rs` ; câblage `atoms.rs`, `layout.rs`, `grace.rs`, `grace_beams.rs`, `display.rs`, `omitted.rs` ; `ItemKind::StemSlash` (classe SVG `StemSlash`, comme la référence) ; tests `crates/scoretk-engrave/tests/stem_slash.rs` (5). — Existence : `showStemSlash()` vaut vrai par défaut pour une acciaccatura (`Chord::Chord`, `chord.cpp:294`) et le champ `grace_slash` du modèle est vrai aussi ; la barre est tracée si la condition tient et que l'accord n'est pas un accord ultérieur d'une ligature (`chordlayout.cpp:1266`). L'atome porte désormais `ChordAtom::slash` (câblé aux deux créations d'accords d'agrément et d'accords principaux) ; `omitted.rs` ne signale plus « grace-slash ». — Géométrie : `TLayout::layoutStemSlash` est porté tel quel dans `stem_slash::line` avec les trois branches : crochet (fin à droite de la boîte du crochet), ligature (longueur 2 spatium, angle `stemSlashAngle` ± moitié de l'angle de la ligature, allongement 1,1 si angle obtus, ancres de la ligature en coordonnées page finales), sinon (fin par `rightHang = noteHeadWidth·mag/2 − stem->width()`) ; `startY = pointe de hampe − signe · graceMag · stemSlashPosition · (useStraightNoteFlags || !crochet ? 0,66 : 1)`, `stemWidth = stemSlashThickness · graceMag`. L'hack d'angle `angleIncrease` pour Bravura/Finale Maestro/Gonville (`tlayout.cpp:5254-5257`) ne s'applique pas : seuls les glyphes Leland sont embarqués. — Tracé : `Geometry::Stroke` est la ligne oblique retenue plutôt que `Geometry::Beam` : `Beam` a des bouts verticaux (constante d'épaisseur en y), alors que `Stroke` est un polygone dont les normales aux extrémités donnent un bout plat perpendiculaire au trait ; en SVG, `StemSlash` reçoit `stroke-linecap="butt"` (`PenCapStyle::FlatCap`, `tdraw.cpp:2869-2871`) tandis que `ChordLine` garde `square`. La barre est ajoutée à la liste d'affichage avec `ItemKind::StemSlash` et entre donc dans la skyline par son `bbox` (`tlayout.cpp:5281-5283`, `adjusted(-w/2, -w/2, w, w)`). — Forme et crénage : `grace.rs` ajoute la forme `StemSlash` aux formes de l'accord (branche crochet/ni l'un ni l'autre exacte, branche ligaturée à ligature horizontale au stade des atomes), le padding par défaut de `paddingtable.cpp` (0,1 sp, mis à l'échelle par la moyenne des mags) et le crénage `computeStemSlashKerningType` : collision permise avec les formes du même groupe de ligature de grâces. — Styles : `stemSlashPosition` 2,0 sp, `stemSlashAngle` 40°, `stemSlashThickness` 0,125 sp et `useStraightNoteFlags` faux ajoutés à `StyleSettings` (`set_value`), lus par `PageSpec::from_score_plain` et écrits par `stylewrite.rs` quand ils diffèrent du défaut 4.x ; vérifiés dans `legacy-style-defaults-v{1,2,3,302}.mss` et `migration-*.mss` : aucune de ces clés n'y diffère (v450 les écrit aux mêmes valeurs), donc `style_legacy.rs` reste inchangé ; test `les_champs_de_style_non_standard_survivent_a_l_aller_retour` étendu. — Hampe des grâces : `stem_length_at_least_mag` (`atoms.rs`) prend désormais `intrinsicMag()` en 1/1024 et porte les règles de `StemLayout::calcDefaultStemLength` (`stemlayout.cpp:42-160`) pour `intrinsicMag() < 1` : `stemEndPositionMag = ligne × 2 ∓ defaultStemLength × mag`, extension par `floor`/`ceil` de cette valeur (`:81-83, :99-101`) ; dans `maxReduction` (`:345-397`), la branche `< 1` ne garde que l'exception du crochet traditionnel plafonnée à un quart d'espace et ignore les exceptions des notes normales ; `shortestStem` divise `extraHeight` par `intrinsicMag()` (`:60-63`) ; le facteur ne multiplie que la longueur de hampe, jamais la hauteur de l'accord (`:120`) ; le prolongement vers la ligne médiane (`:122-159`) part de la longueur à l'échelle et `minStaffOverlap(…, isFullSize = false)` (`:162-182`) donne un décalage de lignes de 4 et le recouvrement par défaut 8 (ligne médiane 12 qs en haut, 4 en bas), sans remultiplier le résultat. Les notes normales (`mag = 1024`) gardaient alors leur résultat d'avant, figé par le balayage `lignes −6..=14 × haut/bas × 0..=4 faisceaux × ligaturé/crochet` (420 valeurs) de `atoms::tests` ; le § 139 les aligne sur ces règles et recalcule ce balayage. `tremolos.rs` et `cross_staff.rs` n'appellent `stem_length` que pour les accords normaux ; `grace_beams.rs` garde son `default_length` déjà à l'échelle. — Crochet et ancre des petites notes (second commit) : `TLayout::layoutStem` (`tlayout.cpp:5193-5196`) ajoute `hook->smuflAnchor().y()` (`stemUpNW` en haut, `stemDownSW` en bas, à l'échelle de l'accord) à l'extrémité de la hampe à crochet sans ligature ; `place_chord` ne le faisait alors que pour `own < 1024` (petites notes), en gardant l'origine du crochet à la longueur non ajustée (`Stem::flagPosition`, `dom/stem.cpp:75-78`) ; le § 139 l'étend à toutes les tailles. Pour ces mêmes petites notes, l'ancre de tête est la valeur SMuFL brute `stemUpSE`/`stemDownNW` multipliée par `intrinsicMag()` (`Note::stemUpSE`/`stemDownNW`, `dom/note.cpp:1158-1177`, `EngravingItem::symSmuflAnchor`, `dom/engravingitem.cpp:1830-1833`) : notre constante calibrée 240/1024 sp pour les notes normales donnait 0,052 sp de trop. Les formes de hampe d'`accidentals.rs` et `parenthesis.rs` suivaient la même ancre pour `mag < 1024` ; le § 139 l'étend aussi aux notes normales. Mesure des hampes visibles (sp ; référence produite par `mscore 4.7.4`, avant = tête `8cfc235e` de la branche fusionnée) :

  | témoin (petite note) | référence | avant | après | écart après |
  |---|---:|---:|---:|---:|
  | `linked-ties` (grace8after, ligne médiane, haut) | 2,3324 | 1,9355 | 2,3330 | +0,0006 |
  | `copypaste_parts` (grace32) | 2,8724 | 2,2852 | 2,8721 | −0,0003 |
  | `layout_elements` (acciaccatura) | 2,3052 | 2,2852 | 2,3330 | +0,0278 |
  | `layout_elements` (grace32) | 2,8709 | 2,2852 | 2,8232 | −0,0477 |

  `linked-ties` est en Leland chez MuseScore et tombe à 0,001 sp ; `copypaste_parts` et `layout_elements` (3.x) sont dessinés en Emmentaler par MuseScore, d'où les écarts d'ancre et de crochet sur les deux dernières lignes. La cible 0,02 sp est tenue sur `linked-ties`.

- **Mesure** (`layout_elements.mscx`, mesure 4, page 1 ; référence produite par `env -u LD_LIBRARY_PATH QT_QPA_PLATFORM=offscreen timeout 60 mscore -f -o layout_elements-1.svg tests/corpus/v3/layout_elements.mscx`). Coordonnées en espaces (sp) relatives à l'origine x de la tête de grâce et à la ligne supérieure de portée ; référence `polyline class="StemSlash"` du 4.7.4, nous `path class="StemSlash"` :

  | grandeur | référence | nous | écart |
  |---|---:|---:|---:|
  | début x / tête | 0,4603 | 0,4541 | −0,0062 |
  | début y / ligne supérieure | 1,9303 | 1,9551 | +0,0248 |
  | fin x / tête | 1,5020 | 1,6279 | +0,1260 |
  | fin y / ligne supérieure | 1,0563 | 0,9697 | −0,0866 |
  | longueur Δx, Δy | 1,0417, −0,8740 | 1,1738, −0,9854 | +0,1321, −0,1113 |
  | épaisseur | 0,08756 | 0,08789 | +0,00033 |

  Le début de la barre est à 0,025 sp de la référence (cible 0,1 sp tenue) ; son extrémité est à 0,126 sp en x et 0,087 sp en y. La cause est le crochet de la référence : `layout_elements.mscx` est un fichier 3.01 qui charge `legacy-style-defaults-v3.mss:325` (`<musicalSymbolFont>Emmentaler`), dont le `flag8thUp` référence mesure 0,672 sp à l'échelle de grâce (0,96 sp à taille pleine ; 49,7 px pour 73,89 px par sp), alors que notre `flag8thUp` Leland embarqué mesure 0,809 sp à l'échelle de grâce (`bbox[2] = 1,157 sp` à taille pleine, 0,137 sp de plus). La barre obéit dans les deux moteurs à la règle « fin = bord droit du crochet » (`tlayout.cpp:5258`) : relativement au crochet dessiné, l'écart d'extrémité est nul ; l'écart absolu vient du glyphe de crochet et la largeur de hampe du style 3.x. Les autres glyphes de la mesure restent eux aussi Leland.

- **Limites** : dans ce lot, les notes normales suivaient encore l'ancienne calibration (ancre 240/1024 sp, plafond 2 quarts, pas d'ancre de crochet) ; le § 139 lève cette limite ; l'extrémité de la branche crochet reste à 0,126 sp en x (0,087 sp en y) de la référence SVG de `layout_elements` à cause du crochet Emmentaler de la référence contre Leland chez nous (0,137 sp de largeur de crochet de plus à l'échelle de grâce ; la barre se termine exactement sur le bord droit de notre crochet) ; `useStraightNoteFlags` est lu/écrit et applique bien le facteur 0,66, mais les glyphes `flag*Straight` ne sont pas dans le sous-ensemble SMuFL et le crochet tracé reste le crochet normal ; la propriété 4.x `<showStemSlash>` n'est pas lue par `read4xx` (le défaut acciaccatura et le champ `grace_slash` couvrent les cas lus) ; pour une grâce ligaturée, la forme d'espacement des atomes utilise une ligature horizontale (l'angle réel n'est connu qu'à la pose de la page) : l'écart d'extension est borné par `2 sp · sin(40°) · |sin(b/2)| ≤ 0,643 sp · |b|` pour un angle de ligature `b` en radians (≈0,11 sp pour 10°, ≈0,22 sp pour 20°) ; la branche ligature de la barre elle-même utilise l'angle réel des ancres de la ligature ; les autres `Geometry::Stroke` (lignes d'accord) gardent leur capuchon `square` ; le crénage `ALLOW_COLLISION` de `computeStemSlashKerningType` est approximé au seul groupe de ligature (il ne distingue pas les notes d'un même groupe de ligature).

## 137. Diagrammes d'accords de guitare (`FretDiagram`)

Règle et sources (MuseScore Studio 4.7.4) : géométrie
`TLayout::layoutFretDiagram` (`rendering/score/tlayout.cpp:2399-2527`),
`FretDiagram::mainWidth` (`dom/fret.cpp:263-272`), tracé
`TDraw::draw(const FretDiagram*)` (`rendering/score/tdraw.cpp:1331-1515`),
placement `SystemLayout::layoutFretDiagrams` (`rendering/score/systemlayout.cpp:1090-1167`),
`HarmonyLayout::calculateBoundingRect` (`rendering/score/harmonylayout.cpp:75-173`),
espacement horizontal `isAlwaysKernable` (`rendering/score/horizontalspacing.cpp:1700-1712`)
et `paddingtable.cpp:185-187`, styles `style/styledef.cpp:356-357, 440-462, 513,
1330-1360` et défauts hérités `data/styles/legacy-style-defaults-v{1,2,3,302}.mss`.
Code : nouveau `crates/scoretk-engrave/src/fret_diagram.rs`, géométrie
`Geometry::Line`, `Geometry::Ellipse` et `Geometry::Box` dans
`crates/scoretk-engrave/src/display.rs`, rendus `scoretk-render-svg` et
`scoretk-render-raster`, câblage `atoms.rs`, `layout.rs`, `omitted.rs`,
`scoretk-core/src/model/{fret_diagram,style,style_legacy}.rs`, lecture
`read4xx/fret.rs` et nouveau `read302/fret.rs`, écriture `twrite.rs` et
`stylewrite.rs` ; tests `crates/scoretk-engrave/tests/fret_diagram.rs` (8) et
`omitted.rs` (9).

- **Modèle et lecture.** `FretDiagram` porte `orientation`, `mag` (`<mag>`),
  `show_fingering` (`<fretShowFingering>`), `fingering` (`<fretFingering>`),
  `offset` (`<offset>`) et `visible` (`<visible>`) en plus des cordes,
  frettes, points (types normal, croix, carré, triangle), marqueurs (cercle,
  croix) et barrés. Les défauts du style sont appliqués à la lecture comme
  `FretDiagram::initElementStyle` (`dom/fret.cpp:62-72`) ; `read4xx` lit la
  grille seule (sans `<Harmony>`) et le lecteur 3.x (`read302/fret.rs`, portage
  de `rw/read400/tread.cpp:605-710` et `read410/tread.cpp:805-915`) lit aussi
  l'ancien format `<string no>` à marqueurs ASCII `X`/`O` (témoin
  `layout_elements.mscx:593`) et `<barre>` booléen. Le `<offset>` du
  `<FretDiagram>` reste sur la grille et n'est pas recopié sur l'accord.
  `<fretFrets>` est ignoré avant 4.60 (`style/style.cpp:599-600`) : les
  fichiers 3.x gardent donc 4 frettes malgré `<fretFrets>5</fretFrets>` dans les
  `.mss` hérités (la référence 4.7.4 du témoin a bien quatre frettes). Les
  autres hérités sont relevés dans `style_legacy.rs` : `fretFretSpacing` 0,8,
  `barreLineWidth` 1, `harmonyFretDist` 1 (0,5 en v2) ; `fretY` 1,
  `fretMinDistance` 0,5, `fretStringSpacing` 0,7, `fretNutThickness` 0,3,
  `fretDotSpatiumSize` 0,5 sont communs. Tous les champs ajoutés à
  `StyleSettings` sont lus dans `set_value` et écrits par `stylewrite.rs` ; le
  test `style_round_trip.rs` les couvre. À l'écriture de la grille,
  `write_fret_diagram` compare `frets`, `strings`, `showNut`, `orientation`,
  `mag` et `fretShowFingering` aux valeurs du `StyleSettings` écrit dans le
  même fichier (comme `TWrite::writeProperty`, `rw/write/twrite.cpp:397-448`),
  et non à des constantes : une valeur qui diffère du style est écrite même si
  elle vaut 4, 6, 1 ou `vertical` (test d'aller-retour avec style non standard).
- **Grille sans accord.** Un `<FretDiagram>` sans `<Harmony>` enfant est un
  `Harmony` vide qui porte seulement `fret_diagram` ; le prédicat unique
  `Harmony::has_chord` distingue ce cas d'un accord, y compris quand seuls
  `name`, la fondamentale ou un degré sont remplis. Export MusicXML
  (`segmentHarmonies`, `exportmusicxml.cpp:6672-6700`) : la grille écrit son
  accord enfant, sinon emprunte le dernier `<Harmony>` indépendant du même
  segment et de la même piste (retiré ensuite de la liste), sinon rien ;
  `ExportMusicXml::harmony` (`:9135`) ne produit pas de `<harmony>` vide. Le
  canal « harmony » (`Part::harmonyCount`, `dom/part.cpp:868-891`) n'est créé
  que par une partie portant un accord, pas par une grille seule (MIDI et
  MusicXML). MEI, `.mscx` et l'inventaire ignorent aussi la grille sans accord ;
  ABC et LilyPond ignoraient déjà le texte vide, `lossless.rs` ne touche pas
  aux accords et `mmrest.rs` traite toujours la grille comme un `FretDiagram`
  qui coupe le multi-repos.
- **Géométrie et tracé.** Pour une orientation verticale :
  `sp = 1024 × userMag`, largeur de corde/frette `0,08 sp`, sillet
  `fretNutThickness` (ou largeur de corde si `fretOffset > 0` ou
  `showNut` faux), `stringDist`/`fretDist` du style, marqueur
  `0,8 × stringDist` placé au-dessus du sillet, `dotDiameter`
  `fretDotSpatiumSize`, marge de forme `1,5 × fretDist` au-dessus des cordes.
  La forme est un `Box` de `stringDist × (cordes − 1) + markerSize` sur
  `frets × fretDist + 0,5 × stringLineWidth + 1,5 × fretDist` ; avec
  `fretOffset > 0`, le numéro (frette + 1, suffixe `fretCustomSuffix` si
  `fretUseCustomSuffix`) ajoute `largeur du texte + 0,4 × stringDist` (+
  `0,20 × dotDiameter × barreLineWidth` si un barré touche la corde 0 pour
  `fretNumPos = 0`) à gauche (ou à droite pour `fretNumPos = 1`). Avec
  `fretShowFingering`, la forme est l'union du rectangle de la grille et du
  rectangle d'encre de chaque doigté, avant
  `setPos(…, -(shape.bottom() + fretY))` (`tlayout.cpp:2458-2517`) ; `extent()`
  et la largeur du segment en tiennent compte, tandis que la ligne de base des
  doigtés reste calculée depuis `y + h` de la grille seule (`y + h +
  capHeight + 0,2 × spatium`). Le sillet, les cordes et les frettes sont des
  traits à bouts plats (`Rect`), les points et marqueurs des ellipses pleines
  ou contourées (`stringLineWidth × 1,2`, croix à `× 1,5`), les carrés sont le
  contour `drawRect` centré sur le bord du carré (débordant d'une demi-épaisseur
  de trait sur les quatre côtés, `tdraw.cpp:1397-1399`) et les triangles des
  traits, les barrés droits des traits à bouts ronds de largeur `dotDiameter ×
  barreLineWidth`, et `barreAppearanceSlur` des courbes fermées à deux cubiques
  avec points virtuels (`addDotForDotStyleBarre`), chacune émise une seule fois
  même avec plusieurs barrés. Le numéro et les doigtés sont du texte Edwin
  (limite ci-dessous).
- **Place et écart de portées.** La forme `Box` entre dans la skyline, ce qui
  repousse les portées et systèmes comme les autres signes ; l'autoplacement
  utilise `fretMinDistance` 0,5 sp et `skylineMinHorizontalClearance` contre
  la skyline de la portée (`autoplaceSegmentElement`). L'accord associé est
  posé au-dessus de la forme (`origin.y − harmonyFretDist − nutLineWidth`),
  aligné selon `chordAlignmentToFretboard` (`center` par défaut sur
  `mainWidth / 2`, donc le centre de la tête) puis remonté pour laisser
  `minHarmonyDistance` 0,5 sp entre son encre et le haut de la forme
  (`harmonylayout.cpp:75-173`, `tlayout.cpp:2519-2527`). En `atoms.rs`, la
  forme compte dans la largeur du segment à droite (+ 0,1 sp) et contre les
  formes précédentes à gauche pour la largeur de mesure.
- **Mesures.** Sur `tests/corpus/v3/layout_elements.mscx` (page 0, référence
  4.7.4 `layout_elements-1.svg`) : sillet et cordes à ≤ 0,005 sp de la
  référence en x et ≤ 0,001 sp en y (centres des points, cercles et croix à
  ≤ 0,005 sp), largeur du sillet 3,581 contre 3,581 sp, hauteur de forme 4,440
  contre 4,440 sp. L'écart entre la portée 1 (ligne basse) et la portée 2
  (ligne haute) vaut 11,505 sp chez nous contre 11,595 sp dans MuseScore,
  soit −0,090 sp (sous la cible de 0,1 sp) ; les portées des systèmes suivants
  restent à 6,5 sp comme la référence. Le témoin ne signale plus
  « fret-diagram » dans `omitted_elements`. Tests : coordonnées calculées à
  la main depuis le C++ pour do majeur ouvert (sillet, 6 cordes, 4 frettes,
  3 points, 2 cercles, 1 croix), 5e frette avec barré et numéro (dont croix,
  carré et triangle), doigtés dans la forme et décalage de la grille, boîte
  exacte du point carré, barrés en style liaison (deux tracés distincts, un
  seul par barré), accord au-dessus du diagramme à 0,5 sp du sommet, et poussée
  d'une portée à 1 sp d'écart. `e2e_corpus` reste inchangé après ces
  correctifs.
- **Limites.** Les polices FreeSans des numéros et doigtés ne sont pas
  embarquées : Edwin est utilisé (position et boîte du texte dérivent donc un
  peu de FreeSans) ; les faces grasse/italique et alignements des styles
  `fretDiagramFretNumber*`/`fretDiagramFingering*` ne sont pas lus. L'orientation
  horizontale est tracée par la rotation du C++ (`tdraw.cpp:1335-1339`) :
  `rotate(-90)` puis `translate(-L, 0)`, avec `L = stringDist × (cordes − 1)`,
  donc un point vertical `(x, y)` devient `(y, L − x)` — l'axe des frettes
  horizontal vers la droite, la corde 0 en bas. La forme et le numéro de
  case échangent largeur et hauteur (`tlayout.cpp:2434-2456` : hauteur
  d'encre serrée du numéro au lieu de sa largeur, décalage de forme
  seulement pour `numPos = 1`), le numéro et les doigtés restent droits
  (`tdraw.cpp:1487-1517` : ligne de base du numéro à `L + 0,9 em` pour
  `numPos = 0`, à `−0,2 em` pour `numPos = 1` — ascendante et descendante
  `hhea` de FreeSans —, doigtés à droite de la grille) et `mainWidth` vaut
  `fretDist × frettes` (`fret.cpp:263-272`) ; `fretPlacement` et `fretNumMag`
  (déprécié) sont conservés dans le style mais `TLayout::layoutFretDiagram`
  pose toujours la grille au-dessus. L'espacement horizontal ne reproduit pas la table de
  crénage complète (Harmony/Fret 0,3 sp, Fret/Fret 0,25 sp) : seul le bord droit
  et le chevauchement gauche à 0,1 sp sont réservés. Le rendu raster des bouts
  ronds approche les demi-cercles par un polygone ; le SVG est exact. `<visible>0`
  masque la grille sans être listé ; un `<placement>` propre à la grille n'est
  pas porté dans le modèle.

## 138. Clef de fin de mesure calée à droite (`engrave-end-clef`, 2026-12-25)

**Règle** (`crates/scoretk-engrave/src/clef_spacing.rs`, câblage dans
`atoms.rs`, champ de style dans `scoretk-core/src/model/style.rs`) : un
segment `isRightAligned()` (clef ou respiration, `dom/segment.h:325`) se pose
au x minimal imposé par les formes précédentes, portée par portée
(`HorizontalSpacing::spaceAgainstPreviousSegments`,
`rendering/score/horizontalspacing.cpp:345-412`) ; à la ligne 412 son x n'est
pas celui du curseur. La clef de fin de mesure
(`segment.tick == measure.end_tick()`, strictement après le début) entre
maintenant dans la même branche que la clef de milieu de mesure, avec un état
différé `PendingEndClef` résolu après la boucle des segments. `from_previous`
reçoit aussi les formes des armures et chiffrages de fin qui précèdent la
clef au même tick (`SegmentType::KeySig`/`TimeSig` avant `Clef`,
`dom/segment.h:41-77`) : `sign_right_parts` donne leur bord droit, et
`paddingtable.cpp:140-152` donne KEYSIG→CLEF = TIMESIG→CLEF = 1,0 sp, mis à
l'échelle par la moyenne des magnitudes (0,8 pour la petite clef, 1,0 pour le
signe : 0,9 sp) ; ces couples sont `NON_KERNING` (`isNeverKernable`,
`horizontalspacing.cpp:1600-1606`). Les clefs de début de mesure et de
système, les clefs de milieu de mesure (§ 129) et les fins sans changement ne
sont pas touchées.

**Face à la barre** (`moveRightAlignedSegments`, `horizontalspacing.cpp:
634-678`, et `prevCRSeg->addWidthOffset(-nextSegX + x)`) :
`end_clef_placement` place le bord droit de la clef à
`x = min(xSuivant − minHorizontalDistance(clef, suivant))`, soit ici
`barre − padding`, sans jamais passer à gauche de la borne `R` des formes
précédentes de sa portée ; si `R` dépasse cette position, la barre recule à
`R + padding`. Le padding CLEF→BAR_LINE est `clefBarlineDistance`
(`paddingtable.cpp:123`) multiplié par la moyenne des magnitudes
(`horizontalspacing.cpp:1438-1460`) : 0,5 sp × 0,9 = 0,45 sp pour une petite
clef et une barre. Le segment de clef partage ensuite la base de la barre : sa
largeur propre est nulle et le ressort de l'accord précédent garde toute sa
largeur (équivalent de `width − widthOffset`), donc aucune place n'est
réservée à la clef. `reserve_minimum` garde en revanche le minimum
`(R − xAccordPrécédent) + padding` entre le segment précédent et la clef. Le
champ de style `clef_barline_distance_sp` (`clefBarlineDistance`,
`styledef.cpp:190`) est lu, écrit et testé en aller-retour ; il vaut 0,5 sp par
défaut et 0,18 sp en 1.x (`legacy-style-defaults-v1.mss:102`).
`clefKeyDistance`/`clefTimesigDistance` servent désormais aussi dans
`to_following` (`paddingtable.cpp:124-125`).

**Autres portées.** Chaque portée calcule sa propre borne `R` avec ses seules
formes ; `align_staves` partage ensuite la grille et retient le maximum des
bases. La clef d'une portée peut donc surplomber horizontalement la dernière
note de l'autre portée, sans que celle-ci l'écarte ni n'élargisse la mesure :
seule la barre partagée la borne. Une clef cachée en fin de système
(`courtesy.rs::settle`/`drop_clef`) n'avait déjà plus de place propre, donc
`close_room` ne retire rien et la mesure garde exactement sa largeur sans
clef.

**Mesure** (`moonL.mscx`, Leland, page 2 = `--page 1`, rendu direct contre
`oracle-base17/refs/moonlight-2.svg`, largeurs de barre à barre en sp) :

| mesure | référence 4.7.4 | avant | après | écart après |
|---|---:|---:|---:|---:|
| 20 | 47,697 | 46,596 | **47,701** | +0,004 |
| 21 | 37,092 | 35,866 | **36,971** | −0,121 |
| 22 | 36,652 | 38,979 | **36,769** | +0,117 |

La somme reste 121,440 sp. La petite clef de la mesure 22 (portée du haut) est
ramenée en x local de portée à gauche 118,882 / droite 120,913 sp, contre
118,894 / 120,912 en référence (avant : 118,831 / 120,862, avec l'ancien écart
non mis à l'échelle de 0,5 sp jusqu'à la barre) ; l'écart bord droit de la clef
→ bord gauche de la barre est 0,447 sp contre 0,448 en référence. En retirant
la clef de fin de la mesure 22 du fichier, le nouveau binaire rend exactement
les mêmes largeurs (47,701 / 36,971 / 36,769) : l'écart résiduel de ~0,12 sp
sur les mesures 21–22 n'est pas dû à la clef, il vient de notre espacement /
justification préexistant de ces mesures (cause non identifiée ici, aucune
règle C++ de ce lot ne le porte).

**Tests** (`crates/scoretk-engrave/tests/end_clef.rs`, 5) : une portée avec
clef avant la barre, bord droit à `clefBarlineDistance` × 0,9 = 0,45 sp de la
barre ; deux portées dont une seule change de clef, la clef surplombe la
dernière note de l'autre portée et toutes les barres restent aux mêmes x sans
la clef ; clef cachée en fin de système (rappel refusé), même largeur que sans
clef et aucune petite clef ; clef suivie d'une armure de fin de système
(`Trailer` de `courtesy::prepare`, traitée après la barre) ; armure explicite
de fin avant la clef, KEYSIG→CLEF = 0,9 sp et barre élargie en conséquence.
Les tests `mid_clef_kerning`, `repeated_clef`, `empty_staff_headers`,
`clef_lines`, `clef_octave`, `style_legacy` et `style_round_trip` passent.

**Limites** : les respirations (`SegmentType::Breath`) relèvent de la même
règle C++ (`isRightAligned`) et sont traitées au § 142. Les segments
`KeySigAnnounce`/`TimeSigAnnounce` présents tels quels dans le modèle source ne
sont pas positionnés par cette passe (l'armure/le chiffrage de fin de notre
pipeline sont le `Trailer` de `courtesy.rs`, dessiné après la barre, où la
contrainte de la barre l'emporte aux styles 4.x par défaut ; en 1.x avec
`clefBarlineDistance` 0,18 sp, l'armure pourrait être plus contraignante et
n'est pas consultée) ; les segments de `rtick` nul de la mesure suivante ne
sont pas consultés non plus (ils ne l'emportent pas sur la barre aux styles
par défaut). Les multi-silences gardent leur placement séquentiel actuel
(`mm_end_clef`), et les fins d'armure/chiffrage explicites avant la clef
gardent la borne de `from_previous` sans refaire le `NON_KERNING` vertical
(les deux formes sont supposées se rencontrer verticalement).

## 139. Ancres SMuFL des hampes normales, crochet et appariement de l'oracle (`engrave-stem-anchor`, 2026-12-25)

**Règle et sources** (`src/engraving/rendering/score/tlayout.cpp:5180-5196`, `dom/note.cpp:1163-1175`, `dom/engravingitem.cpp:298-301, 1830-1833`, `dom/hook.cpp:52-55`, `dom/stem.cpp:75-78`, `rendering/score/stemlayout.cpp:345-397` de MuseScore Studio 4.7.4). Code : `crates/scoretk-engrave/src/layout.rs` (`stem_anchor_offset` unique, `glyph_anchor_page_y`, `hook_anchor_offset`, `place_chord`, `plan_beams`), `style.rs` (suppression de `STEM_ANCHOR_OFFSET`), `atoms.rs` (plafond du crochet traditionnel), appelants `accidentals.rs`, `parenthesis.rs`, `grace_beams.rs`, `slur_collisions.rs` ; nouveau test `crates/scoretk-engrave/tests/stem_anchors.rs` (4 tests). — Ancre de tête : `TLayout::layoutStem` place le début de la hampe sur `note->stemUpSE().y()` (hampe montante) ou `note->stemDownNW().y()` (hampe descendante) ; `Note::stemUpSE` / `stemDownNW` passent par `EngravingItem::symSmuflAnchor`, qui multiplie l'ancre de la police par `magS()` (magnitude intrinsèque et spatium). Une seule fonction `stem_anchor_offset(head, up, own)` lit l'ancre SMuFL réelle du glyphe de tête (y SMuFL vers le haut changé de signe, multiplié par `own/1024`) pour toutes les tailles ; l'ancienne constante calibrée `STEM_ANCHOR_OFFSET` 240/1024 sp et `small_stem_anchor_offset` sont supprimées, et tous les appelants sont alignés (formes d'accidentals et de parenthèses, collisions de liaisons, ligatures de grâces et `plan_beams`). Leland `noteheadBlack` : `stemUpSE` = 40 unités = 0,16 sp (3,5 − 0,16 = 3,34 sp) et `stemDownNW` = −42 unités = 0,168 sp (3,5 − 0,168 = 3,332 sp) ; `noteheadXBlack` (tête en croix) = ±106 unités = ±0,424 sp. — Crochet : `y2 += hook->smuflAnchor().y()` si crochet et pas de ligature (`tlayout.cpp:5192-5196`) pour toutes les tailles ; `Hook::smuflAnchor` lit `stemUpNW` (montante) / `stemDownSW` (descendante) et le résultat est multiplié par la magnitude intrinsèque ; Leland `flag8thUp` `stemUpNW` = −2 unités → +2/250 = +0,008 sp en y page, `flag8thDown` `stemDownSW` = 1 unité → −0,004 sp. L'origine du crochet reste à la longueur non ajustée (`Stem::flagPosition`, `dom/stem.cpp:75-78`). — Plafond de réduction : `StemLayout::maxReduction` (`stemlayout.cpp:390-391`) plafonne la réduction à 1 quart d'espace avec un crochet traditionnel aussi pour les notes normales (l'ancienne valeur 2 compensait l'ancre et le crochet faux) ; la branche `< 1` garde le même plafond. Le balayage normal de `atoms::tests` est recalculé depuis le C++ : 88 entrées à crochet hors portée passent de 3072 à 3328 (13 quarts = 3,25 sp au lieu de 3,0 sp), les autres sont inchangées ; aucun autre test de `scoretk-engrave` ne change de valeur attendue. Les nouveaux tests calculés à la main depuis le C++ (noire montante/descendante 3420/3412 unités = 3,34/3,332 sp, tête en croix 3150 = 3,076 sp, croches à crochet au milieu 3156/3152 et hors portée 3924/3408, origine du crochet à la longueur non ajustée) échouaient avant : l'ancienne ancre donnait 3344 pour la noire, le crochet n'était pas allongé pour les notes normales et le plafond était à 2 quarts. — Oracle : `scripts/oracle/engrave/compare.py` apparie désormais les hampes de `stem_length` par les deux axes (`(dx² + dy²)` via `pair_by_nearest`, comme la boucle `Note`/`Stem`/`BarLine`) et non plus par `|dy|` seul, qui échangeait deux hampes de même hauteur et de longueurs différentes ; test `StemPairingTest.test_same_height_stems_are_paired_by_both_axes` dans `scripts/oracle/engrave/test_compare.py` (deux hampes de même ordonnée et de longueurs 4 et 2 sp, listées en ordre inverse : 0/2 avant, 2/2 après) ; aucune autre mesure de l'oracle n'est modifiée. — Mesure : références SVG Leland déjà rendues (`oracle-leland/refs`, MuseScore 4.7.4) ; longueurs de hampe appariées par les deux axes, `exact` = |Δ| ≤ 0,002 sp, `tol` = |Δ| ≤ 0,1 sp, `|Δ|moy` en sp :

  | témoin | hampes | exact avant → après | tol avant → après | |Δ|moy avant → après |
  |---|---:|---:|---:|---:|
  | `dynamics` | 20 | 0 → 20 | 20 → 20 | 0,0663 → 0,0001 |
  | `change` | 32 | 0 → 32 | 32 → 32 | 0,0665 → 0,0001 |
  | `signe-articulations` | 54 | 0 → 46 | 46 → 47 | 0,1210 → 0,0647 |
  | `voices` | 50 | 0 → 50 | 50 → 50 | 0,0683 → 0,0001 |
  | `voiceswitching` | 62 | 0 → 42 | 40 → 43 | 0,1328 → 0,0819 |
  | `changevisibility` | 13 | 3 → 9 | 8 → 9 | 0,1424 → 0,1155 |
  | `layout_elements` | 34 | 1 → 20 | 26 → 26 | 0,1857 → 0,1416 |

  Sur `changevisibility`, les quatre hampes à crochet tombent exactement sur la référence après (3,332 sp pour les trois croches à crochet, 5,082 sp pour la hampe hors portée, contre 3,266 et 4,766 avant). Sur `voiceswitching`, la nouvelle ancre de la note intérieure dans `plan_beams` change la décision de dégagement de cinq hampes intérieures de la page 0 (x ≈ 5,86, 30,12, 34,09, 72,31 et 86,53 sp) : trois rejoignent exactement la référence, deux gardent un écart de 0,25 sp (hampes ligaturées, hors lot). L'empreinte de la page 0 de `v3/voices.mscx` (`EXPECTED_PAGE0_FNV1A`) passe de `b8f377812d4b6157` à `95baa360fad1daf1` (mise à jour dans `crates/scoretk-ffi/tests/abi.rs`, `docs/agents/ffi.md`, `scripts/test-ffi-android.sh`). — **Limites** : les hampes ligaturées (leur hauteur, 0,25 sp d'écart) restent hors de ce lot ; les écarts résiduels des témoins ci-dessus sont des hampes ligaturées ou d'autres règles, pas l'ancre de tête ni le crochet ; `grace_beams::default_length` lit l'ancre à magnitude 1 puisque `extraHeight` divise par `intrinsicMag()` (`stemlayout.cpp:67-69`), et les collisions de l'ossature synthétique de `slur_collisions` suivent la magnitude intrinsèque.

## 140. Ligatures : ancres et pentes portées depuis `BeamTremoloLayout::calculateAnchors` (`engrave-beam-anchors`, 2026-12-25)

**Règle et sources** (`src/engraving/rendering/score/beamtremololayout.cpp:102-289, 331-544, 591-782, 1061-1282`, `rendering/score/stemlayout.cpp:42-206`, `dom/beam.cpp`, `rendering/score/beamlayout.cpp:1165-1345, 247-290` de MuseScore Studio 4.7.4). Code : nouveau `crates/scoretk-engrave/src/beam_anchors.rs` ; `layout.rs` n'a plus que l'appel (`calculate_anchors`) et le tracé ; `atoms.rs` expose `min_staff_overlap` et complète `calcDefaultStemLength` ; `strokes.rs`/`PageSpec` lisent `useWideBeams` (`styledef.cpp:257`, défaut 4.x faux, absent des défauts hérités v1-v3/v302), champ ajouté à `StyleSettings` (`set_value`, `stylewrite.rs`, `style_round_trip.rs`) ; `cross_staff.rs` et `tremolos.rs` adaptés au déplacement des constantes.

- **Déplacement pur** : `is_valid_beam_position`, `get_outer_beam_pos_offset`, `find_valid_beam_offset`, `set_valid_beam_positions`, `max_beam_slope` (et `is_beam_inside_staff`, `is_64th_beam_exception`, `MAX_SLOPES`, `MIN_STEM_LENGTHS`) sont dans `beam_anchors.rs` sous leurs noms et dans l'ordre du C++. `max_beam_slope` compare désormais la largeur en unités fixes aux seuils du C++ (7,5 sp et non 7 sp) ; `set_valid_beam_positions` parcourt `ldata->elements` dans la branche plate au lieu des deux seuls compteurs extrêmes.
- **Ancres** (`chordBeamAnchorX`/`Y`, `:1293-1366`) : l'ancre verticale est `note + defaultStemLength * upValue - beamWidth / 2 * upValue`, au milieu de la ligature, une demi-épaisseur en deçà du bout de hampe (l'ancien `inset` tremolo seul est remplacé pour toutes les ligatures). Les positions sont en quarts d'espace entiers (`dictator`/`pointer`), avec `round` demi vers l'extérieur ; la conversion en fixe se fait à la fin (`QS = SP / 4`). La note d'ancre est `downNote` pour une hampe montante et `upNote` pour une descendante ; la note de pente au contraire est `upNote` (montante) ou `downNote` (descendante).
- **Pente** (`getTargetStaffLine`, `computeDesiredSlant`, `getSlopeConstraint`, `getMaxSlope`) : `targetLine` vient de `StemLayout::minStaffOverlap` (`atoms::min_staff_overlap`, réutilisé), avec `+1` en montant et `-1` en descendant ; les notes intérieures extrêmes forcent le plat ou `SMALL_SLOPE` (0,25 sp) ; la pente est bornée par l'intervalle (`_maxSlopes`) et par la largeur (`getMaxSlope`). `addMiddleLineSlant` et `add8thSpaceSlant` sont portées, cette dernière modifiant l'ancre du côté dictateur de ±0,125 sp et `beamDist` de 0,0625 sp ; le niveau des ligatures secondaires suit ce `beamDist` au lieu de la constante 0,75 sp.
- **Raccourcissement et collisions** : `offsetBeamWithAnchorShortening` (`:213-289`), avec `fourBeamException`, les bornes `minStemLengths` et `targetLine`, remplace le décalage d'une épaisseur de ligature à plat ; `offsetBeamToRemoveCollisions` (`:102-211`) compare l'ancre `Middle` de chaque accord intérieur (et non la note), applique `sameLineException` aux extrémités (y compris le cas à trois accords), et pour un écart d'un quart d'espace ne fait avancer que le dictateur. `offsetBeamToRemoveCollisions` et les boucles de `setValidBeamPositions` gardent un garde-fou fini (4096 itérations) sur entrée malformée ; les ajustements restent sous la condition `endAnchor.x > startAnchor.x`.
- **Pentes finales** : `setValidBeamPositions` puis `addMiddleLineSlant` ; `add8thSpaceSlant` s'applique aux triples croches plates réglées sur la ligne cible. `add8thSpaceSlant` et `addMiddleLineSlant` sont dans l'ordre du C++.
- **`defaultStemLength` réutilisé** : `atoms::min_staff_overlap` (`stemlayout.cpp:162-183`) est extrait de `stem_length_at_least_mag` ; `stemOpticalAdjustment` (`:399-413`, réduction d'un quart d'espace pour un accord à une ou deux hampes dont le bout tombe sur une ligne paire) et `calc4BeamsException` (`:473-491`) sont ajoutés au portage existant. Les 18 entrées du balayage `atoms::tests` qui changent (12 par l'ajustement optique, 6 par l'exception des 4 hampes) sont recalculées depuis le C++ ; `tremolos.rs` ne refait plus l'ajustement optique en double.
- **Tremolos et grâces** : les trémolos à deux accords passent par `calculate_anchors` ; `tremolos::anchor_x` garde ses abscisses historiques (test `tremolos` inchangé) et `pair_strokes` trace ses niveaux. `grace_beams.rs` (petites notes) reste son propre portage ; ses tests et ses résultats ne changent pas.

**Mesure** : longueurs de hampes triées comparées aux références `oracle-leland/refs` (Leland des deux côtés), seuil 0,1 sp, `n/total` dans le seuil (écart nul indiqué par le maximum) :

| témoin | page | avant | après | écart max après |
| --- | ---: | ---: | ---: | ---: |
| `beamStemDir` | 1 | 0/8 | 8/8 | 0,000 |
| `barlinedelete` | 1 | 9/9 | 9/9 | 0,000 |
| `signe-centrage` | 1 | 56/56 | 56/56 | 0,000 |
| `testTuplets8` | 1 | 4/21 | 21/21 | 0,001 |
| `moonlight` | 1 | 8/156 | 156/156 | 0,012 |
| `moonlight` | 2 | 48/227 | 198/227 | 1,753 |
| `moonlight` | 3 | 27/180 | 167/180 | 0,234 |
| `moonlight` | 4 | 36/232 | 209/232 | 0,252 |
| `moonlight` | 5 | 222/225 (pages) | 222/225 | — |
| `voices` | 1 | 50/50 | 50/50 | 0,000 |
| `voiceswitching` | 1 | 42/62 | 61/62 | 0,324 |
| `Beam-CrossM1` | 1 | 4/9 | 9/9 | 0,001 |
| `signe-arpeges` | 1 | 25/25 | 25/25 | 0,001 |

`signe-tremolos` n'existe ni dans `tests/corpus`, ni dans `scripts/oracle/engrave/signes`, ni dans `oracle-leland/refs` : non mesuré. Les écarts résiduels de `moonlight` 2–4 sont des ligatures **modifiées à la main** (`<Fragment>` des mesures 11, 30 et 34, non conservées par le modèle), des ligatures entre portées (`calculateAnchorsCross`/`cross_staff.rs`, mesures 22 et 29, hors de ce lot), et pour `moonlight` 4–5 un décalage préexistant de rupture de page (6 pages chez nous contre 5 dans la référence, mesures 41–48 décalées) ; `voiceswitching` garde une hampe à tête `plus` hors ligature (ancre de tête) de 0,324 sp. Les tests `beam_*`, `beamlet`, `beamside`, `cross_staff`, `tremolos`, `grace_beams`, `tuplet*` et `satb_syllabic_beams` passent sans modification d'attendu. Nouveaux tests : `crates/scoretk-engrave/tests/beam_anchors.rs` (9 tests, valeurs calculées à la main depuis le C++ : ligatures plates montantes et descendantes, pente 1 quart et pente pleine de 4 quarts, note intérieure extrême, `SMALL_SLOPE`, notes très hors portée et `addMiddleLineSlant`, doubles et triples croches avec espacement des niveaux). Les 9 échouent sur l'état antérieur (§ 139, commit `9518642d`) : par exemple la ligature plate montante donne -1,0 sp avant au lieu de -0,75 sp, la pente 1 quart -0,5 sp au lieu de 0,25 sp, et les triples croches -9 quarts d'espace (-2,25 sp) au lieu de -7 quarts (-1,75 sp).

**Limites** : la tablature n'est pas portée ; les ancres horizontales d'un silence restent `event.x` au lieu du bord de glyphe de `chordBeamAnchorX` ; `<Beam><noSlope>` et `<Beam><userModified>`/`<Fragment>` ne sont pas lus par le modèle, donc `noSlope()` reste faux et les ligatures modifiées à la main sont recalculées ; `useWideBeams` est lu dans `Strokes` et pilote `beam_spacing`/`beamDist` du calcul d'ancre et des segments de ligature, mais `tremolos::pair_strokes`, `grace_beams` et `cross_staff` gardent encore leur constante `BEAM_DIST` de 0,75 sp ; les ligatures entre portées restent dans `cross_staff.rs` (hors calcul d'ancre simple) ; les boucles de `calculate_anchors` sont bornées par `LOOP_GUARD` pour une entrée malformée.

## 141. Écart entre l'en-tête de système et le premier accord (`engrave-header-gap`, 2026-12-25)

**Règle** (`crates/scoretk-engrave/src/header_gap.rs`, câblage dans `atoms.rs`,
`breaking.rs` et `start_repeat.rs`) : `HorizontalSpacing::minHorizontalDistance`
(`rendering/score/horizontalspacing.cpp:1294-1362`) place le premier
accord/rest après le dernier segment d'en-tête à
`w = max(ww, f->minRight() + systemHeaderDistance)` (ou
`systemHeaderTimeSigDistance` après une métrique), puis applique
`diff = w - f->minRight() - ns->minLeft()` et, si `diff < 1,5 sp`, augmente
`w` de `1,5 sp - diff` (`:1356-1362`). L'écart en-tête → **origine** du
segment vaut donc au moins `minLeft + 1,5 sp`, et la table de crénage
(`paddingtable.cpp:116-160`) ajoute `minLeft + padding` quand la forme déborde
à gauche. `Segment::minLeft` (`dom/segment.cpp:2771-2782`) est le maximum sur
toutes les portées de l'étendue gauche de la forme du premier segment : têtes
centrées (`centreChords`, `chordlayout.cpp:1817-1881`), altérations et
parenthèses, lignes supplémentaires, hampes, petites notes, arpèges et lignes
d'accord. `header_gap::segment_left` réutilise les formes déjà calculées
(`clef_spacing::following_left_parts`, `side_shapes`, `arpeggios::extent`,
`chord_lines::left_rect`) ; `header_gap::header_to_origin_gap` est l'unique
fonction d'écart, appelée par le premier système (`atoms.rs`, réserve
`min_deficit`) et par l'en-tête régénéré (`generated_header` / `breaking.rs`).
Pour un système ultérieur qui conserve une métrique source au début de la
mesure, l'écart après cette métrique est recalculé de la même façon
(`chord_extra`).

**Coordonnées.** L'atome garde pour x le bord gauche de l'encre ; l'origine du
segment (`segment_bases`) est `x - shape_left`. Une tête large (ronde) est
centrée sur la largeur nominale (`centreChords`, `chordlayout.cpp:1817-1881`,
branche montante et descendante) : son encre commence à
`origine − (largeur ronde − largeur noire)/2`, soit −98 unités fixes ; le x
d'encre est donc dérivé de l'origine, jamais l'inverse. `align_staves`
n'applique plus le décalage de grille à la clef d'en-tête initiale (une
largeur de clef F contre G décalait la clef de 99 unités).

**Portées.** `header_gap::prepare_system_headers` combine, avant de poser le
segment, la géométrie d'en-tête de toutes les portées : x commun de l'armure
(le plus à droite), plus grande largeur d'armure, bord droit maximal de
l'en-tête, et plus grand `minLeft` de la forme du premier accord/rest. Pour le
premier système, `align_staves` conserve l'étendue de chaque portée depuis la
base de l'en-tête alignée, ce qui revient au même maximum ; les deux portées
reçoivent la même origine, chaque portée gardant son propre décalage d'encre.

**Style.** `arpeggioNoteDistance` vaut 0,4 sp en 4.7.4 (`styledef.cpp:551`)
mais les fichiers d'héritage 1.x–3.02 écrivent la faute d'avant 4.4
`ArpeggioNoteDistance` à 0,5 sp (`legacy-style-defaults-v{1,2,3}.mss:315`,
`v302.mss:342` ; `style/style.cpp:429-430`). Le champ
`arpeggio_note_distance_sp` est lu (les deux graphies), écrit, testé en
aller-retour et transmis à `arpeggios.rs` (via `PageSpec` et `ShapeStyle`).

**Mesure** (Leland, comparaison `entete.py` avant/après, en sp ; une ligne par
portée de système) :

| témoin | avant | après |
|---|---:|---:|
| `barline01`, `timesig-09`, `repeat01`, `undoResequenceMeasure`, `testHarmony6`, `dynamics_niente` (ronde en tête de système) | +0,10 | 0,00 |
| `moonlight` 1–4 (systèmes suivants, rondes, altérations, arpèges) | +0,10 / −0,10 | 0,00 (sauf portées 4/5 page 2 : −0,20, liaison pendante hors périmètre) |
| `changevisibility`, `voices` portées 3/5, `signe-arpeges`, `testChordSymbols` (altération / arpège) | −0,10 / −0,20 | 0,00 |
| `layout_elements` portées 2/3 (arpège + métrique source) | −0,60 | 0,00 |
| première clef de `tenuto_accent`, `beamStemDir`, `grace`, `clef-1`, `moonlight`, `voices`, `signe-centrage`, `signe-portees-croisees` | +0,10 | 0,00 |

Témoins déjà justes inchangés : `barline01` (clef/métrique), `keysig_78216`,
`testMultiInstrumentPart3` (aux artefacts de classe « key/acc ABSENT » près).
Restent hors de ce lot : `beamStemDir` systèmes suivants (−0,05),
`copypastesymbollist-lyrics` (+0,10), `testLocalTimesig1` (−0,10), `voices`
portées 0/2 (métrique +0,09, note +0,09) et portées 1/4 (−0,15 / −0,22, note
loin dans la mesure), `layout_elements` portées 0/1 (inchangées). L'empreinte
de page 0 de `v3/voices.mscx` dans `scoretk-ffi` passe de
`0xb8f377812d4b6157` à `0xd5b4c4bf2d4095e2` (constante non modifiée).

**Tests** (`crates/scoretk-engrave/tests/header_gap.rs`, 12) : noire simple
après métrique (2,0 sp) et clef (2,5 sp) ; altération après métrique (bord
gauche à 1,5 sp) et après armure (1,6 sp) ; arpège après métrique et après
métrique source d'un en-tête régénéré (1,5 sp) ; ronde après métrique, clef et
armure, montante et descendante (centrage −98) ; ronde d'un système généré ;
système à deux portées partageant l'origine avec une ronde ou une altération,
en premier système et en en-tête généré ; clefs initiales restant à
`clefLeftMargin`. Les tests existants `empty_staff_headers`, `repeated_clef`,
`clef_lines`, `clef_octave`, `start_repeat` et `style_round_trip` passent ;
`an_empty_staff_advances_by_the_shared_segment_width` et
`a_measure_rest_in_12_8_lasts_the_whole_measure` sont recalculés depuis
`chordRestSegmentNaturalWidth` (`horizontalspacing.cpp:730-745`) : le centrage
déplace l'encre dans le segment, pas l'origine partagée ni la largeur de
mesure.

**Limites** : `Segment::minLeft` est approché par les formes déjà portées, sans
les articulations/points d'orgue (exclus par le C++) ni les lignes de glissando
ou les portées d'arpège multiples (le modèle n'a pas `<span>`). Le partage du
premier système s'appuie sur les écarts par portée conservés par
`align_staves` (équivalent au maximum de `minLeft` tant que la fonction d'écart
est monotone). La liaison pendante de début de système
(`computeHangingLineWidth`, `:1826-1935`) reste à traiter. La barre de reprise
initiale (`start_repeat.rs`) n'est pas modifiée.

## 142. Respirations calées à droite et arpège après un en-tête ou une barre (engrave-breath-spacing, 2026-12-25)

**Règle** (`crates/scoretk-engrave/src/right_aligned.rs`, câblage dans
`atoms.rs`, `layout.rs` inchangé en hauteur) :

- **Boîte alignée à droite générique** : `ClefBox` (petite clef) et
  `RightAlignedBox::breath` partagent la même mécanique de
  `Segment::isRightAligned` (`dom/segment.h:325`, clef **et** respiration).
  La forme d'une respiration est celle de `TLayout::layoutBreath`
  (`tlayout.cpp:1475-1503`) : `symBbox` du glyphe, `posX = -bbox.right()`
  (bord droit sur le x du segment), `posY` à `-0,5 sp` au-dessus, `+0,5 sp +
  hauteur` au-dessous, ou `hauteur / 2` pour une césure (`Breath::isCaesura`,
  `dom/breath.cpp:39-50`). Elle est mise dans `following_left_parts` et
  `to_following` comme toute boîte alignée à droite.
- **Espacement** (`minHorizontalDistance`, `horizontalspacing.cpp:1216-1283`) :
  la table `paddingtable.cpp:176-180` met **1,0 sp** entre BREATH et tout
  élément, dans les deux sens ; les lignes suivantes la réécrivent pour
  CHORDLINE (0,35 sp, `:190-195`), LYRICS, STEM (= NOTE), ARTICULATION et
  FERMATA (0,35 sp, `:255-265`). `computePadding` (`:1438-1460`) multiplie
  par la moyenne des magnitudes (`(mag1 + mag2) / 2`, plancher
  `absoluteMinPadding` 0,1 sp, `:1218`) ; une parenthèse passe par
  `ParenthesisLayout::computeParenthesisPadding`. `computeKerning`
  (`:1614-1634`) : même voix et deux éléments de
  `isSameVoiceKerningLimited` (NOTE, NOTEDOT, REST, STEM, CHORDLINE, BREATH,
  `:1648-1663`) → `NON_KERNING`, donc le padding de 1,0 sp s'applique même
  sans recouvrement vertical ; BAR_LINE, KEYSIG et TIMESIG (non au-dessus)
  sont `NON_KERNING` (`isNeverKernable`, `:1665-1683`) ; les autres couples
  sont `KERNING` par défaut (`doComputeKerningType`, `:1700-1726`) et ne
  prennent le padding que si les boîtes se recouvrent verticalement (ou une
  largeur nulle). Une respiration est calée par `spaceAgainstPreviousSegments`
  (`:327-412`) puis `moveRightAlignedSegments` (`:634-678`) : bord droit au
  moins à `max(prev.right)`, puis bord droit à `suivant.x −
  minHorizontalDistance(respiration, suivant)` (note, silence, clef de fin,
  barre de mesure), la barre reculant si la borne précédente dépasse sa place
  naturelle.
- **Placement différé** : comme `PendingClef`, un `PendingRightAligned`
  générique porte la cible (`Clef` = origine d'un `Atom`, `Breath` = x du
  `DirectionAtom`, bord droit du glyphe) et résout au `ChordRest` suivant par
  `to_following` ; au bord de mesure `PendingEndRightAligned` cale la clef de
  fin (0,45 sp = `clefBarlineDistance` × 0,9 avant la barre) ou la respiration
  (1,0 sp = `BREATH -> BAR_LINE`) contre la barre, en élargissant la mesure si
  la borne précédente l'exige. Une respiration stockée par les lecteurs au
  tick de début de la mesure suivante est traitée à la fin de la mesure
  précédente, comme le fait le lecteur C++ (`rw/read400/read400.cpp:705-713`).
- **Arpège après un en-tête ou une barre en cours de système** :
  `chordlayout.cpp:3376-3410` met l'arpège dans la forme de l'accord ; son
  bord gauche est à `extent(event)` (`arpeggios.rs`) à gauche de l'origine de
  l'accord. `next_element_after` distingue désormais `NextElement::Arpeggio`
  quand le prochain `ChordRest` porte un arpège visible : après un temps ou
  une armure le padding est `TIMESIG/KEYSIG -> ARPEGGIO = 1,35 sp`
  (`paddingtable.cpp:146,150`), après une clef ou une barre
  `CLEF/BAR_LINE -> ARPEGGIO = 0,65 sp` (`:120,131`), et la distance à
  l'origine de l'accord ajoute `extent`. Pour un en-tête déjà placé par
  `header_state` (padding note/rest), `header_arpeggio_delta` corrige
  l'écart de padding ; pour une barre, la formule existante
  `BAR_PADDING + extent - barNoteDistance` s'applique ; pour une clef
  alignée à droite, l'arpège est dans `following_left_parts` et le padding
  CLEF→ARPEGGIO est mis à l'échelle par les magnitudes (0,65 sp × 0,9 =
  0,585 sp pour la petite clef). L'arpège → note garde
  `arpeggioNoteDistance` (0,4 sp) de `arpeggios.rs`.

**Mesures** (`copypaste_parts.mscx`, Leland, largeur naturelle, page 1,
référence 4.7.4 / après correction) : en positions absolues depuis le début
du système (staff à l'origine), la fin de la métrique 3/4, l'accord arpégé
(bord gauche des têtes) et la note après la césure passent de
`(8,12 ; 9,92 ; 13,42)` à `(33,590 ; 35,992 ; 40,764)` contre
`(33,596 ; 36,001 ; 40,773)` en référence (soit `8,119 ; 10,521 ; 15,293`
depuis le début de la mesure 2, contre `8,118 ; 10,523 ; 15,295`). Écarts :
`métrique → arpège = 1,344 / 1,348 sp`, `arpège → tête = 1,058 / 1,057 sp`,
`tête précédente → césure = 1,005 / 0,999 sp`, `césure → note = 0,994 /
0,999 sp`. Les largeurs des six mesures sont `25,472 / 24,294 / 25,705 /
11,148 / 11,148 / 13,774` contre `25,478 / 24,300 / 25,715 / 11,152 /
11,152 / 13,775` (écart ≤ 0,011 sp) et la coupure est à nouveau `5 + 1`
mesures comme en référence (la mesure trop étroite de 1,88 sp décalait la
coupure à `6`). `layout_elements.mscx` (`breathMarkTick` avant un silence) :
`note → respiration = 1,001 / 0,999 sp`, `respiration → silence =
1,014 / 0,999 sp` (la hauteur du `breathMarkTick` était déjà conforme ;
pour `caesuraCurved`, l'autoplace des directions existant la remonte
au-dessus de la portée, hors de ce lot).

**Tests** : `crates/scoretk-engrave/tests/breath_spacing.rs` (5) : césure
entre deux noires à la même hauteur (1,0 + largeur + 1,0 = 3,472 sp), virgule
au-dessus de la portée sans recouvrement vertical, respiration avant un
silence, respiration avant la barre de mesure (mesure élargie), portée
voisine sans respiration alignée sur la note suivante. Chaque test échoue
avant la correction (la respiration ne réservait aucune place et n'était
pas calée à droite). `crates/scoretk-engrave/tests/arpeggio_header_gap.rs`
(6) : arpège après métrique (1,35 sp), armure (1,35 sp), clef (0,65 sp),
barre (0,65 sp), plus clef de milieu de mesure (0,585 sp mis à l'échelle) et
métrique en milieu de mesure (1,35 sp). Les tests existants
`directions_breath`, `directions_breath_fallback`, `end_clef`,
`mid_clef_kerning` et `arpeggios` passent.

**Limites** : `from_previous` d'une respiration ne consulte que les formes
droites des accords/silences précédents de sa portée (`last_parts`), pas les
armures, clefs ou barres précédentes ; une respiration suivie d'une clef de
fin alignée à droite est calée contre la barre comme la clef (les deux
segments alignés à droite ne se bornent pas l'un l'autre) ; les
articulations/fermata dans la forme de la respiration ne sont pas portées
par `side_shapes` ; `chantCaesura` et les respirations portées par un accord
(articulation du modèle) restent hors périmètre ; l'en-tête de système
(`header_to_chord_gap`, § 141) n'est pas modifié et l'arpège après un
en-tête de système garde la formule existante ; la hauteur de la césure
reste soumise à l'autoplace global des directions (`layout.rs`), non
modifié ici.

## 143. Hauteur des respirations (`engrave-breath-height`, 2026-12-26)

**Règle** : position fixe (jamais autoplacée) ; la forme rejoint la skyline
avant les autres directions, qui doivent l'éviter.

**C++** : `TLayout::layoutBreath` (`tlayout.cpp:1475-1503`) : césure centrée
sur sa demi-hauteur (`posY = symHeight/2`), virgule à `±0,5 sp` (+ hauteur sous
la portée), `posX = -bbox.right()`, offset utilisateur ajouté
(`engravingitem.h:680`). `MeasureLayout::layoutMeasure`
(`measurelayout.cpp:1085-1092`) : pas d'autoplace. `SystemLayout::createSkylines`
(`systemlayout.cpp:1641-1694`) : forme fixe ajoutée à la skyline avant les
directions. `Breath::mag` (`dom/breath.cpp:81-85`).

**Implémentation** : `crates/scoretk-engrave/src/breath.rs` (calcul) ;
`layout.rs` émet les `Breath` en priorité `-2`, saute l'autoplace, garde la
forme dans la skyline.

**Tests** : `breath_height.rs` (6) : césure centrée sur la ligne supérieure,
insensible à une note haute, virgule ±0,5 sp, offset utilisateur, dynamique
repoussée par la skyline. `directions_breath_fallback` ajusté (césure centrée
sur le bord, non dégagée, cf. `tlayout.cpp:1485-1491/1475-1503`).

**Limites** : `chantCaesura` non distingué (mappé `caesuraSingleStroke`) ;
branche Emmentaler de `tlayout.cpp` non portée (Leland).

## 144. Branche polyrythmique du ressort de durée ; largeur minimale de mesure
(`engrave-polyrhythm`, 2026-12-25)

**Polyrythmie** (`crates/scoretk-engrave/src/inactive_segments.rs`, câblage
`atoms.rs`) — `HorizontalSpacing::computeSegmentDurationStretch`
(`rendering/score/horizontalspacing.cpp:748-781`) : pour **tout** segment
`ChordRest`, `segTicks = curSeg->ticks()`, `shortestCR = shortestChordRest()`,
`prevShortestCR = prevSeg ? prevSeg->shortestChordRest() : 0` ; si
`shortestCR == segTicks`, `durationStretchForTicks(slope, segTicks)` ; sinon
`durationStretchForTicks(slope, prevShortestCR) * segTicks / prevShortestCR`
quand le segment précédent (`prev(SegmentType::ChordRest)`, dans la mesure,
segments sautés exclus) n'est pas adjacent (`prevShortestCR != prevSeg->ticks()`)
et que `prevShortestCR < shortestCR`, sinon
`durationStretchForTicks(slope, shortestCR) * segTicks / shortestCR`. La
branche s'applique désormais aussi aux segments comptant un accord ou un
silence (la restriction de § 112 est levée). Les entrées sont des `Fraction`
exactes (`shortest_chord_rest_fraction`, `chord_rest_actual_ticks`) : les
n-olets imbriqués de `voiceswitching` (3:2 sur 3:2) avaient des ticks
tronqués différemment entre la borne de segment et `actualTicks()` (70 contre
71 pour 1/27 de ronde), ce qui cassait à tort l'égalité
`prevShortestCR == prevSeg->ticks()` en mesure 6 et déplaçait la justification
de 1,7 sp.

| `voiceswitching` (Leland), largeur en sp | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| référence 4.7.4 | 52,2 | 45,6 | 48,8 | 54,0 | 51,0 | 51,8 | 49,5 | 52,4 |
| avant | 52,2 | 45,5 | 49,3 | 53,5 | 50,9 | 51,9 | 49,0 | 52,9 |
| après | 52,2 | 45,5 | 48,8 | 54,0 | 51,0 | 51,8 | 49,5 | 52,3 |

Contrôles inchangés avant/après : `moonlight` (page 1), `voices`,
`copypaste_parts`, `timesig-05` (mêmes largeurs). Tests
`crates/scoretk-engrave/tests/polyrhythm.rs` (2) : triolet de noires contre
noires, étirements calculés à la main depuis la C++ (`measureSpacing` 1,5 :
480 → 1024, 320 → 808 ; segment polyrythmique 160 ticks contre 480 avec
précédent 320 non adjacent → 808 × 160/320 = 404, contre 341 pour l'ancienne
règle) ; mêmes noires contre blanches sans polyrythmie, étirements
[1024, 1024, 1024, 1024] inchangés. Tests unitaires
`inactive_segments.rs` : `segment_duration_stretch_fraction` et égalité exacte
de n-olet imbriqué.

**Largeur minimale de mesure** (`crates/scoretk-engrave/src/min_measure_width.rs`,
champs `min_measure_width`/`bar_accidental_distance` de `PageSpec` dérivés du
style, câblage `atoms.rs`, `breaking.rs`) — port de
`HorizontalSpacing::computeMinMeasureWidth`, `enforceMinimumMeasureWidths` et
`stretchMeasureToTargetWidth`/`stretchSegmentsToWidth`
(`rendering/score/horizontalspacing.cpp:1012-1115`). `minWidth =
min(styleMM(minMeasureWidth), maxSysWidth)` ; si `ticks() < timesig()`,
`minWidth *= ticks/timesig` (anacrouse) ; si le premier segment `ChordRest`
au début de la mesure existe et n'est pas `firstEnabled()`, on ajoute
`startPosition = firstCR.x - firstCR.minLeft() - (hasAccidentals ?
barAccidentalDistance : barNoteDistance)` (arrondi à `1/1024 sp`), puis on
plafonne à `maxSysWidth`. Le dépassement `minWidth - measure.width()` est
réparti sur les ressorts des segments `ChordRest` visibles par
`stretchSegmentsToWidth` (tri par prétension `width / stretch`, force
cumulée, `stretch` inchangé), ce qui devient la largeur naturelle pour la
justification ; `atom.width` exclut la barre de fin, la cible de contenu est
donc `minWidth - endBarWidth`. Appliqué avant la justification et compté dans
le choix des sauts de système ; les atomes construits à la main (sans
`min_measure`) restent hors passe. `overrideMinMeasureWidth` de la C++
(`computeSpacingForFullSystem(..., true)` dans la boucle de
`squeezeSystemToFit`) n'est pas reproduit : notre compression par `scale`
s'applique après l'application du minimum.

**Mesure 17 de `testExcludeInvisibleElements`** : l'écart de 1,4 sp ne venait
pas de la place gardée pour l'armure et la métrique invisibles — celles-ci
sont déjà ignorées (`hidden_signature_segment`, équivalent de
`Segment::allElementsInvisible`/`ignoreSegmentForSpacing`) — mais du
`barNoteDistance` de 1,25 sp devant le silence invisible : dans la C++ sa
forme est vide, `minHorizontalDistance` avec une forme vide renvoie 0
(`horizontalspacing.cpp:1216-1276`) et le segment reste au x de la barre de
fin précédente, soit `-barWidth` avant l'origine de la mesure. `atoms.rs`
place maintenant ce premier segment à `-width(prev_end_bar)` quand aucune
en-tête visible ne précède et que la forme est vide. La formule minimale
(`firstEnabled` = armure cachée, donc `startPosition = -barWidth -
barNoteDistance`) donne 6,57 sp < 7,695 sp naturels : pas d'étirement.

| `testExcludeInvisibleElements`, largeur en sp | réf. | avant | après |
|---|---:|---:|---:|
| mesure 16 (en-tête visible + silence de mesure 3/4) | 19,78 | 19,13 | 19,13 |
| mesure 17 (tout invisible, dernier système non justifié) | 7,9 | 9,3 | 7,9 |

Les 15 premières mesures restent identiques ; la mesure 16 garde l'écart
d'en-tête (~0,65 sp, dont ~0,3 sp traités par § 141 `header_to_chord_gap`, non
touché ici). Contrôles inchangés avant/après : `moonlight` (page 1), `voices`,
`copypaste_parts`, `timesig-05`, `voiceswitching`. Tests
`crates/scoretk-engrave/tests/min_measure_width.rs` (3) : mesure 1/4 à une
seule noire élargie à `8 sp - 1126` = 7066 (unité 1/1024 sp) ; anacrouse 1/4
avec `minMeasureWidth` 32 sp → `32 × 1/4 = 8 sp`, même 7066 ; style 3.x
(`StyleSettings::for_msc_version(301)`, `minMeasureWidth` 5 sp, barre finale
0,5 + 0,73 + 0,16 sp = 1424) sur une mesure 1/8 d'un silence de croche →
`5 sp - 1424` = 3696 (naturel 3414 avant la passe). Chaque nouveau test
échoue avant le correctif. Limites : `computeMinMeasureWidth` suppose le
partage multi-portées des segments `ChordRest` (fusion des infos par minimum
de `inkOffset` et `hasAccidentals` OR, un seul plan d'étirement appliqué à
toutes les portées) ; les décalages de largeur des segments alignés à droite
(`widthOffset`, clefs en milieu de mesure) ne sont pas déduits du ressort,
et les barres de reprise de début de mesure suivante ne modifient pas la
largeur de fin prise en compte ; `isMMRest` est approximé par
`mm_rest_one || mm_rest_count > 1`.

## 145. Liaisons de prolongation : place extérieure, ancres optiques et ajustements (`engrave-outside-ties`, 2026-12-25)

**Règle et sources.** La géométrie d'une liaison est portée par le nouveau
module `crates/scoretk-engrave/src/tie_position.rs` ; `curves.rs` ne garde que
la forme (contrôles, épaisseurs) et lui ajoute le décalage `shoulderOffset` de
`SlurTieLayout::computeBezier` (`slurtielayout.cpp:2638-2720`). Le sens reste
calculé par `tie_direction.rs`.

- **Place intérieure/extérieure** : `SlurTieLayout::calculateIsInside`
  (`slurtielayout.cpp:3126-3153`) lit d'abord la propriété `<tiePlacement>` de
  la liaison (lue par le lecteur 4.x dans `<Tie><tiePlacement>`,
  `rw/read410/tread.cpp:4247`, `rw/read460/tread.cpp:4312`, et conservée dans
  `Note::tie_placement`), sinon `tiePlacementSingleNote` pour deux notes seules
  et `tiePlacementChord` sinon (`styledef.cpp:580-581`). Les défauts 4.7.4 sont
  `OUTSIDE` ; `MStyle::read` (`style/style.cpp:695-699`) force
  `tiePlacementChord` à `INSIDE` pour les fichiers antérieurs à 4.2, y compris
  les générations 3.x héritées (`style_legacy.rs`).
- **Points par défaut** : `computeDefaultStartOrEndPoint`
  (`slurtielayout.cpp:1683-1729`) et `noteOpticalCenterForTie` (`:1731-1748`)
  placent les extrémités au milieu optique des ancres SMuFL `cutOut*` du
  glyphe (0,728 sp vers le haut et 0,614 sp vers le bas pour Leland
  `noteheadBlack`/`noteheadHalf`), décalées de `visualInset` (0,1 sp dehors,
  0,45 sp si une autre tête de l'accord est du même côté, 0,2 sp dedans ou
  tête barrée), de `±noteHeight/2` dehors et de `±0,2 sp` selon le côté. Les
  liaisons coupées par un saut de système suivent `layoutTieFor` (`:1527-1598`)
  et `layoutTieBack` (`:1600-1659`) : la moitié de début s'arrête à
  `endingXForOpenEndedLines`, la moitié de fin repart de
  `firstNoteRestSegmentX(true)`, à la même hauteur (`forceHorizontal`,
  `:2152-2166`).
- **`adjustX`** (`:2168-2276`, avec `adjustXforLedgerLines`, `:2278-2320`) :
  une liaison extérieure d'accord ne bouge pas si la hampe n'est pas de son
  côté ; sinon la forme de l'accord (têtes sauf la sienne, hampe, altérations,
  points selon `tieDotsPlacement`, parenthèses) est balayée dans la bande
  `±0,3/0,15 sp` autour du point, avec `padding` de 0,2 sp ; `clearAllDots`
  (`:2203-2217`) pousse le départ d'une liaison non extérieure derrière les
  points quand `tieDotsPlacement` vaut `after`. `Tie::isOuterTieOfChord` et
  `hasTiedSecondInside` viennent de `dom/tie.cpp:466-501` ; une liaison dont
  la fin n'est pas à droite du début (`computeBezier`, `:2642-2648`) n'a pas
  de tracé.
- **`adjustY`, lignes supplémentaires, collisions** :
  `adjustYforLedgerLines` (`:2322-2351`) retient le point à 0,4 sp d'une
  ligne supplémentaire ; `adjustY` (`:2353-2463`) corrige la protrusion d'une
  extrémité sur une ligne (0,15 sp), puis l'arc sur une ligne de portée
  (0,1 sp sous 3 sp de longueur, 0,15 sp au-delà ; petit arc sous 2 sp déplacé
  ou fermé selon `hasEndPointAboveNote`, `:2465-2485`), avec un maximum de
  0,75 de la hauteur de l'arc. Les formes de courbe sont celles de
  `computeBezier` : le décalage de sommet est passé tel quel (`shoulderOffset`)
  et non recalculé. `resolveVerticalTieCollisions` (`:2487-2560`) sépare les
  liaisons de même sens d'un même accord (marge 0,15 sp, recentrage sur la
  demi-ligne si le milieu tombe dans la portée), en partant des accords triés
  du bas vers le haut comme `Chord::notes()`.
- **Style** : `tiePlacementSingleNote`, `tiePlacementChord`,
  `tieDotsPlacement` sont ajoutés à `StyleSettings`, lus par `set_value`,
  écrits par `stylewrite.rs` (seulement s'ils diffèrent des défauts 4.7.4) et
  testés par `style_round_trip.rs` ; les défauts hérités < 4.2 sont couverts
  par `style_legacy.rs`.

**Mesures (nous − référence, en sp, Leland des deux côtés).**

| fichier | début x | y | fin x |
|---|---:|---:|---:|
| `dynamics_niente` (4 liaisons) | +0,01 à +0,09 | 0,00 | 0,00 à +0,08 |
| `testExcludeInvisibleElements` | −0,02 | −0,01 | −0,02 |
| `signe-articulations` | −0,02 | −0,01 / 0,00 | −0,02 / −0,03 |
| `timesig-05` (4 liaisons) | 0,00 / −0,01 | 0,00 | 0,00 / −0,01 |
| `linked-ties` (2 liaisons tracées) | 0,00 / −0,02 | 0,00 | −0,01 / −0,02 |
| `moonlight` (accords) | −0,22 à +0,09 | −0,43 à +0,88 (absolu), ≤ 0,01 relativement au haut de la portée | −0,22 à 0,00 |

Pour `moonlight`, les écarts `dy` absolus ne viennent pas de la liaison : ils
suivent le décalage vertical de nos systèmes par rapport aux références
(par exemple page 2, haut de portée 53,61 sp contre 54,04 sp ; page 5, +13,32
sp sur un système bas) ; rapportés au haut de leur portée, tous les points de
liaison sont à 0,01 sp près de la référence. Les écarts `dx` restent ceux de
notre espacement horizontal des accords de ce fichier. `linked-ties` ne trace
plus que 2 liaisons au lieu de 3 : la troisième va d'une note principale à un
ornement après (`grace8after`) que notre mise en page place encore à gauche de
la note (défaut antérieur hors périmètre) ; le garde `end.x > start.x` de
`computeBezier` supprime donc ce tracé inversé. Les rendus de
`testExcludeInvisibleElements` (mes. 12-13), `timesig-05` et `moonlight`
page 3 ont été comparés visuellement aux références : les courbes ont la même
place et la même allure.

**Tests** : `crates/scoretk-engrave/tests/tie_position.rs` (11 tests, valeurs
calculées depuis le C++) couvre note seule vers le haut et le bas, style
`inside`, propriété `<tiePlacement>`, note pointée, points placés après,
hampe du côté de la liaison, accords de deux et trois notes, `adjustY` sur
ligne/interligne, lignes supplémentaires, collisions de liaisons d'un même
accord et coupure de système. Le test existant `curves.rs` a été recalculé
pour la nouvelle ancre extérieure (0,828 sp / 0,628 sp au lieu des bords de
tête).

**Limites** : la priorité de lecture des défauts hérités de `tiePlacementChord`
est appliquée après les clés du `<Style>` 4.x comme dans `MStyle::read`, mais
pour les lecteurs 3.x seuls les défauts de version sont couverts. La propriété
`<tiePlacement>` d'une liaison n'est pas réécrite à l'export `.mscx` (le
modèle la conserve, l'export reste inchangé). `LaissezVib`, `PartialTie`, les
coudes de guitare, les liaisons d'expression et la longueur minimale des
liaisons dans l'espacement restent hors périmètre.

## Integrated measurement, 26 December 2026

`ours.sh` then `compare.py` on the 56 files, Leland on both sides, after
merging beam anchors, ties, header gap, breath height and polyrhythm:

| Metric | Value |
| --- | ---: |
| Measure widths within 0.1 sp | 0.9061 (328/362) |
| Stem-length agreement | 0.9737 (685 stems) |
| Files with identical system breaks | 54/56 |
| Files with the oracle page count | 55/56 (`moonlight`: 6 instead of 5) |
| Note x within 0.1 sp | 0.3425 (751/2193) |
| Staff system tops within 0.5 sp | 159/196 |
| Adjacent-staff gaps within 0.5 sp | 85/106 |
| Fingerings | 16/16 |

Two stem lengths matter besides the drawn one:

- Rests are cleared (`resolveVerticalRestConflicts`, `measurelayout.cpp:1071`)
  before beams fit the stems, hence against the **default** length.
- Afterwards the box of a beamed stem reaches the **outer edge of the beam**
  (`beamCorrection`, `beamlayout.cpp:1282`, `tlayout.cpp:5210`), half a beam
  past the drawn line. Fingerings and slurs collide with that box.

Using default lengths in the slurs' shapes was tried and rejected: adjacent
gaps within 0.5 sp fell from 85 to 67/106.
