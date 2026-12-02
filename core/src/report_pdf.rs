//! The report as a PDF document (A4): flowing text, tables that break
//! across pages (with the header repeated, and wide tables split into
//! column groups), and vector plots two per row.

use crate::canvas::{Anchor, Rgb, TEXT};
use crate::pdf::{Font, PAGE_H, PAGE_W, Page, Scaled, width, wrap};
use crate::report::Block;
use crate::table::Table;

const LEFT: f64 = 50.0;
const RIGHT: f64 = 50.0;
const TOP: f64 = 56.0;
const BOTTOM: f64 = 54.0;
const AVAIL: f64 = PAGE_W - LEFT - RIGHT;
const BODY: f64 = 9.5;
const RULE: Rgb = Rgb(0xcc, 0xcc, 0xcc);
const LIGHT: Rgb = Rgb(0xdd, 0xdd, 0xdd);
const MUTED: Rgb = Rgb(0x88, 0x88, 0x88);
const BAD: Rgb = Rgb(0xb0, 0x30, 0x30);
const WARN: Rgb = Rgb(0xa0, 0x40, 0x00);
const PRE_BG: Rgb = Rgb(0xf3, 0xf3, 0xf3);

struct Layout {
    pages: Vec<Page>,
    y: f64,
}

impl Layout {
    fn page(&mut self) -> &mut Page {
        self.pages.last_mut().unwrap()
    }
    fn new_page(&mut self) {
        self.pages.push(Page::default());
        self.y = TOP;
    }
    /// Starts a new page unless `h` points fit below the cursor.
    fn need(&mut self, h: f64) {
        if self.y + h > PAGE_H - BOTTOM && self.y > TOP {
            self.new_page();
        }
    }
    fn lines(&mut self, text: &str, font: Font, size: f64, color: Rgb, gap_after: f64) {
        let lh = size * 1.35;
        for line in wrap(text, font, size, AVAIL) {
            self.need(lh);
            let y = self.y + size;
            self.page().text_font(LEFT, y, &line, font, size, Anchor::Start, false, color);
            self.y += lh;
        }
        self.y += gap_after;
    }

    fn table(&mut self, t: &Table, header: bool) {
        if t.columns.is_empty() {
            return;
        }
        let pad = 4.0;
        let ncol = t.columns.len();
        // Natural widths at a font size; a column is at most half the page
        // wide and wraps beyond that.
        let natural = |size: f64| -> Vec<f64> {
            (0..ncol)
                .map(|c| {
                    let mut w = if header { width(&t.columns[c], Font::Bold, size) } else { 0.0 };
                    for (ri, r) in t.rows.iter().enumerate() {
                        if let Some(cell) = r.get(c) {
                            let bold = matches!(t.emphasis.get(ri).map(String::as_str), Some("strong" | "good"));
                            w = w.max(width(cell, if bold { Font::Bold } else { Font::Regular }, size));
                        }
                    }
                    (w + 2.0 * pad).min(AVAIL * 0.5)
                })
                .collect()
        };
        let mut size = 8.5;
        let mut widths = natural(size);
        while widths.iter().sum::<f64>() > AVAIL && size > 6.0 {
            size -= 0.5;
            widths = natural(size);
        }
        // Column groups that fit, each led by the first column.
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut cur = vec![0];
        let mut used = widths[0];
        for c in 1..ncol {
            if used + widths[c] > AVAIL && cur.len() > 1 {
                groups.push(std::mem::take(&mut cur));
                cur = vec![0];
                used = widths[0];
            }
            cur.push(c);
            used += widths[c];
        }
        groups.push(cur);
        for (gi, g) in groups.iter().enumerate() {
            if gi > 0 {
                self.y += 6.0;
            }
            let lh = size * 1.3;
            let numeric = |c: usize| t.numeric.get(c).copied().unwrap_or(false);
            let draw_header = |l: &mut Layout| {
                if !header {
                    return;
                }
                let lines: Vec<Vec<String>> = g.iter().map(|&c| wrap(&t.columns[c], Font::Bold, size, widths[c] - 2.0 * pad + 0.01)).collect();
                let h = lines.iter().map(Vec::len).max().unwrap_or(1) as f64 * lh + 3.0;
                l.need(h + lh);
                let mut x = LEFT;
                for (k, &c) in g.iter().enumerate() {
                    for (i, line) in lines[k].iter().enumerate() {
                        let y = l.y + size + i as f64 * lh;
                        if numeric(c) {
                            l.page().text_font(x + widths[c] - pad, y, line, Font::Bold, size, Anchor::End, false, TEXT);
                        } else {
                            l.page().text_font(x + pad, y, line, Font::Bold, size, Anchor::Start, false, TEXT);
                        }
                    }
                    x += widths[c];
                }
                let total: f64 = g.iter().map(|&c| widths[c]).sum();
                l.y += h;
                let y = l.y - 1.5;
                l.page().hline(LEFT, LEFT + total, y, Rgb(0x66, 0x66, 0x66), 0.6);
            };
            draw_header(self);
            let total: f64 = g.iter().map(|&c| widths[c]).sum();
            for (ri, row) in t.rows.iter().enumerate() {
                let em = t.emphasis.get(ri).map(String::as_str).unwrap_or("");
                let (font, color) = match em {
                    "muted" => (Font::Regular, MUTED),
                    "bad" => (Font::Regular, BAD),
                    "strong" | "good" => (Font::Bold, TEXT),
                    _ => (Font::Regular, TEXT),
                };
                let lines: Vec<Vec<String>> = g.iter().map(|&c| wrap(row.get(c).map(String::as_str).unwrap_or(""), font, size, widths[c] - 2.0 * pad + 0.01)).collect();
                let h = lines.iter().map(Vec::len).max().unwrap_or(1) as f64 * lh + 2.0;
                if self.y + h > PAGE_H - BOTTOM {
                    self.new_page();
                    draw_header(self);
                }
                let mut x = LEFT;
                for (k, &c) in g.iter().enumerate() {
                    for (i, line) in lines[k].iter().enumerate() {
                        let y = self.y + size + i as f64 * lh;
                        if numeric(c) {
                            self.page().text_font(x + widths[c] - pad, y, line, font, size, Anchor::End, false, color);
                        } else {
                            self.page().text_font(x + pad, y, line, font, size, Anchor::Start, false, color);
                        }
                    }
                    x += widths[c];
                }
                self.y += h;
                let y = self.y - 1.0;
                self.page().hline(LEFT, LEFT + total, y, LIGHT, 0.4);
            }
        }
        self.y += 10.0;
    }
}

/// The report blocks as a PDF file.
pub fn pdf(blocks: &[Block]) -> Vec<u8> {
    let mut l = Layout { pages: Vec::new(), y: TOP };
    l.new_page();
    let mut title = String::new();
    for b in blocks {
        match b {
            Block::Title(t) => {
                title = t.clone();
                l.lines(t, Font::Bold, 18.0, TEXT, 8.0);
            }
            Block::Heading(t) => {
                l.need(60.0);
                l.y += 8.0;
                l.lines(t, Font::Bold, 13.5, TEXT, 0.0);
                let y = l.y + 1.0;
                l.page().hline(LEFT, LEFT + AVAIL, y, RULE, 1.2);
                l.y += 8.0;
            }
            Block::Subheading(t) => {
                l.need(40.0);
                l.y += 4.0;
                l.lines(t, Font::Bold, 11.0, TEXT, 3.0);
            }
            Block::Para(t) => l.lines(t, Font::Regular, BODY, TEXT, 6.0),
            Block::Warn(t) => l.lines(t, Font::Regular, BODY, WARN, 6.0),
            Block::Pre(t) => {
                let size = 8.0;
                let lh = size * 1.3;
                for line in wrap(t, Font::Mono, size, AVAIL - 12.0) {
                    l.need(lh);
                    let y = l.y;
                    l.page().fill_rect(LEFT, y, AVAIL, lh, PRE_BG);
                    l.page().text_font(LEFT + 6.0, y + size, &line, Font::Mono, size, Anchor::Start, false, TEXT);
                    l.y += lh;
                }
                l.y += 8.0;
            }
            Block::Pairs(p) => {
                let mut t = Table::new(&["", ""], &[false, false]);
                for (k, v) in p {
                    t.push(vec![k.clone(), v.clone()], "", "");
                }
                l.table(&t, false);
            }
            Block::Table(t) => l.table(t, true),
            Block::Plots(ps) => {
                // Plots are laid out at 360 × 290 pixels and scaled to half
                // the page width.
                let (pw, ph) = (360.0, 290.0);
                let scale = (AVAIL - 12.0) / 2.0 / pw;
                for pair in ps.chunks(2) {
                    l.need(ph * scale + 6.0);
                    for (k, p) in pair.iter().enumerate() {
                        let ox = LEFT + k as f64 * (pw * scale + 12.0);
                        let oy = l.y;
                        let mut c = Scaled { page: l.page(), ox, oy, scale };
                        crate::canvas::draw(&mut c, p, 0.0, 0.0, pw, ph);
                    }
                    l.y += ph * scale + 8.0;
                }
            }
        }
    }
    let n = l.pages.len();
    for (i, p) in l.pages.iter_mut().enumerate() {
        p.text_font(PAGE_W / 2.0, PAGE_H - 28.0, &format!("{} of {}", i + 1, n), Font::Regular, 8.0, Anchor::Middle, false, MUTED);
    }
    crate::pdf::document(&l.pages, &title)
}
