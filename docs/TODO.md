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

MusicXML writer:

- [ ] Characters forbidden by XML 1.0 are written as is, so the file is not
  well-formed: a `.ly` whose header holds a UTF-16 string yields a
  `<creator>` full of NUL characters.

## New formats

Each one gets the same architecture — `scoretk-<fmt>-common` /
`scoretk-<fmt>-import` / `scoretk-<fmt>-export`, matching facade features, and
wasm — with the specification read first and an oracle plus a controlled
measurement from day one.

1. **Guitar Pro** — import only. Port MuseScore 4.7.4's Guitar Pro import.
   `ref-musescore/` holds only `src/importexport/midi` and
   `src/importexport/musicxml`: sparse-fetch the module at the 4.7.4 tag first,
   following `docs/agents/upstream.md`.
2. **Humdrum** (`**kern`) — last. Candidate sources: humlib (Craig Sapp, BSD-2)
   for parsing and Verovio's `iohumdrum.cpp` (LGPL-3) for the notation
   mapping, possibly through the MEI work; a better GPL-3-compatible source
   may be chosen after a licence check. Verify licences when porting.

## Engraver: autonomous engraving (replacing LilyPond)

Goal: a self-contained typesetting program (SILE plus scoretk, no external
process).

- [ ] **Spacing.** Below the 0.90 target on measure widths, stem lengths and
  identical system breaks, and wider than LilyPond's, hence more systems for
  the same music. Measure again with `scripts/oracle/engrave/` before choosing
  the next fix; earlier figures: `docs/agents/engraving.md`.
- [ ] **Merging of matching rests: decide the default for LilyPond sources.**
  The reader turns `merge_matching_rests` on, so two voices with the same rest
  show one; LilyPond draws both unless `Merge_rests_engraver` is loaded.
- [ ] **Check every sign against a reference**, one by one: hairpins,
  articulations, ornaments, octave lines (ledger lines included), arpeggios,
  tremolos, glissandos, pedals, fingerings, figured bass. All have engraver
  code; their rendering from a `.ly` source has not been reviewed as a whole.
- [ ] **Horizontal fret diagrams** are not drawn, only reported as omitted.
- [ ] **Text in the host's font.** A public display list whose text runs SILE
  sets in its own font; the layout must then take text widths from that font,
  not only from the Edwin advance table.

## Standing constraints

- The library stays portable: no `fs`/`env`/`net`/`process`, no threads, no
  clock and no C dependency in the model core; wasm (cantus), Android and iOS
  must keep building.
- Do not port `read114` (MuseScore 1.x) without a real need: one 1.14 file in
  the corpus, which gets a clear "unsupported version" error.
