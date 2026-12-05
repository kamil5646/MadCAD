//! One printed page of a MadCAD 2D drawing in a file: PDF (1.4, one page, vector strokes and
//! even-odd fills, no fonts: text arrives already as filled outlines) and SVG.
//!
//! Coordinates are millimetres from the page's lower-left corner, x to the right and y up. A
//! stroke is `width_mm` wide, round-capped and round-joined, optionally dashed (`dash_mm`: on,
//! off, on, off… lengths along the line). Pages are checked before anything is written: finite
//! numbers, a page side of at most [`MAX_SIDE_MM`] and at most [`MAX_POINTS`] points in all.

use std::fmt::Write as _;

use solidcraft_geom::Vec2;

/// The longest side a page may have, in millimetres.
pub const MAX_SIDE_MM: f64 = 5000.0;
/// The most points a page may hold in all.
pub const MAX_POINTS: usize = 4_000_000;

/// One mark on the page.
#[derive(Clone, Debug, PartialEq)]
pub enum PrintItem {
    /// A polyline.
    Stroke { pts: Vec<Vec2>, rgb: [u8; 3], width_mm: f64, dash_mm: Vec<f64> },
    /// Closed loops painted even-odd (a loop inside another is a hole).
    Fill { loops: Vec<Vec<Vec2>>, rgb: [u8; 3] },
}

/// A page: its size and its marks in paint order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrintPage {
    pub size_mm: Vec2,
    pub items: Vec<PrintItem>,
}

/// Why a page can't be written.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("print page: {0}")]
pub struct PageError(pub String);

impl PrintPage {
    /// Check the page before a writer reads it.
    pub fn check(&self) -> Result<(), PageError> {
        let side = |v: f64| v.is_finite() && v > 0.0 && v <= MAX_SIDE_MM;
        if !side(self.size_mm.x) || !side(self.size_mm.y) {
            return Err(PageError(format!("each side of the page is above 0 and at most {MAX_SIDE_MM} mm")));
        }
        let mut points = 0usize;
        let finite = |p: &Vec2| p.x.is_finite() && p.y.is_finite() && p.x.abs() < 1e7 && p.y.abs() < 1e7;
        for item in &self.items {
            match item {
                PrintItem::Stroke { pts, width_mm, dash_mm, .. } => {
                    points += pts.len();
                    if !pts.iter().all(finite) || !(width_mm.is_finite() && *width_mm > 0.0 && *width_mm <= 20.0) {
                        return Err(PageError("a stroke has a point or width out of range".into()));
                    }
                    if dash_mm.len() > 16 || dash_mm.iter().any(|d| !(d.is_finite() && *d > 0.0 && *d < 1000.0)) {
                        return Err(PageError("a dash pattern is out of range".into()));
                    }
                }
                PrintItem::Fill { loops, .. } => {
                    points += loops.iter().map(Vec::len).sum::<usize>();
                    if !loops.iter().flatten().all(finite) {
                        return Err(PageError("a fill has a point out of range".into()));
                    }
                }
            }
            if points > MAX_POINTS {
                return Err(PageError(format!("more than {MAX_POINTS} points")));
            }
        }
        Ok(())
    }
}

/// Millimetres to PDF points.
fn pt(mm: f64) -> f64 {
    mm * 72.0 / 25.4
}

/// A number as PDF and SVG take it: at most 3 decimals, no exponent, no `-0`.
fn num(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    let r = if r == 0.0 { 0.0 } else { r };
    let s = format!("{r:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" { "0".into() } else { s.to_string() }
}

fn colour(rgb: [u8; 3]) -> String {
    rgb.iter().map(|c| num(f64::from(*c) / 255.0)).collect::<Vec<_>>().join(" ")
}

/// The page as a one-page PDF.
pub fn page_pdf(page: &PrintPage) -> Result<Vec<u8>, PageError> {
    page.check()?;
    let mut content = String::new();
    content.push_str("1 J 1 j\n");
    for item in &page.items {
        match item {
            PrintItem::Stroke { pts, rgb, width_mm, dash_mm } => {
                if pts.len() < 2 {
                    continue;
                }
                let dash: Vec<String> = dash_mm.iter().map(|d| num(pt(*d))).collect();
                let _ = writeln!(content, "{} RG {} w [{}] 0 d", colour(*rgb), num(pt(*width_mm)), dash.join(" "));
                for (i, p) in pts.iter().enumerate() {
                    let _ = writeln!(content, "{} {} {}", num(pt(p.x)), num(pt(p.y)), if i == 0 { "m" } else { "l" });
                }
                content.push_str("S\n");
            }
            PrintItem::Fill { loops, rgb } => {
                let loops: Vec<&Vec<Vec2>> = loops.iter().filter(|l| l.len() >= 3).collect();
                if loops.is_empty() {
                    continue;
                }
                let _ = writeln!(content, "{} rg", colour(*rgb));
                for l in loops {
                    for (i, p) in l.iter().enumerate() {
                        let _ = writeln!(content, "{} {} {}", num(pt(p.x)), num(pt(p.y)), if i == 0 { "m" } else { "l" });
                    }
                    content.push_str("h\n");
                }
                content.push_str("f*\n");
            }
        }
    }
    let (w, h) = (num(pt(page.size_mm.x)), num(pt(page.size_mm.y)));
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents 4 0 R /Resources << >> >>"),
        format!("<< /Length {} >>\nstream\n{content}endstream", content.len()),
        "<< /Producer (MadCAD) >>".to_string(),
    ];
    let mut out = String::from("%PDF-1.4\n%\u{e2}\u{e3}\u{cf}\u{d3}\n");
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        let _ = write!(out, "{} 0 obj\n{body}\nendobj\n", i + 1);
    }
    let xref = out.len();
    let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for o in offsets {
        let _ = writeln!(out, "{o:010} 00000 n ");
    }
    let _ = write!(out, "trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1);
    Ok(out.into_bytes())
}

/// The page as SVG (millimetre units, y down as SVG has it).
pub fn page_svg(page: &PrintPage) -> Result<Vec<u8>, PageError> {
    page.check()?;
    let (w, h) = (page.size_mm.x, page.size_mm.y);
    let y = |v: f64| num(h - v);
    let hex = |c: [u8; 3]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{0}mm\" height=\"{1}mm\" viewBox=\"0 0 {0} {1}\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
        num(w),
        num(h)
    );
    let _ = writeln!(out, "<rect width=\"{}\" height=\"{}\" fill=\"#ffffff\"/>", num(w), num(h));
    for item in &page.items {
        match item {
            PrintItem::Stroke { pts, rgb, width_mm, dash_mm } => {
                if pts.len() < 2 {
                    continue;
                }
                let d: Vec<String> = pts.iter().map(|p| format!("{},{}", num(p.x), y(p.y))).collect();
                let dash = if dash_mm.is_empty() {
                    String::new()
                } else {
                    format!(" stroke-dasharray=\"{}\"", dash_mm.iter().map(|d| num(*d)).collect::<Vec<_>>().join(" "))
                };
                let _ = writeln!(
                    out,
                    "<polyline fill=\"none\" stroke=\"{}\" stroke-width=\"{}\"{dash} points=\"{}\"/>",
                    hex(*rgb),
                    num(*width_mm),
                    d.join(" ")
                );
            }
            PrintItem::Fill { loops, rgb } => {
                let mut d = String::new();
                for l in loops.iter().filter(|l| l.len() >= 3) {
                    for (i, p) in l.iter().enumerate() {
                        let _ = write!(d, "{}{} {} ", if i == 0 { "M" } else { "L" }, num(p.x), y(p.y));
                    }
                    d.push_str("Z ");
                }
                if !d.is_empty() {
                    let _ = writeln!(out, "<path fill=\"{}\" fill-rule=\"evenodd\" d=\"{}\"/>", hex(*rgb), d.trim_end());
                }
            }
        }
    }
    out.push_str("</svg>\n");
    Ok(out.into_bytes())
}

#[cfg(test)]
#[path = "print_page_tests.rs"]
mod tests;
