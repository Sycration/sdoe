//! Generalised linear models against R: `glm()` for the binomial (logit and
//! probit, with trials), Poisson, quasi-Poisson and gamma (log) models and
//! `MASS::glm.nb()` for the negative binomial. Reference values from R
//! 4.x with `glm.control(epsilon = 1e-14, maxit = 200)`.

mod common;
use common::*;
use sdoe::Engine;
use serde_json::{Value, json};

const A: [f64; 12] = [-1.0, -1.0, -1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
const B: [f64; 12] = [-1.0, 1.0, -0.5, 0.5, -1.0, 1.0, -0.5, 0.5, -1.0, 1.0, -0.5, 0.5];
const TRIALS: [f64; 12] = [20.0, 25.0, 30.0, 20.0, 22.0, 24.0, 26.0, 28.0, 20.0, 21.0, 23.0, 25.0];
const SUCC: [f64; 12] = [3.0, 10.0, 9.0, 12.0, 8.0, 15.0, 12.0, 20.0, 12.0, 16.0, 15.0, 22.0];
const COUNT: [f64; 12] = [2.0, 5.0, 3.0, 9.0, 4.0, 7.0, 6.0, 12.0, 9.0, 14.0, 10.0, 25.0];
const GAMMA: [f64; 12] = [1.2, 2.5, 1.9, 3.8, 2.2, 3.1, 2.9, 4.4, 3.5, 5.2, 4.1, 6.3];

/// Responses: 10 successes, 11 trials, 12 counts, 13 gamma.
fn engine() -> Engine {
    let runs: Vec<Value> = (0..12)
        .map(|i| {
            json!({"id": 100 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "x", "status": "done",
                   "settings": {"1": A[i], "2": B[i]},
                   "responses": {"10": SUCC[i], "11": TRIALS[i], "12": COUNT[i], "13": GAMMA[i]}, "note": ""})
        })
        .collect();
    let resp = |id: u64, name: &str| json!({"id": id, "name": name, "units": "", "goal": "none", "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0});
    let mut pj = project(vec![cont(1, -1.0, 1.0), cont(2, -1.0, 1.0)]);
    pj["runs"] = json!(runs);
    pj["responses"] = json!([resp(10, "Successes"), resp(11, "Trials"), resp(12, "Count"), resp(13, "Time")]);
    let mut e = engine_with_project(&pj);
    for r in ["10", "12", "13"] {
        call(&mut e, "model.set", json!({"response": r, "formula": "A + B + A*B"}));
    }
    e
}

fn close(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol * b.abs().max(1e-3), "{what}: {a} vs R {b}");
}

/// Coefficients (intercept, A, B, A:B), standard errors, deviance, null
/// deviance, AIC (NaN to skip) and the drop1 statistic of A:B.
struct Ref {
    coef: [f64; 4],
    se: [f64; 4],
    dev: f64,
    null: f64,
    aic: f64,
    stat_ab: f64,
}

fn check(e: &mut Engine, rid: u64, r: &Ref, name: &str) {
    let f = sdoe::results::fit_for(&e.project, rid).unwrap();
    let g = f.glm.as_ref().expect("a GLM fit");
    for i in 0..4 {
        close(f.coef[i], r.coef[i], 1e-7, &format!("{name} coefficient {i}"));
        close(f.se[i], r.se[i], 1e-6, &format!("{name} se {i}"));
    }
    close(f.sse, r.dev, 1e-8, &format!("{name} deviance"));
    if r.null.is_finite() {
        close(g.null_deviance, r.null, 1e-8, &format!("{name} null deviance"));
    }
    if r.aic.is_finite() {
        let k = sdoe::model::glm::parameter_count(&g.family, f.rank);
        close(-2.0 * g.loglik + 2.0 * k, r.aic, 1e-8, &format!("{name} AIC"));
    }
    let ab = f.anova.iter().find(|a| a.source == "A*B").unwrap();
    close(ab.f, r.stat_ab, 1e-5, &format!("{name} A*B test"));
}

#[test]
fn binomial_with_trials_logit_and_probit() {
    let mut e = engine();
    call(&mut e, "model.set", json!({"response": "10", "distribution": "Binomial", "trials": "11"}));
    let r = Ref {
        coef: [0.2003274952276390, 0.8270093985189809, 0.6372191854766978, -0.0333988319585133],
        se: [0.129848775110577, 0.165504898526134, 0.169052337970702, 0.214360171339605],
        dev: 8.05675674190603,
        null: 49.5171477251801,
        aic: 57.0994110465371,
        stat_ab: 0.02427111682393,
    };
    check(&mut e, 10, &r, "binomial logit");
    call(&mut e, "model.set", json!({"response": "10", "link": "Probit"}));
    let r = Ref {
        coef: [0.1204813470499330, 0.5065363260629315, 0.3878562300651772, -0.0310632151874712],
        se: [0.0783320531407970, 0.0988974694561197, 0.1017651095830159, 0.1281054442000482],
        dev: 8.06435080426697,
        null: 49.5171477251801,
        aic: 57.1070051088981,
        stat_ab: 0.05908535211791,
    };
    check(&mut e, 10, &r, "binomial probit");
    // The tables: z statistics, a deviance table with chi-square tests.
    let fit = call(&mut e, "analysis.fit", json!({"response": "10"}));
    assert_eq!(fit["coefficients"]["columns"][3], json!("z"));
    assert_eq!(fit["anova"]["columns"], json!(["Source", "Deviance", "df", "Chi-square", "p"]));
    let stats: Vec<String> = fit["stats"].as_array().unwrap().iter().map(|s| s[0].as_str().unwrap().to_string()).collect();
    assert!(stats.contains(&"Deviance R²".to_string()), "{stats:?}");
}

#[test]
fn poisson_quasi_poisson_and_gamma() {
    let mut e = engine();
    call(&mut e, "model.set", json!({"response": "12", "distribution": "Poisson"}));
    let r = Ref {
        coef: [2.0166580127068729, 0.6002215632891468, 0.4061164141126918, -0.0726490833432994],
        se: [0.114469644687810, 0.136276572270960, 0.143341351441583, 0.170715884962540],
        dev: 11.6157480581241,
        null: 43.0709166998915,
        aic: 65.5858996227565,
        stat_ab: 0.1821488269756,
    };
    check(&mut e, 12, &r, "poisson");
    call(&mut e, "model.set", json!({"response": "12", "quasi": true}));
    let r = Ref {
        coef: [2.0166580127068729, 0.6002215632891468, 0.4061164141126918, -0.0726490833432994],
        se: [0.142473519880881, 0.169615298288880, 0.178408406351413, 0.212479850850649],
        dev: 11.6157480581241,
        null: 43.0709166998915,
        aic: f64::NAN,
        stat_ab: 0.12545,
    };
    check(&mut e, 12, &r, "quasi-poisson");
    let fit = call(&mut e, "analysis.fit", json!({"response": "12"}));
    assert_eq!(fit["coefficients"]["columns"][3], json!("t"));
    call(&mut e, "model.set", json!({"response": "13", "distribution": "Gamma"}));
    let r = Ref {
        coef: [1.159565475189917, 0.373120218114925, 0.315450524667660, -0.101851541737733],
        se: [0.0681517089739754, 0.0834684560424485, 0.0862058507162797, 0.1055801735487125],
        dev: 0.440371019487279,
        null: 2.15723493606981,
        aic: 31.8565850856341,
        stat_ab: 0.86306,
    };
    check(&mut e, 13, &r, "gamma");
}

#[test]
fn negative_binomial_matches_mass() {
    let mut e = engine();
    call(&mut e, "model.set", json!({"response": "12", "distribution": "Negative binomial"}));
    let f = sdoe::results::fit_for(&e.project, 12).unwrap();
    let g = f.glm.as_ref().unwrap();
    close(g.theta, 41.4592522445606, 1e-5, "theta");
    let coef = [2.0158033285120061, 0.5967806186457478, 0.4183043223969511, -0.0748782976229726];
    let se = [0.123153801523207, 0.148193363806763, 0.154708024314086, 0.186225013848015];
    for i in 0..4 {
        close(f.coef[i], coef[i], 1e-6, &format!("coefficient {i}"));
        close(f.se[i], se[i], 1e-5, &format!("se {i}"));
    }
    close(f.sse, 8.9249884274501, 1e-6, "deviance");
    close(g.loglik, -28.5716231934684, 1e-8, "log-likelihood");
}

#[test]
fn special_functions_match_r() {
    close(sdoe::stats::digamma(0.3), -3.5025242222001323, 1e-13, "digamma(0.3)");
    close(sdoe::stats::digamma(7.5), 1.9467574842460871, 1e-13, "digamma(7.5)");
    close(sdoe::stats::trigamma(0.3), 12.245364546107732, 1e-12, "trigamma(0.3)");
    close(sdoe::stats::trigamma(7.5), 0.14261589669670383, 1e-12, "trigamma(7.5)");
    close(sdoe::stats::chisq_sf(3.2, 2.0), 0.20189651799465538, 1e-12, "pchisq");
    close(sdoe::stats::normal_two_sided_p(1.7), 0.089130925517086082, 1e-12, "2 pnorm");
}

#[test]
fn predictions_use_intervals_on_the_link_scale() {
    let mut e = engine();
    call(&mut e, "model.set", json!({"response": "10", "distribution": "Binomial", "trials": "11"}));
    call(&mut e, "model.set", json!({"response": "13", "distribution": "Gamma"}));
    // R: predict(type = "link", se.fit = TRUE), mapped with plogis / exp;
    // normal quantile for the binomial, t (8 df) for the gamma.
    let pr = call(&mut e, "analysis.predict", json!({"response": "10", "values": {"1": "0.5", "2": "-0.3"}}));
    let num = |v: &Value| v.as_str().unwrap().parse::<f64>().unwrap();
    close(num(&pr["y"]), 0.605318645346684, 1e-5, "binomial y");
    close(num(&pr["ci"][0]), 0.526832122049479, 1e-4, "binomial ci low");
    close(num(&pr["ci"][1]), 0.678725489909019, 1e-4, "binomial ci high");
    let pr = call(&mut e, "analysis.predict", json!({"response": "13", "values": {"1": "0.5", "2": "-0.3"}}));
    close(num(&pr["y"]), 3.5493630260552, 1e-5, "gamma y");
    close(num(&pr["ci"][0]), 2.91439294448937, 1e-4, "gamma ci low");
    close(num(&pr["ci"][1]), 4.32267649925122, 1e-4, "gamma ci high");
    // The equations: link scale and solved form; the solved form gives the
    // prediction.
    let eq = call(&mut e, "analysis.equation", json!({"response": "10", "units": "actual"}));
    let text = eq["text"].as_str().unwrap();
    assert!(text.starts_with("logit(Successes) = "), "{text}");
    assert!(text.contains("Successes = 1/(1 + exp(-("), "{text}");
    let py = call(&mut e, "analysis.equation", json!({"response": "10", "units": "actual", "syntax": "python"}))["text"].as_str().unwrap().to_string();
    assert!(py.starts_with("import math\nSuccesses = 1/(1 + math.exp(-("), "{py}");
    // The solved form at A = 0.5, B = -0.3 reproduces the prediction.
    let f = sdoe::results::fit_for(&e.project, 10).unwrap();
    let eta = f.coef[0] + 0.5 * f.coef[1] - 0.3 * f.coef[2] - 0.15 * f.coef[3];
    close(1.0 / (1.0 + (-eta).exp()), 0.605318645346684, 1e-7, "solved form");
}

/// Penalised log-likelihood of a logistic (or Poisson, log link) model:
/// l(beta) + log det(X'WX) / 2.
fn penalised(x: &[[f64; 2]], y: &[f64], b: [f64; 2], poisson: bool) -> f64 {
    let mut ll = 0.0;
    let mut g = [[0.0; 2]; 2];
    for (xi, &yi) in x.iter().zip(y) {
        let eta = b[0] * xi[0] + b[1] * xi[1];
        let (l, w) = if poisson {
            let mu = eta.exp();
            (yi * eta - mu, mu)
        } else {
            let p = 1.0 / (1.0 + (-eta).exp());
            (yi * p.ln() + (1.0 - yi) * (1.0 - p).ln(), p * (1.0 - p))
        };
        ll += l;
        for a in 0..2 {
            for c in 0..2 {
                g[a][c] += w * xi[a] * xi[c];
            }
        }
    }
    ll + 0.5 * (g[0][0] * g[1][1] - g[0][1] * g[1][0]).ln()
}

#[test]
fn firth_correction_maximises_the_penalised_likelihood() {
    // Completely separated binary data: y = 1 exactly where A > 0.
    let a = [-1.0, -0.6, -0.2, 0.2, 0.6, 1.0, -0.8, 0.8];
    let y = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
    let counts = [0.0, 1.0, 0.0, 2.0, 1.0, 4.0, 0.0, 3.0];
    let runs: Vec<Value> = (0..8)
        .map(|i| json!({"id": 100 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "x", "status": "done",
                        "settings": {"1": a[i]}, "responses": {"10": y[i], "12": counts[i]}, "note": ""}))
        .collect();
    let resp = |id: u64| json!({"id": id, "name": format!("R{id}"), "units": "", "goal": "none", "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0});
    let mut pj = project(vec![cont(1, -1.0, 1.0)]);
    pj["runs"] = json!(runs);
    pj["responses"] = json!([resp(10), resp(12)]);
    let mut e = engine_with_project(&pj);
    call(&mut e, "model.set", json!({"response": "10", "formula": "A", "distribution": "Binomial"}));
    let fit = call(&mut e, "analysis.fit", json!({"response": "10"}));
    assert!(fit["warnings"].to_string().contains("separation"), "{}", fit["warnings"]);
    call(&mut e, "model.set", json!({"response": "10", "firth": true}));
    let fit = call(&mut e, "analysis.fit", json!({"response": "10"}));
    assert!(!fit["warnings"].to_string().contains("separation"), "{}", fit["warnings"]);
    let x: Vec<[f64; 2]> = a.iter().map(|&v| [1.0, v]).collect();
    for (rid, ys, poisson) in [(10u64, y.to_vec(), false), (12, counts.to_vec(), true)] {
        if poisson {
            call(&mut e, "model.set", json!({"response": "12", "formula": "A", "distribution": "Poisson", "firth": true}));
        }
        let f = sdoe::results::fit_for(&e.project, rid).unwrap();
        let b = [f.coef[0], f.coef[1]];
        assert!(b.iter().all(|v| v.is_finite() && v.abs() < 20.0), "{b:?}");
        // Central differences of the penalised log-likelihood vanish.
        let h = 1e-5;
        for j in 0..2 {
            let (mut up, mut dn) = (b, b);
            up[j] += h;
            dn[j] -= h;
            let grad = (penalised(&x, &ys, up, poisson) - penalised(&x, &ys, dn, poisson)) / (2.0 * h);
            assert!(grad.abs() < 1e-6, "rid {rid}: gradient {j} = {grad} at {b:?}");
        }
    }
    // Errors for unsupported combinations.
    let err = call_err(&mut e, "model.set", json!({"response": "10", "link": "Probit"}));
    assert!(err.contains("Firth"), "{err}");
    let err = call_err(&mut e, "model.set", json!({"response": "12", "transform": "Ln"}));
    assert!(err.contains("normal distribution"), "{err}");
}

/// Firth fits against brglm2 (`method = brglmFit, type = "AS_mean"`).
#[test]
fn firth_correction_matches_brglm2() {
    let a = [-1.0, -0.6, -0.2, 0.2, 0.6, 1.0, -0.8, 0.8];
    let y = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
    let counts = [0.0, 1.0, 0.0, 2.0, 1.0, 4.0, 0.0, 3.0];
    let runs: Vec<Value> = (0..8)
        .map(|i| json!({"id": 100 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "x", "status": "done",
                        "settings": {"1": a[i]}, "responses": {"10": y[i], "12": counts[i]}, "note": ""}))
        .collect();
    let resp = |id: u64| json!({"id": id, "name": format!("R{id}"), "units": "", "goal": "none", "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0});
    let mut pj = project(vec![cont(1, -1.0, 1.0)]);
    pj["runs"] = json!(runs);
    pj["responses"] = json!([resp(10), resp(12)]);
    let mut e = engine_with_project(&pj);
    call(&mut e, "model.set", json!({"response": "10", "formula": "A", "distribution": "Binomial", "firth": true}));
    call(&mut e, "model.set", json!({"response": "12", "formula": "A", "distribution": "Poisson", "firth": true}));
    for (rid, coef, se, dev) in [
        (10u64, [0.0, 3.21374167676184], [1.06620925994724, 1.97395332522845], 2.68560529611681),
        (12, [-0.0509155101202977, 1.4146435684255612], [0.436010841457646, 0.560984641531743], 4.33560603526648),
    ] {
        let f = sdoe::results::fit_for(&e.project, rid).unwrap();
        for i in 0..2 {
            assert!((f.coef[i] - coef[i]).abs() <= 1e-7 * coef[i].abs().max(1.0), "{rid} coef {i}: {} vs {}", f.coef[i], coef[i]);
            close(f.se[i], se[i], 1e-6, &format!("{rid} se {i}"));
        }
        close(f.sse, dev, 1e-8, &format!("{rid} deviance"));
    }
    // Binomial with trials and an interaction, with the deviance tests of
    // drop1() on the brglm2 fit.
    let mut e = engine();
    call(&mut e, "model.set", json!({"response": "10", "distribution": "Binomial", "trials": "11", "firth": true}));
    let r = Ref {
        coef: [0.1966471743264784, 0.8106355273211461, 0.6255761045125803, -0.0332209739854127],
        se: [0.129415922220998, 0.164811286988843, 0.168461785796081, 0.213470529784817],
        dev: 8.0702820314429,
        null: f64::NAN,
        aic: f64::NAN,
        stat_ab: 0.017315673834,
    };
    check(&mut e, 10, &r, "firth binomial");
    let f = sdoe::results::fit_for(&e.project, 10).unwrap();
    close(f.anova.iter().find(|a| a.source == "A").unwrap().f, 27.214956766927, 1e-6, "firth A test");
}
