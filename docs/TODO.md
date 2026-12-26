# TODO

Only outstanding work: an item is deleted as soon as it is done. Finished work
is described in the per-format reports under `docs/agents/`.

## Reliability campaign

Exact files against an independent oracle, directions still below target:

| Direction | scoretk | Target | Details |
| --- | ---: | --- | --- |
| LilyPond import, lot `mut` | 1 254 / 1 316 (95.3 %) | ≥ 98 % | `lilypond.md` § 61.5, § 63 |
| LilyPond import, lot `rw` | 1 299 / 1 365 (95.2 %) | ≥ 98 % | `lilypond.md` § 61.5, § 63 |
| LilyPond export | 1 444 / 1 447 | 100 % | `lilypond.md` § 30 |
| ABC export | 250 / 261 | 100 % | `abc.md` |

An export may miss 100 % only for a file whose reference is wrong or whose
notation depends on Scheme/esoteric features; each exception is documented
individually. Method (oracle, graduated measurement, no tolerated per-file
loss): `docs/agents/plan-fiabilite.md`.

## New formats

Each one gets the same architecture — `scoretk-<fmt>-common` /
`scoretk-<fmt>-import` / `scoretk-<fmt>-export`, matching facade features, and
wasm — with the specification read first and an oracle plus a controlled
measurement from day one.

1. **Guitar Pro** — import only. Port MuseScore 4.7.4's Guitar Pro import, whose
   sources and test files are in `ref-musescore/.474/src/importexport/guitarpro`.
2. **Humdrum** (`**kern`) — last. Candidate sources: humlib (Craig Sapp, BSD-2)
   for parsing and Verovio's `iohumdrum.cpp` (LGPL-3) for the notation
   mapping, possibly through the MEI work; a better GPL-3-compatible source
   may be chosen after a licence check. Verify licences when porting.

## Engraver: autonomous engraving (replacing LilyPond)

Goal: a self-contained typesetting program (SILE plus scoretk, no external
process).

- [ ] **Spacing.** MuseScore's targets are met. Left: vertical distances
  (85/106 adjacent-staff gaps within 0.5 sp; first case: the slur of
  `moonlight` page 2, system 1, dug 0.7 sp too little; the same file takes
  6 pages instead of 5), note abscissas, and the width gap with LilyPond, to
  be measured again. Figures: `docs/agents/engraving.md`.
- [ ] **Fix the signs that differ from LilyPond and MuseScore 4.7.4** when the
  source is a `.ly`:
  - [ ] chord fingerings: every note receives all of them; direction (`_1`),
    `\set fingeringOrientations` and string numbers (`\3`) are lost; the
    engraver stacks them in the reverse order of MuseScore. Cause of the first:
    `build_note(note, &event.fingerings)` in the reader's `builder.rs`;
  - [ ] slurs: MuseScore drops every one of our `.mscx`, whose
    `<Spanner type="Slur">` must sit in the start and end `<Chord>`, not beside
    them;
  - [ ] fermatas: `<Fermata>` needs `fermataAbove`/`fermataBelow` names;
  - [ ] glissandos: not drawn, and the `.mscx` has an empty `<location/>`
    outside the notes (it must sit in the start and end `<Note>`, as in
    `tests/corpus/v4/copypaste_parts.mscx`); the zigzag style is lost;
  - [ ] `\ottava`: notes drawn one octave (or two) too far, the model expects
    the written pitch but the reader stores the sounding one with
    `play = false`. Fix the reader, the `.ly` writer (inverse shift) and the
    oracle `ly_notes.py::read_xml`, which compensates for the error; the
    MusicXML pitches are wrong too;
  - [ ] arpeggios: `\arpeggioArrowUp`, `Down` and `Bracket` ignored or wrong;
  - [ ] two-note tremolos: wrong note values and bar count, no bars between the
    notes; `c''8:32` draws three strokes instead of two;
  - [ ] hairpins: a dynamic or a new hairpin does not close the open one
    (`hairpin.get_or_insert` in `builder.rs`);
    `\cresc` must give a text line;
  - [ ] articulations: names without `Above` in our `.mscx`, so MuseScore drops
    them (`articulation()` in the exporter's `names.rs`; check each name
    against MuseScore's `symnames`, some have no `Above`/`Below` form);
  - [ ] ornaments lost: `\prallmordent`, `\upprall`, `\downprall`, `\lineprall`;
  - [ ] figured bass (`\new FiguredBass \figuremode`) entirely missing;
  - [ ] pedals: no star at `\sustainOff`, `bracket` style, `\sostenutoOn/Off`,
    `\unaCorda` and `\treCorde` ignored.
- [ ] **Text in the host's font.** A public display list whose text runs SILE
  sets in its own font; the layout must then take text widths from that font,
  not only from the Edwin advance table.

## Standing constraints

- The library stays portable: no `fs`/`env`/`net`/`process`, no threads, no
  clock and no C dependency in the model core; wasm (cantus), Android and iOS
  must keep building.
- Do not port `read114` (MuseScore 1.x) without a real need: one 1.14 file in
  the corpus, which gets a clear "unsupported version" error.
