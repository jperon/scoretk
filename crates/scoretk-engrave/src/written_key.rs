// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License version 3 as
// published by the Free Software Foundation.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see the LICENSE file at the root of this repository or
// <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Key signature as engraved.
//!
//! Portage de `engraving/rendering/score/tlayout.cpp` et `measurelayout.cpp`
//! (MuseScore 4.7.4), modifié (réécrit en Rust) en 2026 :
//! - `TLayout::layoutKeySig` draws `int t1 = int(item->key())`
//!   (`tlayout.cpp:3442`) and cancels `int(prevKsEvent.key())` (`:3536`,
//!   `:3542` for a courtesy): the naturals use the same value;
//! - `MeasureLayout::addHeaderKeySig` repeats `staff->keySigEvent(tick)` at
//!   the head of a system (`measurelayout.cpp:2606-2648`);
//! - `KeySigEvent::key()` is the written key, `concertKey()` the sounding one
//!   (`dom/keysig.cpp:109-133`): the model's `transposed_key`.

use scoretk_core::model::KeySig;

/// Fifths of the signature drawn on the staff, before
/// `EngraveOptions::transpose_semitones`. Every engraved key (measure,
/// courtesy, system head, naturals, render transposition) goes through here.
pub(crate) fn written_fifths(key: &KeySig) -> i8 {
    key.transposed_key.fifths()
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use scoretk_core::model::Score;
    use scoretk_musescore_import::{read::read_score, MsczContainer};

    use crate::atoms::{compute, compute_with_options, AtomKind, MeasureAtom};
    use crate::options::EngraveOptions;

    /// B-flat instrument.
    const B_FLAT: &str = "<transposeDiatonic>-1</transposeDiatonic>\
        <transposeChromatic>-2</transposeChromatic>";

    /// One-measure `.mscx` whose single staff starts with `key_sig`.
    fn mscx(version: &str, transpose: &str, key_sig: &str) -> Score {
        let xml: String = format!(
            "<?xml version=\"1.0\"?><museScore version=\"{version}\"><Score>\
             <Division>480</Division><Part><Staff id=\"1\"/><Instrument>{transpose}\
             </Instrument></Part><Staff id=\"1\"><Measure><voice><KeySig>{key_sig}</KeySig>\
             <TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig><Rest>\
             <durationType>measure</durationType><duration>4/4</duration></Rest>\
             </voice></Measure></Staff></Score></museScore>"
        );
        let container = MsczContainer::from_bytes(xml.as_bytes()).unwrap();
        read_score(&container).unwrap()
    }

    fn keys(atoms: &[MeasureAtom]) -> Vec<i8> {
        atoms
            .iter()
            .flat_map(|measure| &measure.events)
            .filter_map(|event| match event.kind {
                AtomKind::KeySig { fifths, .. } => Some(fifths),
                _ => None,
            })
            .collect()
    }

    fn engraved(score: &Score) -> Vec<i8> {
        keys(&compute(score)[0])
    }

    #[test]
    fn a_3x_transposing_staff_draws_the_written_key() {
        let score = mscx("3.01", B_FLAT, "<accidental>-3</accidental>");
        assert_eq!(engraved(&score), [-3]);
    }

    /// Before 4.10, and in 4.10 files that still carry `<accidental>`
    /// (`rw/read400/tread.cpp:1225-1235`, `rw/read410/tread.cpp:1343-1353`).
    #[test]
    fn an_old_4x_transposing_staff_draws_the_written_key() {
        for version in ["4.00", "4.10"] {
            let score = mscx(version, B_FLAT, "<accidental>2</accidental>");
            assert_eq!(engraved(&score), [2], "version {version}");
        }
    }

    /// `rw/read460/tread.cpp:1299-1302`: `actualKey` is the written key.
    #[test]
    fn a_recent_4x_transposing_staff_draws_the_actual_key() {
        let score = mscx(
            "4.60",
            B_FLAT,
            "<concertKey>0</concertKey><actualKey>2</actualKey>",
        );
        assert_eq!(engraved(&score), [2]);
    }

    /// `rw/write/twrite.cpp:2157-2160`: `actualKey` is omitted when equal.
    #[test]
    fn a_non_transposing_staff_is_unchanged() {
        for (version, key_sig) in [
            ("3.01", "<accidental>-3</accidental>"),
            ("4.00", "<accidental>-3</accidental>"),
            ("4.60", "<concertKey>-3</concertKey>"),
        ] {
            let score = mscx(version, "", key_sig);
            assert_eq!(engraved(&score), [-3], "version {version}");
        }
    }

    #[test]
    fn imported_musicxml_draws_its_written_key() {
        let xml = r#"<?xml version="1.0"?><score-partwise version="4.0">
<part-list><score-part id="P1"><part-name>Clarinet</part-name></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>1</divisions>
<key><fifths>2</fifths></key><clef><sign>G</sign><line>2</line></clef>
<transpose><diatonic>-1</diatonic><chromatic>-2</chromatic></transpose></attributes>
<note><rest measure="yes"/><duration>4</duration></note></measure></part></score-partwise>"#;
        let score = scoretk_musicxml_import::read_musicxml(xml.as_bytes()).unwrap();
        assert_eq!(engraved(&score), [2]);
    }

    /// The render transposition starts from the written key: written D major
    /// up a tone is E major.
    #[test]
    fn render_transposition_starts_from_the_written_key() {
        let score = mscx(
            "4.60",
            B_FLAT,
            "<concertKey>0</concertKey><actualKey>2</actualKey>",
        );
        let options = EngraveOptions {
            transpose_semitones: 2,
            ..EngraveOptions::default()
        };
        assert_eq!(keys(&compute_with_options(&score, &options)[0]), [4]);
    }
}
