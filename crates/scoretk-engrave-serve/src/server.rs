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

//! Line protocol of the persistent engraving process.
//!
//! Commands: `version`, `set <key> <value>`, `open <width> <height> <path>`,
//! `parts`, `page <n>`, `measures <n>`, `close`, `quit`. Replies are `ok …` or
//! `err <one-line message>`; a `page` reply is `ok <bytes> <height>` followed by exactly
//! `<bytes> = width × height` raw grey bytes. `height` is the screen height
//! given to `open`, unless the page's content is taller: it is then the
//! bottom of the lowest drawn item plus the bottom margin, in pixels. A
//! system taller than the screen is thus delivered whole instead of being
//! clipped. The engraver knows neither a viewport nor scrolling: it always
//! renders the whole page. Every reply is flushed. Nothing is written to
//! stdout except replies.
//!
//! `set` changes the next `open` calls, never the document already open:
//! `set scale <f>` is the staff-size multiplier (notes), `set text <f>` the
//! multiplier of every text style. Both default to 1.0 and are bounded above
//! to 3.0; `set scale` goes down to 0.07, `set text` to 0.1. Out-of-range or
//! non-finite values are `err` replies and leave the current setting
//! unchanged. `set overlap <n>` repeats the last `n` systems of each page at
//! the top of the next one (0 by default, bounded to 0..=8); a non-integer or
//! out-of-range value is likewise an `err` reply that changes nothing.
//!
//! `set part <index> <percent>` and `set parts reset` fill
//! `EngraveOptions::part_mag_percent`, the **same** runtime part size cantus
//! sends as `partSizes` (0-based part index, percentage): 10 to 300, and 100
//! removes the override. Like `set scale` and `set text`, the sizes in force
//! apply to every `open`, whatever its path; only `set parts reset` clears
//! them. An unknown index is accepted and simply has no effect, exactly as in
//! the wasm wrapper.
//!
//! `parts` replies `ok <n>` followed by `n` lines `<index>\t<name>`, in
//! `Score::parts` order. `index` is the key of `set part`/`partSizes`;
//! `name` is the long name, else the abbreviation, else `Part <index>`, with
//! `RichText` line breaks collapsed to spaces (the protocol is line-based).
//! It requires an open document, since a part list belongs to a score.
//!
//! `measures <n>` replies `ok <first> <last> <total>`: 1-based ordinals of
//! the first and last measure drawn on page `n` (numbered like `page`, so
//! `set overlap` repeats a measure on the next page), and the score's total
//! number of measures. It reads the cached layout plan only: no page is
//! rendered. Errors are `err no document open`, `err invalid page index` and
//! the same `err page … out of range` as `page`.

use std::any::Any;
use std::io::{self, BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::Document;

/// Lower bound of `set scale`. At 0.07 on the reference 600 × 800 screen,
/// `screen_staff_px_at` still yields 1 px per staff space (14 * 0.07 rounds
/// down, then the 1 px floor applies), the smallest grid the rasteriser
/// accepts without dividing by a zero pixel size.
const SCALE_MIN: f64 = 0.07;
/// Lower bound of `set text`. `text_em` already floors the user text
/// multiplier at 0.1, so 0.1 is the smallest scale that has an effect.
const TEXT_SCALE_MIN: f64 = 0.1;
/// Upper bound shared by `set scale` and `set text`.
const SCALE_MAX: f64 = 3.0;
/// Bounds of `set part <index> <percent>` (a percentage of the part's
/// model size). 100 removes the override.
const PART_MAG_MIN: i32 = 10;
const PART_MAG_MAX: i32 = 300;
/// Bounds of `set overlap <n>`: number of systems repeated on the next page.
const OVERLAP_MAX: usize = 8;

/// The line protocol, owning one optional document at a time.
pub struct Server<W: Write> {
    out: W,
    doc: Option<Document>,
    /// Staff-size multiplier used by the next `open`.
    scale: f64,
    /// Text-style multiplier used by the next `open`.
    text_scale: f64,
    /// Runtime part sizes for the next `open`: `(0-based part index, percent)`,
    /// exactly `EngraveOptions::part_mag_percent` / wasm `partSizes`.
    part_sizes: Vec<(usize, i32)>,
    /// Systems of the previous page repeated on the next one for the next
    /// `open`, exactly `EngraveOptions::overlap`.
    overlap: usize,
}

impl<W: Write> Server<W> {
    pub fn new(out: W) -> Self {
        Self {
            out,
            doc: None,
            scale: 1.0,
            text_scale: 1.0,
            part_sizes: Vec::new(),
            overlap: 0,
        }
    }

    /// Handles one line; returns `false` when the caller should exit.
    pub fn handle_line(&mut self, line: &str) -> io::Result<bool> {
        let line = line.trim_end_matches(['\n', '\r']);
        let (command, rest) = match line.split_once(' ') {
            Some((command, rest)) => (command, rest),
            None => (line, ""),
        };
        match command {
            "version" => Self::reply(&mut self.out, &format!("ok {}", env!("CARGO_PKG_VERSION")))?,
            "set" => self.set(rest)?,
            "open" => self.open(rest)?,
            "parts" => self.parts()?,
            "page" => self.page(rest)?,
            "measures" => self.measures(rest)?,
            "close" => {
                self.doc = None;
                Self::reply(&mut self.out, "ok")?;
            }
            "quit" => return Ok(false),
            _ => Self::reply(&mut self.out, "err unknown command")?,
        }
        Ok(true)
    }

    /// Reads commands until EOF or `quit`. EOF is a normal exit.
    pub fn serve<R: BufRead>(&mut self, mut input: R) -> io::Result<()> {
        let mut line = String::new();
        loop {
            line.clear();
            if input.read_line(&mut line)? == 0 {
                return Ok(());
            }
            if !self.handle_line(&line)? {
                return Ok(());
            }
        }
    }

    fn set(&mut self, rest: &str) -> io::Result<()> {
        let Some((key, value)) = rest.split_once(' ') else {
            return Self::reply(
                &mut self.out,
                "err invalid set arguments (expected: set <key> <value>)",
            );
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "part" => return self.set_part(value),
            "overlap" => {
                let Ok(value) = value.parse::<usize>() else {
                    return Self::reply(&mut self.out, "err invalid set value");
                };
                if value > OVERLAP_MAX {
                    return Self::reply(
                        &mut self.out,
                        &format!("err set value out of range (expected 0..={OVERLAP_MAX})"),
                    );
                }
                self.overlap = value;
                return Self::reply(&mut self.out, "ok");
            }
            "parts" => {
                if value != "reset" {
                    return Self::reply(
                        &mut self.out,
                        "err unknown setting (expected: set parts reset)",
                    );
                }
                self.part_sizes.clear();
                return Self::reply(&mut self.out, "ok");
            }
            _ => {}
        }
        let (text, min) = match key {
            // `scale` sizes notes, `text` sizes every text style: the two
            // settings do not share the same lower bound.
            "scale" => (false, SCALE_MIN),
            "text" => (true, TEXT_SCALE_MIN),
            _ => return Self::reply(&mut self.out, "err unknown setting"),
        };
        let Ok(value) = value.parse::<f64>() else {
            return Self::reply(&mut self.out, "err invalid set value");
        };
        if !value.is_finite() || !(min..=SCALE_MAX).contains(&value) {
            return Self::reply(
                &mut self.out,
                &format!("err set value out of range (expected {min}..={SCALE_MAX})"),
            );
        }
        if text {
            self.text_scale = value;
        } else {
            self.scale = value;
        }
        Self::reply(&mut self.out, "ok")
    }

    /// `set part <index> <percent>`: fills `EngraveOptions::part_mag_percent`
    /// for the next `open` (the same field cantus fills from `partSizes`).
    /// 100 removes the override, like an absent key.
    fn set_part(&mut self, value: &str) -> io::Result<()> {
        let mut fields = value.split_whitespace();
        let (Some(index), Some(percent), None) = (fields.next(), fields.next(), fields.next())
        else {
            return Self::reply(
                &mut self.out,
                "err invalid part setting (expected: set part <index> <percent>)",
            );
        };
        let Ok(index) = index.parse::<usize>() else {
            return Self::reply(&mut self.out, "err invalid part index");
        };
        let Ok(percent) = percent.parse::<i32>() else {
            return Self::reply(&mut self.out, "err invalid set value");
        };
        if !(PART_MAG_MIN..=PART_MAG_MAX).contains(&percent) {
            return Self::reply(
                &mut self.out,
                &format!("err set value out of range (expected {PART_MAG_MIN}..={PART_MAG_MAX})"),
            );
        }
        if percent == 100 {
            self.part_sizes.retain(|(part, _)| *part != index);
        } else if let Some(entry) = self.part_sizes.iter_mut().find(|(part, _)| *part == index) {
            entry.1 = percent;
        } else {
            self.part_sizes.push((index, percent));
            self.part_sizes.sort_unstable_by_key(|(part, _)| *part);
        }
        Self::reply(&mut self.out, "ok")
    }

    /// `parts`: `ok <n>` then one `<index>\t<name>` line per part of the open
    /// document. The index is the key of `set part` and of wasm `partSizes`.
    fn parts(&mut self) -> io::Result<()> {
        let Some(document) = self.doc.as_ref() else {
            return Self::reply(&mut self.out, "err no document open");
        };
        let parts = document.parts();
        let mut text = format!("ok {}", parts.len());
        for part in parts {
            text.push('\n');
            text.push_str(&format!("{}\t{}", part.index, one_line(&part.name)));
        }
        Self::reply_block(&mut self.out, &text)
    }

    fn open(&mut self, rest: &str) -> io::Result<()> {
        // A new document always replaces (and therefore frees) the old one.
        self.doc = None;
        let mut fields = rest.splitn(3, ' ');
        let (Some(width), Some(height), Some(path)) = (fields.next(), fields.next(), fields.next())
        else {
            return Self::reply(
                &mut self.out,
                "err invalid open arguments (expected: open <width> <height> <path>)",
            );
        };
        let Ok(width) = width.trim().parse::<u32>() else {
            return Self::reply(&mut self.out, "err invalid width");
        };
        let Ok(height) = height.trim().parse::<u32>() else {
            return Self::reply(&mut self.out, "err invalid height");
        };
        let path = path.trim_start();
        let (scale, text_scale, overlap) = (self.scale, self.text_scale, self.overlap);
        // Part sizes are a runtime setting like `scale` and `text_scale`: they
        // apply to whichever document `open` builds, whatever its path. Only
        // `set parts reset` clears them.
        let part_sizes = self.part_sizes.clone();
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            Document::open_with(path, width, height, scale, text_scale, &part_sizes, overlap)
        }));
        match outcome {
            Ok(Ok(document)) => {
                let pages = document.page_count();
                self.doc = Some(document);
                Self::reply(&mut self.out, &format!("ok {pages}"))
            }
            Ok(Err(message)) => Self::reply(&mut self.out, &format!("err {}", one_line(&message))),
            Err(payload) => {
                self.doc = None;
                Self::reply(&mut self.out, &format!("err {}", internal_error(payload)))
            }
        }
    }

    fn page(&mut self, rest: &str) -> io::Result<()> {
        let Ok(index) = rest.trim().parse::<usize>() else {
            return Self::reply(&mut self.out, "err invalid page index");
        };
        let Some(document) = self.doc.as_mut() else {
            return Self::reply(&mut self.out, "err no document open");
        };
        let out = &mut self.out;
        // The reply is emitted inside the guarded closure so that the page
        // buffer can be borrowed straight into the caller's writer: no copy
        // of 480 KB is made per page.
        let outcome = catch_unwind(AssertUnwindSafe(|| match document.page(index) {
            Ok((bytes, height)) => {
                let count = bytes.len();
                Self::write_page(out, count, height, bytes)
            }
            Err(message) => Self::reply(out, &format!("err {}", one_line(&message))),
        }));
        match outcome {
            Ok(result) => result,
            Err(payload) => Self::reply(out, &format!("err {}", internal_error(payload))),
        }
    }

    /// `measures <n>`: measure ordinals of the page, from the cached plan.
    /// The single reply has no payload; no page is drawn.
    fn measures(&mut self, rest: &str) -> io::Result<()> {
        let Ok(index) = rest.trim().parse::<usize>() else {
            return Self::reply(&mut self.out, "err invalid page index");
        };
        let Some(document) = self.doc.as_ref() else {
            return Self::reply(&mut self.out, "err no document open");
        };
        let text = match document.page_measures(index) {
            Some((first, last, total)) => format!("ok {first} {last} {total}"),
            None => format!(
                "err page {index} out of range (document has {} pages)",
                document.page_count()
            ),
        };
        Self::reply(&mut self.out, &text)
    }

    fn reply(out: &mut W, text: &str) -> io::Result<()> {
        writeln!(out, "{}", one_line(text))?;
        out.flush()
    }

    /// Multi-line reply (`parts`): the caller expects the header and its
    /// lines as one block, flushed once.
    fn reply_block(out: &mut W, text: &str) -> io::Result<()> {
        writeln!(out, "{text}")?;
        out.flush()
    }

    fn write_page(out: &mut W, count: usize, height: usize, bytes: &[u8]) -> io::Result<()> {
        writeln!(out, "ok {count} {height}")?;
        out.write_all(bytes)?;
        out.flush()
    }
}

/// Protocol replies must be single lines, even when an error contains one.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|ch| if ch == '\n' || ch == '\r' { ' ' } else { ch })
        .collect()
}

fn internal_error(payload: Box<dyn Any + Send>) -> String {
    let message = if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "unknown panic".to_owned()
    };
    format!("internal error: {}", one_line(&message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_replies_never_contain_a_newline() {
        assert_eq!(one_line("a\nb\r c"), "a b  c");
    }
}
