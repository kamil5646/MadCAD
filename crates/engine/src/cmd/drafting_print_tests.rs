//! Printing MadCAD 2D drawings: the scale chosen, what is printed and the files.

use serde_json::{Value, json};

use super::{scale_text, value_text};
use crate::Session;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    match s.execute(id, &p) {
        Ok(v) => v,
        Err(e) => panic!("{id} {p}: {e}"),
    }
}

fn refused(s: &mut Session, id: &str, p: Value) -> String {
    match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} should be refused, returned {v}"),
        Err(e) => e.to_string(),
    }
}

fn drawing(w: f64, h: f64) -> Session {
    let mut s = Session::default();
    run(&mut s, "drafting.start", json!({}));
    run(&mut s, "sketch.rectangle.two_point", json!({"p0": [0, 0], "p1": [w, h]}));
    s
}

#[test]
fn scales_and_values_are_written_as_drawings_write_them() {
    assert_eq!(scale_text(1.0), "1:1");
    assert_eq!(scale_text(10.0), "1:10");
    assert_eq!(scale_text(0.5), "2:1");
    assert_eq!(scale_text(0.2), "5:1");
    assert_eq!(value_text(12.0), "12");
    assert_eq!(value_text(12.345), "12.35");
    assert_eq!(value_text(0.1), "0.1");
}

#[test]
fn the_largest_standard_scale_that_fits_is_chosen() {
    // An A4 landscape drawing area is about 257 x 152 mm.
    let mut s = drawing(200.0, 100.0);
    assert_eq!(run(&mut s, "drafting.export", json!({"format": "svg"}))["scale"], json!("1:1"));
    let mut s = drawing(2000.0, 1000.0);
    assert_eq!(run(&mut s, "drafting.export", json!({"format": "svg"}))["scale"], json!("1:10"));
    // 20 x 10 at 10:1 is 200 x 100 on paper: it fits.
    let mut s = drawing(20.0, 10.0);
    assert_eq!(run(&mut s, "drafting.export", json!({"format": "svg"}))["scale"], json!("10:1"));
    let mut s = drawing(40.0, 20.0);
    assert_eq!(run(&mut s, "drafting.export", json!({"format": "svg"}))["scale"], json!("5:1"));
    // A bigger paper takes a bigger scale.
    let mut s = drawing(400.0, 200.0);
    assert_eq!(run(&mut s, "drafting.export", json!({"format": "svg"}))["scale"], json!("1:2"));
    assert_eq!(run(&mut s, "drafting.export", json!({"format": "svg", "paper": "a2"}))["scale"], json!("1:1"));
    // A scale asked for is kept, and the reply says when it doesn't fit.
    let r = run(&mut s, "drafting.export", json!({"format": "svg", "scale": 1}));
    assert_eq!((r["scale"].as_str(), r["fits"].as_bool()), (Some("1:1"), Some(false)));
}

#[test]
fn the_svg_has_the_sheet_the_drawing_its_layers_hatches_and_dimensions() {
    let mut s = drawing(100.0, 60.0);
    run(&mut s, "drafting.layer.add", json!({"name": "Osie", "color": "#e5484d", "linetype": "dashdot", "current": true}));
    run(&mut s, "sketch.line", json!({"points": [[-10, 30], [110, 30]]}));
    run(&mut s, "drafting.hatch.add", json!({"at": [20, 10], "spacing": 5}));
    let sk = super::drafting_sketch(&s.doc).unwrap();
    let side = s.doc.sketch(sk).unwrap().curves[0].id.clone();
    run(&mut s, "sketch.dimension", json!({"entities": [side], "driven": true}));
    let r = run(&mut s, "drafting.export", json!({"format": "svg", "title": "Płyta", "author": "K"}));
    assert_eq!((r["paper"].as_str(), r["width_mm"].as_f64(), r["height_mm"].as_f64()), (Some("A4"), Some(297.0), Some(210.0)));
    let svg = r["svg"].as_str().unwrap();
    assert!(svg.contains("width=\"297mm\" height=\"210mm\""));
    assert!(svg.contains("stroke=\"#e5484d\"") && svg.contains("stroke-dasharray=\"6 1.5 0.5 1.5\""), "the axis layer prints red, dash-dot");
    assert!(svg.matches("stroke-width=\"0.35\"").count() >= 4, "the rectangle's sides as visible outlines");
    assert!(svg.matches("<path fill=").count() >= 3, "text and arrows are filled outlines");
    let hatch_lines = svg.matches("stroke-width=\"0.18\"").count();
    assert!(hatch_lines > 10, "hatch lines and dimension lines: {hatch_lines}");
    // Monochrome prints the red layer black.
    let mono = run(&mut s, "drafting.export", json!({"format": "svg", "monochrome": true}));
    assert!(!mono["svg"].as_str().unwrap().contains("#e5484d"));
    // A hidden layer is not printed.
    run(&mut s, "drafting.layer.set", json!({"name": "Osie", "visible": false}));
    let hidden = run(&mut s, "drafting.export", json!({"format": "svg"}));
    assert!(!hidden["svg"].as_str().unwrap().contains("#e5484d"));
}

#[test]
fn a_pdf_is_written_to_its_path_portrait_on_the_paper_asked_for() {
    let mut s = drawing(100.0, 60.0);
    let dir = std::env::temp_dir().join(format!("madcad-print-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("plan.pdf");
    let r = run(&mut s, "drafting.export", json!({"path": path.to_string_lossy(), "paper": "A3", "orientation": "portrait"}));
    assert_eq!((r["format"].as_str(), r["width_mm"].as_f64(), r["height_mm"].as_f64()), (Some("pdf"), Some(297.0), Some(420.0)));
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(String::from_utf8_lossy(&bytes).contains("/MediaBox [0 0 841.89 1190.551]"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn printing_is_checked() {
    let mut s = Session::default();
    assert!(refused(&mut s, "drafting.export", json!({"format": "svg"})).contains("not a 2D drawing"));
    run(&mut s, "drafting.start", json!({}));
    assert!(refused(&mut s, "drafting.export", json!({"format": "svg"})).contains("empty"));
    let mut s = drawing(10.0, 10.0);
    assert!(refused(&mut s, "drafting.export", json!({})).contains("needs a `path`"));
    assert!(refused(&mut s, "drafting.export", json!({"format": "svg", "scale": 0})).contains("`scale`"));
    assert!(refused(&mut s, "drafting.export", json!({"format": "svg", "paper": "letter"})).contains("unknown variant"));
    // Printing changes nothing to undo.
    let undo = s.undo.len();
    run(&mut s, "drafting.export", json!({"format": "svg"}));
    assert_eq!(s.undo.len(), undo);
}

/// Writes a sample sheet to look at (`cargo test … sample_sheet -- --ignored`).
#[test]
#[ignore]
fn sample_sheet() {
    let mut s = drawing(120.0, 70.0);
    run(&mut s, "sketch.circle.center", json!({"center": [60, 35], "radius": 18}));
    run(&mut s, "drafting.layer.add", json!({"name": "Osie", "color": "#e5484d", "linetype": "dashdot", "current": true}));
    run(&mut s, "sketch.line", json!({"points": [[-10, 35], [130, 35]]}));
    run(&mut s, "sketch.line", json!({"points": [[60, -10], [60, 80]]}));
    run(&mut s, "drafting.layer.current", json!({"name": "0"}));
    run(&mut s, "drafting.hatch.add", json!({"at": [10, 10], "spacing": 4}));
    let sk = super::drafting_sketch(&s.doc).unwrap();
    let sketch = s.doc.sketch(sk).unwrap().clone();
    let bottom = sketch.curves[0].id.clone();
    let right = sketch.curves[1].id.clone();
    let circle = sketch.curves.iter().find(|c| matches!(c.kind, solidcraft_sketch::CurveKind::Circle { .. })).unwrap().id.clone();
    run(&mut s, "sketch.dimension", json!({"entities": [bottom], "driven": true}));
    run(&mut s, "sketch.dimension", json!({"entities": [right], "driven": true}));
    run(&mut s, "sketch.dimension", json!({"entities": [circle], "type": "diameter", "driven": true}));
    for (name, fmt) in [("/tmp/claude-501/pdfdbg/sheet.svg", "svg"), ("/tmp/claude-501/pdfdbg/sheet.pdf", "pdf")] {
        run(
            &mut s,
            "drafting.export",
            json!({"path": name, "format": fmt, "title": "Płyta montażowa", "author": "Kamil", "labels": {"title": "Nazwa", "scale": "Skala", "date": "Data", "author": "Autor", "sheet": "Arkusz"}}),
        );
    }
}

#[test]
fn the_dxf_keeps_the_layers_their_colours_hatches_and_dimensions() {
    assert_eq!(super::nearest_aci(Some([229, 72, 77])), 1);
    assert_eq!(super::nearest_aci(Some([30, 60, 230])), 5);
    assert_eq!(super::nearest_aci(None), 7);
    let mut s = drawing(100.0, 60.0);
    run(&mut s, "drafting.layer.add", json!({"name": "Osie", "color": "#e5484d", "linetype": "dashdot", "current": true}));
    run(&mut s, "sketch.line", json!({"points": [[-10, 30], [110, 30]]}));
    run(&mut s, "drafting.hatch.add", json!({"at": [20, 10], "spacing": 5}));
    let sk = super::drafting_sketch(&s.doc).unwrap();
    let side = s.doc.sketch(sk).unwrap().curves[0].id.clone();
    run(&mut s, "sketch.dimension", json!({"entities": [side], "driven": true}));
    let r = run(&mut s, "drafting.export_dxf", json!({}));
    let dxf = r["dxf"].as_str().unwrap();
    assert_eq!(r["layers"], json!(3), "0, Osie and DIMENSIONS");
    assert!(dxf.contains("\nOsie\n") && dxf.contains("\nDIMENSIONS\n"));
    assert!(dxf.contains("\nTEXT\n") && dxf.contains("\n100\n"), "the dimension's value");
    assert!(r["entities"].as_u64().unwrap() > 10, "sides, the axis, hatch lines and the dimension: {r}");
    let mut empty = Session::default();
    run(&mut empty, "drafting.start", json!({}));
    assert!(refused(&mut empty, "drafting.export_dxf", json!({})).contains("empty"));
}

#[test]
fn a_dimension_nobody_moved_prints_outside_the_part() {
    let mut s = drawing(100.0, 60.0);
    let sk = super::drafting_sketch(&s.doc).unwrap();
    let bottom = s.doc.sketch(sk).unwrap().curves[0].id.clone();
    run(&mut s, "sketch.dimension", json!({"entities": [bottom], "driven": true}));
    let r = run(&mut s, "drafting.export_dxf", json!({}));
    let dxf = r["dxf"].as_str().unwrap();
    // The value's TEXT sits below the bottom side (y < 0), not inside the rectangle.
    // DXF is code/value line pairs; the TEXT entity's 20 is its insertion point's y.
    let lines: Vec<&str> = dxf.lines().map(str::trim).collect();
    let pairs: Vec<(&str, &str)> = lines.chunks(2).filter_map(|p| Some((*p.first()?, *p.get(1)?))).collect();
    let start = pairs.iter().position(|(c, v)| *c == "0" && *v == "TEXT").unwrap();
    let y = pairs[start + 1..].iter().take_while(|(c, _)| *c != "0").find(|(c, _)| *c == "20").and_then(|(_, v)| v.parse::<f64>().ok());
    assert!(y.unwrap() < 0.0, "the value is outside the part: {y:?}");
}
