//! Number formatting helpers.

/// Formats `x` with `sig` significant digits, without trailing zeros.
pub fn num(x: f64, sig: usize) -> String {
    if x.is_nan() {
        return String::new();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if x == 0.0 {
        return "0".into();
    }
    let sig = sig.max(1);
    let mag = x.abs().log10().floor() as i32;
    if mag >= 9 || mag < -4 {
        let s = format!("{:.*e}", sig - 1, x);
        // Trims mantissa zeros: 1.2300e5 -> 1.23e5
        if let Some((m, e)) = s.split_once('e') {
            let m = if m.contains('.') { m.trim_end_matches('0').trim_end_matches('.') } else { m };
            return format!("{m}e{e}");
        }
        return s;
    }
    let decimals = (sig as i32 - 1 - mag).max(0) as usize;
    let s = format!("{:.*}", decimals, x);
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" { "0".into() } else { s }
}

/// Formats a p-value.
pub fn pval(p: f64) -> String {
    if p.is_nan() {
        String::new()
    } else if p < 0.0001 {
        "< 0.0001".into()
    } else {
        format!("{:.4}", p)
    }
}

/// Formats with a fixed number of decimals.
pub fn fixed(x: f64, d: usize) -> String {
    if x.is_nan() { String::new() } else { format!("{:.*}", d, x) }
}

/// True for text of the form `1,234`: one to three digits (not starting with
/// 0), a comma and exactly three digits. Such text is a thousands separator or
/// a decimal comma, and nothing in it tells which.
fn is_ambiguous_comma(t: &str) -> bool {
    let t = t.strip_prefix(['+', '-']).unwrap_or(t);
    let Some((a, b)) = t.split_once(',') else { return false };
    (1..=3).contains(&a.len())
        && !a.starts_with('0')
        && a.bytes().all(|c| c.is_ascii_digit())
        && b.len() == 3
        && b.bytes().all(|c| c.is_ascii_digit())
}

/// Parses a user-entered number. A decimal point is always read. A single
/// comma is read as a decimal comma when the text has no point, except for
/// text like `1,234` (see `is_ambiguous_comma`), which gives `None`: write
/// `1.234` or `1234`. Delimited text with the delimiter `;` is converted by
/// `decimal_commas_to_points`, which reads `1,234` as 1.234.
pub fn parse_num(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    if let Ok(v) = t.parse::<f64>() {
        return v.is_finite().then_some(v);
    }
    if !t.contains('.') && t.matches(',').count() == 1 && !is_ambiguous_comma(t) {
        if let Ok(v) = t.replace(',', ".").parse::<f64>() {
            return v.is_finite().then_some(v);
        }
    }
    None
}

/// Replaces the comma of a decimal-comma number (`1,5`, `-0,25`, `1,234`) with
/// a point. Other text is returned as it is. This function serves text whose
/// delimiter is `;`, where a comma inside a number is always a decimal comma.
pub fn decimal_commas_to_points(s: &str) -> String {
    let t = s.trim();
    let body = t.strip_prefix(['+', '-']).unwrap_or(t);
    match body.split_once(',') {
        Some((a, b)) if !a.is_empty() && !b.is_empty() && a.bytes().all(|c| c.is_ascii_digit()) && b.bytes().all(|c| c.is_ascii_digit()) => t.replacen(',', ".", 1),
        _ => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats() {
        assert_eq!(super::num(1.23456789, 4), "1.235");
        assert_eq!(super::num(120.0, 4), "120");
        assert_eq!(super::num(0.000012345, 3), "1.23e-5");
        assert_eq!(super::num(-0.5, 3), "-0.5");
        assert_eq!(super::parse_num("1,5"), Some(1.5));
        assert_eq!(super::parse_num("0,123"), Some(0.123));
        assert_eq!(super::parse_num("1,234"), None);
    }
}
