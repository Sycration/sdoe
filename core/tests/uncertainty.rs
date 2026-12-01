//! Prediction uncertainty: probabilities of meeting the goals against R,
//! profiler bands against the prediction intervals, and the Monte Carlo
//! simulation against the distributions it samples.

mod common;
use common::*;
use sdoe::Engine;
use serde_json::{Value, json};

/// Two continuous factors on a 3 x 3 grid with 3 centre runs, and positive
/// responses that differ in transform, distribution and goal.
fn transforms_project() -> Engine {
    let mut rng = sdoe::rng::Rng::new(17);
    let mut runs = Vec::new();
    let mut pts: Vec<(f64, f64)> = (0..9).map(|i| ((i % 3) as f64 - 1.0, (i / 3) as f64 - 1.0)).collect();
    pts.extend([(0.0, 0.0); 3]);
    for (i, &(a, b)) in pts.iter().enumerate() {
        let base = 0.5 + 0.3 * a - 0.2 * b + 0.1 * a * b;
        let mut resp = serde_json::Map::new();
        for (k, id) in [51, 52, 53, 54, 55, 56].iter().enumerate() {
            let y = (base + 0.12 * rng.normal() + 0.05 * k as f64).exp() * (1.0 + k as f64);
            resp.insert(id.to_string(), json!(y));
        }
        runs.push(json!({"id": 100 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "x", "status": "done",
            "settings": {"1": 20.0 + 10.0 * a, "2": 5.0 + 2.0 * b}, "responses": resp, "note": ""}));
    }
    let goal = |id: u64, name: &str, goal: &str, lower: Value, target: Value, upper: Value| {
        json!({"id": id, "name": name, "units": "", "goal": goal, "lower": lower, "target": target, "upper": upper, "weight": 1.0, "importance": 3.0})
    };
    let mut pj = project(vec![cont(1, 10.0, 30.0), cont(2, 3.0, 7.0)]);
    pj["runs"] = json!(runs);
    pj["responses"] = json!([
        goal(51, "Plain", "maximize", json!(1.5), Value::Null, json!(2.5)),
        goal(52, "Logged", "target", json!(3.0), json!(3.4), json!(3.9)),
        goal(53, "Inverted", "minimize", json!(3.0), Value::Null, json!(5.2)),
        goal(54, "Rooted", "in_range", json!(6.0), Value::Null, json!(7.5)),
        goal(55, "Powered", "maximize", json!(8.0), Value::Null, json!(10.0)),
        goal(56, "Gamma", "minimize", json!(9.0), Value::Null, json!(11.5)),
    ]);
    let mut e = engine_with_project(&pj);
    let f = "A + B + A*B";
    call(&mut e, "model.set", json!({"response": "51", "formula": f}));
    call(&mut e, "model.set", json!({"response": "52", "formula": f, "transform": "ln"}));
    call(&mut e, "model.set", json!({"response": "53", "formula": f, "transform": "inverse"}));
    call(&mut e, "model.set", json!({"response": "54", "formula": f, "transform": "sqrt"}));
    call(&mut e, "model.set", json!({"response": "55", "formula": f, "transform": "power -0.5"}));
    call(&mut e, "model.set", json!({"response": "56", "formula": f, "distribution": "Gamma"}));
    e
}

/// Runs the R export and checks that every response agrees, including the
/// probability of meeting its goal.
fn agrees_in_r(e: &mut Engine, name: &str, responses: usize, goals: usize) {
    let text = call(e, "export.r", json!({}))["text"].as_str().unwrap().to_string();
    assert_eq!(text.matches("goal = c(").count(), goals, "every response with a goal gets it");
    if !std::process::Command::new("Rscript").arg("--version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("Rscript not found; R export checks skipped");
        return;
    }
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.R"));
    std::fs::write(&path, &text).unwrap();
    let out = std::process::Command::new("Rscript").arg(&path).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.status.success(), "{name}: R failed ({})\n{}", path.display(), String::from_utf8_lossy(&out.stderr));
    assert!(!stdout.contains("differ from sdoe"), "{name}: {}\n{stdout}", path.display());
    let agree = stdout.lines().filter(|l| l.contains("values agree with sdoe") && !l.starts_with("Design evaluation") && !l.starts_with("Constraints")).count();
    assert_eq!(agree, responses, "{name}: {}\n{stdout}", path.display());
    assert_eq!(stdout.matches("p_goal").count(), goals, "{name}: p_goal printed for each goal\n{stdout}");
}

#[test]
fn goal_probabilities_of_transformed_and_gamma_responses_agree_with_r() {
    let mut e = transforms_project();
    agrees_in_r(&mut e, "goal_transforms", 6, 6);
}

/// An example project with new goal limits (lower, upper) for some
/// responses, near the predictions at the centre so that the probabilities
/// are far from 0 and 1.
fn with_limits(file: &str, limits: &[(u64, f64, f64)]) -> Engine {
    let mut pj: Value = serde_json::from_str(&example_text(file)).unwrap();
    for r in pj["responses"].as_array_mut().unwrap() {
        if let Some(&(_, lo, hi)) = limits.iter().find(|l| r["id"] == json!(l.0)) {
            r["lower"] = json!(lo);
            r["upper"] = json!(hi);
            r["target"] = json!((lo + hi) / 2.0);
        }
    }
    engine_with_project(&pj)
}

#[test]
fn goal_probabilities_of_count_and_binomial_responses_agree_with_r() {
    let mut e = with_limits("bio-germination-binomial-data.sdoe", &[(4, 0.7, 0.95)]);
    agrees_in_r(&mut e, "goal_binomial", 2, 1);
    let mut e = with_limits("mfg-solder-defects-counts-data.sdoe", &[(4, 2.0, 7.0)]);
    agrees_in_r(&mut e, "goal_negbin", 1, 1);
    call(&mut e, "model.set", json!({"response": "4", "distribution": "Poisson"}));
    agrees_in_r(&mut e, "goal_poisson", 1, 1);
}

#[test]
fn goal_probability_of_a_mixed_model_agrees_with_r() {
    let mut e = with_limits("mfg-coating-splitplot-data.sdoe", &[(5, 80.0, 100.0), (6, 86.0, 88.5)]);
    agrees_in_r(&mut e, "goal_mixed", 2, 2);
}

/// Index of a column of a result table.
fn col(t: &Value, name: &str) -> usize {
    t["columns"].as_array().unwrap().iter().position(|c| c == name).unwrap_or_else(|| panic!("no column {name}"))
}

fn num(v: &Value) -> f64 {
    v.as_str().map(|s| s.parse().unwrap()).or_else(|| v.as_f64()).unwrap()
}

#[test]
fn profiler_bands_are_the_intervals_of_the_prediction() {
    let mut e = transforms_project();
    let values = json!({"1": "20", "2": "5"});
    for (band, key) in [("ci", "ci"), ("pi", "pi")] {
        let r = call(&mut e, "analysis.plot", json!({"response": "52", "kind": "profiler", "values": values, "band": band}));
        let plot = &r["plots"][0];
        let s = plot["series"].as_array().unwrap().iter().find(|s| s["kind"] == json!("band")).expect("a band");
        // The sweep of A has 41 points from 10 to 30: the centre is the 21st.
        assert_eq!(s["x"][20].as_f64().unwrap(), 20.0);
        let pred = call(&mut e, "analysis.predict", json!({"response": "52", "values": values}));
        let (lo, hi) = (s["y"][20].as_f64().unwrap(), s["y2"][20].as_f64().unwrap());
        assert!((lo - num(&pred[key][0])).abs() < 1e-4 * lo && (hi - num(&pred[key][1])).abs() < 1e-4 * hi, "{band}: {lo} {hi} {pred}");
    }
    let r = call(&mut e, "analysis.plot", json!({"response": "52", "kind": "profiler", "values": values, "band": "none"}));
    assert!(!r["plots"][0]["series"].as_array().unwrap().iter().any(|s| s["kind"] == json!("band")));
    // A GLM has no prediction interval, so no prediction band.
    let r = call(&mut e, "analysis.plot", json!({"response": "56", "kind": "profiler", "values": values, "band": "pi"}));
    assert!(!r["plots"][0]["series"].as_array().unwrap().iter().any(|s| s["kind"] == json!("band")));
    assert!(call_err(&mut e, "analysis.plot", json!({"response": "52", "kind": "profiler", "values": values, "band": "wide"})).contains("band"));

    // The optimiser's profile: bands on the response rows, not on the
    // desirability row, and a table of the intervals and probabilities.
    let opt = call(&mut e, "optimize.run", json!({}));
    let sol = &opt["solutions"][0];
    let prof = call(&mut e, "optimize.profile", json!({"values": sol["values"], "band": "pi"}));
    let rows = prof["rows"].as_array().unwrap();
    assert!(rows[1][0]["series"].as_array().unwrap().iter().any(|s| s["kind"] == json!("band")));
    assert!(!rows.last().unwrap()[0]["series"].as_array().unwrap().iter().any(|s| s["kind"] == json!("band")));
    let t = &prof["uncertainty"];
    let pcol = col(t, "P(within limits)");
    let product: f64 = t["rows"].as_array().unwrap().iter().map(|r| num(&r[pcol])).product();
    assert!((product - prof["p_all"].as_f64().unwrap()).abs() < 1e-3, "{product} {}", prof["p_all"]);
    // Both at the setting as listed.
    assert_eq!(sol["p_all"], prof["p_all"]);
    let row = &opt["table"]["rows"][0];
    assert!((num(&row[col(&opt["table"], "P(all goals)")]) - sol["p_all"].as_f64().unwrap()).abs() < 1e-4);
    // The table's prediction interval is the one of analysis.predict for a
    // model without blocks.
    let pred = call(&mut e, "analysis.predict", json!({"response": "52", "values": sol["values"]}));
    let pi = t["rows"][1][col(t, "95% PI")].as_str().unwrap().to_string();
    assert_eq!(pi, format!("{} to {}", pred["pi"][0].as_str().unwrap(), pred["pi"][1].as_str().unwrap()));
}

#[test]
fn goal_probability_of_a_plain_model_is_the_t_probability() {
    let mut e = transforms_project();
    let values = json!({"1": "25", "2": "4"});
    let f = sdoe::results::fit_for(&e.project, 51).unwrap();
    let pt = sdoe::analysis::point_from_json(&e.project, Some(&values)).unwrap();
    let pr = f.predict_point(&pt, 0.05).unwrap();
    let s = (pr.se_fit * pr.se_fit + f.mse).sqrt();
    let want = 1.0 - sdoe::stats::t_cdf((1.5 - pr.y_t) / s, f.df_resid);
    let prof = call(&mut e, "optimize.profile", json!({"values": values}));
    let got = num(&prof["uncertainty"]["rows"][0][4]);
    assert!((got - want).abs() < 1e-4, "{got} {want}");
}

/// One continuous factor with y = 10 + 3 x (coded) + noise, maximised above 9.
fn line_project() -> Engine {
    let mut rng = sdoe::rng::Rng::new(5);
    let runs: Vec<Value> = (0..15)
        .map(|i| {
            let x = -1.0 + 2.0 * (i % 5) as f64 / 4.0;
            json!({"id": 100 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "x", "status": "done",
                "settings": {"1": 50.0 + 10.0 * x}, "responses": {"50": 10.0 + 3.0 * x + 0.5 * rng.normal()}, "note": ""})
        })
        .collect();
    let mut pj = project(vec![cont(1, 40.0, 60.0)]);
    pj["runs"] = json!(runs);
    pj["responses"] = json!([{"id": 50, "name": "Y", "units": "", "goal": "maximize", "lower": 9.0, "target": null, "upper": 14.0, "weight": 1.0, "importance": 3.0}]);
    let mut e = engine_with_project(&pj);
    call(&mut e, "model.set", json!({"response": "50", "formula": "A"}));
    e
}

fn sim_row(r: &Value, name: &str) -> Vec<f64> {
    let t = &r["table"];
    let row = t["rows"].as_array().unwrap().iter().find(|row| row[0] == json!(name)).unwrap();
    row.as_array().unwrap()[1..].iter().map(num).collect()
}

#[test]
fn simulation_reproduces_the_distributions_it_samples() {
    let mut e = line_project();
    let f = sdoe::results::fit_for(&e.project, 50).unwrap();
    let (b0, b1) = (f.coef[0], f.coef[1]);
    let s = f.mse.sqrt();
    let n: f64 = 20000.0;
    let at = json!({"1": "50"});
    let pt = sdoe::analysis::point_from_json(&e.project, Some(&at)).unwrap();
    let se = f.predict_point(&pt, 0.05).unwrap().se_fit;
    // Run-to-run variation only: normal around the prediction with the
    // residual SD.
    let r = call(&mut e, "optimize.simulate", json!({"values": at, "sd": {}, "coefficients": false, "error": true, "runs": 20000}));
    let y = sim_row(&r, "Y");
    assert!((y[0] - b0).abs() < 4.0 * s / n.sqrt(), "mean {} {b0}", y[0]);
    assert!((y[1] / s - 1.0).abs() < 0.03, "sd {} {s}", y[1]);
    let outside = 100.0 * sdoe::stats::normal_cdf((9.0 - b0) / s);
    assert!((y[5] - outside).abs() < 4.0 * (outside * (100.0 - outside) / n).sqrt() + 0.01, "outside {} {outside}", y[5]);
    // Coefficient uncertainty only: multivariate t with the residual df.
    let r = call(&mut e, "optimize.simulate", json!({"values": at, "coefficients": true, "error": false}));
    let y = sim_row(&r, "Y");
    let df = f.df_resid;
    let want = se * (df / (df - 2.0)).sqrt();
    assert!((y[1] / want - 1.0).abs() < 0.05, "sd {} {want}", y[1]);
    // Factor variation only: an SD of 2 in actual units is 0.2 coded, so
    // the response varies with SD 0.2 |b1|.
    let r = call(&mut e, "optimize.simulate", json!({"values": at, "sd": {"1": "2"}, "coefficients": false, "error": false}));
    let y = sim_row(&r, "Y");
    assert!((y[1] / (0.2 * b1.abs()) - 1.0).abs() < 0.05, "sd {} {}", y[1], 0.2 * b1.abs());
    // The same seed gives the same runs; the settings were stored.
    let again = call(&mut e, "optimize.simulate", json!({"values": at}));
    assert_eq!(again["table"], r["table"]);
    let other = call(&mut e, "optimize.simulate", json!({"values": at, "seed": 2}));
    assert_ne!(other["table"], r["table"]);
    let sim = &call(&mut e, "optimize.get", json!({}))["simulation"];
    assert_eq!(sim["factors"][0]["sd"], json!("2"));
    assert_eq!(sim["coefficients"], json!(false));
    assert_eq!(sim["error"], json!(false));
    let saved = call(&mut e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    let mut e2 = engine_with_text(&saved);
    assert_eq!(call(&mut e2, "optimize.get", json!({}))["simulation"], *sim);
    // An optimisation keeps the simulation settings.
    call(&mut e, "optimize.run", json!({"env": {}, "fixed": {}}));
    assert_eq!(call(&mut e, "optimize.get", json!({}))["simulation"], *sim);
    // The desirability row and the histograms.
    let d = sim_row(&r, "Desirability");
    assert!(d[0] > 0.0 && d[0] <= 1.0);
    assert_eq!(r["plots"].as_array().unwrap().len(), 2);
    // Invalid settings.
    assert!(call_err(&mut e, "optimize.simulate", json!({"values": at, "sd": {"1": "-1"}})).contains("0 or more"));
    assert!(call_err(&mut e, "optimize.simulate", json!({"values": at, "runs": 5})).contains("runs"));
}

#[test]
fn simulation_of_count_runs_has_the_family_variance() {
    let mut e = engine_with_example("mfg-solder-defects-counts-data.sdoe");
    call(&mut e, "model.set", json!({"response": "4", "distribution": "Poisson"}));
    let opt = call(&mut e, "optimize.run", json!({}));
    let values = &opt["solutions"][0]["values"];
    let f = sdoe::results::fit_for(&e.project, 4).unwrap();
    let pt = sdoe::analysis::point_from_json(&e.project, Some(values)).unwrap();
    let mu = f.predict_point(&pt, 0.05).unwrap().y;
    let r = call(&mut e, "optimize.simulate", json!({"values": values, "sd": {}, "coefficients": false, "error": true, "runs": 40000}));
    let y = sim_row(&r, "Defects");
    assert!((y[0] - mu).abs() < 4.0 * (mu / 40000.0).sqrt(), "mean {} {mu}", y[0]);
    assert!((y[1] * y[1] / mu - 1.0).abs() < 0.05, "variance {} {mu}", y[1] * y[1]);
    // Every simulated count is a whole number.
    assert_eq!(y[2].fract(), 0.0);
    assert_eq!(y[3].fract(), 0.0);
}

#[test]
fn robust_profiles_have_no_bands_but_probabilities() {
    let mut e = Engine::new();
    call(&mut e, "project.example", json!({"name": "reactor"}));
    let info = call(&mut e, "optimize.get", json!({}));
    let Some(env) = info["env"].as_array().and_then(|v| v.first()).cloned() else { return };
    let id = env["id"].as_str().unwrap().to_string();
    let opt = call(&mut e, "optimize.run", json!({"env": {id.clone(): {"mode": "random"}}}));
    assert_eq!(opt["robust"], json!(true));
    let prof = call(&mut e, "optimize.profile", json!({"values": opt["solutions"][0]["values"], "band": "ci"}));
    for row in prof["rows"].as_array().unwrap() {
        assert!(!row[0]["series"].as_array().unwrap().iter().any(|s| s["kind"] == json!("band")));
    }
    let t = &prof["uncertainty"];
    assert_eq!(t["rows"][0][col(t, "95% CI")], json!("—"));
    assert!(prof["p_all"].as_f64().unwrap() > 0.0);
}
