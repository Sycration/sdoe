//! Quality tools against independent implementations: capability and
//! control charts against qcc, gauge R&R and linearity against R's anova
//! and lm, life data against survival::survreg, tolerance factors against
//! scipy and published tables, equivalence tests against t.test.

mod common;
use common::*;
use serde_json::{Value, json};
use std::path::Path;

fn have(cmd: &str, args: &[&str]) -> bool {
    std::process::Command::new(cmd).args(args).output().is_ok_and(|o| o.status.success())
}

fn r_with(pkgs: &str) -> bool {
    have("Rscript", &["-e", &format!("for (p in c({pkgs})) stopifnot(requireNamespace(p, quietly = TRUE))")])
}

fn run_r(name: &str, script: &str) -> String {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join(name);
    std::fs::write(&path, script).unwrap();
    let out = std::process::Command::new("Rscript").arg(&path).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn write_csv(name: &str, text: &str) -> String {
    let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&p, text).unwrap();
    p.display().to_string()
}

/// Numbers after `key` on the line of output that starts with it.
fn line(out: &str, key: &str) -> Vec<f64> {
    let l = out.lines().find(|l| l.split_whitespace().next() == Some(key)).unwrap_or_else(|| panic!("no line {key} in\n{out}"));
    l.split_whitespace().skip(1).map(|v| if v == "NA" { f64::NAN } else { v.parse().unwrap() }).collect()
}

fn close(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol * a.abs().max(b.abs()).max(1e-300) || (a - b).abs() < 1e-12, "{what}: sdoe {a}, reference {b}");
}

fn num(v: &Value) -> f64 {
    let s = v.as_str().unwrap();
    s.parse().unwrap_or_else(|_| panic!("not a number: {s}"))
}

/// Deterministic standard normal values.
fn normals(seed: u64, n: usize) -> Vec<f64> {
    let mut r = sdoe::rng::Rng::new(seed);
    (0..n).map(|_| r.normal()).collect()
}

/// Project with the given factors, responses (id, name) and rows of
/// settings and response values (None for missing).
fn data_project(factors: Vec<Value>, responses: &[(u64, &str)], rows: &[(Vec<Value>, Vec<Option<f64>>)]) -> Value {
    let mut p = project(factors.clone());
    p["responses"] = json!(
        responses
            .iter()
            .map(|(id, n)| json!({"id": id, "name": n, "units": "", "goal": "none", "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0}))
            .collect::<Vec<_>>()
    );
    let mut runs = Vec::new();
    for (k, (set, resp)) in rows.iter().enumerate() {
        let mut s = serde_json::Map::new();
        for (f, v) in factors.iter().zip(set) {
            s.insert(f["id"].to_string(), v.clone());
        }
        let mut r = serde_json::Map::new();
        for ((id, _), v) in responses.iter().zip(resp) {
            if let Some(v) = v {
                r.insert(id.to_string(), json!(v));
            }
        }
        runs.push(json!({"id": 10_000 + k, "std_order": k + 1, "run_order": k + 1, "point_type": "", "status": "done", "settings": s, "responses": r, "note": ""}));
    }
    p["runs"] = json!(runs);
    p
}

fn quality(e: &mut sdoe::Engine, kind: &str, options: Value) -> Value {
    call(e, "quality.run", json!({"kind": kind, "options": options}))
}

/// Rows of the result table with the given title.
fn table<'a>(r: &'a Value, title: &str) -> &'a Vec<Value> {
    r["tables"].as_array().unwrap().iter().find(|t| t["title"] == json!(title)).unwrap_or_else(|| panic!("no table {title} in {r}"))["table"]["rows"].as_array().unwrap()
}

/// Value in the row whose first cell is `first`, column `col`.
fn cell(r: &Value, title: &str, first: &str, col: usize) -> f64 {
    let row = table(r, title).iter().find(|row| row[0].as_str().unwrap().trim() == first).unwrap_or_else(|| panic!("no row {first} in {title}"));
    num(&row[col])
}

/// Per-point values of a limit or centre series of a control chart plot.
fn series_values(plot: &Value, name: &str, m: usize) -> Vec<f64> {
    let s = plot["series"].as_array().unwrap().iter().find(|s| s["name"] == json!(name)).unwrap_or_else(|| panic!("no series {name}"));
    let y: Vec<f64> = s["y"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect();
    if s["kind"] == json!("hline") { vec![y[0]; m] } else { y.iter().step_by(2).copied().collect() }
}

fn signal_points(r: &Value, chart: &str) -> Vec<usize> {
    let Some(t) = r["tables"].as_array().unwrap().iter().find(|t| t["title"] == json!("Signals")) else { return vec![] };
    let mut v: Vec<usize> = t["table"]["rows"].as_array().unwrap().iter().filter(|row| row[0] == json!(chart)).map(|row| row[1].as_str().unwrap().parse().unwrap()).collect();
    v.sort();
    v
}

// ---------------------------------------------------------------------------

/// 25 subgroups of 5 (two shortened by missing values), with a shift from
/// subgroup 18 on.
fn variables_data() -> (Value, Vec<(usize, Option<f64>)>) {
    let z = normals(7, 125);
    let mut rows = Vec::new();
    let mut csv = Vec::new();
    for g in 0..25 {
        for j in 0..5 {
            let mut x = 74.0 + 0.01 * z[g * 5 + j] + if g >= 17 { 0.009 } else { 0.0 };
            x = (x * 1e5).round() / 1e5;
            let missing = (g == 2 && j == 4) || (g == 9 && j >= 3);
            let v = if missing { None } else { Some(x) };
            rows.push((vec![json!(g as f64 + 1.0)], vec![v]));
            csv.push((g + 1, v));
        }
    }
    (data_project(vec![cont(1, 1.0, 25.0)], &[(100, "Diameter")], &rows), csv)
}

#[test]
fn capability_and_control_charts_agree_with_qcc() {
    let (p, data) = variables_data();
    let mut e = engine_with_project(&p);
    let base = json!({"column": "response:100", "by": "factor:1"});
    let with = |extra: Value| {
        let mut o = base.clone();
        for (k, v) in extra.as_object().unwrap() {
            o[k] = v.clone();
        }
        o
    };
    // Constants: d3 against qcc's table.
    let cap = quality(&mut e, "capability", with(json!({"lower": "73.97", "upper": "74.03", "target": "74.005"})));
    let xr = quality(&mut e, "control", with(json!({"chart": "xbar_r"})));
    let xs = quality(&mut e, "control", with(json!({"chart": "xbar_s"})));
    let im = quality(&mut e, "control", json!({"chart": "imr", "column": "response:100"}));
    let ew = quality(&mut e, "control", with(json!({"chart": "ewma", "lambda": 0.2})));
    let cu = quality(&mut e, "control", with(json!({"chart": "cusum"})));
    let ph = quality(&mut e, "control", with(json!({"chart": "xbar_r", "limits_from": 20})));
    if !r_with("\"qcc\"") {
        eprintln!("R with qcc not found; qcc checks skipped");
        return;
    }
    let csv = write_csv("ctl.csv", &format!("g,x\n{}", data.iter().map(|(g, v)| format!("{g},{}\n", v.map(|x| x.to_string()).unwrap_or("NA".into()))).collect::<String>()));
    let out = run_r(
        "ctl.R",
        &format!(
            r#"suppressMessages(library(qcc)); pdf(NULL); options(digits = 15)
d <- read.csv("{csv}"); X <- qcc.groups(d$x, d$g)
pr <- function(k, v) cat(k, v, "\n")
q <- qcc(X, type = "xbar", plot = FALSE)
pr("xbar_c", q$center); pr("xbar_sd", q$std.dev); pr("xbar_l", q$limits[, 1]); pr("xbar_u", q$limits[, 2])
r <- shewhart.rules(q); pr("xbar_sig", sort(unique(c(r$beyond.limits, r$violating.runs))))
q <- qcc(X, type = "R", plot = FALSE); pr("r_c", q$center); pr("r_l", q$limits[, 1]); pr("r_u", q$limits[, 2])
r <- shewhart.rules(q); pr("r_sig", sort(unique(c(r$beyond.limits, r$violating.runs))))
q <- qcc(X, type = "xbar", std.dev = "UWAVE-SD", plot = FALSE); pr("xs_sd", q$std.dev); pr("xs_u", q$limits[, 2])
q <- qcc(X, type = "S", plot = FALSE); pr("s_c", q$center); pr("s_l", q$limits[, 1]); pr("s_u", q$limits[, 2])
qx <- qcc(X, type = "xbar", plot = FALSE)
pc <- process.capability(qx, spec.limits = c(73.97, 74.03), target = 74.005, print = FALSE)
pr("cap", pc$indices[, 1]); pr("cap_lo", pc$indices[, 2]); pr("cap_hi", pc$indices[, 3])
x <- d$x[!is.na(d$x)]
q <- qcc(x, type = "xbar.one", plot = FALSE); pr("i_c", q$center); pr("i_sd", q$std.dev); pr("i_u", q$limits[, 2])
r <- shewhart.rules(q); pr("i_sig", sort(unique(c(r$beyond.limits, r$violating.runs))))
mr <- abs(diff(x)); pr("mr_c", mean(mr)); pr("mr_u", mean(mr) + 3 * qcc.options("se.R.unscaled")[2] * q$std.dev)
w <- ewma(X, lambda = 0.2, plot = FALSE); pr("ew_y", w$y); pr("ew_l", w$limits[, 1]); pr("ew_u", w$limits[, 2])
k <- cusum(X, plot = FALSE); pr("cu_p", k$pos); pr("cu_n", k$neg)
q <- qcc(X[1:20, ], type = "xbar", newdata = X[21:25, ], plot = FALSE); pr("ph_c", q$center); pr("ph_sd", q$std.dev)
pr("d3", qcc.options("se.R.unscaled")[2:25])
"#
        ),
    );
    let m = 25;
    // d3: qcc's table differs from the exact values by up to 2e-5
    // relative; exact values from a double integral in scipy.
    for (n, v) in [(4, 0.8798082028249842), (6, 0.8480396861174945), (12, 0.7784783412033818), (25, 0.708440765888645)] {
        close(sdoe::quality::d3(n), v, 1e-12, &format!("d3({n})"));
    }
    for (k, v) in line(&out, "d3").iter().enumerate() {
        close(sdoe::quality::d3(k + 2), *v, 3e-5, &format!("d3({}) against qcc", k + 2));
    }
    // X̄ and R.
    let (px, pr) = (&xr["plots"][0], &xr["plots"][1]);
    close(series_values(px, "Centre", m)[0], line(&out, "xbar_c")[0], 1e-12, "X̄ centre");
    let rl = |k: &str| {
        let v = line(&out, k);
        if v.len() == 1 { vec![v[0]; m] } else { v }
    };
    for (a, b) in series_values(px, "Lower limit", m).iter().zip(rl("xbar_l")) {
        close(*a, b, 1e-12, "X̄ LCL");
    }
    for (a, b) in series_values(px, "Upper limit", m).iter().zip(rl("xbar_u")) {
        close(*a, b, 1e-12, "X̄ UCL");
    }
    close(series_values(pr, "Centre", m)[0], line(&out, "r_c")[0], 1e-12, "R centre");
    for (a, b) in series_values(pr, "Upper limit", m).iter().zip(rl("r_u")) {
        close(*a, b, 3e-5, "R UCL");
    }
    for (a, b) in series_values(pr, "Lower limit", m).iter().zip(rl("r_l")) {
        assert!((a - b).abs() < 1e-6, "R LCL: {a} vs {b}");
    }
    let sig = |k: &str| line(&out, k).iter().map(|&v| v as usize).collect::<Vec<_>>();
    assert_eq!(signal_points(&xr, "X̄"), sig("xbar_sig"));
    assert!(!sig("xbar_sig").is_empty(), "the shift gives signals");
    assert_eq!(signal_points(&xr, "R"), sig("r_sig"));
    // X̄ and S.
    for (a, b) in series_values(&xs["plots"][0], "Upper limit", m).iter().zip(rl("xs_u")) {
        close(*a, b, 1e-12, "X̄ (S) UCL");
    }
    close(series_values(&xs["plots"][1], "Centre", m)[0], line(&out, "s_c")[0], 1e-12, "S centre");
    for (a, b) in series_values(&xs["plots"][1], "Upper limit", m).iter().zip(rl("s_u")) {
        close(*a, b, 1e-12, "S UCL");
    }
    for (a, b) in series_values(&xs["plots"][1], "Lower limit", m).iter().zip(rl("s_l")) {
        assert!((a - b).abs() < 1e-12, "S LCL: {a} vs {b}");
    }
    // Capability (Cp, Cp_l, Cp_u, Cp_k, Cpm), with the intervals of Cp,
    // Cpk and Cpm (qcc's intervals of Cp_l and Cp_u are one-sided).
    let (cv, lo, hi) = (line(&out, "cap"), line(&out, "cap_lo"), line(&out, "cap_hi"));
    for (k, name) in ["Cp", "CPL", "CPU", "Cpk", "Cpm"].iter().enumerate() {
        close(cell(&cap, "Capability", name, 1), cv[k], 6e-4, name);
        if !name.starts_with("CP") {
            close(cell(&cap, "Capability", name, 2), lo[k], 6e-4, &format!("{name} lower"));
            close(cell(&cap, "Capability", name, 3), hi[k], 6e-4, &format!("{name} upper"));
        }
    }
    close(cell(&cap, "Summary", "SD within", 1), line(&out, "xbar_sd")[0], 1e-4, "SD within");
    // Individuals and moving range.
    let n_i = data.iter().filter(|d| d.1.is_some()).count();
    close(series_values(&im["plots"][0], "Centre", n_i)[0], line(&out, "i_c")[0], 1e-12, "I centre");
    close(series_values(&im["plots"][0], "Upper limit", n_i)[0], line(&out, "i_u")[0], 1e-12, "I UCL");
    close(series_values(&im["plots"][1], "Centre", n_i)[0], line(&out, "mr_c")[0], 1e-12, "MR centre");
    close(series_values(&im["plots"][1], "Upper limit", n_i)[0], line(&out, "mr_u")[0], 3e-5, "MR UCL");
    assert_eq!(signal_points(&im, "Individuals"), sig("i_sig"));
    // EWMA and CUSUM.
    let ew_plot = &ew["plots"][0];
    let ys: Vec<f64> = ew_plot["series"].as_array().unwrap().iter().find(|s| s["name"] == json!("EWMA")).unwrap()["y"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    for (a, b) in ys.iter().zip(line(&out, "ew_y")) {
        close(*a, b, 1e-12, "EWMA");
    }
    for (a, b) in series_values(ew_plot, "Upper limit", m).iter().zip(line(&out, "ew_u")) {
        close(*a, b, 1e-12, "EWMA UCL");
    }
    let stat = |plot: &Value, name: &str| -> Vec<f64> {
        plot["series"].as_array().unwrap().iter().find(|s| s["name"] == json!(name)).unwrap()["y"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()
    };
    for (a, b) in stat(&cu["plots"][0], "CUSUM above").iter().zip(line(&out, "cu_p")) {
        close(*a, b, 1e-10, "CUSUM above");
    }
    for (a, b) in stat(&cu["plots"][1], "CUSUM below").iter().zip(line(&out, "cu_n")) {
        close(*a, b, 1e-10, "CUSUM below");
    }
    // Limits from the first 20 subgroups.
    close(series_values(&ph["plots"][0], "Centre", m)[0], line(&out, "ph_c")[0], 1e-12, "phase I centre");
    assert!(ph["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains(&sdoe::format::num(line(&out, "ph_sd")[0], 5))), "{}", ph["notes"]);
}

#[test]
fn attribute_charts_agree_with_qcc() {
    let z = normals(11, 60);
    let mut rows = Vec::new();
    let mut csv = String::from("d,n\n");
    for k in 0..30 {
        let n = 80.0 + (k * 7 % 41) as f64;
        let d = (0.06 * n + 2.0 * z[k] + if k == 22 { 9.0 } else { 0.0 }).round().max(0.0);
        rows.push((vec![json!(k as f64 + 1.0)], vec![Some(d), Some(n)]));
        csv.push_str(&format!("{d},{n}\n"));
    }
    let p = data_project(vec![cont(1, 1.0, 30.0)], &[(100, "Defects"), (101, "Inspected")], &rows);
    let mut e = engine_with_project(&p);
    let pc = quality(&mut e, "control", json!({"chart": "p", "column": "response:100", "sizes": "response:101"}));
    let np = quality(&mut e, "control", json!({"chart": "np", "column": "response:100", "sizes": "response:101"}));
    let cc = quality(&mut e, "control", json!({"chart": "c", "column": "response:100"}));
    let uc = quality(&mut e, "control", json!({"chart": "u", "column": "response:100", "sizes": "response:101"}));
    let pk = quality(&mut e, "control", json!({"chart": "p", "column": "response:100", "n": 100}));
    if !r_with("\"qcc\"") {
        eprintln!("R with qcc not found; qcc checks skipped");
        return;
    }
    let path = write_csv("attr.csv", &csv);
    let out = run_r(
        "attr.R",
        &format!(
            r#"suppressMessages(library(qcc)); pdf(NULL); options(digits = 15)
d <- read.csv("{path}"); pr <- function(k, v) cat(k, v, "\n")
for (t in c("p", "np", "u")) {{ q <- qcc(d$d, sizes = d$n, type = t, plot = FALSE)
  pr(paste0(t, "_c"), q$center); pr(paste0(t, "_l"), q$limits[, 1]); pr(paste0(t, "_u"), q$limits[, 2])
  r <- shewhart.rules(q); pr(paste0(t, "_sig"), sort(unique(c(r$beyond.limits, r$violating.runs)))) }}
q <- qcc(d$d, sizes = 1, type = "c", plot = FALSE); pr("c_c", q$center); pr("c_l", q$limits[, 1]); pr("c_u", q$limits[, 2])
q <- qcc(d$d, sizes = 100, type = "p", plot = FALSE); pr("pk_u", q$limits[, 2])
"#
        ),
    );
    let m = 30;
    for (r, t) in [(&pc, "p"), (&np, "np"), (&uc, "u"), (&cc, "c")] {
        let plot = &r["plots"][0];
        let full = |k: &str| {
            let v = line(&out, k);
            if v.len() == 1 { vec![v[0]; m] } else { v }
        };
        for (a, b) in series_values(plot, "Centre", m).iter().zip(full(&format!("{t}_c"))) {
            close(*a, b, 1e-12, &format!("{t} centre"));
        }
        for (a, b) in series_values(plot, "Upper limit", m).iter().zip(full(&format!("{t}_u"))) {
            close(*a, b, 1e-12, &format!("{t} UCL"));
        }
        for (a, b) in series_values(plot, "Lower limit", m).iter().zip(full(&format!("{t}_l"))) {
            assert!((a - b).abs() < 1e-12, "{t} LCL: {a} vs {b}");
        }
        if t != "c" {
            assert_eq!(signal_points(r, t), line(&out, &format!("{t}_sig")).iter().map(|&v| v as usize).collect::<Vec<_>>(), "{t} signals");
        }
    }
    close(series_values(&pk["plots"][0], "Upper limit", m)[0], line(&out, "pk_u")[0], 1e-12, "p UCL, constant n");
}

#[test]
fn run_rules_mark_the_completing_points() {
    use sdoe::quality::control::{Chart, signals};
    let chart = |x: Vec<f64>| Chart { title: String::new(), center: vec![0.0; x.len()], lcl: vec![-3.0; x.len()], ucl: vec![3.0; x.len()], stats: x, tests: true };
    let pts = |c: &Chart, rules: &str, rule: u8| -> Vec<usize> { signals(c, rules).into_iter().filter(|s| s.1.contains(&rule)).map(|s| s.0).collect() };
    // Beyond 3σ.
    let c = chart(vec![0.1, 3.2, -0.2, -3.5]);
    assert_eq!(pts(&c, "nelson", 1), vec![1, 3]);
    // 2 of 3 beyond 2σ on one side: points 2 and 4 (the second completes it).
    let c = chart(vec![0.0, 0.5, 2.5, -0.5, 2.2, 0.0]);
    assert_eq!(pts(&c, "western_electric", 2), vec![4]);
    assert_eq!(pts(&c, "nelson", 5), vec![4]);
    // 2 beyond 2σ but on opposite sides: no signal.
    assert!(pts(&chart(vec![2.5, -2.5, 0.0]), "western_electric", 2).is_empty());
    // 4 of 5 beyond 1σ.
    let c = chart(vec![1.5, 1.2, 0.2, 1.1, 1.7, 0.0]);
    assert_eq!(pts(&c, "western_electric", 3), vec![4]);
    // 8 on one side (WE), 9 (Nelson), 7 (basic).
    let c = chart(vec![0.1; 9]);
    assert_eq!(pts(&c, "western_electric", 4), vec![7, 8]);
    assert_eq!(pts(&c, "nelson", 2), vec![8]);
    assert_eq!(pts(&c, "basic", 2), vec![6, 7, 8]);
    // A point on the centre line breaks a run.
    let mut v = vec![0.1; 9];
    v[4] = 0.0;
    assert!(pts(&chart(v), "basic", 2).is_empty());
    // 6 increasing.
    let c = chart(vec![-1.0, -0.8, -0.5, 0.0, 0.3, 0.4, 0.2]);
    assert_eq!(pts(&c, "nelson", 3), vec![5]);
    // 14 alternating.
    let c = chart((0..15).map(|i| if i % 2 == 0 { 0.5 } else { -0.5 }).collect());
    assert_eq!(pts(&c, "nelson", 4), vec![13, 14]);
    // 15 within 1σ.
    let c = chart((0..15).map(|i| if i % 2 == 0 { 0.3 } else { -0.2 }).collect());
    assert_eq!(pts(&c, "nelson", 7), vec![14]);
    // 8 beyond 1σ on both sides.
    let c = chart((0..8).map(|i| if i % 3 == 0 { -1.5 } else { 1.4 }).collect());
    assert_eq!(pts(&c, "nelson", 8), vec![7]);
}

// ---------------------------------------------------------------------------

fn gauge_rows(parts: usize, ops: usize, reps: usize, nested: bool, seed: u64, inter_sd: f64) -> (Vec<(Vec<Value>, Vec<Option<f64>>)>, String) {
    let z = normals(seed, 2 * parts * ops * reps + 2 * parts * ops + ops);
    let mut k = 0;
    let mut next = || {
        k += 1;
        z[k - 1]
    };
    let pe: Vec<f64> = (0..parts * if nested { ops } else { 1 }).map(|_| 2.0 * next()).collect();
    let oe: Vec<f64> = (0..ops).map(|_| 0.3 * next()).collect();
    let mut rows = Vec::new();
    let mut csv = String::from("part,op,y\n");
    for o in 0..ops {
        for p in 0..parts {
            let pi = if nested { o * parts + p } else { p };
            let inter = inter_sd * next();
            for _ in 0..reps {
                let y = ((10.0 + pe[pi] + oe[o] + inter + 0.2 * next()) * 1e4).round() / 1e4;
                let part = format!("P{}", pi + 1);
                rows.push((vec![json!(part), json!(format!("O{}", o + 1))], vec![Some(y)]));
                csv.push_str(&format!("{part},O{},{y}\n", o + 1));
            }
        }
    }
    (rows, csv)
}

/// The p-value of an ANOVA row against a reference.
fn p_close(r: &Value, source: &str, reference: f64) {
    let txt = table(r, "Analysis of variance").iter().find(|row| row[0] == json!(source)).unwrap()[5].as_str().unwrap().to_string();
    if reference < 1e-4 {
        assert_eq!(txt, "< 0.0001", "p of {source}");
    } else {
        close(txt.parse().unwrap(), reference, 6e-4, &format!("p of {source}"));
    }
}

#[test]
fn gauge_rr_agrees_with_anova_in_r() {
    let parts: Vec<String> = (1..=15).map(|i| format!("P{i}")).collect();
    let pref: Vec<&str> = parts.iter().map(|s| s.as_str()).collect();
    let mut f1 = cat(1, &pref);
    f1["name"] = json!("Part");
    let mut f2 = cat(2, &["O1", "O2", "O3"]);
    f2["name"] = json!("Operator");
    let (rows, csv) = gauge_rows(10, 3, 3, false, 5, 0.25);
    let (prow, pcsv) = gauge_rows(10, 3, 3, false, 8, 0.0);
    let mut e = engine_with_project(&data_project(vec![f1.clone(), f2.clone()], &[(100, "Thickness")], &rows));
    // The defaults find the part and operator columns.
    let opts = call(&mut e, "quality.options", json!({"kind": "gauge"}));
    let def = |k: &str| opts.as_array().unwrap().iter().find(|o| o["key"] == json!(k)).unwrap()["default"].clone();
    assert_eq!((def("part"), def("operator"), def("column")), (json!("factor:1"), json!("factor:2"), json!("response:100")));
    let keep = quality(&mut e, "gauge", json!({"column": "response:100", "part": "factor:1", "operator": "factor:2", "alpha": 0, "tolerance": "12"}));
    let mut ep = engine_with_project(&data_project(vec![f1.clone(), f2.clone()], &[(100, "Thickness")], &prow));
    let pool = quality(&mut ep, "gauge", json!({"column": "response:100", "part": "factor:1", "operator": "factor:2"}));
    assert!(pool["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("pooled")), "{}", pool["notes"]);
    let one = quality(&mut e, "gauge", json!({"column": "response:100", "part": "factor:1", "operator": ""}));
    let (nrows, ncsv) = gauge_rows(5, 3, 3, true, 9, 0.25);
    let mut en = engine_with_project(&data_project(vec![f1, f2], &[(100, "Thickness")], &nrows));
    let nest = quality(&mut en, "gauge", json!({"column": "response:100", "part": "factor:1", "operator": "factor:2", "design": "nested"}));
    assert!(call_err(&mut en, "quality.run", json!({"kind": "gauge", "options": {"column": "response:100", "part": "factor:1", "operator": "factor:2"}})).contains("not every operator"));
    if !r_with("\"stats\"") {
        eprintln!("Rscript not found; R checks skipped");
        return;
    }
    let (a, b, c) = (write_csv("gauge.csv", &csv), write_csv("nested.csv", &ncsv), write_csv("pooled.csv", &pcsv));
    let out = run_r(
        "gauge.R",
        &format!(
            r#"options(digits = 15); pr <- function(k, v) cat(k, v, "\n")
d <- read.csv("{a}"); d$part <- factor(d$part); d$op <- factor(d$op); p <- 10; o <- 3; r <- 3
a <- anova(lm(y ~ part * op, d)); ms <- a[["Mean Sq"]]
pr("ss", a[["Sum Sq"]]); pr("pint", a[3, 5])
pr("keep", c(ms[4], max(0, (ms[3] - ms[4]) / r), max(0, (ms[2] - ms[3]) / (p * r)), max(0, (ms[1] - ms[3]) / (o * r))))
d <- read.csv("{c}"); d$part <- factor(d$part); d$op <- factor(d$op)
pr("pint2", anova(lm(y ~ part * op, d))[3, 5])
a <- anova(lm(y ~ part + op, d)); ms <- a[["Mean Sq"]]
pr("pool", c(ms[3], max(0, (ms[2] - ms[3]) / (p * r)), max(0, (ms[1] - ms[3]) / (o * r))))
pr("pool_p", c(a[1, 5], a[2, 5]))
d <- read.csv("{a}"); d$part <- factor(d$part)
a <- anova(lm(y ~ part, d)); ms <- a[["Mean Sq"]]; pr("one", c(ms[2], max(0, (ms[1] - ms[2]) / (o * r))))
n <- read.csv("{b}"); n$part <- factor(n$part); n$op <- factor(n$op); p <- 5
a <- anova(lm(y ~ op / part, n)); ms <- a[["Mean Sq"]]; pr("nss", a[["Sum Sq"]])
pr("nest", c(ms[3], max(0, (ms[1] - ms[2]) / (p * r)), max(0, (ms[2] - ms[3]) / r)))
pr("nest_p", ms[1] / ms[2])
"#
        ),
    );
    let vc = |r: &Value, name: &str| cell(r, "Gauge R&R", name, 1);
    let ss = line(&out, "ss");
    for (k, name) in ["Part", "Operator", "Part × Operator", "Repeatability"].iter().enumerate() {
        close(cell(&keep, "Analysis of variance", name, 2), ss[k], 1e-5, &format!("SS {name}"));
    }
    p_close(&keep, "Part × Operator", line(&out, "pint")[0]);
    let kv = line(&out, "keep");
    for (name, v) in [("Repeatability", kv[0]), ("Part × Operator", kv[1]), ("Operator", kv[2]), ("Part-to-part", kv[3])] {
        close(vc(&keep, name), v, 1e-4, &format!("variance {name} (interaction kept)"));
    }
    close(vc(&keep, "Reproducibility"), kv[1] + kv[2], 1e-4, "reproducibility");
    close(vc(&keep, "Total gauge R&R"), kv[0] + kv[1] + kv[2], 1e-4, "gauge R&R");
    let total: f64 = kv.iter().sum();
    close(cell(&keep, "Gauge R&R", "Part-to-part", 2), 100.0 * kv[3] / total, 1e-3, "% contribution");
    close(cell(&keep, "Gauge R&R", "Total gauge R&R", 6), 100.0 * 6.0 * (kv[0] + kv[1] + kv[2]).sqrt() / 12.0, 1e-3, "% tolerance");
    let pv = line(&out, "pool");
    for (name, v) in [("Repeatability", pv[0]), ("Operator", pv[1]), ("Part-to-part", pv[2])] {
        close(vc(&pool, name), v, 1e-4, &format!("variance {name} (pooled)"));
    }
    assert!(line(&out, "pint2")[0] > 0.25, "the second study has no interaction");
    let pp = line(&out, "pool_p");
    p_close(&pool, "Part", pp[0]);
    p_close(&pool, "Operator", pp[1]);
    let ov = line(&out, "one");
    close(vc(&one, "Repeatability"), ov[0], 1e-4, "one-way repeatability");
    close(vc(&one, "Part-to-part"), ov[1], 1e-4, "one-way part");
    let nss = line(&out, "nss");
    for (k, name) in ["Operator", "Part (Operator)", "Repeatability"].iter().enumerate() {
        close(cell(&nest, "Analysis of variance", name, 2), nss[k], 1e-5, &format!("nested SS {name}"));
    }
    let nv = line(&out, "nest");
    for (name, v) in [("Repeatability", nv[0]), ("Reproducibility", nv[1]), ("Part-to-part", nv[2])] {
        close(vc(&nest, name), v, 1e-4, &format!("nested variance {name}"));
    }
    close(cell(&nest, "Analysis of variance", "Operator", 4), line(&out, "nest_p")[0], 1e-4, "nested F of the operators");
}

#[test]
fn bias_and_linearity_agree_with_lm() {
    let z = normals(3, 60);
    let refs = [2.0, 4.0, 6.0, 8.0, 10.0];
    let mut rows = Vec::new();
    let mut csv = String::from("ref,y\n");
    for (k, &r) in refs.iter().enumerate() {
        for j in 0..12 {
            let y = ((r + 0.5 - 0.13 * r + 0.25 * z[k * 12 + j]) * 1e4).round() / 1e4;
            rows.push((vec![], vec![Some(r), Some(y)]));
            csv.push_str(&format!("{r},{y}\n"));
        }
    }
    let p = data_project(vec![], &[(100, "Reference"), (101, "Measured")], &rows);
    let mut e = engine_with_project(&p);
    let opts = call(&mut e, "quality.options", json!({"kind": "linearity"}));
    let def = |k: &str| opts.as_array().unwrap().iter().find(|o| o["key"] == json!(k)).unwrap()["default"].clone();
    assert_eq!((def("reference"), def("column")), (json!("response:100"), json!("response:101")));
    let r = quality(&mut e, "linearity", json!({"column": "response:101", "reference": "response:100", "variation": "6"}));
    if !r_with("\"stats\"") {
        return;
    }
    let path = write_csv("lin.csv", &csv);
    let out = run_r(
        "lin.R",
        &format!(
            r#"options(digits = 15); pr <- function(k, v) cat(k, v, "\n")
d <- read.csv("{path}"); d$b <- d$y - d$ref
s <- summary(lm(b ~ ref, d))$coefficients; pr("coef", s[, 1]); pr("se", s[, 2]); pr("p", s[, 4])
for (r in unique(d$ref)) {{ t <- t.test(d$b[d$ref == r]); pr(paste0("bias", r), c(t$estimate, t$p.value)) }}
t <- t.test(d$b); pr("avg", c(t$estimate, t$p.value))
"#
        ),
    );
    let (coef, se, pv) = (line(&out, "coef"), line(&out, "se"), line(&out, "p"));
    for (k, name) in ["Intercept", "Slope"].iter().enumerate() {
        close(cell(&r, "Linearity", name, 1), coef[k], 1e-4, name);
        close(cell(&r, "Linearity", name, 2), se[k], 1e-3, &format!("SE {name}"));
        if pv[k] > 1e-4 {
            close(cell(&r, "Linearity", name, 4), pv[k], 1e-3, &format!("p {name}"));
        }
    }
    for rf in refs {
        let b = line(&out, &format!("bias{rf}"));
        let label = sdoe::format::num(rf, 6);
        close(cell(&r, "Bias", &label, 2), b[0], 1e-4, "bias");
        if b[1] > 1e-4 {
            close(cell(&r, "Bias", &label, 6), b[1], 1e-3, "p of the bias");
        }
    }
    close(cell(&r, "Bias", "Average", 2), line(&out, "avg")[0], 1e-4, "average bias");
}

// ---------------------------------------------------------------------------

/// Accelerated test: stress at 3 levels (coded −1, 0, 1), a categorical
/// supplier (2 levels), Weibull lives, censored at 4000 h.
fn life_data() -> (Value, String) {
    let mut r = sdoe::rng::Rng::new(21);
    let mut rows = Vec::new();
    let mut csv = String::from("t,s,A,B\n");
    for k in 0..36 {
        let a: f64 = [-1.0, 0.0, 1.0][k % 3];
        let b = ["X", "Y"][(k / 3) % 2];
        let eta = (7.5 - 0.9 * a + if b == "X" { 0.15 } else { -0.15 }).exp();
        let u: f64 = r.uniform();
        let t = eta * (-(1.0 - u).ln()).powf(1.0 / 1.8);
        let (t, s) = if t > 4000.0 { (4000.0, 0.0) } else { ((t * 10.0).round() / 10.0, 1.0) };
        rows.push((vec![json!(150.0 + 50.0 * a), json!(b)], vec![Some(t), Some(s)]));
        csv.push_str(&format!("{t},{s},{a},{}\n", if b == "X" { 1 } else { -1 }));
    }
    let mut f1 = cont(1, 100.0, 200.0);
    f1["name"] = json!("Stress");
    let mut f2 = cat(2, &["X", "Y"]);
    f2["name"] = json!("Supplier");
    (data_project(vec![f1, f2], &[(100, "Life"), (101, "Status")], &rows), csv)
}

#[test]
fn life_fits_agree_with_survreg() {
    let (p, csv) = life_data();
    let mut e = engine_with_project(&p);
    let opts = call(&mut e, "quality.options", json!({"kind": "life"}));
    let def = |k: &str| opts.as_array().unwrap().iter().find(|o| o["key"] == json!(k)).unwrap()["default"].clone();
    assert_eq!((def("column"), def("status")), (json!("response:100"), json!("response:101")));
    let mut res = Vec::new();
    for d in ["weibull", "lognormal", "loglogistic", "exponential"] {
        res.push(quality(&mut e, "life", json!({"column": "response:100", "status": "response:101", "distribution": d, "percentiles": "10, 50", "times": "1000"})));
    }
    let reg = quality(&mut e, "life", json!({"column": "response:100", "status": "response:101", "distribution": "weibull", "formula": "A + B"}));
    // Direct fits for full precision.
    let rows: Vec<(f64, bool, f64, f64)> = csv
        .lines()
        .skip(1)
        .map(|l| {
            let v: Vec<f64> = l.split(',').map(|x| x.parse().unwrap()).collect();
            (v[0], v[1] == 1.0, v[2], v[3])
        })
        .collect();
    let y: Vec<f64> = rows.iter().map(|r| r.0.ln()).collect();
    let ev: Vec<bool> = rows.iter().map(|r| r.1).collect();
    let x1 = sdoe::linalg::Mat::from_rows(&vec![vec![1.0]; rows.len()]);
    let x3 = sdoe::linalg::Mat::from_rows(&rows.iter().map(|r| vec![1.0, r.2, r.3]).collect::<Vec<_>>());
    use sdoe::quality::life::{Dist, fit};
    let fits: Vec<_> = [Dist::Weibull, Dist::Lognormal, Dist::Loglogistic, Dist::Exponential].iter().map(|&d| fit(d, &x1, &y, &ev).unwrap()).collect();
    let freg = fit(Dist::Weibull, &x3, &y, &ev).unwrap();
    if !r_with("\"survival\"") {
        eprintln!("R with survival not found; survreg checks skipped");
        return;
    }
    let path = write_csv("life.csv", &csv);
    let out = run_r(
        "life.R",
        &format!(
            r#"suppressMessages(library(survival)); options(digits = 15); pr <- function(k, v) cat(k, v, "\n")
d <- read.csv("{path}")
for (dist in c("weibull", "lognormal", "loglogistic", "exponential")) {{
  f <- survreg(Surv(t, s) ~ 1, d, dist = dist)
  pr(paste0(dist, "_coef"), c(coef(f), log(f$scale))); pr(paste0(dist, "_ll"), f$loglik[2]); pr(paste0(dist, "_v"), as.vector(vcov(f)))
  q <- predict(f, newdata = d[1, ], type = "uquantile", p = c(0.1, 0.5), se.fit = TRUE); pr(paste0(dist, "_q"), c(q$fit, q$se.fit))
}}
f <- survreg(Surv(t, s) ~ A + B, d, dist = "weibull"); pr("reg_coef", c(coef(f), log(f$scale))); pr("reg_ll", f$loglik); pr("reg_v", as.vector(vcov(f)))
"#
        ),
    );
    let z = sdoe::stats::normal_quantile(0.975);
    for (k, d) in ["weibull", "lognormal", "loglogistic", "exponential"].iter().enumerate() {
        let f = &fits[k];
        let c = line(&out, &format!("{d}_coef"));
        close(f.beta[0], c[0], 1e-7, &format!("{d} intercept"));
        if *d != "exponential" {
            close(f.log_scale, c[1], 1e-6, &format!("{d} log scale"));
        }
        close(f.loglik, line(&out, &format!("{d}_ll"))[0], 1e-9, &format!("{d} log-likelihood"));
        let v = line(&out, &format!("{d}_v"));
        let kk = f.cov.rows;
        for i in 0..kk {
            for j in 0..kk {
                close(f.cov[(i, j)], v[j * kk + i], 1e-5, &format!("{d} covariance"));
            }
        }
        // Percentiles (log scale) and their intervals through the API.
        let q = line(&out, &format!("{d}_q"));
        for (j, pct) in ["10", "50"].iter().enumerate() {
            let row = table(&res[k], "Percentiles").iter().find(|r| r[0] == json!(pct)).unwrap();
            close(num(&row[1]), q[j].exp(), 1e-5, &format!("{d} B{pct}"));
            close(num(&row[2]), (q[j] - z * q[2 + j]).exp(), 1e-4, &format!("{d} B{pct} lower"));
            close(num(&row[3]), (q[j] + z * q[2 + j]).exp(), 1e-4, &format!("{d} B{pct} upper"));
        }
        close(cell(&res[k], "Fit", "Log-likelihood", 1), line(&out, &format!("{d}_ll"))[0], 1e-6, "log-likelihood in the table");
    }
    let c = line(&out, "reg_coef");
    for j in 0..3 {
        close(freg.beta[j], c[j], 1e-6, &format!("regression coefficient {j}"));
    }
    close(freg.log_scale, c[3], 1e-6, "regression log scale");
    let ll = line(&out, "reg_ll");
    close(freg.loglik, ll[1], 1e-9, "regression log-likelihood");
    let v = line(&out, "reg_v");
    for i in 0..4 {
        for j in 0..4 {
            close(freg.cov[(i, j)], v[j * 4 + i], 1e-5, "regression covariance");
        }
    }
    // The API fit codes the factors as the test does.
    close(cell(&reg, "Parameters (log time)", "A", 1), c[1], 1e-5, "coefficient of A through the API");
    close(cell(&reg, "Parameters (log time)", "B[X]", 1), c[2], 1e-5, "coefficient of B through the API");
    close(cell(&reg, "Fit", "Likelihood ratio χ²", 1), 2.0 * (ll[1] - ll[0]), 1e-4, "likelihood ratio");
    // Plotting positions: Johnson's adjusted ranks on a small example
    // (failures at 10, 30, 45, 60; censored at 20 and 50; n = 6).
    let pos = sdoe::quality::life::plotting_positions(&[10.0, 20.0, 30.0, 45.0, 50.0, 60.0], &[true, false, true, true, false, true]);
    let ranks = [1.0, 1.0 + 6.0 / 5.0, 2.2 + 4.8 / 4.0, 3.4 + 3.6 / 2.0];
    for (k, (t, f)) in pos.iter().enumerate() {
        close(*f, (ranks[k] - 0.3) / 6.4, 1e-12, &format!("plotting position at {t}"));
    }
}

// ---------------------------------------------------------------------------

#[test]
fn tolerance_factors_agree_with_scipy_and_tables() {
    use sdoe::quality::tolerance::{k_one_sided, k_two_sided, noncentral_t_cdf};
    // Published exact factors (Krishnamoorthy and Mathew, tables B1 and B2;
    // Odeh and Owen): n = 10, p = 0.90, 95 %.
    close(k_two_sided(10, 0.90, 0.95), 2.856, 2e-4, "two-sided k");
    close(k_one_sided(10, 0.90, 0.95), 2.355, 2e-4, "one-sided k");
    close(k_two_sided(20, 0.99, 0.99), 4.1747, 3e-5, "two-sided k (n 20, 0.99/0.99)");
    let cases = [(5usize, 0.9, 0.95), (10, 0.95, 0.99), (30, 0.99, 0.9), (100, 0.9, 0.95), (3, 0.75, 0.9)];
    let sides: Vec<(f64, f64)> = cases.iter().map(|&(n, p, g)| (k_one_sided(n, p, g), k_two_sided(n, p, g))).collect();
    let cdfs: Vec<f64> = [(1.5, 4.0, 0.7), (-0.5, 9.0, 1.2), (6.0, 29.0, 5.4), (2.0, 1.0, 0.0)].iter().map(|&(t, nu, d)| noncentral_t_cdf(t, nu, d)).collect();
    if !have("python3", &["-c", "import scipy.stats, scipy.integrate"]) {
        eprintln!("python3 with scipy not found; scipy comparisons skipped");
        return;
    }
    let code = r#"
from scipy import stats, integrate
from scipy.optimize import brentq
import numpy as np
def k2(n, p, g):
    nu = n - 1
    r = lambda z: brentq(lambda r: stats.norm.cdf(z + r) - stats.norm.cdf(z - r) - p, 0, z + 20, xtol=1e-14)
    conf = lambda k: np.sqrt(2 * n / np.pi) * integrate.quad(lambda z: stats.chi2.sf(nu * r(z) ** 2 / k ** 2, nu) * np.exp(-n * z * z / 2), 0, 12 / np.sqrt(n), epsabs=1e-14, epsrel=1e-12, limit=400)[0]
    return brentq(lambda k: conf(k) - g, 0.5, 200, xtol=1e-13)
for n, p, g in [(5, 0.9, 0.95), (10, 0.95, 0.99), (30, 0.99, 0.9), (100, 0.9, 0.95), (3, 0.75, 0.9)]:
    print("k", stats.nct.ppf(g, n - 1, stats.norm.ppf(p) * np.sqrt(n)) / np.sqrt(n), k2(n, p, g))
for t, nu, d in [(1.5, 4.0, 0.7), (-0.5, 9.0, 1.2), (6.0, 29.0, 5.4), (2.0, 1.0, 0.0)]:
    print("cdf", stats.nct.cdf(t, nu, d) if d else stats.t.cdf(t, nu))
"#;
    let out = std::process::Command::new("python3").args(["-c", code]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let out = String::from_utf8_lossy(&out.stdout);
    let ks: Vec<Vec<f64>> = out.lines().filter(|l| l.starts_with("k ")).map(|l| l.split_whitespace().skip(1).map(|v| v.parse().unwrap()).collect()).collect();
    for (k, c) in cases.iter().enumerate() {
        close(sides[k].0, ks[k][0], 1e-8, &format!("one-sided k {c:?}"));
        close(sides[k].1, ks[k][1], 1e-8, &format!("two-sided k {c:?}"));
    }
    let cs: Vec<f64> = out.lines().filter(|l| l.starts_with("cdf ")).map(|l| l[4..].trim().parse().unwrap()).collect();
    for (a, b) in cdfs.iter().zip(&cs) {
        close(*a, *b, 1e-9, "noncentral t distribution function");
    }
}

#[test]
fn tolerance_intervals_through_the_api() {
    let z = normals(17, 40);
    let rows: Vec<(Vec<Value>, Vec<Option<f64>>)> = z.iter().map(|v| (vec![], vec![Some(50.0 + 2.0 * v)])).collect();
    let mut e = engine_with_project(&data_project(vec![], &[(100, "Fill")], &rows));
    let x: Vec<f64> = z.iter().map(|v| 50.0 + 2.0 * v).collect();
    let (m, s) = (sdoe::stats::mean(&x), sdoe::stats::std_dev(&x));
    let r = quality(&mut e, "tolerance", json!({"column": "response:100", "coverage": 0.9, "confidence": 0.95}));
    let k = sdoe::quality::tolerance::k_two_sided(40, 0.9, 0.95);
    close(cell(&r, "Tolerance interval", "Lower", 1), m - k * s, 1e-5, "lower bound");
    close(cell(&r, "Tolerance interval", "Upper", 1), m + k * s, 1e-5, "upper bound");
    let r = quality(&mut e, "tolerance", json!({"column": "response:100", "sides": "upper", "coverage": 0.95, "confidence": 0.9}));
    close(cell(&r, "Tolerance interval", "Upper", 1), m + sdoe::quality::tolerance::k_one_sided(40, 0.95, 0.9) * s, 1e-5, "upper bound");
    assert_eq!(table(&r, "Tolerance interval").iter().find(|r| r[0] == json!("Lower")).unwrap()[1], json!(""));
    // Distribution-free: with n = 40, p = 0.90 and 95 %, the two-sided
    // interval is (x(1), x(40)): its confidence 1 − I_0.9(39, 2) = 0.9195;
    // x(2) to x(39) gives 0.7772.
    let mut sorted = x.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let r = quality(&mut e, "tolerance", json!({"column": "response:100", "method": "nonparametric", "coverage": 0.9, "confidence": 0.9}));
    close(cell(&r, "Tolerance interval", "Achieved confidence", 1), 1.0 - sdoe::stats::inc_beta(39.0, 2.0, 0.9), 1e-4, "achieved confidence");
    close(cell(&r, "Tolerance interval", "Achieved confidence", 1), 0.9195, 1e-3, "achieved confidence (by hand)");
    close(cell(&r, "Tolerance interval", "Lower", 1), sorted[0], 1e-6, "x(1)");
    let r = quality(&mut e, "tolerance", json!({"column": "response:100", "method": "nonparametric", "sides": "lower", "coverage": 0.9, "confidence": 0.9}));
    // Lower bound x(r): confidence P(Bin(40, 0.1) ≥ r); r = 2 gives 0.9195,
    // r = 3 gives 0.7772.
    close(cell(&r, "Tolerance interval", "Lower", 1), sorted[1], 1e-6, "x(2)");
    let r = quality(&mut e, "tolerance", json!({"column": "response:100", "method": "nonparametric", "coverage": 0.99, "confidence": 0.95}));
    assert!(r["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("too few")), "{}", r["notes"]);
}

#[test]
fn equivalence_tests_agree_with_t_test() {
    let z = normals(29, 30);
    let mut rows = Vec::new();
    let mut csv = String::from("g,y\n");
    for (k, v) in z.iter().enumerate() {
        let g = if k < 14 { "Old" } else { "New" };
        let y = ((10.0 + if g == "New" { 0.2 } else { 0.0 } + if g == "New" { 0.6 } else { 0.4 } * v) * 1e4).round() / 1e4;
        rows.push((vec![json!(g)], vec![Some(y)]));
        csv.push_str(&format!("{g},{y}\n"));
    }
    let mut f = cat(1, &["Old", "New"]);
    f["name"] = json!("Line");
    let mut e = engine_with_project(&data_project(vec![f], &[(100, "Weight")], &rows));
    let one = quality(&mut e, "equivalence", json!({"column": "response:100", "target": "10", "lower": "-0.5", "upper": "0.5"}));
    let welch = quality(&mut e, "equivalence", json!({"column": "response:100", "by": "factor:1", "lower": "-0.6", "upper": "0.6"}));
    let pooled = quality(&mut e, "equivalence", json!({"column": "response:100", "by": "factor:1", "lower": "-0.6", "upper": "0.6", "variance": "pooled", "alpha": 0.1}));
    assert!(call_err(&mut e, "quality.run", json!({"kind": "equivalence", "options": {"column": "response:100", "lower": "1", "upper": "0.5"}})).contains("below"));
    if !r_with("\"stats\"") {
        return;
    }
    let path = write_csv("eq.csv", &csv);
    let out = run_r(
        "eq.R",
        &format!(
            r#"options(digits = 15); pr <- function(k, v) cat(k, v, "\n")
d <- read.csv("{path}"); a <- d$y[d$g == "Old"]; b <- d$y[d$g == "New"]; y <- d$y
pr("one", c(t.test(y, mu = 9.5, alternative = "greater")$p.value, t.test(y, mu = 10.5, alternative = "less")$p.value, t.test(y, conf.level = 0.9)$conf.int - 10))
pr("welch", c(t.test(b, a, mu = -0.6, alternative = "greater")$p.value, t.test(b, a, mu = 0.6, alternative = "less")$p.value, t.test(b, a, conf.level = 0.9)$conf.int))
pr("pooled", c(t.test(b, a, mu = -0.6, alternative = "greater", var.equal = TRUE)$p.value, t.test(b, a, mu = 0.6, alternative = "less", var.equal = TRUE)$p.value, t.test(b, a, conf.level = 0.8, var.equal = TRUE)$conf.int))
"#
        ),
    );
    for (r, key, level) in [(&one, "one", "90"), (&welch, "welch", "90"), (&pooled, "pooled", "80")] {
        let v = line(&out, key);
        let rows = table(r, "Two one-sided tests");
        let ps: Vec<String> = rows.iter().filter(|row| row[0].as_str().unwrap().starts_with("p (")).map(|row| row[1].as_str().unwrap().to_string()).collect();
        for (a, b) in ps.iter().zip(&v[..2]) {
            if *b < 1e-4 {
                assert_eq!(a, "< 0.0001");
            } else {
                close(a.parse().unwrap(), *b, 1e-3, &format!("{key} p"));
            }
        }
        close(cell(r, "Two one-sided tests", &format!("Lower {level}%"), 1), v[2], 1e-5, &format!("{key} lower"));
        close(cell(r, "Two one-sided tests", &format!("Upper {level}%"), 1), v[3], 1e-5, &format!("{key} upper"));
    }
}

#[test]
fn quality_api_lists_kinds_and_reports_errors() {
    let (p, _) = variables_data();
    let mut e = engine_with_project(&p);
    let kinds = call(&mut e, "quality.kinds", json!({}));
    assert_eq!(kinds.as_array().unwrap().len(), 7);
    for k in kinds.as_array().unwrap() {
        let o = call(&mut e, "quality.options", json!({"kind": k["id"]}));
        assert!(o.as_array().unwrap().iter().any(|s| s["key"] == json!("column")), "{k}");
    }
    assert!(call_err(&mut e, "quality.options", json!({"kind": "pareto"})).contains("unknown analysis"));
    assert!(call_err(&mut e, "quality.run", json!({"kind": "capability", "options": {"column": "response:100"}})).contains("specification limit"));
    assert!(call_err(&mut e, "quality.run", json!({"kind": "control", "options": {"column": "response:100", "chart": "xbar_r", "size": 1}})).contains("individuals"));
    assert!(call_err(&mut e, "quality.run", json!({"kind": "life", "options": {"column": "response:100", "distribution": "gamma"}})).contains("unknown distribution"));
    // A condition limits the runs.
    let r = call(&mut e, "quality.run", json!({"kind": "capability", "options": {"column": "response:100", "upper": "74.03", "by": "factor:1"}, "where": "A <= 10"}));
    assert_eq!(cell(&r, "Summary", "Subgroups", 1), 10.0);
}
