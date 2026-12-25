# Geometric engraving oracle (P1 skeleton)

Compares the positions of noteheads, stems and bar lines produced by
`scoretk` with those exported by **MuseScore Studio 4.7.4** (the same
authoritative oracle as the other directions, `docs/agents/plan-fiabilite.md`).
Nothing from the reference is executed: `mscore` only reads corpus `.mscx`
files and writes SVGs into an unversioned output directory.

## Method

1. `lots.sh` selects **all** corpus files (`tests/corpus/v3`, `v4`), including
   multi-staff scores, and writes their absolute paths to
   `<out>/lots/corpus.txt`. Since P5 the engraver lays out every visible
   staff of the main score, so no file is excluded from a metric. It adds the
   synthetic scores `signes/signe-*.mscx` (articulations, hairpins, octaves,
   pedals, trills, ornaments and fingerings, arpeggios, tremolos and
   glissandos), since the corpus holds too few signs. `compare.py` totals
   them apart: the corpus figures remain comparable with past measurements.
   `lots.sh <out> --leland` copies every file to `<out>/src/<name>.mscx`
   with Leland forced in the primary score's `<Style>` (see below).
2. `refs.sh` exports one SVG per file with `mscore -o`, at most **two in
   parallel** (`xargs -P 2`), under `timeout` with a neutralised
   `LD_LIBRARY_PATH` and `QT_QPA_PLATFORM=offscreen` — as the other oracles
   do. MuseScore appends `-1` to the output name for page 1.
3. `ours.sh` engraves **every page** of the same files with `scoretk in.mscx
   -o out.svg --page N`, also two in parallel, under `timeout 10 prlimit
   --as=2000000000`. A page with no staff line ends the loop; the page count
   is therefore measured, not assumed.
4. `compare.py` converts both SVGs to staff spaces using each document's own
   staff lines (reference: polylines; ours: rectangles). Each element is
   localised to its own five-line staff system before comparison: absolute y
   would compare notes from different systems and report system distances as
   pitch errors. It extracts notehead bounding-box centres, stem extents and
   bar-line centres, matches elements of the same kind, and reports:
   - `within_0_1_sp`: share of all expected elements within 0.1 staff space in
     **both** axes; unmatched elements and failures count in the denominator;
   - `vertical_pitch`: share of matched noteheads whose staff line agrees
     within 0.1 sp (pitch, ledger and stem-length agreement are reported
     separately from horizontal spacing, which is expected to differ until
     P2);
   - `stem_length`: share of matched stems whose length agrees within 0.1 sp;
   - per-file rows in `raw.jsonl` and a summary in `resume.md`;
   - horizontal spacing figures: the share of noteheads within 0.1 sp in x
     (unmatched notes count as failures), their mean absolute x error on
     matched pairs, and the mean absolute per-measure width error (a measure
     present on only one side contributes its whole width and fails the
     tolerance);
   - noteheads that cross the next bar line of their staff (notehead bounding
     boxes against the bar lines of the same five-line staff), reported on
     both sides: this is the "notes beyond the barline" defect;
   - overlapping notehead bounding-box pairs (unisons with coincident centres
     are excluded), reported on both sides;
   - rest glyph positions, reported on their own and never folded into
     `within_0_1_sp`, so the "Elements compared" line stays comparable with
     past measurements. Both engines write rests as `<path class="Rest">`:
     MuseScore with cubic curves and either a `matrix(...)` transform or
     absolute coordinates, scoretk with quadratic curves and
     `translate(x,y)`. The exact bounding box of each path (curve extrema,
     not control points) gives its centre, width and height in staff spaces,
     localised to its staff system. Rests are matched one to one only between
     equal shapes (width and height within 0.25 sp), smallest vertical
     distance first, then horizontal. Multi-measure rests are excluded:
     MuseScore labels them `MMRest`, scoretk draws them as
     `<rect class="Rest">`. Reported: rest counts (reference / ours), share
     within 0.1 sp vertically with `max(reference, ours)` as denominator, mean
     **signed** vertical error of matched pairs (positive = ours too low) and
     the unmatched count;
   - measure widths from consecutive bar lines and the per-system measure
     counts (system breaks). Bar lines are grouped by **absolute** y: their
     local y repeats on every system of the page, so grouping by local y
     merged all systems and produced negative measure widths. Double/final
     bar lines (two MuseScore strokes 0.6-1.1 sp apart, two scoretk
     rectangles 0.37 sp apart) count as one boundary. MuseScore draws a
     start bar line at the left edge of every staff of a multi-staff system
     (scoretk does not draw it on ungrouped staves yet): it is discarded,
     and the staff lines' left edge is the first boundary of every system,
     so the first measure is measured on both sides.
   - lyrics and instrument names: MuseScore writes them as **paths** (one
     per syllable or name), scoretk as one **`<text>` per character**. A path
     is measured by its bounding box; a `<text>` has no outline, so its box
     comes from the Edwin metrics generated in
     `crates/scoretk-smufl/src/text.rs` (font units, em 1000, y up), read
     lazily and once: box = `x + bbox * font-size / 1000`, y values
     subtracted from the baseline (`y`), bold when `font-weight >= 600`, and
     the characters of one run placed at cumulative advances (spaces
     included). **The two counts are not meant to be equal**: MuseScore
     counts syllables or names, scoretk counts characters. A character
     absent from the metrics is counted (and listed in the summary) instead
     of being dropped silently; a missing metrics file or table is an error,
     never an empty result.
   - signs, one line per class (next section).

   `worst.py <out> [count]` dumps the worst element-level differences (20 by
   default), unmatched elements included.
   The P5 figures compare the page count, the number of staff systems on
   each page and each system's top-line y (0.5 sp tolerance) across all
   pages. System breaks are compared by the list of bar-line boundary counts
   per staff system (`barlines_by_system`), for every page. Four summary rows
   keep the new and past measurements comparable: `Files with identical
   system breaks` requires the same page count and the same boundary counts
   on every page; `Page 1 with identical system breaks` is the former
   first-page-only check; `Pages with identical system breaks` counts matching
   pages over the larger of the two page counts (a page present on one side
   only counts as different); `Pages with the same number of systems` is the
   former per-page system-count comparison over the common (minimum) pages.
   The files and pages whose break lists differ are listed at the end of
   `resume.md` with both lists, and appear as `pages.break_diffs` in
   `raw.jsonl`. The vertical-spacing figures additionally group the five-line
   staves of each multi-staff system by their shared x extent and compare
   the gap between adjacent staves (`next_top - previous_top - 4 sp`),
   reporting the share within 0.5 sp, the mean absolute error on matched
   pairs, both mean gaps and the number of overlapping pairs. Failures,
   missing pages and unmatched systems or gaps remain in every denominator.

## Forcing Leland (`--leland`)

MuseScore 4.7.4 engraves files older than 3.6 with Emmentaler, which we do
not embed; 24 of the 57 references therefore measure part of a font
difference. `lots.sh <out> --leland` runs `force_leland.py` on each selected
`.mscx`: it copies the file to `<out>/src/<name>.mscx` and only sets
`musicalSymbolFont` to `Leland` and `musicalTextFont` to `Leland Text` in the
primary score's `<Style>` (creating the `<Style>` after `<Division>` when
absent, replacing the keys when present, all other bytes and nested part
scores unchanged). `<out>/lots/corpus.txt` then lists those copies, so
MuseScore and scoretk both engrave the same forced-Leland input.

The two figures are published side by side and never replace each other: the
main oracle figure remains the one with the file's own font; the forced-Leland
run is a separate measurement that isolates the engraver from the font of
legacy files. Use a separate `<out>` directory for it so the references are
not mixed with the default run.

## Signs

Classes, named as in MuseScore's SVGs: `Articulation`, `Ornament`,
`Fingering`, `Fermata`, `Arpeggio`, `TremoloSingleChord`, `TremoloTwoChord`,
`GlissandoSegment`, `HairpinSegment`, `OttavaSegment`, `PedalSegment`,
`TrillSegment`, `Dynamic`. **scoretk must write the same class names** when it
draws these signs, otherwise they count as missing. All pages are measured.

The box of an element is exact (curve extrema, whole `transform` list,
rotations included; `path`, `polyline`, `rect`, `line`, `text`), stroke width
excluded; an unknown element is reported as a failure of the file's signs.

One sign is often several elements. Those of one class are merged when their
boxes are closer than the following gap in both axes, and the sign is measured
by the union of their boxes:

| Class | Gap, sp | What MuseScore writes for one sign |
| --- | ---: | --- |
| `Articulation`, `Ornament`, `Fingering`, `Fermata` | never merged | one path (staccato and accent on one note are two signs, portato one) |
| `Arpeggio` | 0.5 | one path per wiggle, plus the arrow |
| `TremoloSingleChord` | 0.5 | one path |
| `TremoloTwoChord` | 0.5 | one path per stroke |
| `GlissandoSegment` | 0.5 | a line and its text |
| `OttavaSegment` | 1.0 | number, dashed line, hook (one sign per system) |
| `PedalSegment` | 1.0 | `Ped` or star glyph, line and hook (one sign per system; a `Ped` and its distant star are two) |
| `TrillSegment` | 0.5 | one glyph per wiggle (one sign per system) |
| `Dynamic` | 0.25 | one path |
| `HairpinSegment` | special | one three-point polyline; the continuation on the next system is two two-point polylines, merged when their x extents agree within 0.1 sp and they are at most 3 sp apart |

Signs are paired one to one, on the same page and the same staff (ordinal on
the page), nearest centres first. Glyphs must also have the same width and
height within 0.25 sp; two-chord tremolos and lines (glissando, hairpin,
ottava, pedal, trill) follow the horizontal spacing and are paired whatever
their size. Figures: expected (reference), drawn (ours), total =
`max(expected, drawn)`, matched, within 0.1 sp vertically, within 0.1 sp in
both axes, unmatched on both sides, mean signed vertical error of the pairs
(positive = ours too low). x is relative to the left edge of the staff, y to
its top line. Different system breaks therefore leave signs unmatched.

Colliding signs (reference / ours): signs with an element whose box overlaps a
notehead, or an element of another sign, by more than 0.2 sp in both axes.
These are box tests: a slanted line covers more than its ink, and a horizontal
or vertical line, whose box has no thickness, never collides by itself.

`raw.jsonl` holds the same figures per file (`signs`, or `signs_error`).

## Usage

```sh
# The CLI must be built with the engrave feature (enabled by default in the CLI):
nix develop -c cargo build -p scoretk-cli
OUT=/tmp/oracle-engrave
scripts/oracle/engrave/mesure.sh "$OUT" /home/jacques/tmp/scoretk/target-eng1/debug/scoretk
```

`mesure.sh --resume "$OUT"` only reruns `compare.py` on already produced
SVGs. `MSCORE` can be set to an explicit `mscore` binary, as in
`scripts/gen-references.sh`; without it, `refs.sh` resolves `mscore` once
through `nix shell nixpkgs#musescore` and stops with an error if that lookup
fails. `refs.sh` reports OK, failures and skipped files (references already
produced, kept by `--resume`). `mesure.sh` runs `refs.sh` and `ours.sh` at the
same time (two conversions in parallel in each, `PARALLEL=2`) and fails if
either of them fails.
