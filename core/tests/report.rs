//! Reports in HTML, PDF and Word, their templates, and the command log
//! replayed as a script on new data.

mod common;
use common::*;
use sdoe::Engine;
use serde_json::{Value, json};

const EXAMPLE: &str = "chem-extraction-explore-data.sdoe";

fn response_id(e: &mut Engine, name: &str) -> String {
    let rs = call(e, "responses.list", json!({}));
    rs.as_array().unwrap().iter().find(|r| r["name"] == json!(name)).unwrap()["id"].as_str().unwrap().to_string()
}

fn decode(v: &Value) -> Vec<u8> {
    sdoe::xlsx::base64_decode(v["data"].as_str().unwrap()).unwrap()
}

/// Text of a member of a Word document.
fn member(zip: &[u8], name: &str) -> Option<String> {
    sdoe::xlsx::zip_member(zip, name).unwrap().map(|b| String::from_utf8(b).unwrap())
}

#[test]
fn reports_in_every_format_and_template() {
    let mut e = engine_with_example(EXAMPLE);
    for template in ["full", "summary", "data"] {
        let html = call(&mut e, "export.report", json!({"template": template}))["html"].as_str().unwrap().to_string();
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("Solvent extraction"));
        match template {
            "full" => {
                assert!(html.contains("Response: Purity") && html.contains("<svg") && html.contains("Optimisation"));
                // Every plot has its own clip path ids.
                assert!(html.contains("id=\"p1c1\"") && html.contains("id=\"p2c1\""));
            }
            "summary" => assert!(html.contains("Models") && html.contains("Equations in actual units") && !html.contains("<svg")),
            _ => assert!(html.contains("Runs (25 of 26 done)") && !html.contains("Optimisation") && html.contains("HPLC sample lost")),
        }
        let pdf = decode(&call(&mut e, "export.report", json!({"template": template, "format": "pdf"})));
        assert!(pdf.starts_with(b"%PDF-1.4") && pdf.ends_with(b"%%EOF\n"));
        // No dates or names of the machine.
        let raw = String::from_utf8_lossy(&pdf);
        assert!(!raw.contains("CreationDate") && !raw.contains("ModDate"));
        let docx = decode(&call(&mut e, "export.report", json!({"template": template, "format": "docx"})));
        assert!(docx.starts_with(b"PK\x03\x04"));
        let doc = member(&docx, "word/document.xml").unwrap();
        assert!(doc.contains("Solvent extraction"));
        assert!(!String::from_utf8_lossy(&docx).contains("docProps"));
        if template == "full" {
            assert!(doc.contains("svgBlip") && member(&docx, "word/media/plot1.svg").unwrap().starts_with("<svg"));
        }
    }
    // Every font is embedded, and no other font is named.
    let html = call(&mut e, "export.report", json!({}))["html"].as_str().unwrap().to_string();
    assert_eq!(html.matches("@font-face{font-family:'Liberation").count(), 3);
    assert!(!html.contains("system-ui") && !html.contains("Helvetica") && !html.contains("Arial"));
    let pdf = decode(&call(&mut e, "export.report", json!({"format": "pdf"})));
    let raw = String::from_utf8_lossy(&pdf);
    assert_eq!(raw.matches("/FontFile2").count(), 3);
    assert!(raw.contains("+LiberationSans /") || raw.contains("+LiberationSans "));
    assert!(!raw.contains("/Helvetica") && !raw.contains("/Courier") && !raw.contains("/Symbol") && !raw.contains("/Type1"));
    let docx = decode(&call(&mut e, "export.report", json!({"format": "docx"})));
    let styles = member(&docx, "word/styles.xml").unwrap();
    assert!(styles.contains("Liberation Sans") && styles.contains("Liberation Mono") && !styles.contains("Arial") && !styles.contains("Courier"));
    assert!(member(&docx, "word/settings.xml").unwrap().contains("embedTrueTypeFonts"));
    let table = member(&docx, "word/fontTable.xml").unwrap();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts");
    for (i, file) in ["LiberationSans-Regular.ttf", "LiberationSans-Bold.ttf", "LiberationMono-Regular.ttf"].iter().enumerate() {
        let id = format!("r:id=\"rIdFont{}\" w:fontKey=\"", i + 1);
        let at = table.find(&id).unwrap() + id.len();
        let key: String = table[at..at + 38].chars().filter(|c| c.is_ascii_hexdigit()).collect();
        let k: Vec<u8> = (0..16).rev().map(|j| u8::from_str_radix(&key[2 * j..2 * j + 2], 16).unwrap()).collect();
        let mut font = sdoe::xlsx::zip_member(&docx, &format!("word/fonts/font{}.odttf", i + 1)).unwrap().unwrap();
        for (j, b) in font.iter_mut().take(32).enumerate() {
            *b ^= k[j % 16];
        }
        assert!(font == std::fs::read(dir.join(file)).unwrap(), "{file}");
    }
    // Plot text in Word is drawn as outlines: the pictures name no font.
    assert!(!member(&docx, "word/media/plot1.svg").unwrap().contains("<text"));
    // The same project gives the same bytes.
    let a = call(&mut e, "export.report", json!({"format": "pdf"}));
    let b = call(&mut e, "export.report", json!({"format": "pdf"}));
    assert_eq!(a, b);
    assert!(call_err(&mut e, "export.report", json!({"format": "odt"})).contains("unknown format"));
    assert!(call_err(&mut e, "export.report", json!({"template": "long"})).contains("unknown template"));
}

#[test]
fn pdf_text_reads_back() {
    let ok = std::process::Command::new("pdftotext").arg("-v").output().is_ok_and(|o| o.status.success() || !o.stderr.is_empty());
    if !ok {
        eprintln!("pdftotext not found; PDF text check skipped");
        return;
    }
    let mut e = engine_with_example("mfg-tablet-press-variance-data.sdoe");
    let pdf = decode(&call(&mut e, "export.report", json!({"format": "pdf"})));
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("report.pdf");
    std::fs::write(&path, &pdf).unwrap();
    let out = std::process::Command::new("pdftotext").arg(&path).arg("-").output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    for want in ["Tablet press", "Response: Tablet weight", "Variance model (log σ², coded units)", "Turret speed", "1 of "] {
        assert!(text.contains(want), "{want} not in\n{text}");
    }
}

#[test]
fn command_log_follows_undo_and_redo() {
    let mut e = engine_with_example(EXAMPLE);
    let log = call(&mut e, "log.get", json!({}));
    assert_eq!(log["commands"].as_array().unwrap().len(), 1);
    assert_eq!(log["commands"][0]["kind"], json!("project"));
    let purity = response_id(&mut e, "Purity");
    call(&mut e, "sheet.set", json!({"sheet": "runs", "row": 0, "col": 9, "text": "50.1"}));
    call(&mut e, "model.preset", json!({"response": purity, "preset": "linear"}));
    // Read-only commands are not logged.
    call(&mut e, "analysis.fit", json!({"response": purity}));
    let kinds = |e: &mut Engine| -> Vec<String> {
        call(e, "log.get", json!({}))["commands"].as_array().unwrap().iter().map(|c| c["kind"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(kinds(&mut e), ["project", "data", "analysis"]);
    call(&mut e, "edit.undo", json!({}));
    assert_eq!(kinds(&mut e), ["project", "data"]);
    call(&mut e, "edit.redo", json!({}));
    assert_eq!(kinds(&mut e), ["project", "data", "analysis"]);
    call(&mut e, "edit.undo", json!({}));
    call(&mut e, "runs.sort", json!({"by": "std"}));
    assert_eq!(kinds(&mut e), ["project", "data", "data"]);
    // Opening a project starts a new log.
    call(&mut e, "project.example", json!({"name": "reactor"}));
    assert_eq!(kinds(&mut e), ["project"]);
    call(&mut e, "log.clear", json!({}));
    assert!(kinds(&mut e).is_empty());
}

#[test]
fn script_repeats_the_analysis_on_new_data() {
    // An analysis on the data of one project...
    let mut e = engine_with_example(EXAMPLE);
    let purity = response_id(&mut e, "Purity");
    let purity = purity.as_str();
    call(&mut e, "model.set", json!({"response": purity, "formula": "A + B + C + D + A*C"}));
    call(&mut e, "model.set", json!({"response": purity, "transform": "ln"}));
    call(&mut e, "optimize.set", json!({"criterion": "probability"}));
    let script = call(&mut e, "log.get", json!({}))["text"].as_str().unwrap().to_string();
    let want = call(&mut e, "analysis.fit", json!({"response": purity}));
    // ... repeated on the blank project with the same data entered.
    let data = example_text(EXAMPLE);
    let mut f = engine_with_example("chem-extraction-explore-blank.sdoe");
    let csv = call(&mut engine_with_text(&data), "export.csv", json!({}))["text"].as_str().unwrap().to_string();
    let prev = call(&mut f, "import.preview", json!({"text": csv}));
    let mapping: Vec<Value> = prev["columns"].as_array().unwrap().iter().map(|c| c["suggestion"].clone()).collect();
    call(&mut f, "import.apply", json!({"text": csv, "mapping": mapping, "mode": "replace"}));
    let r = call(&mut f, "script.run", json!({"script": script, "skip": ["project", "data"]}));
    assert_eq!(r["failed"], json!(0), "{r}");
    assert_eq!(r["skipped"], json!(1));
    assert_eq!(r["ran"], json!(3));
    let got = call(&mut f, "analysis.fit", json!({"response": purity}));
    assert_eq!(got["formula"], want["formula"]);
    assert_eq!(got["stats"], want["stats"]);
    assert_eq!(call(&mut f, "optimize.get", json!({}))["criterion"], json!("probability"));
    // A failing command stops the script and is reported.
    let bad = json!({"commands": [{"method": "model.set", "params": {"response": "999", "formula": "A"}}, {"method": "project.set", "params": {"title": "x"}}]});
    let r = call(&mut f, "script.run", json!({"script": bad}));
    assert_eq!((r["ran"].as_u64(), r["failed"].as_u64()), (Some(1), Some(1)));
    assert!(r["errors"][0]["error"].as_str().unwrap().contains("999"));
    let r = call(&mut f, "script.run", json!({"script": bad, "continue": true}));
    assert_eq!(r["ran"], json!(2));
    assert!(call_err(&mut f, "script.run", json!({"script": "not json"})).contains("not valid JSON"));
    assert!(call_err(&mut f, "script.run", json!({"commands": [], "skip": ["nonsense"]})).contains("unknown kind"));
}
