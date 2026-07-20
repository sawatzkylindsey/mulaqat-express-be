#!/usr/bin/env python3
"""Generate printable "Canada Visit" chit sheets as a single PDF.

Each chit reproduces the template `one-of-each-dragged.pdf`: a square card with
the rosette + CANADA VISIT wordmark, a large centred number, and the decorative
band at the bottom. Two colour schemes alternate exactly as in the template:
  * ODD  numbers -> dark  (gold background, cream art, white number)
  * EVEN numbers -> light (cream background, gold art,  gold  number)

Every chit is printed as a TWO-UP unit: two identical faces side by side
(left | right) carrying the SAME number, with a dashed guide down the middle
marking where the printer perforates so the matching halves can be torn apart.

Units are tiled COLS x ROWS on US-Letter and written to a multi-page PDF, ready
to print at 100% (Actual Size).

The fixed art comes straight from the template (chit-bg-dark.png /
chit-bg-light.png, the 1725x1725 backgrounds with everything but the number).
Only the number is drawn here, so it stays pixel-faithful to the original.

Run with:  python3 chitgen.py         (needs Pillow; see requirements below)
Install :  python3 -m pip install Pillow
"""

from PIL import Image, ImageDraw, ImageFont

# ---------------------------------------------------------------------------
# EDIT THIS SECTION
# ---------------------------------------------------------------------------

# Numbering: chits START .. START+COUNT-1, zero-padded to PAD digits.
START = 1
COUNT = 100
PAD = 3  # 001, 002, ... 100

# Physical geometry (inches). One chit FACE is a square; a unit is two faces.
DPI = 300
FACE_IN = 1.5           # each face is FACE_IN x FACE_IN
PAGE_W_IN = 8.5         # US Letter, portrait
PAGE_H_IN = 11.0
MARGIN_IN = 0.375
GUTTER_IN = 0.25        # space between units, both axes

# Assets (the template backgrounds, everything but the number).
BG_DARK = "chit-bg-dark.png"    # odd numbers
BG_LIGHT = "chit-bg-light.png"  # even numbers

# Number font. Helvetica Neue Light is the closest match to the template's
# thin geometric numerals (narrow oval "0", flagged "1").
FONT_PATH = "/System/Library/Fonts/HelveticaNeue.ttc"
FONT_INDEX = 7  # 7 = Helvetica Neue Light

# Number colours (sampled from the template).
NUM_DARK = (255, 255, 255)   # white, on the gold background
NUM_LIGHT = (148, 122, 82)   # gold, on the cream background

# Number placement inside a face, as fractions of the face (from the template:
# glyph centre (854.5, 842) and cap-height 304 within the 1725px face).
NUM_CX = 0.4997
NUM_CY = 0.4880
NUM_CAP = 0.176

# Guides drawn on the sheet.
PERF_COLOR = (90, 90, 90)     # dashed perforation line down each unit's middle
PERF_DASH = 14                # dash length in px (on/off)
CUT_COLOR = (170, 170, 170)   # thin cut outline around each unit

OUT_PDF = "chits/Chits.pdf"
OUT_PREVIEW = "chits/preview-page-01.png"

# ---------------------------------------------------------------------------

import os

FACE_PX = round(FACE_IN * DPI)
PAGE_W = round(PAGE_W_IN * DPI)
PAGE_H = round(PAGE_H_IN * DPI)
MARGIN = round(MARGIN_IN * DPI)
GUTTER = round(GUTTER_IN * DPI)

UNIT_W = FACE_PX * 2   # two faces side by side
UNIT_H = FACE_PX


def load_font_for_cap(cap_px):
    """Return a Helvetica Neue Light font whose digit cap-height ~= cap_px."""
    size = cap_px
    for _ in range(8):
        f = ImageFont.truetype(FONT_PATH, size, index=FONT_INDEX)
        probe = Image.new("L", (size * 4, size * 3), 0)
        ImageDraw.Draw(probe).text((size, size), "0", font=f, fill=255)
        bb = probe.getbbox()
        h = bb[3] - bb[1]
        if h == 0:
            break
        size = max(1, round(size * cap_px / h))
    return ImageFont.truetype(FONT_PATH, size, index=FONT_INDEX)


# Cache one font per variant (cap-height only depends on FACE_PX, so shared).
_FONT = load_font_for_cap(round(NUM_CAP * FACE_PX))


def make_face(n):
    """Render a single chit face (square) at FACE_PX for number n."""
    dark = (n % 2 == 1)
    face = Image.open(BG_DARK if dark else BG_LIGHT).convert("RGB").resize(
        (FACE_PX, FACE_PX), Image.LANCZOS
    )
    color = NUM_DARK if dark else NUM_LIGHT
    text = f"{n:0{PAD}d}"

    # Draw the number on a transparent layer, trim to ink, centre it.
    layer = Image.new("RGBA", (FACE_PX * 2, FACE_PX), (0, 0, 0, 0))
    ImageDraw.Draw(layer).text((FACE_PX // 2, FACE_PX // 4), text,
                               font=_FONT, fill=color + (255,))
    bb = layer.getbbox()
    glyph = layer.crop(bb)
    x = round(NUM_CX * FACE_PX - glyph.width / 2)
    y = round(NUM_CY * FACE_PX - glyph.height / 2)
    face.paste(glyph, (x, y), glyph)
    return face


def dashed_vline(draw, x, y0, y1, color, dash):
    y = y0
    while y < y1:
        draw.line([(x, y), (x, min(y + dash, y1))], fill=color, width=2)
        y += 2 * dash


def layout():
    """Grid of two-up units on the page; return (left, top, cols, rows)."""
    avail_w = PAGE_W - 2 * MARGIN
    avail_h = PAGE_H - 2 * MARGIN
    cols = (avail_w + GUTTER) // (UNIT_W + GUTTER)
    rows = (avail_h + GUTTER) // (UNIT_H + GUTTER)
    cols = max(1, int(cols))
    rows = max(1, int(rows))
    used_w = cols * UNIT_W + (cols - 1) * GUTTER
    used_h = rows * UNIT_H + (rows - 1) * GUTTER
    left = (PAGE_W - used_w) // 2
    top = (PAGE_H - used_h) // 2
    return left, top, cols, rows


def build_page(numbers, left, top, cols, rows):
    page = Image.new("RGB", (PAGE_W, PAGE_H), (255, 255, 255))
    draw = ImageDraw.Draw(page)
    for i, n in enumerate(numbers):
        r, c = divmod(i, cols)
        ux = left + c * (UNIT_W + GUTTER)
        uy = top + r * (UNIT_H + GUTTER)
        face = make_face(n)
        page.paste(face, (ux, uy))              # left face
        page.paste(face, (ux + FACE_PX, uy))    # right face (identical)
        # Cut outline around the whole unit.
        draw.rectangle([ux, uy, ux + UNIT_W - 1, uy + UNIT_H - 1],
                       outline=CUT_COLOR, width=1)
        # Perforation guide down the middle (the seam between the two faces).
        dashed_vline(draw, ux + FACE_PX, uy, uy + UNIT_H, PERF_COLOR, PERF_DASH)
    return page


def main():
    os.makedirs(os.path.dirname(OUT_PDF), exist_ok=True)
    left, top, cols, rows = layout()
    per_page = cols * rows
    nums = list(range(START, START + COUNT))
    pages = [nums[i:i + per_page] for i in range(0, len(nums), per_page)]

    print(f"Layout: {cols} x {rows} = {per_page} chits/sheet "
          f"(face {FACE_IN}\"; unit {FACE_IN*2}\"x{FACE_IN}\") "
          f"-> {len(pages)} sheet(s) for {COUNT} chits")

    imgs = [build_page(p, left, top, cols, rows) for p in pages]
    imgs[0].save(OUT_PREVIEW)
    imgs[0].save(OUT_PDF, save_all=True, append_images=imgs[1:],
                 resolution=float(DPI))
    print(f"  {OUT_PDF}  ({len(imgs)} pages)")
    print(f"  {OUT_PREVIEW}")
    print("\nPrint at 100% (Actual Size). Perforate along the dashed centre "
          "line of each chit.")


if __name__ == "__main__":
    main()
