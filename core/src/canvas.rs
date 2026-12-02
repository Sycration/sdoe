//! Drawing of engine plots on a canvas: the same plot as SVG (HTML and
//! Word reports) or as PDF graphics. Coordinates are in output units (pixels
//! or points) with y pointing down.

use crate::plot::Plot;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

pub trait Canvas {
    fn line(&mut self, pts: &[(f64, f64)], color: Rgb, width: f64, dashed: bool);
    fn polygon(&mut self, pts: &[(f64, f64)], fill: Rgb, opacity: f64, stroke: Option<(Rgb, f64)>);
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, fill: Option<Rgb>, stroke: Option<Rgb>);
    fn circle(&mut self, cx: f64, cy: f64, r: f64, fill: Rgb);
    /// Text with its baseline at y; `rotate` turns it a quarter turn
    /// anticlockwise about (x, y).
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, x: f64, y: f64, s: &str, size: f64, anchor: Anchor, bold: bool, rotate: bool, color: Rgb);
    fn clip(&mut self, x: f64, y: f64, w: f64, h: f64);
    fn unclip(&mut self);
}

const PALETTE: [Rgb; 6] = [Rgb(0x2f, 0x6f, 0xb2), Rgb(0xd0, 0x78, 0x2a), Rgb(0x3c, 0x9a, 0x5f), Rgb(0x9b, 0x59, 0xb6), Rgb(0xc0, 0x39, 0x2b), Rgb(0x7f, 0x8c, 0x8d)];
pub const TEXT: Rgb = Rgb(0x22, 0x22, 0x22);
const FRAME: Rgb = Rgb(0x88, 0x88, 0x88);

pub fn color(c: i32) -> Rgb {
    match c {
        -1 => Rgb(0x99, 0x99, 0x99),
        -2 => Rgb(0x55, 0x55, 0x55),
        -3 => Rgb(0xc0, 0x39, 0x2b),
        n => PALETTE[(n.max(0) as usize) % PALETTE.len()],
    }
}

fn ramp(t: f64, stops: &[(f64, (i32, i32, i32))]) -> Rgb {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    for w in stops.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let u = (t - t0) / (t1 - t0);
            let l = |a: i32, b: i32| (a as f64 + u * (b - a) as f64).round() as u8;
            return Rgb(l(c0.0, c1.0), l(c0.1, c1.1), l(c0.2, c1.2));
        }
    }
    let c = stops[stops.len() - 1].1;
    Rgb(c.0 as u8, c.1 as u8, c.2 as u8)
}

/// Sequential blue-to-orange ramp.
pub fn heat(t: f64) -> Rgb {
    ramp(t, &[(0.0, (49, 54, 149)), (0.35, (69, 117, 180)), (0.6, (116, 173, 209)), (0.8, (254, 224, 144)), (1.0, (244, 109, 67))])
}

/// Diverging blue, white, red ramp.
pub fn diverge(t: f64) -> Rgb {
    ramp(t, &[(0.0, (33, 102, 172)), (0.25, (146, 197, 222)), (0.5, (247, 247, 247)), (0.75, (244, 165, 130)), (1.0, (178, 24, 43))])
}

/// Draws a plot in the box (ox, oy, w, h).
pub fn draw(c: &mut dyn Canvas, p: &Plot, ox: f64, oy: f64, w: f64, h: f64) {
    let (ml, mr, mt, mb) = if p.kind == "3d" { (10.0, 10.0, 24.0, 10.0) } else { (64.0, 16.0, 28.0, 46.0) };
    let mr = if p.kind == "matrix" { 16.0 } else { mr };
    let ml = if p.kind == "matrix" {
        // Room for the row labels.
        let longest = p.y.ticks.iter().map(|t| t.label.chars().count()).max().unwrap_or(0) as f64;
        (longest * 5.6 + 12.0).clamp(40.0, w * 0.35)
    } else {
        ml
    };
    let (l, t) = (ox + ml, oy + mt);
    let pw = w - ml - mr;
    let ph = h - mt - mb;
    let (x0, x1, y0, y1) = (p.x.min, p.x.max, p.y.min, p.y.max);
    let sx = |x: f64| l + (x - x0) / (x1 - x0) * pw;
    let sy = |y: f64| t + ph - (y - y0) / (y1 - y0) * ph;
    if !p.title.is_empty() {
        c.text(ox + w / 2.0, oy + 16.0, &p.title, 12.0, Anchor::Middle, true, false, TEXT);
    }
    c.clip(l, t, pw, ph);
    if let Some(hm) = &p.heatmap {
        let span = (hm.vmax - hm.vmin).max(1e-300);
        let fill = |v: f64| if hm.diverging { diverge((v - hm.vmin) / span) } else { heat((v - hm.vmin) / span) };
        if p.kind == "matrix" {
            for j in 0..hm.ny {
                for i in 0..hm.nx {
                    let v = hm.values[j * hm.nx + i];
                    if v.is_finite() {
                        let (xa, xb, ya, yb) = (sx(i as f64 - 0.5), sx(i as f64 + 0.5), sy(j as f64 - 0.5), sy(j as f64 + 0.5));
                        c.rect(xa.min(xb), ya.min(yb), (xb - xa).abs() + 0.5, (yb - ya).abs() + 0.5, Some(fill(v)), None);
                    }
                }
            }
        } else {
            // Cells are centred on the grid nodes and clipped to the plot area.
            let (dx, dy) = (
                if hm.nx > 1 { (hm.x1 - hm.x0) / (hm.nx - 1) as f64 } else { x1 - x0 },
                if hm.ny > 1 { (hm.y1 - hm.y0) / (hm.ny - 1) as f64 } else { y1 - y0 },
            );
            let (cw, ch) = ((dx / (x1 - x0)).abs() * pw, (dy / (y1 - y0)).abs() * ph);
            for j in 0..hm.ny {
                for i in 0..hm.nx {
                    let v = hm.values[j * hm.nx + i];
                    if !v.is_finite() {
                        continue;
                    }
                    let cx = if hm.nx > 1 { sx(hm.x0 + i as f64 * dx) } else { l + pw / 2.0 };
                    let cy = if hm.ny > 1 { sy(hm.y0 + j as f64 * dy) } else { t + ph / 2.0 };
                    let (a, b) = ((cx - cw / 2.0).max(l), (cx + cw / 2.0).min(l + pw));
                    let (tt, bt) = ((cy - ch / 2.0).max(t), (cy + ch / 2.0).min(t + ph));
                    c.rect(a, tt, b - a + 0.5, bt - tt + 0.5, Some(fill(v)), None);
                }
            }
        }
    }
    let vr = p.value_range.unwrap_or((0.0, 1.0));
    let ok = |x: f64, y: f64| x.is_finite() && y.is_finite();
    for se in &p.series {
        let col = color(se.color);
        match se.kind {
            "points" => {
                for (x, y) in se.x.iter().zip(&se.y) {
                    if ok(*x, *y) {
                        c.circle(sx(*x), sy(*y), 3.2, col);
                    }
                }
            }
            "line" | "linepoints" => {
                // A non-finite point breaks the line.
                let mut run: Vec<(f64, f64)> = Vec::new();
                for (x, y) in se.x.iter().zip(&se.y).chain(std::iter::once((&f64::NAN, &f64::NAN))) {
                    if ok(*x, *y) {
                        run.push((sx(*x), sy(*y)));
                    } else {
                        if run.len() > 1 {
                            c.line(&run, col, 1.8, se.dashed);
                        }
                        run.clear();
                    }
                }
                if se.kind == "linepoints" {
                    for (x, y) in se.x.iter().zip(&se.y) {
                        if ok(*x, *y) {
                            c.circle(sx(*x), sy(*y), 3.0, col);
                        }
                    }
                }
            }
            "band" => {
                // Each run of complete points forms one polygon.
                let n = se.x.len().min(se.y.len()).min(se.y2.len());
                let mut start = 0;
                for i in 0..=n {
                    if i < n && ok(se.x[i], se.y[i]) && se.y2[i].is_finite() {
                        continue;
                    }
                    if i - start >= 2 {
                        let mut pts: Vec<(f64, f64)> = (start..i).map(|k| (sx(se.x[k]), sy(se.y[k]))).collect();
                        pts.extend((start..i).rev().map(|k| (sx(se.x[k]), sy(se.y2[k]))));
                        c.polygon(&pts, col, 0.18, None);
                    }
                    start = i + 1;
                }
            }
            "errorbars" => {
                for ((x, lo), hi) in se.x.iter().zip(&se.y).zip(&se.y2) {
                    if ok(*x, *lo) && hi.is_finite() {
                        c.line(&[(sx(*x), sy(*lo)), (sx(*x), sy(*hi))], col, 1.0, false);
                    }
                }
            }
            "bars" | "histogram" => {
                let step = if se.x.len() > 1 { (sx(se.x[1]) - sx(se.x[0])).abs() } else { pw / se.x.len().max(1) as f64 };
                let bw = if se.kind == "histogram" { (step - 1.0).max(1.0) } else { (step * 0.7).clamp(2.0, 28.0) };
                let base = sy(y0.max(0.0f64.min(y1)));
                for (x, y) in se.x.iter().zip(&se.y) {
                    if ok(*x, *y) {
                        let yy = sy(*y);
                        c.rect(sx(*x) - bw / 2.0, yy.min(base), bw, (base - yy).abs(), Some(col), None);
                    }
                }
            }
            "hbars" => {
                let bh = (ph / se.y.len().max(1) as f64 * 0.65).min(22.0);
                for (k, (x, y)) in se.x.iter().zip(&se.y).enumerate() {
                    let cc = if se.values.get(k).copied().unwrap_or(1.0) < 0.0 { color(1) } else { col };
                    let (a, b) = (sx(0.0), sx(*x));
                    c.rect(a.min(b), sy(*y) - bh / 2.0, (b - a).abs(), bh, Some(cc), None);
                }
            }
            "hline" => {
                for y in se.y.iter().filter(|y| y.is_finite()) {
                    c.line(&[(l, sy(*y)), (l + pw, sy(*y))], col, 1.2, se.dashed);
                }
            }
            "vline" => {
                for x in se.x.iter().filter(|x| x.is_finite()) {
                    c.line(&[(sx(*x), t), (sx(*x), t + ph)], col, 1.2, se.dashed);
                }
            }
            "segments" => {
                for k in (0..se.x.len().saturating_sub(1)).step_by(2) {
                    if ok(se.x[k], se.y[k]) && ok(se.x[k + 1], se.y[k + 1]) {
                        c.line(&[(sx(se.x[k]), sy(se.y[k])), (sx(se.x[k + 1]), sy(se.y[k + 1]))], col, 1.1, se.dashed);
                    }
                }
            }
            "labels" => {
                let centred = p.kind == "matrix";
                for ((x, y), lb) in se.x.iter().zip(&se.y).zip(&se.labels) {
                    if !ok(*x, *y) {
                        continue;
                    }
                    if centred {
                        c.text(sx(*x), sy(*y) + 3.5, lb, 9.0, Anchor::Middle, false, false, TEXT);
                    } else {
                        c.text(sx(*x) + 4.0, sy(*y) - 4.0, lb, 10.0, Anchor::Start, false, false, col);
                    }
                }
            }
            "polygons" => {
                let span = (vr.1 - vr.0).max(1e-300);
                for (k, v) in se.values.iter().enumerate() {
                    if 4 * k + 3 >= se.x.len() || !v.is_finite() {
                        continue;
                    }
                    let pts: Vec<(f64, f64)> = (0..4).map(|j| (sx(se.x[4 * k + j]), sy(se.y[4 * k + j]))).collect();
                    c.polygon(&pts, heat((v - vr.0) / span), 1.0, Some((Rgb(0x33, 0x33, 0x33), 0.3)));
                }
            }
            _ => {}
        }
    }
    c.unclip();
    if !p.x.hidden {
        c.rect(l, t, pw, ph, None, Some(FRAME));
        for tk in &p.x.ticks {
            let x = sx(tk.v);
            if x < l - 0.5 || x > l + pw + 0.5 {
                continue;
            }
            c.line(&[(x, t + ph), (x, t + ph + 4.0)], FRAME, 1.0, false);
            c.text(x, t + ph + 16.0, &tk.label, 10.0, Anchor::Middle, false, false, TEXT);
        }
        for tk in &p.y.ticks {
            let y = sy(tk.v);
            if y < t - 0.5 || y > t + ph + 0.5 {
                continue;
            }
            c.line(&[(l - 4.0, y), (l, y)], FRAME, 1.0, false);
            c.text(l - 6.0, y + 4.0, &tk.label, 10.0, Anchor::End, false, false, TEXT);
        }
        if !p.x_label.is_empty() {
            c.text(l + pw / 2.0, oy + h - 8.0, &p.x_label, 10.0, Anchor::Middle, false, false, TEXT);
        }
        if !p.y_label.is_empty() {
            c.text(ox + 14.0, t + ph / 2.0, &p.y_label, 10.0, Anchor::Middle, false, true, TEXT);
        }
    }
    // Legend of the named series.
    if p.legend {
        let named: Vec<_> = p.series.iter().filter(|s| !s.name.is_empty() && s.kind != "labels" && s.kind != "segments").collect();
        let mut y = t + 12.0;
        for s in named {
            let col = color(s.color);
            if s.kind == "points" {
                c.circle(l + pw - 90.0, y - 3.5, 3.2, col);
            } else {
                c.line(&[(l + pw - 98.0, y - 3.5), (l + pw - 82.0, y - 3.5)], col, 1.8, s.dashed);
            }
            c.text(l + pw - 76.0, y, &s.name, 9.0, Anchor::Start, false, false, TEXT);
            y += 13.0;
        }
    }
}

/// SVG output.
pub struct Svg {
    pub out: String,
    /// Prefix of the clip path ids, unique among the SVGs of one document.
    prefix: String,
    clip_id: usize,
    /// Text as glyph outlines of the bundled fonts (a picture that needs
    /// no fonts), else text elements in those fonts.
    outlines: bool,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn pts_text(pts: &[(f64, f64)]) -> String {
    pts.iter().map(|(x, y)| format!("{x:.1},{y:.1}")).collect::<Vec<_>>().join(" ")
}

impl Canvas for Svg {
    fn line(&mut self, pts: &[(f64, f64)], color: Rgb, width: f64, dashed: bool) {
        let dash = if dashed { " stroke-dasharray=\"5,4\"" } else { "" };
        self.out.push_str(&format!("<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{width}\"{dash}/>", pts_text(pts), color.hex()));
    }
    fn polygon(&mut self, pts: &[(f64, f64)], fill: Rgb, opacity: f64, stroke: Option<(Rgb, f64)>) {
        let st = match stroke {
            Some((c, w)) => format!(" stroke=\"{}\" stroke-width=\"{w}\"", c.hex()),
            None => " stroke=\"none\"".into(),
        };
        let op = if opacity < 1.0 { format!(" fill-opacity=\"{opacity}\"") } else { String::new() };
        self.out.push_str(&format!("<polygon points=\"{}\" fill=\"{}\"{op}{st}/>", pts_text(pts), fill.hex()));
    }
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, fill: Option<Rgb>, stroke: Option<Rgb>) {
        let f = fill.map_or("none".to_string(), |c| c.hex());
        let s = stroke.map_or(String::new(), |c| format!(" stroke=\"{}\"", c.hex()));
        self.out.push_str(&format!("<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" fill=\"{f}\"{s}/>"));
    }
    fn circle(&mut self, cx: f64, cy: f64, r: f64, fill: Rgb) {
        self.out.push_str(&format!("<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{r}\" fill=\"{}\"/>", fill.hex()));
    }
    fn text(&mut self, x: f64, y: f64, s: &str, size: f64, anchor: Anchor, bold: bool, rotate: bool, color: Rgb) {
        if self.outlines {
            let face = if bold { crate::font::Face::Bold } else { crate::font::Face::Regular };
            let w = crate::font::font(face).width(s) * size;
            let shift = match anchor {
                Anchor::Start => 0.0,
                Anchor::Middle => w / 2.0,
                Anchor::End => w,
            };
            let (x0, y0) = if rotate { (x, y + shift) } else { (x - shift, y) };
            let (d, _) = crate::font::text_path(face, s, x0, y0, size, rotate);
            if !d.is_empty() {
                self.out.push_str(&format!("<path d=\"{d}\" fill=\"{}\"/>", color.hex()));
            }
            return;
        }
        let a = match anchor {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
            Anchor::End => "end",
        };
        let b = if bold { " font-weight=\"bold\"" } else { "" };
        let r = if rotate { format!(" transform=\"rotate(-90 {x:.1} {y:.1})\"") } else { String::new() };
        self.out.push_str(&format!("<text x=\"{x:.1}\" y=\"{y:.1}\" text-anchor=\"{a}\" font-size=\"{size}\" fill=\"{}\"{b}{r}>{}</text>", color.hex(), esc(s)));
    }
    fn clip(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.clip_id += 1;
        let id = format!("{}c{}", self.prefix, self.clip_id);
        self.out.push_str(&format!("<clipPath id=\"{id}\"><rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" fill=\"none\"/></clipPath><g clip-path=\"url(#{id})\">"));
    }
    fn unclip(&mut self) {
        self.out.push_str("</g>");
    }
}

/// A plot as an SVG document of w × h pixels.
pub fn svg(p: &Plot, w: f64, h: f64) -> String {
    svg_with_id(p, w, h, "p", false)
}

/// A plot as SVG whose ids start with `prefix` (for several SVGs in one
/// HTML page); with `outlines` the text is drawn as glyph outlines.
pub fn svg_with_id(p: &Plot, w: f64, h: f64, prefix: &str, outlines: bool) -> String {
    let mut c = Svg { prefix: prefix.to_string(), clip_id: 0, outlines, out: format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" font-family=\"Liberation Sans\" font-size=\"11\">") };
    draw(&mut c, p, 0.0, 0.0, w, h);
    c.out.push_str("</svg>");
    c.out
}
