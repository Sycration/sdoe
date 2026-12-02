//! A small PDF writer: pages of vector graphics and text, with compressed
//! content streams. Text uses the bundled fonts (`font`), embedded as
//! subsets of the glyphs the document uses (TrueType CID fonts with a
//! ToUnicode map, so that the text can be searched and copied). The file
//! has no dates or other details of the machine that wrote it.

use crate::canvas::{Anchor, Canvas, Rgb};
use crate::font::{Face, font};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

/// A4 in points.
pub const PAGE_W: f64 = 595.28;
pub const PAGE_H: f64 = 841.89;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Font {
    Regular,
    Bold,
    Mono,
}

impl Font {
    fn face(self) -> Face {
        match self {
            Font::Regular => Face::Regular,
            Font::Bold => Face::Bold,
            Font::Mono => Face::Mono,
        }
    }
    fn res(self) -> &'static str {
        match self {
            Font::Regular => "/F1",
            Font::Bold => "/F2",
            Font::Mono => "/F3",
        }
    }
}

/// Text with tabs and line ends as spaces.
fn clean(s: &str) -> impl Iterator<Item = char> + '_ {
    s.chars().map(|c| if c.is_control() { ' ' } else { c })
}

/// Width of a text in points.
pub fn width(s: &str, font: Font, size: f64) -> f64 {
    let f = crate::font::font(font.face());
    clean(s).map(|c| f.advance(f.glyph(c)) as f64).sum::<f64>() * size / f.units_per_em as f64
}

/// Splits text into lines no wider than `w` (at spaces; words longer than
/// a line are split anywhere).
pub fn wrap(s: &str, font: Font, size: f64, w: f64) -> Vec<String> {
    let mut lines = Vec::new();
    for para in s.split('\n') {
        let mut cur = String::new();
        for word in para.split(' ') {
            let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if width(&cand, font, size) <= w || cur.is_empty() && width(word, font, size) <= w {
                cur = cand;
                continue;
            }
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
            }
            // A word longer than the line.
            let mut part = String::new();
            for ch in word.chars() {
                part.push(ch);
                if width(&part, font, size) > w && part.chars().count() > 1 {
                    let last = part.pop().unwrap();
                    lines.push(std::mem::take(&mut part));
                    part.push(last);
                }
            }
            cur = part;
        }
        lines.push(cur);
    }
    lines
}

fn escape(codes: &[u8]) -> String {
    let mut s = String::with_capacity(codes.len() + 2);
    s.push('(');
    for &b in codes {
        match b {
            b'(' | b')' | b'\\' => {
                s.push('\\');
                s.push(b as char);
            }
            32..=126 => s.push(b as char),
            _ => {
                let _ = write!(s, "\\{b:03o}");
            }
        }
    }
    s.push(')');
    s
}

fn rgb(c: Rgb) -> String {
    format!("{:.3} {:.3} {:.3}", c.0 as f64 / 255.0, c.1 as f64 / 255.0, c.2 as f64 / 255.0)
}

/// One page; drawing coordinates have their origin at the top left with y
/// pointing down, in points.
#[derive(Default)]
pub struct Page {
    ops: String,
    /// Glyphs used per face, with a character of each (for ToUnicode).
    used: BTreeMap<Face, BTreeMap<u16, char>>,
}

impl Page {
    fn y(&self, y: f64) -> f64 {
        PAGE_H - y
    }

    /// Text in a font.
    #[allow(clippy::too_many_arguments)]
    pub fn text_font(&mut self, x: f64, y: f64, s: &str, font: Font, size: f64, anchor: Anchor, rotate: bool, color: Rgb) {
        if s.is_empty() {
            return;
        }
        let f = crate::font::font(font.face());
        let used = self.used.entry(font.face()).or_default();
        let mut hex = String::with_capacity(4 * s.len() + 2);
        hex.push('<');
        let mut units = 0.0;
        for c in clean(s) {
            let g = f.glyph(c);
            used.entry(g).or_insert(c);
            units += f.advance(g) as f64;
            let _ = write!(hex, "{g:04X}");
        }
        hex.push('>');
        let w = units * size / f.units_per_em as f64;
        let shift = match anchor {
            Anchor::Start => 0.0,
            Anchor::Middle => w / 2.0,
            Anchor::End => w,
        };
        let yy = self.y(y);
        let _ = write!(self.ops, "BT {} rg {} {size:.2} Tf ", rgb(color), font.res());
        if rotate {
            let _ = write!(self.ops, "0 1 -1 0 {:.2} {:.2} Tm ", x, yy - shift);
        } else {
            let _ = write!(self.ops, "1 0 0 1 {:.2} {:.2} Tm ", x - shift, yy);
        }
        let _ = writeln!(self.ops, "{hex} Tj ET");
    }

    pub fn fill_rect(&mut self, x: f64, y: f64, w: f64, h: f64, c: Rgb) {
        let _ = writeln!(self.ops, "{} rg {:.2} {:.2} {:.2} {:.2} re f", rgb(c), x, self.y(y + h), w, h);
    }

    pub fn hline(&mut self, x0: f64, x1: f64, y: f64, c: Rgb, width: f64) {
        let yy = self.y(y);
        let _ = writeln!(self.ops, "{} RG {width:.2} w [] 0 d {x0:.2} {yy:.2} m {x1:.2} {yy:.2} l S", rgb(c));
    }

    fn path(&mut self, pts: &[(f64, f64)]) {
        for (i, (x, y)) in pts.iter().enumerate() {
            let _ = write!(self.ops, "{:.2} {:.2} {} ", x, self.y(*y), if i == 0 { "m" } else { "l" });
        }
    }
}

impl Canvas for Page {
    fn line(&mut self, pts: &[(f64, f64)], color: Rgb, width: f64, dashed: bool) {
        if pts.len() < 2 {
            return;
        }
        let _ = write!(self.ops, "{} RG {:.2} w {} 0 d ", rgb(color), width * 0.75, if dashed { "[3.5 3]" } else { "[]" });
        self.path(pts);
        self.ops.push_str("S\n");
    }
    fn polygon(&mut self, pts: &[(f64, f64)], fill: Rgb, opacity: f64, stroke: Option<(Rgb, f64)>) {
        if pts.len() < 3 {
            return;
        }
        self.ops.push_str("q ");
        if opacity < 1.0 {
            self.ops.push_str("/GS1 gs ");
        }
        let _ = write!(self.ops, "{} rg ", rgb(fill));
        if let Some((c, w)) = stroke {
            let _ = write!(self.ops, "{} RG {:.2} w [] 0 d ", rgb(c), w * 0.75);
        }
        self.path(pts);
        self.ops.push_str(if stroke.is_some() { "h B Q\n" } else { "h f Q\n" });
    }
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, fill: Option<Rgb>, stroke: Option<Rgb>) {
        let r = format!("{:.2} {:.2} {:.2} {:.2} re", x, self.y(y + h), w, h);
        match (fill, stroke) {
            (Some(f), Some(s)) => {
                let _ = writeln!(self.ops, "{} rg {} RG 0.75 w [] 0 d {r} B", rgb(f), rgb(s));
            }
            (Some(f), None) => {
                let _ = writeln!(self.ops, "{} rg {r} f", rgb(f));
            }
            (None, Some(s)) => {
                let _ = writeln!(self.ops, "{} RG 0.75 w [] 0 d {r} S", rgb(s));
            }
            (None, None) => {}
        }
    }
    fn circle(&mut self, cx: f64, cy: f64, r: f64, fill: Rgb) {
        let (x, y) = (cx, self.y(cy));
        let k = 0.5523 * r;
        let _ = writeln!(
            self.ops,
            "{} rg {:.2} {:.2} m {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c f",
            rgb(fill),
            x + r,
            y,
            x + r,
            y + k,
            x + k,
            y + r,
            x,
            y + r,
            x - k,
            y + r,
            x - r,
            y + k,
            x - r,
            y,
            x - r,
            y - k,
            x - k,
            y - r,
            x,
            y - r,
            x + k,
            y - r,
            x + r,
            y - k,
            x + r,
            y
        );
    }
    fn text(&mut self, x: f64, y: f64, s: &str, size: f64, anchor: Anchor, bold: bool, rotate: bool, color: Rgb) {
        self.text_font(x, y, s, if bold { Font::Bold } else { Font::Regular }, size, anchor, rotate, color);
    }
    fn clip(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let _ = writeln!(self.ops, "q {:.2} {:.2} {:.2} {:.2} re W n", x, self.y(y + h), w, h);
    }
    fn unclip(&mut self) {
        self.ops.push_str("Q\n");
    }
}

/// Canvas that draws on a page scaled by `scale` about the origin of the
/// page, so that plots laid out in pixels fit a box in points.
pub struct Scaled<'a> {
    pub page: &'a mut Page,
    pub ox: f64,
    pub oy: f64,
    pub scale: f64,
}

impl Scaled<'_> {
    fn p(&self, x: f64, y: f64) -> (f64, f64) {
        (self.ox + x * self.scale, self.oy + y * self.scale)
    }
    fn ps(&self, pts: &[(f64, f64)]) -> Vec<(f64, f64)> {
        pts.iter().map(|(x, y)| self.p(*x, *y)).collect()
    }
}

impl Canvas for Scaled<'_> {
    fn line(&mut self, pts: &[(f64, f64)], color: Rgb, width: f64, dashed: bool) {
        let q = self.ps(pts);
        self.page.line(&q, color, width * self.scale, dashed);
    }
    fn polygon(&mut self, pts: &[(f64, f64)], fill: Rgb, opacity: f64, stroke: Option<(Rgb, f64)>) {
        let q = self.ps(pts);
        self.page.polygon(&q, fill, opacity, stroke.map(|(c, w)| (c, w * self.scale)));
    }
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, fill: Option<Rgb>, stroke: Option<Rgb>) {
        let (a, b) = self.p(x, y);
        self.page.rect(a, b, w * self.scale, h * self.scale, fill, stroke);
    }
    fn circle(&mut self, cx: f64, cy: f64, r: f64, fill: Rgb) {
        let (a, b) = self.p(cx, cy);
        self.page.circle(a, b, r * self.scale, fill);
    }
    fn text(&mut self, x: f64, y: f64, s: &str, size: f64, anchor: Anchor, bold: bool, rotate: bool, color: Rgb) {
        let (a, b) = self.p(x, y);
        self.page.text(a, b, s, size * self.scale, anchor, bold, rotate, color);
    }
    fn clip(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let (a, b) = self.p(x, y);
        self.page.clip(a, b, w * self.scale, h * self.scale);
    }
    fn unclip(&mut self) {
        self.page.unclip();
    }
}

/// Objects of an embedded font: Type0 font, CID font, descriptor, font
/// file and ToUnicode map; returns the Type0 font's object number.
fn embed_font(objs: &mut Vec<Vec<u8>>, face: Face, glyphs: &BTreeMap<u16, char>) -> usize {
    let f = font(face);
    let scale = 1000.0 / f.units_per_em as f64;
    let sc = |v: i16| (v as f64 * scale).round() as i64;
    let keep: BTreeSet<u16> = glyphs.keys().copied().collect();
    let file = miniz_oxide::deflate::compress_to_vec_zlib(&f.subset(&keep), 9);
    let base = objs.len() + 1;
    // A subset's name carries a tag of six capital letters.
    let tag: String = {
        let mut h: u32 = 2166136261;
        for g in &keep {
            h = (h ^ *g as u32).wrapping_mul(16777619);
        }
        (0..6).map(|i| (b'A' + ((h >> (i * 5)) % 26) as u8) as char).collect()
    };
    let name = format!("{tag}+{}", face.ps_name());
    let widths: Vec<String> = keep.iter().map(|&g| format!("{g} [{}]", (f.advance(g) as f64 * scale).round() as i64)).collect();
    let mut cmap = String::from("/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def /CMapName /Adobe-Identity-UCS def /CMapType 2 def 1 begincodespacerange <0000> <FFFF> endcodespacerange\n");
    let pairs: Vec<(u16, char)> = glyphs.iter().map(|(g, c)| (*g, *c)).filter(|(g, _)| *g != 0).collect();
    for chunk in pairs.chunks(100) {
        let _ = writeln!(cmap, "{} beginbfchar", chunk.len());
        for (g, c) in chunk {
            let mut u = [0u16; 2];
            let hex: String = c.encode_utf16(&mut u).iter().map(|x| format!("{x:04X}")).collect();
            let _ = writeln!(cmap, "<{g:04X}> <{hex}>");
        }
        cmap.push_str("endbfchar\n");
    }
    cmap.push_str("endcmap CMapName currentdict /CMap defineresource pop end end");
    let cmap_z = miniz_oxide::deflate::compress_to_vec_zlib(cmap.as_bytes(), 9);
    let flags = if face == Face::Mono { 1 | 32 } else { 32 };
    let stem = if face == Face::Bold { 140 } else { 80 };
    objs.push(format!("<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H /DescendantFonts [{} 0 R] /ToUnicode {} 0 R >>", base + 1, base + 4).into_bytes());
    objs.push(
        format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {} 0 R /DW {} /W [{}] /CIDToGIDMap /Identity >>",
            base + 2,
            (f.advance(0) as f64 * scale).round() as i64,
            widths.join(" ")
        )
        .into_bytes(),
    );
    objs.push(
        format!(
            "<< /Type /FontDescriptor /FontName /{name} /Flags {flags} /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV {stem} /FontFile2 {} 0 R >>",
            sc(f.bbox[0]),
            sc(f.bbox[1]),
            sc(f.bbox[2]),
            sc(f.bbox[3]),
            sc(f.ascent),
            sc(f.descent),
            sc(f.ascent),
            base + 3
        )
        .into_bytes(),
    );
    let mut o = format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", file.len()).into_bytes();
    o.extend_from_slice(&file);
    o.extend_from_slice(b"\nendstream");
    objs.push(o);
    let mut o = format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", cmap_z.len()).into_bytes();
    o.extend_from_slice(&cmap_z);
    o.extend_from_slice(b"\nendstream");
    objs.push(o);
    base
}

/// The PDF file of the pages.
pub fn document(pages: &[Page], title: &str) -> Vec<u8> {
    let mut objs: Vec<Vec<u8>> = Vec::new();
    let n = pages.len();
    // 1 catalog, 2 page tree, 3 graphics state, 4 info, then a page and its
    // content stream per page, then the fonts.
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 5 + 2 * i)).collect();
    objs.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objs.push(format!("<< /Type /Pages /Count {n} /Kids [{}] >>", kids.join(" ")).into_bytes());
    objs.push(b"<< /Type /ExtGState /ca 0.18 >>".to_vec());
    let mut utf16 = vec![0xFEFFu16];
    utf16.extend(title.encode_utf16());
    let t: Vec<u8> = utf16.iter().flat_map(|u| u.to_be_bytes()).collect();
    objs.push(format!("<< /Title {} /Producer (sdoe) >>", escape(&t)).into_bytes());
    let mut used: BTreeMap<Face, BTreeMap<u16, char>> = BTreeMap::new();
    for p in pages {
        for (face, gl) in &p.used {
            let u = used.entry(*face).or_default();
            for (g, c) in gl {
                u.entry(*g).or_insert(*c);
            }
        }
    }
    let first_font = 5 + 2 * n;
    // Font objects follow the pages; their numbers are known in advance.
    let mut font_refs = String::new();
    let mut next = first_font;
    for face in Face::ALL {
        if used.contains_key(&face) {
            let res = match face {
                Face::Regular => "/F1",
                Face::Bold => "/F2",
                Face::Mono => "/F3",
            };
            let _ = write!(font_refs, "{res} {next} 0 R ");
            next += 5;
        }
    }
    for (i, p) in pages.iter().enumerate() {
        objs.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] /Resources << /Font << {font_refs}>> /ExtGState << /GS1 3 0 R >> >> /Contents {} 0 R >>",
                6 + 2 * i
            )
            .into_bytes(),
        );
        let data = miniz_oxide::deflate::compress_to_vec_zlib(p.ops.as_bytes(), 6);
        let mut o = format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", data.len()).into_bytes();
        o.extend_from_slice(&data);
        o.extend_from_slice(b"\nendstream");
        objs.push(o);
    }
    for face in Face::ALL {
        if let Some(gl) = used.get(&face) {
            embed_font(&mut objs, face, gl);
        }
    }
    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::with_capacity(objs.len());
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let mut x = format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1);
    for off in offsets {
        let _ = write!(x, "{off:010} 00000 n \n");
    }
    let _ = write!(x, "trailer\n<< /Size {} /Root 1 0 R /Info 4 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1);
    out.extend_from_slice(x.as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths() {
        // Liberation Sans has Arial's widths: A and B are 1366/2048 em.
        assert!((width("AB", Font::Regular, 10.0) - 2.0 * 13660.0 / 2048.0).abs() < 1e-9);
        assert!((width("ab", Font::Mono, 10.0) - 2.0 * 12290.0 / 2048.0).abs() < 1e-9);
    }

    #[test]
    fn wrapping() {
        let w = width("aaa bbb", Font::Mono, 10.0);
        let l = wrap("aaa bbb ccc", Font::Mono, 10.0, w);
        assert_eq!(l, ["aaa bbb", "ccc"]);
        let l = wrap("abcdefghij", Font::Mono, 10.0, width("abcde", Font::Mono, 10.0));
        assert_eq!(l, ["abcde", "fghij"]);
    }
}
