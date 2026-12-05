//! Printing a MadCAD 2D drawing (`drafting`): one sheet (A4 to A0) with a border and a title
//! block, the drawing in a standard scale (or the one asked for), as PDF or SVG.
//!
//! What is printed: the drawing sketch's curves on visible layers (construction and projected
//! geometry is left out; centerlines are dash-dot), in their layer's colour, line type and weight
//! (or black, `monochrome`); its hatches; its dimensions with extension lines, arrows and values;
//! its text. Text, values and the title block are written as filled outlines, so the file needs
//! no fonts and shows every letter (Polish ones too) as drawn.

use serde_json::Value;
use solidcraft_geom::Vec2;
use solidcraft_io::print_page::{PrintItem, PrintPage, page_pdf, page_svg};
use solidcraft_sketch::{DimFrame, LinkGeom, Sketch, dim_frame, dim_layout_reaching, dim_reach, text_geometry};

use super::CommandSpec;
use super::drafting::{drafting_sketch, is_drafting};
use super::drafting_layers::{Layer, LayerLinetype, looks_for};
use crate::params::bad;
use crate::schema::drafting::{
    DraftingExportDxfParams, DraftingExportDxfResult, DraftingExportParams, DraftingExportResult, PrintFormat, PrintOrientation, PrintPaper,
};
use crate::schema::{TypedContract, output_schema_for};
use crate::{EngineError, Result, Session};

const EXPORT_CONTRACT: TypedContract<DraftingExportParams> = TypedContract::new();

/// The standard scales, as sketch millimetres per paper millimetre (10:1 to 1:10000).
pub const SCALES: [f64; 16] = [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0];
/// The border's distance from the paper edge, in mm.
const MARGIN: f64 = 10.0;
/// The title block's size, in mm.
const TITLE: Vec2 = Vec2 { x: 180.0, y: 28.0 };
/// The height of dimension values and drawing text, in mm.
const TEXT_MM: f64 = 3.5;
/// Line widths, in mm: visible outlines, thin lines (centerlines, dimensions, hatches).
const THICK: f64 = 0.35;
const THIN: f64 = 0.18;

fn drafting_enabled(s: &Session) -> std::result::Result<(), String> {
    if is_drafting(&s.doc) { Ok(()) } else { Err("the design is not a 2D drawing".into()) }
}

const DXF_CONTRACT: TypedContract<DraftingExportDxfParams> = TypedContract::new();

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("drafting.export_dxf", "Export Drawing DXF", crate::checked!("drafting.export_dxf", export_dxf))
        .icon("export")
        .noundo()
        .doc_only()
        .enabled(drafting_enabled)
        .contract(&DXF_CONTRACT)
        .output(output_schema_for::<DraftingExportDxfResult>)
        .params("path?: the .dxf file (without it the DXF comes back as text) → path, layers, entities: the drawing at full size on its layers (colours as the nearest AutoCAD colour), hatches, dimensions (lines and text) and text"),
    CommandSpec::new("drafting.export", "Print to PDF", crate::checked!("drafting.export", export))
    .icon("export")
    .noundo()
    .doc_only()
    .enabled(drafting_enabled)
    .contract(&EXPORT_CONTRACT)
    .output(output_schema_for::<DraftingExportResult>)
    .params("path?: file to write (.pdf or .svg; without it an SVG comes back as text), format?: pdf|svg, paper?: a4|a3|a2|a1|a0 (default a4), orientation?: landscape|portrait (default landscape), scale?: 1:N as N (10 = 1:10, 0.5 = 2:1; default: the largest standard scale that fits), monochrome?: bool, title?, author?, date?, labels?: {title, scale, date, author, sheet} → path, format, paper, scale, width_mm, height_mm"),
];

/// A paper's size in mm, landscape.
pub fn paper_mm(paper: PrintPaper) -> Vec2 {
    match paper {
        PrintPaper::A4 => Vec2::new(297.0, 210.0),
        PrintPaper::A3 => Vec2::new(420.0, 297.0),
        PrintPaper::A2 => Vec2::new(594.0, 420.0),
        PrintPaper::A1 => Vec2::new(841.0, 594.0),
        PrintPaper::A0 => Vec2::new(1189.0, 841.0),
    }
}

/// A scale as it is written: `1:10`, `2:1`, `1:1`.
pub fn scale_text(k: f64) -> String {
    let n = |v: f64| if (v - v.round()).abs() < 1e-9 { format!("{}", v.round() as i64) } else { format!("{v}") };
    if k >= 1.0 { format!("1:{}", n(k)) } else { format!("{}:1", n(1.0 / k)) }
}

/// A measured value as a drawing writes it: up to two decimals, no trailing zeros.
pub fn value_text(v: f64) -> String {
    let s = format!("{:.2}", (v * 100.0).round() / 100.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// A dimension's value text: the length, `R` or `Ø` and the size, or degrees.
fn dimension_text(frame: &DimFrame, unit: f64) -> String {
    match *frame {
        DimFrame::Linear { p0, p1, dir } => value_text((p1 - p0).dot(dir).abs() / unit),
        DimFrame::Radial { radius, diameter, .. } => {
            if diameter {
                format!("Ø{}", value_text(2.0 * radius / unit))
            } else {
                format!("R{}", value_text(radius / unit))
            }
        }
        DimFrame::Angular { sweep, .. } => format!("{}°", value_text(sweep.abs().to_degrees())),
        DimFrame::ArcLength { radius, sweep, .. } => value_text((radius * sweep).abs() / unit),
    }
}

/// Sampled points of an outline piece of text.
fn piece_points(g: &LinkGeom) -> Vec<Vec2> {
    match g {
        LinkGeom::Line(a, b) => vec![*a, *b],
        LinkGeom::Arc { c, a, b } => {
            let r = c.dist(*a);
            let a0 = (a.y - c.y).atan2(a.x - c.x);
            let mut a1 = (b.y - c.y).atan2(b.x - c.x);
            if a1 <= a0 {
                a1 += std::f64::consts::TAU;
            }
            (0..=16).map(|i| a0 + (a1 - a0) * f64::from(i) / 16.0).map(|t| Vec2::new(c.x + r * t.cos(), c.y + r * t.sin())).collect()
        }
        LinkGeom::Conic { a, apex, b, rho } => {
            let w = rho / (1.0 - rho);
            (0..=8)
                .map(|i| {
                    let t = f64::from(i) / 8.0;
                    let (u, v, m) = ((1.0 - t) * (1.0 - t), t * t, 2.0 * w * t * (1.0 - t));
                    (*a * u + *apex * m + *b * v) / (u + m + v)
                })
                .collect()
        }
        LinkGeom::Circle(c, r) => {
            (0..=32).map(|i| f64::from(i) * std::f64::consts::TAU / 32.0).map(|t| Vec2::new(c.x + r * t.cos(), c.y + r * t.sin())).collect()
        }
        _ => Vec::new(),
    }
}

/// `text` as filled outline loops `height_mm` tall with its middle at `centre` (paper mm).
fn text_loops(text: &str, centre: Vec2, height_mm: f64, align_left: bool) -> Vec<Vec<Vec2>> {
    let Ok(pieces) = text_geometry(text, Vec2::ZERO, height_mm, 0.0) else { return Vec::new() };
    // Pieces come contour by contour, each starting where the one before ends; a contour is
    // done when it is back at its start.
    let mut loops: Vec<Vec<Vec2>> = Vec::new();
    let closed = |l: &Vec<Vec2>| l.len() > 2 && l.first().zip(l.last()).is_some_and(|(a, b)| a.dist(*b) < 1e-6);
    for g in &pieces {
        let pts = piece_points(g);
        let Some(first) = pts.first().copied() else { continue };
        match loops.last_mut() {
            Some(l) if !closed(l) && l.last().is_some_and(|e| e.dist(first) < 1e-6) => l.extend(pts.into_iter().skip(1)),
            _ => loops.push(pts),
        }
    }
    let (mut lo, mut hi) = (Vec2::new(f64::INFINITY, f64::INFINITY), Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY));
    for p in loops.iter().flatten() {
        lo = Vec2::new(lo.x.min(p.x), lo.y.min(p.y));
        hi = Vec2::new(hi.x.max(p.x), hi.y.max(p.y));
    }
    if !lo.x.is_finite() {
        return Vec::new();
    }
    let shift = if align_left { Vec2::new(centre.x - lo.x, centre.y - height_mm * 0.5) } else { centre - (lo + hi) * 0.5 };
    loops.into_iter().map(|l| l.into_iter().map(|p| p + shift).collect()).collect()
}

/// The width of `text` set `height_mm` tall, in mm.
fn text_width(text: &str, height_mm: f64) -> f64 {
    text_geometry(text, Vec2::ZERO, height_mm, 0.0)
        .ok()
        .map(|pieces| {
            let xs: Vec<f64> = pieces.iter().flat_map(piece_points).map(|p| p.x).collect();
            xs.iter().copied().fold(f64::NEG_INFINITY, f64::max) - xs.iter().copied().fold(f64::INFINITY, f64::min)
        })
        .filter(|w| w.is_finite())
        .unwrap_or(text.chars().count() as f64 * height_mm * 0.6)
}

/// A dash pattern in paper mm for a line type.
fn dashes(t: LayerLinetype) -> Vec<f64> {
    match t {
        LayerLinetype::Continuous => vec![],
        LayerLinetype::Dashed => vec![3.0, 1.5],
        LayerLinetype::Dashdot => vec![6.0, 1.5, 0.5, 1.5],
        LayerLinetype::Dotted => vec![0.3, 1.2],
    }
}

/// What the drawing puts on paper, in sketch coordinates, before the scale is known.
struct Marks {
    /// Polylines with their colour, width (paper mm) and dashes (paper mm).
    strokes: Vec<(Vec<Vec2>, [u8; 3], f64, Vec<f64>)>,
    /// Dimensions: frame, stored text place and value text.
    dims: Vec<(DimFrame, Option<Vec2>, String, [Option<(Vec2, Vec2)>; 2])>,
}

fn colour_of(layer: &Layer, monochrome: bool) -> [u8; 3] {
    if monochrome { [0, 0, 0] } else { layer.rgb().unwrap_or([0, 0, 0]) }
}

fn collect(s: &Session, sk: &Sketch, profiles: &[solidcraft_sketch::Profile], id: u64, monochrome: bool) -> Marks {
    let looks = looks_for(&s.doc, id);
    let unit = if s.doc.units == "in" { 25.4 } else { 1.0 };
    let mut strokes = Vec::new();
    for (i, c) in sk.curves.iter().enumerate() {
        let text = sk.is_text_curve(i);
        if (c.link.is_some() && !text) || c.infinite || (c.construction && !c.centerline) {
            continue;
        }
        let layer = looks.as_ref().map(|l| l.of(&c.id).clone()).unwrap_or_else(Layer::default_layer);
        if !layer.visible {
            continue;
        }
        let dash = if c.centerline { dashes(LayerLinetype::Dashdot) } else { dashes(layer.linetype) };
        let width = if layer.weight > 0.0 {
            layer.weight
        } else if c.centerline || text {
            THIN
        } else {
            THICK
        };
        let pts = sk.polyline(i);
        if pts.len() >= 2 {
            strokes.push((pts, colour_of(&layer, monochrome), width, dash));
        }
    }
    let all = super::drafting_layers::layers(&s.doc);
    for (hatch, lines) in super::drafting_hatch::drawing_hatch_lines(&s.doc, profiles) {
        let Some(layer) = super::drafting_hatch::hatch_layer(&all, &hatch).filter(|l| l.visible) else { continue };
        let rgb = colour_of(layer, monochrome);
        strokes.extend(lines.into_iter().map(|(a, b)| (vec![a, b], rgb, THIN, Vec::new())));
    }
    let mut dims = Vec::new();
    if !sk.view.hide_dimensions {
        for c in sk.constraints.iter().filter(|c| c.kind.is_dimension()) {
            if let Some(frame) = dim_frame(sk, &c.kind) {
                dims.push((frame, c.text, dimension_text(&frame, unit), dim_reach(sk, &c.kind)));
            }
        }
    }
    Marks { strokes, dims }
}

/// Where a dimension's value goes on paper: where it was placed, else, for a linear dimension, at
/// the usual distance on the side away from `centre` (the drawing's middle), so a dimension
/// nobody moved stands outside the part, as drawings have them, not across its hatching.
fn outward(frame: &DimFrame, text: Option<Vec2>, px: f64, centre: Vec2) -> Option<Vec2> {
    if text.is_some() {
        return text;
    }
    let DimFrame::Linear { p0, p1, dir } = *frame else { return None };
    let t = solidcraft_sketch::default_text_offset(frame, px);
    let (m, n) = ((p0 + p1) * 0.5, dir.perp());
    let inside = (m + n * t.y).dist(centre) < m.dist(centre);
    Some(if inside { Vec2::new(t.x, -t.y) } else { t })
}

/// The middle of the box around `points` (the origin for none).
fn middle<'a>(points: impl Iterator<Item = &'a Vec2>) -> Vec2 {
    let (mut lo, mut hi) = (Vec2::new(f64::INFINITY, f64::INFINITY), Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY));
    for p in points {
        lo = Vec2::new(lo.x.min(p.x), lo.y.min(p.y));
        hi = Vec2::new(hi.x.max(p.x), hi.y.max(p.y));
    }
    if lo.x.is_finite() { (lo + hi) * 0.5 } else { Vec2::ZERO }
}

/// The page: the drawing at `k` sketch mm per paper mm, centred in the drawing area.
fn layout(marks: &Marks, k: f64, size: Vec2) -> (Vec<PrintItem>, Vec2, Vec2) {
    // Dimensions print black, as a drawing's annotations do.
    let dim_rgb = [0, 0, 0];
    // Dimension lines in sketch units, at this scale: arrows 3 mm, values TEXT_MM tall.
    let px = 3.0 / 9.0 * k;
    let drawing_middle = middle(marks.strokes.iter().flat_map(|s| s.0.iter()));
    let mut dim_marks: Vec<(Vec<Vec<Vec2>>, Vec<(Vec2, Vec2)>, Vec2, &str)> = Vec::new();
    for (frame, text, value, reach) in &marks.dims {
        let half = Vec2::new((text_width(value, TEXT_MM) * 0.5 + 1.0) * k, (TEXT_MM * 0.5 + 0.8) * k);
        let l = dim_layout_reaching(frame, outward(frame, *text, px, drawing_middle), px, half, *reach);
        dim_marks.push((l.lines, l.arrows, l.text, value.as_str()));
    }
    let (mut lo, mut hi) = (Vec2::new(f64::INFINITY, f64::INFINITY), Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY));
    let mut grow = |p: Vec2| {
        lo = Vec2::new(lo.x.min(p.x), lo.y.min(p.y));
        hi = Vec2::new(hi.x.max(p.x), hi.y.max(p.y));
    };
    for p in marks.strokes.iter().flat_map(|s| s.0.iter()) {
        grow(*p);
    }
    for (lines, _, t, _) in &dim_marks {
        lines.iter().flatten().for_each(|p| grow(*p));
        grow(*t);
    }
    let area_lo = Vec2::new(MARGIN + 5.0, MARGIN + TITLE.y + 5.0);
    let area_hi = Vec2::new(size.x - MARGIN - 5.0, size.y - MARGIN - 5.0);
    let centre_paper = (area_lo + area_hi) * 0.5;
    let centre = if lo.x.is_finite() { (lo + hi) * 0.5 } else { Vec2::ZERO };
    let to_paper = |p: Vec2| centre_paper + (p - centre) / k;
    let mut items = Vec::new();
    for (pts, rgb, width, dash) in &marks.strokes {
        items.push(PrintItem::Stroke { pts: pts.iter().map(|p| to_paper(*p)).collect(), rgb: *rgb, width_mm: *width, dash_mm: dash.clone() });
    }
    for (lines, arrows, t, value) in &dim_marks {
        for line in lines {
            items.push(PrintItem::Stroke { pts: line.iter().map(|p| to_paper(*p)).collect(), rgb: dim_rgb, width_mm: THIN, dash_mm: vec![] });
        }
        for (tip, dir) in arrows {
            let (tip, d) = (to_paper(*tip), *dir);
            let n = d.perp();
            let base = tip - d * 3.0;
            items.push(PrintItem::Fill { loops: vec![vec![tip, base + n * 0.5, base - n * 0.5]], rgb: dim_rgb });
        }
        items.push(PrintItem::Fill { loops: text_loops(value, to_paper(*t), TEXT_MM, false), rgb: dim_rgb });
    }
    let extent = if lo.x.is_finite() { (hi - lo) / k } else { Vec2::ZERO };
    (items, extent, area_hi - area_lo)
}

/// Today's date as YYYY-MM-DD (UTC).
fn today() -> String {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400) as i64;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The border and the title block, with its fields.
fn sheet(size: Vec2, fields: &[(&str, String)]) -> Vec<PrintItem> {
    let black = [0, 0, 0];
    let rect = |lo: Vec2, hi: Vec2, w: f64| PrintItem::Stroke {
        pts: vec![lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y), lo],
        rgb: black,
        width_mm: w,
        dash_mm: vec![],
    };
    let mut out = vec![rect(Vec2::new(MARGIN, MARGIN), Vec2::new(size.x - MARGIN, size.y - MARGIN), 0.5)];
    let lo = Vec2::new(size.x - MARGIN - TITLE.x, MARGIN);
    let hi = Vec2::new(size.x - MARGIN, MARGIN + TITLE.y);
    out.push(rect(lo, hi, 0.5));
    // Two rows: the title across the top; scale, date, author and sheet below.
    let mid = lo.y + TITLE.y * 0.5;
    out.push(PrintItem::Stroke { pts: vec![Vec2::new(lo.x, mid), Vec2::new(hi.x, mid)], rgb: black, width_mm: 0.25, dash_mm: vec![] });
    let cells = fields.len().saturating_sub(1).max(1);
    let cell_w = TITLE.x / cells as f64;
    for i in 1..cells {
        let x = lo.x + cell_w * i as f64;
        out.push(PrintItem::Stroke { pts: vec![Vec2::new(x, lo.y), Vec2::new(x, mid)], rgb: black, width_mm: 0.25, dash_mm: vec![] });
    }
    let field = |label: &str, value: &str, at: Vec2, h: f64| {
        let mut loops = text_loops(label, Vec2::new(at.x + 1.5, at.y + TITLE.y * 0.5 - 2.6), 1.8, true);
        loops.extend(text_loops(value, Vec2::new(at.x + 1.5, at.y + h * 0.5 + 2.6), h, true));
        PrintItem::Fill { loops, rgb: black }
    };
    if let Some((label, value)) = fields.first() {
        out.push(field(label, value, Vec2::new(lo.x, mid), 5.0));
    }
    for (i, (label, value)) in fields.iter().skip(1).enumerate() {
        out.push(field(label, value, Vec2::new(lo.x + cell_w * i as f64, lo.y), 3.0));
    }
    out
}

fn export(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drafting.export";
    let a: DraftingExportParams = serde_json::from_value(p.clone()).map_err(|e| bad(cmd, e.to_string()))?;
    let id = drafting_sketch(&s.doc).ok_or_else(|| bad(cmd, "the drawing has no sketch"))?;
    let st = s.world_state();
    let ss = st.sketch(id).ok_or_else(|| EngineError::Other("the drawing is not evaluated".into()))?;
    let monochrome = a.monochrome.unwrap_or(false);
    let marks = collect(s, &ss.sketch, &ss.profiles, id, monochrome);
    if marks.strokes.is_empty() && marks.dims.is_empty() {
        return Err(bad(cmd, "the drawing is empty"));
    }
    let paper = a.paper.unwrap_or(PrintPaper::A4);
    let mut size = paper_mm(paper);
    if a.orientation == Some(PrintOrientation::Portrait) {
        size = Vec2::new(size.y, size.x);
    }
    let format = a.format.unwrap_or_else(|| {
        if a.path.as_deref().is_some_and(|p| p.to_ascii_lowercase().ends_with(".svg")) { PrintFormat::Svg } else { PrintFormat::Pdf }
    });
    // The scale: the one asked for, or the largest standard one the drawing fits at.
    let k = match a.scale {
        Some(n) if n.is_finite() && n > 0.0 && n <= 1e6 => n,
        Some(_) => return Err(bad(cmd, "`scale` is N of 1:N, above 0 (0.5 is 2:1)")),
        None => {
            let fits = |k: f64| {
                let (_, extent, area) = layout(&marks, k, size);
                extent.x <= area.x && extent.y <= area.y
            };
            SCALES.iter().copied().find(|k| fits(*k)).unwrap_or(SCALES[SCALES.len() - 1])
        }
    };
    let (items, extent, area) = layout(&marks, k, size);
    let labels = a.labels.unwrap_or_default();
    let label = |v: &Option<String>, d: &str| v.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| d.to_string());
    let paper_name = format!("{paper:?}").to_uppercase();
    let author = a
        .author
        .or_else(|| s.doc.metadata.author().map(str::to_string))
        .or_else(|| s.doc.metadata.organization().map(str::to_string))
        .unwrap_or_default();
    let fields = [
        (label(&labels.title, "Title"), a.title.unwrap_or_else(|| s.doc.name.clone())),
        (label(&labels.scale, "Scale"), scale_text(k)),
        (label(&labels.date, "Date"), a.date.unwrap_or_else(today)),
        (label(&labels.author, "Author"), author),
        (label(&labels.sheet, "Sheet"), paper_name.clone()),
    ];
    let fields: Vec<(&str, String)> = fields.iter().map(|(l, v)| (l.as_str(), v.chars().take(80).collect())).collect();
    let mut page = PrintPage { size_mm: size, items: sheet(size, &fields) };
    page.items.extend(items);
    let bytes = match format {
        PrintFormat::Pdf => page_pdf(&page),
        PrintFormat::Svg => page_svg(&page),
    }
    .map_err(|e| bad(cmd, e.to_string()))?;
    let fits = extent.x <= area.x + 1e-6 && extent.y <= area.y + 1e-6;
    let mut reply = DraftingExportResult {
        path: None,
        format,
        paper: paper_name,
        scale: scale_text(k),
        width_mm: size.x,
        height_mm: size.y,
        fits,
        svg: None,
        param_warnings: Vec::new(),
    };
    match a.path.filter(|p| !p.trim().is_empty()) {
        Some(path) => {
            solidcraft_io::vfs::write(&path, &bytes).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
            reply.path = Some(path);
        }
        None if format == PrintFormat::Svg => reply.svg = Some(String::from_utf8_lossy(&bytes).into_owned()),
        None => return Err(bad(cmd, "a PDF needs a `path` to write to")),
    }
    serde_json::to_value(reply).map_err(|e| EngineError::Other(e.to_string()))
}

/// The AutoCAD colour index nearest `rgb` among the standard ones (7: white or black).
pub fn nearest_aci(rgb: Option<[u8; 3]>) -> i16 {
    const ACI: [(i16, [u8; 3]); 9] = [
        (1, [255, 0, 0]),
        (2, [255, 255, 0]),
        (3, [0, 255, 0]),
        (4, [0, 255, 255]),
        (5, [0, 0, 255]),
        (6, [255, 0, 255]),
        (8, [128, 128, 128]),
        (9, [192, 192, 192]),
        (7, [0, 0, 0]),
    ];
    let Some(c) = rgb else { return 7 };
    let d = |a: [u8; 3]| a.iter().zip(c).map(|(x, y)| (i32::from(*x) - i32::from(y)).pow(2)).sum::<i32>();
    ACI.iter().min_by_key(|(_, a)| d(*a)).map_or(7, |(i, _)| *i)
}

fn export_dxf(s: &mut Session, p: &Value) -> Result<Value> {
    use solidcraft_io::{DxfEntity, DxfLayer, DxfLinetype, DxfShape, seg_shape, write_dxf_drawing};
    let cmd = "drafting.export_dxf";
    let a: DraftingExportDxfParams = serde_json::from_value(p.clone()).map_err(|e| bad(cmd, e.to_string()))?;
    let id = drafting_sketch(&s.doc).ok_or_else(|| bad(cmd, "the drawing has no sketch"))?;
    let st = s.world_state();
    let ss = st.sketch(id).ok_or_else(|| EngineError::Other("the drawing is not evaluated".into()))?;
    let sk = &ss.sketch;
    let all = super::drafting_layers::layers(&s.doc);
    let looks = looks_for(&s.doc, id);
    let mut layers: Vec<DxfLayer> = all
        .iter()
        .map(|l| DxfLayer {
            name: l.name.clone(),
            color: nearest_aci(l.rgb()),
            linetype: match l.linetype {
                LayerLinetype::Continuous => DxfLinetype::Continuous,
                LayerLinetype::Dashed | LayerLinetype::Dashdot => DxfLinetype::Dashed,
                LayerLinetype::Dotted => DxfLinetype::Hidden,
            },
        })
        .collect();
    let dims_layer = "DIMENSIONS".to_string();
    layers.push(DxfLayer::new(dims_layer.clone(), 7));
    let mut entities = Vec::new();
    for (i, c) in sk.curves.iter().enumerate() {
        if (c.link.is_some() && !sk.is_text_curve(i)) || c.infinite || (c.construction && !c.centerline) {
            continue;
        }
        let layer = looks.as_ref().map_or_else(|| "0".to_string(), |l| l.of(&c.id).name.clone());
        let segs = sk.exact_segs(i).unwrap_or_else(|| sk.segs(i));
        entities.extend(segs.iter().map(|g| DxfEntity { layer: layer.clone(), shape: seg_shape(g) }));
    }
    for (hatch, lines) in super::drafting_hatch::drawing_hatch_lines(&s.doc, &ss.profiles) {
        entities.extend(lines.into_iter().map(|(a, b)| DxfEntity { layer: hatch.layer.clone(), shape: DxfShape::Line(a, b) }));
    }
    let unit = if s.doc.units == "in" { 25.4 } else { 1.0 };
    if !sk.view.hide_dimensions {
        // Laid out as on a 1:1 print: 3 mm arrows, 3.5 mm values.
        let px = 3.0 / 9.0;
        let polylines: Vec<Vec<Vec2>> = (0..sk.curves.len()).map(|i| sk.polyline(i)).collect();
        let drawing_middle = middle(polylines.iter().flatten());
        for c in sk.constraints.iter().filter(|c| c.kind.is_dimension()) {
            let Some(frame) = dim_frame(sk, &c.kind) else { continue };
            let value = dimension_text(&frame, unit);
            let half = Vec2::new(text_width(&value, TEXT_MM) * 0.5 + 1.0, TEXT_MM * 0.5 + 0.8);
            let l = dim_layout_reaching(&frame, outward(&frame, c.text, px, drawing_middle), px, half, dim_reach(sk, &c.kind));
            for line in l.lines {
                entities.push(DxfEntity { layer: dims_layer.clone(), shape: DxfShape::Polyline { points: line } });
            }
            for (tip, d) in l.arrows {
                let base = tip - d * 3.0;
                let n = d.perp();
                entities
                    .push(DxfEntity { layer: dims_layer.clone(), shape: DxfShape::Polyline { points: vec![base + n * 0.5, tip, base - n * 0.5] } });
            }
            let text = value.replace('Ø', "%%c").replace('°', "%%d");
            entities.push(DxfEntity {
                layer: dims_layer.clone(),
                shape: DxfShape::Text { at: l.text - Vec2::new(0.0, TEXT_MM * 0.5), height: TEXT_MM, angle_deg: 0.0, text },
            });
        }
    }
    if entities.is_empty() {
        return Err(bad(cmd, "the drawing is empty"));
    }
    let text = write_dxf_drawing(&layers, &entities).map_err(|e| bad(cmd, e.to_string()))?;
    let mut reply = DraftingExportDxfResult { path: None, layers: layers.len(), entities: entities.len(), dxf: None, param_warnings: Vec::new() };
    match a.path.filter(|p| !p.trim().is_empty()) {
        Some(path) => {
            solidcraft_io::vfs::write(&path, text.as_bytes()).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
            reply.path = Some(path);
        }
        None => reply.dxf = Some(text),
    }
    serde_json::to_value(reply).map_err(|e| EngineError::Other(e.to_string()))
}

#[cfg(test)]
#[path = "drafting_print_tests.rs"]
mod tests;
