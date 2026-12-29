"""Draws the "how to stop" overlays (assets/overlay-*.png) in MabiOverlay's glass
style: black 90% capsule, 12 px corners, hairline edge, top highlight, Inter 13.

Usage: python3 tools/make_overlay.py   (needs Pillow)
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ASSETS = Path(__file__).resolve().parent.parent / "assets"
# Key names are brighter than the words around them, like values vs. titles.
TEXTS = {
    "overlay": [("Press ", 0.72), ("Esc", 1), (" or ", 0.72), ("Ctrl+Shift+S", 1), (" to stop", 0.72)],
    "overlay-esc": [("Press ", 0.72), ("Esc", 1), (" to stop", 0.72)],
}
PAD_X, PAD_Y, RADIUS, SIZE, SS = 12, 8, 12, 13, 8


def draw(parts, scale):
    font = ImageFont.truetype(str(ASSETS / "Inter.ttf"), round(SIZE * scale))
    width = sum(font.getlength(t) for t, _ in parts)
    ascent, descent = font.getmetrics()
    w = round(width + 2 * PAD_X * scale)
    h = round(ascent + descent + 2 * PAD_Y * scale)

    def layer(paint):
        big = Image.new("L", (w * SS, h * SS), 0)
        paint(ImageDraw.Draw(big))
        return big.resize((w, h), Image.LANCZOS)

    def white(mask, alpha):
        return Image.merge("RGBA", [Image.new("L", (w, h), 255)] * 3 + [mask.point(lambda v: round(v * alpha))])

    s = scale * SS
    box = (0, 0, w * SS - 1, h * SS - 1)
    body = layer(lambda d: d.rounded_rectangle(box, RADIUS * s, fill=255))
    edge = layer(lambda d: d.rounded_rectangle(box, RADIUS * s, outline=255, width=round(s)))
    shine = layer(lambda d: d.rectangle((RADIUS * s, 0.5 * s, w * SS - RADIUS * s, 1.5 * s), fill=255))
    zero = Image.new("L", (w, h), 0)
    out = Image.merge("RGBA", [zero] * 3 + [body.point(lambda v: round(v * 0.9))])
    out.alpha_composite(white(edge, 27 / 255))
    out.alpha_composite(white(shine, 32 / 255))
    x = PAD_X * scale
    for text, alpha in parts:
        mask = Image.new("L", (w, h), 0)
        ImageDraw.Draw(mask).text((x, PAD_Y * scale), text, font=font, fill=255)
        out.alpha_composite(white(mask, alpha))
        x += font.getlength(text)
    return out


for prefix, parts in TEXTS.items():
    for name, scale in (("100", 1), ("150", 1.5), ("200", 2)):
        draw(parts, scale).save(ASSETS / f"{prefix}-{name}.png")
