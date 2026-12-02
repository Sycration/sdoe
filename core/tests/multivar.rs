//! Analysis of several responses: principal components against prcomp(),
//! PLS against pls::plsr(method = "oscorespls"), and the multivariate tests
//! against summary.manova() with each term entered last.

mod common;
use common::*;
use sdoe::linalg::Mat;
use sdoe::model::terms::{Term, parse_formula};
use sdoe::multivar;
use serde_json::{Value, json};

fn rscript() -> bool {
    std::process::Command::new("Rscript").arg("--version").output().is_ok_and(|o| o.status.success())
}

/// 21 runs: A, B, C continuous on [-1, 1], D categorical (a, b, c), and
/// three correlated responses.
fn project_json() -> (Value, Vec<[f64; 3]>, Vec<[f64; 3]>, Vec<&'static str>) {
    let mut s: u64 = 12345;
    let mut u = || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((s >> 11) as f64) / ((1u64 << 53) as f64)
    };
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    let mut ds = Vec::new();
    let mut runs = Vec::new();
    for i in 0..21 {
        let r4 = |v: f64| (v * 1e4).round() / 1e4;
        let (a, b, c) = (r4(2.0 * u() - 1.0), r4(2.0 * u() - 1.0), r4(2.0 * u() - 1.0));
        let d = ["a", "b", "c"][i % 3];
        let de = match d { "a" => -0.8, "b" => 0.3, _ => 0.5 };
        let e1 = u() - 0.5;
        let e2 = u() - 0.5;
        let e3 = u() - 0.5;
        let y1 = r4(10.0 + 3.0 * a - 2.0 * b + a * b + 1.5 * a * a + 0.6 * e1);
        let y2 = r4(5.0 + a + 2.0 * c + de + 0.4 * e2 + 0.3 * e1);
        let y3 = r4(0.4 * y1 - 0.5 * y2 + b * c + 0.5 * e3);
        xs.push([a, b, c]);
        ys.push([y1, y2, y3]);
        ds.push(d);
        runs.push(json!({"id": 100 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "", "status": "done",
            "settings": {"1": a, "2": b, "3": c, "4": d}, "responses": {"10": y1, "11": y2, "12": y3}, "note": ""}));
    }
    let mut p = project(vec![cont(1, -1.0, 1.0), cont(2, -1.0, 1.0), cont(3, -1.0, 1.0), cat(4, &["a", "b", "c"])]);
    let resp = |id: u64, name: &str| json!({"id": id, "name": name, "units": "", "goal": "none", "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0});
    p["responses"] = json!([resp(10, "Y1"), resp(11, "Y2"), resp(12, "Y3")]);
    p["runs"] = json!(runs);
    (p, xs, ys, ds)
}

fn close(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol * a.abs().max(b.abs()).max(1.0), "{what}: sdoe {a} R {b}");
}

/// Numbers after `key` on the line of R output that starts with it.
fn line(out: &str, key: &str) -> Vec<f64> {
    let l = out.lines().find(|l| l.split_whitespace().next() == Some(key)).unwrap_or_else(|| panic!("no line {key} in\n{out}"));
    l.split_whitespace().skip(1).map(|v| v.parse().unwrap()).collect()
}

fn num(v: &Value) -> f64 {
    v.as_str().unwrap().parse().unwrap()
}

#[test]
fn multivariate_api_replies() {
    let (p, ..) = project_json();
    let mut e = engine_with_project(&p);
    let s = call(&mut e, "analysis.summary", json!({}));
    assert_eq!(s["table"]["rows"].as_array().unwrap().len(), 3);
    let pc = call(&mut e, "analysis.pca", json!({"responses": [10, 11, 12]}));
    assert_eq!(pc["components"]["rows"].as_array().unwrap().len(), 3);
    assert_eq!(pc["plots"].as_array().unwrap().len(), 2);
    let pl = call(&mut e, "analysis.pls", json!({"formula": "A + B + C + A*B + A^2", "components": 2}));
    assert_eq!(pl["components"], json!(2));
    let mv = call(&mut e, "analysis.manova", json!({"formula": "A + B + D + A*B", "test": "wilks"}));
    assert_eq!(mv["table"]["rows"].as_array().unwrap().len(), 5);
    assert!(call_err(&mut e, "analysis.manova", json!({"test": "nope"})).contains("unknown test"));
    assert!(call_err(&mut e, "analysis.pca", json!({"responses": [10]})).contains("at least two"));
    // A saved component reproduces the scores.
    let sv = call(&mut e, "analysis.save_component", json!({"component": 1, "responses": [10, 11, 12]}));
    assert_eq!(sv["name"], json!("PC1"));
    let id = sv["id"].as_u64().unwrap();
    let st = call(&mut e, "project.save", json!({}));
    let text = st["text"].as_str().unwrap();
    let proj: Value = serde_json::from_str(text).unwrap();
    let s0 = pc["scores"][0]["scores"][0].as_f64().unwrap();
    let run0 = pc["scores"][0]["run"].as_u64().unwrap() as usize;
    let v0 = proj["runs"][run0]["responses"][id.to_string()].as_f64().unwrap();
    assert!((s0 - v0).abs() < 1e-6, "score {s0} saved {v0}");
}

#[test]
fn multivariate_analyses_agree_with_r() {
    let (pj, xs, ys, ds) = project_json();
    let mut e = engine_with_project(&pj);
    let p = &e.project.clone();
    let rids = [10u64, 11, 12];
    let d0 = multivar::data(p, &rids, &[Term(Vec::new())]).unwrap();
    let pc = multivar::pca(&d0.y, true).unwrap();
    let pcc = multivar::pca(&d0.y, false).unwrap();
    let pls_terms = parse_formula(p, "A + B + C + A*B + A^2").unwrap();
    let d = multivar::data(p, &rids, &pls_terms).unwrap();
    let cols: Vec<usize> = (1..d.x.cols).collect();
    let ydiv = multivar::y_divisors(&d.y, true);
    let fit = multivar::pls(&d.x, &cols, &d.y, 2, &ydiv).unwrap();
    let press = multivar::pls_loo(&d.x, &cols, &d.y, 5, &ydiv);
    let mv = call(&mut e, "analysis.manova", json!({"formula": "A + B + D + A*B"}));
    if !rscript() {
        eprintln!("Rscript not found; R checks skipped");
        return;
    }
    let mut csv = String::from("A,B,C,D,Y1,Y2,Y3\n");
    for i in 0..xs.len() {
        csv.push_str(&format!("{},{},{},{},{},{},{}\n", xs[i][0], xs[i][1], xs[i][2], ds[i], ys[i][0], ys[i][1], ys[i][2]));
    }
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(dir.join("multivar.csv"), csv).unwrap();
    let script = format!(
        r#"suppressMessages(library(pls))
options(digits = 15)
d <- read.csv("{}")
Y <- as.matrix(d[, c("Y1", "Y2", "Y3")])
p <- prcomp(Y, scale. = TRUE)
cat("pcvar", p$sdev^2, "\n"); for (k in 1:3) cat(paste0("pcl", k), abs(p$rotation[, k]), "\n")
p2 <- prcomp(Y)
cat("pccvar", p2$sdev^2, "\n"); cat("pccl1", abs(p2$rotation[, 1]), "\n")
X <- with(d, cbind({xcols}))
sdY <- apply(Y, 2, sd); Ys <- scale(Y)
f2 <- plsr(Ys ~ X, ncomp = 2, method = "oscorespls", scale = FALSE)
B <- coef(f2, ncomp = 2)[, , 1]
for (j in 1:3) {{ b <- B[, j] * sdY[j]; b0 <- mean(Y[, j]) - sum(b * colMeans(X)); cat(paste0("coef", j), b0, b, "\n") }}
cat("xvar", explvar(f2) / 100, "\n")
W <- f2$loading.weights; T <- f2$scores; Q <- f2$Yloadings
ssy <- colSums(Q^2) * colSums(T^2)
vip <- sapply(1:ncol(X), function(k) sqrt(ncol(X) * sum(ssy * W[k, ]^2 / colSums(W^2)) / sum(ssy)))
cat("vip", vip, "\n")
f5 <- plsr(Ys ~ X, ncomp = 5, method = "oscorespls", scale = FALSE, validation = "LOO")
for (j in 1:3) cat(paste0("press", j), f5$validation$PRESS[j, ] * sdY[j]^2, "\n")
d$D <- factor(d$D)
MM <- model.matrix(~ A + B + D + A:B, d); as <- attr(MM, "assign")
tests <- c("Pillai", "Wilks", "Hotelling-Lawley", "Roy")
for (t in 1:4) {{
  XT <- MM[, -1]; s <- summary(manova(Y ~ XT), test = tests[t])$stats
  cat(paste0("mv_0_", t), s["XT", 2:6], "\n")
  for (k in 1:4) {{
    XT <- MM[, as == k, drop = FALSE]; XO <- MM[, as != k & as != 0, drop = FALSE]
    s <- summary(manova(Y ~ XO + XT), test = tests[t])$stats
    cat(paste0("mv_", k, "_", t), s["XT", 2:6], "\n")
  }}
}}
"#,
        dir.join("multivar.csv").display(),
        xcols = cols.iter().map(|&c| d.layout.columns[c].label.clone()).collect::<Vec<_>>().join(", ")
    );
    std::fs::write(dir.join("multivar.R"), &script).unwrap();
    let out = std::process::Command::new("Rscript").arg(dir.join("multivar.R")).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let out = String::from_utf8_lossy(&out.stdout).to_string();
    // Principal components (loadings up to sign).
    for (k, v) in line(&out, "pcvar").iter().enumerate() {
        close(pc.values[k], *v, 1e-10, "PCA eigenvalue");
    }
    for k in 0..3 {
        for (j, v) in line(&out, &format!("pcl{}", k + 1)).iter().enumerate() {
            close(pc.loadings[(j, k)].abs(), *v, 1e-8, "PCA loading");
        }
    }
    for (k, v) in line(&out, "pccvar").iter().enumerate() {
        close(pcc.values[k], *v, 1e-10, "PCA (covariance) eigenvalue");
    }
    for (j, v) in line(&out, "pccl1").iter().enumerate() {
        close(pcc.loadings[(j, 0)].abs(), *v, 1e-8, "PCA (covariance) loading");
    }
    // PLS.
    for j in 0..3 {
        for (k, v) in line(&out, &format!("coef{}", j + 1)).iter().enumerate() {
            close(fit.coef[(k, j)], *v, 1e-8, &format!("PLS coefficient {k} of Y{}", j + 1));
        }
    }
    for (a, v) in line(&out, "xvar").iter().enumerate() {
        close(fit.x_var[a], *v, 1e-8, "PLS X variance");
    }
    for (k, v) in line(&out, "vip").iter().enumerate() {
        close(fit.vip[k], *v, 1e-8, "VIP");
    }
    for j in 0..3 {
        for (a, v) in line(&out, &format!("press{}", j + 1)).iter().enumerate() {
            close(press[a][j], *v, 1e-7, &format!("LOO PRESS of Y{} with {} components", j + 1, a + 1));
        }
    }
    // MANOVA: rows Model, A, B, D, A*B; each with the four tests.
    let all = mv["all"]["rows"].as_array().unwrap();
    for (k, src) in ["Model", "A", "B", "D", "A*B"].iter().enumerate() {
        for t in 0..4 {
            let r = &all[k * 4 + t];
            assert_eq!(r[0], json!(src));
            let rv = line(&out, &format!("mv_{k}_{t}", t = t + 1));
            for (c, v) in [2usize, 3, 4, 5].iter().zip(&rv[..4]) {
                close(num(&r[*c]), *v, 2e-4, &format!("MANOVA {src} {} column {c}", r[1]));
            }
            let pv = r[6].as_str().unwrap();
            if !pv.starts_with('<') {
                close(pv.parse().unwrap(), rv[4], 2e-3, &format!("MANOVA {src} {} p", r[1]));
            }
        }
    }
    let _ = Mat::zeros(0, 0);
}
