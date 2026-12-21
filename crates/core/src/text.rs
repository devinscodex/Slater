//! Text on a page, for selecting and copying: every character with its box, in
//! reading order, and the arithmetic from a drag to a selection. No UI here.
//!
//! Owns: building the character list from MuPDF's structured text, mapping a
//! point to a character position, and turning a range into text and into the
//! boxes to highlight. Does not own: the mouse (the window turns a drag into two
//! points) or the clipboard.
//!
//! Positions are "insertion points": 0 is before the first character, `len` is
//! after the last. A selection is the characters between two of them, whichever
//! order they were dragged in. Points and boxes are page points, origin top left.

use std::ops::Range;

use mupdf::text_page::TextPageFlags;
use mupdf::{Document, Rect};

pub struct TChar {
    pub ch: char,
    pub rect: Rect,
    /// Index into `PageText::lines`.
    pub line: usize,
}

struct Line {
    y0: f32,
    y1: f32,
    start: usize,
    end: usize,
}

#[derive(Default)]
pub struct PageText {
    pub chars: Vec<TChar>,
    lines: Vec<Line>,
}

/// Read the text of `page`. `origin` is the page box's top left, so the points
/// returned start at (0, 0) like the rendered image does.
pub(crate) fn build(doc: &Document, page: usize, origin: (f32, f32)) -> crate::Result<PageText> {
    let p = doc.load_page(page as i32)?;
    let tp = p.to_text_page(TextPageFlags::PRESERVE_WHITESPACE)?;
    let mut out = PageText::default();
    for block in tp.blocks() {
        for line in block.lines() {
            let start = out.chars.len();
            let li = out.lines.len();
            let (mut y0, mut y1) = (f32::MAX, f32::MIN);
            for c in line.chars() {
                let Some(ch) = c.char() else { continue };
                let r = Rect::from(c.quad());
                let rect = Rect { x0: r.x0 - origin.0, y0: r.y0 - origin.1, x1: r.x1 - origin.0, y1: r.y1 - origin.1 };
                y0 = y0.min(rect.y0);
                y1 = y1.max(rect.y1);
                out.chars.push(TChar { ch, rect, line: li });
            }
            if out.chars.len() > start {
                out.lines.push(Line { y0, y1, start, end: out.chars.len() });
            }
        }
    }
    Ok(out)
}

impl PageText {
    /// The insertion point nearest the point (x, y): on the line the point is on
    /// (or the closest line), before or after the character it is over.
    pub fn index_at(&self, x: f32, y: f32) -> usize {
        let dist = |l: &Line| if y < l.y0 { l.y0 - y } else if y > l.y1 { y - l.y1 } else { 0.0 };
        let Some(line) = self.lines.iter().min_by(|a, b| dist(a).total_cmp(&dist(b))) else { return 0 };
        for i in line.start..line.end {
            let r = &self.chars[i].rect;
            if x < (r.x0 + r.x1) / 2.0 {
                return i;
            }
        }
        line.end
    }

    /// The selection between two insertion points, in either order.
    pub fn range(a: usize, b: usize) -> Range<usize> {
        a.min(b)..a.max(b)
    }

    /// The text of a selection, with a newline where a line ends.
    pub fn text(&self, r: Range<usize>) -> String {
        let mut s = String::new();
        let mut line = None;
        for c in self.chars.get(r).unwrap_or_default() {
            if line.is_some_and(|l| l != c.line) {
                s.push('\n');
            }
            line = Some(c.line);
            if !c.ch.is_control() {
                s.push(c.ch);
            }
        }
        s
    }

    /// One box per line to highlight for a selection.
    pub fn rects(&self, r: Range<usize>) -> Vec<Rect> {
        let mut out: Vec<(usize, Rect)> = Vec::new();
        for c in self.chars.get(r).unwrap_or_default() {
            match out.last_mut() {
                Some((l, u)) if *l == c.line => *u = u.r#union(&c.rect),
                _ => out.push((c.line, c.rect)),
            }
        }
        out.into_iter().map(|(_, r)| r).collect()
    }

    /// The whole page's text.
    pub fn all(&self) -> String {
        self.text(0..self.chars.len())
    }
}
