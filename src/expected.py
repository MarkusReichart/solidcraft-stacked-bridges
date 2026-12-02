"""Expected volumes for the test cases, from the designs' geometry (not from a run).

Run `python expected.py` to print them, `python expected.py --write` to write the cases into
../stacked-bridges/tests/.

A bridge layer is the pocket's outline less an opening. The opening of layer k is the part of the
outline inside the slots 1..k, each slot a band as wide as the hole through the hole's axis, turned
by the pattern's angle from the first bridge's direction. So with layer height h:

- the pocket deepened (keep_seat): the openings are cut out of the solid above the ceiling, where
  only the hole was air: the volume changes by -h * sum_k (A(opening_k) - pi r^2);
- the pocket not deepened: the bottom of the pocket is filled and the openings left open:
  +h * sum_k (A(outline) - A(opening_k));
- the sacrificial layer closes the hole for one layer: +pi r^2 h.

The areas come from closed forms where there is one, and otherwise from integrating the region's
vertical sections, x by x (independent of the plugin's clipping of polygons and circles). Both
ways are compared where both exist.
"""
import json
import math
import os
import sys

PI = math.pi

# Test design counterbore.json: a 30 x 20 x 12 block with two counterbores from the underside.
#   M3 at (8, 10): hole d 3.4, counterbore d 6.5 x 3.4 deep. M5 at (21, 10): 5.5, 10 x 5.4.
CB = 30 * 20 * 12 - PI * (1.7**2 * (12 - 3.4) + 3.25**2 * 3.4) - PI * (2.75**2 * (12 - 5.4) + 5**2 * 5.4)
M3 = dict(r=1.7, R=3.25, depth=3.4, hole=12 - 3.4)
M5 = dict(r=2.75, R=5.0, depth=5.4, hole=12 - 5.4)
# Test design nuttrap.json: a 20 x 20 x 10 block, a hexagon pocket 5.7 across flats and 2.6 deep
# from the underside at (10, 10), flats along X, and a 3.4 hole from it to the top.
AF = 5.7
HEX_AREA = math.sqrt(3) / 2 * AF**2
NUT = 20 * 20 * 10 - HEX_AREA * 2.6 - PI * 1.7**2 * (10 - 2.6)
NUT_POCKET = dict(r=1.7, depth=2.6, hole=10 - 2.6)

PATTERNS = {"square": [0, 90], "hex": [0, 60, 120], "octagon": [0, 90, 45, 135]}


def section_area(halfplanes, radius=None):
    """Area of {a x + b y <= c for every (a, b, c)} (and |p| <= radius), by vertical sections.

    Between two x where any two boundaries cross, the section's top and bottom each follow one
    boundary (a line or the circle), so each piece is integrated exactly."""
    span = 10 * (max(abs(c) for a, b, c in halfplanes) + (radius or 0)) + 10
    xs = {-span, span}
    lines = [(a, b, c) for a, b, c in halfplanes]
    for i, (a1, b1, c1) in enumerate(lines):
        if abs(b1) < 1e-15:
            xs.add(c1 / a1)
        for a2, b2, c2 in lines[i + 1:]:
            det = a1 * b2 - a2 * b1
            if abs(det) > 1e-15:
                xs.add((c1 * b2 - c2 * b1) / det)
        if radius and abs(b1) > 1e-15:
            # x^2 + ((c - a x) / b)^2 = R^2
            qa = 1 + (a1 / b1) ** 2
            qb = -2 * a1 * c1 / b1**2
            qc = (c1 / b1) ** 2 - radius**2
            disc = qb * qb - 4 * qa * qc
            if disc > 0:
                xs.update(((-qb - math.sqrt(disc)) / (2 * qa), (-qb + math.sqrt(disc)) / (2 * qa)))
    if radius:
        xs = {x for x in xs if -radius < x < radius} | {-radius, radius}
    xs = sorted(xs)

    def circle_integral(x0, x1):  # integral of sqrt(R^2 - x^2)
        f = lambda x: (x * math.sqrt(max(radius * radius - x * x, 0.0)) + radius * radius * math.asin(max(-1.0, min(1.0, x / radius)))) / 2
        return f(x1) - f(x0)

    total = 0.0
    for x0, x1 in zip(xs, xs[1:]):
        xm = (x0 + x1) / 2
        hi, hi_by = math.inf, None
        lo, lo_by = -math.inf, None
        if radius:
            w = math.sqrt(radius * radius - xm * xm)
            hi, hi_by, lo, lo_by = w, "circle", -w, "circle"
        feasible = True
        for a, b, c in lines:
            if abs(b) < 1e-15:
                feasible &= a * xm <= c
            elif b > 0 and (c - a * xm) / b < hi:
                hi, hi_by = (c - a * xm) / b, (a, b, c)
            elif b < 0 and (c - a * xm) / b > lo:
                lo, lo_by = (c - a * xm) / b, (a, b, c)
        if not feasible or hi <= lo:
            continue
        for sign, by in ((1, hi_by), (-1, lo_by)):
            if by == "circle":
                total += circle_integral(x0, x1)  # top +sqrt, bottom -sqrt: both add
            else:
                a, b, c = by
                total += sign * (c * (x1 - x0) - a * (x1 * x1 - x0 * x0) / 2) / b
    return total


def slab(angle_deg, r):
    """The band |n . p| <= r of a slot along `angle_deg`, n its normal."""
    a = math.radians(angle_deg)
    nx, ny = -math.sin(a), math.cos(a)
    return [(nx, ny, r), (-nx, -ny, r)]


def hexagon(turn_deg):
    """The nut trap in sketch coordinates: x is the flat's normal, turned by `turn_deg`."""
    out = []
    for m in (0, 60, 120):
        a = math.radians(m - turn_deg)
        out += [(math.cos(a), math.sin(a), AF / 2), (-math.cos(a), -math.sin(a), AF / 2)]
    return out


def openings(pattern, r, radius=None, polygon=None):
    """A(opening_k) for each layer k."""
    planes = list(polygon or [])
    out = []
    for angle in PATTERNS[pattern]:
        planes += slab(angle, r)
        out.append(section_area(planes, radius))
    return out


def delta(pattern, r, h, keep_seat, outline_area, radius=None, polygon=None):
    if pattern == "membrane":
        return PI * r * r * h
    ops = openings(pattern, r, radius, polygon)
    if keep_seat:
        return -h * sum(a - PI * r * r for a in ops)
    return h * sum(outline_area - a for a in ops)


def closed_form_checks():
    """Closed forms against the section integral, for the openings that have one."""
    r, R = M3["r"], M3["R"]
    w = math.sqrt(R * R - r * r)
    band = 2 * (r * w + R * R * math.asin(r / R))  # the slot across a disk
    d = 2 * r
    checks = {
        "slot in disk": (band, openings("square", r, R)[0]),
        "square": (d * d, openings("square", r, R)[1]),
        "octagon layer 3": (d * d - ((2 - math.sqrt(2)) * r) ** 2, openings("octagon", r, 10)[2]),
        "octagon layer 4": (8 * (math.sqrt(2) - 1) * r * r, openings("octagon", r, 10)[3]),
        "hex rhombus": (d * d / math.sin(math.radians(60)), openings("hex", r, 10)[1]),
        "hex layer 3": (2 * math.sqrt(3) * r * r, openings("hex", r, 10)[2]),
        "hexagon pocket": (HEX_AREA, section_area(hexagon(0))),
    }
    for name, (exact, integral) in checks.items():
        assert abs(exact - integral) < 1e-6 * exact, (name, exact, integral)
        print(f"  {name}: {exact:.9f} (sections {integral:.9f})")


def cb_delta(pocket, pattern, h=0.2, keep_seat=True):
    R = pocket["R"]
    return delta(pattern, pocket["r"], h, keep_seat, PI * R * R, radius=R)


def nut_delta(pattern, h=0.2, keep_seat=True, turn=0):
    return delta(pattern, NUT_POCKET["r"], h, keep_seat, HEX_AREA, polygon=hexagon(turn))


# Picks: a point on each ceiling, or on a wall.
M3_CEILING = [10.5, 10, 3.4]
M5_CEILING = [25, 10, 5.4]
M5_POCKET_WALL = [26, 10, 2]
M3_HOLE_WALL = [9.7, 10, 8]
M3_POCKET_WALL = [8, 13.25, 1]
NUT_CEILING = [12.4, 10, 2.6]
NUT_WALL = [10, 12.85, 1.3]


def pick(point):
    return {"type": "face", "body": "Body1", "point": point}


def cases():
    out = {}

    def ok(name, design, picks, params, volume, result):
        out[name] = {
            "entry": "bridges",
            "design": design,
            "params": {"faces": [pick(p) for p in picks], **params},
            "expect": {"reply": {"result": result}, "model": {"body_count": 1, "total": {"volume_mm3": volume}}},
        }

    def refused(name, design, picks, params, message):
        out[name] = {
            "entry": "bridges",
            "design": design,
            "params": {"faces": [pick(p) for p in picks], **params},
            "expect": {"error": "invalid_input", "message": message},
        }

    cb = "counterbore.json"
    nut = "nuttrap.json"
    ok("cb-m3-square-deepen", cb, [M3_CEILING], {"pattern": "square"}, CB + cb_delta(M3, "square"),
       {"pockets": 1, "layers": 2, "features": [{"outline": "round", "hole_diameter": 3.4, "pocket_diameter": 6.5, "deepened": True}]})
    ok("cb-m3-square-fill", cb, [M3_CEILING], {"pattern": "square", "keep_seat": False}, CB + cb_delta(M3, "square", keep_seat=False),
       {"pockets": 1, "features": [{"deepened": False}]})
    ok("cb-m5-hex-deepen", cb, [M5_CEILING], {"pattern": "hex"}, CB + cb_delta(M5, "hex"),
       {"pockets": 1, "layers": 3, "features": [{"hole_diameter": 5.5, "pocket_diameter": 10}]})
    ok("cb-m3-hex-fill-rhombus-cut-by-wall", cb, [M3_CEILING], {"pattern": "hex", "keep_seat": False}, CB + cb_delta(M3, "hex", keep_seat=False),
       {"pockets": 1, "layers": 3})
    ok("cb-m5-octagon-fill", cb, [M5_CEILING], {"pattern": "octagon", "keep_seat": False}, CB + cb_delta(M5, "octagon", keep_seat=False),
       {"pockets": 1, "layers": 4})
    ok("cb-m3-octagon-deepen-0.3", cb, [M3_CEILING], {"pattern": "octagon", "layer_height": 0.3}, CB + cb_delta(M3, "octagon", h=0.3),
       {"pockets": 1, "layers": 4, "layer_height": 0.3})
    ok("cb-m5-membrane", cb, [M5_CEILING], {"pattern": "membrane"}, CB + cb_delta(M5, "membrane"),
       {"pockets": 1, "pattern": "membrane", "layers": 1})
    ok("cb-both-pockets", cb, [M3_CEILING, M5_CEILING], {"pattern": "square"}, CB + cb_delta(M3, "square") + cb_delta(M5, "square"),
       {"pockets": 2})
    ok("cb-picked-by-walls", cb, [M5_POCKET_WALL, M3_HOLE_WALL], {"pattern": "square", "keep_seat": False},
       CB + cb_delta(M3, "square", keep_seat=False) + cb_delta(M5, "square", keep_seat=False),
       {"pockets": 2, "features": [{"pocket_diameter": 10}, {"pocket_diameter": 6.5}]})
    ok("cb-one-pocket-picked-twice", cb, [M3_CEILING, M3_POCKET_WALL], {"pattern": "square"}, CB + cb_delta(M3, "square"),
       {"pockets": 1})
    ok("nut-square-deepen", nut, [NUT_CEILING], {"pattern": "square"}, NUT + nut_delta("square"),
       {"pockets": 1, "features": [{"outline": "polygon", "sides": 6, "hole_diameter": 3.4}]})
    ok("nut-hex-fill", nut, [NUT_CEILING], {"pattern": "hex", "keep_seat": False}, NUT + nut_delta("hex", keep_seat=False),
       {"pockets": 1, "layers": 3})
    ok("nut-hex-turned-30", nut, [NUT_WALL], {"pattern": "hex", "direction": 30}, NUT + nut_delta("hex", turn=30),
       {"pockets": 1, "layers": 3})
    ok("nut-octagon-deepen", nut, [NUT_CEILING], {"pattern": "octagon"}, NUT + nut_delta("octagon"),
       {"pockets": 1, "layers": 4})
    refused("refused-face-looking-up", cb, [[2, 2, 12]], {}, "looks up")
    refused("refused-underside-of-part", cb, [[2, 2, 0]], {}, "not the ceiling of a pocket")
    refused("refused-pocket-too-shallow", cb, [M3_CEILING], {"pattern": "octagon", "layer_height": 1, "keep_seat": False}, "only 3.4 mm deep")
    refused("refused-up-is-minus-z", cb, [M3_CEILING], {"up": "-Z"}, "looks up")
    return out


if __name__ == "__main__":
    print("closed forms:")
    closed_form_checks()
    print(f"counterbore.json {CB:.9f}  nuttrap.json {NUT:.9f}")
    all_cases = cases()
    for name, case in all_cases.items():
        model = case["expect"].get("model")
        print(f"{name}: {model['total']['volume_mm3']:.9f}" if model else f"{name}: refused, {case['expect']['message']!r}")
    if "--write" in sys.argv:
        folder = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "stacked-bridges", "tests")
        for name, case in all_cases.items():
            with open(os.path.join(folder, name + ".json"), "w", encoding="utf-8", newline="\n") as f:
                json.dump(case, f, indent=2)
                f.write("\n")
        print(f"wrote {len(all_cases)} cases")
