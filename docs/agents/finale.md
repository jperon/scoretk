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
| `details/smartShapeEntryMark` → `others/smartShape` (`shapeType` `slurAuto`/`slurUp`/…) | `Spanner` of type `Slur` between the two entry endpoints |
| `details/articAssign` → `others/articDef` (`charMain`) | `Articulation` on the chord |
| `details/floats` (`hasKey`, `keySig/key`) + `staffSpec/transposition/keysig/adjust` | per-staff `KeySig` (effective fifths in `−7..=7`) |
| `details/staffGroup` with `bracket/id=3` (piano brace) and same instrument/hidden name | one `Part` covering the staves that may join |
| `details/lyrDataVerse`/`lyrDataChorus`/`lyrDataSection` + `texts/verse` | `Lyrics` (one `verse` per lyric block, syllabic from hyphens) |
| `others/measExprAssign` → `others/textExprDef` → `texts/expression` | `Dynamic` for recognised text, otherwise `StaffText` |
| `texts/fileInfo` | `ScoreMetadata` |

Layer/V2 voices follow denigma (`src/formats/musicxml/musicxml.h:84-90`,
`musicxml_notes.cpp:870-888`) and musxdom (`src/musx/dom/Entries.h:407-408`,
`Entries.cpp:2694-2718`): a layer's V2 stream gets its own voice slot. The
pivot has only four voice slots per staff, so files that use both V2 and
layers 3–4 cannot represent all eight Finale streams (the ninth and beyond
are clamped to slot 3). Clefs use `clefDef/clefChar` (musx2mxl
`helper.py:73-99`) rather than the glyph position alone; the octave variants
are mapped to `G8Vb`, `G8Va`, `F8Vb`, etc.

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

The 19 files were converted with the CLI under `timeout 20 prlimit
--as=2000000000` and compared to musx2mxl 0.2.9 `.mxl` output. Counts below
are per file, ours/oracle. The last column is the **Finale export**
`corelli/opus3no1/1grave.xml`, which wins over musx2mxl when they disagree.

| File | Parts | Measures | Notes | Rests | Voices | Slurs | Articulations | Export Finale (`1grave`) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `1grave` | 3/2 | 57/38 | 254/254 | 5/5 | 1/2 | 20/18 | 0/0 | 3 parts, 57 measures, 254 notes + 5 rests, 20 slurs |
| `clarinet38` | 1/1 | 1/1 | 3/3 | 0/0 | 1/1 | 0/0 | 0/0 | — |
| `crazy_jumps` | 1/1 | 8/8 | 10/10 | 13/13 | 2/1 | 0/0 | 0/0 | — |
| `cross_staffs` | 2/2 | 12/12 | 12/12 | 12/10 | 1/1 | 0/0 | 0/0 | — |
| `drumset` | 1/1 | 2/2 | 6/6 | 0/0 | 1/1 | 0/0 | 0/0 | — |
| `endingtext` | 1/1 | 31/31 | 0/0 | 31/31 | 1/1 | 0/0 | 0/0 | — |
| `exprlayers` | 1/1 | 1/1 | 4/4 | 3/3 | 2/2 | 0/0 | 0/0 | — |
| `finale_maestro_default` | 1/1 | 31/31 | 0/0 | 31/31 | 1/1 | 0/0 | 0/0 | — |
| `grace_tuplet` | 1/1 | 1/1 | 8/8 | 1/1 | 1/1 | 0/0 | 0/0 | — |
| `key77` | 4/4 | 20/20 | 24/24 | 20/20 | 1/1 | 0/0 | 0/0 | — |
| `nested_tuplets` | 1/1 | 1/1 | 8/8 | 1/1 | 1/1 | 0/0 | 0/0 | — |
| `ottavas` | 1/1 | 2/2 | 7/7 | 0/0 | 1/1 | 0/0 | 0/0 | — |
| `quintuplet` | 1/1 | 1/1 | 5/5 | 1/1 | 1/1 | 0/0 | 0/0 | — |
| `slur_ties` | 1/1 | 5/5 | 14/14 | 8/8 | 1/1 | 2/4 | 0/0 | — |
| `syllables` | 1/1 | 5/5 | 16/16 | 4/4 | 1/1 | 0/0 | 0/0 | — |
| `tie_across_gap` | 1/1 | 2/2 | 16/16 | 6/6 | 2/2 | 0/0 | 0/0 | — |
| `tupletSimple` | 1/1 | 1/1 | 3/3 | 1/1 | 1/1 | 0/0 | 0/0 | — |
| `wordext` | 1/1 | 4/4 | 12/12 | 3/3 | 1/1 | 0/0 | 0/0 | — |
| `wordexts` | 1/1 | 2/2 | 8/8 | 0/0 | 1/1 | 0/0 | 0/0 | — |
| **Totals** | **25/24** | **187/168** | **410/410** | **140/138** | **22/22** | **22/22** | **0/0** | — |

Before this campaign the totals were parts 21/24, measures 166/168,
voices 26/22 and slurs 0/22; notes already matched 410/410. The only
remaining total mismatch is `1grave`, where musx2mxl emits two parts and 38
measures while **Finale's own export has three parts and 57 measures**: we
follow Finale there. `cross_staffs` remains 12/10 rests: musx2mxl emits one
synthesized rest per *measure* (its lookup is staff-agnostic), while scoretk
emits one full-measure rest per empty *staff*, which is musically more
precise. `crazy_jumps` is 2/1 voices: musx2mxl ignores `<v2>` entirely and
numbers all entries by layer, while scoretk keeps the V2 stream separate as
denigma does. Slurs now total 22/22; a wrongly computed measure length (one
quarter instead of one whole tick for 4/4) had made entries overflow and the
same chord be written in several measures, duplicating its `<slur>` tags.

The Reference Finale export `1grave.xml` is checked measure by measure: its
three parts (80/77/102 notes) are kept separate because both violins have
their own visible name (regression test
`reference_corelli_counts_are_reproduced_measure_by_measure`). It contains
20 `<slur>` tags, exactly our count. An extra articulation oracle, denigma's
`artic_accis.musx`, gives 2/2 `<other-articulation>` elements; none of the 19
corpus files has articulated notes.

Reproduction:

```sh
SCORETK_FINALE_CORPUS_DIR=/path/to/corpus \
  nix develop -c cargo test -p scoretk-finale-import --test corpus_measure -- --nocapture
```

## 5. Known losses

- **Part grouping** follows musxdom and Finale's own export, not musx2mxl when
  they disagree. A piano brace (`staffGroup/bracket/id=3`,
  `Details.h:732-743`) only merges staves that share an `instUuid` **and**
  have a hidden or empty name (`Document.cpp:411-425`). Corelli's two violins
  are named, so `1grave` has three parts (Finale export), while musx2mxl's
  two-part grouping is rejected. `cross_staffs` and `key77` have no
  `staffGroup` at all in their EnigmaXML and keep 2 and 4 parts.
  Voice 2 (`entry/v2`, `v2Launch`) now owns its own pivot voice slot; a file
  combining V2 and layers 3–4 needs eight slots while the pivot has only four,
  so those streams are clamped to slot 3 and cannot all be kept distinct.
- **Part-view staff 32767** (`cmper=65400` in `instUsed`) is skipped: musx2mxl
  never exports its entries. In `endingtext` and `finale_maestro_default` the
  only `<note>` elements of the oracle are synthesized whole-measure rests on
  the empty real staff, which scoretk now emits too. Reading the virtual staff
  was tried and rejected: it produced 124 notes instead of 31 `<note>`
  elements (the four layers of that staff duplicate the same whole note).
- **Slurs** are projected as exactly one spanner per Finale smart shape, not
  one per marked endpoint. A shape without explicit `entryNum` uses its
  `smartShapeEntryMark` entries as endpoints. Measure lengths are now correct
  (4/4 = one whole-note tick), so entries no longer overflow into the next
  measure and duplicate their chords/slurs: 1grave has 20 `<slur>` tags, as in
  Finale's export, and the corpus totals 22/22. Slurs with identical
  start/end entries are skipped as `InvalidSpan` (musxdom
  `tests/entries/slurs.cpp:160-168`), which explains `slur_ties` 2/4.
- **Articulations** use the main glyph (`charMain`) of `articDef`, as the
  oracle does; the alternate glyph (`charAlt`) and per-placement symbol
  selection (musxdom `Others.h:256-265,321-325`) are not resolved. Glyphs
  outside the twelve-entry engraver table become `<other-articulation>`.
- **Clefs and key signatures** now use `clefChar` and per-staff `floats` with
  the transposition `adjust`; composite/time-composite signatures, mid-measure
  clef changes and `ignoreKeySignature` staff modes are still ignored. Key
  values are wrapped into `−7..=7` but non-12-EDO and microtonal keys remain
  approximate.
- **Music-font dynamics** (glyph characters in `<expression>`, e.g. `ë`, `ì`)
  are not decoded to dynamic names; only textual dynamics (`p`, `mf`,
  `forte`, …) are recognised.
- **Grace notes and cross-staff notes** (smart shapes, `crossStaff`) are not
  projected; ties *are* projected.
- **Microtonal keys, percussion maps, tempo marks, rehearsal marks, jumps,
  endings and layout** are ignored. Finale's measure repeat marks are not
  distinguished from ordinary barlines.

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
  key, dynamic and error handling; optional real corpus (including the
  measure-by-measure Corelli reference with piano-brace grouping).
- `tests/voices.rs`, `tests/slurs.rs`, `tests/articulations.rs`,
  `tests/staff_attributes.rs`, `tests/parts.rs`: reduced red/green tests for
  V2/layer voices, entry-based slurs, articulation glyphs, per-staff clefs and
  keys, and piano-brace part grouping. `slurs.rs` and `parts.rs` also check
  the real `1grave.musx` (one spanner per slur, non-overlapping measures,
  three named parts) when `SCORETK_FINALE_CORPUS` is set, and
  `crates/scoretk/tests/finale.rs` checks its 20 `<slur>` tags against the
  Finale export.
- `tests/corpus_measure.rs`: non-blocking counts over an external directory.
- `crates/scoretk/tests/finale.rs`: facade detection, `read`, `formats()` and
  refusal to write.
