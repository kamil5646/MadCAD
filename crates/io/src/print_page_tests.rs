//! Print pages: PDF structure (offsets, lengths), SVG output and the checks.

use solidcraft_geom::Vec2;

use super::{PrintItem, PrintPage, page_pdf, page_svg};

fn a4() -> PrintPage {
    PrintPage {
        size_mm: Vec2::new(297.0, 210.0),
        items: vec![
            PrintItem::Stroke { pts: vec![Vec2::new(10.0, 10.0), Vec2::new(287.0, 10.0)], rgb: [0, 0, 0], width_mm: 0.5, dash_mm: vec![] },
            PrintItem::Stroke {
                pts: vec![Vec2::new(10.0, 20.0), Vec2::new(100.0, 20.0)],
                rgb: [229, 72, 77],
                width_mm: 0.18,
                dash_mm: vec![6.0, 1.5, 0.5, 1.5],
            },
            PrintItem::Fill { loops: vec![vec![Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), Vec2::new(0.0, 5.0)]], rgb: [0, 0, 0] },
        ],
    }
}

#[test]
fn the_pdf_has_a_valid_cross_reference_and_content_length() {
    let pdf = page_pdf(&a4()).unwrap();
    let text = String::from_utf8_lossy(&pdf).to_string();
    assert!(pdf.starts_with(b"%PDF-1.4"));
    assert!(text.trim_end().ends_with("%%EOF"));
    // startxref points at the xref table, and each offset at its object.
    let start: usize = text.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
    assert!(pdf[start..].starts_with(b"xref"));
    let table = &text[start..];
    for (n, line) in table.lines().skip(3).take(5).enumerate() {
        let off: usize = line[..10].parse().unwrap();
        assert!(pdf[off..].starts_with(format!("{} 0 obj", n + 1).as_bytes()), "object {}", n + 1);
    }
    // The page is A4 landscape in points.
    assert!(text.contains("/MediaBox [0 0 841.89 595.276]"), "{text}");
    // The stream's /Length is its byte count.
    let len: usize = text.split("/Length ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    let find = |needle: &[u8]| pdf.windows(needle.len()).position(|w| w == needle).unwrap();
    let (from, to) = (find(b">>\nstream\n") + 10, find(b"endstream"));
    assert_eq!(to - from, len);
    let body = std::str::from_utf8(&pdf[from..to]).unwrap();
    assert!(body.contains("[17.008 4.252 1.417 4.252] 0 d"), "the dash pattern in points: {body}");
    assert!(body.contains("f*"));
}

#[test]
fn the_svg_draws_strokes_and_fills_with_y_down() {
    let svg = String::from_utf8(page_svg(&a4()).unwrap()).unwrap();
    assert!(svg.contains("width=\"297mm\" height=\"210mm\""));
    assert!(svg.contains("points=\"10,200 287,200\""), "{svg}");
    assert!(svg.contains("stroke=\"#e5484d\"") && svg.contains("stroke-dasharray=\"6 1.5 0.5 1.5\""));
    assert!(svg.contains("fill-rule=\"evenodd\""));
}

#[test]
fn bad_pages_are_refused() {
    let mut p = a4();
    p.size_mm = Vec2::new(0.0, 10.0);
    assert!(page_pdf(&p).is_err());
    let mut p = a4();
    p.items.push(PrintItem::Stroke { pts: vec![Vec2::new(f64::NAN, 0.0), Vec2::new(1.0, 1.0)], rgb: [0; 3], width_mm: 1.0, dash_mm: vec![] });
    assert!(page_svg(&p).is_err());
    let mut p = a4();
    p.items.push(PrintItem::Stroke { pts: vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)], rgb: [0; 3], width_mm: 1.0, dash_mm: vec![0.0] });
    assert!(page_pdf(&p).is_err());
}
