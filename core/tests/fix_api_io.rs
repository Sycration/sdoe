//! Regression tests for the fixes of the API and file handling review.
mod common;
use common::*;
use sdoe::project::Transform;
use serde_json::json;

fn reactor() -> sdoe::Engine {
    let mut e = sdoe::Engine::new();
    call(&mut e, "project.example", json!({"name": "reactor"}));
    e
}

fn first_response(e: &mut sdoe::Engine) -> String {
    call(e, "responses.list", json!({}))[0]["id"].as_str().unwrap().to_string()
}

#[test]
fn transform_parse_rejects_non_finite_and_huge_lambda() {
    for bad in ["power nan", "power inf", "power -inf", "power 1e308", "power 11", "power -10.5", "nan"] {
        assert_eq!(Transform::parse(bad), None, "{bad}");
    }
    assert_eq!(Transform::parse("power 0.5"), Some(Transform::Power(0.5)));
    assert_eq!(Transform::parse("power -10"), Some(Transform::Power(-10.0)));
    let mut e = reactor();
    let rid = first_response(&mut e);
    for bad in ["power nan", "power inf", "power 1e308"] {
        call_err(&mut e, "model.set", json!({"response": rid, "transform": bad}));
    }
}

#[test]
fn power_transform_round_trips_through_save_and_open() {
    let mut e = reactor();
    let rid = first_response(&mut e);
    call(&mut e, "model.set", json!({"response": rid, "transform": "power 0.25"}));
    let text = call(&mut e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    let mut e2 = engine_with_text(&text);
    assert_eq!(call(&mut e2, "model.get", json!({"response": rid}))["transform"], json!("Power 0.25"));
    assert_eq!(call(&mut e2, "project.save", json!({}))["text"].as_str().unwrap(), text);
}

#[test]
fn load_rejects_stored_bad_lambda() {
    let mut e = reactor();
    let rid = first_response(&mut e);
    call(&mut e, "model.set", json!({"response": rid, "transform": "power 2"}));
    let text = call(&mut e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
    for (from, to) in [("\"lambda\": 2.0", "\"lambda\": null"), ("\"lambda\": 2.0", "\"lambda\": 1e308")] {
        assert!(text.contains(from), "{text}");
        let mut e2 = sdoe::Engine::new();
        let err = call_err(&mut e2, "project.open", json!({"text": text.replace(from, to)}));
        assert!(err.contains("lambda"), "{err}");
    }
}

#[test]
fn even_power_rejects_negative_y_and_odd_power_keeps_sign() {
    assert!(Transform::Power(2.0).apply(-1.0).is_nan());
    assert!(Transform::Power(-2.0).apply(-3.0).is_nan());
    assert_eq!(Transform::Power(2.0).apply(3.0), 9.0);
    assert_eq!(Transform::Power(3.0).apply(-2.0), -8.0);
    assert!(Transform::Power(3.0).apply(0.0).abs() == 0.0);
    assert!(Transform::Power(1.5).apply(-1.0).is_nan());
    let back = Transform::Power(3.0).inverse(-8.0);
    assert!((back + 2.0).abs() < 1e-12, "{back}");
    let back = Transform::Power(-1.0).inverse(-0.5);
    assert!((back + 2.0).abs() < 1e-12, "{back}");
}

#[test]
fn index_arguments_must_be_non_negative_integers() {
    let mut e = reactor();
    for row in [json!(-1), json!(1.5), json!(1e30), json!("x"), json!(null)] {
        call_err(&mut e, "sheet.set", json!({"sheet": "runs", "row": row, "col": 4, "text": "1"}));
    }
    let before = call(&mut e, "project.state", json!({}))["revision"].clone();
    call(&mut e, "sheet.set", json!({"sheet": "runs", "row": 0.0, "col": 4, "text": "1"}));
    call(&mut e, "sheet.set", json!({"sheet": "runs", "row": "1", "col": 4, "text": "1"}));
    assert_ne!(call(&mut e, "project.state", json!({}))["revision"], before);
}

#[test]
fn unknown_response_ids_are_errors() {
    let mut e = reactor();
    for (m, extra) in [
        ("model.get", json!({})),
        ("model.set", json!({"formula": "A"})),
        ("model.preset", json!({"preset": "linear"})),
        ("model.auto", json!({})),
        ("analysis.fit", json!({})),
        ("analysis.plot", json!({"kind": "pareto"})),
        ("analysis.plot", json!({"kind": "data", "x": "1"})),
        ("analysis.robustness", json!({})),
    ] {
        for bad in [json!("99999"), json!(-5)] {
            let mut p = extra.clone();
            p["response"] = bad;
            let err = call_err(&mut e, m, p);
            assert!(!err.is_empty(), "{m}");
        }
    }
    assert!(call_err(&mut e, "model.get", json!({"response": "99999"})).contains("unknown response"));
}

#[test]
fn row_lists_and_import_mapping_need_integers_and_text() {
    let mut e = reactor();
    let n = call(&mut e, "project.state", json!({}))["runs"].as_u64().unwrap();
    for rows in [json!([1.5]), json!([-1]), json!(["a"]), json!([null]), json!(3)] {
        call_err(&mut e, "sheet.delete_rows", json!({"sheet": "runs", "rows": rows.clone()}));
        call_err(&mut e, "runs.set_status", json!({"status": "Done", "rows": rows}));
    }
    assert_eq!(call(&mut e, "project.state", json!({}))["runs"].as_u64().unwrap(), n);
    call_err(&mut e, "import.apply", json!({"text": "a,b\n1,2\n", "mapping": [1, 2, 3]}));
    call_err(&mut e, "import.apply", json!({"text": "a,b\n1,2\n", "mapping": "new_factor"}));
    call(&mut e, "import.apply", json!({"text": "a,b\n1,2\n", "mapping": ["new_factor", "ignore"]}));
}

#[test]
fn sheet_set_past_the_placeholder_row_is_an_error() {
    let mut e = reactor();
    let n = call(&mut e, "project.state", json!({}))["runs"].as_u64().unwrap();
    call_err(&mut e, "sheet.set", json!({"sheet": "runs", "row": n + 5, "col": 4, "text": "1"}));
    assert_eq!(call(&mut e, "project.state", json!({}))["runs"].as_u64().unwrap(), n);
    // the placeholder row right after the last entry adds an entry
    call(&mut e, "sheet.set", json!({"sheet": "runs", "row": n, "col": 4, "text": "1"}));
    assert_eq!(call(&mut e, "project.state", json!({}))["runs"].as_u64().unwrap(), n + 1);
}

#[test]
fn randomize_keeps_blocks_in_level_order() {
    let levels: Vec<String> = (1..=12).map(|b| b.to_string()).collect();
    let mut fs = vec![cont(1, 0.0, 1.0), factor(2, json!({"type": "categorical", "levels": levels}))];
    fs[1]["role"] = json!("block");
    let mut p = project(fs);
    let runs: Vec<_> = (0..24u64)
        .map(|i| {
            let block = (i * 7) % 12 + 1;
            json!({"id": i + 1, "std_order": i + 1, "run_order": i + 1, "settings": {"1": 0.5, "2": block.to_string()}})
        })
        .collect();
    p["runs"] = json!(runs);
    let mut e = engine_with_project(&p);
    call(&mut e, "runs.randomize", json!({"seed": 5}));
    let sheet = call(&mut e, "sheet.get", json!({"sheet": "runs"}));
    let col = sheet["columns"].as_array().unwrap().iter().position(|c| c["title"].as_str().unwrap().contains("F2")).unwrap();
    let blocks: Vec<u32> = sheet["rows"].as_array().unwrap()[..24].iter().map(|r| r[col]["text"].as_str().unwrap().parse().unwrap()).collect();
    let mut sorted = blocks.clone();
    sorted.sort();
    assert_eq!(blocks, sorted, "block 10 must follow block 9");
}
