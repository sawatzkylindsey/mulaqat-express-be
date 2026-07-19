//! Generate printable double-sided ticket sheets, drawn entirely in SVG.
//!
//! The ticket art (front + back) reproduces the "Mulaqat Express" template
//! design. The gold rosette is `favicon.png` recoloured to our gold. Each back
//! carries a generated QR code and its (plain) ticket number below the code.
//!
//! Tickets are laid out in a COLS x ROWS grid on US-Letter. Pages are emitted
//! in front/back pairs ordered for **long-edge** duplex printing; on the backs
//! the columns are mirrored so that after the flip each front lines up with its
//! own back.
//!
//! Output (in `tickets/`):
//!   * page-NN-front.svg / page-NN-back.svg — one vector file per printed side
//!     (these reference ../favicon.png, so keep it alongside the repo root)
//!   * print.html — all pages in duplex order; open in a browser and Print
//!     (double-sided, flip on long edge, 100% / "Actual size") or Save as PDF.
//!
//! Run with:  cargo run --bin ticketgen

use std::fmt::Write as _;
use std::fs;

use qrcode::{Color, EcLevel, QrCode, Version};

// ---------------------------------------------------------------------------
// EDIT THIS SECTION
// ---------------------------------------------------------------------------

/// Prefix for the value encoded in the QR (the printed number is NOT prefixed
/// or padded). QR encodes `PREFIX` + zero-padded number, e.g. "MQEBC00001".
const PREFIX: &str = "MQEBC";
/// Zero-pad the QR number to this many digits (0 = no padding).
const PAD_DIGITS: usize = 5;

/// First ticket number (inclusive) and how many tickets to generate.
const START: u64 = 4501;
const COUNT: u64 = 500;

/// Grid of tickets per US-Letter page. Tickets are rotated 90° (stood upright),
/// so a 3-wide x 2-tall grid gives 6 per page.
const COLS: usize = 3;
const ROWS: usize = 2;
/// Rotate each ticket 90° so the (natively landscape) art stands vertically.
const ROTATE: bool = true;

/// Text printed on the front of the ticket.
const TICKET_CLASS: &str = "General";
const TICKET_CITY: &str = "Vancouver";

/// Error-correction level for the QR code.
///   EcLevel::L ~7%   EcLevel::M ~15%   EcLevel::Q ~25%   EcLevel::H ~30%
const EC_LEVEL: EcLevel = EcLevel::Q;

/// Liability waiver printed on the back.
const WAIVER: &str = "I, for myself, and (where the participant is under the age of majority in \
British Columbia, as their parent or legal guardian) on behalf of the participant, my and their \
heirs, executors, administrators, successors and assigns hereby release, waive and forever \
discharge, without limitation, his Highness Prince Aga Khan Shia Imami Ismaili Council for Canada \
and the Council for British Columbia, their committees, associations and sanctioning bodies, and \
all their respective agents, servants, volunteers, officers, contractors, representatives, elected \
and appointed officials, successors and assigns (collectively the \u{201C}Releasees\u{201D}) of and \
from any and all claims, actions, demands, damages, costs, expenses, causes of action, whether in \
law or in equity, in respect of death, injury, loss or damage to my or the participant\u{2019}s \
person or property, howsoever caused, arising or to arise by reason of my or the \
participant\u{2019}s participation in and transportation to and from the event; whether prior to, \
during or subsequent to the event.";

// --- Palette (sampled from the original template) --------------------------
const RED: &str = "#8B2223";
const GOLD: &str = "#887451"; // brand gold (wordmark / class / city)
const INK: &str = "#1A1A1A"; // labels + rules

// Fonts (embedded via tickets/fonts.css). Fallbacks kept for safety.
const WORDMARK: &str = "'Cormorant Garamond', Georgia, 'Times New Roman', serif"; // "Mulaqat Express"
const MONT: &str = "Montserrat, 'Helvetica Neue', Arial, sans-serif"; // class / city / labels / number
const BODY: &str = "Arial, 'Helvetica Neue', Helvetica, sans-serif"; // waiver text

/// Canada Visit motif + wordmark artwork (rasterised from the PDF by `mkmotif`),
/// resolved relative to the emitted SVGs in `tickets/`. Aspect is width/height.
const MOTIF_HREF: &str = "../motif.png";
const MOTIF_ASPECT: f64 = 0.8150;

// ---------------------------------------------------------------------------
// Page geometry (millimetres). US Letter = 8.5" x 11", portrait.
// ---------------------------------------------------------------------------

const PAGE_W_MM: f64 = 215.9;
const PAGE_H_MM: f64 = 279.4;
const MARGIN_MM: f64 = 9.525; // 0.375"
const GUTTER_MM: f64 = 2.0; // space between tickets

/// Ticket design canvas (local units). Aspect matches the original 3599x2250.
const TW: f64 = 360.0;
const TH: f64 = TW * 2250.0 / 3599.0; // ~225.06

/// Quiet-zone width, in modules, drawn around the QR.
const QUIET: usize = 4;

// ---------------------------------------------------------------------------

/// A rendered QR code as a square grid of modules (true = dark).
struct Qr {
    modules: usize,
    dark: Vec<bool>,
}

impl Qr {
    fn encode(data: &str) -> (Qr, Version) {
        let code = QrCode::with_error_correction_level(data.as_bytes(), EC_LEVEL)
            .expect("data too large for a single QR code");
        let modules = code.width();
        let dark = code.to_colors().iter().map(|c| *c == Color::Dark).collect();
        (Qr { modules, dark }, code.version())
    }

    fn total(&self) -> usize {
        self.modules + 2 * QUIET
    }
}

/// Resolved grid layout in millimetres. `fw`/`fh` are each ticket's on-page
/// footprint; the ticket is scaled (non-uniformly) to fill it exactly.
struct Layout {
    left: f64,
    top: f64,
    step_x: f64,
    step_y: f64,
    fw: f64,
    fh: f64,
}

fn main() -> std::io::Result<()> {
    let lay = layout();
    let per_page = COLS * ROWS;
    let pages = (COUNT as usize).div_ceil(per_page);
    println!(
        "Layout: {COLS}x{ROWS} = {per_page} tickets/page{} @ {:.1}x{:.1}mm ({:.2}\"x{:.2}\") \
         -> {pages} sheet(s) ({} printed sides)",
        if ROTATE { " (rotated 90\u{b0})" } else { "" },
        lay.fw,
        lay.fh,
        lay.fw / 25.4,
        lay.fh / 25.4,
        pages * 2
    );

    fs::create_dir_all("tickets")?;
    let mut html = String::from(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Tickets</title>\n\
         <style>@import url(\"fonts.css\");@page{size:Letter;margin:0}\
         html,body{margin:0;padding:0}.sheet{page-break-after:always}svg{display:block}</style>\
         </head><body>\n",
    );

    for page in 0..pages {
        let front = build_page(&lay, page, false);
        let back = build_page(&lay, page, true);

        let fname = format!("tickets/page-{:02}-front.svg", page + 1);
        let bname = format!("tickets/page-{:02}-back.svg", page + 1);
        fs::write(&fname, &front)?;
        fs::write(&bname, &back)?;
        println!("  {fname}\n  {bname}");

        // Duplex order: front then its back.
        let _ = write!(html, "<div class=\"sheet\">{front}</div>\n");
        let _ = write!(html, "<div class=\"sheet\">{back}</div>\n");
    }

    html.push_str("</body></html>\n");
    fs::write("tickets/print.html", html)?;
    println!("  tickets/print.html");
    println!("\nPrint tickets/print.html double-sided, flip on LONG edge, at 100% (Actual Size).");
    Ok(())
}

/// A COLS x ROWS grid, each ticket filling its whole cell (no letterboxing).
/// The ticket's aspect is NOT preserved — it stretches to fill; the QR and motif
/// are compensated in the draw code so they don't distort.
fn layout() -> Layout {
    let avail_w = PAGE_W_MM - 2.0 * MARGIN_MM - (COLS as f64 - 1.0) * GUTTER_MM;
    let avail_h = PAGE_H_MM - 2.0 * MARGIN_MM - (ROWS as f64 - 1.0) * GUTTER_MM;
    let fw = avail_w / COLS as f64;
    let fh = avail_h / ROWS as f64;

    Layout {
        left: MARGIN_MM,
        top: MARGIN_MM,
        step_x: fw + GUTTER_MM,
        step_y: fh + GUTTER_MM,
        fw,
        fh,
    }
}

/// Build one page (front or back) as a standalone SVG string.
///
/// Front and back share row order; the back mirrors the *column* order so that
/// under a long-edge flip each front lands exactly behind its own back.
fn build_page(lay: &Layout, page: usize, back: bool) -> String {
    let per_page = COLS * ROWS;
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{PAGE_W_MM}mm\" \
         height=\"{PAGE_H_MM}mm\" viewBox=\"0 0 {PAGE_W_MM} {PAGE_H_MM}\">\n\
         <style>@import url(\"fonts.css\");</style>\n\
         <rect width=\"{PAGE_W_MM}\" height=\"{PAGE_H_MM}\" fill=\"white\"/>\n"
    );

    for slot in 0..per_page {
        let n = START + (page * per_page + slot) as u64;
        if n >= START + COUNT {
            break;
        }
        let (row, col) = (slot / COLS, slot % COLS);
        let col_pos = if back { COLS - 1 - col } else { col };
        let x = lay.left + col_pos as f64 * lay.step_x;
        let y = lay.top + row as f64 * lay.step_y;

        // Fill the footprint (non-uniform). `sx` scales the design x-axis, `sy`
        // the y-axis; when rotated 90° those axes swap onto the page. draw_* use
        // (sx, sy) to keep the QR + motif undistorted.
        let (sx, sy) = if ROTATE {
            (lay.fh / TW, lay.fw / TH)
        } else {
            (lay.fw / TW, lay.fh / TH)
        };
        let transform = if ROTATE {
            format!("translate({:.3} {y:.3}) rotate(90) scale({sx:.5} {sy:.5})", x + lay.fw)
        } else {
            format!("translate({x:.3} {y:.3}) scale({sx:.5} {sy:.5})")
        };
        let _ = write!(svg, "<g transform=\"{transform}\">\n");
        if back {
            draw_back(&mut svg, n, sx, sy);
        } else {
            draw_front(&mut svg, sx, sy);
        }
        svg.push_str("</g>\n");
    }

    svg.push_str("</svg>\n");
    svg
}

/// Front: red band, Canada Visit motif + wordmark, class/city, pick-up fields.
/// `sx`/`sy` are the fill scales; the motif box is pre-shaped by (sy/sx) so the
/// artwork stays undistorted after the non-uniform fill.
fn draw_front(svg: &mut String, sx: f64, sy: f64) {
    border(svg);
    // Red band across the top.
    let _ = write!(svg, "<rect x=\"0\" y=\"0\" width=\"{TW}\" height=\"27\" fill=\"{RED}\"/>\n");

    // Canada Visit artwork (motif + wordmark), centred at x=180 below the band.
    // Width is compensated so the fill scale renders the image at its true aspect.
    let motif_h = 58.0;
    let motif_w = motif_h * MOTIF_ASPECT * (sy / sx);
    let _ = write!(
        svg,
        "<image href=\"{MOTIF_HREF}\" x=\"{:.2}\" y=\"28\" width=\"{motif_w:.2}\" \
         height=\"{motif_h}\" preserveAspectRatio=\"none\"/>\n",
        180.0 - motif_w / 2.0
    );

    // Wordmark (centred on x=180).
    text(svg, 180.0, 105.0, 26.0, WORDMARK, GOLD, "middle", Some("bold"), "Mulaqat Express", "");
    let _ = write!(
        svg,
        "<line x1=\"82\" y1=\"114\" x2=\"278\" y2=\"114\" stroke=\"{INK}\" stroke-width=\"1.4\"/>\n"
    );
    text(svg, 180.0, 140.0, 28.0, MONT, GOLD, "middle", Some("bold"), TICKET_CLASS, "");
    text(svg, 180.0, 156.0, 13.0, MONT, GOLD, "middle", Some("bold"), TICKET_CITY, "");

    // Pick-up fields with fill-in rules.
    field(svg, 20.0, 178.0, "Pick-Up Location:", 118.0, 344.0);
    field(svg, 20.0, 200.0, "Pick-Up Time:", 98.0, 178.0);
    field(svg, 196.0, 200.0, "Notes:", 232.0, 344.0);
    let _ = write!(
        svg,
        "<line x1=\"20\" y1=\"215\" x2=\"344\" y2=\"215\" stroke=\"#666\" stroke-width=\"0.7\"/>\n"
    );
}

/// A left-aligned bold label followed by a fill-in rule.
fn field(svg: &mut String, x: f64, y: f64, label: &str, line_x0: f64, line_x1: f64) {
    text(svg, x, y, 9.0, MONT, INK, "start", Some("bold"), label, "");
    let _ = write!(
        svg,
        "<line x1=\"{line_x0}\" y1=\"{:.1}\" x2=\"{line_x1}\" y2=\"{:.1}\" stroke=\"#666\" \
         stroke-width=\"0.7\"/>\n",
        y + 1.5,
        y + 1.5
    );
}

/// Back: justified waiver text, then a QR + ticket number in the space below it.
/// The QR is drawn in a compensating sub-group (cx/cy cancel the fill scales) so
/// it stays perfectly square and ~1" despite the ticket being stretched.
fn draw_back(svg: &mut String, n: u64, sx: f64, sy: f64) {
    border(svg);

    // Waiver body, justified: every line but the last is stretched to fill the
    // column width (textLength + spacing), matching the original block.
    let font = 7.2;
    let line_h = 10.6;
    let (x0, y0, col_w) = (16.0, 22.0, 222.0);
    let lines = wrap(WAIVER, font, col_w);
    let last = lines.len().saturating_sub(1);
    // Shared font attributes on the group so each line only carries x/y/text.
    let _ = write!(svg, "<g font-family=\"{BODY}\" font-size=\"{font}\" fill=\"{INK}\">\n");
    for (i, line) in lines.iter().enumerate() {
        let y = y0 + i as f64 * line_h;
        let justify = if i == last {
            String::new()
        } else {
            format!(" textLength=\"{col_w}\" lengthAdjust=\"spacing\"")
        };
        let _ = write!(svg, "<text x=\"{x0:.2}\" y=\"{y:.2}\"{justify}>{}</text>\n", escape(line));
    }
    svg.push_str("</g>\n");

    // QR: aim for a 1" (25.4 mm) square on the page. cx/cy are the per-module
    // design sizes that, after the group's (sx, sy) fill scale, come out square.
    let (qr, _) = Qr::encode(&format!("{PREFIX}{n:0>width$}", width = PAD_DIGITS));
    let t = qr.total() as f64;
    let qr_mm = 25.4;
    let (cx, cy) = (qr_mm / (sx * t), qr_mm / (sy * t));
    let (ext_x, ext_y) = (cx * t, cy * t); // design-space extents of the QR
    let qx = 288.0 - ext_x / 2.0; // along the ticket length, below the waiver
    let qy = TH / 2.0 - ext_y / 2.0; // centred across the ticket width

    // All dark modules as one <path> (far smaller than one <rect> per module).
    // Each module is a 1.04-unit square (slight overlap avoids hairline gaps).
    let mut d = String::new();
    for (i, dark) in qr.dark.iter().enumerate() {
        if !*dark {
            continue;
        }
        let (col, row) = (i % qr.modules, i / qr.modules);
        let _ = write!(d, "M{} {}h1.04v1.04h-1.04z", col + QUIET, row + QUIET);
    }
    let _ = write!(
        svg,
        "<g transform=\"translate({qx:.3} {qy:.3}) scale({cx:.5} {cy:.5})\">\
         <path d=\"{d}\" fill=\"black\"/></g>\n"
    );

    // Plain ticket number, centred directly below the QR (in the design frame).
    let num_size = 15.0;
    text(svg, qx + ext_x / 2.0, qy + ext_y + 8.0 + num_size, num_size, MONT, INK, "middle", Some("bold"), &n.to_string(), "");
}

/// Hairline ticket border (a cut guide).
fn border(svg: &mut String) {
    let _ = write!(
        svg,
        "<rect x=\"0.2\" y=\"0.2\" width=\"{:.1}\" height=\"{:.1}\" fill=\"white\" \
         stroke=\"#D8D8D8\" stroke-width=\"0.4\"/>\n",
        TW - 0.4,
        TH - 0.4
    );
}

/// Emit an SVG `<text>` element. `extra` carries any additional attributes.
#[allow(clippy::too_many_arguments)]
fn text(
    svg: &mut String,
    x: f64,
    y: f64,
    size: f64,
    family: &str,
    fill: &str,
    anchor: &str,
    weight: Option<&str>,
    content: &str,
    extra: &str,
) {
    let weight = weight.map(|w| format!(" font-weight=\"{w}\"")).unwrap_or_default();
    let _ = write!(
        svg,
        "<text x=\"{x:.2}\" y=\"{y:.2}\" font-family=\"{family}\" font-size=\"{size}\" \
         fill=\"{fill}\" text-anchor=\"{anchor}\"{weight} {extra}>{}</text>\n",
        escape(content)
    );
}

/// Greedy word-wrap to a pixel width, estimating glyph width from the font size.
fn wrap(textstr: &str, font_size: f64, max_w: f64) -> Vec<String> {
    let char_w = font_size * 0.50; // rough average advance for Helvetica/Arial
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in textstr.split_whitespace() {
        let candidate = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if candidate.chars().count() as f64 * char_w > max_w && !line.is_empty() {
            lines.push(std::mem::take(&mut line));
            line = word.to_string();
        } else {
            line = candidate;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
