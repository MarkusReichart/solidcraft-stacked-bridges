"""Draws docs/patterns.svg and docs/seat.svg: the bridge layers seen from below, and the pocket in
section with "Deepen the pocket" on and off. Geometry as in src/expected.py (M5 counterbore:
hole 5.5, pocket 10; M3 nut trap: hole 3.4, 5.7 across flats)."""
import math
import os

HERE = os.path.dirname(os.path.abspath(__file__))
INK = "#2b3440"
LAYER = ["#c3ccd8", "#93a1b5", "#647790", "#3f5069"]  # lowest layer lightest
PAPER = "#ffffff"
FONT = 'font-family="Segoe UI, Helvetica, Arial, sans-serif"'


def clip(poly, n, d):
    out = []
    for i in range(len(poly)):
        a, b = poly[i], poly[(i + 1) % len(poly)]
        sa, sb = n[0] * a[0] + n[1] * a[1] - d, n[0] * b[0] + n[1] * b[1] - d
        if sa >= 0:
            out.append(a)
        if (sa >= 0) != (sb >= 0):
            t = sa / (sa - sb)
            out.append((a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])))
    return out


def circle(r, n=360):
    return [(r * math.cos(2 * math.pi * i / n), r * math.sin(2 * math.pi * i / n)) for i in range(n)]


def hexagon(af):
    rho = af / math.sqrt(3)
    return [(rho * math.cos(math.radians(30 + 60 * i)), rho * math.sin(math.radians(30 + 60 * i))) for i in range(6)]


def convex_cut(outline, opening):
    """outline ∩ opening, both convex counter-clockwise."""
    out = opening
    for i in range(len(outline)):
        a, b = outline[i], outline[(i + 1) % len(outline)]
        n = (-(b[1] - a[1]), b[0] - a[0])
        out = clip(out, n, n[0] * a[0] + n[1] * a[1])
        if not out:
            break
    return out


def path(poly, cx, cy, s):
    # Seen from below: x as drawn, y up on the page.
    return "M" + " L".join(f"{cx + s * x:.2f},{cy - s * y:.2f}" for x, y in poly) + " Z"


def panel(cx, cy, s, outline, r, angles, title, sub):
    parts = []
    parts.append(f'<path d="{path(outline, cx, cy, s)}" fill="{LAYER[0]}" stroke="none"/>')
    big = 100
    opening = [(-big, -big), (big, -big), (big, big), (-big, big)]
    for k, a in enumerate(angles):
        a = math.radians(a)
        n = (-math.sin(a), math.cos(a))
        opening = clip(clip(opening, n, -r), (-n[0], -n[1]), -r)
        region = convex_cut(outline, opening)
        fill = LAYER[k + 1] if k + 1 < len(angles) else PAPER
        parts.append(f'<path d="{path(region, cx, cy, s)}" fill="{fill}" stroke="{INK}" stroke-width="1"/>')
    parts.append(f'<path d="{path(outline, cx, cy, s)}" fill="none" stroke="{INK}" stroke-width="2"/>')
    parts.append(f'<circle cx="{cx}" cy="{cy}" r="{s * r:.2f}" fill="none" stroke="{INK}" stroke-width="1.5" stroke-dasharray="5 4"/>')
    parts.append(f'<text x="{cx}" y="{cy + 150}" text-anchor="middle" font-size="22" fill="{INK}" {FONT} font-weight="600">{title}</text>')
    parts.append(f'<text x="{cx}" y="{cy + 178}" text-anchor="middle" font-size="17" fill="{INK}" {FONT}>{sub}</text>')
    return parts


def patterns():
    w, h = 1400, 470
    parts = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">',
             f'<rect width="{w}" height="{h}" fill="{PAPER}"/>']
    cy = 200
    s = 21
    parts += panel(190, cy, s, circle(5.0), 2.75, [0, 90], "Square", "2 layers, M5 counterbore")
    parts += panel(530, cy, s, circle(5.0), 2.75, [0, 60, 120], "Hexagon", "3 layers, M5 counterbore")
    parts += panel(870, cy, s, circle(5.0), 2.75, [0, 90, 45, 135], "Octagon", "4 layers, M5 counterbore")
    parts += panel(1210, cy, 30, hexagon(5.7), 1.7, [30, 90, 150], "Hexagon", "3 layers, M3 nut trap")
    # Legend: layer shades.
    lx = 420
    for k, label in enumerate(["layer 1 (printed first)", "layer 2", "layer 3", "layer 4"]):
        x = lx + k * 170
        parts.append(f'<rect x="{x}" y="420" width="22" height="22" fill="{LAYER[k]}" stroke="{INK}"/>')
        parts.append(f'<text x="{x + 30}" y="437" font-size="15" fill="{INK}" {FONT}>{label}</text>')
    parts.append("</svg>")
    return "\n".join(parts)


def seat():
    """Two sections through an M5 counterbore with the square pattern, layers drawn 4x thick."""
    w, h = 1300, 460
    parts = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">',
             f'<rect width="{w}" height="{h}" fill="{PAPER}"/>']
    s = 26  # px per mm
    t = 0.8  # each layer drawn 0.8 mm thick so it can be seen
    solid = "#c3ccd8"

    def section(cx, deepen, title):
        base = 370  # part's underside, y on the page (up is towards the top of the page)
        top = base - 12 * s
        ceil = base - 5.4 * s  # the ceiling as designed
        R, r = 5.0, 2.75
        pocket_top = ceil - 2 * t * s if deepen else ceil
        # Layer 2 above layer 1; layer 1 is printed first.
        y2 = pocket_top
        y1 = pocket_top + t * s
        seat_y = pocket_top + 2 * t * s
        out = []
        for side in (-1, 1):
            pts = [(cx + side * 6.5 * s, base), (cx + side * R * s, base), (cx + side * R * s, pocket_top),
                   (cx + side * r * s, pocket_top), (cx + side * r * s, top), (cx + side * 6.5 * s, top)]
            out.append('<path d="M' + " L".join(f"{x:.1f},{y:.1f}" for x, y in pts) + f' Z" fill="{solid}" stroke="{INK}" stroke-width="2"/>')
            x0, x1 = sorted((cx + side * r * s, cx + side * R * s))
            out.append(f'<rect x="{x0:.1f}" y="{y2:.1f}" width="{x1 - x0:.1f}" height="{t * s:.1f}" fill="{LAYER[1]}" stroke="{INK}" stroke-width="1"/>')
            out.append(f'<rect x="{x0:.1f}" y="{y1:.1f}" width="{x1 - x0:.1f}" height="{t * s:.1f}" fill="{LAYER[0]}" stroke="{INK}" stroke-width="1"/>')
        right = cx + 6.5 * s
        if deepen:
            out.append(f'<line x1="{cx + R * s + 10:.1f}" y1="{seat_y:.1f}" x2="{right + 30:.1f}" y2="{seat_y:.1f}" stroke="#c0392b" stroke-width="2" stroke-dasharray="6 4"/>')
            out.append(f'<text x="{right + 36:.1f}" y="{seat_y + 5:.1f}" font-size="15" fill="#c0392b" {FONT}>seat = ceiling as designed</text>')
        else:
            out.append(f'<line x1="{cx + R * s + 10:.1f}" y1="{ceil:.1f}" x2="{right + 30:.1f}" y2="{ceil:.1f}" stroke="{INK}" stroke-width="1" stroke-dasharray="3 3"/>')
            out.append(f'<text x="{right + 36:.1f}" y="{ceil + 5:.1f}" font-size="15" fill="{INK}" {FONT}>ceiling as designed</text>')
            out.append(f'<line x1="{cx + R * s + 10:.1f}" y1="{seat_y:.1f}" x2="{right + 30:.1f}" y2="{seat_y:.1f}" stroke="#c0392b" stroke-width="2" stroke-dasharray="6 4"/>')
            out.append(f'<text x="{right + 36:.1f}" y="{seat_y + 5:.1f}" font-size="15" fill="#c0392b" {FONT}>seat, 2 layers lower</text>')
        out.append(f'<text x="{cx}" y="{base + 50}" text-anchor="middle" font-size="20" fill="{INK}" {FONT} font-weight="600">{title}</text>')
        return out

    parts += section(260, True, "Deepen the pocket: on")
    parts += section(860, False, "Deepen the pocket: off")
    parts.append(f'<text x="{w / 2}" y="30" text-anchor="middle" font-size="16" fill="{INK}" {FONT}>An M5 counterbore with two bridge layers, print direction up (schematic; layers drawn 4 times thicker)</text>')
    parts.append("</svg>")
    return "\n".join(parts)


if __name__ == "__main__":
    for name, svg in (("patterns.svg", patterns()), ("seat.svg", seat())):
        with open(os.path.join(HERE, name), "w", encoding="utf-8", newline="\n") as f:
            f.write(svg)
        print("wrote", name)
