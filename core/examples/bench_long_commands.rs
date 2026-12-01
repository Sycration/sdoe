//! Times the longest-running engine commands (median of several runs), to
//! compare builds. Run with `cargo run --release --example bench_long_commands`.

use sdoe::Engine;
use serde_json::{Value, json};
use std::time::Instant;

fn conts(n: u64) -> Vec<Value> {
    (1..=n)
        .map(|i| json!({"id": i, "symbol": format!("X{i}"), "name": format!("F{i}"), "units": "", "kind": {"type": "continuous", "low": -1.0, "high": 1.0}, "role": "controlled"}))
        .collect()
}

fn project(factors: Vec<Value>) -> String {
    json!({"format": 1, "title": "t", "notes": "", "factors": factors, "responses": [], "runs": [], "models": {}, "mixture_total": 1.0, "next_id": 1000, "optimize": {"env": {}, "fixed": {}}}).to_string()
}

fn engine(text: &str) -> Engine {
    let mut e = Engine::new();
    let out = e.call("project.open", &json!({ "text": text }).to_string());
    assert!(out.contains("\"ok\":true"), "{out}");
    e
}

fn time(name: &str, reps: usize, mut f: impl FnMut()) {
    let mut t: Vec<f64> = (0..reps)
        .map(|_| {
            let s = Instant::now();
            f();
            s.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    t.sort_by(f64::total_cmp);
    println!("{name:<34} median {:>9.1} ms   min {:>9.1} ms", t[reps / 2], t[0]);
}

fn ok(out: String) {
    assert!(out.contains("\"ok\":true"), "{}", &out[..out.len().min(300)]);
}

fn main() {
    let dir = format!("{}/../examples", env!("CARGO_MANIFEST_DIR"));
    let p7 = project(conts(7));
    time("optimal D 7f quadratic 40 runs", 5, || {
        ok(engine(&p7).call("design.preview", &json!({"method": "optimal", "options": {"model": "quadratic", "runs": 40, "starts": 20}}).to_string()))
    });
    time("optimal I 5f quadratic 30 runs", 5, || {
        let p = project(conts(5));
        ok(engine(&p).call("design.preview", &json!({"method": "optimal", "options": {"model": "quadratic", "runs": 30, "criterion": "I"}}).to_string()))
    });
    let p5 = project(conts(5));
    time("sample size 5f quadratic", 3, || {
        ok(engine(&p5).call("evaluate.sample_size", &json!({"preset": "quadratic"}).to_string()))
    });
    time("sample size 5f quadratic half-width", 3, || {
        ok(engine(&p5).call("evaluate.sample_size", &json!({"preset": "quadratic", "half_width": 1}).to_string()))
    });
    let p27 = project(conts(27));
    time("fractional res III 27 factors", 3, || {
        ok(engine(&p27).call("design.preview", &json!({"method": "fractional_factorial", "options": {"resolution": 3}}).to_string()))
    });
    let p40 = project(conts(40));
    time("fractional res IV 40 factors", 3, || {
        ok(engine(&p40).call("design.preview", &json!({"method": "fractional_factorial", "options": {"resolution": 4}}).to_string()))
    });
    let p8 = project(conts(8));
    time("LHS 8f 500 runs 20000 iterations", 5, || {
        ok(engine(&p8).call("design.preview", &json!({"method": "lhs", "options": {"runs": 500, "iterations": 20000}}).to_string()))
    });
    for ex in ["mfg-injection-molding-robust-data.sdoe", "bio-tablet-formulation-data.sdoe", "chem-degreaser-solvent-blend-data.sdoe"] {
        let path = format!("{dir}/{ex}");
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        time(&format!("optimize.run {}", &ex[..ex.len().min(22)]), 7, || ok(engine(&text).call("optimize.run", &json!({"solutions": 3}).to_string())));
    }
    let text = std::fs::read_to_string(format!("{dir}/bio-bread-ccd-data.sdoe")).unwrap();
    time("model.auto bread", 7, || {
        let mut e = engine(&text);
        let rid = serde_json::from_str::<Value>(&e.call("responses.list", "{}")).unwrap()["result"][0]["id"].clone();
        ok(e.call("model.auto", &json!({"response": rid}).to_string()))
    });
}
