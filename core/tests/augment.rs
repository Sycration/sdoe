//! Classical augmentation: fold-over, complementary fractions, axial points,
//! replicates, new blocks and the fold-over suggestion of the analysis.

mod common;
use common::*;
use sdoe::Engine;
use sdoe::design::augment::find_fraction;
use sdoe::design::designed_non_mixture;
use serde_json::{Value, json};

fn conts(k: u64) -> Vec<Value> {
    (1..=k).map(|i| cont(i, -1.0, 1.0)).collect()
}

/// Applies a design with options, without randomisation.
fn apply(e: &mut Engine, method: &str, options: Value) -> Value {
    let pv = call(e, "design.preview", json!({"method": method, "options": options}));
    call(e, "design.apply", json!({"randomize": false}));
    pv
}

fn notes(pv: &Value) -> String {
    pv["notes"].as_array().unwrap().iter().map(|n| n.as_str().unwrap()).collect::<Vec<_>>().join("\n")
}

/// Resolution of the regular fraction formed by the runs of the project.
fn resolution(e: &Engine) -> usize {
    let p = &e.project;
    let pts: Vec<_> = p.runs.iter().map(|r| p.coded_run(r)).collect();
    find_fraction(p, &pts, &designed_non_mixture(p)).expect("regular fraction").frac.resolution
}

fn block_levels(e: &mut Engine) -> Vec<String> {
    let f = call(e, "factors.list", json!({}));
    let b = f.as_array().unwrap().iter().find(|f| f["role"] == json!("Block")).expect("block factor");
    b["levels"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect()
}

#[test]
fn augment_methods_need_runs() {
    let mut e = engine_with_project(&project(conts(3)));
    let m = call(&mut e, "design.methods", json!({}));
    for id in ["foldover", "complementary_fraction", "axial", "replicate"] {
        let spec = m.as_array().unwrap().iter().find(|x| x["id"] == json!(id)).unwrap();
        assert_eq!(spec["available"], json!(false), "{id}");
        assert_eq!(spec["group"], json!("Augment"));
        let err = call_err(&mut e, "design.preview", json!({"method": id, "options": {}}));
        assert!(err.contains("no runs to augment"), "{id}: {err}");
    }
}

#[test]
fn full_foldover_of_a_resolution_iii_fraction() {
    let mut e = engine_with_project(&project(conts(5)));
    apply(&mut e, "fractional_factorial", json!({"resolution": 3}));
    assert_eq!(e.project.runs.len(), 8);
    assert_eq!(resolution(&e), 3);
    let pv = apply(&mut e, "foldover", json!({}));
    assert_eq!(pv["augment"], json!(true));
    assert_eq!(pv["runs"], json!(8));
    let n = notes(&pv);
    assert!(n.contains("Together with the existing runs: 2^(5-1) fraction, 16 runs, resolution IV."), "{n}");
    assert!(n.contains("The new runs form block 2; the existing runs become block 1."), "{n}");
    assert_eq!(e.project.runs.len(), 16);
    assert_eq!(resolution(&e), 4);
    // A block factor with the existing runs in block 1 and the new runs in 2.
    assert_eq!(block_levels(&mut e), ["1", "2"]);
    let sheet = call(&mut e, "export.csv", json!({}))["text"].as_str().unwrap().to_string();
    let blocks: Vec<&str> = sheet.lines().skip(1).map(|l| l.split(',').nth(9).unwrap()).collect();
    assert_eq!(blocks, [vec!["1"; 8], vec!["2"; 8]].concat(), "{sheet}");
    // Folding over all factors of the resolution IV result repeats it.
    let err = call_err(&mut e, "design.preview", json!({"method": "foldover", "options": {}}));
    assert!(err.contains("repeats the existing runs"), "{err}");
}

#[test]
fn single_factor_foldover_separates_that_factor() {
    let mut e = engine_with_project(&project(conts(5)));
    apply(&mut e, "fractional_factorial", json!({"resolution": 3}));
    // Factor id 1 is A.
    let pv = apply(&mut e, "foldover", json!({"factor": "1", "block": false}));
    let n = notes(&pv);
    assert!(n.starts_with("Fold-over on F1:"), "{n}");
    // A and its interactions are clear of other main effects and two-factor
    // interactions: no alias chain starts with A or contains A*x.
    let chains: Vec<&str> = n.lines().filter(|l| l.starts_with("  ")).map(str::trim).collect();
    assert!(!chains.is_empty());
    for c in &chains {
        let first = c.split(' ').next().unwrap();
        assert!(!(first == "A" || (first.len() == 2 && first.contains('A'))), "{c}");
    }
    // Without a block factor and without the block option, no block factor.
    assert!(call(&mut e, "factors.list", json!({})).as_array().unwrap().iter().all(|f| f["role"] != json!("Block")));
}

#[test]
fn foldover_skips_centre_points() {
    let mut e = engine_with_project(&project(conts(3)));
    apply(&mut e, "fractional_factorial", json!({"runs": "4", "center_points": 2}));
    let pv = call(&mut e, "design.preview", json!({"method": "foldover", "options": {"center_points": 1}}));
    assert_eq!(pv["runs"], json!(5));
    assert!(notes(&pv).contains("2 runs (center points) are their own mirror image"), "{}", notes(&pv));
}

#[test]
fn complementary_fraction_reaches_the_resolution() {
    // E = ABCD, F = ABC: I = ABCDE = ABCF = DEF (resolution III). The union
    // with the fraction where F changes sign keeps only ABCDE: resolution V.
    let mut e = engine_with_project(&project(conts(6)));
    apply(&mut e, "fractional_factorial", json!({"generators": "E=ABCD, F=ABC"}));
    assert_eq!(resolution(&e), 3);
    let pv = apply(&mut e, "complementary_fraction", json!({"resolution": "5"}));
    assert_eq!(pv["runs"], json!(16));
    let n = notes(&pv);
    assert!(n.contains("changes the sign of the generators of F."), "{n}");
    assert!(n.contains("2^(6-1) fraction, 32 runs, resolution V."), "{n}");
    assert_eq!(e.project.runs.len(), 32);
    assert_eq!(resolution(&e), 5);
    // Every run is distinct.
    let p = &e.project;
    let mut pts: Vec<String> = p.runs.iter().map(|r| format!("{:?}", &p.coded_run(r)[..6])).collect();
    pts.sort();
    pts.dedup();
    assert_eq!(pts.len(), 32);
    // Folding over all factors keeps ABCF (even length): resolution IV.
    let mut e = engine_with_project(&project(conts(6)));
    apply(&mut e, "fractional_factorial", json!({"generators": "E=ABCD, F=ABC"}));
    let pv = call(&mut e, "design.preview", json!({"method": "foldover", "options": {}}));
    assert!(notes(&pv).contains("resolution IV."), "{}", notes(&pv));
    // Two 2^(6-2) minimum-aberration fractions (all words of length 4)
    // combine into resolution IV at most.
    let mut e = engine_with_project(&project(conts(6)));
    apply(&mut e, "fractional_factorial", json!({"runs": "16"}));
    let err = call_err(&mut e, "design.preview", json!({"method": "complementary_fraction", "options": {"resolution": "5"}}));
    assert!(err.contains("resolution IV at most"), "{err}");
}

#[test]
fn complementary_fraction_reports_an_unreachable_resolution() {
    // The best 2^(7-2) fraction has resolution IV.
    let mut e = engine_with_project(&project(conts(7)));
    apply(&mut e, "fractional_factorial", json!({"runs": "16"}));
    let err = call_err(&mut e, "design.preview", json!({"method": "complementary_fraction", "options": {"resolution": "5"}}));
    assert!(err.contains("resolution IV at most"), "{err}");
    let pv = call(&mut e, "design.preview", json!({"method": "complementary_fraction", "options": {}}));
    assert!(notes(&pv).contains("resolution IV"), "{}", notes(&pv));
    // A Plackett-Burman design is not a regular fraction.
    let mut e = engine_with_project(&project(conts(11)));
    apply(&mut e, "plackett_burman", json!({"runs": 12}));
    let err = call_err(&mut e, "design.preview", json!({"method": "complementary_fraction", "options": {}}));
    assert!(err.contains("not a regular two-level fraction"), "{err}");
    call(&mut e, "design.preview", json!({"method": "foldover", "options": {}}));
}

#[test]
fn axial_points_complete_a_central_composite_design() {
    let mut e = engine_with_project(&project(conts(3)));
    apply(&mut e, "full_factorial", json!({"center_points": 2}));
    // Orthogonal blocking: alpha = sqrt(nF (2k + c_a) / (2 (nF + c_f)))
    // = sqrt(8 * 8 / 20).
    let pv = call(&mut e, "design.preview", json!({"method": "axial", "options": {"alpha": "orthogonal", "center_points": 2}}));
    assert_eq!(pv["runs"], json!(8));
    assert!(notes(&pv).contains(&format!("α = {}", sdoe::format::num((3.2f64).sqrt(), 4))), "{}", notes(&pv));
    assert_eq!(pv["model"], json!("A + B + C + A*B + A*C + B*C + A^2 + B^2 + C^2"));
    let ev = call(&mut e, "evaluate.run", json!({"source": "preview"}));
    assert!(!ev["warnings"].to_string().contains("aliased"), "{}", ev["warnings"]);
    call(&mut e, "design.apply", json!({"randomize": false}));
    // The block column is orthogonal to the squared terms.
    let ev = call(&mut e, "evaluate.run", json!({"formula": "A + B + C + D + A^2 + B^2 + C^2"}));
    let h = &ev["correlation"]["heatmap"];
    let labels: Vec<&str> = h["row_labels"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect();
    let k = labels.len();
    let bi = labels.iter().position(|l| l.starts_with("D[")).unwrap();
    for sq in ["A^2", "B^2", "C^2"] {
        let si = labels.iter().position(|l| *l == sq).unwrap();
        let r = h["values"][bi * k + si].as_f64().unwrap();
        assert!(r < 1e-12, "{sq}: {r}");
    }
    // Rotatable: alpha = 8^(1/4).
    let mut e = engine_with_project(&project(conts(3)));
    apply(&mut e, "full_factorial", json!({}));
    let pv = call(&mut e, "design.preview", json!({"method": "axial", "options": {"block": false}}));
    assert!(notes(&pv).contains("α = 1.682"), "{}", notes(&pv));
    assert!(notes(&pv).contains("no center points"), "{}", notes(&pv));
}

#[test]
fn replicates_with_and_without_blocks() {
    let mut e = engine_with_project(&project(conts(2)));
    apply(&mut e, "full_factorial", json!({}));
    let pv = apply(&mut e, "replicate", json!({"copies": 2, "block": true}));
    assert_eq!(pv["runs"], json!(8));
    assert_eq!(pv["blocks"], json!(2));
    assert_eq!(e.project.runs.len(), 12);
    assert_eq!(block_levels(&mut e), ["1", "2", "3"]);
    // Without the block option, copies keep the blocks of their runs.
    let pv = apply(&mut e, "replicate", json!({}));
    assert!(notes(&pv).contains("keep the blocks"), "{}", notes(&pv));
    assert_eq!(block_levels(&mut e), ["1", "2", "3"]);
    // 24 runs: each of the 4 points twice in each of the 3 blocks; replicates
    // need equal settings of every factor, the block included: 12 df.
    assert_eq!(e.project.runs.len(), 24);
    let ev = call(&mut e, "evaluate.run", json!({"formula": "A + B"}));
    let pe = ev["stats"].as_array().unwrap().iter().find(|s| s[0] == json!("Pure error df")).unwrap()[1].clone();
    assert_eq!(pe, json!("12"));
}

#[test]
fn analysis_suggests_the_foldover_that_separates_significant_aliases() {
    // 2^(4-1) with D = ABC: A*B and C*D are aliased; the response has a
    // large A*B effect.
    let noise = [0.11, -0.07, 0.05, -0.13, 0.02, 0.09, -0.04, 0.06];
    let mut runs = Vec::new();
    for i in 0..8u64 {
        let a = if i & 1 == 1 { 1.0 } else { -1.0 };
        let b = if i & 2 == 2 { 1.0 } else { -1.0 };
        let c = if i & 4 == 4 { 1.0 } else { -1.0 };
        let d = a * b * c;
        let y = 10.0 + 0.4 * a + 3.0 * a * b + noise[i as usize];
        runs.push(json!({"id": 100 + i, "std_order": i + 1, "run_order": i + 1, "point_type": "factorial", "status": "done",
                         "settings": {"1": a, "2": b, "3": c, "4": d}, "responses": {"50": y}, "note": ""}));
    }
    let mut pj = project(conts(4));
    pj["runs"] = json!(runs);
    pj["responses"] = json!([{"id": 50, "name": "Y", "units": "", "goal": "none", "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0}]);
    let mut e = engine_with_project(&pj);
    call(&mut e, "model.preset", json!({"response": "50", "preset": "2fi"}));
    let fit = call(&mut e, "analysis.fit", json!({"response": "50"}));
    let s = &fit["suggestion"];
    assert_eq!(s["method"], json!("foldover"), "{fit}");
    assert!(s["text"].as_str().unwrap().contains("A*B = C*D"), "{s}");
    assert_eq!(s["options"]["factor"], json!("1"), "{s}");
    // The suggested fold-over gives the full factorial.
    let pv = call(&mut e, "design.preview", json!({"method": "foldover", "options": s["options"]}));
    assert!(notes(&pv).contains("full 2^4 factorial"), "{}", notes(&pv));
    // Without significant aliased effects there is no suggestion.
    let mut e = engine_with_example("chem-esterification-factorial-data.sdoe");
    let r = call(&mut e, "responses.list", json!({}));
    let fit = call(&mut e, "analysis.fit", json!({"response": r[0]["id"]}));
    assert_eq!(fit["suggestion"], json!(null));
}

#[test]
fn axial_points_move_inward_to_the_constraints() {
    let mut e = engine_with_project(&project(vec![cont(1, 0.0, 10.0), cont(2, 0.0, 10.0)]));
    apply(&mut e, "full_factorial", json!({"center_points": 2}));
    call(&mut e, "sheet.set", json!({"sheet": "constraints", "row": 0, "col": 0, "text": "A + B <= 17"}));
    // Rotatable alpha = sqrt(2): A = 5 + 7.07 with B = 5 breaks A + B <= 17
    // and moves to A = 12; the same for B.
    let pv = call(&mut e, "design.preview", json!({"method": "axial", "options": {"block": false}}));
    assert_eq!(pv["runs"], json!(6), "{}", pv["notes"]);
    assert!(notes(&pv).contains("2 axial points lay outside the constraints and were moved inward"), "{}", notes(&pv));
    call(&mut e, "design.apply", json!({"randomize": false}));
    let p = &e.project;
    let axial: Vec<(f64, f64)> = p
        .runs
        .iter()
        .filter(|r| r.point_type == "axial")
        .map(|r| (r.settings[&1].as_num().unwrap(), r.settings[&2].as_num().unwrap()))
        .collect();
    assert_eq!(axial.len(), 4);
    let top = axial.iter().map(|(a, b)| a + b).fold(f64::NEG_INFINITY, f64::max);
    assert!((top - 17.0).abs() < 1e-6, "{axial:?}");
    assert!(axial.iter().any(|&(a, b)| (a - 12.0).abs() < 1e-6 && (b - 5.0).abs() < 1e-9), "{axial:?}");
    assert!(axial.iter().any(|&(a, _)| (a - (5.0 - 5.0 * 2f64.sqrt())).abs() < 1e-6), "{axial:?}");
}
