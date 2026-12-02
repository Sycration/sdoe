//! Nonlinear models against R's nls() (estimates, standard errors and exact
//! profile intervals) and Gaussian-process models against
//! DiceKriging::km() (likelihood, predictions, leave-one-out).

mod common;
use common::*;
use serde_json::{Value, json};

fn rscript() -> bool {
    std::process::Command::new("Rscript").arg("--version").output().is_ok_and(|o| o.status.success())
}

fn r_has(pkg: &str) -> bool {
    std::process::Command::new("Rscript").args(["-e", &format!("quit(status = if (requireNamespace('{pkg}', quietly = TRUE)) 0 else 1)")]).output().is_ok_and(|o| o.status.success())
}

fn run_r(name: &str, script: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join(format!("{name}.R"));
    std::fs::write(&path, script).unwrap();
    let out = std::process::Command::new("Rscript").arg(&path).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn line(out: &str, key: &str) -> Vec<f64> {
    let l = out.lines().find(|l| l.split_whitespace().next() == Some(key)).unwrap_or_else(|| panic!("no line {key} in\n{out}"));
    l.split_whitespace().skip(1).map(|v| v.parse().unwrap()).collect()
}

fn close(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol * a.abs().max(b.abs()).max(1e-12), "{what}: sdoe {a} R {b}");
}

/// Runs at times 0..11 h with an exponential rise to a plateau.
fn rise_project() -> (Value, Vec<f64>, Vec<f64>) {
    let t: Vec<f64> = (0..12).map(|i| i as f64).collect();
    let noise = [0.21, -0.35, 0.12, 0.3, -0.18, -0.05, 0.27, -0.22, 0.08, -0.3, 0.15, 0.02];
    let y: Vec<f64> = t.iter().zip(&noise).map(|(t, e)| ((2.0 + 9.0 * (1.0 - (-0.35 * t).exp()) + e) * 1e4f64).round() / 1e4).collect();
    let runs: Vec<Value> = t.iter().zip(&y).enumerate().map(|(i, (t, y))| json!({"id": 100 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "", "status": "done", "settings": {"1": t}, "responses": {"10": y}, "note": ""})).collect();
    let mut p = project(vec![cont(1, 0.0, 11.0)]);
    p["factors"][0]["name"] = json!("Time");
    p["factors"][0]["symbol"] = json!("T");
    p["responses"] = json!([{"id": 10, "name": "Y", "units": "", "goal": "none", "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0}]);
    p["runs"] = json!(runs);
    (p, t, y)
}

fn r_vec(v: &[f64]) -> String {
    format!("c({})", v.iter().map(|x| format!("{x:.17e}")).collect::<Vec<_>>().join(", "))
}

#[test]
fn nonlinear_models_through_the_api() {
    let (p, ..) = rise_project();
    let mut e = engine_with_project(&p);
    let ps = call(&mut e, "model.parameters", json!({"response": 10, "formula": "c + a * (1 - exp(-k * Time))"}));
    assert_eq!(ps.as_array().unwrap().iter().map(|q| q["name"].as_str().unwrap()).collect::<Vec<_>>(), vec!["c", "a", "k"]);
    call(&mut e, "model.nonlinear", json!({"response": 10, "formula": "c + a * (1 - exp(-k * Time))", "parameters": [{"name": "a", "start": 5.0}, {"name": "k", "start": 0.5, "lower": 0.0}, {"name": "c", "start": 1.0}]}));
    let m = call(&mut e, "model.get", json!({"response": 10}));
    assert_eq!(m["kind"], json!("nonlinear"));
    let f = call(&mut e, "analysis.fit", json!({"response": 10}));
    assert_eq!(f["kind"], json!("nonlinear"));
    assert_eq!(f["coefficients"]["rows"].as_array().unwrap().len(), 3);
    assert!(f["anova"]["rows"].as_array().unwrap().is_empty());
    let pr = call(&mut e, "analysis.predict", json!({"response": 10, "values": {"1": "5"}}));
    let y5: f64 = pr["y"].as_str().unwrap().parse().unwrap();
    assert!((y5 - (2.0 + 9.0 * (1.0 - (-1.75f64).exp()))).abs() < 0.3, "{pr}");
    for kind in ["pred_actual", "resid_fitted", "resid_normal", "cooks", "profiler"] {
        call(&mut e, "analysis.plot", json!({"response": 10, "kind": kind}));
    }
    assert!(call_err(&mut e, "analysis.plot", json!({"response": 10, "kind": "pareto"})).contains("linear models"));
    let eq = call(&mut e, "analysis.equation", json!({"response": 10}));
    assert!(eq["text"].as_str().unwrap().starts_with("Y = c + a"));
    // The optimiser works on the predictor: maximise Y.
    call(&mut e, "sheet.set", json!({"sheet": "responses", "row": 0, "col": 2, "text": "Maximize"}));
    let opt = call(&mut e, "optimize.run", json!({}));
    let best: f64 = opt["solutions"][0]["values"]["1"].as_str().unwrap().parse().unwrap();
    assert!(best > 10.5, "{opt}");
    // Saved and reopened.
    let text = call(&mut e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    let mut e2 = engine_with_text(&text);
    assert_eq!(call(&mut e2, "model.get", json!({"response": 10}))["kind"], json!("nonlinear"));
    // A linear formula replaces it.
    call(&mut e, "model.set", json!({"response": 10, "formula": "T"}));
    assert_eq!(call(&mut e, "model.get", json!({"response": 10}))["kind"], json!("linear"));
    // Errors.
    assert!(call_err(&mut e, "model.nonlinear", json!({"response": 10, "formula": "a * Time +"})).contains("ends early"));
    assert!(call_err(&mut e, "model.nonlinear", json!({"response": 10, "formula": "2 * Time"})).contains("no parameters"));
}

#[test]
fn nonlinear_fit_agrees_with_nls() {
    let (pj, t, y) = rise_project();
    let e = engine_with_project(&pj);
    let p = e.project.clone();
    let spec = sdoe::model::nonlin::NonlinearSpec {
        formula: "c + a * (1 - exp(-k * Time))".into(),
        parameters: vec![
            sdoe::model::nonlin::ParamSpec { name: "c".into(), start: 1.0, lower: None, upper: None },
            sdoe::model::nonlin::ParamSpec { name: "a".into(), start: 5.0, lower: None, upper: None },
            sdoe::model::nonlin::ParamSpec { name: "k".into(), start: 0.5, lower: None, upper: None },
        ],
    };
    let f = sdoe::model::special::fit_nonlinear(&p, 10, &spec).unwrap();
    let nl = f.nonlinear.as_ref().unwrap();
    // A bound that holds: k at most 0.25.
    let mut bounded = spec.clone();
    bounded.parameters[2].upper = Some(0.25);
    let fb = sdoe::model::special::fit_nonlinear(&p, 10, &bounded).unwrap();
    let nb = fb.nonlinear.as_ref().unwrap();
    assert!(nb.at_bound[2]);
    if !rscript() {
        eprintln!("Rscript not found; R checks skipped");
        return;
    }
    let out = run_r(
        "nonlinear",
        &format!(
            r#"options(digits = 15)
d <- data.frame(Time = {t}, Y = {y})
m <- nls(Y ~ c + a * (1 - exp(-k * Time)), d, start = list(c = 1, a = 5, k = 0.5), control = nls.control(tol = 1e-7, maxiter = 500, minFactor = 1e-10))
s <- summary(m)$coefficients
cat("coef", s[, 1], "\n"); cat("se", s[, 2], "\n"); cat("sigma", summary(m)$sigma, deviance(m), "\n")
df <- df.residual(m); target <- deviance(m) * (1 + qt(0.975, df)^2 / df)
prof <- function(name, b) {{
  st <- as.list(coef(m)[names(coef(m)) != name]); env <- d; env[[name]] <- b
  deviance(nls(Y ~ c + a * (1 - exp(-k * Time)), env, start = st, control = nls.control(tol = 1e-7, maxiter = 500, minFactor = 1e-10)))
}}
for (nm in c("c", "a", "k")) {{
  b <- coef(m)[[nm]]; se <- s[nm, 2]
  lo <- uniroot(function(v) prof(nm, v) - target, c(b - 6 * se, b - 1e-9 * abs(b)), tol = 1e-12)$root
  hi <- uniroot(function(v) prof(nm, v) - target, c(b + 1e-9 * abs(b), b + 6 * se), tol = 1e-12)$root
  cat(paste0("prof_", nm), lo, hi, "\n")
}}
mb <- nls(Y ~ c + a * (1 - exp(-k * Time)), d, start = list(c = 1, a = 5, k = 0.2), algorithm = "port", upper = c(Inf, Inf, 0.25), control = nls.control(tol = 1e-7, maxiter = 500, minFactor = 1e-10))
cat("bounded", coef(mb), deviance(mb), "\n")
"#,
            t = r_vec(&t),
            y = r_vec(&y)
        ),
    );
    let rc = line(&out, "coef");
    let rse = line(&out, "se");
    for k in 0..3 {
        close(nl.theta[k], rc[k], 1e-7, "estimate");
        close(nl.se[k], rse[k], 1e-5, "standard error");
    }
    let sig = line(&out, "sigma");
    close(f.mse.sqrt(), sig[0], 1e-7, "sigma");
    close(f.sse, sig[1], 1e-7, "deviance");
    for (k, nm) in ["c", "a", "k"].iter().enumerate() {
        let rp = line(&out, &format!("prof_{nm}"));
        close(nl.profile[k].0.unwrap(), rp[0], 1e-6, &format!("profile low {nm}"));
        close(nl.profile[k].1.unwrap(), rp[1], 1e-6, &format!("profile high {nm}"));
    }
    let rb = line(&out, "bounded");
    for k in 0..3 {
        close(nb.theta[k], rb[k], 1e-6, "bounded estimate");
    }
    close(fb.sse, rb[3], 1e-7, "bounded deviance");
}

/// Coded design of 16 runs in two factors and a smooth response.
fn gp_data() -> (Vec<[f64; 2]>, Vec<f64>) {
    let mut s: u64 = 99;
    let mut u = || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((s >> 11) as f64) / ((1u64 << 53) as f64)
    };
    let x: Vec<[f64; 2]> = (0..16).map(|_| [((2.0 * u() - 1.0) * 1e4f64).round() / 1e4, ((2.0 * u() - 1.0) * 1e4f64).round() / 1e4]).collect();
    let y: Vec<f64> = x.iter().map(|v| ((1.5 * (2.0 * v[0]).sin() + v[1] * v[1] - 0.5 * v[0] * v[1] + 0.03 * (u() - 0.5)) * 1e5f64).round() / 1e5).collect();
    (x, y)
}

#[test]
fn gaussian_process_agrees_with_dicekriging() {
    let (x, y) = gp_data();
    let runs: Vec<Value> = x.iter().zip(&y).enumerate().map(|(i, (v, y))| json!({"id": 100 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "", "status": "done", "settings": {"1": v[0], "2": v[1]}, "responses": {"10": y}, "note": ""})).collect();
    let mut pj = project(vec![cont(1, -1.0, 1.0), cont(2, -1.0, 1.0)]);
    pj["responses"] = json!([{"id": 10, "name": "Y", "units": "", "goal": "none", "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0}]);
    pj["runs"] = json!(runs);
    let mut e = engine_with_project(&pj);
    call(&mut e, "model.set", json!({"response": 10, "formula": "A + B"}));
    let new_pts = [[0.1, -0.2], [0.7, 0.55], [-0.9, 0.3]];
    let mut ours = Vec::new();
    for (kernel, nugget) in [("gauss", false), ("matern52", false), ("gauss", true)] {
        call(&mut e, "model.gp", json!({"response": 10, "kernel": kernel, "nugget": nugget}));
        let fit = call(&mut e, "analysis.fit", json!({"response": 10}));
        assert_eq!(fit["kind"], json!("gp"));
        let f = sdoe::analysis::fit_response(&e.project, 10).unwrap();
        let g = f.gp.as_ref().unwrap().clone();
        let preds: Vec<(f64, f64)> = new_pts.iter().map(|q| g.predict(q)).collect();
        // Through the API: the profiler and a prediction work.
        call(&mut e, "analysis.plot", json!({"response": 10, "kind": "profiler"}));
        call(&mut e, "analysis.plot", json!({"response": 10, "kind": "contour", "x": 1, "y": 2}));
        ours.push((kernel, nugget, g, preds));
    }
    if !rscript() || !r_has("DiceKriging") {
        eprintln!("Rscript or DiceKriging not found; R checks skipped");
        return;
    }
    let xa: Vec<f64> = x.iter().map(|v| v[0]).collect();
    let xb: Vec<f64> = x.iter().map(|v| v[1]).collect();
    let mut script = format!(
        r#"suppressMessages(library(DiceKriging))
options(digits = 15)
X <- data.frame(A = {xa}, B = {xb}); y <- {y}
N <- data.frame(A = c(0.1, 0.7, -0.9), B = c(-0.2, 0.55, 0.3))
"#,
        xa = r_vec(&xa),
        xb = r_vec(&xb),
        y = r_vec(&y)
    );
    for (i, (kernel, nugget, g, _)) in ours.iter().enumerate() {
        let cov = if *kernel == "gauss" { "gauss" } else { "matern5_2" };
        let nug = if *nugget { format!(", nugget = {:.17e}", g.tau2) } else { String::new() };
        let est_nug = if *nugget { ", nugget.estim = TRUE" } else { "" };
        script.push_str(&format!(
            r#"best <- -Inf
for (seed in 1:8) {{ set.seed(seed); m0 <- km(~1, X, y, covtype = "{cov}"{est_nug}, control = list(trace = FALSE)); best <- max(best, m0@logLik) }}
cat("ll{i}", best, "\n")
m <- km(~1, X, y, covtype = "{cov}", coef.trend = {beta:.17e}, coef.cov = {theta}, coef.var = {s2:.17e}{nug}, control = list(trace = FALSE))
C <- covMatrix(m@covariance, m@X)$C; e <- y - {beta:.17e}
cat("llat{i}", -0.5 * (length(y) * log(2 * pi) + as.numeric(determinant(C)$modulus) + sum(e * solve(C, e))), "\n")
p <- predict(m, N, type = "UK", checkNames = FALSE)
cat("mean{i}", p$mean, "\n"); cat("sd{i}", p$sd, "\n")
lo <- leaveOneOut.km(m, type = "UK", trend.reestim = TRUE)
cat("loo{i}", lo$mean, "\n")
"#,
            beta = g.beta,
            theta = r_vec(&g.theta),
            s2 = g.sigma2,
        ));
    }
    let out = run_r("gp", &script);
    for (i, (kernel, nugget, g, preds)) in ours.iter().enumerate() {
        let what = format!("{kernel} nugget={nugget}");
        // Our optimum is at least as good as DiceKriging's.
        let ll0 = line(&out, &format!("ll{i}"))[0];
        assert!(g.loglik >= ll0 - 1e-4 * ll0.abs().max(1.0), "{what}: log-likelihood {} below DiceKriging {ll0}", g.loglik);
        close(g.loglik, line(&out, &format!("llat{i}"))[0], 1e-8, &format!("{what}: log-likelihood at our estimates"));
        let rm = line(&out, &format!("mean{i}"));
        let rs = line(&out, &format!("sd{i}"));
        for k in 0..3 {
            close(preds[k].0, rm[k], 1e-8, &format!("{what}: prediction {k}"));
            // DiceKriging's sd includes the nugget variance; sdoe's standard
            // error is that of the mean (the nugget enters the prediction
            // interval).
            close(preds[k].1.powi(2) + g.tau2, rs[k].powi(2), 1e-6, &format!("{what}: prediction variance {k}"));
        }
        let rl = line(&out, &format!("loo{i}"));
        for k in 0..rl.len() {
            close(g.loo[k], rl[k], 1e-7, &format!("{what}: leave-one-out {k}"));
        }
    }
}

/// Distinct design points of a preview (first factor, actual units).
fn support(e: &mut sdoe::Engine, method_opts: Value) -> Vec<(f64, usize)> {
    let g = call(e, "design.preview", method_opts);
    let mut pts: Vec<(f64, usize)> = Vec::new();
    for r in g["table"]["rows"].as_array().unwrap() {
        let v: f64 = r[2].as_str().unwrap().parse().unwrap();
        match pts.iter_mut().find(|(x, _)| (x - v).abs() < 1e-3 * v.abs().max(1.0)) {
            Some(p) => p.1 += 1,
            None => pts.push((v, 1)),
        }
    }
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    pts
}

#[test]
fn locally_optimal_designs_match_known_optima() {
    // Exponential decay a exp(-k t) on [0, 10]: points 0 and 1/k (Box and
    // Lucas, 1959), equally replicated.
    let mut p = project(vec![cont(1, 0.0, 10.0)]);
    p["factors"][0]["name"] = json!("Time");
    p["factors"][0]["symbol"] = json!("T");
    let mut e = engine_with_project(&p);
    let s = support(&mut e, json!({"method": "nonlinear_optimal", "options": {"formula": "a * exp(-k * Time)", "guesses": "a = 10, k = 0.3", "runs": 6}}));
    assert_eq!(s.len(), 2, "{s:?}");
    assert!(s[0].0.abs() < 1e-4 && (s[1].0 - 1.0 / 0.3).abs() < 1e-4, "{s:?}");
    assert_eq!((s[0].1, s[1].1), (3, 3));
    // Michaelis-Menten V S / (K + S) on [0, 100]: points K Smax / (2K + Smax)
    // and Smax.
    let mut p = project(vec![cont(1, 0.0, 100.0)]);
    p["factors"][0]["name"] = json!("S");
    p["factors"][0]["symbol"] = json!("S");
    let mut e = engine_with_project(&p);
    let s = support(&mut e, json!({"method": "nonlinear_optimal", "options": {"formula": "V * S / (K + S)", "guesses": "V = 10; K = 20", "runs": 2}}));
    assert_eq!(s.len(), 2, "{s:?}");
    assert!((s[0].0 - 2000.0 / 140.0).abs() < 1e-3 && (s[1].0 - 100.0).abs() < 1e-6, "{s:?}");
    assert!(call_err(&mut e, "design.preview", json!({"method": "nonlinear_optimal", "options": {"formula": "V * S / (K + S)", "guesses": "V = 10"}})).contains("give a guess for K"));
}
