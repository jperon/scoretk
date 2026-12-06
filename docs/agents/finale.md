# Finale `.musx` reading

Reading of Finale 25+ `.musx` files into the pivot model. The old binary
`.mus` format is out of scope. Writing `.musx` is deliberately not implemented
(§ 6). The library crate is `crates/scoretk-finale-import`; it is wired into
the facade, the CLI and the wasm package behind the read-only `finale-import`
feature. `formats()` therefore reports `musx` with `read: true` and
`write: false` in all three builds.

## 1. Why a reference implementation is needed

There is no official specification of the EnigmaXML format (Library of
Congress [fdd000358](https://www.loc.gov/preservation/digital/formats/fdd/fdd000358.shtml)).
The mapping implemented here follows two MIT-licensed reference projects,
read-only and never vendored:

- **musxdom**, <https://github.com/rpatters1/musxdom>, documented model
  <https://rpatters1.github.io/musxdom>: `dom/Entries.cpp`
  (`calcDurationInfoFromEdu`, `calcLocations`, `Note::calcNoteProperties`),
  `dom/CommonClasses.cpp` (`KeySignature::calcPitch`,
  `calcTonalCenterIndex`, `calcAlterationOnNote`), `dom/Options.cpp`
  (`ClefDef::calcInfo`), `dom/Texts.cpp` (`createSyllableInfo`).
- **denigma**, <https://github.com/rpatters1/denigma>:
  `src/score_encoder/score_encoder.h` (obfuscation of `score.dat`, credited
  there to Deguerre) and its MusicXML exporter as correspondence reference.

The attributions are recorded in `NOTICE` and `docs/licences-tierces.md`; each
derived Rust file carries the MIT attribution and the GPL-3.0-only header.

## 2. Decoding `score.dat` (first milestone)

A `.musx` is a ZIP archive. `score.dat` is a gzip stream obfuscated by a
symmetric XOR (port of `ScoreFileEncoder::recodeBuffer`):

1. increment a 32-bit state with `state = state * 0x41C64E6D + 0x3039`
   (wrapping arithmetic — this is BSD `rand()`);
2. `c = (state >> 16) + (state >> 16) / 255`, truncated to one byte;
3. `byte ^= c`;
4. reset the state to `0x28006D45` at the beginning of every `0x20000`-byte
   block.

Gunzipping the result yields the EnigmaXML text. The two constants were
determined empirically upstream and must not be changed.

On `1grave.musx` (Corelli, music21 corpus) the decoded XML is 2 877 700 bytes;
its root is `<finale version="18.0">` with the seven children:

```
mappings, header, options, others, details, entries, texts
```

The same seven children are asserted by the `decode` test on a synthetic
fixture. `decode.rs` also runs against the real corpus when
`SCORETK_FINALE_CORPUS` points at a `.musx`.

## 3. EnigmaXML → pivot mapping (second milestone)

| Finale node | Pivot |
| --- | --- |
| `others/partDef`, `others/instUsed`, `others/staffSpec` | `Part`, `Staff`, names from `texts/blockText` via `fullName`/`abbrvName` |
| `others/measSpec` (`cmper`, `beats`, `divbeat`, `keySig/key`, `barline`, `leftBarline`) | `Measure`, `TimeSig`, `KeySig`, start/end bar lines |
| `options/clefOptions/clefDef` (`clefYDisp - adjust`) and `details/gfhold/clefID` | `ClefType` (G, F, C, percussion), `HeaderClef` segment, `Staff::default_clef` |
| `details/gfhold` (`cmper1` staff, `cmper2` measure, `frameN` layer) + `others/frameSpec` (`startEntry`/`endEntry`) + `entries/entry` (`next`) | segments and `(staff, layer)` voices |
| `entry/dura` | `Duration`: highest bit gives the note value, lower bits the dots; `1024` = quarter |
| `entry/note` (`harmLev`, `harmAlt`, `showAcci`, `tieStart`, `tieEnd`) | `Note` (pitch, TPC, accidental, tie links); pitch uses the tonal-centre tables of musxdom |
| `entry/isNote` absent | `Rest` |
| Staff/measure with no `gfhold` entries | `ChordRest::full_measure_rest()` (as musx2mxl's `add_rest_to_empty_measure`) |
| `details/tupletDef` (`symbolicNum`, `symbolicDur`, `refNum`, `refDur`) on a `tupletStart` entry | `Tuplet` (ratio, base length, span) |
| `details/lyrDataVerse`/`lyrDataChorus`/`lyrDataSection` + `texts/verse` | `Lyrics` (one `verse` per lyric block, syllabic from hyphens) |
| `others/measExprAssign` → `others/textExprDef` → `texts/expression` | `Dynamic` for recognised text, otherwise `StaffText` |
| `texts/fileInfo` | `ScoreMetadata` |

Enigma inserts (`^fontid(…)`, `^size(12)`, `^nfx(0)`, …) are removed from
visible text. Lyrics split on whitespace, non-breaking spaces, underscores
and hyphens, as in musxdom's `createSyllableInfo`.

Duration example: `1024` → quarter, `1536` → dotted quarter, `2048` → half.
Key values are signed bytes: `255` → −1 (one flat), `256` → 0, `2` → two
sharps. `divbeat=1024` → quarter, `512` → eighth.

## 4. Measurement (19 files)

Oracle: **musx2mxl** 0.2.9 (MIT, <https://pypi.org/project/musx2mxl/>),
convert each `.musx` to MusicXML and count `<part>`, `<measure>`, `<note>`
(including rests) and `<lyric>`. Our counts are `notes + rests`, since the
pivot arena stores only sounding notes. The other files come from the
read-only, MIT-licensed `tests/data/` of musxdom and `example_sources/` of
denigma, plus the Corelli file from the music21 corpus (CC-BY per its
`fileInfo`). None of these files is versioned here.

| File | Parts (ours / oracle) | Measures | Notes+rests (ours / oracle) | Lyrics (ours / oracle) |
| --- | --- | --- | --- | --- |
| `1grave` | 3 / 2 | 19 / 19 | 259 / 259 | 59 / 59 |
| `clarinet38` | 1 / 1 | 1 / 1 | 3 / 3 | 0 / 0 |
| `crazy_jumps` | 1 / 1 | 8 / 8 | 23 / 23 | 0 / 0 |
| `cross_staffs` | 1 / 2 | 6 / 6 | 24 / 22 | 0 / 0 |
| `drumset` | 1 / 1 | 2 / 2 | 6 / 6 | 0 / 0 |
| `endingtext` | 1 / 1 | 31 / 31 | 31 / 31 | 0 / 0 |
| `exprlayers` | 1 / 1 | 1 / 1 | 7 / 7 | 0 / 0 |
| `finale_maestro_default` | 1 / 1 | 31 / 31 | 31 / 31 | 0 / 0 |
| `grace_tuplet` | 1 / 1 | 1 / 1 | 9 / 9 | 0 / 0 |
| `key77` | 1 / 4 | 5 / 5 | 44 / 44 | 0 / 0 |
| `nested_tuplets` | 1 / 1 | 1 / 1 | 9 / 9 | 0 / 0 |
| `ottavas` | 1 / 1 | 2 / 2 | 7 / 7 | 0 / 0 |
| `quintuplet` | 1 / 1 | 1 / 1 | 6 / 6 | 0 / 0 |
| `slur_ties` | 1 / 1 | 5 / 5 | 22 / 22 | 0 / 0 |
| `syllables` | 1 / 1 | 5 / 5 | 20 / 20 | 16 / 16 |
| `tie_across_gap` | 1 / 2 | 2 / 2 | 22 / 22 | 0 / 0 |
| `tupletSimple` | 1 / 1 | 1 / 1 | 4 / 4 | 0 / 0 |
| `wordext` | 1 / 1 | 4 / 4 | 15 / 15 | 6 / 6 |
| `wordexts` | 1 / 1 | 2 / 2 | 8 / 8 | 4 / 4 |

Measure counts and syllable counts match on all 19 files; note/rest totals
now match on 18 of 19. `cross_staffs` is 24/22: musx2mxl emits one synthesized
rest per *measure* (its lookup is staff-agnostic), while scoretk emits one
full-measure rest per empty *staff*, which is musically more precise. The
reference Finale export `1grave.xml` is also checked measure by measure:
57 `<measure>` elements and 80/77/102 `<note>` elements per part, identical
to our output (regression test `reference_corelli_counts_are_reproduced_measure_by_measure`).

Reproduction:

```sh
SCORETK_FINALE_CORPUS_DIR=/path/to/corpus \
  nix develop -c cargo test -p scoretk-finale-import --test corpus_measure -- --nocapture
```

## 5. Known losses

- **Part grouping** differs from musx2mxl where several Finale parts share
  one staff (`1grave`, `key77`, `cross_staffs`, `tie_across_gap`): we create
  one part per `partDef`, while the oracle groups staves by instrument.
  Musical content is preserved; the number of `<score-part>` differs.
- **Part-view staff 32767** (`cmper=65400` in `instUsed`) is skipped: musx2mxl
  never exports its entries. In `endingtext` and `finale_maestro_default` the
  only `<note>` elements of the oracle are synthesized whole-measure rests on
  the empty real staff, which scoretk now emits too. Reading the virtual staff
  was tried and rejected: it produced 124 notes instead of 31 `<note>`
  elements (the four layers of that staff duplicate the same whole note).
- **Voice 2** (`entry/v2`, `v2Launch`) is mapped into one of the four pivot
  voices rather than kept as an independent Finale voice; this explains part
  of the `crazy_jumps`, `cross_staffs`, `key77` and `wordext` differences.
- **Slurs, articulations, grace notes and cross-staff notes** (smart shapes,
  `crossStaff`) are not yet projected; ties *are* projected.
- **Music-font dynamics** (glyph characters in `<expression>`, e.g. `ë`, `ì`)
  are not decoded to dynamic names; only textual dynamics (`p`, `mf`,
  `forte`, …) are recognised.
- **Independent per-staff keys/time signatures** are not modelled: `measSpec`
  duplicates are indexed by measure only.
- **Microtonal keys, percussion maps, tempo marks, rehearsal marks, jumps,
  endings and layout** are ignored. Finale's measure repeat marks are not
  distinguished from ordinary barlines.
- Pitch spelling assumes 12-EDO linear keys; key values outside `−7..=7` are
  not interpreted (the raw byte is kept in the signature, but note spelling
  may be approximate).

## 6. Writing `.musx` is out of scope

Writing a `.musx` would require (a) re-encrypting `score.dat` with Finale's
obfuscation and (b) emitting an EnigmaXML that Finale actually accepts. There
is no specification for EnigmaXML, and Finale is no longer distributed, so
there is no oracle to validate such a file against. A writer that produces a
syntactically plausible ZIP would therefore be unverifiable; it is not
implemented. `Format::Musx.supports_write()` is always `false`, and
`scoretk::write(score, Format::Musx, …)` returns
`Error::FormatNonPrisEnCharge` (exit code 3 in the CLI). Converting *from*
`.musx` to MusicXML/MIDI/… works normally.

## 7. Tests

- `crates/scoretk-finale-import/tests/common/mod.rs`: builds a tiny `.musx`
  in memory (XOR + gzip + ZIP), so no corpus file is versioned.
- `tests/decode.rs`: symmetric recoding, root children, optional real corpus.
- `tests/read.rs`: parts, names, measures, notes, rests, tie, lyrics, clef,
  key, dynamic and error handling; optional real corpus.
- `tests/corpus_measure.rs`: non-blocking counts over an external directory.
- `crates/scoretk/tests/finale.rs`: facade detection, `read`, `formats()` and
  refusal to write.
