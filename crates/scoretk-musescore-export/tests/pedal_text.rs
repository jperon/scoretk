// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published by
// the Free Software Foundation.
//
// This program is distributed in the hope that it will be useful, but WITHOUT
// ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
// FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for
// more details.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see the LICENSE file at the root of this repository or
// <https://www.gnu.org/licenses/gpl-3.0.html>.
//! Style texts of pedals since MuseScore 4.20: `TRead::read(Pedal*)` of
//! `read400`/`read410` and `Pedal::getPropertyStyle`.

use scoretk_core::model::Score;
use scoretk_musescore_import::MsczContainer;

const PED: &str = "<sym>keyboardPedalPed</sym>";
const STAR: &str = "<sym>keyboardPedalUp</sym>";

fn read(mscx: &str) -> Score {
    let container = MsczContainer::from_bytes(mscx.as_bytes()).expect("container");
    scoretk_musescore_import::read::read_score(&container).expect("read")
}

/// One measure with the start and the end of a pedal.
fn file(version: &str, payload: &str) -> String {
    let chord = "<Chord><durationType>half</durationType>\
                 <Note><pitch>72</pitch><tpc>14</tpc></Note></Chord>";
    format!(
        "<museScore version=\"{version}\"><Score><Division>480</Division>\
         <Part><Staff id=\"1\"/><Instrument id=\"piano\"/></Part>\
         <Staff id=\"1\"><Measure><voice>\
         <Spanner type=\"Pedal\"><Pedal>{payload}</Pedal>\
         <next><location><fractions>1/2</fractions></location></next></Spanner>{chord}\
         <Spanner type=\"Pedal\">\
         <prev><location><fractions>-1/2</fractions></location></prev></Spanner>{chord}\
         </voice></Measure></Staff></Score></museScore>"
    )
}

fn texts(score: &Score) -> (&str, &str) {
    let pedal = score.spanners[0].pedal.as_ref().expect("pedal");
    (&pedal.begin_text, &pedal.end_text)
}

#[test]
fn a_pedal_without_text_has_the_style_text_from_4_20() {
    for version in ["4.00", "4.10"] {
        assert_eq!(texts(&read(&file(version, ""))), ("", ""), "{version}");
    }
    for version in ["4.20", "4.40", "4.60"] {
        assert_eq!(texts(&read(&file(version, ""))), (PED, ""), "{version}");
        let empty = read(&file(version, "<beginText></beginText>"));
        assert_eq!(texts(&empty), ("", ""), "{version}");
        // A begin hook takes `pedalHookText`, empty.
        let hook = read(&file(version, "<beginHookType>1</beginHookType>"));
        assert_eq!(texts(&hook), ("", ""), "{version}");
        // Without a line the end is `pedalRosetteEndText`.
        let symbols = read(&file(version, "<lineVisible>0</lineVisible>"));
        assert_eq!(texts(&symbols), (PED, STAR), "{version}");
    }
}

#[test]
fn only_a_pedal_text_other_than_the_default_is_written() {
    for payload in [
        "",
        "<beginText></beginText>",
        "<lineVisible>0</lineVisible><endText></endText>",
        "<beginHookType>1</beginHookType><beginText>Ped.</beginText>",
    ] {
        let score = read(&file("4.60", payload));
        let out = scoretk_musescore_export::write_mscx(&score).expect("write");
        assert_eq!(out.contains("<beginText"), payload.contains("<beginText"));
        assert_eq!(out.contains("<endText"), payload.contains("<endText"));
        assert_eq!(texts(&read(&out)), texts(&score), "{out}");
    }
}
