# Finale `.musx` and legacy `.mus` reading

Reading of Finale 25+ `.musx` files and of the older binary `.mus` files
(Finale 1.x-2012) into the pivot model. Both produce the same EnigmaXML
structure and share the whole `.musx` reader. Writing `.musx` is deliberately not implemented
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
- **finale-mus-reader**, <https://github.com/openmusx/finale-mus-reader>
  (MIT, Copyright (C) 2026 Robert G. Patterson): the legacy binary format.
  `src/container/mus_container.cpp:395-399,431-440,503-567,569-595`
  (recognition, byte order, block chain), `:170-214,235-341` (uncompressed and
  zlib framing), `:225-233,457-496` (compressed types, pool numbers),
  `src/records/legacy_record_index.cpp:121-162,230-290,443-504` (fixed rows,
  class records, entry rows and text pool), `src/import/entries/entry.cpp:24-89,382-481`
  (entry flags, TCD and note slots), `src/import/others/measure.cpp:77-98,377-385,445-461`
  (measure words and barlines), `src/import/others/staff.cpp:171-177,207-230`
  (staff records), `src/import/others/frame.cpp:16-51`,
  `src/import/details/gframe_hold.cpp:31-59,124-126`,
  `src/import/details/lyric_details.cpp:19-27,80-88`,
  `src/import/texts/text_pool.cpp:81-109,185-260` (text chunks),
  `src/import/shared/barline_type.h:13-27`. None of this C++ is vendored;
  the derived Rust files are rewrites and cite their source in their headers.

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

## 2.1 Legacy binary `.mus` (Finale ≤ 2012)

`.mus` is not a ZIP: it is a 512-byte header followed by a chain of typed
blocks. The four eras are `CodaBanner` (1.x-2.6, `Finale(TM)` banner and
chained pools), `Uncompressed` (3.x-2000, block types `1`/`2`/`3`/`4`),
`Dcl` (2001-2006, `0x000f`/`0x0010`/`0x0011`/`0x0012`) and `Zlib`
(2007-2012, `0x001a`/`0x001b`/`0x0016`/`0x0017`). Recognition walks the block
headers and requires all four pools: a truncated file is `Damaged`, a Finale
file missing a pool is `FinaleNonScore`, and a score is `Candidate`
(`mus/container.rs`, port of `recognize`). The byte order is the flag byte at
`0x62` (bit 0 = big-endian) and the body starts at `0x200`, or at the 16-bit
offset stored at `0x60` when plausible.

Each compressed block is a CRC-32 (stored just after the six-byte block
header) followed by a zlib stream; the decompressed bytes are validated
against that CRC. The zlib era's "others" and "details" blocks are streams of
class records (class, `cmper1`, `part`, 32-bit length, payload, mask length),
while entries are fixed 38-byte rows and texts a continuous stream of
`^keyword(n) … ^end` chunks. Earlier eras use fixed 16-byte rows and are
normalized to the same shape. Part records are skipped: the reader builds the
score part only.

`mus/enigma.rs` projects those records onto a **minimal EnigmaXML** with the
same nodes the `.musx` reader already consumes: `options/clefOptions/clefDef`,
`others/staffSpec`, `others/measSpec`, `others/frameSpec`, `details/gfhold`,
`details/lyrDataVerse`, `entries/entry` and `texts/fileInfo|blockText|verse|
expression`. `mus::read_mus` then calls the same `build_score` as `read_musx`:
no pivot mapping is duplicated. Field sources:

| Legacy record | EnigmaXML / pivot |
| --- | --- |
| others class `0x00e7` (`IS`), words 8/15/16 | `staffSpec/staffLines`, `fullName`, `abbrvName` |
| others class `0x00b0` (`MS`), words 1/2/3/5/8 | `measSpec/keySig/key`, `beats`, `divbeat`, `barline`, `leftBarline` |
| others class `0x0092` (`FR`), 12-byte incidences | `frameSpec/startEntry`, `endEntry` |
| details class `0x0414` (`GF`), words 0/3-6 | `gfhold/clefID`, `frame1`…`frame4` |
| details class `0x041a`/`0x0454`, words 0/1 | `lyrDataVerse/lyricNumber`, `syll` |
| 38-byte entry rows, flags and TCD | `entry/dura`, `isNote`, `v2`, `note/harmLev`, `harmAlt`, ties, accidentals |
| text pool `^fileInfo(n)`, `^block(n)`, `^verse(n)`, `^expression(n)` | `texts/fileInfo`, `blockText`, `verse`, `expression` |

Only the uncompressed and zlib eras are decoded. The 1.x-2.6 Coda banner and
the 2001-2006 DCL compression are recognized but return
`Error::UnsupportedVersion`: the PKWARE DCL decoder (`blast`, third-party C)
was deliberately not ported, so no unverifiable substitute is used. A
clef-definition pool is synthesized (treble at index 0, bass at index 1)
instead of being decoded from legacy option records; the legacy key word is
passed through unchanged to `<key>` (the pivot already interprets it as a
signed byte). Part-specific records, slurs, articulations, tuplets,
measure-text expressions and legacy text encodings are not projected yet
(§ 5.2).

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
`Entries.cpp:2694-2718`): a layer's V2 stream gets its own voice slot, and
`layer` is the real Finale layer (0-based), not the rank among the frames
present in a `gfhold`. The pivot has only four voice slots per staff, while
denigma numbers eight streams. Voices are now allocated tick by tick: the
preferred slot `layer * 2 + v1v2` is used when free, the nearest free slot
otherwise; when all four slots are occupied, the extra streams are merged
into the same chord (notes and lyrics are appended, never overwritten). The
synthetic test `v2_with_layers_3_and_4_loses_no_note` counts the notes
actually attached to segments: all six streams survive. Clefs use
`clefDef/clefChar` (musx2mxl `helper.py:73-99`) rather than the glyph position
alone; the octave variants are mapped to `G8Vb`, `G8Va`, `F8Vb`, etc.

Enigma inserts (`^fontid(…)`, `^size(12)`, `^nfx(0)`, …) are removed from
visible text. Lyrics split on whitespace, non-breaking spaces, underscores
and hyphens, as in musxdom's `createSyllableInfo`.

Duration example: `1024` → quarter, `1536` → dotted quarter, `2048` → half.
Key values are signed bytes: `255` → −1 (one flat), `256` → 0, `2` → two
sharps. `divbeat=1024` → quarter, `512` → eighth.

## 4. Measurement (19 files)

### 4.1 Historical campaign (older corpus)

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

### 4.2 Re-measurement: 19 files + Finale export (December 2026)

The reference files have been freshly cloned from `musxdom/tests/data`,
`denigma/tests/data` and `denigma/example_sources`; their Enigma version is
newer than in § 4.1 (e.g. `version="27.4"` for `slur_ties`), so the absolute
counts differ from the historical table. The oracle is still musx2mxl 0.2.9.
"Notes" below counts every `<note>` element *including rests* (the pivot
arena holds only sounding notes). `slurs` counts `<slur type="start">`;
`ties`/`tied` count `<tie type="start">` / `<tied type="start">`.

| File | Parts | Measures | Notes | Rests | Voices | Slurs before → after / oracle | Ties ours/oracle | `tied` ours/oracle |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `1grave` | 3/2 | 57/38 | 259/259 | 5/5 | 1/2 | 10 → 10 / 9 | 16/16 | 16/0 |
| `clarinet38` | 1/1 | 1/1 | 3/3 | 0/0 | 1/1 | 0 → 0 / 0 | 0/0 | 0/0 |
| `crazy_jumps` | 1/1 | 8/8 | 23/23 | 13/13 | 2/1 | 0 → 0 / 0 | 2/4 | 2/0 |
| `cross_staffs` | 1/1 | 6/6 | 44/42 | 15/13 | 2/2 | 3 → 3 / 3 | 0/0 | 0/0 |
| `drumset` | 1/1 | 2/2 | 6/6 | 0/0 | 1/1 | 0 → 0 / 0 | 0/0 | 0/0 |
| `endingtext` | 1/1 | 31/31 | 31/31 | 31/31 | 1/1 | 0 → 0 / 0 | 0/0 | 0/0 |
| `exprlayers` | 1/1 | 1/1 | 7/7 | 3/3 | 2/2 | 0 → 0 / 0 | 0/0 | 0/0 |
| `finale_maestro_default` | 1/1 | 31/31 | 31/31 | 31/31 | 1/1 | 0 → 0 / 0 | 0/0 | 0/0 |
| `grace_tuplet` | 1/1 | 1/1 | 9/9 | 1/1 | 1/1 | 0 → 0 / 0 | 0/0 | 0/0 |
| `key77` | 4/4 | 20/20 | 44/44 | 20/20 | 1/1 | 0 → 0 / 0 | 0/0 | 0/0 |
| `nested_tuplets` | 1/1 | 1/1 | 9/9 | 1/1 | 1/1 | 0 → 0 / 0 | 0/0 | 0/0 |
| `ottavas` | 1/1 | 2/2 | 7/7 | 0/0 | 1/1 | 0 → 0 / 0 | 0/0 | 0/0 |
| `quintuplet` | 1/1 | 1/1 | 6/6 | 1/1 | 1/1 | 0 → 0 / 0 | 0/0 | 0/0 |
| `slur_ties` | 1/1 | 5/5 | 22/22 | 8/8 | 1/1 | **1 → 6** / 3 | 1/1 | 1/0 |
| `syllables` | 1/1 | 5/5 | 20/20 | 4/4 | 1/1 | 0 → 0 / 0 | 0/0 | 0/0 |
| `tie_across_gap` | 1/1 | 2/2 | 22/22 | 6/6 | 2/2 | 0 → 0 / 0 | 4/4 | 4/0 |
| `tupletSimple` | 1/1 | 1/1 | 4/4 | 1/1 | 1/1 | 0 → 0 / 0 | 0/0 | 0/0 |
| `wordext` | 1/1 | 4/4 | 15/15 | 3/3 | 1/1 | 0 → 0 / 0 | 0/0 | 0/0 |
| `wordexts` | 1/1 | 2/2 | 8/8 | 0/0 | 1/1 | 0 → 0 / 0 | 0/0 | 0/0 |
| **Totals** | **24/23** | **181/162** | **570/568** | **143/141** | **23/23** | **14 → 19 / 15** | **23/25** | **23/0** |

Only the slur column changes: the five recovered slurs are the two
same-entry forms and the three time-attached forms of `slur_ties`. No note,
rest, part, measure, voice or lyric count changes — in particular the voice
merging of § 3 keeps all 570 `<note>` elements. The oracle's lower slur count
comes from its `converter.py:782-784` typo (both endpoints read from
`startTermSeg`, so a same-entry form contributes a `start` but no `stop`).

Finale's own export `corelli/opus3no1/1grave.xml` for `1grave` has **3 parts,
57 measures, 259 notes + 5 rests, 10 slur starts (20 `<slur>` tags), 16
`<tie type="start">` and 16 `<tied type="start">`** — exactly our counts on
every one of those metrics. `scoretk/tests/finale.rs` now checks all four tie
tags against that file. Counting *all* `<tie>` and `<tied>` elements (start +
stop) gives **92 for scoretk versus 48 for musx2mxl** over the 19 files: this
is a notation convention, not five extra ties (see § 5).

Reproduction (the counts come from the CLI in `tmp/fr-*`, never versioned):

```sh
SCORETK_FINALE_CORPUS=/path/to/corpus/1grave.musx \
SCORETK_FINALE_EXPORT=/path/to/corpus/1grave.xml \
  nix develop -c cargo test -p scoretk --features finale-import --test finale
SCORETK_FINALE_CORPUS=/path/to/corpus/1grave.musx \
SCORETK_FINALE_CORPUS_DIR=/path/to/corpus \
  nix develop -c cargo test -p scoretk-finale-import
```

## 5. Known losses

### 5.1 Stable wasm contract

`Format::Mus` is a read-only facade format (`from_extension("mus")`,
signature detection, `read`, `write` refusal). Invariant 5 of `AGENTS.md`
was updated with the user's agreement: the wasm `formats()` array now has
**twelve** entries (`mus` read-only, between `capx` and `musx`), so Cantus
can offer the legacy format next to `.musx`. The function signatures are
unchanged; only the list content grew.


- **Part grouping** follows musxdom and Finale's own export, not musx2mxl when
  they disagree. A piano brace (`staffGroup/bracket/id=3`,
  `Details.h:732-743`) only merges staves that share an `instUuid` **and**
  have a hidden or empty name (`Document.cpp:411-425`). Corelli's two violins
  are named, so `1grave` has three parts (Finale export), while musx2mxl's
  two-part grouping is rejected. `cross_staffs` and `key77` have no
  `staffGroup` at all in their EnigmaXML and keep 2 and 4 parts.
  Voice 2 (`entry/v2`, `v2Launch`) owns its own pivot voice slot. A file
  combining V2 and layers 3–4 needs eight slots while the pivot has only four:
  voices are chosen per tick and, when all four are occupied, the extra
  streams are merged into the same chord. No note is lost, but the distinct
  MusicXML voice numbers of denigma (`staffIndex * 8 + layer * 2 + v1v2`)
  cannot be represented and the merged streams share one `<voice>` number;
  part-specific dynamics and ties on two merged streams of the same pitch may
  also become ambiguous. None of the 19 reference files uses that combination,
  so only the synthetic test covers it.
- **Part-view staff 32767** (`cmper=65400` in `instUsed`) is skipped: musx2mxl
  never exports its entries. In `endingtext` and `finale_maestro_default` the
  only `<note>` elements of the oracle are synthesized whole-measure rests on
  the empty real staff, which scoretk now emits too. Reading the virtual staff
  was tried and rejected: it produced 124 notes instead of 31 `<note>`
  elements (the four layers of that staff duplicate the same whole note).
- **Slurs** are projected as exactly one spanner per Finale smart shape, not
  one per marked endpoint. Measure lengths are correct (4/4 = one whole-note
  tick), so entries no longer overflow and duplicate their chords/slurs:
  1grave has 20 `<slur>` tags, as in Finale's export. Endpoint resolution now
  follows musxdom/denigma: an explicit `entryNum` wins, then
  `smartShapeEntryMark`, then the `edu` position of `startTermSeg`/`endTermSeg`
  (with a quarter-beat tolerance and a hidden anchor rest for floating ends).
  A slur whose two endpoints are the same entry is **kept** (zero length):
  musxdom `tests/entries/slurs.cpp:160-168` only rejects a backward span, and
  denigma `src/classify/smartshapes.cpp:541-546` emits a `curveStart` and a
  `curveStop` for it. This recovers five slurs in `slur_ties` (1 → 6 spanners);
  musx2mxl only reports three because of its `converter.py:782-784` typo.
- **Ties** are projected only when a `tieStart` matches a later `tieEnd` of
  the same pitch and voice. The 92/48 element mismatch against musx2mxl is a
  *notation convention*: MuseScore 4.7.4 and Finale's own export write both
  `<tie>` (sound level) and `<tied>` (notation level) for each link, while
  musx2mxl writes only `<tie>`. Our `<tie type="start">` count is 23/25: the
  two missing ones are unmatched `tieStart` flags in `crazy_jumps` (entries 40
  and 51); denigma `musicxml_notes.cpp:418-436` turns such flags into a
  let-ring tie, which the pivot cannot represent, rather than into a paired
  prolongation. There is no tie in excess. The pivot also has no let-ring
  field, so those two flags remain unprojected.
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
  endings and layout** are ignored. No page-break carrier was identified in
  the read EnigmaXML entries, so `Measure::page_break` is never set by this
  reader. Finale's measure repeat marks are not distinguished from ordinary
  barlines.

### 5.2 Legacy `.mus` losses

- **Coda-banner and DCL eras** are recognized but rejected as explicitly
  unsupported; they are not silently misread.
- **Linked parts** (class `0x011a`), part records and their masks are skipped:
  only the score part is built. A file whose music lives only in a part view
  (e.g. `F2008-parts-voiced`) has no notes in the resulting score.
- **Clefs** come from two synthesized definitions; original clef-option
  records, octave-clef variants and mid-measure changes are not decoded.
  **Key signatures** pass the legacy word through unchanged; custom/non-linear
  keys are not resolved.
- **Slurs, articulations, tuplets, measure expressions/dynamics, repeats,
  grace notes, cross-staff notes and layout** are not read from legacy
  records, even though the `.musx` reader supports them once the equivalent
  EnigmaXML nodes exist.
- **Text encoding**: chunks are decoded lossily as UTF-8; the pre-2012
  platform-specific glyph mapping (`docs/text_encoding.md` upstream) is not
  applied. Enigma inserts are left for `plain_text` to strip.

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
- `tests/voices.rs` (`v2_with_layers_3_and_4_loses_no_note` counts the notes
  attached to segments), `tests/slurs.rs` (same-entry, backward-span,
  EDU-attached, entry-marked slurs), `tests/articulations.rs`,
  `tests/staff_attributes.rs`, `tests/parts.rs`: reduced red/green tests for
  voices, slurs, articulation glyphs, per-staff clefs and keys, and
  piano-brace part grouping. With `SCORETK_FINALE_CORPUS_DIR`, `slurs.rs` also
  checks the six spanners of `slur_ties.musx`; with `SCORETK_FINALE_CORPUS`
  set to `1grave.musx`, `slurs.rs` and `parts.rs` check one spanner per slur,
  non-overlapping measures and three named parts.
- `crates/scoretk/tests/finale.rs` checks the 20 `<slur>` tags and all four
  `<tie>`/`<tied>` start/stop counts of `1grave` against Finale's own export
  (`SCORETK_FINALE_EXPORT`).
- `tests/corpus_measure.rs`: non-blocking counts over an external directory.
- `crates/scoretk/tests/finale.rs`: facade detection, `read`, `formats()` and
  refusal to write.
- `crates/scoretk-finale-import/tests/mus.rs`: builds a zlib-era `.mus` in
  memory (class records, 38-byte entries, CRC-32, zlib) and checks recognition,
  notes, measures, part name, lyrics and rejection of damaged input. With
  `SCORETK_MUS_CORPUS` it reads one real `.mus`; with
  `SCORETK_MUS_REFERENCE` it compares note/measure counts against Finale's
  own conversion of the same file to `.musx`. No fixture is versioned here.
- `crates/scoretk/tests/finale_mus.rs`: `Format::Mus` extension/name,
  signature detection and write refusal.

## 8. Legacy fixtures and reproducibility

The controlled `.mus`/`.musx` pairs used for measurement live in the MIT
`tests/evidence/` of <https://github.com/openmusx/finale-mus-reader> and the
`tests/data/inputs/legacy-mus/` of <https://github.com/rpatters1/denigma>;
none is versioned here. On the zlib-era pairs checked (F2008 and F2012
families), note and measure counts are identical to Finale 27's conversion
of the same documents; `F2008-16ths` has 8 notes / 1 measure on both sides,
and `F2008-F2006-lyric-vcs` has 11 notes / 4 measures / 3 lyrics on both
sides. The Coda and DCL fixtures are recognized and rejected as unsupported. Reproduction:

```sh
SCORETK_MUS_CORPUS=/path/to/F2008-16ths.mus SCORETK_MUS_REFERENCE=/path/to/-finale27/F2008-16ths.musx   nix develop -c cargo test -p scoretk-finale-import --test mus -- --nocapture
```
