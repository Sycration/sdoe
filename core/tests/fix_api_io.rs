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
    // Negative powers take positive responses: z <= 0 lies beyond them.
    assert_eq!(Transform::Power(-1.0).inverse(-0.5), f64::INFINITY);
    assert_eq!(Transform::Power(-1.0).inverse(0.5), 2.0);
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

/// Rows of the CSV export, split at commas (the test data has no quoted commas).
fn export_rows(e: &mut sdoe::Engine) -> Vec<Vec<String>> {
    let text = call(e, "export.csv", json!({}))["text"].as_str().unwrap().to_string();
    text.lines().map(|l| l.split(',').map(String::from).collect()).collect()
}

#[test]
fn csv_export_neutralises_formulas_but_keeps_numbers() {
    let mut e = sdoe::Engine::new();
    let text = "f,=resp\n@SUM(1),1\n+1,-2.5\n-cmd,3\n=1+1,-0.5\n\tx,4\nplain,5\n";
    call(&mut e, "import.apply", json!({"text": text, "mapping": ["new_factor", "new_response"]}));
    let rows = export_rows(&mut e);
    assert_eq!(rows[0][rows[0].len() - 2], "'=resp", "{rows:?}");
    let f: Vec<&str> = rows[1..].iter().map(|r| r[r.len() - 3].as_str()).collect();
    assert_eq!(f[0], "'@SUM(1)");
    assert_eq!(f[1], "'+1");
    assert_eq!(f[2], "'-cmd");
    assert_eq!(f[3], "'=1+1");
    assert_eq!(f[5], "plain");
    let y: Vec<&str> = rows[1..].iter().map(|r| r[r.len() - 2].as_str()).collect();
    assert_eq!(y, ["1", "-2.5", "3", "-0.5", "4", "5"]);
    // a note that starts with a tab or a carriage return
    let mut p = project(vec![cont(1, 0.0, 1.0)]);
    p["runs"] = json!([
        {"id": 1, "std_order": 1, "run_order": 1, "note": "\tcmd"},
        {"id": 2, "std_order": 2, "run_order": 2, "note": "\rcmd"},
        {"id": 3, "std_order": 3, "run_order": 3, "note": "@x"},
        {"id": 4, "std_order": 4, "run_order": 4, "note": "-5"}
    ]);
    let mut e = engine_with_project(&p);
    let csv = call(&mut e, "export.csv", json!({}))["text"].as_str().unwrap().to_string();
    assert!(csv.contains(",'\tcmd\n"), "{csv:?}");
    assert!(csv.contains(",\"'\rcmd\"\n"), "{csv:?}");
    assert!(csv.contains(",'@x\n"), "{csv:?}");
    assert!(csv.contains(",-5\n"), "{csv:?}");
}

#[test]
fn csv_export_writes_short_exact_numbers() {
    let mut e = sdoe::Engine::new();
    let vals = [1e-300, 1e300, -0.0, 1e-7, 1.5e-8, 123456.789, 0.1, 1e15, 1e16, -2.5e-20, 5e-324, 0.30000000000000004];
    let text: String = std::iter::once("y".to_string()).chain(vals.iter().map(|v| format!("{v:e}"))).collect::<Vec<_>>().join("\n");
    call(&mut e, "import.apply", json!({"text": text, "mapping": ["new_response"]}));
    let rows = export_rows(&mut e);
    for (row, want) in rows[1..].iter().zip(vals) {
        let cell = &row[row.len() - 2];
        assert!(cell.len() < 30, "{cell}");
        let back: f64 = cell.parse().unwrap();
        assert_eq!(back, want, "{cell}");
        assert!(!cell.starts_with("-0") || want != 0.0, "{cell}");
    }
    assert_eq!(rows[1][rows[1].len() - 2], "1e-300");
    assert_eq!(rows[3][rows[3].len() - 2], "0");
    assert_eq!(rows[6][rows[6].len() - 2], "123456.789");
    // the exported text reads back to the same values
    let csv = call(&mut e, "export.csv", json!({}))["text"].as_str().unwrap().to_string();
    let mut e2 = sdoe::Engine::new();
    let n = call(&mut e2, "import.preview", json!({"text": csv}))["columns"].as_array().unwrap().len();
    let mut mapping = vec!["ignore"; n];
    mapping[n - 2] = "new_response";
    call(&mut e2, "import.apply", json!({"text": csv, "mapping": mapping}));
    let again = export_rows(&mut e2);
    assert_eq!(rows.last(), again.last());
}

#[test]
fn parse_num_does_not_read_thousands_separators_as_decimals() {
    use sdoe::format::parse_num;
    assert_eq!(parse_num("1,5"), Some(1.5));
    assert_eq!(parse_num("-2,25"), Some(-2.25));
    assert_eq!(parse_num("0,123"), Some(0.123));
    assert_eq!(parse_num("12,3456"), Some(12.3456));
    assert_eq!(parse_num("1.234"), Some(1.234));
    assert_eq!(parse_num("1,234"), None);
    assert_eq!(parse_num("-2,345"), None);
    assert_eq!(parse_num("123,456"), None);
    assert_eq!(parse_num("1,234.5"), None);
}

#[test]
fn import_reads_comma_numbers_by_delimiter() {
    // tab-delimited: 1,234 is not a number (no silent 1.234); 1,5 is 1.5
    let mut e = sdoe::Engine::new();
    let pre = call(&mut e, "import.preview", json!({"text": "a\tb\n1,234\t1,5\n2,345\t2,5\n"}));
    assert_eq!(pre["columns"][0]["numeric"], json!(false));
    assert_eq!(pre["columns"][1]["numeric"], json!(true));
    assert_eq!(pre["columns"][1]["max"], json!(2.5));
    // semicolon-delimited: the comma is always a decimal comma
    let pre = call(&mut e, "import.preview", json!({"text": "a;b\n1,234;1,5\n2,345;2,5\n"}));
    assert_eq!(pre["columns"][0]["numeric"], json!(true));
    assert_eq!(pre["columns"][0]["min"], json!(1.234));
    assert_eq!(pre["columns"][0]["max"], json!(2.345));
    call(&mut e, "import.apply", json!({"text": "a;y\n1,234;1,5\n2,345;2,5\n", "mapping": ["new_factor", "new_response"]}));
    let csv = call(&mut e, "export.csv", json!({}))["text"].as_str().unwrap().to_string();
    assert!(csv.contains(",1.234,1.5,"), "{csv}");
    assert!(csv.contains(",2.345,2.5,"), "{csv}");
}

/// A valid project with a continuous and a categorical factor, one response and two runs.
fn base_project() -> serde_json::Value {
    let mut p = project(vec![cont(1, 0.0, 10.0), cat(2, &["X", "Y"]), disc(3, &[1.0, 2.0, 3.0])]);
    p["responses"] = json!([{"id": 4, "name": "Y1", "units": "", "goal": "none", "weight": 1.0, "importance": 3.0}]);
    p["runs"] = json!([
        {"id": 5, "std_order": 1, "run_order": 1, "settings": {"1": 2.0, "2": "X", "3": 1.0}, "responses": {"4": 1.5}},
        {"id": 6, "std_order": 2, "run_order": 2, "settings": {"1": 3.0, "2": "Y", "3": 2.0}, "responses": {"4": 2.5}},
    ]);
    p["next_id"] = json!(7);
    p
}

/// Error of `project.open` for the project after `edit`, which must be rejected.
fn open_error(edit: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut p = base_project();
    edit(&mut p);
    let mut e = sdoe::Engine::new();
    call_err(&mut e, "project.open", json!({"text": p.to_string()}))
}

#[test]
fn base_project_loads() {
    engine_with_project(&base_project());
}

#[test]
fn load_rejects_settings_of_unknown_factors() {
    let err = open_error(|p| p["runs"][0]["settings"]["99"] = json!(1.0));
    assert!(err.contains("factor 99"), "{err}");
}

#[test]
fn load_rejects_responses_of_unknown_responses() {
    let err = open_error(|p| p["runs"][0]["responses"]["99"] = json!(1.0));
    assert!(err.contains("response 99"), "{err}");
}

#[test]
fn load_rejects_text_in_numeric_factor() {
    let err = open_error(|p| p["runs"][0]["settings"]["1"] = json!("hot"));
    assert!(err.contains("numeric factor"), "{err}");
}

#[test]
fn load_rejects_number_in_categorical_factor() {
    let err = open_error(|p| p["runs"][0]["settings"]["2"] = json!(1.0));
    assert!(err.contains("categorical"), "{err}");
}

#[test]
fn load_rejects_unknown_level() {
    let err = open_error(|p| p["runs"][0]["settings"]["2"] = json!("Z"));
    assert!(err.contains("not one of its levels"), "{err}");
}

#[test]
fn load_rejects_duplicate_run_ids() {
    let err = open_error(|p| p["runs"][1]["id"] = json!(5));
    assert!(err.contains("id that is used by another run"), "{err}");
}

#[test]
fn load_rejects_duplicate_and_empty_symbols_and_names() {
    let err = open_error(|p| p["factors"][1]["symbol"] = json!("A"));
    assert!(err.contains("symbol"), "{err}");
    let err = open_error(|p| p["factors"][1]["symbol"] = json!(" "));
    assert!(err.contains("empty symbol"), "{err}");
    let err = open_error(|p| p["factors"][1]["name"] = json!("f1"));
    assert!(err.contains("more than one factor"), "{err}");
    let err = open_error(|p| p["factors"][1]["name"] = json!(""));
    assert!(err.contains("empty name"), "{err}");
}

#[test]
fn load_rejects_duplicate_levels() {
    let err = open_error(|p| p["factors"][1]["kind"]["levels"] = json!(["X", "x"]));
    assert!(err.contains("appears twice"), "{err}");
    let err = open_error(|p| p["factors"][2]["kind"]["levels"] = json!([1.0, 2.0, 2.0]));
    assert!(err.contains("appears twice"), "{err}");
}

#[test]
fn load_rejects_design_model_with_unknown_factor() {
    let err = open_error(|p| p["design"] = json!({"method": "x", "model": [[[99, 1]]]}));
    assert!(err.contains("design model"), "{err}");
}

#[test]
fn load_rejects_optimize_fixed_with_unknown_factor() {
    let err = open_error(|p| p["optimize"]["fixed"] = json!({"99": 1.0}));
    assert!(err.contains("factor 99"), "{err}");
}

#[test]
fn load_rejects_format_zero() {
    let err = open_error(|p| p["format"] = json!(0));
    assert!(err.contains("format"), "{err}");
}

#[test]
fn load_handles_huge_ids_without_overflow() {
    let err = open_error(|p| p["next_id"] = json!(u64::MAX));
    assert!(err.contains("next_id"), "{err}");
    let err = open_error(|p| p["runs"][1]["id"] = json!(u64::MAX));
    assert!(err.contains("id"), "{err}");
    // a next_id that is too small is raised past the largest id
    let mut p = base_project();
    p["next_id"] = json!(1);
    let mut e = engine_with_project(&p);
    let saved: serde_json::Value = serde_json::from_str(call(&mut e, "project.save", json!({}))["text"].as_str().unwrap()).unwrap();
    assert_eq!(saved["next_id"], json!(7));
}

#[test]
fn all_examples_load_and_resave_identically() {
    let dir = format!("{}/../examples", env!("CARGO_MANIFEST_DIR"));
    let mut n = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|x| x != "sdoe") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let mut e = sdoe::Engine::new();
        let out = reply(&mut e, "project.open", json!({"text": text}));
        assert_eq!(out["ok"], json!(true), "{}: {out}", path.display());
        let first = call(&mut e, "project.save", json!({}))["text"].as_str().unwrap().to_string();
        let mut e2 = engine_with_text(&first);
        let second = call(&mut e2, "project.save", json!({}))["text"].as_str().unwrap().to_string();
        assert_eq!(first, second, "{}", path.display());
        n += 1;
    }
    assert!(n >= 70, "{n} examples");
}

fn dirty(e: &mut sdoe::Engine) -> bool {
    call(e, "project.state", json!({}))["dirty"].as_bool().unwrap()
}

#[test]
fn dirty_follows_the_saved_state_through_undo_and_redo() {
    let mut e = reactor();
    assert!(!dirty(&mut e), "a freshly loaded example is not dirty");
    call(&mut e, "project.set", json!({"title": "one"}));
    assert!(dirty(&mut e));
    call(&mut e, "edit.undo", json!({}));
    assert!(!dirty(&mut e), "undo back to the loaded state");
    call(&mut e, "edit.redo", json!({}));
    assert!(dirty(&mut e));
    // saved after the first change: the saved state is "one"
    call(&mut e, "project.mark_saved", json!({}));
    assert!(!dirty(&mut e));
    call(&mut e, "project.set", json!({"title": "two"}));
    assert!(dirty(&mut e));
    call(&mut e, "edit.undo", json!({}));
    assert!(!dirty(&mut e), "undo back to the saved state");
    call(&mut e, "edit.undo", json!({}));
    assert!(dirty(&mut e), "undo past the saved state");
    call(&mut e, "edit.redo", json!({}));
    assert!(!dirty(&mut e), "redo to the saved state");
}
