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
   staff of the main score, so no file is excluded from a metric.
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
   `worst.py <out> [count]` dumps the worst element-level differences (20 by
   default), unmatched elements included.
   The P5 figures compare the page count, the number of staff systems on
   each page and each system's top-line y (0.5 sp tolerance) across all
   pages. The vertical-spacing figures additionally group the five-line
   staves of each multi-staff system by their shared x extent and compare
   the gap between adjacent staves (`next_top - previous_top - 4 sp`),
   reporting the share within 0.5 sp, the mean absolute error on matched
   pairs, both mean gaps and the number of overlapping pairs. Failures,
   missing pages and unmatched systems or gaps remain in every denominator.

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
