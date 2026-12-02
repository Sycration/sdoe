//! Reads the cells of an Excel workbook (.xlsx, Office Open XML) as text:
//! the zip container, shared strings, number formats (dates become
//! `YYYY-MM-DD` text) and the cells of one worksheet. Formulas give their
//! saved results.

use std::collections::HashMap;

/// Decodes base64 text (standard alphabet; padding and whitespace optional).
pub fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0;
    for ch in text.bytes() {
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return Err("the data is not base64 text".into()),
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

/// Base64 text of bytes (standard alphabet with padding).
pub fn base64_encode(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            s.push(if k <= c.len() { A[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

pub fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
}

/// Text of a file's bytes: UTF-8 (with or without a byte order mark),
/// UTF-16 with a byte order mark, else Latin-1.
pub fn decode_text(bytes: &[u8]) -> String {
    if let Some(b) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(b).into_owned();
    }
    let utf16 = |b: &[u8], le: bool| {
        let units: Vec<u16> = b.chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(b) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(b, true);
    }
    if let Some(b) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(b, false);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

// ---------------------------------------------------------------------------
// Zip container
// ---------------------------------------------------------------------------

const LIMIT: usize = 256 << 20;

fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}

/// The members of a zip archive by name (contents read on demand).
struct Zip<'a> {
    bytes: &'a [u8],
    /// name -> (method, compressed size, uncompressed size, local header offset)
    entries: HashMap<String, (usize, usize, usize, usize)>,
}

impl<'a> Zip<'a> {
    fn open(bytes: &'a [u8]) -> Result<Zip<'a>, String> {
        let bad = || "the file is not a valid xlsx workbook (damaged zip archive)".to_string();
        let start = bytes.len().saturating_sub(22 + 65535);
        let eocd = (start..bytes.len().saturating_sub(21)).rev().find(|&i| bytes[i..i + 4] == [0x50, 0x4b, 0x05, 0x06]).ok_or_else(bad)?;
        let count = u16_at(bytes, eocd + 10).ok_or_else(bad)?;
        let mut pos = u32_at(bytes, eocd + 16).ok_or_else(bad)?;
        let mut entries = HashMap::new();
        for _ in 0..count {
            if u32_at(bytes, pos) != Some(0x02014b50) {
                return Err(bad());
            }
            let method = u16_at(bytes, pos + 10).ok_or_else(bad)?;
            let csize = u32_at(bytes, pos + 20).ok_or_else(bad)?;
            let usize_ = u32_at(bytes, pos + 24).ok_or_else(bad)?;
            let nlen = u16_at(bytes, pos + 28).ok_or_else(bad)?;
            let elen = u16_at(bytes, pos + 30).ok_or_else(bad)?;
            let clen = u16_at(bytes, pos + 32).ok_or_else(bad)?;
            let off = u32_at(bytes, pos + 42).ok_or_else(bad)?;
            let name = String::from_utf8_lossy(bytes.get(pos + 46..pos + 46 + nlen).ok_or_else(bad)?).replace('\\', "/");
            entries.insert(name, (method, csize, usize_, off));
            pos += 46 + nlen + elen + clen;
        }
        Ok(Zip { bytes, entries })
    }

    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let key = self.entries.keys().find(|k| k.eq_ignore_ascii_case(name.trim_start_matches('/')));
        let Some(&(method, csize, usize_, off)) = key.and_then(|k| self.entries.get(k)) else { return Ok(None) };
        let bad = || format!("the workbook member {name} is damaged");
        if u32_at(self.bytes, off) != Some(0x04034b50) {
            return Err(bad());
        }
        let nlen = u16_at(self.bytes, off + 26).ok_or_else(bad)?;
        let elen = u16_at(self.bytes, off + 28).ok_or_else(bad)?;
        let data = self.bytes.get(off + 30 + nlen + elen..off + 30 + nlen + elen + csize).ok_or_else(bad)?;
        if usize_ > LIMIT {
            return Err(format!("the workbook member {name} is too large"));
        }
        match method {
            0 => Ok(Some(data.to_vec())),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, LIMIT).map(Some).map_err(|_| bad()),
            _ => Err(format!("the workbook member {name} uses an unsupported compression method")),
        }
    }

    fn text(&self, name: &str) -> Result<Option<String>, String> {
        Ok(self.read(name)?.map(|b| decode_text(&b)))
    }
}

// ---------------------------------------------------------------------------
// XML events
// ---------------------------------------------------------------------------

#[derive(Debug)]
enum Ev<'a> {
    /// Start tag (local name, attributes, self-closing).
    Start(&'a str, Vec<(&'a str, String)>, bool),
    End(&'a str),
    Text(String),
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(j) = rest.find(';') else { break };
        let ent = &rest[1..j];
        let ch = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            e if e.starts_with("#x") || e.starts_with("#X") => u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32),
            e if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[j + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn events(xml: &str) -> Vec<Ev<'_>> {
    let mut out = Vec::new();
    let mut rest = xml;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            out.push(Ev::Text(unescape(rest)));
            break;
        };
        if lt > 0 {
            out.push(Ev::Text(unescape(&rest[..lt])));
        }
        rest = &rest[lt..];
        if let Some(r) = rest.strip_prefix("<![CDATA[") {
            let end = r.find("]]>").unwrap_or(r.len());
            out.push(Ev::Text(r[..end].to_string()));
            rest = r.get(end + 3..).unwrap_or("");
            continue;
        }
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |e| &rest[e + 3..]);
            continue;
        }
        if rest.starts_with("<?") || rest.starts_with("<!") {
            rest = rest.find('>').map_or("", |e| &rest[e + 1..]);
            continue;
        }
        // The end of the tag, skipping '>' inside quoted attribute values.
        let b = rest.as_bytes();
        let mut i = 1;
        let mut quote = 0u8;
        while i < b.len() {
            let c = b[i];
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
            } else if c == b'"' || c == b'\'' {
                quote = c;
            } else if c == b'>' {
                break;
            }
            i += 1;
        }
        let tag = &rest[1..i.min(rest.len())];
        rest = rest.get(i + 1..).unwrap_or("");
        if let Some(name) = tag.strip_prefix('/') {
            out.push(Ev::End(local(name.trim())));
            continue;
        }
        let closed = tag.ends_with('/');
        let tag = tag.trim_end_matches('/');
        let name_end = tag.find(|c: char| c.is_whitespace()).unwrap_or(tag.len());
        let name = local(&tag[..name_end]);
        let mut attrs = Vec::new();
        let mut a = &tag[name_end..];
        while let Some(eq) = a.find('=') {
            let key = a[..eq].trim();
            let v = a[eq + 1..].trim_start();
            let Some(q) = v.chars().next().filter(|c| *c == '"' || *c == '\'') else { break };
            let Some(end) = v[1..].find(q) else { break };
            attrs.push((local(key), unescape(&v[1..1 + end])));
            a = &v[end + 2..];
        }
        out.push(Ev::Start(name, attrs, closed));
    }
    out
}

fn attr<'a>(attrs: &'a [(&str, String)], key: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| *k == key).map(|(_, v)| v.as_str())
}

// ---------------------------------------------------------------------------
// Workbook parts
// ---------------------------------------------------------------------------

fn shared_strings(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    let (mut in_t, mut in_ph) = (false, 0);
    for e in events(xml) {
        match e {
            Ev::Start("si", _, closed) => {
                if closed {
                    out.push(String::new());
                } else {
                    cur = Some(String::new());
                }
            }
            Ev::End("si") => out.push(cur.take().unwrap_or_default()),
            Ev::Start("rPh", _, false) => in_ph += 1,
            Ev::End("rPh") => in_ph -= 1,
            Ev::Start("t", _, closed) => in_t = !closed,
            Ev::End("t") => in_t = false,
            Ev::Text(t) if in_t && in_ph == 0 => {
                if let Some(c) = cur.as_mut() {
                    c.push_str(&t)
                }
            }
            _ => {}
        }
    }
    out
}

/// Whether a number format code shows a date or time.
fn is_date_code(code: &str) -> bool {
    let mut quoted = false;
    let mut bracket = false;
    let mut prev_backslash = false;
    for c in code.chars() {
        if prev_backslash {
            prev_backslash = false;
            continue;
        }
        match c {
            '\\' => prev_backslash = true,
            '"' => quoted = !quoted,
            '[' if !quoted => bracket = true,
            ']' if !quoted => bracket = false,
            'd' | 'D' | 'm' | 'M' | 'y' | 'Y' | 'h' | 'H' | 's' | 'S' if !quoted && !bracket => return true,
            _ => {}
        }
    }
    false
}

/// Per cell style index: 0 number, 1 date, 2 time of day only.
fn date_styles(xml: &str) -> Vec<u8> {
    let mut custom: HashMap<usize, u8> = HashMap::new();
    let mut out = Vec::new();
    let mut in_xfs = false;
    for e in events(xml) {
        match e {
            Ev::Start("numFmt", a, _) => {
                if let (Some(id), Some(code)) = (attr(&a, "numFmtId").and_then(|s| s.parse().ok()), attr(&a, "formatCode")) {
                    let lc = code.to_ascii_lowercase();
                    let kind = if !is_date_code(code) {
                        0
                    } else if !lc.contains('d') && !lc.contains('y') && !(lc.contains('m') && !lc.contains('h') && !lc.contains('s')) {
                        2
                    } else {
                        1
                    };
                    custom.insert(id, kind);
                }
            }
            Ev::Start("cellXfs", _, closed) => in_xfs = !closed,
            Ev::End("cellXfs") => in_xfs = false,
            Ev::Start("xf", a, _) if in_xfs => {
                let id: usize = attr(&a, "numFmtId").and_then(|s| s.parse().ok()).unwrap_or(0);
                out.push(match id {
                    14..=17 | 22 | 27..=36 | 50..=58 => 1,
                    18..=21 | 45..=47 => 2,
                    _ => custom.get(&id).copied().unwrap_or(0),
                });
            }
            _ => {}
        }
    }
    out
}

/// Days since 1970-01-01 to (year, month, day).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

/// Text of a date serial number.
fn date_text(serial: f64, date1904: bool, kind: u8) -> String {
    let secs_total = (serial * 86400.0).round() as i64;
    let (day, secs) = (secs_total.div_euclid(86400), secs_total.rem_euclid(86400));
    let clock = || {
        let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
        if s == 0 { format!("{h:02}:{m:02}") } else { format!("{h:02}:{m:02}:{s:02}") }
    };
    if kind == 2 && serial < 1.0 {
        return clock();
    }
    // Serial 1 is 1900-01-01 and the 1900 system counts a 29 February 1900.
    let unix = if date1904 { day - 24107 } else if day >= 61 { day - 25569 } else { day - 25568 };
    let (y, m, d) = civil(unix);
    if secs == 0 { format!("{y:04}-{m:02}-{d:02}") } else { format!("{y:04}-{m:02}-{d:02} {}", clock()) }
}

/// Column index of a cell reference such as `AB12`.
fn ref_col(r: &str) -> Option<usize> {
    let mut c = 0usize;
    let mut any = false;
    for ch in r.chars() {
        if ch.is_ascii_alphabetic() {
            c = c * 26 + (ch.to_ascii_uppercase() as usize - 'A' as usize + 1);
            any = true;
        } else {
            break;
        }
    }
    if any && c <= 16384 { Some(c - 1) } else { None }
}

fn ref_row(r: &str) -> Option<usize> {
    r.trim_start_matches(|c: char| c.is_ascii_alphabetic()).parse::<usize>().ok().filter(|&n| n >= 1 && n <= 1 << 20).map(|n| n - 1)
}

fn number_text(x: f64) -> String {
    // Shortest text that reads back as the same number.
    format!("{x}")
}

fn sheet_rows(xml: &str, strings: &[String], styles: &[u8], date1904: bool) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row_i = 0usize;
    let mut next_row = 0usize;
    let mut col_i = 0usize;
    let (mut t, mut style) = (String::new(), 0usize);
    let mut val: Option<String> = None;
    let (mut in_v, mut in_is_t) = (false, false);
    let mut inline = String::new();
    let put = |rows: &mut Vec<Vec<String>>, r: usize, c: usize, s: String| {
        if s.is_empty() {
            return;
        }
        if rows.len() <= r {
            rows.resize(r + 1, Vec::new());
        }
        if rows[r].len() <= c {
            rows[r].resize(c + 1, String::new());
        }
        rows[r][c] = s;
    };
    for e in events(xml) {
        match e {
            Ev::Start("row", a, closed) => {
                row_i = attr(&a, "r").and_then(|s| s.parse::<usize>().ok()).filter(|&n| n >= 1).map_or(next_row, |n| n - 1);
                next_row = row_i + 1;
                col_i = 0;
                let _ = closed;
            }
            Ev::Start("c", a, closed) => {
                if let Some(r) = attr(&a, "r") {
                    col_i = ref_col(r).unwrap_or(col_i);
                    if let Some(rr) = ref_row(r) {
                        row_i = rr;
                    }
                }
                t = attr(&a, "t").unwrap_or("n").to_string();
                style = attr(&a, "s").and_then(|s| s.parse().ok()).unwrap_or(0);
                val = None;
                inline.clear();
                if closed {
                    col_i += 1;
                }
            }
            Ev::End("c") => {
                let raw = val.take().unwrap_or_default();
                let s = match t.as_str() {
                    "s" => raw.trim().parse::<usize>().ok().and_then(|i| strings.get(i).cloned()).unwrap_or_default(),
                    "inlineStr" => std::mem::take(&mut inline),
                    "b" => if raw.trim() == "1" { "TRUE".into() } else { "FALSE".into() },
                    "e" | "str" | "d" => raw,
                    _ => match raw.trim().parse::<f64>() {
                        Ok(x) => match styles.get(style).copied().unwrap_or(0) {
                            0 => number_text(x),
                            k => date_text(x, date1904, k),
                        },
                        Err(_) => raw,
                    },
                };
                put(&mut rows, row_i, col_i, s);
                col_i += 1;
            }
            Ev::Start("v", _, closed) => {
                in_v = !closed;
                val = Some(String::new());
            }
            Ev::End("v") => in_v = false,
            Ev::Start("t", _, closed) => in_is_t = !closed,
            Ev::End("t") => in_is_t = false,
            Ev::Text(s) => {
                if in_v {
                    val.get_or_insert_with(String::new).push_str(&s);
                } else if in_is_t {
                    inline.push_str(&s);
                }
            }
            _ => {}
        }
    }
    while rows.last().is_some_and(|r| r.iter().all(|c| c.trim().is_empty())) {
        rows.pop();
    }
    rows
}

/// A member of a zip archive (None when it has no such member).
pub fn zip_member(bytes: &[u8], name: &str) -> Result<Option<Vec<u8>>, String> {
    Zip::open(bytes)?.read(name)
}

pub struct Workbook {
    pub sheets: Vec<String>,
    /// Cells of the chosen sheet, row by row.
    pub rows: Vec<Vec<String>>,
    pub sheet: String,
}

/// Reads the worksheet named `sheet` (when None, the first one with at
/// least two rows).
pub fn read(bytes: &[u8], sheet: Option<&str>) -> Result<Workbook, String> {
    let zip = Zip::open(bytes)?;
    let wb = zip.text("xl/workbook.xml")?.ok_or("the file is not an xlsx workbook (an .xls file must be saved as .xlsx first)")?;
    let mut sheets: Vec<(String, String)> = Vec::new();
    let mut date1904 = false;
    for e in events(&wb) {
        match e {
            Ev::Start("sheet", a, _) => {
                if let (Some(n), Some(id)) = (attr(&a, "name"), attr(&a, "id")) {
                    sheets.push((n.to_string(), id.to_string()));
                }
            }
            Ev::Start("workbookPr", a, _) => date1904 = matches!(attr(&a, "date1904"), Some("1" | "true")),
            _ => {}
        }
    }
    let mut targets: HashMap<String, String> = HashMap::new();
    if let Some(rels) = zip.text("xl/_rels/workbook.xml.rels")? {
        for e in events(&rels) {
            if let Ev::Start("Relationship", a, _) = e {
                if let (Some(id), Some(t)) = (attr(&a, "Id"), attr(&a, "Target")) {
                    let path = if let Some(abs) = t.strip_prefix('/') { abs.to_string() } else { format!("xl/{t}") };
                    targets.insert(id.to_string(), path);
                }
            }
        }
    }
    if sheets.is_empty() {
        return Err("the workbook has no worksheets".into());
    }
    let strings = zip.text("xl/sharedStrings.xml")?.map(|x| shared_strings(&x)).unwrap_or_default();
    let styles = zip.text("xl/styles.xml")?.map(|x| date_styles(&x)).unwrap_or_default();
    let rows_of = |rid: &str| -> Result<Vec<Vec<String>>, String> {
        let path = targets.get(rid).cloned().ok_or("the workbook does not say where its sheet is")?;
        let xml = zip.text(&path)?.ok_or("the sheet is missing from the workbook")?;
        Ok(sheet_rows(&xml, &strings, &styles, date1904))
    };
    let names = sheets.iter().map(|(n, _)| n.clone()).collect();
    if let Some(s) = sheet {
        let (name, rid) = sheets.iter().find(|(n, _)| n == s).ok_or_else(|| format!("the workbook has no sheet named '{s}'"))?;
        return Ok(Workbook { sheets: names, rows: rows_of(rid)?, sheet: name.clone() });
    }
    // The first sheet with a header and data (else the first sheet).
    let mut first = None;
    for (name, rid) in &sheets {
        let rows = rows_of(rid)?;
        if rows.len() >= 2 {
            return Ok(Workbook { sheets: names, rows, sheet: name.clone() });
        }
        first.get_or_insert((name.clone(), rows));
    }
    let (sheet, rows) = first.unwrap_or_default();
    Ok(Workbook { sheets: names, rows, sheet })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date_text(1.0, false, 1), "1900-01-01");
        assert_eq!(date_text(59.0, false, 1), "1900-02-28");
        assert_eq!(date_text(61.0, false, 1), "1900-03-01");
        assert_eq!(date_text(45627.0, false, 1), "2024-12-01");
        assert_eq!(date_text(45627.5, false, 1), "2024-12-01 12:00");
        assert_eq!(date_text(0.25, false, 2), "06:00");
        assert_eq!(date_text(0.0, true, 1), "1904-01-01");
    }

    #[test]
    fn base64() {
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode("aGVsbG8").unwrap(), b"hello");
        assert!(base64_decode("a$b").is_err());
        for t in ["", "h", "he", "hel", "hello"] {
            assert_eq!(base64_decode(&base64_encode(t.as_bytes())).unwrap(), t.as_bytes());
        }
    }

    #[test]
    fn date_codes() {
        assert!(is_date_code("yyyy-mm-dd"));
        assert!(is_date_code("[$-409]d-mmm-yy;@"));
        assert!(!is_date_code("0.00"));
        assert!(!is_date_code("\"days\" 0"));
        assert!(!is_date_code("[Red]0.00"));
    }
}
