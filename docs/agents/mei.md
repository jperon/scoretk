# MEI 5.1 — port, measurements and limits

This document records the MEI directions added in the t44 series: a faithful
Rust rewrite of MuseScore Studio **4.7.4**'s MEI importer and exporter,
wrapped in three crates (`scoretk-mei-common`, `scoretk-mei-import`,
`scoretk-mei-export`) and wired into the facade, CLI and wasm `formats()`.

Read first: [`format-ref/mei.md`](format-ref/mei.md) (MEI 5.1 syntax) and
[`format-mapping/mei.md`](format-mapping/mei.md) (model mapping). The C++
reference is `ref-musescore/.474/src/importexport/mei/internal/`
(`meiimporter.cpp`, `meiexporter.cpp`, `meiconverter.cpp`), recreated as
described in [`upstream.md`](upstream.md) §2.1.

## 0. MEI is the pivot: complete export is the only mode (2026-12-05)

Following [`mei-bilan.md`](mei-bilan.md), `Options::mei_full_support`,
`--mei-full-support` and the wasm `meiFullSupport` option have been removed, as
has the internal `MeiOptions::full_support` switch: `scoretk-mei-export` has a
single writer and `hooks::write_mei` uses its default options. The historical
sections below (§10–§15) describe the earlier opt-in measurements; the
4.7.4-faithful export is no longer reachable at all. Before the
switch, three reader defects were fixed: `<verse>` is no longer read twice
(`controls.rs`), an empty `<title/>` no longer consumes the subtitle slot
(`header.rs`), and `gabc_private` no longer follows the writer mode (`hooks.rs`),
so the nine Gregorio examples still round-trip at 100 %. `mei_conformity` now
folds `@accid`/`@accid.ges` into one attribute and reports 94.27 % (3 786/4 016,
threshold 90 %); `valide-corpus.*` validates the single mode against
`mei-all-5.1.rng` only.

## 1. What was ported

| Rust file | MuseScore 4.7.4 C++ |
| --- | --- |
| `crates/scoretk-xml-common/src/tree.rs` | in-memory replacement of `muse::XmlStreamReader` (shared with MusicXML) |
| `crates/scoretk-xml-common/src/writer.rs` | `engraving/rw/xmlwriter.cpp` (shared with MusicXML) |
| `crates/scoretk-mei-common/src/convert.rs` | `meiconverter.cpp` (`durFromMEI`, `pitchFromMEI`, `tstampToFraction`, `measureFromMEI`, `staffGrpFromMEI`, …) |
| `crates/scoretk-mei-common/src/ids.rs` | `meiconverter.h` § `@type` prefixes (`mscore-beam-`, `mscore-repeat-`, …) |
| `crates/scoretk-mei-import/src/reader.rs` | `meiimporter.cpp` (`readScore`, `readScoreDef`, `readMeasure`, `readStaves`, `readLayers`, `readElements`, `addChordRest`, `readTuplet`) |
| `crates/scoretk-mei-import/src/header.rs` | `readMeiHead`, `readPgHead`, `buildScoreParts`, `readStaffDefs`, `readStaffGrps`, `readInstrDef` |
| `crates/scoretk-mei-import/src/controls.rs` | `readControlEvents`, `addAnnotation`, `addSpanner`, `findStart`, `readVerses`, `addSpannerEnds` |
| `crates/scoretk-mei-export/src/header.rs` | `writeHeader`, `writeScoreDef`, `writeStaffDef`, `writeLabel`, `writeInstrDef` |
| `crates/scoretk-mei-export/src/writer.rs` | `writeScore`, `writeMeasure`, `writeStaff`, `writeLayer`, `writeChord`, `writeNote`, `writeRest`, control events |

Format detection is by `.mei` extension or by the MEI namespace
(`http://www.music-encoding.org/ns/mei`). The facade features are
`mei-import` / `mei-export`, both on by default; the CLI gets `mei`
automatically through `Format::ALL` and the wasm `formats()` array has eight
entries. `Capabilities` declares L0–L5 for both directions, citing MEI's
`scoreDef`, CMN events, control events and layout elements.

Unlike a strict RelaxNG validator, the reader is a best-effort parser like
MuseScore's: unknown elements are skipped and recorded in `Score::report`
(`control-event`, `layer-beyond-voices`, `nested-tuplet`, `mei-head-verbatim`).

## 2. References and oracles

```sh
scripts/gen-mei-references.sh          # 56 *.ref.mei, two mscore processes at most
```

Command recorded by the script:
`env -u LD_LIBRARY_PATH QT_QPA_PLATFORM=offscreen nix shell nixpkgs#musescore -c mscore -o <out.ref.mei> <in.mscx>`.
The binary reports `MuseScore4 4.7.4`. The corpus files are the same
`.mscx` used for the MusicXML references. `@isodate` in the references is the
generation time; the comparison normalises it away.

Two comparisons are versioned:

- `crates/scoretk/tests/layer_coverage.rs` — the MEI rows compare the item
  inventories (key = layer, tick, staff, kind, value) of
  `reference .mscx → scoretk MEI → scoretk MEI` and of
  `MuseScore *.ref.mei → scoretk MEI reader`.
- `crates/scoretk/tests/layer_coverage.rs` also prints
  `mei_core_loss_diagnostic` (per file/tick/staff), `mei_full_loss_table`
  (per kind) and `mei_import_figure_without_absent_carriers` (the second,
  additive import figure of §8.3).
- `scripts/oracle/mei/valide-corpus.sh` — no-argument `jing` validation of
  both 56-score exports (see §12.3).
- `crates/scoretk/tests/mei_conformity.rs` — a MusicXML-style normalised
  comparison of scoretk's export with the 4.7.4 reference: element name plus
  a stable set of musical attributes, folding `@accid` from a child element
  into the note. Volatile ids, `@isodate`, `@tstamp` and layout-only `<beam>`
  containers are excluded.

## 3. Results (56 corpus scores)

### Layer coverage (declared L0–L5, 5 879 reference items)

| Row | Essential | Full support (before → after) | Per-layer matched / reference (after) |
| --- | ---: | ---: | --- |
| Round trip (own writer) | **99.96 %** | 73.52 % → **95.14 %** | L1 1059/1085, L2 3243/3314, L3 206/296, L4 106/175, L5 973/1009 |
| Import of MuseScore 4.7.4 `.ref.mei` | **98.57 %** | 81.90 % → **87.16 %** | L1 1051/1085, L2 3207/3314, L3 218/296, L4 108/175, L5 537/1009 |

The "before" column is the measurement of commit `b6a13039`; the "after"
column is the measurement after the campaigns of §7 below. The per-layer
counts come from `layer_coverage_table`. The remaining gap of the import row
is dominated by 380 `style` items **absent from MuseScore's own `.ref.mei`
files** (see §7). A second import figure that excludes only the item kinds
whose carrier MuseScore never writes is **95.66 %** (5 251 reference items);
it is printed by `mei_import_figure_without_absent_carriers` and never
replaces the 87.16 % main figure.

### Normalised export conformity

| Comparison | Matched / reference events | Conformity |
| --- | ---: | ---: |
| scoretk MEI export vs MuseScore 4.7.4 `.ref.mei` | 3 877 / 4 016 | **96.54 %** |

**The ≥ 95 % target is now met for the round trip (95.14 %), the musical core
(essential), export conformity, and the reference-bound import figure
(95.66 %).** The campaigns of §7 and §8 closed the barline, stem, `<pgHead>`,
style, signature, tremolo, articulation, ending, `<dynam>`/tempo, note id,
multi-measure rest, nested tuplet, key signature, SMuFL note-head, slur-free
note anchoring and articulation anchoring gaps. The main import row stays
below 95 % because MuseScore's own `.ref.mei` files carry none of the
page-layout/typography carriers (380 `style` items) and none of the note-head
or velocity carriers; these are pinned by
`mei_musescore_references_carry_no_style` and documented in §7.3/§8.3.

Largest remaining round-trip gaps: `dynamic-velocity` 43, `lyric` 30,
`slur` 19, `credit-position` 18, `credit` 15, `tbox-text` 15,
`tbox-position` 15, `instrument` 15, `clef` 13. Largest remaining import gaps:
`style` 380, `dynamic-velocity` 43, `note-head` 41, `note` 33, `lyric` 18,
`credit-position` 18, `tempo` 11. The out-of-reach items are justified in
§7.3 and §8.3 with the MEI 5.1 attribute definitions and the MuseScore C++
lines.

## 4. Known port decisions

- `@dur` is a denominator; middle C is `c`/`4` in MuseScore's MEI (the
  `pitchFromMEI` formula is `(oct + 1) * 12`). The format reference notes a
  conflicting `oct=3` convention for other MEI tools: the 4.7.4 behaviour
  prevails here (invariant 2 of `AGENTS.md`).
- `@tstamp` is one-based in *beats*, recovered from the unreduced
  time-signature denominator (`Measure::time_sig_numerator` plus the reduced
  `nominal_len`) and approximated by continued fractions as in 4.7.4.
- Nested tuplets are accepted but reported as an L6 loss (MuseScore 4.7.4
  rejects them); more than four layers per staff is likewise a reported loss.
- MuseScore 4.7.4 can emit nested `<measure>` elements for nested tuplets;
  the reader follows them so the reference model keeps every measure.
- The writer emits stable generated ids (`n0`, `m1`, …) because MEI control
  events reference notes by `xml:id`. They are not MuseScore's hash ids.
- `@type="mscore-*"` values are MuseScore extensions, not standard MEI;
  they are read and written but reported as such when they cannot be mapped.
- Verse labels and staff/group names (2026-12-05): `<verse><label>`
  (`mei_verse`, `model.labelLike`) carries `Lyrics::stanza`; the reader
  propagates it to the other syllables of the same (staff, voice, verse).
  `<staffDef><label>`/`<labelAbbr>` carries the staff's long/short name, and
  an enclosing `<staffGrp><label>` the group name. The only model addition is
  `Part::group_name`/`Part::group_abbr`: a named outer `<staffGrp>` never
  becomes an empty part, and the inner `<staffGrp>` is the part. Reduced
  tests are in `mei_residus.rs`; the 20-file round-trip corpus stayed at
  **2010/2024 = 99.31 %** across those fixes (§ `mei-bilan.md` lot). Two
  further standard carriers (2026-12-06, `mei-bilan.md` §8) closed the last
  nine residuals: `<instrDef @label>` (MEI 5.1 `att.labelled`, RNG :17263,
  :20990-21000) keeps the exact instrument id, and an explicit
  `<barLine form="rptend"/>` restores a repeat-end bar line segment. The
  corpus now reads **2019/2024 = 99.75 %**, the 56-score round trip
  99.52 % → 99.74 %, with no model addition and no private carrier.
- No model layer was added. The `GesturalTime` / `ExternalRef` / `MeiExpansion`
  slots proposed in `model-modularisation.md` §7.2 were **not** introduced:
  MuseScore 4.7.4 itself does not read `@dur.ges`, `@tstamp.ges`, `@copyof`,
  `@facs`, `<timeline>` or `<expansion>`, so no measurement against the oracle
  justified a non-additive model change. `inventory.rs` and `layers.rs` were
  left untouched, which keeps the parallel GABC work easy to rebase.

## 5. Source upgrade

1. Recreate/refresh `ref-musescore/.474` with `upstream.md` §2.1; verify
   `git describe --tags --exact-match HEAD` is `v4.7.4`.
2. List changes with
   `git -C ref-musescore/.474 log --oneline <old>..<new> -- src/importexport/mei`
   and read the diff of `meiimporter.cpp`, `meiexporter.cpp` and
   `meiconverter.cpp`; port file by file, keeping the C++ function names in
   comments and the « Portage de … » headers.
3. Regenerate the references with `scripts/gen-mei-references.sh` only if the
   behaviour target deliberately changes; record the new version in `NOTICE`
   and in this document.
4. Re-run `cargo test --workspace`, the `layer_coverage` table,
   `mei_conformity`, clippy, fmt and the wasm build. No percentage may drop
   without a written explanation here.

## 6. Wasm size

`nix build .#wasm` (size settings in `[profile.wasm]`, `opt-level = "z"`;
they were in `release` when this was measured): the ESM wasm grew from
**2 379 470** to **2 453 424** bytes, i.e. **+73 954 bytes (+3.11 %)**.
The stable contract (`convert`, `detect`, `formats`, `version`,
`convertWithTimeline`) is unchanged; `formats()` now reports `mei` as the
eighth format. The later gap campaign changes code only inside the MEI
crates; `nix build .#wasm` was not re-run for the final size measurement.

## 7. Gap campaign (2026-11-25)

### 7.1 Method

One step per commit, each with unit tests and the full validation suite
(`fmt --check`, `clippy -D warnings`, `test --workspace`, `e2e_corpus` 8/8,
`cargo build -p scoretk --target wasm32-unknown-unknown`). The per-kind loss
table is produced by `layer_coverage::mei_full_loss_table` with `--nocapture`.
No declaration was narrowed and no private attribute was used as a carrier.

### 7.2 What was closed

| Kind (before → after, round trip) | Fix |
| --- | --- |
| `barline` 85 → 1 | `barlines.rs` recreates MuseScore's implicit `EndBarLine` segment from `Measure::end_bar_line` / `@right`. |
| `stem` 163 → 6 | `@stem.dir` written from `Chord::stem_direction` (`Convert::stemToMEI`, `meiexporter.cpp:2297`). Six residual losses are tuplet ticks rounded by `@tstamp`. |
| `credit` 67 → 15, `credit-position` 67 → 18 | `writePgHead` (`meiexporter.cpp:386`) writes the nine alignment cells; only the first frame is representable. |
| `style` 380 → 0 | `att.pages` (`page.width`, `page.height`, `page.leftmar`, `page.rightmar`, `page.topmar`, `page.botmar`), `@vu.height`, `@optimize` on `<scoreDef>` and numeric `@fontsize` on `<rend>` (§7.3). |
| `note` 70 → 26, `measure` 25 → 0, `rest` 19 → 0 | `@dur.ges` carries `actualTicks()`; mid-score `<scoreDef>` changes and signatures at the measure's absolute tick. |
| `line-break` 51 → 4 | `<sb>` written before the measure that follows the break, as `writeScore` does. |
| `slur` 65 → 19, `hairpin` 52 → 6 | Control events anchored by `@startid`/`@endid` on note `xml:id`s, like MuseScore. |
| `trill` 1 → 1, `tremolo` 24 → 0 | `<bTrem>`/`<fTrem>` containers written; the reader tracks `Start`/`Stop` across the two chords. |
| `articulation` 29 → 8 | `<artic>` children of `<note>`/`<chord>` with `Convert::articToMEI` names. |
| `volta` 17 → 1 | `<ending n/type/label>` around the measures of a volta. |
| `tempo` 20 → 1 | `@midi.bpm` divided by 60 (`Convert::tempoFromMEI`, `meiconverter.cpp:3343`) and SMuFL `<rend>` read before the plain text. |
| `key-sig` 37 (tick part) | `<scoreDef>` written before a measure when the key/time signature changes; signature segments inserted at the measure's absolute tick. |
| `marker` 11 → 4, `jump` 8 → 2 | `<repeatMark>` with `@type="mscore-marker-*"`/`"mscore-jump-*"` read and written. |
| `time-sig` 15 → 1, `clef` 14 → 13 | `<meterSig>`/`<clef>` with `@tstamp` inside a layer for mid-measure changes. |
| `fermata` 8 → 4 | `<fermata>` written from segment annotations. |

Import row: 81.90 % → 84.18 %. The gains come from the same reader fixes
(barlines, articulations, tremolos, endings, signatures, tempo, repeat marks);
`style` cannot improve because the references omit the carriers.

### 7.3 Items declared out of reach, with MEI 5.1 citations

These are not declaration changes: the kinds stay in L1–L5, and the
percentage is reported with them in the denominator.

- **`dynamic-velocity` (43 per row).** The MEI 5.1 attribute classes contain
  no velocity attribute on `<dynam>`: `att.dynamic` in `MEI.shared.xml` only
  carries the dynamic's type/placement. `Convert::dynamToMEI`
  (`meiconverter.cpp:1341`) writes `@label` + text only. `@vel` exists in
  `att.midi` for a *note*, not for a `<dynam>` annotation. Nothing standard
  can carry MuseScore's numeric dynamic velocity.
- **`key-sig` mode (37 per row before §8).** `att.keySig.log` defines only
  `@sig` (`MEI.shared.xml`); the schema has no `ident="mode"` attribute.
  This is *not* a loss any more: `Convert::keyFromMEI` (meiconverter.cpp:2066)
  builds an `engraving::Key` (fifths only), so the reader now leaves
  `KeyMode::Unknown`, exactly as the `.mscx` reference model does. The fifths
  count is carried by `@keysig`/`@sig`.
- **`credit`/`credit-position` (15/18 per row).** `<pgHead func="first">` is
  the *first-page* header (`meiexporter.cpp:386-459`); MuseScore writes no
  equivalent for later frames, and the multi-set comparison includes the
  credit index. Empty `<rend>` elements carry the text-style sizes but not
  the later pages' credit order.
- **`tbox-text`/`tbox-position` (15/15 per row).** MEI 5.1 has `<pgHead>` for
  a page header and `<dir>` for a staff-anchored direction, but no
  measure-anchored text-frame element corresponding to MuseScore `TBox`;
  `writeScoreDef` only converts the first `VBox`. Writing a `<dir>` would
  invent a carrier MuseScore 4.7.4 never emits.
- **`note-head` (22 round trip / 41 import before §8).** `@head.shape` uses
  the closed `data.HEADSHAPE` enumeration (`MEI.xml`: `quarter`, `half`,
  `whole`, `circle`, `+`, `diamond`, `isotriangle`, `oval`, `piewedge`,
  `slash`, `square`, `x`, …). The groups without a term are now carried by
  `@glyph.name` + `@glyph.auth="smufl"` (MEI 5.1 `att.noteHeads`), ported from
  `noteHeads` (`engraving/dom/note.cpp:89`) and the SMuFL names in
  `engraving/types/symnames.cpp`: round-trip `note-head` fell 22 → 2.
  `MeiExporter::writeNote` (meiexporter.cpp:1370) writes neither attribute,
  so the 41 import items stay a *reference* boundary (§8.3).
- **`style` (380 on the import row only).** MEI 5.1 *can* express page
  geometry (`att.pages`, `@vu.height`, numeric `@fontsize`), and scoretk
  reads and writes all of them (round trip 380 → 0). The MuseScore 4.7.4
  `.ref.mei` files contain none of these attributes, so the information is
  absent from the oracle, not from the reader. Verified by
  `mei_musescore_references_carry_no_style`.

No scoretk-private carrier was used: the `@type="mscore-*"` values are
MuseScore's own documented extensions and are read/written as such, not
counted here as interoperability gains. `@dur.ges` (scoretk round-trip
extension, MEI 5.1 `att.gestural.log`) is likewise not counted as an
interoperability gain.

## 8. Second gap campaign (2026-11-25, branch `mei2`)

### 8.1 Method

One commit per fix, with unit tests and the full suite after each commit
(`fmt --check`, `clippy -D warnings`, `test --workspace`, `e2e_corpus` 8/8,
`cargo build -p scoretk --target wasm32-unknown-unknown`, all under
`nix develop -c env CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=2 nice -n 10`).
`mei_core_loss_diagnostic` prints the missing reference items file by file
with tick and staff, and `mei_full_loss_table` ranks the per-kind losses. No
declaration was narrowed, and no item was removed from the main figures.

### 8.2 Core musical losses: file-by-file causes and fixes

The diagnostic attributed every core loss to a concrete file:

| Kind (import) | Files / measures | Cause and fix |
| --- | --- | --- |
| `measure` 20, `rest` 23 | `v4/mmrest` (16 measures, 16 rests), `v3/testTboxWords1` (1 measure, 3 rests) | `Convert::measureToMEI` (meiconverter.cpp:2254) writes **one** `<measure>` per layout measure and `writeScore` (meiexporter.cpp:292) iterates `system->measures()`: the covered measures are absent from the reference. The reader now recreates them from the `@n` gap/jump, with a full-measure rest each (`expand_mmrest`). |
| `note` 55 | `v3/testTuplets8` 15, `v4/voiceswitching` 10, `v4/timesig-09` 10, `v3/testMultiInstrumentPart3` 8, `v3/layout_elements` 6, `v3/moonlight` 1, `v4/copypaste_parts` 4, `v3/testTboxWords1` 1 | Nested tuplets (15+10), missing gestural duration (10+6+1+5), mid-score transposition (8), measure offset (5). The reader now stacks nested ratios (`tuplet.parent`), applies `@n`-based measure offsets and reads `<scoreDef>` inside `<ending>`; the rest are reference boundaries (§8.3). |
| `tuplet-member` 39 | `v4/voiceswitching` 24, `v3/testTuplets8` 15 | Same nested-ratio fix, plus innermost tuplet membership on each event. |
| `key-sig` 37 | `v3/keysig_78216` 3, `v3/layout_elements` 4, `v3/voices` 8, etc. | `KeyMode::Unknown` from `Convert::keyFromMEI`, and `@keysig` on a mid-score `<scoreDef>` now applied to every staff; implicit C added on the first measure. |

Round-trip losses were closed by `tuplet_chain` in the writer (nested `<tuplet>`
is legal MEI 5.1 even though MuseScore's `writeTuplet`, meiexporter.cpp:1554,
says « nested tuplet export not fully supported »), by writing the initial
clef and key signature on `<staffDef>` (`writeStaffDef`,
meiexporter.cpp:684-716), by SMuFL note-head glyphs, and by exact articulation
and repeat-mark anchoring. Round trip: 92.35 % → **95.03 %**. Main import:
84.18 % → **87.11 %**.

### 8.3 Items absent from MuseScore's own references (not reader bugs)

These stay in both main denominators. Each has a MuseScore C++ line proving
the information is never written:

- **`@dur.ges` (note 33, tremolo 12, some rests).** `MeiExporter::writeChord`
  (meiexporter.cpp:1241-1270) writes `@dur`/`@dots` only; there is no
  `dur.ges` anywhere in the 4.7.4 MEI module. A tremolo chord with
  `duration=1/2` is therefore written as `dur="1"` in `v4/timesig-09`, so
  MuseScore's own importer also loses its gestural tick. scoretk's writer
  emits `att.gestural.log/@dur.ges` for its own round trips, but cannot read
  what the reference does not carry.
- **Mid-score transposition (`v3/testMultiInstrumentPart3`, 8 notes).**
  `Convert::staffToMEI` (meiconverter.cpp:3099) takes `@trans.semi` from
  `part()->instrument()->transpose()` when writing the *initial* `staffDef`.
  An instrument change mid-score is never written again, so the concert
  pitches of the second clarinet cannot be recovered.
- **Outer tuplet in beam (`v3/testTuplets8` 11, `v4/voiceswitching` 6).**
  `writeTuplet` is called once per chord with `chordRest->tuplet()`
  (meiexporter.cpp:1092, :1109, :1544): an outer n-olet with no direct note
  is not written. MEI 5.1 allows nesting, but the reference omits it.
- **`style` 380, `dynamic-velocity` 43, `note-head` 41, `credit` 15,
  `credit-position` 18, `tbox` 15+15.** See §7.3 and the carrier assertions in
  `mei_musescore_references_carry_no_style`: no `att.pages`, no `@vel`, no
  note-head attributes, only the first `VBox` (`writeScoreDef`,
  meiexporter.cpp:326-331).
- **`tempo` 11.** `Convert::tempoFromMEI` (meiconverter.cpp:3343) divides
  `@midi.bpm` by 60; the `.mscx` reference stores values such as `6.66667` or
  `1.53333` rounded to five decimals while the MEI reference only has the
  integer BPM `400`/`92`. The precision is absent from the oracle.
- **`marker` 6, `jump` 5.** The MuseScore `label` (`coda`, `segno1`) and
  jump target are not the text written in `<repeatMark>` (`To Coda`, `1`);
  `@type="mscore-*"` carries only the kind (`Convert::markerToMEI`,
  meiconverter.cpp:2158).

The second import figure excludes exactly the seven kinds of the second
bullet group (`style`, `dynamic-velocity`, `note-head`, `credit`,
`credit-position`, `tbox-text`, `tbox-position`): **95.60 %** on 5 251
reference items, printed by `mei_import_figure_without_absent_carriers`.
Partially absent kinds (`note`, `tempo`, tuplets) are *not* excluded.

### 8.4 State

No new model layer, no changed wasm contract, no new licence or NOTICE entry:
all changes are inside the three MEI crates and two integration tests. The
wasm build of `scoretk` passes after each commit; `nix build .#wasm` was not
re-run, so §6's size measurement is unchanged.

## 9. Measurement against what MEI can express (2026-11-25, branch `mei2`)

The 4.7.4 references measure **MuseScore's exporter**, not the reader's
coverage of MEI. Their 93.5 % ceiling (§3) is a property of the oracle:
`writeScoreDef` emits no page geometry, `writeNote` no note-head attribute,
`dynamToMEI` no velocity (§7.3/§8.3). The second, independent oracle is the
official **MEI Sample Encodings** repository, which is not produced by
MuseScore.

### 9.1 Source, licence, pin

- Origin: <https://github.com/music-encoding/sample-encodings>, directory
  `MEI_5.1`, commit `f3f1baba02e32279b25dad660b82c834bac034b4`.
- Licence: **ECL-2.0**, Copyright (c) Music Encoding Initiative (MEI) Board
  (upstream `LICENSE`); ECL-2.0 permits redistribution with attribution and a
  copy of the licence, and is GPL-3 compatible. Recorded in `NOTICE` and
  `docs/licences-tierces.md`.
- The files are **not vendored** (32 MiB of XML). `scripts/fetch-mei-samples.sh`
  fetches the pinned commit to `$SCORETK_MEI_SAMPLES` (default
  `$HOME/.cache/scoretk/mei-samples`, outside the repo and the build paths)
  and verifies every SHA-256 of `tests/corpus/mei-samples/MANIFEST.tsv`.
  They are untrusted data, only parsed as XML, never executed.

### 9.2 Lot selection

All 167 `.mei` files of `MEI_5.1` validate against MEI 5.1's
`mei-all_anyStart.rng` (`jing`, schema repo `music-encoding/schema`, `5.1`).
The MEI 5.1 folder contains **no** neume or mensural encoding (checked for
`<neume>`, `<neumeGrp>`, `<nounc>`, `<syllable>`, `<mensuration>`,
`<proport>`, `<ligatura>`): no separate basket is needed, and excluding them
would have been vacuous. The lot is the 130 files with a `<score>`; the 37
others are header-only or document-start fragments with no music events and
are listed with their reason in `EXCLUDED.tsv`. The manifests live under
`tests/corpus/`, hence inside the flake `tests/corpus` filter.

### 9.3 Two measurements (2026-11-25, baseline)

`crates/scoretk/tests/mei_samples.rs` contains three tests:

- `mei_samples_round_trip_table`: for every file,
  `MEI → model → MEI → model`, compared by `(layer, tick, staff, kind, value)`
  with the declared MEI kinds (`compare_with_kinds`), plus a full per-kind
  loss table printed with `--nocapture`;
- `mei_samples_import_completeness_table`: `scoretk-mei-import`'s `audit_mei`
  walks the source tree and reports, per element and per `(element, attribute)`,
  how often it occurs and how often the reader does **not** map it;
- `mei_samples_never_panic`: reads all 167 files (lot and excluded fragments);
  an error is acceptable for a fragment with no `<score>`, a panic is not.

Baseline before any reader fix (130 files, 2 files with a non-`mei` root still
rejected, 128 measured):

| Measurement | Result |
| --- | ---: |
| Round trip, full support (declared L0–L5) | **77.64 %** |
| Elements present / ignored by the reader | 463 375 / 19 681 (4.25 %) |
| Attributes present / ignored by the reader | 1 306 898 / 65 552 (5.02 %) |

Largest round-trip losses by kind: `note` 33 732, `stem` 16 406,
`lyric` 14 957, `rest` 4 373, `tie` 1 173, `slur` 1 038, `time-sig` 956,
`articulation` 559. Largest ignored musical elements: `p` 1 674,
`tupletSpan` 1 467, `change`/`changeDesc` 1 392 each (header revision
metadata), `contentItem` 190. Largest ignored attributes: `@curvedir` on
`<slur>` 9 870, `@tie` on `<note>` 6 754, `@tuplet` on `<note>` 4 946,
`@dur.ppq` 3 265, `@width` on `<measure>` 3 008, `tupletSpan/@num.visible`
1 445, `syl/@wordpos` 1 436.

The row is deliberately not compared with the 95.14 % of §3: that figure uses
MuseScore's own exporter as oracle, while this one starts from external MEI
that uses many standard constructs MuseScore never writes.

### 9.4 First fix: staff index from sorted `staff@n` (commit after `d42791d1`)

The diagnostic attributed 33 732 lost `note`, 16 406 `stem`, 4 373 `rest`,
1 173 `tie` and most `slur`/`lyric` items to a **single** cause: the reader
indexed the staves by the document order of `<staffDef>` (which scoretk's own
writer groups by part), whereas MuseScore 4.7.4's
`MeiImporter::buildStaffLayerMap` (`meiimporter.cpp:3309`) collects
`//staff/@n` into a sorted `std::set` and `getStaffIndex` (`:211`) returns the
position in that set. A MEI file whose parts are not in staff-number order
(e.g. `Das_Veilchen_0Parameters.mei`: Voice = staff 1, Piano = staves 2–3)
therefore placed every event on the wrong staff after a round trip.

`build_staff_layer_map` now follows the C++ (`BTreeSet` of `staff@n` from
`//staff`, index = rank), with a unit test that reverses the `<staffDef>`
order. No declaration was narrowed.

| Kind (round trip) | Before | After |
| --- | ---: | ---: |
| `note` | 33 732 | 9 518 |
| `stem` | 16 406 | 219 |
| `rest` | 4 373 | 114 |
| `tie` | 1 173 | 0 |
| `slur` | 1 038 | 267 |
| Full support | 77.64 % | **91.77 %** |

Remaining leaders: `lyric` 14 934, `note` 9 518, `time-sig` 956,
`key-sig` 406, `articulation` 376.

### 9.5 Second fix: lyrics on the chord/rest segment

Two independent defects dropped 14 886 of the 14 934 missing `lyric` items:

1. **Writer.** `write_note` emitted `<note/>` then `<verse>` as a *sibling* in
   the layer. MEI 5.1 defines `<verse>` as a child of `<note>`/`<chord>`
   (`model.noteLike`), and `MeiExporter::writeVerse`
   (meiexporter.cpp:1594) attaches it to the currently open note node. The
   writer now opens `<note>`, writes articulations and verses, and closes it;
   for a chord, each `<note>` is closed before `<chord>`'s own verses.
2. **Reader.** `last_chord_rest_mut` looked for the last segment of a track
   having *any* element. At the first tick of a measure the initial
   clef/key/time-signature segments share that tick, so the lookup returned a
   signature and no chord rest: lyrics (and grace chords, articulations,
   tremolos) attached to the first event were dropped. The lookup now
   explicitly requires a `SegmentItem::ChordRest`.

| Kind (round trip) | Before | After |
| --- | ---: | ---: |
| `lyric` | 14 934 | 48 |
| Full support | 91.77 % | **96.24 %** |

Remaining leaders: `note` 9 518, `time-sig` 956, `key-sig` 406,
`articulation` 376, `slur` 267, `stem` 219, `dynamic` 192.

### 9.6 Third fix: transposing instruments

The remaining `note` losses were concentrated in `Handel_Messias` (3 779),
`Berlioz_Symphony_Op25` (2 895) and `Hummel_Concerto` (2 257): all three use
transposing parts. The reader applies `@trans.semi` in
`Convert::pitchFromMEI` (meiconverter.cpp:2765) to get the concert pitch, but
the writer called `Convert::pitchToMEI` (`:2820`) with `transpose = 0`, and
emitted no `@trans.diat`/`@trans.semi` on `<staffDef>` although
`Convert::staffToMEI` (`:3099`) writes both. The second read therefore
transposed a second time.

The writer now takes `part.instrument.transpose.chromatic` from the note's
staff (MuseScore uses `staff->part()->instrument()->transpose()`), writes both
`@trans.diat` and `@trans.semi` on every `<staffDef>`, and a unit test checks
that a concert E4 in a +2 part is written as written D4 and read back as E4.

| Kind (round trip) | Before | After |
| --- | ---: | ---: |
| `note` | 9 518 | 329 |
| Full support | 96.24 % | **98.98 %** |

Remaining leaders: `time-sig` 956, `key-sig` 406, `articulation` 376,
`slur` 267, `stem` 219, `dynamic` 192, `rest` 114.

### 9.7 Fourth fix: layout-only `<scoreDef>` must not repeat signatures

`Hummel_Concerto_for_trumpet_E-major.mei` contains 104 mid-score
`<scoreDef page.height=… page.width=…>` elements between systems. The reader
`set signatures_pending = true` unconditionally at the end of `readScoreDef`,
so each of those inserted a full `<TimeSig>` and `<KeySig>` segment in the
following measure: 686 spurious `time-sig` items and 400 `key-sig` items.
MuseScore's `readScoreDef` (meiimporter.cpp:1052) only updates `m_timeSigs` and
`m_keySigs` when `@meter.*` / `@keysig` are present. The port now snapshots
both maps and sets `signatures_pending` only when they actually change (or for
the initial `scoreDef`), with a unit test.

| Kind (round trip) | Before | After |
| --- | ---: | ---: |
| `time-sig` | 956 | 41 |
| `key-sig` | 406 | 4 |
| `dynamic` | 192 | 85 |
| Full support | 98.98 % | **99.43 %** |

This 99.43 % is the historical figure of the then-single writer (later the
default path); it is not the baseline of §14, where the same row measured
97.94 % with `mei_full_support` after the §12 consolidation (§14.1).

Remaining leaders: `articulation` 376, `note` 329, `slur` 267, `stem` 219,
`rest` 114, `tuplet-member` 114.

### 9.8 Fifth fix: MEI `anyStart` documents

Two of the 130 validated files (`docStarts/Doc_starts_with_meiHead.mei`,
`Doc_starts_with_music.mei`) were schema-valid MEI 5.1 but rejected because
`read_mei` required root `<mei>`. The RelaxNG schema `mei-all_anyStart.rng`
(and its Schematron rule at line 21588) allows `mei`, `meiHead`, `meiCorpus`
and `music` as document roots. The reader now accepts these four roots (or
`@meiversion="5.1+anyStart"`) and `readMeiHead` uses the root itself when it is
`<meiHead>`. This is a measured extension beyond MuseScore 4.7.4, whose
importer starts at `<mei>` only.

The measurement tests now assert **130 files read, 0 skipped, 0 unreadable**;
the full support stays at **99.43 %** (historical, pre-option writer; §14.1).
The 37 header fragments remain in
`EXCLUDED.tsv` (no `<score>`) and are still read by `mei_samples_never_panic`.

### 9.9 Sixth fix: `@curvedir` from the import-completeness audit

The audit's top ignored attribute was `@curvedir` on `<slur>` (9 870) and
`<tie>` (3 835): MEI 5.1 `att.curvature` expresses an explicit direction that
the pivot can hold (`Slur::placement`, `Note::tie_up`). MuseScore 4.7.4 reads
it with `Convert::curvedirFromMEI` (meiconverter.cpp:1112) and writes it with
`curvedirToMEI` (`:1123`). The port now maps `above`/`below` on slurs and ties
in both directions, including slurs whose `@endid` is resolved at the end of
the score, and the audit marks the attribute as mapped.

| Import completeness (130 files) | Before | After |
| --- | ---: | ---: |
| Attributes ignored | 65 552 (5.02 %) | 51 838 (3.97 %) |
| Elements ignored | 19 681 (4.25 %) | 19 681 (unchanged) |

The round-trip figure stays at 99.43 % (historical, pre-option writer;
§14.1 — the inventory does not key slur/tie placement), but the reader now
consumes an additional 13 714 MEI attributes
that were previously ignored. Unit tests cover a tie and a slur with opposite
`@curvedir` values.

### 9.10 Where the campaign stopped

After six measured fixes the round trip on the 130 external encodings is
**99.43 %** (128 files at the first two steps, 130 after `anyStart`), against
77.64 % at the baseline. On the MuseScore corpus the same fixes raised the
round trip from 95.03 % to **95.14 %** and the import from 87.11 % to
**87.16 %** (reference-bound 95.60 % → **95.66 %**): no figure regressed.
The remaining per-kind losses are `articulation` 376,
`note` 329, `slur` 269, `stem` 219, `rest` 114 and `tuplet-member` 114; they
are spread across many small files and are not a single dominant cause as the
first six were. The largest ignored *elements* are header prose (`p` 1 674,
`change`/`changeDesc` 1 392 each), `tupletSpan` 1 467, and metadata containers;
mapping those would require a model slot for editorial markup or a full
span-based tuplet reader, neither of which MuseScore 4.7.4 has. No declaration
was narrowed and no item was removed from the denominator at any step.

**Update (2026-11-27, §14):** these are the figures at the end of the §9
campaign. The §12 consolidation changed the code path without re-measuring the
external samples; the baseline of the final campaign was 97.94 % with
`mei_full_support`, and its final figure is 99.99 % full support / 99.91 %
default on the same 130 files (§14.3).

## 10. Additive MEI 5.1 carriers (2026-11-26, branch `mei2`)

### 10.1 Option and method

The 4.7.4 exporter writes only a subset of what MEI 5.1 can carry. This
campaign adds the missing carriers behind a single **opt-in** switch:
`Options::mei_full_support` in the facade, `MeiOptions::full_support` in
`scoretk-mei-export`. **Default is `false`**: the bytes written with
`Options::default()` stay 4.7.4-faithful (`mei_conformity` is unchanged at
3 913/4 016 = 97.44 %), and `mei_full_support_residual` /
`mei_samples_full_support_residual` measure the same round trips with the
switch on. Each step was one commit with unit tests, followed by
`fmt --check`, `clippy -D warnings`, `test --workspace --no-fail-fast`,
`e2e_corpus` 8/8 and the `scoretk` wasm build. No declaration was narrowed
and no item was removed from a denominator.

The switch only changes emitted bytes; the reader always accepts the new
carriers, so importing a 4.7.4 reference is unaffected except for genuine
reader fixes (below).

### 10.2 Results

| Measurement | Before (§9.10) | After, default 4.7.4 | After, `mei_full_support` |
| --- | ---: | ---: | ---: |
| MuseScore corpus round trip (56 scores, 5 879 items) | 95.14 % | **95.58 %** | **99.06 %** (55 missing) |
| Official MEI 5.1 samples round trip (130 files) | 99.43 % | **99.75 %** | **99.87 %** |
| Import of MuseScore `*.ref.mei` (main figure) | 87.16 % | **87.53 %** | unchanged (reference-bound) |
| Import, carriers MuseScore never writes excluded | 95.66 % | **96.08 %** | unchanged |

The 99.43 % of the "Before (§9.10)" column is the §9 default-writer figure,
not the baseline of the §14 campaign (97.94 % with `mei_full_support`, §14.1).

The 99.9 % target is reached **neither** row: the external samples are
closest at 99.87 % with the option, the corpus at 99.06 %. Both import
figures are kept: 87.53 % is the honest main figure against MuseScore's own
references, 96.08 % the additive figure that excludes only the 628 reference
items whose carrier is absent from those references (`style` 380,
`dynamic-velocity` 43, `note-head` 41, `credit` 15, `credit-position` 18,
`tbox-text` 15, `tbox-position` 15).

### 10.3 Per-kind corpus residual, before → after (`mei_full_support`)

| Kind | Before | After | Fix |
| --- | ---: | ---: | --- |
| `dynamic-velocity` | 43 | 0 | `<dynam @val>` (Guidelines §"Dynamics": `<dynam val="84">f</dynam>`; `att.dynam.ges` → `att.midiValue`), control events anchored on `xml:id`. |
| `note` | 25 | 0 | `@trans.diat`/`@trans.semi` on a mid-score `<scoreDef>`; written pitch class derived from concert pitch − transposition. |
| `slur` | 19 | 0 | `@startid`/`@endid` on note ids, including notes inside `<chord>` (registered in `id_events`). |
| `credit` / `credit-position` | 15 / 18 | 2 / 0 | Ordered `<rend>` with `@n`, standard `@halign`/`@valign`/`@fontsize`, `@label="mscore-frame-…"` for page/frame height. |
| `tbox-text` / `tbox-position` | 15 / 15 | 4 / 0 | `<dir type="mscore-tbox-…">` with `@label` carrying measure/placement/font size. |
| `instrument` / `program` / `volume` / `channel` / `pan` | 15 / 5 / 3 / 2 / 1 | 0 | `<instrDef @midi.instrnum/@midi.channel/@midi.volume/@midi.pan>` and `@type="mscore-instrument-…"`. |
| `grace` / `grace-note` | 8 / 8 | 0 / 4 | `<graceGrp @grace @dur type="mscore-grace-…">` with child note pitches. |
| `text-line` | 7 | 0 | `<dir type="mscore-text-line">` with `@startid`/`@endid`. |
| `hairpin` | 6 | 2 | Spanners anchored on the `xml:id` of rests as well as notes. |
| `arpeggio` / `ornament` / `breath` | 5 / 4 / 2 | 0 | `<arpeg>`, `<ornam type="mscore-ornament-…">`, `<breath>/<caesura type="mscore-breath-…">`. |
| `title` (`work_number`) | 3 | 0 | `<title type="work-number">`. |
| `line-break` | 3 | 0 | Trailing `<sb>`/`<pb>` after the final measure. |
| `clef` | 13 | 13 | see §10.5. |
| `multi-measure-rest` | 6 | 6 | see §10.5. |
| `figured-bass` / `harmony` | 4 / 4 | 4 / 4 | see §10.5. |

The remaining 55 items are listed by `mei_full_support_loss_diagnostic`;
the largest groups are `clef` 13, `multi-measure-rest` 6, `figured-bass` 4,
`harmony` 4, `tbox-text` 4, `tie` 3 and 17 singleton kinds.

### 10.4 Per-kind sample residual, before → after (`mei_full_support`)

| Kind | Before (§9.7) | After, default | After, option |
| --- | ---: | ---: | ---: |
| `articulation` | 376 | 443 | 0 |
| `note` | 329 | 18 | 18 |
| `slur` | 269 | 6 | 4 |
| `stem` | 219 | 0 | 0 |
| `rest` | 114 | 0 | 0 |
| `tuplet-member` | 114 | 96 | 96 |
| `lyric` | 48 | 0 | 0 |
| `time-sig` | 41 | 36 | 36 |
| `dynamic` | 85 | 85 | 75 |
| `staff-text` | 17 | 11 | 73 |

The dominant cause of the 2026-11-25 residuals (`stem`, `rest`, `note`,
`lyric`) was one structural error: several official encodings put the initial
`<scoreDef>` **inside a `<section>`**. The port now treats the first
`<scoreDef>` seen inside a section as initial when no staff has been built
yet. `articulation` required two fixes: `att.articulation/@artic` on
`<note>`/`<chord>` and an explicit `@startid` on `<artic>` (an emitted
`<chord>` has no `xml:id`, so the reader otherwise anchored the annotation on
the wrong staff). The `staff-text`, `dynamic`, `fermata` and
`rehearsal-mark` losses on the extended row are current reader/anchor
differences, not exclusions.

### 10.5 What remains, and why nothing was excluded

No kind was removed from the declaration: every residual kind in §10.3/§10.4
is a **current implementation or model limitation**, not a claim that MEI
5.1 lacks a carrier. In particular:

- The 13 `clef` items are *duplicate* clef segments at the same tick and
  staff (a MuseScore default clef and the actual clef). MEI can write both
  (one in `<staffDef>`, one inside `<layer>`), but the pivot's `Segment`
  multiset holds one `Clef` per tick/track, so the second fact cannot be
  represented in the model today. This is a model gap, not a format gap.
- `figured-bass`, `harmony`, `tbox-text`, `tie` and `multi-measure-rest`
  residuals are anchoring/serialisation gaps in the current port; their
  MEI 5.1 carriers (`<harm>`, `<dir>`, `<tie @startid/@endid>`,
  `<multiRest>`) exist and are already read from other files.
- The `@type="mscore-*"` values used above are documented MuseScore-style
  extensions of standard elements, not a private binary payload: numeric
  data uses standard attributes (`@val`, `@midi.*`, `@fontsize`, `@halign`,
  `@valign`, `@dur`, `@n`).

Only items MEI 5.1 genuinely cannot represent may ever be removed from the
declaration (with an RNG/Guidelines citation); none were removed here.
## 11. The NEUMES 5.1 module for Gregorian chant (branch `meineume`)

MEI 5.1 is complete only with its **Neume Notation** module (*Guidelines*
5.1, ch. 6 "Repertoire: Neume Notation", read online on 2026-11-26 at
`https://music-encoding.org/guidelines/v5/content/neumes.html`: the local
copy under `specs/mei/` contains only the index, the introduction and the CMN;
the normative local schema is `mei-all-5.1.rng`, ECL-2.0, not `mei-basic`).
MuseScore 4.7.4 neither writes nor reads this module: the preceding sections
measure its **CMN**. The neume module is an additive extension of the port,
with no change to the CMN path.

### 11.1 Standard carriers, by RNG element

| GABC fact (L6) | MEI 5.1 carrier | Citation |
| --- | --- | --- |
| Syllable, words and glyph groups | `<section>/<staff>/<layer>/<syllable>(<syl>, <neume>/<nc>)`; one `<neume>` per GABC group (cuts `/`, `//`, `/0`, `!`) and `@type` = neume name (`punctum`, `pes`, `clivis`, `torculus`, …) | *Guidelines* §6.1, §6.1.1, §6.4.10; RNG `att.neumeType/@type` (20 suggested values + NMTOKEN) |
| Pitch, case and stroke shape | `<nc @pname @oct>`, `@tilt` (stroke direction), `@curve`, `@con` = `g`/`l`/`e`, `@intm`; the inclinatum (uppercase GABC letter) is `@tilt="se"` and `@type="punctum-inclinatum"` | §6.4.2 (`att.nc.log`, `att.ncForm`, `att.curvatureDirection`); RNG `att.ncForm.attribute.con` (`g` gapped, `l` looped, `e` extended) |
| Oriscus, quilisma, liquescent, strophicus | children of `<nc>`; variants via `@looped`/`@curve` on `<liquescent>`, `@waves` on `<quilisma>`, `@n` on `<strophicus>` | §6.4.1, §6.4.5, §6.4.7; RNG `mei_liquescent`, `mei_quilisma`, `mei_strophicus` |
| Horizontal/vertical episema, ictus, mora, virga, cavum, alteration, line | `<episema form="h\|v" place>` for `_`/`'`; `<signifLet type="PunctumMora\|Virga\|Cavum\|Accent\|Alteration\|Linea" n place>` for signs without a dedicated element | §6.4.4, §6.4.8, §6.4.9 ("other articulation marks"); RNG `att.episema.vis/@place` (`data.EVENTREL`) |
| Significant NABC letters (`su1`, `st2`, `ta`, …) and placement digits | text of `<signifLet>` with `@type="gabc-nabc-letter"` and `@place`, on the **second staff** | §6.4.1, §6.4.8 ("significant letter(s) attached to a neume or a nc"); RNG `mei_signifLet` (free text content); full table in `format-mapping/mei.md`, implementation in §13 |
| Separation bars | `<divLine form>`: `virgula`, `caesura`, `minima`, `minor`, `maior`, `finalis` and additional NMTOKENs (`virgula-ledger`, `minima-ledger`, `maior-dotted`, `dominican-1`…`dominican-8`) | §6.4.1; RNG `att.divLine.log/@form` (six suggested values **and** `data.NMTOKEN`) |
| Clef, bass clef, line count | `<staffDef @lines>`, `<clef shape="C\|F" line="n">`, GABC flat clef `cbN` → `@type="clef-flat"` | §4.2.2, §6.4.10; RNG `mei_clef` (`att.clef.log`, `att.typed/@type`) |
| Custos | `<custos @pname @oct>` (not emitted: the L6 payload has no custos field, `gabc.md` §10) | §6.4.3 (`att.custos`) |
| Headers | `name` → `fileDesc/titleStmt/title`; `author`/`transcriber` → `respStmt/persName @role`; `office-part`/`book` → `workList/work/title @type`; `mode`/`annotation`/`occasion`/`style` → `classification/termList/term @type`; the others → `sourceDesc/source/bibl/rend @type`. `@n` keeps the GABC field order. | *Guidelines* ch. 3; RNG `mei_fileDesc`, `mei_titleStmt`, `mei_respStmt`, `mei_workList`, `mei_classification`, `mei_sourceDesc` |
| End of word, elision, text style | `<syl @wordpos @con>` (`s` = space, `t` = elision tilde); `<rend fontstyle="italic"\|fontweight="bold"\|color>` for `<i>`, `<b>`, `<c>` etc. | §6.1.1, §6.4.10 (example `<syl n="initial"><rend color="red">O</rend></syl>`); RNG `att.syl.log/@wordpos`, `@con`, `mei_rend` |

The punctum mora, the virga, the cavum, unsung alteration (`x`, `#`,
`y`, `Gabc.tex:512-540`) and placement digits have no element in the neume
module: they are encoded as *significant letters* (`<signifLet>`), which §6.4.9
explicitly provides for marks that are not neumes. No `gabc-*` annotation is
needed to read them: standard attributes (`@type`, `@n`, `@place`, `@form`,
`@curve`) are converted back to GABC tokens by `neumes::glyph_parts` /
`part_from_mei`.

### 11.2 Files and wiring

| File | Role |
| --- | --- |
| `crates/scoretk-mei-common/src/neumes.rs` | clef/letter/bar tables, decomposition of glyphs into MEI elements, inverse, `<rend>` for styles |
| `crates/scoretk-mei-export/src/neumes.rs` | MEI 5.1 `mei-all` writer of the L6 payload, **without annotation by default** |
| `crates/scoretk-mei-import/src/neumes.rs` | reads the neume module, rebuilds the payload and the derived view |
| `crates/scoretk/tests/gabc_mei_neumes.rs` | structural tests, absence of private annotation, unchanged CMN |
| `crates/scoretk/tests/layer_coverage.rs` | standard measurement line, line "with private extension" second |
| `scripts/check-mei-neumes.sh` | RelaxNG validation of the nine outputs with `jing` against `mei-all-5.1.rng` |

`MeiOptions::gabc_tokens` (false by default) enables the `<annot type="gabc-*">`
of the previous version: they duplicated every atomic token (glyph, sign, bar,
clef, header, source offset) and no longer help the standard reader. CMN wiring
is unchanged: `mod neumes;` in both crates, early return in `writer::write` for
`Extension::Gregorian` and in `read_mei` for documents containing `<syllable>`/
`<neume>`. Corpus `.mscx` files still produce a `5.1+basic` MEI with `<measure>`
(test `cmn_scores_still_use_the_unchanged_mei_basic_path`).

### 11.3 Measurements (nine Gregorio examples, 3 322 items)

Commands: `cargo test -p scoretk --test layer_coverage gabc_mei -- --nocapture`
and `cargo test -p scoretk --test gabc_mei_neumes`. The **first** line of the
printed table is the standard figure: the MEI is re-imported as-is, without
private annotation. The second only measures what the extension used to add.

| Line | Essential | Full support | Detail |
| --- | ---: | ---: | --- |
| **Before** (no module, derived CMN view) | 94.14 % | **66.35 %** | L1 73.33 % (99/135), L2 91.93 % (1 036/1 127), L3 74.68 % (230/308), L6 47.89 % (839/1 752) |
| **After, without `gabc-*` (retained figure)** | **100.00 %** | **100.00 %** | L1 135/135, L2 1 127/1 127, L3 308/308, L6 1 752/1 752, 0 extra; 9/9 outputs differ from their source |
| **After, with private extension** (secondary) | 100.00 % | 100.00 % | same coverage, but 35 headers, 1 033 glyphs, 290 signs and 61 bars are still duplicated in `<annot type="gabc-*">`: this figure is not an interoperability figure |
| Intermediate step (neume module without standard carriers, 2026-11-25) | 27.54 % | 49.37 % | L6 72.66 %, L1 19.26 %, L2 26.97 %, L3 12.01 %; this is the **49.37 %** of the verdict, now superseded |

The test `standard_mei_neumes_carry_the_payload_without_any_private_annotation`
checks the nine files for the absence of `<annot type="gabc-` and the
field-by-field equality of the L6 payload (headers, clefs, syllables, letters,
glyphs, signs, bars, spaces), except for source UTF-16 offsets.
`gabc_crosses_mei_with_the_whole_structured_payload` checks **total** equality,
offsets included, when the extension is enabled.
`gabc_mei_round_trip_is_measured` forbids copying the source.

Exact source layout (`Gregorian::opening_separator`,
`Syllable::separator_after`) and the NABC cut resumption use the standard
`@label` attribute (`att.labelled/@label`, `data.string`) on `<layer>`, `<syl>`
and `<signifLet type="gabc-nabc">` respectively, encoded as
`layout:<kind>:<S|L|T|R|UXXXX|E>` by
`scoretk-mei-common::neumes::{layout_label, layout_from_label}`. No private
`<annot type="gabc-*">` is involved. Without that attribute, the reader falls
back to `wordpos` for the separator and leaves the other two fields empty,
which reproduces the pre-branch defaults. See `gabc.md` §19.

#### What still has no MEI 5.1 carrier (by kind)

| Kind / fact | Standard carrier | Cited limit |
| --- | --- | --- |
| `gregorian-note` (letter + glyph) | `<nc @pname @oct @tilt @curve @type>` + `<liquescent>`, `<oriscus>`, `<quilisma>`, `<strophicus>`, `<signifLet>`, `<episema>` | No loss on the nine examples; §6.3 notes that regional styles do not reduce to a single notation, so reversibility is specific to the documented GABC↔MEI convention, not a universal guarantee |
| `gregorian-sign` (`.`, `..`, `_502`, `r6`, `x?`, `>`…) | `<signifLet @type @n @place>` / `<episema @form @place @n>` | The module defines no `<punctumMora>` or `<cavum>` element; §6.4.9 refers to articulation marks and `glyph.*`, we use `<signifLet>` |
| `gregorian-bar` (`` ` ``, `,`, `;`, `:`, `::`, `;1`…`;8`) | `<divLine @form>` + NMTOKEN | RNG: only six suggested values, free NMTOKEN for variants; the exact variant name is therefore a convention of this port |
| `gregorian-header` (35 fields) | `titleStmt`, `respStmt`, `workList`, `classification`, `sourceDesc/bibl/rend` | `<bibl>` does not accept `<p>` (RNG `mei_bibl`): free fields go through `<rend @type>` |
| `gregorian-clef` (`c3`, `f3`, `cb3`) | `<clef @shape @line @type="clef-flat">` | — |
| `gregorian-clef` double `c1@c4` | **none** | `<clef>` is unique; RNG `mei_clefGrp` is not allowed in `<staffDef>`: only the first clef is written, the other remains in the private extension |
| `gregorian-above-text`, `gregorian-rubric` | `<signifLet type="gabc-above" place="above">`; rubric kept in the text of `<syl>` | — |
| `space_after`, elisions | `<syl @wordpos @con>` | RNG `att.syl.log/@con` (`s` space, `t` tilde) |
| Styles `<b>`, `<i>`, `<c>`, `<sc>`, `<tt>`, `<ul>` | `<rend>` + `@fontstyle`/`@fontweight`/`@color`/`@fontfam` | Only these reversible styles are converted; `<sp>`, `<v>`, `<e>`, `<clear>`, `<pr>` remain exact text in `<syl>` (§6.4.10 shows `<rend>` but defines no GABC mapping) |
| `custos`, `[…]` layout, `z`/`Z` line breaks | **none in the L6 payload** | `gabc.md` §10: these facts are already absent from the model (MEI has `<custos>`, §6.4.3, but nothing to feed it). NABC cuts *are* carried since §13: `Syllable::nabc` + a second staff. |
| UTF-16 offsets `source_offset`/`source_end` | **none** | Tracking attribute for the wasm client (`timemap.md`), not a musical MEI fact; kept only by the private extension and excluded from the compared inventory |

No element was removed from the denominator and no layer declaration was
reduced to obtain the standard figure.

### 11.4 RelaxNG validation

```sh
nix develop -c cargo build -p scoretk-cli
scripts/check-mei-neumes.sh
# MEI 5.1 neumes : 9 fichier(s) valide(s) contre mei-all-5.1.rng
```

`jing` comes from `nix shell nixpkgs#jing`; the schema is the local copy at
`specs/mei/mei-all-5.1.rng` (ECL-2.0). No CMN MEI changed: the conformity
figures of §3, §7 and §9 remain those of the 4.7.4 path.

Wasm package size (`nix build .#wasm`, `result/SIZE`): **2 740 634 raw bytes /
1 068 351 gzip**. Commit `3ea3dd73` (initial neume module) was at 2 714 783 /
1 058 298, i.e. **+25 851 raw (+0.95 %)** and **+10 053 gzip (+0.95 %)** for the
standard carriers and the `<rend>` styles; compared with the last figure
documented before the module (2 558 465 / 1 006 608), the module adds a total
of +182 169 raw / +61 743 gzip.

## 12. Full-support coverage campaign (2026-11-26, branch `mei3`)

### 12.1 Method and headline figures

`Options::mei_full_support` / `MeiOptions::full_support` stays opt-in and
**false** by default. The headline is measured on MEI 5.1-valid output only:
after the rebase on `master` and the consolidation below, the 56 additive
exports validate **56/56** against `mei-all-5.1.rng` with `jing`, and the full
support round trip remains **100.00 %** (0/5 879 missing). A coverage figure
obtained from schema-invalid MEI does not count. On the separate 130-file lot
of official external encodings, the final figures are 99.99 % with the option
and 99.91 % by default (§14.3).

The default path was brought back to **byte identity with `master`**: two
carriers of this campaign (the `<fb><f>` figure and the tremolo-bar `<dir>`)
had leaked into the default writer and made `v3/layout_elements` differ from
`master`. They are now behind `full_support`, as they were meant to be. The
default round trip consequently reads **96.26 %** (not 96.34 % — the old figure
relied on those extra bytes). The default bytes are unchanged from `master`,
verified by exporting all 56 scores with both binaries and diffing.

| Measurement | Before this pass | After this pass | MEI 5.1 validity |
| --- | ---: | ---: | --- |
| Round trip, default export (56 scores, 5 879 items) | 95.63 % | **96.26 %** (bytes identical to `master`) | 0/56 against its declared `mei-basic` (all inherited from `master`, see §12.3) |
| Round trip, `mei_full_support` | 99.51 % (29 missing) | **100.00 %** (0/5 879) | **56/56** against `mei-all-5.1.rng` |
| Import of MuseScore `*.ref.mei` (main figure) | 87.58 % | **87.80 %** | references, not measured here |
| Import, carriers MuseScore never writes excluded | 96.13 % | **96.38 %** | references, not measured here |

The reader fixes (grace duration on the child note, `@wordpos="m"`,
`@startid`-free `<artic>`, exact control-event anchoring, `<staffGrp>` around
mid-score `<staffDef>`, `<dir>`-anchored two-chord tremolos) also apply to
`master`-style references and raise both import figures slightly. No kind was
removed from the declaration, no denominator was reduced and no private
`<annot>` was introduced; each carrier is a standard MEI 5.1 element or
attribute, cited in §12.3.

### 12.2 Per-kind residual, before → after (`mei_full_support`)

| Kind | Before | After | Standard carrier and citation |
| --- | ---: | ---: | --- |
| `clef` | 13 | 0 | `<staffDef>/<clef>` and a second `<clef>` inside `<layer>` at the same tick: RNG `mei_staffDef`, `mei_clef`, `att.clef.log` (Guidelines §4.2.2). The pivot keeps the two facts in two segments; the reader no longer overwrites one with the other. |
| `tie`, `note`, `articulation` (grace/id anchoring) | 3 + 1 + 1 | 0 | `xml:id` (`att.common`) on grace-note `<note>` and `<tie @startid/@endid>` (RNG `att.startEndId`, Guidelines §10): grace notes now carry the model note id. |
| `note` (breath at the same tick) | 1 | 0 | `<breath>`/`<caesura>` is a separate control event (`mei_breath`, Guidelines §10, `att.timestamp`): the reader adds its own segment instead of replacing the chord rest. |
| `circle`/`stamp` rounding (`clef`, `rest`, `tremolo-bar`, `mRpt`) | 6 | 0 | `att.timestamp/@tstamp` is `data.NUMBER`; nine decimals let `Convert::tstampToFraction`'s continued-fraction reader recover exact thirds, and the additive writer uses the same denominator as that reader. |
| `credit`, `tbox-text`, `title` (trailing spaces) | 6 | 0 | `<rend @n>`, `<title type="work-number">`, `<dir type="mscore-tbox-*">`: RNG `att.common/@n`, `att.typed/@type`, `att.labels.addr/@label`; the additive text reader keeps the trailing whitespace that the pivot stores. |
| `multi-measure-rest`, `measure-repeat` | 6 + 1 | 0 | `<multiRest @n>` and `<mRpt @n>`: RNG `att.numbered` (`mei_multiRest`, `mei_mRpt`); unique `xml:id` per track, `@tstamp` for the symbol at measure start. |
| `barline`, `barline-end` | 2 | 0 | `<barLine @form="dashed">`, RNG `mei_barLine` + `data.BARRENDITION` (§5): disambiguates MuseScore's lossy `@right="dotted"`. |
| `jump`, `marker` | 2 | 0 | `att.staff/@staff` on `<repeatMark>` (§10, `mei_repeatMark`): the marker and jump of each staff keep their own anchor. |
| `time-sig` (local signature) | 1 | 0 | `<scoreDef><staffGrp><staffDef @meter.count/@meter.unit>` (RNG `mei_staffDef`, Guidelines §4.2.2), plus global `scoreDef` precedence over the initial `staffDef`. |
| `chord-line`, `tremolo-bar` | 2 | 0 | `<dir>` control event (§10, RNG `mei_dir`, `att.typed/@type`): `mscore-chordline-*` and `mscore-tremolo-bar-*` variants, the curve points in `<dir>` text. |
| `figured-bass` | 4 | 0 | `<harm><fb><f>` (§10, RNG `mei_harm`, `mei_fb`, `mei_f`; `mei_fb` is only admissible as a child of `mei_harm`): `prefix/digit/suffix/continuation/brackets` per item, `;` between items, in the text of `<f>`. |
| `articulation`, `note`, `rest`, `chord-line`, `tremolo-bar` (reader only) | 5 | 0 | `att.startEndId` anchors and inline measure control events: the reader now reads the additive carriers written by this port and no longer erases an event at the same tick. |

No residual coverage item remains. The `mscore-*` values are documented
MuseScore extensions of *standard* attributes/elements, not a private binary
payload; all numeric data uses standard attributes (`@val`, `@n`, `@staff`,
`@midi.*`, `@fontsize`, `@tstamp`, `@form`).

The default residual after restoring `master`'s bytes is 220 missing items out
of 5 879. `dynamic-velocity` 43 is a full-support-only carrier; the remaining
default figure is dominated by `note` 25, `credit-position` 18, `credit` 15,
`tbox-text` 15, `instrument` 15, `tbox-position` 15, `grace`/`grace-note` 8+8,
`multi-measure-rest` 6, `clef` 5, `arpeggio` 5, `program` 5, `ornament` 4,
`figured-bass` 4 and `instrument-change` 3 (plus small singletons). These are
the fidelity limits of the 4.7.4 path, printed by `mei_full_loss_table`; none
of them is hidden by changing a declaration.

### 12.3 Reproducible RelaxNG validation (both modes)

From the repository root, with no arguments:

```sh
scripts/oracle/mei/valide-corpus.sh
```

The wrapper supplies `jing` (`nix shell nixpkgs#jing`), builds the CLI if
needed, exports the 56 `.mscx` scores in both modes, and calls
`scripts/oracle/mei/valide-corpus.py`. The schemas are the local MEI 5.1 RNG
copies in `$SCORETK_SPECS_DIR/mei/` (default
`/home/jacques/programmes/musique/specs`): `mei-basic-5.1.rng` for the default
mode, which declares `meiversion="5.1+basic"`, and `mei-all-5.1.rng` for
`mei_full_support`, which declares `meiversion="5.1"`. Neither schema is
vendored; the basic customization is fetched from
`https://music-encoding.org/schema/5.1/mei-basic.rng` into
`$SCORETK_SPECS_DIR/mei/mei-basic-5.1.rng` (ECL-2.0), exactly as the all schema
is fetched in §9. The wrapper exits non-zero only when the headline mode
fails.

| Mode | Result |
| --- | ---: |
| Default, byte-identical to `master`, against `mei-basic-5.1.rng` | **0/56 valid** (56 invalid) |
| `mei_full_support`, against `mei-all-5.1.rng` | **56/56 valid** (0 invalid) |

### 12.3.1 Schematron (the assertions embedded in the RNG)

`jing` checks only the RelaxNG grammar. The normative
`mei-all-5.1.rng` also embeds **249 ISO Schematron assertions**
(184 rule contexts, 248 `sch:assert` and one `sch:report`) which it does
not evaluate. They can be run: `scripts/oracle/mei/schematron.py` extracts
them from the local RNG, generates a self-contained XSLT 3.0 checker
(**no downloaded stylesheet is executed**), and applies it with Saxon HE 11
(`nixpkgs#saxon_11-he`, a jar, plus `nixpkgs#jre`). Add `--schematron` to
`scripts/oracle/mei/valide-corpus.sh` (which supplies `--out`) to run both
levels; warnings are advisory and errors fail the oracle. `--selftest`
checks the extraction without Java.

The first NABC MWE of §13 declared staff 2 as a `<staffDef>` directly under
`<scoreDef>` with no `@lines`. It passed `jing` but raised exactly **one**
Schematron error: *"Either @lines must be present or a preceding staffDef with
the same value for @n and @lines must exist"* (rule
`mei:staffDef[not(ancestor::mei:staff)]`, RNG :28068–28077). The tension is
real: the RNG types `@lines` as `positiveInteger`
(`mei_att.staffDef.log.attribute.lines`, :22738), so `lines="0"` is invalid;
the *Guidelines* define `@lines` as "Indicates the number of staff lines" and
`@lines.visible` as "Records whether all staff lines are visible"
(<https://music-encoding.org/guidelines/v5/elements/staffDef.html>). Three
valid carriers were investigated on the three NABC outputs:

1. **`lines="1" lines.visible="false"`** on the `<scoreDef>` `<staffDef>`
   (`mei_att.staffDef.vis.attribute.lines.visible`, :31111–31117) passes both
   validators (3/3 RNG, 0 errors, 0 warnings), but declares a notional
   one-line staff and then hides its line. The *Guidelines* treat `@lines` as
   a count, not a placeholder, so this invents a geometry that the
   adiastematic manuscript does not have.
2. **Declare the manuscript staff in place**: `<staff n="2"><staffDef n="2"
   notationtype="neume" label="manuscript"/><layer …>`. RNG `mei_staff`
   (:28007) documents a `<staff>` as covering "both diastematic and
   non-diastematic signs" and admits `mei_model.staffDefLike` as a child;
   Schematron `mei-all-staff-checkStaff_n` (:28025–28031) explicitly lists
   "a staffDef child element" as an acceptable staff declaration, and rule
   169 (:28084) only requires the child's `@n` to match its `<staff>`. The
   *Guidelines* §4.2.2 "Re-definition of Score Parameters" lists the usual
   `<staffGrp>` location and adds: "It is also possible to include `scoreDef`
   and `staffDef` in staves and layers when the MEI All schema is in use;
   however, this practice is not recommended for the CMN repertoire"
   (<https://music-encoding.org/guidelines/v5/content/cmn.html#cmnReDef>).
   A St. Gall/Laon manuscript layer is precisely not CMN, so this sanctioned
   MEI All carrier applies; no `@lines` and no notional geometry.
3. **The Guidelines' own examples** cannot supply a full-document carrier:
   the adiastematic/St. Gall examples of §6.3 Listings 244–247 and 253
   (<https://music-encoding.org/guidelines/v5/content/neumes.html#neumesNotation>)
   are `<neume>/<nc>` fragments with unpitched `<nc>` and `@intm`, but no
   `<staff>` or `<staffDef>` at all, so there is no staff declaration for a
   Schematron rule to check. §6.4.10 even says of its "basic MEI skeleton"
   that "Information about the staff has been omitted for brevity"
   (same page, `#neumesExamples`). They justify the unpitched `<nc>` used
   here, not an invalid document.

Carrier 2 is adopted: the writer emits the staff-level `<staffDef>` and no
`@lines`. It measures **3/3 RNG valid, 0 Schematron errors, 0 warnings**;
the 56 CMN full-support exports remain at 56/56 RNG and 0 Schematron errors.
The reader never consults `@lines` for NABC, so it stays tolerant of the old
MWE form (no `@lines`), of third-party `lines="1" lines.visible="false"`
staves and of other declared line counts; unit tests cover all three. There
is no longer a declared exception: **0 RNG + 0 Schematron errors on all 59
`mei-all` outputs** (3 NABC + 56 CMN full-support). The default mode remains
byte-identical to `master` and keeps its 56 declared `mei-basic` violations
(reported below), which are outside this fix.

The default result is reported, not hidden: it is unchanged from `master`'s
output and is measured with `master`'s binary too. Its 56 failures are
4.7.4-faithful attributes outside `mei-basic` (`page.*`/`@vu.height` on the
mid-score `<scoreDef>`, `@tstamp` on `<note>`/`<chord>` children of `<tuplet>`,
`head.shape` on `<note>` inside a chord, `<fTrem>` with one child, `<pedal>`
without `@dir`); the byte-identity requirement forbids repairing them here.
The earlier figure of "44/56 valid" in the additive mode is superseded: 12
files were invalid, all now fixed while keeping information on a valid carrier.

| File (previously invalid) | jing error and RNG citation | Fix in the additive path |
| --- | --- | --- |
| `v3/layout_elements`, `v4/changevisibility`, `v4/copypaste_parts`, `v4/linked-ties` | `@dur` on `<graceGrp>`: RNG `mei_graceGrp` admits only `att.graceGrp`, not `att.duration.musical` | `@dur`/`@dots` written on the child `<note>`; `read_grace_group` falls back to the first note's duration |
| `v3/moonlight`, `v3/testWedge4` | `@visible="false"` on `<rest>`: RNG `mei_rest` has no `att.visibility` | `<space>` (`mei_space`, Guidelines "Rest"), read back as an invisible rest; default keeps `@visible` |
| `v3/layout_elements`, `v4/testExcludeInvisibleElements` | `<syl con="m">`: RNG `data.SYLLABIC` = `s d u t c v i b` (no `m`) | `@wordpos="m"` (RNG `att.syl.log/@wordpos`, medial syllable); the reader maps it to `LyricsSyllabic::Middle` |
| `v3/layout_elements`, `v4/copypaste_parts`, `v4/testExcludeInvisibleElements` | `<arpeg>`/`<ornam>` inside `<note>`/`<chord>`: `mei_arpeg`/`mei_ornam` are `model.controlEventLike`, not children of an event | measure-level control events with `att.startId`/`att.startEndId`; the reader anchors them exactly on the note id |
| `v3/timesig-05`, `v3/voices`, `v4/changevisibility`, `v4/copypaste_parts`, `v4/tenuto_accent`, `v4/testExcludeInvisibleElements` | `@startid` on `<artic>`: RNG `mei_artic` has no `att.startEndId` | the parent event's `xml:id` (or the first note of a `<chord>`) anchors the articulation |
| `v3/layout_elements`, `v4/copypaste_parts`, `v4/testExcludeInvisibleElements` | `<pedal>` without `@dir`: RNG `att.pedal.log/@dir` is required (`down`/`up`/`half`/`bounce`) | `<pedal dir="down" … endid="…">` in the additive mode |
| `v3/testMultiInstrumentPart3` | `<staffDef>` directly under `<scoreDef>`: RNG `mei_scoreDef` only admits `<staffGrp>`; `@trans.*` on `<dir>` belongs to `att.staffDef.transposition` | `<scoreDef><staffGrp><staffDef @trans.diat/@trans.semi>` before the measure; the `<dir>` keeps text, `@type` and `@label` |
| `v4/copypaste_parts`, `v4/timesig-09` | `<fTrem>` with one child: RNG `mei_fTrem` requires two `chord`/`note` children | Historical line: a `<dir type="mscore-tremolo-two-chord-Start\|Stop" @startid>` control event restored `TremoloKind` and `tremolo_two_chord`. **Superseded on 2026-12-05**: the writer now emits a single `<fTrem @unitdur>` with both chords (see `mei-bilan.md` §7, point 2); the private `<dir>` is neither written nor read, and the one-child `<fTrem>` fallback was removed — no backward compatibility. |

Every one of those 12 files now validates, and the full-support round trip is
still 100.00 % on that valid output: no coverage item was sacrificed to gain
validity. The `mscore-*` values remain documented MuseScore extensions of
standard elements/attributes, not private payloads. `nix build .#wasm` after
the consolidation gives **2 825 964 raw bytes / 1 103 570 gzip** (§11's figure
predates the full-support campaigns).

## 13. NABC manuscript neumes as a second staff (2026-11-26, branch `meinabc`)

### 13.1 Encoding

Gregorio's NABC snippets (`Gabc.tex:129`, `GregorioNabcRef.tex:174-199`,
`gabc-score-determination.y:870-907`) are the *manuscript* voice of a
syllable (St. Gall or Laon adiastematic neumes), parallel to the square
notes. They are no longer opaque text in the square staff: with
`MeiOptions::full_support` **only**, the writer emits a second, parallel,
unpitched `<staff n="2">` as validated against `mei-all-5.1.rng` with `jing`:

```xml
<scoreDef><staffGrp>
  <staffDef n="1" lines="4" notationtype="neume" label="square"><clef shape="C" line="3"/></staffDef>
</staffGrp></scoreDef>
<section>
  <staff n="1"><layer n="1"><syllable xml:id="s1a" corresp="#s1b">
    <syl>FAc</syl><neume type="punctum"><nc pname="g" oct="3"/></neume>
  </syllable></layer></staff>
  <staff n="2">
    <staffDef n="2" notationtype="neume" label="manuscript"/>
    <layer n="1"><syllable xml:id="s1b" corresp="#s1a">
      <syl>FAc</syl><neume type="tractulus"><nc/></neume>
      <signifLet type="gabc-nabc" n="1">talsi8</signifLet>
    </syllable></layer>
  </staff>
</section>
```

Staff 2 is declared **inside its `<staff>`** (Guidelines §4.2.2, MEI All) with
**no `@lines`**: the RNG types `@lines` as `positiveInteger` (so `lines="0"`
is invalid) and Schematron requires a `staffDef` for the staff, which the
in-place declaration supplies without inventing a line count (§12.3.1). Its
`<nc>` have no `@pname`/`@oct`: this is the MEI 5.1 adiastematic convention
of Guidelines §6.3 Listings 244–247 and 253 (unpitched `<nc>` with
`@tilt`/`@intm`). Complex NABC glyph descriptors
become `<neume type="virga|punctum|tractulus|...">` with the glyph's note
count of `<nc>`; modifiers `-`, `>` and `~` become `<episema>`, `<liquescent>`
and `@intm` carries the direction between successive `hX` pitch descriptors;
significant letters become `<signifLet @place>` (§6.4.8). The complete table,
with one citation per row, is in
[`format-mapping/mei.md`](format-mapping/mei.md) §"NABC (manuscript neumes)
↔ MEI 5.1". `@xml:id`/`@corresp` link each pair of syllables (RNG :21213).

The exact NABC snippet text always stays in `<signifLet type="gabc-nabc">`,
with `@n` = the number of square notes before the cut. That carrier is what
makes the conversion reversible independently of any semiological
interpretation; a third-party MEI tool sees the real `<neume>`/`<nc>`
structure and can ignore the carrier. Where MEI has no equivalent
(`S`/`G`/`M` variants, spacing, Laon position 5 inside the neume), only the
carrier keeps the information, and the mapping table says so explicitly.

### 13.2 Files and wiring

| File | Role |
| --- | --- |
| `crates/scoretk-core/src/model/gregorian.rs` | `NabcSnippet { notes_before, text }`, `Syllable::nabc` (L6) |
| `crates/scoretk-gabc-import/src/read.rs` | `|` cut with `nabc-lines` state (`y:870-907`); square snippets stay notes, NABC snippets become atomic text |
| `crates/scoretk-gabc-export/src/lib.rs` | re-emits square/NABC snippets in source order, including the cut back to square state |
| `crates/scoretk-mei-common/src/nabc.rs` | Gregorio NABC → MEI 5.1 table, parser and inverse base codes |
| `crates/scoretk-mei-export/src/nabc.rs` | second staff, `<neume>`/`<nc>`, exact-text carrier, `@corresp` |
| `crates/scoretk-mei-import/src/nabc.rs` | reads the carrier back, falls back to structured neumes for third-party files |
| `crates/scoretk/tests/gabc_nabc.rs` | round trip, structure, default-byte invariance, coverage measurement |
| `scripts/check-mei-nabc.sh` | `jing` + Schematron validation and measured report |

The 56 `.mscx` corpus exports remain byte-identical to `master` (0/56 diffs
measured), whatever the options: the CMN writer is untouched. The nine GABC
exports now differ from `master` by design: since §16 the three NABC files
keep their manuscript snippets instead of singing NABC glyph letters as square
notes, and since `gabc.md` §19 every GABC export carries the exact body layout
and cut resumption in standard `@label` attributes. Without `full_support` the
second manuscript staff is still absent; only the layout carrier changes.

### 13.3 Measured results

| Measurement | Command | Result |
| --- | --- | ---: |
| NABC files carried in L6 | `cargo test -p scoretk --test gabc_nabc` | 3/3 Gregorio examples |
| NABC snippets crossing MEI byte-for-byte | same | **144/144** |
| GABC → MEI → GABC vs today's direct bytes | same (`assert_eq!(gabc, baseline)`) | **3/3 identical** |
| MEI 5.1 RelaxNG validity of the 2-staff outputs | `scripts/check-mei-nabc.sh` (`jing`) | **3/3** |
| Embedded Schematron on those outputs | `scripts/oracle/mei/schematron.py` | **0 errors, 0 warnings** on 3/3 files (§12.3.1) |
| Default MEI bytes vs `master`, 56 `.mscx` | CLI + `cmp` | **0/56 diffs** |
| Structural share (descriptor with a `<neume>`) | `nabc_structural_vs_textual_coverage_is_measured` | **178/193 = 92.23 %** |
| Text-only share (no MEI equivalent) | same | 15/193 = 7.77 % |
| Modifiers with a dedicated element | same | 53 episemata, 22 liquescences |
| Significant letters with `@place` | same | 48/50 (2 Laon "inside", no MEI value) |

#### GABC → GABC against the source file (master binary → branch binary)

The CLI was run with `--from gabc --to gabc` on each versioned source;
"before" is commit `master` (`87fd3b85`), "after" is this branch. Comments,
blank lines and the single-line body layout are the writer's normalisation,
so the byte comparison is made on the source body after removing comments and
joining lines; the semantic comparison converts both outputs back to
MusicXML with a fixed `--encoding-date` and normalises the source offsets
(`o=…|e=…`) in the private `gabc:note:` carriers.

| Source file | Source bytes | Before / After bytes | Body exact after | Semantic vs source (before → after) | MusicXML `<note>` (before → after) |
| --- | ---: | ---: | --- | --- | ---: |
| `gregorio_FactusEst.gabc` | 1 297 | 963 / 1 110 | yes | no → **yes** | 281 → 116 |
| `gregorio_omnes.gabc` | 606 | 562 / 606 | yes | no → **yes** | 158 → 61 |
| `gregorio_veni.gabc` | 1 206 | 1 076 / 1 206 | no¹ | no → **yes** | 312 → 176 |

¹ One `,` bar sign inside a square run between two manuscript cuts is not
re-emitted. This pre-existing writer limitation is present in `master` too,
is not a regression from the reader fix, and affects layout only; all 144
NABC snippet texts and all sung notes are preserved byte for byte.

#### GABC → MusicXML / MIDI / LilyPond / ABC / MEI, before vs after

Direct conversion of each source, with the same CLI options and a fixed
encoding date. All 15 before/after outputs differ: `master` sang the NABC
glyph letters as square notes. To isolate the fix, the same three sources
were also converted with every `|…|` manuscript snippet removed: on those
square-only inputs the two binaries are **byte-identical in all 15 cases**
(3 files × 5 formats), and the branch's output from the full source equals
its output from the square-only source (MusicXML modulo the source offsets
above, the other four formats byte for byte, 15/15). Hence the only change
in each direction is the removal of notes that were never sung.

| Direction | Full-source outputs differing (3 files) | Square-only: master vs branch bytes | Square-only vs full source, branch | `<note>` reduction, Factus / omnes / veni |
| --- | ---: | --- | --- | --- |
| MusicXML | 3/3 | **3/3 identical** | 3/3 equal after offset normalisation | 281→116, 158→61, 312→176 |
| MIDI | 3/3 | **3/3 identical** | **3/3 byte-identical** | — |
| LilyPond | 3/3 | **3/3 identical** | **3/3 byte-identical** | — |
| ABC | 3/3 | **3/3 identical** | **3/3 byte-identical** | — |
| MEI (default) | 3/3 | **3/3 identical** | **3/3 byte-identical** | — |

These are the historical measurements of the §16 campaign. Since `gabc.md`
§19 the standard `@label` layout carrier changes the GABC → MEI bytes by
design (also on square-only inputs), so the last MEI row no longer describes
the current tree; the four other rows are unchanged. The 56 `.mscx` CMN
exports still have 0/56 diffs against `master`.

Limits: the `S`/`G`/`M` variant digits and horizontal spacing have no MEI
element (RNG/Guidelines §6.4.9), the two Laon "inside" letters have no
`data.EVENTREL` value (RNG :6466), and a third-party file without the
`<signifLet>` carrier can only be read back approximately. Exactness of the
GABC round trip never depends on those interpretations. In that campaign no
default output changed, no declaration was narrowed and no new wasm API was
introduced; §19 adds a standard layout carrier to GABC → MEI only.

## Chant carriers in MEI full-support mode

With `--mei-full-support`, a `.gabc` source is written with the normative
`<nc @pname @oct>`, NEUMES modifiers, `<custos>`, divisiones and `<syl>`; the
reader reconstructs the payload from those elements. A `<annot type="chantNote">`
whose text is `letter: e | glyph: virga augmentum | attribute: [oh:h]` is a
**dump of the source** under a generic element: no MEI consumer reads those
labels as facts. It has been removed from the writer and the reader, and the
oracle strips it (failing loudly if it reappears). The exact staff letter, the
multi-character glyph spelling and bracketed attributes are counted as defects
when no normative MEI element carries them. Without the option no private
annotation is emitted; the 56/56 MuseScore 4.7.4 MEI references stay
byte-identical. The honest figure is in `docs/agents/gabc.md` §26.

## 14. Final external-samples campaign (branch `meifull`, 2026-11-27)

The six commits of this branch are **reader-only**: no writer, facade or wasm
code changed. Every figure below is `MEI → model → MEI → model` on all 130
official MEI 5.1 encodings of §9 (0 skipped, 0 unreadable), with the same
declared L0–L5 kinds as §9. No declaration was narrowed and no item was removed
from a denominator.

### 14.1 The real baseline: 97.94 %, not the documented 99.43 %

At the end of §9 the external-samples row read **99.43 %**. Git history
explains why that is not the baseline of this campaign: §9 predates
`Options::mei_full_support` (introduced in §10), so its single writer is the
path that later became the **default** 4.7.4-faithful writer. §10.2 then
measured 99.75 % (default) and 99.87 % (`mei_full_support`) just after the
option was added; §12 moved the additive carriers to RNG-valid elements,
restored the default bytes to `master`'s bytes and kept the 56-score corpus
headline at 100.00 %, but did **not** re-measure the external-samples
full-support row. Re-measured at the start of this branch (parent `e834be69`)
with the current `mei_samples_full_support_residual` harness, the honest
baseline is **97.94 % full support / 97.85 % default** (first commit
`2cf2ebae`). The documented 99.43 % was therefore **not reproduced** on the
current code path: it belongs to a different writer at a different point in
history, not to the starting point of these six fixes. The §9/§10 rows remain
valid measurements of their own commits and are marked historical in place.

### 14.2 The six fixes, per kind, with norm citations

| Commit / fix | Kinds before → after | Full support → | Default → | MEI 5.1 citation and mechanism |
| --- | --- | ---: | ---: | --- |
| `2cf2ebae` — metric `@tstamp` fallback | `note` 2 363, `stem` 1 769, `lyric` 784, `rest` 619, `slur` 385 missing on 55 files → cascade gone (`tuplet-member` 96 becomes the next leader) | 97.94 % → **99.94 %** | 97.85 % → 99.84 % | *Guidelines* §4.2.6 defines `@tstamp` as a written metric position (1 … numerator+1); RNG `mei_att.timestamp.log.attributes` types it as `data.NUMBER`. The reader falls back to the unreduced denominator when MuseScore's reduced convention puts the event outside the measure; annotation-only segments no longer lengthen a measure (control events follow `<staff>`, §2/§10). |
| `6e43d49e` — tuplet base under `<beam>` | `tuplet-member` 96 → 3 (the diagnostic also attributed 37 `tuplet` and 3 `tuplet-bracket` losses to the wrong base length) | 99.94 % → **99.98 %** | 99.84 % → 99.88 % | *Guidelines* §4.3.4 defines the ratio by `@num`/`@numbase`; RNG `mei_tuplet` (:11105) admits `model.eventLike.cmn`, including `<beam>` wrappers. The search descends to the first event carrying `@dur` instead of assuming a quarter for the wrapper; a beamed-triplet unit test was added. |
| `02454c76` — `@meter.sym` alone on `<staffDef>` | `time-sig` 36 → 0 (nine files) | 99.98 % → **99.99 %** | 99.88 % → 99.89 % | RNG `mei_att.meterSigDefault.log.attribute.meter.sym` (:21691) defines `@meter.sym` as a replacement for the numeric signature (`common` = 4/4, `cut` = 2/2). Both the `scoreDef` and `staffDef` paths now apply the written numbers instead of returning 4/4 when `@meter.count` is absent. |
| `105da917` — chord duration on its notes | `tuplet-member` 3 → 0 (`tuplet` 4 → 3) | **99.99 %** (unchanged) | **99.89 %** | MEI 5.1 `att.duration.musical` is inherited by `<note>` and `<chord>`; `format-ref/mei.md` §8 notes that writers normally place `@dur` on `<chord>`, and the official files' variant on a child `<note>` is equally legal. The reader falls back to the first `<note>` carrying `@dur`. |
| `f5b8ddad` — score under `<music>`, not the `<meiHead>` incip | `note` 18 → 15 (`hairpin` 0 → 6, losses previously masked by reading the incip) | **99.99 %** (unchanged) | **99.89 %** | RNG `mei_score` (:27789) and `MeiImporter::readScore` (`meiimporter.cpp:1011`) select `./music//score`. The search now excludes the `<meiHead>` subtree, with a fallback to the old behaviour for `anyStart` roots without `<music>`. |
| `2b1db5a9` — limit the metric fallback to reduced denominators > 1 | no full-support kind change; `mei_conformity` 7/7 | **99.99 %** (unchanged) | 99.89 % → **99.91 %** | The §4.2.6 fallback disturbed MuseScore 4.7.4's 4/4 convention, where `tstamp="2"`/`tstamp2="3"` use the reduced numerator (`mei_conformity::tstamp_uses_the_reduced_numerator`). It is now restricted to measures whose reduced denominator is greater than 1. |

### 14.3 Final figures and residual table

| Measurement (130 files, 0 skipped) | Baseline (`e834be69`) | Final (`2b1db5a9`) |
| --- | ---: | ---: |
| Round trip, `mei_full_support` | 97.94 % | **99.99 %** |
| Round trip, default export | 97.85 % | **99.91 %** |
| `mei_conformity` | — | **7/7** |
| `e2e_corpus` | — | **8/8** |

The remaining full-support items, printed by
`mei_samples_full_support_residual`, are:

| Kind | Missing | Status |
| --- | ---: | --- |
| `note` | 15 | Anchoring/rounding at a few specific ticks; the MEI 5.1 note carriers exist. |
| `slur` | 12 | Unresolved `@startid`/`@endid` anchors on specific encodings (§10.3). |
| `staff-text` | 7 | Reader/anchor difference on `<dir>` text (§10.4), not a format gap. |
| `tuplet` | 3 | Outer n-olet reconstruction at tick 1/4; `@num`/`@numbase` exist (§4.3.4). |
| `tuplet-bracket` | 3 | Same outer-n-olet residue; `mei_tuplet` has `@bracket.visible`/`@bracket.place` (`format-ref/mei.md` §9). |
| `clef` | 2 | Duplicate clef segments at one tick/track, a pivot `Segment` limit (§10.5). |
| `ottava` | 1 | Single control-event anchor; `<octave>` exists in MEI 5.1. |
| `pedal` | 1 | Single control-event anchor; `<pedal @dir>` exists (§12.3). |
| `tie` | 1 | Single `@startid`/`@endid` anchor; `<tie>` exists (§10). |

All nine kinds stay inside the declared L0–L5 denominator: they are current
**implementation or model limits**, not claims that MEI 5.1 lacks a carrier.
The default export has a larger, documented residual (`articulation` 166,
`arpeggio` 38, `ornament` 37, `multi-measure-rest` 20, `slur` 17, `note` 15,
`dynamic-velocity` 13, …) because it stays faithful to MuseScore 4.7.4; those
items are likewise not hidden by changing a declaration. The wasm contract and
the default MEI bytes are unchanged by this campaign.

## 15. Are the 99.99 % free of private carriers? (branch `meiclean`, 2026-11-27)

**Short answer: the figure is honest in extent but not carrier-free.** Of the
130 `mei_full_support` round trips of §14, 81 files still contain a MuseScore
4.7.4-private token (category **b**) and none contains a scoretk-private token
(category **c**) after this campaign. A reader that ignores *all* private
carriers recovers **99.99 %** (same headline as the ordinary reader), with seven
`staff-text` facts that depend on MuseScore's own `@type="mscore-staff-text"`.
The default export stays byte-identical to 4.7.4 (`mei_conformity` 7/7).

### 15.1 Inventory of the 130 written files

`crates/scoretk/tests/mei_samples.rs::mei_samples_private_carrier_inventory`
walks every written element/attribute and prints counts by value, by file and
by carrier class. Categories: **(a)** MEI 5.1 fact; **(b)** token written by
MuseScore 4.7.4 itself; **(c)** scoretk-private extension.

| Carrier | Before, occurrences / files | After, occurrences / files | Writer | Reader | Class |
| --- | ---: | ---: | --- | --- | --- |
| `@type="mscore-staff-text"` | 1 116 / 81 | 1 116 / 81 | `writer.rs:1392` | `controls.rs:648-661` (else branch, any `<dir>`) | **(b)** `meiexporter.cpp:872`, `:1701` → `Convert::dirToMEI`, `meiconverter.cpp:1216` |
| `@type="mscore-ending-1/-2"` | 12 / 3 | 12 / 3 | `writer.rs:497` | `reader.rs:208-226` | **(b)** `meiconverter.cpp:1451`, `meiexporter.cpp:796` |
| `@type="mscore-instrument-*"` (`<instrDef>`) | 476 / 173 value-file pairs | **0 / 0** | was `header.rs:427` | `header.rs:536-542` | **(c)** no `mscore-instrument` string in `meiexporter.cpp`/`meiconverter.*` |
| `@type="mscore-ornament-*"` (`<ornam>`) | 328 / 36 value-file pairs (`TrillMark` 308, `InvertedMordent` 12, `Turn` 7, `Mordent` 1) | **0 / 0** | was `writer.rs:1513` | `controls.rs:882-888` | **(c)** 4.7.4 writes `<trill>`/`<mordent>`/`<turn>` instead |
| `@type="composer"/"poet"/"title"` on `<rend>` | 390 / 130 | 390 / 130 | `header.rs:135-195` (`convert::text_to_mei`) | `header.rs:274` | **(a)** `att.typed/@type`, free `NMTOKEN` |
| `@label="1."/"2."` on `<ending>` | 12 / 3 | 12 / 3 | `writer.rs:489` | not decoded (`@type`/`@n` anchor) | **(a)** `att.labelled/@label`, `data.string` |
| `@n` on `<staff>`, `<layer>`, `<verse>`, `<rend>` | 116 074 in the 80 leading values / 130 files | same | `writer.rs`/`header.rs` | `reader.rs`/`header.rs` | **(a)** `att.numbered`/`att.common/@n` (no encoded payload) |
| `xml:id` (`n9…`, `m9s9l9`, `m9s9`, `r9s9i9`, `mr9s9`, `sp9`, `s9`) | 292 855 in the 80 leading shapes / 130 files | same | `writer.rs:538`, `:563`, `:794`, `:1218`, etc. | `reader.rs:759`, `:814`, `:1189` | **(a)** opaque anchors resolved by `@startid`/`@endid`; the digits are structural indices, not a private grammar. MuseScore's own `xml:id="mscore-…"` (`meiexporter.cpp:148`, `:2694`) does not occur here. |
| `<annot>`, `<extMeta>`, `@class`, encoded `<f>` strings, private `@label` (`mscore-frame:`, `mscore-tbox:`, `mscore-instrument-change:`, `layout:`) | 0 / 0 | 0 / 0 | — | — | n/a on these 130 CMN encodings |

The worst-file examples (scoretk-private occurrences before removal) were
`Hummel_Concerto_for_trumpet_E-major.mei` 66,
`Bach-JS_BrandenburgConcert_No4_II_BWV1049.mei` 46 and `Handel_Messias.mei` 46;
after removal the only remaining tokens in those files are category (b)
(255, 105 and 79 occurrences respectively).

Other scoretk-private carriers documented in §12 (`mscore-grace-*`,
`mscore-tbox-*`, `mscore-frame-*`, `mscore-figured-bass`, …) are only written
for MuseScore-specific model facts; **none occurs in the 130 official
encodings**, so none takes part in the 99.99 % measurement. They remain behind
`MeiOptions::full_support` for those other scenarios.

### 15.2 Re-measurement with a private-carrier-blind reader

`without_private_carriers` in `mei_samples.rs` parses the written document,
removes every attribute value carrying a `mscore-`/`gabc`/`scoretk`/`layout:`
token and every `<annot>`/`<extMeta>`, and feeds the sanitized document back to
the *unmodified* reader. No writer option, declaration or denominator changes.

| Measurement (130 files, 0 skipped) | Before removal of (c) | After removal of (c) |
| --- | ---: | ---: |
| `mei_samples_full_support_residual` (ordinary reader) | 99.99 % | **99.99 %** |
| `mei_samples_full_support_without_private_carriers` (blind reader) | 99.98 % | **99.99 %** |
| Newly missing kinds in the blind row | `ornament` 37, `staff-text` 7 | `staff-text` 7 only |

The 37 `ornament` facts were carried only by `@type="mscore-ornament-*"`;
the seven `staff-text` facts still depend on category (b). Instrument identity
lost no fact: `<label>`/`<labelAbbr>` and `@midi.instrnum` let
`recognize_musicxml_id` rebuild it, as verified by the instrument unit test.

### 15.3 Native replacements and the guard test

- Instrument id: `instr_def_attributes` no longer writes `@type`; the native
  carriers are `<label>`/`<labelAbbr>` (`mei_staffGrp`) plus
  `@midi.instrnum`/`@midi.channel`/`@midi.volume`/`@midi.pan`. The exact pivot
  id string is no longer reconstructed when only a MIDI program is available
  (`voice.vocals` → `voice`), an honest loss rather than a smuggled id.
- Ornaments: `native_ornament` writes `<trill>`, `<turn form="upper|lower">`
  or `<mordent form="upper|lower">` (`meiconverter.cpp:2389-2424`,
  `:3705-3728`, `:3545-3594`); the barred turn uses `@glyph.auth="smufl"`
  `@glyph.name="ornamentTurnSlash"` (`meiconverter.cpp:3722-3725`), read by
  `controls.rs:875-884`. Variants without a native term are now an honest
  loss, not a `@type` token.
- `mei_samples_full_support_has_no_scoretk_private_token` fails on any
  scoretk-private token, `<annot>`, `<extMeta>` or encoded string in any of
  the 130 full-support outputs. It deliberately does **not** flag the
  category-(b) values that MuseScore 4.7.4 writes in its own default export;
  those are measured by the blind-reader row above instead.

**Honest headline: 99.99 % full support survives a reader that ignores every
private carrier, but the output is not free of private extensions: 81 files
still rely on MuseScore 4.7.4's own `mscore-*` vocabulary (7 carried
`staff-text` facts). No scoretk-private extension is needed to reach the
figure.**

## 16. MEI engraved by Verovio (2026-12-06, branch `mei-verovio`)

Cantus refused the switch from MusicXML to MEI after measuring both
representations through the same Verovio 4.5.1 options
(`cantus/docs/agents/verovio-mei.md`): five gaps were attributed to scoretk.
The measurement is reproducible with
`SCORETK_PKG=<nix build .#wasm> OUT=<dir> node tools/compare-verovio-mei.mjs`
in Cantus. The table below gives `MusicXML → MEI` counter values before and
after; the full 27-score table is kept beside the SVGs in `OUT/table.md`.

| Counter / source | Before | After | Cause and fix |
| --- | ---: | ---: | --- |
| beams, `morandi-courons.ly` | 22 → 0 | 22 → 22 | `BeamMode::Auto` on every event: MuseScore creates its `Beam` objects at layout time (`beamlayout.cpp`), and LilyPond, CapXML, Finale and `.mscz` import never set a beam mode. New `scoretk-mei-export/src/beams.rs` reconstructs `Groups::baseBeamMode`/`actualBeamMode` and the writer opens `<beam>` on the first event of each group. MEI 5.1 *Guidelines* ch. 5 defines `<beam>` as the container for explicitly beamed events; Verovio engraves a beam only for that container — a probe with `type="mscore-beam-begin"` gives 0 beams and 2 flags, with `<beam>` gives 1 beam and 0 flags. The `flags` counters fell accordingly (44 → 0, 296 → 0, 1077 → 0, 728 → 264). |
| syllables, `Magnificat_Bach.xml` | 5052 → 2716 | 5052 → 5051 | `read_lyrics` in `scoretk-musicxml-import/src/pass2.rs` dropped every `<lyric>` whose `<text/>` is empty. MuseScore writes one `<lyric>` per melisma note; Verovio creates one `<syl>` for each, even empty. Empty entries are now kept, and the MEI writer emits `<syl></syl>` for them. The red test is `scoretk-mei-export/tests/lyrics_melisma.rs`. |
| measures, `01- Magnificat.mscz` | 47 → 90 | 47 → 47 | The writer emitted a `<measure>` for every measure covered by `<multiRest @n>`. MEI 5.1 *Guidelines* ch. 5: `<multiRest>` encodes *multiple measures of rest* in one element; Verovio expands `<measure>` per written element and engraves 90. `mmrest_covered` now omits the covered `<measure>` elements, advances `@n`, and the reader rebuilds them from the `@n` jump (no private attribute). Pages 11 → 19 became 11 → 12. |
| noteheads/syllables/measures, `kyrie.gabc` | 112/98/28 → 0/0/0 | 112/98/28 → 112/98/28 | The MEI writer returned early to the NEUMES 5.1 module for every `Extension::Gregorian`. Verovio 4.5.1 does not render `<syl>` inside `<syllable>` and does not build CMN measures there. The default is now the derived CMN projection (`Gregorian::build_derived_score`), the same L0/L1 view the MusicXML writer uses; `MeiOptions::gabc_neume_view` restores the NEUMES module, and `MeiOptions::gabc_modern_clef` is wired from the facade `gabc_modern_clef` (5-line G clef, `8vb` for low notes, verified with the wasm option). |
| barMarkers, `Nu_rue_mit_sorgen.capx` | 3 → 0 | 3 → 3 | CapXML/Finale set `Measure::end_bar_line = Double`, which was only written as `@right="dbl"`. `write_layer` now emits the explicit `<barLine form="dbl"/>` (`mei_barLine`, `data.BARRENDITION`, RNG :5910), as it already did for `dashed`. |

Commits (one per cause, each with a red test first): `30903bad`, `5aa226bd`,
`585ca75f`, `f2c109a6`, `1dfa5af7`. All workspace tests,
`mei_residus` (8/8), `mei_conformity` (7/7), `layer_coverage` (25/25),
`clippy -D warnings` and `fmt --check` pass after the campaign; the
`mei_conformity` figure and the default bytes for non-Gregorian scores are
unchanged apart from the five carriers above.

The remaining differences listed below were re-measured and partly closed in
§17; that section supersedes the figures given here.

**Remaining differences** (not silent regressions): the `beams` counter is
still inflated on MusicXML-derived scores because the MuseScore extension
`type="mscore-beam-*"` lands in Verovio's SVG `class` attribute; the real
`<g class="beam">` counts are 1242 (MusicXML) versus 1184 (MEI) on the Bach
score. One `<lyric>` of the Bach score still has no `<syl>` (5051/5052); the cause
of that single event is not isolated (the other 2335 empty syllables are now
engraved). Layout is not identical: 40 → 57 pages on Bach,
11 → 12 on 01- Magnificat, because Verovio redistributes systems when the
layout carriers (`<sb>`, `<pb>`, `@page.*`) are read from MEI rather than from
`<print>`; this is a layout difference, not a musical one. `mNum` is not
rendered at all from the derived CMN chant view (9 → 0 on `kyrie.gabc`),
though noteheads, syllables and measures now agree. The Finale `.musx` still
shows 3 → 0 barMarkers: its final bar is `right="end"` (`light-heavy`), which
is not a double bar and is not counted as `form="dbl"`. `pauses-tempo.xml`
gains three `form="dbl"` markers (1 → 4), from explicitly written final
double bars that its MusicXML had left implicit.

## 17. Verovio residuals (2026-12-06, branch `mei-verovio2`)

The four gaps left by §16 were investigated with the same Cantus tool and the
same options (`SCORETK_PKG=<nix build .#wasm> OUT=<dir> node
tools/compare-verovio-mei.mjs`). "Before" is the wasm package at the start of
the branch (`80604793`), "after" is the package at `93a57f64`; both tables are
kept in `tmp/m3-before/table.md` and `tmp/m3-final/table.md` of the worktree.

| Counter / source | Before | After | Proven cause |
| --- | ---: | ---: | --- |
| pages, `Magnificat_Bach.xml` | 40 → 57 | 40 → 41 | Two carriers, measured by injection into the MEI before any source change: `staffDef/@scale="76.67%"` (from MusicXML `<staff-size>`) gives 57 → 46 pages/113 → 92 systems; removing every `accid="…"` then gives 46 → 40 pages/92 → 79 systems. `@sb`, `@pb`, `@page.*`, `@vu.height`, `<pgHead>`, `@dur.ges` and `@tstamp` were removed one at a time with **no** effect on the page count. |
| systems, `01- Magnificat.mscz` | 22 → 24 | 22 → 22 | Same `@scale` probe: 24 → 21 systems, then the final `@accid.ges` writer brought the page count to 11 and the system count to 22. |
| syllables, `Magnificat_Bach.xml` | 5052 → 5051 | 5052 → 5052 | The lost syllable is P5 measure 60, `<lyric>` "ma" on the **second** `<note>` of a chord. The reader returned early for `<chord/>` notes and never attached it to the `ChordRest`. |
| `mNum`, `kyrie.gabc` / `kyrie.mei` / `kyrie-gabc.musicxml` | 9 → 0 | 9 → 9 | Derived chant measures are irregular, so `Convert::measureToMEI` omitted `@n`; Verovio engraves no `mNum` without consecutive numbers. Injecting `n="1"…"9"` into the MEI produced 9 engraved numbers. |
| `mNum`, `malveillant.gabc` | 1 → 0 | 1 → 1 | Same carrier. |
| directions, `accords.gabc` | 4 → 0 | 4 → 4 | The four `[alt:…]` texts (`fis:m7/a`, `Organum`, `bes:maj7`, `c:7.9-`) are written by `chant::write_syllable_direction` in MusicXML but were absent from the MEI path. |
| `D.S. al Fine`, `morandi-courons.ly` | absent | engraved | `<repeatMark>` carried the jump target (`segno`) instead of the printed text. The printed words now stay in the element and the target in `@label`, which the reader accepts. |
| verse numbers, `morandi-courons.ly` / `Nu_rue_mit_sorgen.capx` | 0 labels / 5–9 tooltips | 5 / 9 labels | Same strings ("1.", "2.", …), now visible `<g class="label">` text instead of `<title class="labelAttr">` tooltips: a rendering gain, not a loss. |

Each fix has a red test first: `pagination_layout.rs`, `accidental_carriers.rs`,
`chord_lyrics.rs`, `gregorian_measure_numbers.rs` and `engraving_texts.rs` in
`crates/scoretk-mei-export/tests/` (the chord fix itself is in
`scoretk-musicxml-import/src/pass2.rs`). Commits, one cause each:
`570714d1`, `8f7611a9`, `cbfe9bec`, `c2ec4d08`, `93a57f64`.

**Remaining, with evidence:**

- One page and one system still differ on the Bach score (40 → 41 pages,
  80 → 81 systems). Both paths now carry 5052 `<syl>`; removing all `<syl>`
  from the final MEI gives 40 pages/79 systems, so the residual is lyric
  spacing, not a missing syllable. Probe: adding `con`/`wordpos`/`xml:lang`
  attributes to every `<syl>` leaves 41/81 unchanged.
- `long.gabc` engraves 21 numbers versus 20 in MusicXML (3, 7, … versus 4, 8,
  …): the MEI still produces one more system (22 versus 21); the numbers
  themselves are correct for their systems.
- `verseTooltips` is 5 → 0 and 9 → 0 because the same numbers are engraved as
  visible labels; no verse number is lost.
- The `beams`, `barMarkers`, `tempo` and `visibleTexts` differences of §16 are
  unchanged: they are extension-class counting, implicit final bars, hidden
  tempo text and layout, not missing musical facts.

## 18. Relecture: `@accid.ges` is not a substitute for a printed sign

The pagination fix of §17 initially wrote `@accid.ges` for every alteration
without an explicit MusicXML `<accidental>`. That is safe only when the
alteration is already in force (key signature or earlier note in the measure);
otherwise Verovio engraves the natural pitch, i.e. wrong music. `tmp/m3-
accidentals.mjs` counts the actual `<g class="accid">` **glyphs** (`xlink:href`
prefix) rather than the empty spacing groups Verovio also emits.

| Source | Before, MusicXML → MEI glyphs | After, MusicXML → MEI glyphs |
| --- | ---: | ---: |
| `tmp/m3-acc-sharp.xml` (F# in C, then F natural, no `<accidental>`) | 0 → 0 | 0 → 5 (3 sharp, 2 natural) |
| `tmp/m3-acc-key.xml` (F natural in G major, no `<accidental>`) | 0 → 0 | 0 → 5 (2 sharp, 3 natural) |
| `tmp/m3-acc-courtesy.xml` (explicit cautionary sharp) | 2 → 2 | 2 → 2 |
| `Magnificat_Bach.xml` | 353 → 353 | 353 → 353 |
| `01- Magnificat.mscz` | 49 → 49 | 49 → 49 |
| `morandi-courons.ly`, `petit-essai.abc` | 1 → 1, 0 → 0 | unchanged |

On Bach the 1848 versus 1812 `class="accid"` elements are 36 **empty**
spacing groups; the engraved glyphs are 275 sharps and 78 flats on both
paths, exactly the 353 explicit `<accidental>` elements of the MusicXML. The
1459 remaining `@accid.ges` are alterations already covered by the D-major
key signature, so no sign is needed. The "page gained" by the first fix was
therefore not gained by suppressing printed accidentals: it came from
`@scale` and from not printing those 1459 redundant signs.

The notation rule was already implemented in this repository as
`scoretk-lilypond-import/src/builder.rs::apply_accidentals`: state per
(staff, measure, step, octave), initialized from the key signature and
updated by each printed alteration; ties carry the state but print no sign.
It is now `scoretk-core/src/model/accidentals.rs` and is applied before MEI
writing (and still by the LilyPond reader). Red tests are
`crates/scoretk-mei-export/tests/accidental_state.rs` (measure state, key
state, repeated alterations, tie) and the updated `accidental_carriers.rs`
(printed sign versus `@accid.ges`). The full 27-score Verovio table is
unchanged by this correction: Bach stays at 40 → 41 pages and
`01- Magnificat.mscz` at 11 → 11.

## 19. Relecture Verovio 4.5.1 : multi-repos, ligatures et marqueurs (2026-12-06, branche `mei-verovio3`)

Five engraving defects reported by Cantus after switching to MEI were
reproduced with the same tool and options as §16/§17:
`SCORETK_PKG=<nix build .#wasm> OUT=<dir> node tools/compare-verovio-mei.mjs`
in Cantus (27 scores, Verovio 4.5.1 worker options). "Before" is the wasm
package at `a1209484`, "after" the package at the end of this campaign; the
full tables and SVGs are in `tmp/m4-before/` and `tmp/m4-after/`, and headless
PNG captures of the affected systems in `tmp/m4-shots/`, in the worktree.
Every fix was introduced by a red test, then checked with
`cargo test --workspace`, `clippy -D warnings`, `fmt --check`, and the
`mei_conformity` (7/7), `mei_residus` (8/8) and `layer_coverage` (25/25)
suites. One commit per cause: `a80755c7`, `3aec406f`, `6d74bc02`, `eef80ac0`,
`84998596`.

| # | Proven cause and fix | Red test |
| --- | --- | ---: |
| 1 | `01- Magnificat.mscz` m. 90 ends with `light-heavy`; its MEI wrote `<measure n="76">` with `<multiRest n="15"/>` and no `@right`, because the barline belongs to the *last* covered measure, which is not written. `effective_end_bar_lines` now carries that measure's barline onto the written one, and adds the implicit final `End` of `end_bar_line_type` (the MusicXML writer's rule) when no `EndBarLine` segment exists — this also restores `1grave.musx` m. 19. Verovio engraves the final bar from `@right`; an added `<barLine form="end"/>` would draw an extra bar. | `final_barline.rs` |
| 2 | MEI 5.1 `mei_att.multiRest.log.attributes` inherits `att.numbered`, whose attribute is `@num` (`mei-all-5.1.rng` :9460-9468), not `@n` (`att.common`). Verovio's `MEIInput::ReadMultiRest` calls `ReadNumbered`, so `n="15"` engraved the numeral 1. The writer now emits `@num`; the reader prefers `@num` and still accepts `@n` from 4.7.4 references. The historical §12/§16 descriptions of `multiRest/@n` are superseded by this carrier fix. | `multi_rest_num.rs` |
| 3 | `Magnificat_Bach.xml` m. 92 voice 1 has five eighths, one per syllable, with no `<beam>`; the MEI writer beamed them from `BeamMode::Auto`. The writer already honours explicit modes (`None` breaks a group, `Begin`/`End` open and close it): the defect was in the MusicXML reader, which left `Auto` when `<beam>` was absent. A beamable note with no `<beam>` is now `BeamMode::None`; `Auto` remains the "model says nothing" mode of `.mscx`, LilyPond, CapXML and Finale. scoretk's MusicXML export and MuseScore's own MusicXML export now agree on that measure: no `<beam>` on the five eighths, the same two-level beams on the two sixteenths. | `beam_absence.rs`, `beam_modes.rs` |
| 4 | `morandi-courons.ly` repeats the same `\repeat segno` and `\fine` in each of four voices: the LilyPond reader created four identical marks per fact (two per staff) and the MEI writer wrote all of them, whereas the MusicXML writer keeps the top part only. `same_repeat_mark` now deduplicates markers/jumps by kind, text, target and tick in `place_annotation`; the doubling came from the reader, not from the writer. A start marker (`segno`, `coda`) is written without text: `RepeatMark::GetMarkGlyph` then draws SMuFL E047/E048, like the `<segno/>` glyph of the MusicXML path. | `mei_repeat_marks.rs` |
| 5 | `partituer.ly` carried both `@right="rptend"` and `<barLine form="rptend"/>`, and Verovio engraved three double bars where the MusicXML has two. `read_bar_line` derives both `Measure::end_bar_line` and the `EndBarLine` segment from the explicit `<barLine>` at the end of the layer, so the measure-level `@right` is suppressed when that segment exists: no fact is lost in the MEI round trip. | `mei_rptend.rs` |

### Measured before → after

| Score / carrier | Before | After |
| --- | ---: | ---: |
| `01- Magnificat.mscz`, `barMarkers` in the MEI data | 0 | 1 |
| `01- Magnificat.mscz`, paths of the final barline group (SVG) | 5 | 10 |
| `1grave.musx`, `barMarkers` in the MEI data / final barline paths | 0 / 3 | 1 / 6 |
| `morandi-courons.ly`, engraved `segno` / `Fine` texts | 4 / 8 | 1 / 2 (one tooltip + one text per mark) |
| `partituer.ly`, engraved double bars (SVG) | 3 | 2 |
| `Magnificat_Bach.xml`, exact `<g class="beam">` groups (MEI / MusicXML) | 1402 / 1242 | **1242 / 1242** |
| `telemann-…xml`, exact `<g class="beam">` groups (MEI / MusicXML) | 290 / 290 | **290 / 290** |

The tool's raw `beams` counter is intentionally reported as still inflated
(3644 → 4393 on Bach): `cls(s, 'beam')` also counts the `type="mscore-beam-*"`
identification attributes that Verovio copies into the SVG `class`. Explicit
`BeamMode::None` adds `type="mscore-beam-none"`, so the counter grows even
though the number of engraved beams fell to the source value. The exact
`class="beam"` group count in the table above is the musical measurement;
§16's caveat about extension classes applies here too. The remaining
differences of §17 (pagination, `visibleTexts`, `verseTooltips`, mNum) are
unchanged by this campaign.

## 20. Staff group symbols and Verovio's empty-stave condensation (2026-12-06, branch `mei-condense`)

`condense: "auto"` does not hide empty staves unconditionally. Verovio 4.5.1's
`Score::ScoreDefNeedsOptimization` (`src/score.cpp:129-140`) enables it only
when `<scoreDef @optimize="true">` **or**, with no `@optimize`, when the
scoreDef has **more than one** `grpSym` descendant. Its MusicXML reader creates
one `grpSym` per `<part-group>` with a `<group-symbol>` (`iomusxml.cpp:918-931`)
and one implicit brace per multi-staff part (`:1064-1067`). scoretk's MEI
writer emitted none of these: `Staff::brackets`/`Staff::bar_line_span`, read
from `<staffGrp @symbol/@bar.thru>` (`Reader::build_score_parts`), were dropped
on export. The MEI therefore lost a declared fact **and** suppressed condensation.

Probe with Cantus's own Verovio 4.5.1 (script in `/tmp/nix-shell.OAQNvb/probe-condense.mjs`,
same options as `compare-verovio-mei.mjs`), on `suivi-groupes.xml.mei`:
unmodified 3 pages / 11 systems / 6 staff groups engraved per system after the
first; adding `optimize="true"` to `<scoreDef>` 2 pages / 3 groups; adding
`symbol="bracket"` **and** `symbol="line"` to the two `<staffGrp>` 2 pages / 3
groups; adding only one symbol stays at 3 pages / 6 groups. `@bar.thru` alone
changes nothing. That matches the `grpSym` threshold exactly.

Fix: `write_score_def` now ports `Convert::staffGrpToMEI`
(`meiconverter.cpp:3135`) and `writeStaffGrpStart`/`writeStaffGrpEnd`
(`meiexporter.cpp:614-660`): one `<staffGrp symbol="bracket|brace|line|bracketsq">`
per MuseScore bracket level, with `@bar.thru="true"` where the staff declares a
common barline, opened at the part carrying the bracket and closed after the
last staff of its span. Groups are stacked outside the part-label groups so a
bracket spanning several parts stays a single group, and closed in LIFO order
so the XML does not cross. The reader now finds symbols on every nested
`<staffGrp>` and attaches each bracket to the staves that group declares
instead of to every staff; no private attribute or compatibility option is
involved.

Measurement: `nix build .#wasm -o /tmp/nix-shell.OAQNvb/res-final` then
`SCORETK_PKG=/tmp/nix-shell.OAQNvb/res-final OUT=/tmp/nix-shell.OAQNvb/condense-after
node tools/compare-verovio-mei.mjs` in Cantus (27 scores, same Verovio 4.5.1
options). `before` is `/tmp/nix-shell.OAQNvb/cantus-mei-compare/table.md`,
`after` is `/tmp/nix-shell.OAQNvb/condense-after/table.md`; only the
`suivi-groupes` row changed, and the synthetic `.ly` row differs only by its
`OUT` path. The six requested rows are:

| Score | Before, MusicXML → MEI | After, MusicXML → MEI |
| --- | --- | --- |
| `suivi-groupes.xml` | **pages 2 → 3** | **pages 2 → 2** |
| `Magnificat_Bach.xml` | pages 40 → 41, systems 80 → 81, … | unchanged |
| `long.gabc` | systems 21 → 22, mNum 20 → 21 | unchanged |
| `malveillant.gabc` | systems 2 → 3 | unchanged |
| `fideo.ly` | pages 4 → 3, mNum 25 → 24 | unchanged |
| `1grave.musx` | pages 4 → 3, systems 10 → 8, … | unchanged |

`suivi-groupes` keeps 11 systems on both paths; the removed page was caused by
the second staff being engraved on every system. The five other residuals are
**not** condensation gaps: their sources have no part-group symbols/no empty
staff to hide, so the proposed cause does not apply to them; their page,
system, mNum and bar-marker differences are the layout/anchoring residuals of
§16–§19 and are reported rather than silently attributed to this fix. In
`suivi-groupes`, `visibleTexts 12 → 14` is likewise unchanged (glyph text, not
staff visibility).

Red test: `crates/scoretk-mei-export/tests/staff_group_symbols.rs` (4 tests:
two group symbols, round trip of `@symbol`/`@bar.thru`, bracket spanning two
parts, implicit brace of a multi-staff part). Full `cargo test --workspace
-j 2`, `clippy --workspace --all-targets -- -D warnings`, `fmt --check`, the
`mei_conformity` (7/7), `mei_residus` (8/8) and `layer_coverage` (25/25) suites
pass after the change. No compatibility mode, no private carrier and no wasm
contract change.
