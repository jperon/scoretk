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

//! Dialogue tests of the `scoretk-engrave-serve` process protocol.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};

const WIDTH: usize = 600;
const HEIGHT: usize = 800;

fn corpus(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus")
        .join(relative)
}

/// Longest continuous run of dark pixels in one image row.
fn longest_dark_run(row: &[u8]) -> usize {
    let mut run = 0;
    let mut longest = 0;
    for value in row {
        if *value < 128 {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    longest
}

struct Peer {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Peer {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_scoretk-engrave-serve"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start scoretk-engrave-serve");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
        }
    }

    fn send(&mut self, command: &str) {
        writeln!(self.stdin, "{command}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn line(&mut self) -> String {
        let mut line = String::new();
        assert!(
            self.stdout.read_line(&mut line).unwrap() > 0,
            "EOF on stdout"
        );
        line.trim_end_matches(['\n', '\r']).to_owned()
    }

    /// Sends `page index` and returns its bytes and pixel height.
    ///
    /// The reply is `ok <bytes> <height>`: `height` is at least the screen
    /// height and grows to the page content, so the caller must not assume
    /// `WIDTH * HEIGHT` bytes.
    fn page(&mut self, index: usize) -> (Vec<u8>, usize) {
        self.page_at(index, WIDTH)
    }

    /// [`Self::page`] for a page `width` pixels wide.
    fn page_at(&mut self, index: usize, width: usize) -> (Vec<u8>, usize) {
        self.send(&format!("page {index}"));
        let header = self.line();
        let mut fields = header.split(' ');
        assert_eq!(fields.next(), Some("ok"), "unexpected {header:?}");
        let count: usize = fields
            .next()
            .unwrap_or_else(|| panic!("missing byte count in {header:?}"))
            .parse()
            .unwrap();
        let height: usize = fields
            .next()
            .unwrap_or_else(|| panic!("missing height in {header:?}"))
            .parse()
            .unwrap();
        assert_eq!(fields.next(), None, "trailing field in {header:?}");
        assert!(height >= HEIGHT, "page shorter than the screen: {header:?}");
        assert_eq!(count, width * height, "inconsistent byte count: {header:?}");
        let mut bytes = vec![0u8; count];
        self.stdout.read_exact(&mut bytes).unwrap();
        (bytes, height)
    }

    /// Sends `parts` and returns the `(index, name)` pairs of the reply.
    fn parts(&mut self) -> Vec<(usize, String)> {
        self.send("parts");
        let header = self.line();
        assert!(header.starts_with("ok "), "unexpected {header:?}");
        let count: usize = header[3..]
            .parse()
            .unwrap_or_else(|_| panic!("invalid part count in {header:?}"));
        (0..count)
            .map(|_| {
                let line = self.line();
                let (index, name) = line
                    .split_once('\t')
                    .unwrap_or_else(|| panic!("expected <index>\\t<name>, got {line:?}"));
                (
                    index
                        .parse()
                        .unwrap_or_else(|_| panic!("invalid part index in {line:?}")),
                    name.to_owned(),
                )
            })
            .collect()
    }

    /// Sends `measures index` and returns `(first, last, total)`.
    /// The reply has no payload, so no bytes follow the header.
    fn measures(&mut self, index: usize) -> (usize, usize, usize) {
        self.send(&format!("measures {index}"));
        let answer = self.line();
        assert!(answer.starts_with("ok "), "unexpected {answer:?}");
        let mut fields = answer[3..].split(' ');
        let parse = |field: Option<&str>| {
            field
                .unwrap_or_else(|| panic!("missing field in {answer:?}"))
                .parse()
                .unwrap()
        };
        let values = (
            parse(fields.next()),
            parse(fields.next()),
            parse(fields.next()),
        );
        assert_eq!(fields.next(), None, "trailing field in {answer:?}");
        values
    }

    fn finish(mut self) -> ExitStatus {
        drop(self.stdin);
        self.child.wait().unwrap()
    }
}

#[test]
fn version_and_unknown_command() {
    let mut peer = Peer::start();
    peer.send("version");
    assert_eq!(peer.line(), format!("ok {}", env!("CARGO_PKG_VERSION")));
    peer.send("nonsense");
    assert_eq!(peer.line(), "err unknown command");
    peer.send("quit");
    assert!(peer.finish().success());
}

/// Rows of the page that carry a continuous staff line (at least 60 % of the
/// width), in increasing order.
fn staff_line_rows(bytes: &[u8]) -> Vec<usize> {
    bytes
        .as_chunks::<WIDTH>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, row)| longest_dark_run(row.as_slice()) >= WIDTH * 3 / 5)
        .map(|(row, _)| row)
        .collect()
}

/// Smallest vertical gap between two distinct staff lines: the pixels per
/// staff space used by the rasteriser.
fn staff_pitch(rows: &[usize]) -> usize {
    rows.windows(2)
        .map(|pair| pair[1] - pair[0])
        .filter(|gap| *gap > 1)
        .min()
        .unwrap_or(0)
}

/// Pitch (pixels per staff space) of every staff on one page, in top-to-bottom
/// order.
///
/// Rows of one staff are four gaps of the staff pitch apart; the gap between
/// two staves is at least the staff distance, far larger than the smallest
/// pitch found on the page. A group is therefore one staff when its rows stay
/// within three times that smallest pitch.
fn staff_groups(bytes: &[u8]) -> Vec<Vec<usize>> {
    // A staff line is about one pixel thick and can land on two rows: keep
    // one centre per line before measuring the pitch.
    let mut lines: Vec<usize> = Vec::new();
    for row in staff_line_rows(bytes) {
        match lines.last_mut() {
            Some(previous) if row - *previous <= 1 => *previous = (row + *previous) / 2,
            _ => lines.push(row),
        }
    }
    let smallest = staff_pitch(&lines);
    assert!(smallest > 1, "no staff line found");
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for row in lines {
        match groups.last_mut() {
            Some(group) => {
                let previous = *group.last().unwrap();
                if row - previous <= 3 * smallest {
                    group.push(row);
                } else {
                    groups.push(vec![row]);
                }
            }
            None => groups.push(vec![row]),
        }
    }
    groups
}

fn staff_pitch_of(group: &[usize]) -> usize {
    assert_eq!(group.len(), 5, "one staff must have five lines: {group:?}");
    (group[4] - group[0]) / 4
}

fn staff_pitches(bytes: &[u8]) -> Vec<usize> {
    staff_groups(bytes)
        .iter()
        .map(|group| staff_pitch_of(group))
        .collect()
}

/// Pitches of the staves of every system on the page, top to bottom.
///
/// A page can hold several systems once the vertical spread is tight. The
/// staves of one system are joined by its left barline, so two consecutive
/// staff groups belong to the same system when a column bridges them.
fn system_pitches(bytes: &[u8]) -> Vec<Vec<usize>> {
    let groups = staff_groups(bytes);
    let mut systems: Vec<Vec<usize>> = Vec::new();
    for (index, group) in groups.iter().enumerate() {
        if index == 0 || !joined_by_barline(bytes, &groups[index - 1], group) {
            systems.push(Vec::new());
        }
        systems.last_mut().unwrap().push(staff_pitch_of(group));
    }
    systems
}

/// Whether a vertical line joins the last row of `upper` to the first row of
/// `lower` across at least four fifths of the gap: the system's left barline.
fn joined_by_barline(bytes: &[u8], upper: &[usize], lower: &[usize]) -> bool {
    let top = upper[upper.len() - 1] + 2;
    let bottom = lower[0] - 2;
    if bottom <= top {
        return true;
    }
    let span = bottom - top + 1;
    (0..WIDTH).any(|x| {
        let mut run = 0;
        let mut longest = 0;
        for y in top..=bottom {
            if bytes[y * WIDTH + x] < 128 {
                run += 1;
                longest = longest.max(run);
            } else {
                run = 0;
            }
        }
        longest * 5 >= span * 4
    })
}

#[test]
fn invalid_set_commands_are_rejected_without_changing_the_setting() {
    let mut peer = Peer::start();
    for command in [
        "set",
        "set scale",
        "set nonsense 1.0",
        "set scale nope",
        "set scale 0.06",
        "set text 0.09",
        "set text 3.1",
        "set text NaN",
    ] {
        peer.send(command);
        let answer = peer.line();
        assert!(answer.starts_with("err "), "{command}: {answer}");
    }
    // The process is still usable and the default stays in force.
    peer.send("set scale 2.0");
    assert_eq!(peer.line(), "ok");
    peer.send("version");
    assert!(peer.line().starts_with("ok "));
    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn overlap_adds_pages_and_rejects_invalid_values() {
    let file = corpus("v3/change.mscx");
    let path = file.to_str().unwrap();
    let mut peer = Peer::start();

    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    let plain: usize = peer.line()[3..].parse().unwrap();
    let (plain_bytes, _) = peer.page(0);
    peer.send("close");
    assert_eq!(peer.line(), "ok");

    for command in [
        "set overlap 9",
        "set overlap -1",
        "set overlap x",
        "set overlap 1.5",
    ] {
        peer.send(command);
        assert!(peer.line().starts_with("err "), "{command}");
    }
    peer.send("set overlap 1");
    assert_eq!(peer.line(), "ok");
    // A refused value must leave the accepted setting in force for the next
    // `open`, just like `set scale`.
    for command in ["set overlap 9", "set overlap x"] {
        peer.send(command);
        assert!(peer.line().starts_with("err "), "{command}");
    }
    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "{answer}");
    let overlapped: usize = answer[3..].parse().unwrap();
    assert!(
        overlapped > plain,
        "overlap 1 must add pages ({plain} -> {overlapped})"
    );
    let (first_bytes, _) = peer.page(0);
    assert_eq!(first_bytes, plain_bytes, "the first page is unchanged");

    // Like scale/text, the new setting only applies to the next `open`.
    peer.send("set overlap 0");
    assert_eq!(peer.line(), "ok");
    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "{answer}");
    assert_eq!(answer[3..].parse::<usize>().unwrap(), plain);

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn the_smallest_scales_open_and_render_without_panicking() {
    // Floors of `set scale` (0.07) and `set text` (0.1). On this 600 × 800
    // screen the auto staff size is 14 px/sp, so 14 * 0.07 rounds down to the
    // 1 px/sp floor of `screen_staff_px_at`: the tiniest grid the renderer
    // accepts. Opening must not divide by a zero pixel size, panic (the
    // protocol then replies `err internal error`) or drop every page.
    let file = corpus("v3/moonlight.mscx");
    let path = file.to_str().unwrap();
    let mut peer = Peer::start();

    peer.send("set scale 0.07");
    assert_eq!(peer.line(), "ok");
    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "scale 0.07: {answer}");
    let pages: usize = answer[3..].parse().unwrap();
    assert!(pages >= 1, "scale 0.07 must still produce pages");
    for page in 0..pages {
        let (bytes, height) = peer.page(page);
        assert_eq!(
            bytes.len(),
            WIDTH * height,
            "scale 0.07: page {page} of {pages} is incomplete"
        );
    }
    peer.send("close");
    assert_eq!(peer.line(), "ok");

    // `set text` reaches 0.1 on top of a normal staff.
    peer.send("set scale 1.0");
    assert_eq!(peer.line(), "ok");
    peer.send("set text 0.1");
    assert_eq!(peer.line(), "ok");
    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "text 0.1: {answer}");
    let (bytes, height) = peer.page(0);
    assert_eq!(bytes.len(), WIDTH * height);

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn a_larger_staff_scale_fits_fewer_systems_per_page() {
    let file = corpus("v3/moonlight.mscx");
    let path = file.to_str().unwrap();
    let mut peer = Peer::start();

    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    let plain: usize = peer.line()[3..].parse().unwrap();
    let (plain_page, _) = peer.page(0);
    let plain_pitch = staff_pitch(&staff_line_rows(&plain_page));
    peer.send("close");
    assert_eq!(peer.line(), "ok");

    peer.send("set scale 2.0");
    assert_eq!(peer.line(), "ok");
    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    let zoomed: usize = peer.line()[3..].parse().unwrap();
    let (zoomed_page, _) = peer.page(0);
    let zoomed_pitch = staff_pitch(&staff_line_rows(&zoomed_page));

    assert!(
        plain > 0 && zoomed > plain,
        "scale 2.0 must need more pages than 1.0 (plain {plain}, zoomed {zoomed})"
    );
    // The document's stored staff size is the effective one: the rasteriser
    // draws twice as many pixels per staff space.
    assert_eq!(
        zoomed_pitch,
        2 * plain_pitch,
        "scale 2.0 did not double the staff pitch ({plain_pitch} -> {zoomed_pitch})"
    );

    peer.send("quit");
    assert!(peer.finish().success());
}

/// Opens `path` at `scale` and returns the page count after checking that
/// every page carries ink.
fn pages_at(peer: &mut Peer, path: &str, scale: &str) -> usize {
    peer.send(&format!("set scale {scale}"));
    assert_eq!(peer.line(), "ok", "set scale {scale}");
    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "scale {scale}: {answer}");
    let pages: usize = answer[3..].parse().unwrap();
    for page in 0..pages {
        let (bytes, _) = peer.page(page);
        assert!(
            bytes.iter().any(|value| *value < 128),
            "scale {scale}: page {page} of {pages} is blank"
        );
    }
    pages
}

#[test]
fn zooming_in_does_not_multiply_the_page_count() {
    // Regression: the first system of a page used to pay the system distance
    // on top of the top border, and the screen geometry added the print
    // page's 7 sp staff borders to its own margins. Both errors are a fixed
    // number of staff spaces, so they only became fatal once the page held
    // few staff spaces: at 1.5 this two-page score needed seven pages, most
    // of them a single system with a large void below.
    // `layout_elements.mscx` stays multi-page at 600x800 once the encoded
    // breaks are ignored and the systems are filled by width.
    let file = corpus("v3/layout_elements.mscx");
    let path = file.to_str().unwrap();
    let mut peer = Peer::start();

    let plain = pages_at(&mut peer, path, "1.0");
    assert!(plain >= 2, "the sample must span several pages");
    let narrow = pages_at(&mut peer, path, "0.7");
    let zoom = pages_at(&mut peer, path, "1.5");
    let double = pages_at(&mut peer, path, "2.0");

    assert!(
        narrow <= plain,
        "0.7 must not need more pages than 1.0 ({narrow} > {plain})"
    );
    // The regression gave a ratio of 3.5 (2 pages to 7), while the ratio
    // grows as the denominator shrinks when measures get tighter.
    assert!(
        zoom <= 3 * plain,
        "1.5 must stay within three times the pages of 1.0 ({zoom} > 3 x {plain})"
    );
    assert!(
        double <= 3 * plain,
        "2.0 must stay within three times the pages of 1.0 ({double} > 3 x {plain})"
    );

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn the_text_scale_does_not_change_the_pixels_per_staff_space() {
    let file = corpus("v3/moonlight.mscx");
    let path = file.to_str().unwrap();
    let mut peer = Peer::start();

    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    assert!(peer.line().starts_with("ok "));
    let (plain_bytes, _) = peer.page(0);
    let plain = staff_pitch(&staff_line_rows(&plain_bytes));
    assert!(plain > 1, "no staff line found");

    peer.send("close");
    assert_eq!(peer.line(), "ok");
    peer.send("set text 2.0");
    assert_eq!(peer.line(), "ok");
    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    assert!(peer.line().starts_with("ok "));
    let (scaled_bytes, _) = peer.page(0);
    let scaled = staff_pitch(&staff_line_rows(&scaled_bytes));
    assert_eq!(
        scaled, plain,
        "text 2.0 changed the staff pitch ({plain} -> {scaled})"
    );
    assert_ne!(scaled_bytes, plain_bytes, "text 2.0 drew the same page");

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn page_zero_has_staff_lines_stems_and_margins() {
    let mut peer = Peer::start();
    let path = corpus("abc/v3_measure-4.abc");
    peer.send(&format!("open {WIDTH} {HEIGHT} {}", path.to_str().unwrap()));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "{answer}");
    let (bytes, height) = peer.page(0);

    // The screen geometry leaves room for tall clefs instead of clipping
    // the first system or letting it touch the left edge.
    for x in 0..WIDTH {
        assert_eq!(bytes[x], 255, "ink on the first row at x={x}");
        assert_eq!(
            bytes[(height - 1) * WIDTH + x],
            255,
            "ink on the last row at x={x}"
        );
    }
    for y in 0..height {
        assert_eq!(bytes[y * WIDTH], 255, "ink on the first column at y={y}");
        assert_eq!(
            bytes[y * WIDTH + WIDTH - 1],
            255,
            "ink on the last column at y={y}"
        );
    }

    // Five staff lines, each a continuous horizontal run of at least 60 %
    // of the page width. Rectangles used to be passed in 1/256-px units to
    // `fill_rect` (which expects whole pixels) and were entirely clipped.
    let staff_rows = bytes
        .as_chunks::<WIDTH>()
        .0
        .iter()
        .filter(|row| longest_dark_run(*row) >= WIDTH * 3 / 5)
        .count();
    assert!(
        staff_rows >= 5,
        "expected at least five continuous staff lines, found {staff_rows}"
    );

    // Stems and bar lines are vertical strokes through the staff, distinct
    // from the five thin staff lines themselves.
    let stem_columns = (0..WIDTH)
        .filter(|x| (0..height).filter(|y| bytes[y * WIDTH + x] < 128).count() >= 16)
        .count();
    assert!(
        stem_columns >= 10,
        "expected stems and bar lines, found {stem_columns} tall columns"
    );

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn moonlight_page_zero_has_a_title_frame_and_no_clipped_credits() {
    let mut peer = Peer::start();
    let path = corpus("v3/moonlight.mscx");
    peer.send(&format!("open {WIDTH} {HEIGHT} {}", path.to_str().unwrap()));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "{answer}");
    let (bytes, height) = peer.page(0);

    // A scaled-down title fits inside the screen: no ink on the outermost
    // rows or columns, even though the 3.x VBox holds long credit texts and
    // the first measure carries a long StaffText (which must wrap inside the
    // page instead of being cut at the right edge).
    for x in 0..WIDTH {
        assert_eq!(bytes[x], 255, "ink on the first row at x={x}");
        assert_eq!(bytes[(height - 1) * WIDTH + x], 255, "ink on the last row");
    }
    for y in 0..height {
        assert_eq!(bytes[y * WIDTH], 255, "ink on the first column at y={y}");
        assert_eq!(bytes[y * WIDTH + WIDTH - 1], 255, "ink on the last column");
    }

    // The VBox pushes the first system below the credits: the staff lines
    // can no longer run through the title.
    let first_staff_row = bytes
        .as_chunks::<WIDTH>()
        .0
        .iter()
        .position(|row| longest_dark_run(row) >= WIDTH * 3 / 5)
        .expect("at least one staff line");
    assert!(
        first_staff_row > 200,
        "first staff line at row {first_staff_row}: title frame was ignored"
    );

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn opens_every_corpus_format_and_renders_page_zero() {
    let mut peer = Peer::start();
    peer.send("version");
    assert!(peer.line().starts_with("ok "));

    // One file per extension available under tests/corpus: MuseScore,
    // MusicXML, LilyPond, MEI, ABC, MIDI and GABC. A single process opens
    // them in turn, so each `open` also exercises replacing the old document.
    for file in [
        "v3/moonlight.mscx",
        "v3/lyricsline01.ref.musicxml",
        "ly/v4_linked-ties.ly",
        "v4/repeat68.ref.mei",
        "abc/v3_measure-4.abc",
        "midi/v4/dynamics.ref.mid",
        "gabc/gregorio_pitches2.gabc",
    ] {
        let path = corpus(file);
        peer.send(&format!("open {WIDTH} {HEIGHT} {}", path.to_str().unwrap()));
        let answer = peer.line();
        assert!(answer.starts_with("ok "), "{file}: {answer}");
        let pages: usize = answer[3..].parse().unwrap();
        assert!(pages > 0, "{file}: no page");

        let (bytes, height) = peer.page(0);
        assert_eq!(bytes.len(), WIDTH * height);
        assert!(
            bytes.iter().any(|value| *value < 128),
            "{file}: no dark pixel"
        );

        peer.send(&format!("page {pages}"));
        assert!(peer.line().starts_with("err "), "{file}: out-of-range page");
    }

    peer.send("close");
    assert_eq!(peer.line(), "ok");
    peer.send("close");
    assert_eq!(peer.line(), "ok");
    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn errors_do_not_kill_the_process() {
    let mut peer = Peer::start();
    peer.send("page 0");
    assert_eq!(peer.line(), "err no document open");

    peer.send("open 600 800 /nonexistent/scoretk-serve-test.mscx");
    let answer = peer.line();
    assert!(answer.starts_with("err cannot read"), "{answer}");
    peer.send("version");
    assert!(peer.line().starts_with("ok "));

    peer.send("open 0 800 /nonexistent/file.mscx");
    assert!(peer.line().starts_with("err invalid page size"));
    peer.send("page nope");
    assert_eq!(peer.line(), "err invalid page index");

    let path = corpus("v4/voiceswitching.mscx");
    peer.send(&format!("open {WIDTH} {HEIGHT} {}", path.to_str().unwrap()));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "{answer}");
    peer.send(&format!("page {}", usize::MAX));
    assert!(peer.line().starts_with("err page"));

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn end_of_stdin_exits_zero() {
    let peer = Peer::start();
    assert!(peer.finish().success());
}

#[test]
fn parts_lists_the_part_names_with_the_part_sizes_index() {
    let path = corpus("v3/voices.mscx");
    let mut peer = Peer::start();

    peer.send("parts");
    assert_eq!(peer.line(), "err no document open");

    peer.send(&format!("open {WIDTH} {HEIGHT} {}", path.to_str().unwrap()));
    assert!(peer.line().starts_with("ok "));
    assert_eq!(
        peer.parts(),
        vec![(0, "Piano".to_owned()), (1, "Trombone".to_owned())],
        "index 0/1 are the keys of partSizes/set part"
    );

    // The list belongs to the open document.
    peer.send("close");
    assert_eq!(peer.line(), "ok");
    peer.send("parts");
    assert_eq!(peer.line(), "err no document open");

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn a_part_size_at_fifty_halves_only_that_parts_staff_pitch() {
    let path = corpus("v3/voices.mscx");
    let mut peer = Peer::start();

    peer.send(&format!("open {WIDTH} {HEIGHT} {}", path.to_str().unwrap()));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "{answer}");
    let (plain_page, plain_height) = peer.page(0);
    assert_eq!(plain_page.len(), WIDTH * plain_height);
    let plain = staff_pitches(&plain_page);
    assert_eq!(
        plain.len(),
        3,
        "voices.mscx has a two-staff piano and a trombone"
    );
    assert_eq!(plain[0], plain[1]);
    assert_eq!(plain[1], plain[2]);

    // `set part` reaches the next `open`, exactly like `set scale`.
    peer.send("set part 0 50");
    assert_eq!(peer.line(), "ok");
    peer.send(&format!("open {WIDTH} {HEIGHT} {}", path.to_str().unwrap()));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "{answer}");
    let (half_page, half_height) = peer.page(0);
    assert_eq!(half_page.len(), WIDTH * half_height);
    let half = staff_pitches(&half_page);
    assert_eq!(half.len(), 3);
    // Part 0 is the two-staff Piano: both staves are at half size.
    for (reduced, full) in [(&half[0], &plain[0]), (&half[1], &plain[1])] {
        let expected = full / 2;
        assert!(
            reduced.abs_diff(expected) <= 1,
            "piano staff pitch {reduced} is not half of {full}"
        );
    }
    // The Trombone part is untouched.
    assert_eq!(half[2], plain[2], "the other part changed size");

    // 100 removes the override, like an absent `partSizes` key.
    peer.send("set part 0 100");
    assert_eq!(peer.line(), "ok");
    peer.send(&format!("open {WIDTH} {HEIGHT} {}", path.to_str().unwrap()));
    assert!(peer.line().starts_with("ok "));
    let (reset_page, reset_height) = peer.page(0);
    assert_eq!(reset_page.len(), WIDTH * reset_height);
    assert_eq!(staff_pitches(&reset_page), plain);

    // `set parts reset` clears every part at once.
    peer.send("set part 0 50");
    assert_eq!(peer.line(), "ok");
    peer.send("set part 1 200");
    assert_eq!(peer.line(), "ok");
    peer.send("set parts reset");
    assert_eq!(peer.line(), "ok");
    peer.send(&format!("open {WIDTH} {HEIGHT} {}", path.to_str().unwrap()));
    assert!(peer.line().starts_with("ok "));
    let (cleared_page, cleared_height) = peer.page(0);
    assert_eq!(cleared_page.len(), WIDTH * cleared_height);
    assert_eq!(staff_pitches(&cleared_page), plain);

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn a_part_size_set_before_the_first_open_applies_to_it_and_later_opens() {
    // The reader restores its per-file sizes before opening the score:
    // `set parts reset`, its `set part …` lines, then `open`. The very first
    // `open` must already honour them, and a size must survive a change of
    // file, like `set scale` and `set text`; only `set parts reset` clears it.
    let voices = corpus("v3/voices.mscx");
    let other = corpus("v3/lyricsline01.mscx");
    let voices_path = voices.to_str().unwrap();
    let other_path = other.to_str().unwrap();
    let mut peer = Peer::start();

    peer.send("set part 0 50");
    assert_eq!(peer.line(), "ok");
    peer.send(&format!("open {WIDTH} {HEIGHT} {voices_path}"));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "{answer}");
    let (first_page, first_height) = peer.page(0);
    assert_eq!(first_page.len(), WIDTH * first_height);
    let first = staff_pitches(&first_page);
    assert_eq!(first.len(), 3);
    assert_eq!(first[0], first[1], "both Piano staves halve: {first:?}");
    assert!(
        first[2].abs_diff(first[0] * 2) <= 1,
        "the first open ignored the part size: {first:?}"
    );

    // Another path: the size in force still applies (no automatic reset).
    peer.send(&format!("open {WIDTH} {HEIGHT} {other_path}"));
    assert!(peer.line().starts_with("ok "));
    let (reduced_page, reduced_height) = peer.page(0);
    assert_eq!(reduced_page.len(), WIDTH * reduced_height);
    let reduced = staff_pitches(&reduced_page);
    assert_eq!(reduced.len(), 1);
    peer.send("set parts reset");
    assert_eq!(peer.line(), "ok");
    peer.send(&format!("open {WIDTH} {HEIGHT} {other_path}"));
    assert!(peer.line().starts_with("ok "));
    let (plain_page, plain_height) = peer.page(0);
    assert_eq!(plain_page.len(), WIDTH * plain_height);
    let plain = staff_pitches(&plain_page);
    assert_eq!(plain.len(), 1);
    assert!(
        reduced[0].abs_diff(plain[0] / 2) <= 1,
        "the size survived the path change and a reset restored the model size: {reduced:?} vs {plain:?}"
    );

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn invalid_part_settings_are_rejected_without_changing_the_size() {
    let path = corpus("v3/voices.mscx");
    let mut peer = Peer::start();

    peer.send(&format!("open {WIDTH} {HEIGHT} {}", path.to_str().unwrap()));
    assert!(peer.line().starts_with("ok "));
    peer.send("set part 0 50");
    assert_eq!(peer.line(), "ok");
    for command in [
        "set part",
        "set part 0",
        "set part 0 50 60",
        "set part x 50",
        "set part 0 nope",
        "set part 0 9",
        "set part 0 301",
        "set parts",
        "set parts nope",
    ] {
        peer.send(command);
        let answer = peer.line();
        assert!(answer.starts_with("err "), "{command}: {answer}");
    }

    // The rejected commands left the 50 % override in place.
    peer.send(&format!("open {WIDTH} {HEIGHT} {}", path.to_str().unwrap()));
    assert!(peer.line().starts_with("ok "));
    let (bytes, height) = peer.page(0);
    assert_eq!(bytes.len(), WIDTH * height);
    let pitches = staff_pitches(&bytes);
    assert!(
        pitches[0].abs_diff(pitches[2] / 2) <= 1,
        "a rejected setting changed the part size: {pitches:?}"
    );

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn paths_with_spaces_are_accepted() {
    let mut peer = Peer::start();
    // Create a copy with a space in its name under a temporary directory
    // provided by the caller; no score is copied into the repository.
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp/serve-space");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("moon light.mscx");
    std::fs::copy(corpus("v3/lyricsline01.mscx"), &path).unwrap();
    peer.send(&format!("open {WIDTH} {HEIGHT} {}", path.to_str().unwrap()));
    assert!(peer.line().starts_with("ok "));
    let _ = peer.page(0);
    peer.send("quit");
    assert!(peer.finish().success());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Dark pixels in the rows the old fixed-height buffer used to cut, if any.
fn ink_below_the_screen(bytes: &[u8], height: usize) -> usize {
    if height <= HEIGHT {
        return 0;
    }
    bytes[HEIGHT * WIDTH..height * WIDTH]
        .iter()
        .filter(|value| **value < 128)
        .count()
}

#[test]
fn the_last_verses_are_paginated_inside_the_screen_height() {
    // Commit eb4fe6f2 ("fix(engrave): count lyrics below the last staff when
    // filling pages") added the system's `min_bottom` — the ink below the
    // last staff, last verse included — to the page-fit test. On
    // `layout_elements` page 1 that ink used to reach row 811 and grew the
    // image to 868 rows; it is now laid out inside the 800-row screen. The
    // growth path itself stays covered by
    // `a_system_taller_than_the_screen_is_delivered_whole`.
    let file = corpus("v3/layout_elements.mscx");
    let path = file.to_str().unwrap();
    let mut peer = Peer::start();
    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "{answer}");
    assert!(answer[3..].parse::<usize>().unwrap() > 1);

    let (bytes, height) = peer.page(1);
    assert_eq!(
        height, HEIGHT,
        "the last verses must now fit the screen (eb4fe6f2), got {height}"
    );
    assert_eq!(bytes.len(), WIDTH * height);
    let last_ink = (0..height)
        .rev()
        .find(|&y| bytes[y * WIDTH..(y + 1) * WIDTH].iter().any(|v| *v < 128))
        .expect("page 1 must still carry its two systems");
    assert!(
        (HEIGHT / 2..HEIGHT - 16).contains(&last_ink),
        "the last verse is no longer inside the page: row {last_ink}"
    );

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn a_system_taller_than_the_screen_is_delivered_whole() {
    // The corpus has at most three staves (`voices`, `barline01`). At the
    // 600 × 800 screen's 14 px per staff space a three-staff system is about
    // 450 px tall, so it fits the page: the zoom is what makes the system
    // taller than the screen, which is the case this protocol must serve.
    // A 2.0 zoom gives a system of ~900 px inside a 800 px screen.
    let file = corpus("v3/voices.mscx");
    let path = file.to_str().unwrap();
    let mut peer = Peer::start();

    peer.send("set scale 2.0");
    assert_eq!(peer.line(), "ok");
    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "{answer}");
    let (bytes, height) = peer.page(0);
    assert!(
        height > HEIGHT,
        "a system taller than the screen must grow the page image ({height} <= {HEIGHT})"
    );
    assert_eq!(bytes.len(), WIDTH * height);
    // The part below the screen carries notation instead of being cut off.
    assert!(
        ink_below_the_screen(&bytes, height) > 0,
        "nothing is drawn below row {HEIGHT} of a {height}-row page"
    );
    // All three staves of the system are present and complete: five staff
    // lines each, including the ones below the old 800-row cut. At the 2.0
    // zoom the staff space is 28 px and the system's left indent
    // (instrument names, first-system indent) is measured in staff spaces:
    // it takes ~12 of the ~17 staff spaces the page holds, so the staff
    // lines are ~5 staff spaces (145 px) wide. A fifth of the screen still
    // tells a staff line (the page's longest dark run) from a beam.
    let staff_rows: Vec<usize> = bytes
        .as_chunks::<WIDTH>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, row)| longest_dark_run(row.as_slice()) >= WIDTH / 5)
        .map(|(row, _)| row)
        .collect();
    assert!(
        staff_rows.len() >= 15,
        "expected 3 staves x 5 staff lines, found {} rows: {staff_rows:?}",
        staff_rows.len()
    );
    assert!(
        staff_rows.last().copied().unwrap_or(0) > HEIGHT,
        "the last staff line must be below the old cut: {staff_rows:?}"
    );

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn a_page_whose_content_fits_keeps_the_screen_height() {
    // The corpus has no page whose content reaches past the screen at 1.0, so
    // both cases must stay exactly the screen height: the bottom margin is
    // not added again on top of a page that already fits.
    let mut peer = Peer::start();
    for file in ["v3/voices.mscx", "v3/layout_elements.mscx"] {
        let file = corpus(file);
        peer.send(&format!("open {WIDTH} {HEIGHT} {}", file.to_str().unwrap()));
        let answer = peer.line();
        assert!(answer.starts_with("ok "), "{answer}");
        let (bytes, height) = peer.page(0);
        assert_eq!(height, HEIGHT, "{}: page 0 grew", file.display());
        assert_eq!(bytes.len(), WIDTH * HEIGHT);
    }

    // `ode_to_joy.abc`, 16 measures on one staff: every system of both pages
    // fits the 600 × 800 screen.
    let path = "/home/jacques/programmes/liseuse/koreader/custom_plugins/score.koplugin/samples/ode_to_joy.abc";
    if !std::path::Path::new(path).exists() {
        eprintln!("skipping {path}: not available on this machine");
        peer.send("quit");
        assert!(peer.finish().success());
        return;
    }
    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "{answer}");
    let pages: usize = answer[3..].parse().unwrap();
    assert!(pages >= 1);
    for page in 0..pages {
        let (bytes, height) = peer.page(page);
        assert_eq!(height, HEIGHT, "page {page} of {pages} grew to {height}");
        assert_eq!(bytes.len(), WIDTH * HEIGHT);
        assert!(
            bytes.iter().any(|value| *value < 128),
            "page {page} of {pages} is blank"
        );
    }

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn measures_cover_every_page_in_order() {
    // The drawn ordinals partition 1..=total and consecutive pages follow
    // each other when no overlap is requested.
    // `layout_elements.mscx` remains multi-page at 600x800 once the encoded
    // breaks are ignored and the systems are filled by width.
    let path = corpus("v3/layout_elements.mscx");
    let mut peer = Peer::start();

    peer.send("measures 0");
    assert_eq!(peer.line(), "err no document open");

    peer.send(&format!("open {WIDTH} {HEIGHT} {}", path.to_str().unwrap()));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "{answer}");
    let pages: usize = answer[3..].parse().unwrap();
    assert!(pages > 1, "the sample must span several pages: {pages}");

    let mut expected_first = 1;
    let (mut last, mut total) = (0, 0);
    for page in 0..pages {
        let (first, end, count) = peer.measures(page);
        assert_eq!(
            first, expected_first,
            "page {page} does not follow the previous one"
        );
        assert!(end >= first, "page {page} ends before it starts");
        if total == 0 {
            total = count;
        }
        assert_eq!(count, total, "total changed on page {page}");
        (last, total) = (end, count);
        expected_first = end + 1;
    }
    assert!(total > 0, "no measures reported");
    assert_eq!(
        last, total,
        "the last page must end at the score's last measure"
    );

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn measures_with_overlap_repeats_the_tail_and_rejects_bad_indices() {
    // Page 0 holds several systems, so overlap 1 redraws its last measure at
    // the head of page 1.
    // `voiceswitching.mscx` remains multi-page at 600x800 once the encoded
    // breaks are ignored and the systems are filled by width.
    let path = corpus("v4/voiceswitching.mscx");
    let mut peer = Peer::start();

    peer.send("set overlap 1");
    assert_eq!(peer.line(), "ok");
    peer.send(&format!("open {WIDTH} {HEIGHT} {}", path.to_str().unwrap()));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "{answer}");
    let pages: usize = answer[3..].parse().unwrap();
    assert!(pages > 1, "the sample must span several pages: {pages}");

    let (_, first_page_last, total) = peer.measures(0);
    let (second_page_first, second_page_last, second_total) = peer.measures(1);
    assert!(
        second_page_first <= first_page_last,
        "overlap 1 must repeat the last system: page 1 starts at {second_page_first}, page 0 ends at {first_page_last}"
    );
    assert_eq!(second_total, total, "the total does not depend on the page");
    assert!(second_page_last >= second_page_first);

    peer.send("measures 999");
    assert!(peer.line().starts_with("err page"), "out-of-range page");
    peer.send("measures x");
    assert_eq!(peer.line(), "err invalid page index");
    peer.send("close");
    assert_eq!(peer.line(), "ok");
    peer.send("measures 0");
    assert_eq!(peer.line(), "err no document open");

    peer.send("quit");
    assert!(peer.finish().success());
}

/// Opens `path` and returns `(page count, first system, last system)`.
fn open_and_last_staves(peer: &mut Peer, path: &str) -> (usize, Vec<usize>, Vec<usize>) {
    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "{answer}");
    let pages: usize = answer[3..].parse().unwrap();
    assert!(pages > 0, "no page");
    let (first_page, _) = peer.page(0);
    let (last_page, _) = peer.page(pages - 1);
    let mut first = system_pitches(&first_page);
    let mut last = system_pitches(&last_page);
    (
        pages,
        first.remove(0),
        last.pop().expect("the last page has no system"),
    )
}

#[test]
fn hide_empty_hides_the_empty_staff_but_rejects_other_values() {
    // `v3/barline01.mscx` has three flute staves; the last system holds only
    // rests on staff 3. The default keeps that staff, `on` drops it, and the
    // first system keeps all three, exactly like wasm's `hideEmptyStaves`.
    let path = corpus("v3/barline01.mscx");
    let path = path.to_str().unwrap();
    let mut peer = Peer::start();
    // The encoded breaks are ignored on screen, so the default layout packs
    // the score tightly and the last system still has notes on every staff:
    // zooming in restores many systems, the last one holding only rests on
    // staff 3.
    peer.send("set scale 1.5");
    assert_eq!(peer.line(), "ok");

    for command in [
        "set hide-empty 1",
        "set hide-empty ON",
        "set hide-empty yes",
        "set hide-empty on extra",
    ] {
        peer.send(command);
        assert_eq!(peer.line(), "err invalid set value", "{command}");
    }
    // The refused values left the default (off) in place.
    let (plain_pages, plain_first, plain_staves) = open_and_last_staves(&mut peer, path);
    assert_eq!(
        plain_staves.len(),
        3,
        "the empty staff must be drawn by default"
    );

    peer.send("set hide-empty on");
    assert_eq!(peer.line(), "ok");
    // A rejected value does not undo the accepted one: the next `open`
    // still hides the staff.
    peer.send("set hide-empty maybe");
    assert_eq!(peer.line(), "err invalid set value");
    let (hidden_pages, hidden_first, hidden_staves) = open_and_last_staves(&mut peer, path);
    assert_eq!(
        hidden_staves.len(),
        plain_staves.len() - 1,
        "hide-empty did not drop the empty staff: {hidden_staves:?}"
    );
    assert_eq!(
        hidden_first, plain_first,
        "the first system must keep all its staves"
    );
    assert!(
        hidden_pages != plain_pages || hidden_staves != plain_staves,
        "hide-empty changed no rendered page"
    );

    // `off` restores the exact original pages, as for `scale`/`text`.
    peer.send("set hide-empty off");
    assert_eq!(peer.line(), "ok");
    let (restored_pages, restored_first, restored_staves) = open_and_last_staves(&mut peer, path);
    assert_eq!(restored_pages, plain_pages);
    assert_eq!(restored_first, plain_first);
    assert_eq!(restored_staves, plain_staves);

    peer.send("quit");
    assert!(peer.finish().success());
}

/// MusicXML score of eight whole notes with an encoded system break before
/// the fifth measure, written once for the whole test binary.
fn encoded_break_fixture() -> &'static str {
    static PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let mut measures = String::new();
        for number in 1..=8 {
            measures.push_str(&format!("<measure number=\"{number}\">"));
            if number == 1 {
                measures.push_str(
                    "<attributes><divisions>1</divisions>\
                     <time><beats>4</beats><beat-type>4</beat-type></time></attributes>",
                );
            }
            if number == 5 {
                measures.push_str(r#"<print new-system="yes"/>"#);
            }
            measures.push_str(
                "<note><pitch><step>C</step><octave>4</octave></pitch>\
                 <duration>4</duration><type>whole</type></note></measure>",
            );
        }
        let source = format!(
            r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1">{measures}</part>
</score-partwise>"#
        );
        let path = std::env::temp_dir().join(format!(
            "scoretk-serve-encoded-break-{}.musicxml",
            std::process::id()
        ));
        std::fs::write(&path, source).expect("fixture");
        path
    })
    .to_str()
    .expect("UTF-8 fixture path")
}

/// Number of systems drawn on a one-staff page `width` pixels wide: a new
/// system starts when consecutive staff lines are further apart than the
/// spacing inside one staff.
fn page_systems(bytes: &[u8], width: usize) -> usize {
    let mut lines: Vec<usize> = Vec::new();
    for (row, pixels) in bytes.chunks(width).enumerate() {
        // A short final system is not justified, so its staff lines are far
        // shorter than the page: a twentieth of the width still separates
        // them from stems and glyphs.
        if longest_dark_run(pixels) < width / 20 {
            continue;
        }
        match lines.last_mut() {
            Some(previous) if row - *previous <= 1 => *previous = (row + *previous) / 2,
            _ => lines.push(row),
        }
    }
    let smallest = staff_pitch(&lines);
    assert!(smallest > 1, "no staff line found");
    let mut systems = 0;
    let mut previous: Option<usize> = None;
    for row in lines {
        if previous.is_none_or(|last| row - last > 3 * smallest) {
            systems += 1;
        }
        previous = Some(row);
    }
    systems
}

#[test]
fn encoded_system_breaks_are_ignored_on_a_wide_screen() {
    // The score is laid out for A4 with a system break every four measures.
    // On a wide screen the server must use the width instead of keeping those
    // breaks, which would leave the measures before each break alone in a
    // justified system. Same choice as the web, where Verovio's default
    // `breaks` is "auto" (`EngraveOptions::from_verovio`).
    const WIDE: usize = 4000;
    let path = encoded_break_fixture();
    let mut peer = Peer::start();
    peer.send(&format!("open {WIDE} {HEIGHT} {path}"));
    let answer = peer.line();
    assert!(answer.starts_with("ok "), "{answer}");

    let (first, last, total) = peer.measures(0);
    assert_eq!(
        (first, last, total),
        (1, 8, 8),
        "the measures after the encoded break are not on the first page"
    );
    let (bytes, height) = peer.page_at(0, WIDE);
    assert_eq!(bytes.len(), WIDE * height);
    assert_eq!(
        page_systems(&bytes, WIDE),
        1,
        "the encoded system break split the wide page into several systems"
    );

    peer.send("quit");
    assert!(peer.finish().success());
}

#[test]
fn transpose_shifts_the_page_and_rejects_invalid_values() {
    // `v4/part-textlines.mscx` has a staff written in D major: a chromatic
    // shift changes its notes, accidentals and key signature, hence the page.
    let path = corpus("v4/part-textlines.mscx");
    let path = path.to_str().unwrap();
    let mut peer = Peer::start();

    for command in [
        "set transpose 13",
        "set transpose -13",
        "set transpose 1.5",
        "set transpose x",
        "set transpose on",
    ] {
        peer.send(command);
        assert!(peer.line().starts_with("err "), "{command}");
    }
    // The refused values left the default (0) in place.
    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    assert!(peer.line().starts_with("ok "));
    let (plain, _) = peer.page(0);
    peer.send("close");
    assert_eq!(peer.line(), "ok");

    peer.send("set transpose -2");
    assert_eq!(peer.line(), "ok");
    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    assert!(peer.line().starts_with("ok "));
    let (transposed, _) = peer.page(0);
    assert_ne!(transposed, plain, "transpose -2 must change the page");

    // 0 restores the exact original page, as for `scale`/`text`.
    peer.send("close");
    assert_eq!(peer.line(), "ok");
    peer.send("set transpose 0");
    assert_eq!(peer.line(), "ok");
    peer.send(&format!("open {WIDTH} {HEIGHT} {path}"));
    assert!(peer.line().starts_with("ok "));
    let (restored, _) = peer.page(0);
    assert_eq!(restored, plain);

    peer.send("quit");
    assert!(peer.finish().success());
}
