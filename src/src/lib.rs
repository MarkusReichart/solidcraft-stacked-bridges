//! Stacked Bridges: thin layers under the ceiling of a counterbore or nut trap that print as
//! bridges, each layer turned against the one below, so the hole above starts on material and
//! nothing prints into the air.

wit_bindgen::generate!({ path: "wit", world: "command-plugin" });

use craft::plugin::commands;
use craft::plugin::types::{FieldFailure, PluginError};
use exports::craft::plugin::entry::Guest;
use serde_json::{Value, json};

type V3 = [f64; 3];
type P2 = [f64; 2];

struct Plugin;

impl Guest for Plugin {
    fn execute(entry: String, params: String) -> Result<String, PluginError> {
        let params: Value = serde_json::from_str(&params).map_err(|e| invalid("params", e))?;
        match entry.as_str() {
            "bridges" => bridges(&params),
            _ => Err(invalid("entry", format!("no entry `{entry}`"))),
        }
    }
}

/// What goes under the ceiling.
#[derive(Clone, Copy, PartialEq)]
enum Pattern {
    /// Layers with a slot each, turned by these angles (degrees) from the first bridge's direction.
    Bridges(&'static [f64]),
    /// One closed layer over the hole, opened after printing.
    Membrane,
}

fn pattern(name: &str) -> Result<(Pattern, &'static str), PluginError> {
    Ok(match name {
        "square" => (Pattern::Bridges(&[0.0, 90.0]), "square"),
        "hex" => (Pattern::Bridges(&[0.0, 60.0, 120.0]), "hex"),
        // 0 and 90 first: the second layer crosses the slot square, its shortest span.
        "octagon" => (Pattern::Bridges(&[0.0, 90.0, 45.0, 135.0]), "octagon"),
        "membrane" => (Pattern::Membrane, "membrane"),
        other => return Err(invalid("pattern", format!("unknown pattern `{other}`"))),
    })
}

/// The outline of a pocket seen along "up".
#[derive(Clone)]
enum Outline {
    /// A round pocket of this radius, on the hole's axis.
    Round(f64),
    /// A pocket with straight walls: its corners on the ceiling plane, in order.
    Polygon(Vec<V3>),
}

/// A pocket under a ceiling with a round hole in it, as found before anything changes.
struct Pocket {
    body: String,
    /// The ceiling face's name, so two picks of one pocket bridge it once.
    ceiling: String,
    /// The hole's axis where it meets the ceiling.
    center: V3,
    hole_radius: f64,
    outline: Outline,
    /// How far the pocket's walls reach down from the ceiling.
    depth: f64,
    /// How far the hole's wall reaches up from the ceiling.
    hole_length: f64,
}

fn bridges(p: &Value) -> Result<String, PluginError> {
    let faces = p["faces"].as_array().filter(|f| !f.is_empty()).ok_or_else(|| invalid("faces", "pick the ceiling of at least one pocket"))?;
    let (pattern, pattern_name) = pattern(p["pattern"].as_str().unwrap_or("square"))?;
    let h = number(p, "layer_height", 0.2)?;
    if !(0.05..=1.0).contains(&h) {
        return Err(invalid("layer_height", "the layer height must be between 0.05 and 1 mm"));
    }
    let keep_seat = match &p["keep_seat"] {
        Value::Null => true,
        v => v.as_bool().ok_or_else(|| invalid("keep_seat", "expected true or false"))?,
    };
    let turn = number(p, "direction", 0.0)?;
    let up = up_axis(p["up"].as_str().unwrap_or("+Z"))?;

    // Every pick names its face by index, and each feature renumbers the faces, so all pockets
    // are found before the first change. What a layer needs (planes and outlines) stays put.
    let mut pockets: Vec<Pocket> = Vec::new();
    let mut read: Vec<(String, Value, Value)> = Vec::new();
    for (i, pick) in faces.iter().enumerate() {
        let field = format!("faces[{i}]");
        let body = pick["body"].as_str().ok_or_else(|| invalid(&field, "pick a face of a body"))?;
        let point = vec3(&pick["point"]).ok_or_else(|| invalid(&field, "the pick has no point on the face"))?;
        if !read.iter().any(|(b, _, _)| b == body) {
            let f = run("model.faces", json!({"body": body}))?;
            let e = run("model.edges", json!({"body": body}))?;
            read.push((body.to_string(), f, e));
        }
        let (_, f, e) = read.iter().find(|(b, _, _)| b == body).expect("read above");
        let faces = f["faces"].as_array().ok_or_else(|| PluginError::Trap("model.faces gave no faces".into()))?;
        let edges = e["edges"].as_array().ok_or_else(|| PluginError::Trap("model.edges gave no edges".into()))?;
        let picked = picked_face(body, faces, pick, point, &field)?;
        let pocket = find_pocket(body, faces, edges, &picked, up, &field)?;
        if !pockets.iter().any(|q| q.body == pocket.body && q.ceiling == pocket.ceiling) {
            pockets.push(pocket);
        }
    }

    // Check every pocket before the first change, so a refusal leaves the design as it was.
    let mut plans = Vec::new();
    for (i, pocket) in pockets.iter().enumerate() {
        let field = format!("faces[{i}]");
        plans.push(plan(pocket, pattern, h, keep_seat, turn, up, &field)?);
    }
    let mut made = Vec::new();
    for (pocket, steps) in pockets.iter().zip(plans) {
        made.push(build(pocket, &steps, keep_seat && pattern != Pattern::Membrane)?);
    }
    let layers = match pattern {
        Pattern::Bridges(a) => a.len(),
        Pattern::Membrane => 1,
    };
    Ok(json!({"pockets": made.len(), "pattern": pattern_name, "layers": layers, "layer_height": h, "features": made}).to_string())
}

/// A curve of a sketch, in the sketch's coordinates.
#[derive(Clone, Debug)]
enum Curve {
    Line(P2, P2),
    /// From `0` through `1` to `2`.
    Arc(P2, P2, P2),
    /// Round the sketch's origin.
    Circle(f64),
}

/// One feature: a sketch of closed loops on a plane, extruded along up.
struct Step {
    name: String,
    /// The sketch's origin; its x axis is the first bridge's direction and x × y = up.
    origin: V3,
    x: V3,
    y: V3,
    curves: Vec<Curve>,
    cut: bool,
    distance: f64,
}

/// A pocket's features, worked out in full before any is made.
///
/// Each bridge layer is the pocket's outline less an opening: the first layer's opening is a slot
/// as wide as the hole, and each next one keeps only what also lies in the next slot, turned. The
/// layers either fill the bottom of the pocket (a slab, then the openings cut out of it), or, to
/// keep the seat, lie above the ceiling, where the openings are cut out of the solid material.
fn plan(pocket: &Pocket, pattern: Pattern, h: f64, keep_seat: bool, turn: f64, up: V3, field: &str) -> Result<Vec<Step>, PluginError> {
    let r = pocket.hole_radius;
    let x0 = match &pocket.outline {
        Outline::Round(_) => reference_axis(up),
        Outline::Polygon(corners) => flat_normal(corners, pocket.center, up),
    };
    let x = rotate(x0, up, turn.to_radians());
    let y = cross(up, x);
    let step = |name: String, origin: V3, curves: Vec<Curve>, cut: bool, distance: f64| Step { name, origin, x, y, curves, cut, distance };
    let outline: Shape = match &pocket.outline {
        Outline::Round(radius) => Shape::Round(*radius),
        Outline::Polygon(corners) => {
            let mut poly: Vec<P2> = corners.iter().map(|&c| [dot(sub(c, pocket.center), x), dot(sub(c, pocket.center), y)]).collect();
            if area(&poly) < 0.0 {
                poly.reverse();
            }
            Shape::Polygon(poly)
        }
    };
    let angles = match pattern {
        Pattern::Membrane => {
            if pocket.hole_length <= h + 1e-6 {
                return Err(invalid(field, format!("the hole above this pocket is only {} mm long, too short for a {} mm layer", mm(pocket.hole_length), mm(h))));
            }
            return Ok(vec![step("Bridge membrane".into(), pocket.center, vec![Curve::Circle(r)], false, h)]);
        }
        Pattern::Bridges(angles) => angles,
    };
    let total = h * angles.len() as f64;
    let mut steps = Vec::new();
    let base = if keep_seat {
        if pocket.hole_length <= total + 1e-6 {
            return Err(invalid(
                field,
                format!("the hole above this pocket is only {} mm long; deepening the pocket by {} mm would open it, so turn off \"Deepen the pocket\"", mm(pocket.hole_length), mm(total)),
            ));
        }
        pocket.center
    } else {
        if pocket.depth <= total + 1e-6 {
            return Err(invalid(field, format!("this pocket is only {} mm deep, and {} layers of {} mm need {} mm", mm(pocket.depth), angles.len(), mm(h), mm(total))));
        }
        let base = sub(pocket.center, scale(up, total));
        steps.push(step("Bridge layers".into(), base, outline.curves(), false, total));
        base
    };
    let big = 2.0 * (outline.reach() + r) + 10.0;
    let mut opening: Vec<P2> = vec![[-big, -big], [big, -big], [big, big], [-big, big]];
    for (k, a) in angles.iter().enumerate() {
        let a = a.to_radians();
        let n = [-a.sin(), a.cos()];
        opening = clip(&clip(&opening, n, -r), [-n[0], -n[1]], -r);
        let region = outline.cut_to(&opening);
        if k == 0 && outline.area() - region.1 < 1e-6 {
            return Err(invalid(field, "the hole is as wide as the pocket, so there is nothing to bridge"));
        }
        steps.push(step(format!("Bridge layer {}", k + 1), add(base, scale(up, h * k as f64)), region.0, true, h));
    }
    Ok(steps)
}

/// A pocket's outline in sketch coordinates, centred on the hole.
enum Shape {
    Round(f64),
    /// Counter-clockwise corners.
    Polygon(Vec<P2>),
}

impl Shape {
    fn curves(&self) -> Vec<Curve> {
        match self {
            Shape::Round(radius) => vec![Curve::Circle(*radius)],
            Shape::Polygon(poly) => polygon_curves(poly),
        }
    }

    fn area(&self) -> f64 {
        match self {
            Shape::Round(radius) => std::f64::consts::PI * radius * radius,
            Shape::Polygon(poly) => area(poly),
        }
    }

    /// How far the outline reaches from the hole.
    fn reach(&self) -> f64 {
        match self {
            Shape::Round(radius) => *radius,
            Shape::Polygon(poly) => poly.iter().map(|p| p[0].hypot(p[1])).fold(0.0, f64::max),
        }
    }

    /// The convex polygon `opening` cut to the outline: its boundary curves and its area.
    fn cut_to(&self, opening: &[P2]) -> (Vec<Curve>, f64) {
        match self {
            Shape::Polygon(poly) => {
                let mut cut = opening.to_vec();
                for i in 0..poly.len() {
                    let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                    // Inward normal of a counter-clockwise edge: the left of it.
                    let n = [-(b[1] - a[1]), b[0] - a[0]];
                    let len = n[0].hypot(n[1]);
                    let n = [n[0] / len, n[1] / len];
                    cut = clip(&cut, n, n[0] * a[0] + n[1] * a[1]);
                }
                let a = area(&cut);
                (polygon_curves(&cut), a)
            }
            Shape::Round(radius) => disk_cut(opening, *radius),
        }
    }
}

fn polygon_curves(poly: &[P2]) -> Vec<Curve> {
    (0..poly.len()).map(|i| Curve::Line(poly[i], poly[(i + 1) % poly.len()])).collect()
}

/// The part of the convex counter-clockwise polygon `poly` inside the circle of `radius` round the
/// origin: its boundary (the polygon's edges inside the circle, joined by arcs of the circle where
/// the polygon runs outside it) and its area.
fn disk_cut(poly: &[P2], radius: f64) -> (Vec<Curve>, f64) {
    let inside = |p: &P2| p[0].hypot(p[1]) <= radius;
    if poly.iter().all(inside) {
        return (polygon_curves(poly), area(poly));
    }
    // The pieces of the edges inside the circle, in order round the polygon.
    let mut pieces: Vec<(P2, P2)> = Vec::new();
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let d = [b[0] - a[0], b[1] - a[1]];
        // |a + t d| = radius
        let qa = d[0] * d[0] + d[1] * d[1];
        let qb = 2.0 * (a[0] * d[0] + a[1] * d[1]);
        let qc = a[0] * a[0] + a[1] * a[1] - radius * radius;
        let disc = qb * qb - 4.0 * qa * qc;
        if disc <= 0.0 {
            continue;
        }
        let (t0, t1) = ((-qb - disc.sqrt()) / (2.0 * qa), (-qb + disc.sqrt()) / (2.0 * qa));
        let (s0, s1) = (t0.max(0.0), t1.min(1.0));
        if s1 - s0 > 1e-12 {
            pieces.push(([a[0] + s0 * d[0], a[1] + s0 * d[1]], [a[0] + s1 * d[0], a[1] + s1 * d[1]]));
        }
    }
    let mut curves = Vec::new();
    let mut total = 0.0;
    for i in 0..pieces.len() {
        let (p, q) = pieces[i];
        curves.push(Curve::Line(p, q));
        total += p[0] * q[1] - q[0] * p[1];
        let next = pieces[(i + 1) % pieces.len()].0;
        if (q[0] - next[0]).hypot(q[1] - next[1]) > 1e-9 {
            // Leaves the circle at q and comes back at next: the arc between, counter-clockwise.
            let (a0, mut a1) = (q[1].atan2(q[0]), next[1].atan2(next[0]));
            if a1 <= a0 {
                a1 += 2.0 * std::f64::consts::PI;
            }
            let mid = (a0 + a1) / 2.0;
            curves.push(Curve::Arc(q, [radius * mid.cos(), radius * mid.sin()], next));
            // The arc's share of the area: its chord's term plus the circular segment.
            let sweep = a1 - a0;
            total += q[0] * next[1] - next[0] * q[1] + radius * radius * (sweep - sweep.sin());
        }
    }
    (curves, total / 2.0)
}

/// The part of the polygon `poly` where n · p >= d (Sutherland-Hodgman against one line).
fn clip(poly: &[P2], n: P2, d: f64) -> Vec<P2> {
    let side = |p: &P2| n[0] * p[0] + n[1] * p[1] - d;
    let mut out = Vec::new();
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (sa, sb) = (side(&a), side(&b));
        if sa >= 0.0 {
            out.push(a);
        }
        if (sa >= 0.0) != (sb >= 0.0) {
            let t = sa / (sa - sb);
            out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
        }
    }
    // Corners closer than a micrometre are one corner.
    let mut tidy: Vec<P2> = Vec::new();
    for p in out {
        if tidy.last().is_none_or(|q| (q[0] - p[0]).hypot(q[1] - p[1]) > 1e-6) {
            tidy.push(p);
        }
    }
    while tidy.len() > 1 && (tidy[0][0] - tidy[tidy.len() - 1][0]).hypot(tidy[0][1] - tidy[tidy.len() - 1][1]) <= 1e-6 {
        tidy.pop();
    }
    tidy
}

/// Signed area (counter-clockwise positive).
fn area(poly: &[P2]) -> f64 {
    if poly.len() < 3 {
        return 0.0;
    }
    let mut a = 0.0;
    for i in 0..poly.len() {
        let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
        a += p[0] * q[1] - q[0] * p[1];
    }
    a / 2.0
}

/// Make a pocket's features in order.
fn build(pocket: &Pocket, steps: &[Step], deepened: bool) -> Result<Value, PluginError> {
    let body = pocket.body.as_str();
    let mut features = Vec::new();
    for s in steps {
        let id = sketch(s)?;
        let operation = if s.cut { "cut" } else { "join" };
        let reply = run("solid.extrude", json!({"sketch": id, "operation": operation, "targets": [body], "distance": s.distance, "name": s.name}))?;
        if reply["changed_bodies"].as_array().is_none_or(|b| b.is_empty()) {
            return Err(PluginError::Trap(format!("{} at {:?} changed nothing in {body}", s.name, s.origin)));
        }
        features.push(reply["feature"].clone());
    }
    let layers = steps.iter().filter(|s| s.cut).count().max(1);
    let mut out = json!({
        "body": body,
        "hole_diameter": round6(2.0 * pocket.hole_radius),
        "layers": layers,
        "deepened": deepened,
        "features": features,
    });
    match &pocket.outline {
        Outline::Round(radius) => {
            out["outline"] = json!("round");
            out["pocket_diameter"] = json!(round6(2.0 * radius));
        }
        Outline::Polygon(corners) => {
            out["outline"] = json!("polygon");
            out["sides"] = json!(corners.len());
        }
    }
    Ok(out)
}

/// Draw a step's curves on its plane and finish the sketch; returns the sketch's id.
fn sketch(s: &Step) -> Result<Value, PluginError> {
    let reply = run("sketch.create", json!({"plane": {"origin": s.origin, "x_dir": s.x, "y_dir": s.y}}))?;
    let id = reply["sketch"].clone();
    // Straight edges that follow on from each other go in one polyline: a plugin may make only
    // 256 host calls in a run, and a pocket's polygon takes one call this way, not one per side.
    let mut run_of: Vec<P2> = Vec::new();
    let flush = |points: &mut Vec<P2>| -> Result<(), PluginError> {
        if points.len() >= 2 {
            run("sketch.line", json!({"points": points}))?;
        }
        points.clear();
        Ok(())
    };
    for c in &s.curves {
        match c {
            Curve::Line(a, b) => {
                if run_of.last() != Some(a) {
                    flush(&mut run_of)?;
                    run_of.push(*a);
                }
                run_of.push(*b);
            }
            Curve::Circle(r) => {
                flush(&mut run_of)?;
                run("sketch.circle.center", json!({"center": [0.0, 0.0], "radius": r}))?;
            }
            Curve::Arc(a, through, b) => {
                flush(&mut run_of)?;
                run("sketch.arc.three_point", json!({"start": a, "end": b, "through": through}))?;
            }
        }
    }
    flush(&mut run_of)?;
    run("sketch.finish", json!({}))?;
    Ok(id)
}

/// The pocket the picked face belongs to: its ceiling (a flat face looking down), the round hole
/// in it, and the walls around it.
fn find_pocket(body: &str, faces: &[Value], edges: &[Value], picked: &Value, up: V3, field: &str) -> Result<Pocket, PluginError> {
    let by_name = |name: &str| faces.iter().find(|f| f["name"] == name);
    let facing = |f: &Value| vec3(&f["plane_normal"]).map(unit).map(|n| dot(n, up)).filter(|_| f["surface_type"] == "plane");
    let neighbours = |name: &str| -> Vec<(String, &Value)> {
        edges
            .iter()
            .filter_map(|e| {
                let names: Vec<&str> = e["name"].as_str()?.split('|').collect();
                if names.len() != 2 || !names.contains(&name) {
                    return None;
                }
                let other = if names[0] == name { names[1] } else { names[0] };
                Some((other.to_string(), e))
            })
            .collect()
    };
    let picked_name = picked["name"].as_str().ok_or_else(|| invalid(field, "the picked face has no name"))?;
    let ceiling = match facing(picked) {
        Some(c) if c < -0.999 => picked.clone(),
        Some(c) if c > 0.999 => {
            return Err(invalid(field, "this face looks up, so it prints on the layers below it and needs no bridges; pick the ceiling of a pocket that opens downwards"));
        }
        _ => {
            // A wall of the pocket or of the hole: its ceiling is the highest face looking down
            // next to it (a pocket's wall also meets the part's underside, lower down).
            let mut best: Option<(&Value, f64)> = None;
            for (other, _) in neighbours(picked_name) {
                let Some(face) = by_name(&other) else { continue };
                if facing(face).is_some_and(|c| c < -0.999) {
                    let height = vec3(&face["centroid"]).map(|c| dot(c, up)).unwrap_or(f64::NEG_INFINITY);
                    if best.is_none_or(|(_, h)| height > h) {
                        best = Some((face, height));
                    }
                }
            }
            best.map(|(f, _)| f.clone()).ok_or_else(|| invalid(field, "pick the ceiling of a pocket (the flat face looking down around the hole) or one of its walls"))?
        }
    };
    let ceiling_name = ceiling["name"].as_str().ok_or_else(|| invalid(field, "the ceiling has no name"))?.to_string();
    let level = vec3(&ceiling["centroid"]).map(|c| dot(c, up)).ok_or_else(|| invalid(field, "the ceiling has no centroid"))?;

    // The ceiling's edges, sorted by the face on their other side.
    struct Round {
        radius: f64,
        origin: V3,
        axis: V3,
        /// Wall faces with the length of their edge along the ceiling.
        walls: Vec<(String, f64)>,
    }
    let mut rounds: Vec<Round> = Vec::new();
    let mut lines: Vec<(V3, V3, String, f64)> = Vec::new();
    for (other, edge) in neighbours(&ceiling_name) {
        let face = by_name(&other).ok_or_else(|| PluginError::Trap(format!("model.edges names a face `{other}` that model.faces does not list")))?;
        let length = edge["length"].as_f64().unwrap_or(0.0);
        match face["surface_type"].as_str() {
            Some("cylinder") => {
                let c = &face["cylinder"];
                let (Some(radius), Some(origin), Some(axis)) = (c["radius"].as_f64(), vec3(&c["origin"]), vec3(&c["axis"]).map(unit)) else {
                    return Err(PluginError::Trap(format!("the round face `{other}` has no axis")));
                };
                if dot(axis, up).abs() < 0.999 {
                    return Err(invalid(field, "a round wall at this face is not upright, so this is not a pocket with a hole straight above it"));
                }
                match rounds.iter_mut().find(|r| (r.radius - radius).abs() < 1e-6 && same_axis(r.origin, r.axis, origin)) {
                    Some(r) => r.walls.push((other, length)),
                    None => rounds.push(Round { radius, origin, axis, walls: vec![(other, length)] }),
                }
            }
            Some("plane") if facing(face).is_some_and(|c| c.abs() < 1e-3) => {
                let (Some(a), Some(b)) = (vec3(&edge["start"]), vec3(&edge["end"])) else {
                    return Err(PluginError::Trap(format!("the edge next to `{other}` has no end points")));
                };
                lines.push((a, b, other, length));
            }
            other_type => {
                return Err(invalid(
                    field,
                    format!("the walls around this face must be round or flat and upright; one is {}", other_type.unwrap_or("of no known type")),
                ));
            }
        }
    }
    // How far a wall reaches from the ceiling, up (+1) or down (-1); None when it goes the other way.
    let reach = |walls: &[(String, f64)], sign: f64| -> Option<f64> {
        let mut least = f64::INFINITY;
        for (name, length) in walls {
            let face = by_name(name)?;
            let centroid = vec3(&face["centroid"])?;
            if sign * (dot(centroid, up) - level) <= 1e-9 || *length <= 0.0 {
                return None;
            }
            least = least.min(face["area"].as_f64()? / length);
        }
        least.is_finite().then_some(least)
    };
    // The same for a round wall, from its area and its radius: a round edge's listed length is its
    // drawn polyline's, a little short of the circle.
    let reach_round = |round: &Round, sign: f64| -> Option<f64> {
        reach(&round.walls, sign)?;
        let mut area = 0.0;
        for (name, _) in &round.walls {
            area += by_name(name)?["area"].as_f64()?;
        }
        Some(area / (2.0 * std::f64::consts::PI * round.radius))
    };
    // A pocket's walls go down from its ceiling; the part's own underside has its walls going up.
    let down = rounds.iter().any(|r| reach_round(r, -1.0).is_some()) || lines.iter().any(|(_, _, n, l)| reach(&[(n.clone(), *l)], -1.0).is_some());
    if !down {
        return Err(invalid(field, "this face is not the ceiling of a pocket: its walls do not go down from it"));
    }
    // The hole: the round wall that goes up from the ceiling.
    let holes: Vec<&Round> = rounds.iter().filter(|r| reach_round(r, 1.0).is_some()).collect();
    let hole = match holes.as_slice() {
        [h] => *h,
        [] => return Err(invalid(field, "there is no round hole going up from this face")),
        _ => return Err(invalid(field, "this face has more than one hole in it; the plugin bridges one hole per pocket")),
    };
    let hole_length = reach_round(hole, 1.0).unwrap_or(0.0);
    // Where the hole's axis meets the ceiling's plane.
    let center = add(hole.origin, scale(hole.axis, (level - dot(hole.origin, up)) / dot(hole.axis, up)));
    let not_a_pocket = || invalid(field, "this face is not the ceiling of a pocket: its walls do not go down from it");
    let others: Vec<&Round> = rounds.iter().filter(|r| !std::ptr::eq(*r, hole)).collect();
    let (outline, depth) = match (others.as_slice(), lines.is_empty()) {
        ([pocket], true) => {
            if !same_axis(pocket.origin, pocket.axis, hole.origin) {
                return Err(invalid(field, "the round pocket is not on the hole's axis"));
            }
            if pocket.radius <= hole.radius {
                return Err(not_a_pocket());
            }
            (Outline::Round(pocket.radius), reach_round(pocket, -1.0).ok_or_else(not_a_pocket)?)
        }
        ([], false) => {
            let walls: Vec<(String, f64)> = lines.iter().map(|(_, _, n, l)| (n.clone(), *l)).collect();
            let depth = reach(&walls, -1.0).ok_or_else(not_a_pocket)?;
            let corners = chain(&lines).ok_or_else(|| invalid(field, "the pocket's flat walls do not close round the hole"))?;
            let corners: Vec<V3> = corners.into_iter().map(|c| sub(c, scale(up, dot(c, up) - level))).collect();
            if !convex_around(&corners, center, up) {
                return Err(invalid(field, "the pocket must be round or a convex polygon (such as a hexagon or square nut trap) around the hole"));
            }
            (Outline::Polygon(corners), depth)
        }
        _ => return Err(invalid(field, "the pocket must be round or a convex polygon (such as a hexagon or square nut trap) around the hole")),
    };
    Ok(Pocket { body: body.to_string(), ceiling: ceiling_name, center, hole_radius: hole.radius, outline, depth, hole_length })
}

/// Straight edges joined end to end into one closed loop of corners; collinear corners dropped.
fn chain(lines: &[(V3, V3, String, f64)]) -> Option<Vec<V3>> {
    let close = |a: V3, b: V3| norm(sub(a, b)) < 1e-6;
    let mut left: Vec<(V3, V3)> = lines.iter().map(|(a, b, _, _)| (*a, *b)).collect();
    let (first, mut at) = left.remove(0);
    let mut corners = vec![first];
    while !left.is_empty() {
        let i = left.iter().position(|(a, b)| close(*a, at) || close(*b, at))?;
        let (a, b) = left.remove(i);
        corners.push(at);
        at = if close(a, at) { b } else { a };
    }
    if !close(at, first) {
        return None;
    }
    // Drop corners that lie on a straight run (an edge split in two).
    let n = corners.len();
    let keep: Vec<V3> = (0..n)
        .filter(|&i| {
            let (p, c, q) = (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
            norm(cross(sub(c, p), sub(q, c))) > 1e-9 * norm(sub(c, p)).max(1.0) * norm(sub(q, c)).max(1.0)
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|i| corners[i])
        .collect();
    (keep.len() >= 3).then_some(keep)
}

/// Whether the corners make a convex polygon with `center` inside it.
fn convex_around(corners: &[V3], center: V3, up: V3) -> bool {
    let n = corners.len();
    let mut sign = 0.0;
    for i in 0..n {
        let (a, b) = (corners[i], corners[(i + 1) % n]);
        let turn = dot(cross(sub(b, a), sub(center, a)), up);
        if turn.abs() < 1e-9 {
            return false;
        }
        if sign == 0.0 {
            sign = turn.signum();
        } else if turn.signum() != sign {
            return false;
        }
        let c = corners[(i + 2) % n];
        if dot(cross(sub(b, a), sub(c, b)), up) * sign < -1e-9 {
            return false;
        }
    }
    true
}

/// The first bridge's direction in a round pocket: the first world axis not along "up".
fn reference_axis(up: V3) -> V3 {
    for axis in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
        if dot(axis, up).abs() < 0.5 {
            return axis;
        }
    }
    unreachable!("up is a world axis")
}

/// The first bridge's direction in a polygon pocket: square to the flat nearest the hole, so the
/// bridge spans flat to flat. Of several flats equally near, the one most along the world axis.
fn flat_normal(corners: &[V3], center: V3, up: V3) -> V3 {
    let x_world = reference_axis(up);
    let y_world = cross(up, x_world);
    let n = corners.len();
    // (distance from the hole, angle from the world axis folded into (-90°, 90°], normal)
    let mut best: Option<(f64, f64, V3)> = None;
    for i in 0..n {
        let (a, b) = (corners[i], corners[(i + 1) % n]);
        let mut normal = cross(up, unit(sub(b, a)));
        let distance = dot(sub(a, center), normal).abs();
        if dot(normal, x_world) < -1e-9 || (dot(normal, x_world).abs() <= 1e-9 && dot(normal, y_world) < 0.0) {
            normal = scale(normal, -1.0);
        }
        let angle = dot(normal, y_world).atan2(dot(normal, x_world));
        let better = match best {
            None => true,
            Some((d, _, _)) if (distance - d).abs() > 1e-6 => distance < d,
            // Equally near: the smaller turn from the world axis, and of +a and -a the positive one.
            Some((_, a, _)) if (angle.abs() - a.abs()).abs() > 1e-9 => angle.abs() < a.abs(),
            Some((_, a, _)) => angle > a,
        };
        if better {
            best = Some((distance, angle, normal));
        }
    }
    best.map(|(_, _, n)| n).unwrap_or(x_world)
}

/// `v` turned by `angle` (radians) about `axis` (a unit vector square to it).
fn rotate(v: V3, axis: V3, angle: f64) -> V3 {
    add(scale(v, angle.cos()), scale(cross(axis, v), angle.sin()))
}

fn same_axis(origin: V3, axis: V3, point: V3) -> bool {
    let rel = sub(point, origin);
    norm(sub(rel, scale(axis, dot(rel, axis)))) < 1e-6
}

/// The picked face, as `model.faces` describes it. A viewport pick names the face by its index; a
/// pick without one (from a script) is found by its point, which must lie on the face.
fn picked_face(body: &str, faces: &[Value], pick: &Value, point: V3, field: &str) -> Result<Value, PluginError> {
    let found = match pick["index"].as_u64() {
        Some(index) => faces.iter().find(|f| f["index"].as_u64() == Some(index)),
        None => {
            let name = face_at(body, point, field)?;
            faces.iter().find(|f| f["name"] == name.as_str())
        }
    };
    found.cloned().ok_or_else(|| invalid(field, format!("{body} has no such face any more; pick it again")))
}

/// The name of `body`'s face at `point`.
fn face_at(body: &str, point: V3, field: &str) -> Result<String, PluginError> {
    let reply = run("inspect.classify_points", json!({"body": body, "points": [point]}))?;
    let hit = &reply["results"][0];
    if hit["class"] != "on" {
        return Err(invalid(field, format!("{point:?} is not on a face of {body}")));
    }
    let name = hit["face"].as_str().ok_or_else(|| invalid(field, "the face has no name"))?;
    Ok(name.to_string())
}

fn up_axis(name: &str) -> Result<V3, PluginError> {
    Ok(match name {
        "+Z" => [0.0, 0.0, 1.0],
        "-Z" => [0.0, 0.0, -1.0],
        "+Y" => [0.0, 1.0, 0.0],
        "-Y" => [0.0, -1.0, 0.0],
        "+X" => [1.0, 0.0, 0.0],
        "-X" => [-1.0, 0.0, 0.0],
        other => return Err(invalid("up", format!("unknown direction `{other}`"))),
    })
}

fn run(command: &str, args: Value) -> Result<Value, PluginError> {
    let reply = commands::run(command, &args.to_string())?;
    serde_json::from_str(&reply).map_err(|e| PluginError::Trap(format!("{command} replied with no JSON: {e}")))
}

fn number(p: &Value, key: &str, default: f64) -> Result<f64, PluginError> {
    match &p[key] {
        Value::Null => Ok(default),
        v => v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| invalid(key, "expected a number")),
    }
}

/// A length for a message: no trailing zeros.
fn mm(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn round6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

fn vec3(v: &Value) -> Option<V3> {
    let a = v.as_array()?;
    match a.as_slice() {
        [x, y, z] => Some([x.as_f64()?, y.as_f64()?, z.as_f64()?]),
        _ => None,
    }
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: V3) -> V3 {
    scale(a, 1.0 / norm(a))
}

fn invalid(field: &str, reason: impl ToString) -> PluginError {
    PluginError::InvalidInput(FieldFailure { field: field.into(), reason: reason.to_string() })
}

export!(Plugin);
