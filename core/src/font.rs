//! The fonts of the exported documents (Liberation Sans Regular and Bold,
//! Liberation Mono; `fonts/`, compressed into the library by `build.rs`):
//! character widths, glyph outlines (for plot text drawn as paths) and
//! subsets for embedding in PDF and HTML files.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Face {
    Regular,
    Bold,
    Mono,
}

impl Face {
    pub const ALL: [Face; 3] = [Face::Regular, Face::Bold, Face::Mono];
    pub fn family(self) -> &'static str {
        match self {
            Face::Mono => "Liberation Mono",
            _ => "Liberation Sans",
        }
    }
    /// PostScript name.
    pub fn ps_name(self) -> &'static str {
        match self {
            Face::Regular => "LiberationSans",
            Face::Bold => "LiberationSans-Bold",
            Face::Mono => "LiberationMono",
        }
    }
}

pub struct Font {
    pub data: Vec<u8>,
    tables: BTreeMap<[u8; 4], (usize, usize)>,
    pub units_per_em: u16,
    cmap: BTreeMap<u32, u16>,
    advances: Vec<u16>,
    loca: Vec<usize>,
    pub ascent: i16,
    pub descent: i16,
    pub bbox: [i16; 4],
}

fn u16_at(d: &[u8], i: usize) -> u16 {
    u16::from_be_bytes([d[i], d[i + 1]])
}
fn i16_at(d: &[u8], i: usize) -> i16 {
    i16::from_be_bytes([d[i], d[i + 1]])
}
fn u32_at(d: &[u8], i: usize) -> u32 {
    u32::from_be_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]])
}

impl Font {
    pub fn parse(data: Vec<u8>) -> Font {
        let n = u16_at(&data, 4) as usize;
        let mut tables = BTreeMap::new();
        for k in 0..n {
            let r = 12 + 16 * k;
            let tag: [u8; 4] = data[r..r + 4].try_into().unwrap();
            tables.insert(tag, (u32_at(&data, r + 8) as usize, u32_at(&data, r + 12) as usize));
        }
        let t = |tag: &[u8; 4]| tables[tag];
        let (head, _) = t(b"head");
        let units_per_em = u16_at(&data, head + 18);
        let bbox = [i16_at(&data, head + 36), i16_at(&data, head + 38), i16_at(&data, head + 40), i16_at(&data, head + 42)];
        let long_loca = i16_at(&data, head + 50) == 1;
        let (hhea, _) = t(b"hhea");
        let ascent = i16_at(&data, hhea + 4);
        let descent = i16_at(&data, hhea + 6);
        let n_hmetrics = u16_at(&data, hhea + 34) as usize;
        let (maxp, _) = t(b"maxp");
        let n_glyphs = u16_at(&data, maxp + 4) as usize;
        let (hmtx, _) = t(b"hmtx");
        let advances: Vec<u16> = (0..n_glyphs).map(|g| u16_at(&data, hmtx + 4 * g.min(n_hmetrics - 1))).collect();
        let (loca_off, _) = t(b"loca");
        let loca: Vec<usize> = (0..=n_glyphs)
            .map(|g| if long_loca { u32_at(&data, loca_off + 4 * g) as usize } else { 2 * u16_at(&data, loca_off + 2 * g) as usize })
            .collect();
        // Unicode cmap: format 12 if present, else format 4.
        let (cmap_off, _) = t(b"cmap");
        let mut cmap = BTreeMap::new();
        let nsub = u16_at(&data, cmap_off + 2) as usize;
        let mut best: Option<(u16, usize)> = None;
        for k in 0..nsub {
            let r = cmap_off + 4 + 8 * k;
            let (pid, eid) = (u16_at(&data, r), u16_at(&data, r + 2));
            let off = cmap_off + u32_at(&data, r + 4) as usize;
            let fmt = u16_at(&data, off);
            if (pid == 3 && (eid == 1 || eid == 10)) || pid == 0 {
                if fmt == 12 || (fmt == 4 && best.is_none_or(|b| b.0 != 12)) {
                    best = Some((fmt, off));
                }
            }
        }
        if let Some((fmt, off)) = best {
            if fmt == 12 {
                let groups = u32_at(&data, off + 12) as usize;
                for g in 0..groups {
                    let r = off + 16 + 12 * g;
                    let (start, end, gid) = (u32_at(&data, r), u32_at(&data, r + 4), u32_at(&data, r + 8));
                    for c in start..=end {
                        cmap.insert(c, (gid + c - start) as u16);
                    }
                }
            } else {
                let segs = u16_at(&data, off + 6) as usize / 2;
                let ends = off + 14;
                let starts = ends + 2 * segs + 2;
                let deltas = starts + 2 * segs;
                let ranges = deltas + 2 * segs;
                for s in 0..segs {
                    let (end, start) = (u16_at(&data, ends + 2 * s), u16_at(&data, starts + 2 * s));
                    let delta = u16_at(&data, deltas + 2 * s);
                    let ro = u16_at(&data, ranges + 2 * s) as usize;
                    if start == 0xFFFF {
                        continue;
                    }
                    for c in start..=end {
                        let gid = if ro == 0 {
                            c.wrapping_add(delta)
                        } else {
                            let a = ranges + 2 * s + ro + 2 * (c - start) as usize;
                            let g = u16_at(&data, a);
                            if g == 0 { 0 } else { g.wrapping_add(delta) }
                        };
                        if gid != 0 {
                            cmap.insert(c as u32, gid);
                        }
                    }
                }
            }
        }
        Font { data, tables, units_per_em, cmap, advances, loca, ascent, descent, bbox }
    }

    pub fn glyph(&self, c: char) -> u16 {
        self.cmap.get(&(c as u32)).copied().unwrap_or(0)
    }

    /// Advance width of a glyph in font units.
    pub fn advance(&self, g: u16) -> u16 {
        self.advances.get(g as usize).copied().unwrap_or(0)
    }

    /// Width of a text in units of the font size.
    pub fn width(&self, s: &str) -> f64 {
        s.chars().map(|c| self.advance(self.glyph(c)) as f64).sum::<f64>() / self.units_per_em as f64
    }

    fn glyf(&self, g: u16) -> &[u8] {
        let (off, _) = self.tables[b"glyf"];
        let (a, b) = (self.loca[g as usize], self.loca[g as usize + 1]);
        &self.data[off + a..off + b]
    }

    /// Glyphs that a composite glyph uses.
    fn components(&self, g: u16) -> Vec<u16> {
        let d = self.glyf(g);
        if d.len() < 10 || i16_at(d, 0) >= 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut i = 10;
        loop {
            let flags = u16_at(d, i);
            out.push(u16_at(d, i + 2));
            i += 4 + if flags & 1 != 0 { 4 } else { 2 };
            i += if flags & 8 != 0 {
                2
            } else if flags & 0x40 != 0 {
                4
            } else if flags & 0x80 != 0 {
                8
            } else {
                0
            };
            if flags & 0x20 == 0 {
                break;
            }
        }
        out
    }

    /// Outline of a glyph: contours of (x, y, on-curve) points in font
    /// units, y up.
    pub fn outline(&self, g: u16) -> Vec<Vec<(f64, f64, bool)>> {
        self.outline_depth(g, 0)
    }

    fn outline_depth(&self, g: u16, depth: usize) -> Vec<Vec<(f64, f64, bool)>> {
        let d = self.glyf(g);
        if d.len() < 10 || depth > 8 {
            return Vec::new();
        }
        let nc = i16_at(d, 0);
        if nc < 0 {
            // Composite: components with offsets (scales are rare in
            // these fonts; simple scales are applied).
            let mut out = Vec::new();
            let mut i = 10;
            loop {
                let flags = u16_at(d, i);
                let gi = u16_at(d, i + 2);
                let (dx, dy) = if flags & 1 != 0 { (i16_at(d, i + 4) as f64, i16_at(d, i + 6) as f64) } else { (d[i + 4] as i8 as f64, d[i + 5] as i8 as f64) };
                i += 4 + if flags & 1 != 0 { 4 } else { 2 };
                let f2 = |v: i16| v as f64 / 16384.0;
                let (sx, sy) = if flags & 8 != 0 {
                    let s = f2(i16_at(d, i));
                    i += 2;
                    (s, s)
                } else if flags & 0x40 != 0 {
                    let r = (f2(i16_at(d, i)), f2(i16_at(d, i + 2)));
                    i += 4;
                    r
                } else if flags & 0x80 != 0 {
                    let r = (f2(i16_at(d, i)), f2(i16_at(d, i + 6)));
                    i += 8;
                    r
                } else {
                    (1.0, 1.0)
                };
                for c in self.outline_depth(gi, depth + 1) {
                    out.push(c.into_iter().map(|(x, y, on)| (x * sx + dx, y * sy + dy, on)).collect());
                }
                if flags & 0x20 == 0 {
                    break;
                }
            }
            return out;
        }
        let nc = nc as usize;
        let ends: Vec<usize> = (0..nc).map(|k| u16_at(d, 10 + 2 * k) as usize).collect();
        let npts = ends.last().map_or(0, |e| e + 1);
        let ilen = u16_at(d, 10 + 2 * nc) as usize;
        let mut i = 12 + 2 * nc + ilen;
        let mut flags = Vec::with_capacity(npts);
        while flags.len() < npts {
            let f = d[i];
            i += 1;
            flags.push(f);
            if f & 8 != 0 {
                let r = d[i];
                i += 1;
                for _ in 0..r {
                    flags.push(f);
                }
            }
        }
        let mut coord = |short: u8, same: u8| -> Vec<f64> {
            let mut v = Vec::with_capacity(npts);
            let mut cur = 0i32;
            for &f in &flags {
                if f & short != 0 {
                    let b = d[i] as i32;
                    i += 1;
                    cur += if f & same != 0 { b } else { -b };
                } else if f & same == 0 {
                    cur += i16_at(d, i) as i32;
                    i += 2;
                }
                v.push(cur as f64);
            }
            v
        };
        let xs = coord(2, 16);
        let ys = coord(4, 32);
        let mut out = Vec::new();
        let mut start = 0;
        for &e in &ends {
            out.push((start..=e).map(|k| (xs[k], ys[k], flags[k] & 1 != 0)).collect());
            start = e + 1;
        }
        out
    }

    /// The font with only the glyphs `keep` (and those they use, and glyph
    /// 0) drawn; glyph numbers stay the same. Tables that layout engines
    /// use (GSUB, GPOS, kern) are left out.
    pub fn subset(&self, keep: &BTreeSet<u16>) -> Vec<u8> {
        let mut all: BTreeSet<u16> = keep.clone();
        all.insert(0);
        let mut todo: Vec<u16> = all.iter().copied().collect();
        while let Some(g) = todo.pop() {
            for c in self.components(g) {
                if all.insert(c) {
                    todo.push(c);
                }
            }
        }
        let n = self.advances.len();
        let mut glyf = Vec::new();
        let mut loca = Vec::with_capacity(4 * (n + 1));
        for g in 0..n {
            loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
            if all.contains(&(g as u16)) {
                glyf.extend_from_slice(self.glyf(g as u16));
                while glyf.len() % 4 != 0 {
                    glyf.push(0);
                }
            }
        }
        loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        let mut tables: Vec<([u8; 4], Vec<u8>)> = Vec::new();
        for (tag, &(off, len)) in &self.tables {
            let body = match tag {
                b"glyf" => glyf.clone(),
                b"loca" => loca.clone(),
                b"head" => {
                    let mut h = self.data[off..off + len].to_vec();
                    h[8..12].copy_from_slice(&[0; 4]);
                    h[50..52].copy_from_slice(&1i16.to_be_bytes());
                    h
                }
                b"GSUB" | b"GPOS" | b"GDEF" | b"kern" | b"FFTM" => continue,
                // Glyph names left out: version 3 keeps the header only.
                b"post" => {
                    let mut h = self.data[off..off + 32.min(len)].to_vec();
                    h.resize(32, 0);
                    h[0..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
                    h
                }
                _ => self.data[off..off + len].to_vec(),
            };
            tables.push((*tag, body));
        }
        build_sfnt(&tables)
    }
}

fn checksum(d: &[u8]) -> u32 {
    let mut s = 0u32;
    for c in d.chunks(4) {
        let mut b = [0u8; 4];
        b[..c.len()].copy_from_slice(c);
        s = s.wrapping_add(u32::from_be_bytes(b));
    }
    s
}

fn build_sfnt(tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let n = tables.len();
    let mut es = 0;
    while (1 << (es + 1)) <= n {
        es += 1;
    }
    let mut out = Vec::new();
    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    out.extend_from_slice(&(n as u16).to_be_bytes());
    out.extend_from_slice(&((16u16) << es).to_be_bytes());
    out.extend_from_slice(&(es as u16).to_be_bytes());
    out.extend_from_slice(&((n as u16) * 16 - (16u16 << es)).to_be_bytes());
    let mut off = 12 + 16 * n;
    let mut dir = Vec::new();
    let mut body = Vec::new();
    let mut head_at = None;
    for (tag, data) in tables {
        dir.extend_from_slice(tag);
        dir.extend_from_slice(&checksum(data).to_be_bytes());
        dir.extend_from_slice(&(off as u32).to_be_bytes());
        dir.extend_from_slice(&(data.len() as u32).to_be_bytes());
        if tag == b"head" {
            head_at = Some(off);
        }
        body.extend_from_slice(data);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        off = 12 + 16 * n + body.len();
    }
    out.extend_from_slice(&dir);
    out.extend_from_slice(&body);
    if let Some(h) = head_at {
        let adj = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
        out[h + 8..h + 12].copy_from_slice(&adj.to_be_bytes());
    }
    out
}

fn load(z: &[u8]) -> Font {
    Font::parse(miniz_oxide::inflate::decompress_to_vec(z).expect("bundled font"))
}

/// A bundled font.
pub fn font(face: Face) -> &'static Font {
    static FONTS: OnceLock<[Font; 3]> = OnceLock::new();
    let f = FONTS.get_or_init(|| {
        [
            load(include_bytes!(concat!(env!("OUT_DIR"), "/LiberationSans-Regular.ttf.z"))),
            load(include_bytes!(concat!(env!("OUT_DIR"), "/LiberationSans-Bold.ttf.z"))),
            load(include_bytes!(concat!(env!("OUT_DIR"), "/LiberationMono-Regular.ttf.z"))),
        ]
    });
    match face {
        Face::Regular => &f[0],
        Face::Bold => &f[1],
        Face::Mono => &f[2],
    }
}

/// SVG path data of a text set at (x, y) (baseline) in `size` units, with
/// y pointing down; `rotate` turns it a quarter turn anticlockwise about
/// (x, y). Returns the path and the advance width.
pub fn text_path(face: Face, s: &str, x: f64, y: f64, size: f64, rotate: bool) -> (String, f64) {
    use std::fmt::Write;
    let f = font(face);
    let k = size / f.units_per_em as f64;
    let mut d = String::new();
    let mut pen = 0.0;
    let place = |px: f64, py: f64| -> (f64, f64) {
        // Glyph space: y up. Text space: (pen + px, -py) scaled, then the
        // rotation, then the origin.
        let (u, v) = (px * k, -py * k);
        if rotate { (x + v, y - u) } else { (x + u, y + v) }
    };
    for c in s.chars() {
        let g = f.glyph(c);
        for contour in f.outline(g) {
            if contour.is_empty() {
                continue;
            }
            // Quadratic B-splines: implied on-curve points between two
            // off-curve points.
            let pts: Vec<(f64, f64, bool)> = contour.iter().map(|&(a, b, on)| (a + pen, b, on)).collect();
            let n = pts.len();
            let start = pts.iter().position(|p| p.2);
            let (sx, sy) = match start {
                Some(i) => (pts[i].0, pts[i].1),
                None => ((pts[0].0 + pts[1 % n].0) / 2.0, (pts[0].1 + pts[1 % n].1) / 2.0),
            };
            let first = start.unwrap_or(0);
            let p0 = place(sx, sy);
            let _ = write!(d, "M{:.2} {:.2}", p0.0, p0.1);
            let mut ctrl: Option<(f64, f64)> = None;
            for step in 1..=n {
                let p = pts[(first + step) % n];
                if p.2 {
                    let q = place(p.0, p.1);
                    match ctrl.take() {
                        Some(c) => {
                            let c = place(c.0, c.1);
                            let _ = write!(d, "Q{:.2} {:.2} {:.2} {:.2}", c.0, c.1, q.0, q.1);
                        }
                        None => {
                            let _ = write!(d, "L{:.2} {:.2}", q.0, q.1);
                        }
                    }
                } else if let Some(c) = ctrl {
                    let mid = ((c.0 + p.0) / 2.0, (c.1 + p.1) / 2.0);
                    let (cc, mm) = (place(c.0, c.1), place(mid.0, mid.1));
                    let _ = write!(d, "Q{:.2} {:.2} {:.2} {:.2}", cc.0, cc.1, mm.0, mm.1);
                    ctrl = Some((p.0, p.1));
                } else {
                    ctrl = Some((p.0, p.1));
                }
            }
            if let Some(c) = ctrl {
                let (cc, q) = (place(c.0, c.1), p0);
                let _ = write!(d, "Q{:.2} {:.2} {:.2} {:.2}", cc.0, cc.1, q.0, q.1);
            }
            d.push('Z');
        }
        pen += f.advance(g) as f64;
    }
    (d, pen * k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_and_subsets() {
        let f = font(Face::Regular);
        assert_eq!(f.units_per_em, 2048);
        assert!(f.glyph('σ') != 0 && f.glyph('≤') != 0 && f.glyph('A') != 0);
        // Liberation Sans has the widths of Arial: "A" is 1366/2048 em.
        assert_eq!(f.advance(f.glyph('A')), 1366);
        assert!((font(Face::Mono).width("abc") - 3.0 * 1229.0 / 2048.0).abs() < 1e-12);
        let keep: BTreeSet<u16> = "Hé σ".chars().map(|c| f.glyph(c)).collect();
        let sub = Font::parse(f.subset(&keep));
        assert_eq!(sub.glyph('σ'), f.glyph('σ'));
        assert!(sub.data.len() < f.data.len() / 3);
        assert_eq!(sub.outline(sub.glyph('H')), f.outline(f.glyph('H')));
        assert!(sub.outline(sub.glyph('Q')).is_empty());
        // é is a composite of e and the accent, which come along.
        assert!(!sub.outline(sub.glyph('é')).is_empty());
        assert_eq!(checksum(&sub.data), 0xB1B0_AFBA);
    }

    #[test]
    fn text_paths() {
        let (d, w) = text_path(Face::Regular, "Ab", 10.0, 20.0, 12.0, false);
        assert!(d.starts_with('M') && d.matches('Z').count() >= 3);
        assert!((w - font(Face::Regular).width("Ab") * 12.0).abs() < 1e-9);
    }
}
