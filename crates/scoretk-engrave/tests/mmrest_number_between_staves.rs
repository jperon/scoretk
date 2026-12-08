// SPDX-License-Identifier: GPL-3.0-only
//
// Multi-measure rest count on a multi-staff part: `MMRest::shouldShowNumberByDefault`
// hides it above the first staff and `SystemLayout::centerMMRestBetweenStaves`
// centres it between the staves on the next one (`dom/mmrest.cpp:49-60`,
// `systemlayout.cpp:3269-3290`).

use scoretk_core::model::{
    ChordRest, Duration, Fraction, Measure, Part, Score, Segment, SegmentItem, SegmentType, Staff,
    Track,
};
use scoretk_engrave::{Engraver, ItemKind, PageSpec};

#[test]
fn mmrest_number_is_hidden_on_the_first_staff_and_centred_between_staves() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Orgue", "O."));
    let first = score.add_staff_with(part, Staff::new(part));
    let second = score.add_staff(part);
    for measure_index in 0..4 {
        let mut measure = Measure::new(
            measure_index,
            Fraction::new(measure_index as i64, 1),
            Fraction::new(4, 4),
        );
        if measure_index == 0 {
            measure.multi_measure_rest = Some(3);
        }
        for staff in [first, second] {
            let track = Track::new(staff, 0);
            let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 2);
            segment.set_element(
                track,
                SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
            );
            measure.add_segment(segment);
        }
        score.add_measure(measure);
    }

    let engraver = Engraver::new(&score, PageSpec::from_score(&score)).expect("engrave");
    let page = engraver.page(0);
    let mut staff_lines: Vec<i32> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| item.bbox(&page))
        .map(|(_, y0, _, y1)| (y0 + y1) / 2)
        .collect();
    staff_lines.sort_unstable();
    assert_eq!(staff_lines.len(), 10, "two five-line staves must be drawn");
    // One digit only: the first staff of the part hides its number.
    let numbers: Vec<(i32, i32, i32, i32)> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::TimeSig)
        .filter_map(|item| item.bbox(&page))
        .collect();
    assert_eq!(numbers.len(), 1, "only the lower staff shows the count");
    let gap_middle = (staff_lines[4] + staff_lines[5]) / 2;
    let number_middle = (numbers[0].1 + numbers[0].3) / 2;
    assert!(
        (number_middle - gap_middle).abs() <= 2,
        "the count is centred between the staves: {number_middle} vs {gap_middle}"
    );
}
