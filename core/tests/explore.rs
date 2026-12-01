//! Exploratory plots and data tools: derived responses, selection, sorting
//! and recoding of runs, workbook import with missing-value marks, and the
//! statistics of the exploratory plots against R.

mod common;
use common::*;
use sdoe::Engine;
use serde_json::{Value, json};

const SUZUKI: &str = "chem-suzuki-screening-data.sdoe";

fn base64(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                s.push(A[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

fn fixture(name: &str) -> String {
    base64(&std::fs::read(format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap())
}

fn response_id(e: &mut Engine, name: &str) -> String {
    let rs = call(e, "responses.list", json!({}));
    rs.as_array().unwrap().iter().find(|r| r["name"] == json!(name)).unwrap()["id"].as_str().unwrap().to_string()
}

fn column(e: &mut Engine, sheet: &str, title_start: &str) -> usize {
    let s = call(e, "sheet.get", json!({"sheet": sheet}));
    s["columns"].as_array().unwrap().iter().position(|c| c["title"].as_str().unwrap().starts_with(title_start)).unwrap()
}

fn cells(e: &mut Engine, col: usize) -> Vec<String> {
    let s = call(e, "sheet.get", json!({"sheet": "runs"}));
    let rows = s["rows"].as_array().unwrap();
    rows[..rows.len() - 1].iter().map(|r| r[col]["text"].as_str().unwrap().to_string()).collect()
}

#[test]
fn derived_responses_follow_their_formula() {
    let mut e = engine_with_example(SUZUKI);
    let n = call(&mut e, "responses.list", json!({})).as_array().unwrap().len();
    // A new response in the empty row, then its formula.
    call(&mut e, "sheet.set", json!({"sheet": "responses", "row": n, "col": 0, "text": "Selectivity"}));
    let err = call_err(&mut e, "sheet.set", json!({"sheet": "responses", "row": n, "col": 8, "text": "Yield / (Yield + \"No such\")"}));
    assert!(err.contains("No such"), "{err}");
    call(&mut e, "sheet.set", json!({"sheet": "responses", "row": n, "col": 8, "text": "Yield / (Yield + 10 * \"Homocoupling impurity\")"}));
    let (cy, ch, cs) = (column(&mut e, "runs", "Yield"), column(&mut e, "runs", "Homocoupling"), column(&mut e, "runs", "Selectivity"));
    let (y, h, s) = (cells(&mut e, cy), cells(&mut e, ch), cells(&mut e, cs));
    for k in 0..y.len() {
        // A missing input leaves the value missing.
        if h[k].is_empty() {
            assert_eq!(s[k], "");
            continue;
        }
        let (y, h, s): (f64, f64, f64) = (y[k].parse().unwrap(), h[k].parse().unwrap(), s[k].parse().unwrap());
        assert!((s - y / (y + 10.0 * h)).abs() < 1e-9, "{s}");
    }
    // Computed cells cannot be typed over, and follow edits of their inputs.
    let sheet = call(&mut e, "sheet.get", json!({"sheet": "runs"}));
    assert_eq!(sheet["rows"][0][cs]["editable"], json!(false));
    assert!(call_err(&mut e, "sheet.set", json!({"sheet": "runs", "row": 0, "col": cs, "text": "1"})).contains("formula"));
    call(&mut e, "sheet.set", json!({"sheet": "runs", "row": 0, "col": ch, "text": ""}));
    assert_eq!(cells(&mut e, cs)[0], "");
    call(&mut e, "edit.undo", json!({}));
    assert!(!cells(&mut e, cs)[0].is_empty());
    // A formula may use another derived response, but not itself.
    call(&mut e, "sheet.set", json!({"sheet": "responses", "row": n + 1, "col": 0, "text": "Logit"}));
    call(&mut e, "sheet.set", json!({"sheet": "responses", "row": n + 1, "col": 8, "text": "ln(Selectivity / (1 - Selectivity))"}));
    let err = call_err(&mut e, "sheet.set", json!({"sheet": "responses", "row": n, "col": 8, "text": "Logit + 1"}));
    assert!(err.contains("its own values"), "{err}");
    // The formula is saved and the values follow it after opening.
    let text = call(&mut e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    assert!(text.contains("\"formula\""));
    let mut f = engine_with_text(&text);
    let id = response_id(&mut f, "Logit");
    let fit = call(&mut f, "analysis.fit", json!({"response": id}));
    assert!(fit["stats"].is_array());
    // Functions, conditions and text comparisons.
    call(&mut e, "sheet.set", json!({"sheet": "responses", "row": n + 1, "col": 8, "text": "if(Ligand = SPhos, round(Yield, -1), max(A, 0) * 0)"}));
    let (cl, cy2) = (column(&mut e, "runs", "E: Ligand"), column(&mut e, "runs", "Logit"));
    let (lig, y, v) = (cells(&mut e, cl), cells(&mut e, cy), cells(&mut e, cy2));
    for k in 0..lig.len() {
        if v[k].is_empty() {
            continue;
        }
        let want = if lig[k] == "SPhos" { (y[k].parse::<f64>().unwrap() / 10.0).round() * 10.0 } else { 0.0 };
        assert_eq!(v[k].parse::<f64>().unwrap(), want);
    }
}

#[test]
fn runs_are_selected_sorted_and_recoded() {
    let mut e = engine_with_example(SUZUKI);
    let rows = call(&mut e, "runs.select", json!({"where": "A >= 80 and Ligand = 'SPhos' or Yield > 95"}))["rows"].as_array().unwrap().clone();
    let (ca, cl, cy) = (column(&mut e, "runs", "A:"), column(&mut e, "runs", "E: Ligand"), column(&mut e, "runs", "Yield"));
    let (a, l, y) = (cells(&mut e, ca), cells(&mut e, cl), cells(&mut e, cy));
    let want: Vec<Value> = (0..a.len())
        .filter(|&k| (a[k].parse::<f64>().unwrap() >= 80.0 && l[k] == "SPhos") || y[k].parse::<f64>().unwrap() > 95.0)
        .map(|k| json!(k))
        .collect();
    assert_eq!(rows, want);
    assert!(call_err(&mut e, "runs.select", json!({"where": "A >"})).contains("ends too early"));
    // Sorting by a response, descending, with a missing value last.
    let yid = response_id(&mut e, "Yield");
    call(&mut e, "sheet.set", json!({"sheet": "runs", "row": 3, "col": cy, "text": ""}));
    call(&mut e, "runs.sort", json!({"by": format!("response:{yid}"), "descending": true}));
    let y = cells(&mut e, cy);
    assert_eq!(y.last().unwrap(), "");
    let v: Vec<f64> = y[..y.len() - 1].iter().map(|s| s.parse().unwrap()).collect();
    assert!(v.windows(2).all(|w| w[0] >= w[1]));
    // By ligand, then temperature.
    call(&mut e, "runs.sort", json!({"by": ["factor:5", {"column": "factor:1", "descending": true}]}));
    let (a, l) = (cells(&mut e, ca), cells(&mut e, cl));
    let keys: Vec<(usize, f64)> = l.iter().zip(&a).map(|(l, a)| (if l == "PPh3" { 0 } else { 1 }, -a.parse::<f64>().unwrap())).collect();
    assert!(keys.windows(2).all(|w| w[0] <= w[1]), "{keys:?}");
    call(&mut e, "runs.sort", json!({"by": "run"}));
    // Recoding renames a level, and merging needs two levels to remain.
    let d = call(&mut e, "runs.distinct", json!({"column": "factor:5"}));
    assert_eq!(d["values"][0]["value"], json!("PPh3"));
    let r = call(&mut e, "runs.recode", json!({"column": "factor:5", "map": [["PPh3", "Triphenylphosphine"]]}));
    assert!(r["changed"].as_u64().unwrap() > 0);
    assert!(cells(&mut e, cl).iter().all(|s| s == "Triphenylphosphine" || s == "SPhos"));
    let err = call_err(&mut e, "runs.recode", json!({"column": "factor:5", "map": [["SPhos", "Triphenylphosphine"]]}));
    assert!(err.contains("two levels"), "{err}");
    // Numeric recoding; an empty new value clears the cells.
    let first = cells(&mut e, cy)[0].clone();
    call(&mut e, "runs.recode", json!({"column": format!("response:{yid}"), "map": [[first.parse::<f64>().unwrap(), null]]}));
    assert_eq!(cells(&mut e, cy)[0], "");
}

#[test]
fn workbooks_are_imported() {
    // A workbook saved by LibreOffice from delimited text, with dates and a
    // missing-value mark.
    let mut e = Engine::new();
    let p = call(&mut e, "import.preview", json!({"data": fixture("libreoffice.xlsx")}));
    assert_eq!(p["sheets"], json!(["reactor"]));
    let cols = p["columns"].as_array().unwrap();
    let names: Vec<&str> = cols.iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Run", "Date", "Temperature", "Catalyst", "Yield", "Note"]);
    assert_eq!(cols[1]["sample"], json!(["2024-03-05", "2024-03-06", "2024-03-07"]));
    assert_eq!(cols[2]["sample"], json!(["60", "80", "70.25"]));
    assert_eq!(cols[2]["missing"], json!(1));
    assert_eq!(cols[3]["kind"], json!("categorical"));
    assert_eq!(cols[4]["kind"], json!("numeric"));
    assert_eq!(cols[4]["missing"], json!(1));
    assert_eq!(cols[5]["sample"], json!(["first", "has, comma"]));
    let mapping: Vec<String> = cols.iter().map(|c| c["suggestion"].as_str().unwrap().to_string()).collect();
    // Dates differ in every run: identifiers, not a factor.
    assert_eq!(mapping, ["meta:run", "ignore", "new_factor", "new_factor", "new_response", "meta:note"]);
    let r = call(&mut e, "import.apply", json!({"data": fixture("libreoffice.xlsx"), "mapping": mapping}));
    assert_eq!(r["runs"], json!(4));
    assert_eq!(r["skipped_cells"], json!(0));
    let s = call(&mut e, "sheet.get", json!({"sheet": "runs"}));
    let yield_col = s["columns"].as_array().unwrap().iter().position(|c| c["title"] == json!("Yield")).unwrap();
    let ys: Vec<&str> = (0..4).map(|k| s["rows"][k][yield_col]["text"].as_str().unwrap()).collect();
    assert_eq!(ys, ["71.5", "", "68", "74.125"]);

    // A workbook written by hand: the second sheet by name.
    let p = call(&mut e, "import.preview", json!({"data": fixture("handmade.xlsx")}));
    assert_eq!(p["sheets"], json!(["Notes", "Data & more"]));
    // The first sheet holds no data rows.
    assert_eq!(p["sheet"], json!("Data & more"));
    assert!(call_err(&mut e, "import.preview", json!({"data": fixture("handmade.xlsx"), "sheet": "Notes"})).contains("data line"));
    let p = call(&mut e, "import.preview", json!({"data": fixture("handmade.xlsx"), "sheet": "Data & more", "missing": ["#DIV/0!"]}));
    let cols = p["columns"].as_array().unwrap();
    let names: Vec<&str> = cols.iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Speed", "Catalyst", "Day", "Start", "Ok?", "", "Ratio"]);
    assert_eq!(p["rows"], json!(4));
    assert_eq!(cols[0]["sample"], json!(["1.5", "0.002"]));
    assert_eq!(cols[1]["sample"], json!(["Pd <A>"]));
    assert_eq!(cols[2]["sample"], json!(["2024-12-01", "Pd <A>"]));
    assert_eq!(cols[3]["sample"], json!(["09:00"]));
    assert_eq!(cols[4]["sample"], json!(["TRUE", "FALSE"]));
    assert_eq!(cols[6]["sample"], json!(["0.75"]));
    assert_eq!(cols[6]["missing"], json!(3));
    assert!(call_err(&mut e, "import.preview", json!({"data": fixture("handmade.xlsx"), "sheet": "Other"})).contains("no sheet"));
    // Text given as bytes, with the default missing-value marks.
    let p = call(&mut e, "import.preview", json!({"data": base64("a;b\n1,5;NA\n2;n/a\n".as_bytes())}));
    assert_eq!(p["delimiter"], json!(";"));
    assert_eq!(p["columns"][0]["sample"], json!(["1.5", "2"]));
    assert_eq!(p["columns"][1]["kind"], json!("empty"));
    assert!(call_err(&mut e, "import.preview", json!({"data": base64(&[0xD0, 0xCF, 0x11, 0xE0, 0, 0])})).contains(".xls"));
}

fn rscript() -> bool {
    std::process::Command::new("Rscript").arg("--version").output().is_ok_and(|o| o.status.success())
}

fn num(s: &Value) -> f64 {
    s.as_str().unwrap().parse().unwrap()
}

#[test]
fn exploratory_statistics_agree_with_r() {
    let mut e = engine_with_example(SUZUKI);
    let yid = response_id(&mut e, "Yield");
    let hid = response_id(&mut e, "Homocoupling impurity");
    // Leave one value out to test pairwise complete runs.
    let ch = column(&mut e, "runs", "Homocoupling");
    call(&mut e, "sheet.set", json!({"sheet": "runs", "row": 2, "col": ch, "text": ""}));
    let ya = format!("response:{yid}");
    let ha = format!("response:{hid}");
    let dist = call(&mut e, "explore.plot", json!({"kind": "distribution", "column": ha}));
    let stat = |name: &str| num(&dist["table"]["rows"].as_array().unwrap().iter().find(|r| r[0] == json!(name)).unwrap()[1]);
    let bx = call(&mut e, "explore.plot", json!({"kind": "box", "column": ya, "by": "factor:5"}));
    let cor = call(&mut e, "explore.plot", json!({"kind": "correlation", "columns": ["factor:1", "factor:2", ya, ha]}));
    let summary = call(&mut e, "explore.summary", json!({}));
    let srow = summary["table"]["rows"].as_array().unwrap().iter().find(|r| r[0].as_str().unwrap().starts_with("Homocoupling")).unwrap().clone();
    // Run 13 has no value, run 3 now neither (run 6 is excluded).
    assert_eq!(srow[2], json!("2"));
    assert_eq!(dist["plots"].as_array().unwrap().len(), 2);
    let hist: f64 = dist["plots"][0]["series"][0]["y"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).sum();
    assert_eq!(hist, stat("N"));
    let sm = call(&mut e, "explore.plot", json!({"kind": "scatter_matrix", "columns": ["factor:1", "factor:5", ya]}));
    assert_eq!(sm["plots"].as_array().unwrap().len(), 9);
    assert_eq!(sm["plots"][3]["series"][0]["x"].as_array().unwrap().len(), 18);
    // Selection of runs.
    let sub = call(&mut e, "explore.plot", json!({"kind": "distribution", "column": ya, "where": "Ligand = SPhos"}));
    let n_sphos = num(&sub["table"]["rows"][0][1]);
    assert_eq!(n_sphos, num(&bx["table"]["rows"][1][1]));

    if !rscript() {
        eprintln!("Rscript not found; R checks skipped");
        return;
    }
    // The data as R sees it.
    let cl = column(&mut e, "runs", "E: Ligand");
    let (ca, cb, cy) = (column(&mut e, "runs", "A:"), column(&mut e, "runs", "B:"), column(&mut e, "runs", "Yield"));
    let mut csv = String::from("A,B,L,Y,H\n");
    let cols: Vec<Vec<String>> = [ca, cb, cl, cy, ch].iter().map(|&c| cells(&mut e, c)).collect();
    let status = cells(&mut e, 3);
    for k in 0..cols[0].len() {
        if status[k] == "Excluded" {
            continue;
        }
        let row: Vec<String> = cols.iter().map(|c| if c[k].is_empty() { "NA".into() } else { c[k].clone() }).collect();
        csv.push_str(&row.join(","));
        csv.push('\n');
    }
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(dir.join("explore.csv"), csv).unwrap();
    let script = format!(
        r#"d <- read.csv("{}")
h <- d$H[!is.na(d$H)]
q <- quantile(h, c(.25, .5, .75), type = 7)
n <- length(h); m <- mean(h); s2 <- mean((h - m)^2)
g1 <- mean((h - m)^3) / s2^1.5; g2 <- mean((h - m)^4) / s2^2 - 3
G1 <- sqrt(n * (n - 1)) / (n - 2) * g1
G2 <- (n - 1) / ((n - 2) * (n - 3)) * ((n + 1) * g2 + 6)
cat("dist", n, m, sd(h), q, G1, G2, "\n")
for (lv in levels(factor(d$L))) {{ y <- d$Y[d$L == lv]; cat("box", lv, length(y), mean(y), sd(y), quantile(y, c(.25, .5, .75)), "\n") }}
v <- d[, c("A", "B", "Y", "H")]
for (i in 1:3) for (j in (i + 1):4) {{ t <- cor.test(v[[i]], v[[j]]); cat("cor", i, j, t$estimate, t$p.value, "\n") }}
qq <- qqnorm(h, plot.it = FALSE); o <- order(h)
cat("qq", qq$x[o][1:3], "\n")
"#,
        dir.join("explore.csv").display()
    );
    std::fs::write(dir.join("explore.R"), script).unwrap();
    let out = std::process::Command::new("Rscript").arg(dir.join("explore.R")).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let close = |a: f64, b: f64, what: &str| assert!((a - b).abs() <= 1e-4 * b.abs().max(1e-3), "{what}: sdoe {a}, R {b}\n{text}");
    for line in text.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        let x = |i: usize| f[i].parse::<f64>().unwrap();
        match f[0] {
            "dist" => {
                for (k, name) in ["N", "Mean", "SD", "Lower quartile", "Median", "Upper quartile", "Skewness", "Excess kurtosis"].iter().enumerate() {
                    close(stat(name), x(k + 1), name);
                }
            }
            "box" => {
                let row = bx["table"]["rows"].as_array().unwrap().iter().find(|r| r[0] == json!(f[1])).unwrap();
                for (k, c) in [1, 2, 3, 5, 6, 7].iter().enumerate() {
                    close(num(&row[*c]), x(k + 2), "box");
                }
            }
            "cor" => {
                let names = ["Temperature", "Palladium loading", "Yield", "Homocoupling impurity"];
                let (i, j) = (x(1) as usize - 1, x(2) as usize - 1);
                let row = cor["table"]["rows"].as_array().unwrap().iter().find(|r| r[0].as_str().unwrap().starts_with(names[i]) && r[1].as_str().unwrap().starts_with(names[j])).unwrap();
                close(num(&row[3]), x(3), "r");
                let p = row[4].as_str().unwrap();
                if let Ok(p) = p.parse::<f64>() {
                    assert!((p - x(4)).abs() <= 0.02 * x(4).max(1e-3), "p: sdoe {p}, R {}", x(4));
                } else {
                    assert!(x(4) < 1e-3, "{p} {}", x(4));
                }
            }
            "qq" => {
                let qx = dist["plots"][1]["series"][1]["x"].as_array().unwrap();
                for k in 0..3 {
                    close(qx[k].as_f64().unwrap(), x(k + 1), "qq");
                }
            }
            _ => {}
        }
    }
}
