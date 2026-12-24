// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp`
// (`layoutHairpinSegment`) of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright
// (C) MuseScore Limited and others, modified (rewritten in Rust) in 2026.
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

//! Wedges with texts, on the third measure of `v3/layout_elements.mscx`.

use scoretk_core::model::{Hairpin, Score, SpannerType};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};
use scoretk_musescore_import::{read::read_score, MsczContainer};

const SP: i32 = 1024;
const MF: &str = "<sym>dynamicMezzo</sym><sym>dynamicForte</sym>";

/// The witness with the hairpin of its third measure, the other removed, edited.
fn witness(edit: impl Fn(&mut Hairpin)) -> Score {
    let bytes = include_bytes!("../../../tests/corpus/v3/layout_elements.mscx");
    let mut score =
        read_score(&MsczContainer::from_bytes(bytes).expect("container")).expect("read witness");
    score.spanners.retain(|spanner| {
        !matches!(spanner.kind, SpannerType::Hairpin(_))
            || spanner.hairpin.as_ref().is_some_and(|h| h.begin_text == MF)
    });
    let mut found = 0;
    for spanner in &mut score.spanners {
        if matches!(spanner.kind, SpannerType::Hairpin(_)) {
            edit(spanner.hairpin.as_mut().expect("details"));
            found += 1;
        }
    }
    assert_eq!(found, 1);
    score
}

/// Left and right edges of the wedge's lines and of the hairpin's text.
struct Drawn {
    wedge: (i32, i32),
    text: Option<(i32, i32)>,
}

fn drawn(score: &Score) -> Drawn {
    let list: DisplayList = Engraver::new(score, PageSpec::from_score(score))
        .expect("engrave")
        .page(0);
    let mut wedge: Option<(i32, i32)> = None;
    let mut text: Option<(i32, i32)> = None;
    for item in list.items.iter().filter(|i| i.kind == ItemKind::Hairpin) {
        let (slot, (x0, x1)) = match item.geometry {
            Geometry::Beam { x1, x2, .. } => (&mut wedge, (x1, x2)),
            _ => {
                let (x0, _, x1, _) = item.bbox(&list).expect("ink");
                (&mut text, (x0, x1))
            }
        };
        *slot = Some(slot.map_or((x0, x1), |(l, r)| (l.min(x0), r.max(x1))));
    }
    Drawn {
        wedge: wedge.expect("wedge"),
        text,
    }
}

fn plain() -> Drawn {
    drawn(&witness(|h| h.begin_text.clear()))
}

fn near(value: i32, spatia: f64) -> bool {
    (f64::from(value) / f64::from(SP) - spatia).abs() <= 0.1
}

/// MuseScore 4.7.4 export of the witness with `musicalTextFont` set to
/// Leland Text: "mf" from 5721.81 to 5924.61, wedge from 5961.69, at 73.89
/// units per spatium. Its end is that of the wedge without text.
#[test]
fn a_dynamic_shifts_the_wedge_start() {
    let (plain, with) = (plain(), drawn(&witness(|_| ())));
    let (left, right) = with.text.expect("mf");
    assert!((left - plain.wedge.0).abs() <= SP / 10, "{left}");
    assert!(near(right - left, 2.745), "{}", right - left);
    assert!(near(with.wedge.0 - left, 3.247), "{}", with.wedge.0 - left);
    assert!((with.wedge.0 - right - SP / 2).abs() <= 2);
    assert_eq!(with.wedge.1, plain.wedge.1);
}

/// The end text finishes where the hairpin does, half a spatium after the
/// wedge (`tlayout.cpp:2915-2918`, `:5893-5894`).
#[test]
fn an_end_text_shortens_the_wedge() {
    let plain = plain();
    let with = drawn(&witness(|h| {
        h.begin_text.clear();
        h.end_text = MF.into();
    }));
    let (left, right) = with.text.expect("mf");
    assert!((right - plain.wedge.1).abs() <= 2, "{right}");
    assert!((left - with.wedge.1 - SP / 2).abs() <= 2);
    assert_eq!(with.wedge.0, plain.wedge.0);
}

/// Texts longer than the hairpin leave the wedge's end one spatium after the
/// segment's start, and the end text clear of the begin text
/// (`tlayout.cpp:2919-2921`, `:5893`).
#[test]
fn long_texts_keep_the_minimum_length() {
    let plain = plain();
    let with = drawn(&witness(|h| {
        h.begin_text = MF.repeat(8);
        h.end_text = MF.repeat(8);
    }));
    assert!((with.wedge.0.min(with.wedge.1) - plain.wedge.0 - SP).abs() <= 2);
    let (_, right) = with.text.expect("texts");
    assert!(right > plain.wedge.1 + SP);
}

#[test]
fn only_markup_not_drawn_is_reported_as_omitted() {
    for (text, omitted) in [(MF, false), ("<font size=\"20\"/>x", true)] {
        let score = witness(|h| h.begin_text = text.into());
        let report = scoretk_engrave::omitted_elements(&score, &Default::default());
        let listed = report.losses.iter().any(|loss| loss.item == "hairpin");
        assert_eq!(listed, omitted, "{text}");
    }
}

/// `hairpinFontStyle` is italic (`styledef.cpp:293`); a font set on the
/// hairpin wins.
#[test]
fn a_wedge_text_is_drawn_in_the_italic_face() {
    let faces = |score: &Score| -> Vec<bool> {
        Engraver::new(score, PageSpec::from_score(score))
            .expect("engrave")
            .page(0)
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Hairpin)
            .filter_map(|item| match item.geometry {
                Geometry::Text { italic, .. } => Some(italic),
                _ => None,
            })
            .collect()
    };
    let by_style = faces(&witness(|h| h.begin_text = "cresc.".into()));
    assert_eq!(by_style, [true; 6]);
    let own = faces(&witness(|h| {
        h.begin_text = "cresc.".into();
        h.begin_font.italic = false;
        h.begin_font.size = 11.0;
    }));
    assert_eq!(own, [false; 6]);
}
