//! Generate a printable sheet of QR codes.
//!
//! Each QR code is rendered at an exact physical size (default 2 cm square) and
//! laid out in a grid on US-Letter / ANSI-A pages. Two outputs are written:
//!
//!   * page-NNN.svg  — one file per page (vector, exact size)
//!   * codes.pdf     — a single multi-page PDF (vector, exact size, opens anywhere)
//!
//! Both use real physical units, so as long as you print at 100% scale
//! ("Actual size", NOT "fit to page"), each code measures exactly 2 cm.
//!
//! Run with:  cargo run --bin qrgen

use std::fmt::Write as _;
use std::fs;

use qrcode::{Color, EcLevel, QrCode, Version};

// ---------------------------------------------------------------------------
// EDIT THIS SECTION
// ---------------------------------------------------------------------------

/// Prefix prepended to every encoded value. The QR encodes `PREFIX` + number.
const PREFIX: &str = "MQEBC";

/// First sequential number to encode (inclusive).
const START: u64 = 1;

/// Number of codes to generate.
const COUNT: u64 = 5000;

/// Zero-pad the number to this many digits (e.g. 5 -> "00001"). 0 = no padding.
const PAD_DIGITS: usize = 5;

/// Physical size of each QR square, in millimetres. 20.0 mm = 2 cm.
const QR_SIZE_MM: f64 = 25.4;

/// Error-correction level: how much of the code can be damaged/dirty and still
/// scan. Higher = more robust, but adds data so the code needs more (smaller)
/// modules at a fixed physical size.
///   EcLevel::L  ~7%   EcLevel::M ~15%   EcLevel::Q ~25%   EcLevel::H ~30%
const EC_LEVEL: EcLevel = EcLevel::Q;

// ---------------------------------------------------------------------------
// Page + layout geometry (millimetres). US Letter = 8.5" x 11".
// ---------------------------------------------------------------------------

const PAGE_W_MM: f64 = 215.9; // 8.5 in
const PAGE_H_MM: f64 = 279.4; // 11 in
const MARGIN_LR_MM: f64 = 6.35; // printable margin on all sides
const MARGIN_TB_MM: f64 = 12.7; // printable margin on all sides
const GUTTER_MM: f64 = 0.0; // space between adjacent codes

/// A rendered QR code as a square grid of modules (true = dark), plus the
/// 4-module quiet zone the spec requires for reliable scanning.
struct Qr {
    modules: usize, // modules per side, excluding quiet zone
    dark: Vec<bool>, // row-major, length modules * modules
}

const QUIET: usize = 2;

impl Qr {
    fn encode(data: &str) -> (Qr, Version) {
        let code = QrCode::with_error_correction_level(data.as_bytes(), EC_LEVEL)
            .expect("data too large for a single QR code");
        let modules = code.width();
        let dark = code.to_colors().iter().map(|c| *c == Color::Dark).collect();
        (Qr { modules, dark }, code.version())
    }

    /// Total side length in modules, including quiet zone on both sides.
    fn total(&self) -> usize {
        self.modules + 2 * QUIET
    }
}

/// Where each code sits on which page, in millimetres from the top-left.
struct Placement {
    page: usize,
    x: f64,
    y: f64,
    qr: Qr,
}

fn main() -> std::io::Result<()> {
    // How many cells fit across / down within the printable area.
    let usable_w = PAGE_W_MM - 2.0 * MARGIN_LR_MM;
    let usable_h = PAGE_H_MM - 2.0 * MARGIN_TB_MM;
    let cols = ((usable_w + GUTTER_MM) / (QR_SIZE_MM + GUTTER_MM)).floor() as usize;
    let rows = ((usable_h + GUTTER_MM) / (QR_SIZE_MM + GUTTER_MM)).floor() as usize;
    let per_page = cols * rows;

    // Encode every code and compute its placement.
    let mut placements = Vec::new();
    let mut reported = false;
    for (i, n) in (START..START + COUNT).enumerate() {
        let value = format!("{PREFIX}{:0>width$}", n, width = PAD_DIGITS);
        let (qr, version) = Qr::encode(&value);

        if !reported {
            report_settings(&value, &qr, version);
            reported = true;
        }

        let page = i / per_page;
        let idx = i % per_page;
        let (col, row) = (idx % cols, idx / cols);
        placements.push(Placement {
            page,
            x: MARGIN_LR_MM + col as f64 * (QR_SIZE_MM + GUTTER_MM),
            y: MARGIN_TB_MM + row as f64 * (QR_SIZE_MM + GUTTER_MM),
            qr,
        });
    }
    let pages = placements.last().map_or(0, |p| p.page) + 1;
    println!("Layout: {cols} x {rows} = {per_page} codes/page  ->  {pages} page(s)");

    write_svg(&placements, pages)?;
    write_pdf(&placements, pages)?;
    Ok(())
}

/// Print the effective QR settings and capacity for the chosen EC level.
fn report_settings(value: &str, qr: &Qr, version: Version) {
    let ver = match version {
        Version::Normal(v) => v,
        Version::Micro(v) => v,
    };
    let module_mm = QR_SIZE_MM / qr.total() as f64;
    println!("Payload: {:?} ({} bytes)", value, value.len());
    println!(
        "QR: version {ver} ({}x{} modules) + quiet zone, EC {:?}, module = {:.3} mm ({:.0} um)",
        qr.modules, qr.modules, EC_LEVEL, module_mm, module_mm * 1000.0
    );
}

// ---------------------------------------------------------------------------
// SVG output (one file per page, millimetre coordinate system).
// ---------------------------------------------------------------------------

fn write_svg(placements: &[Placement], pages: usize) -> std::io::Result<()> {
    for page in 0..pages {
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{PAGE_W_MM}mm" height="{PAGE_H_MM}mm" viewBox="0 0 {PAGE_W_MM} {PAGE_H_MM}">
<rect width="{PAGE_W_MM}" height="{PAGE_H_MM}" fill="white"/>
"#
        );
        for p in placements.iter().filter(|p| p.page == page) {
            let m = QR_SIZE_MM / p.qr.total() as f64;
            for (i, dark) in p.qr.dark.iter().enumerate() {
                if !dark {
                    continue;
                }
                let (col, row) = (i % p.qr.modules, i / p.qr.modules);
                let rx = p.x + (col + QUIET) as f64 * m;
                let ry = p.y + (row + QUIET) as f64 * m;
                // +0.02 overlap avoids hairline gaps between modules.
                let _ = write!(
                    svg,
                    r#"<rect x="{rx:.3}" y="{ry:.3}" width="{w:.3}" height="{w:.3}" fill="black"/>"#,
                    w = m + 0.02
                );
                svg.push('\n');
            }
        }
        svg.push_str("</svg>\n");
        let name = format!("page-{:03}.svg", page + 1);
        fs::write(&name, svg)?;
        println!("  {name}");
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// PDF output (single file, all pages). Minimal hand-written PDF 1.4.
//
// PDF units are points (1/72 inch) with the origin at the bottom-left, so y is
// flipped relative to SVG. Each page's content stream fills all dark modules
// with a single `f` (fill) after emitting their rectangles as `re` operators.
// ---------------------------------------------------------------------------

const PT_PER_MM: f64 = 72.0 / 25.4;

fn write_pdf(placements: &[Placement], pages: usize) -> std::io::Result<()> {
    let page_w_pt = PAGE_W_MM * PT_PER_MM;
    let page_h_pt = PAGE_H_MM * PT_PER_MM;

    // Build each page's content stream.
    let mut streams = Vec::with_capacity(pages);
    for page in 0..pages {
        let mut s = String::from("0 0 0 rg\n"); // black fill colour
        for p in placements.iter().filter(|p| p.page == page) {
            let m = QR_SIZE_MM / p.qr.total() as f64;
            let w_pt = (m + 0.02) * PT_PER_MM;
            for (i, dark) in p.qr.dark.iter().enumerate() {
                if !dark {
                    continue;
                }
                let (col, row) = (i % p.qr.modules, i / p.qr.modules);
                let x_mm = p.x + (col + QUIET) as f64 * m;
                // Flip y: top-left (mm) -> bottom-left (pt).
                let y_mm_top = p.y + (row + QUIET) as f64 * m + m;
                let x_pt = x_mm * PT_PER_MM;
                let y_pt = page_h_pt - y_mm_top * PT_PER_MM;
                let _ = write!(s, "{x_pt:.2} {y_pt:.2} {w_pt:.2} {w_pt:.2} re\n");
            }
        }
        s.push_str("f\n");
        streams.push(s);
    }

    // Assemble PDF objects. 1 = catalog, 2 = pages tree; then per page a page
    // object and a content-stream object.
    let mut objs: Vec<String> = Vec::new();
    objs.push("<< /Type /Catalog /Pages 2 0 R >>".to_string());

    let kids: Vec<String> = (0..pages).map(|i| format!("{} 0 R", 3 + i * 2)).collect();
    objs.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.join(" "),
        pages
    ));

    for (i, stream) in streams.iter().enumerate() {
        let content_id = 4 + i * 2;
        objs.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_w_pt:.2} {page_h_pt:.2}] \
             /Contents {content_id} 0 R /Resources << >> >>"
        ));
        objs.push(format!(
            "<< /Length {} >>\nstream\n{}endstream",
            stream.len(),
            stream
        ));
    }

    // Serialise with a cross-reference table.
    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objs.len());
    for (i, body) in objs.iter().enumerate() {
        offsets.push(pdf.len());
        let _ = write!(pdf, "{} 0 obj\n{}\nendobj\n", i + 1, body);
    }

    let xref_start = pdf.len();
    let _ = write!(pdf, "xref\n0 {}\n", objs.len() + 1);
    pdf.push_str("0000000000 65535 f \n");
    for off in &offsets {
        let _ = write!(pdf, "{:010} 00000 n \n", off);
    }
    let _ = write!(
        pdf,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
        objs.len() + 1,
        xref_start
    );

    fs::write("codes.pdf", pdf)?;
    println!("  codes.pdf");
    Ok(())
}
