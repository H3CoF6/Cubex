//! Versioned, declarative puzzle definitions. The runtime needs no source scripts.
use cubex_core::{
    assembly::{Assembly, Axis, Builder, Keep, LayerTurn, Motion, Part, Selection, SolvedRule},
    geometry::{Face, Solid},
};
use glam::{DQuat, DVec3 as V};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    version: u32,
    #[serde(default, with = "Goal")]
    solved: SolvedRule,
    #[serde(default)]
    parts: Vec<Body>,
    builder: Option<Vec<Operation>>,
    #[serde(default)]
    turns: Vec<Layer>,
    #[serde(default)]
    axes: Vec<LayerAxis>,
    #[serde(default)]
    selections: BTreeMap<String, LayerMove>,
    /// Optional host-side sticker colors (RRGGBB). Geometry does not depend on them.
    #[serde(default)]
    palette: Vec<String>,
}

#[derive(Deserialize)]
#[serde(remote = "SolvedRule", rename_all = "snake_case")]
enum Goal {
    Strict,
    Rigid,
    ColorDirections,
    ColorAxes,
    PlaneCount(usize),
    DirectionsOrPlaneCount(usize),
    MonochromePlanes,
    DistinctColors,
    Pattern,
    ColorPattern,
    SavedPatterns,
    AdjoiningSameColors,
    RowsColsDistinct,
    RowsColsDiagDistinct,
    Never,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LayerAxis {
    normal: [f64; 3],
    #[serde(default)]
    pivot: [f64; 3],
    distances: Vec<f64>,
    stops: Vec<Vec<f64>>,
    #[serde(default)]
    connected: Vec<Vec<usize>>,
    follow_layer: Option<usize>,
    follow_part: Option<usize>,
    #[serde(default)]
    limits: Vec<Option<[f64; 2]>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LayerMove {
    axis: usize,
    layers: Vec<usize>,
    degrees: Option<f64>,
    steps: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    surface: Vec<Shape>,
    logical: Option<Vec<Shape>>,
    collision: Option<Vec<Shape>>,
    unmarked_axis: Option<[f64; 3]>,
    #[serde(default)]
    cuts: Vec<Cut>,
    #[serde(default)]
    remove_bare: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Shape {
    Box(Cuboid),
    Convex(Polyhedron),
    Round(Round),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Round {
    base: [f64; 3],
    radius: f64,
    sticker: Option<usize>,
    center: Option<[f64; 3]>,
    top: Option<[f64; 3]>,
    caps: Option<[Option<usize>; 2]>,
}

impl Round {
    fn build(self) -> Result<Solid, &'static str> {
        let base = V::from(self.base);
        let end = match (self.top, self.center, self.caps) {
            (Some(t), None, _) | (None, Some(t), None) => V::from(t),
            _ => return Err("expected cylinder top or circle center"),
        };
        let axis = end - base;
        if !self.radius.is_finite()
            || self.radius <= 1e-9
            || !axis.is_finite()
            || axis.length() <= 1e-9
        {
            return Err("invalid round part");
        }
        let n = axis.normalize();
        // pCubes rotates from +Z (+Y here), using X for the antipodal case.
        let rotation = match V::Y.cross(n).try_normalize() {
            Some(a) => DQuat::from_axis_angle(a, V::Y.angle_between(n)),
            None if n.y < 0. => DQuat::from_rotation_x(std::f64::consts::PI),
            None => DQuat::IDENTITY,
        };
        let ring = |origin: V| {
            (0..64)
                .map(|i| {
                    let (s, c) = (i as f64 * std::f64::consts::TAU / 64.).sin_cos();
                    origin + rotation * V::new(c, 0., -s) * self.radius
                })
                .collect::<Vec<_>>()
        };
        let top = ring(end);
        if self.center.is_some() {
            return Ok(Solid(
                vec![Face {
                    vertices: top,
                    normal: n,
                    sticker: self.sticker,
                    hidden_edges: vec![],
                }],
                false,
            ));
        }
        let bottom = ring(base);
        let [lo, hi] = self.caps.unwrap_or_default();
        let mut faces = vec![
            Face {
                vertices: bottom.iter().rev().copied().collect(),
                normal: -n,
                sticker: lo,
                hidden_edges: vec![],
            },
            Face {
                vertices: top.clone(),
                normal: n,
                sticker: hi,
                hidden_edges: vec![],
            },
        ];
        for i in 0..64 {
            let j = (i + 1) % 64;
            faces.push(Face {
                vertices: vec![top[i], bottom[i], bottom[j], top[j]],
                normal: (bottom[j] - bottom[i]).cross(n).normalize(),
                sticker: self.sticker,
                hidden_edges: vec![0, 2],
            });
        }
        Ok(Solid(faces, false))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Polyhedron {
    vertices: Vec<[f64; 3]>,
    faces: Vec<Vec<usize>>,
    stickers: Option<Vec<Option<usize>>>,
    hidden_edges: Option<Vec<Vec<usize>>>,
    #[serde(default)]
    general: bool,
}

#[derive(Deserialize)]
#[serde(remote = "Keep", rename_all = "lowercase")]
enum CutSide {
    Both,
    Negative,
    Positive,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Rim {
    All(bool),
    Bits(u32),
}

impl Default for Rim {
    fn default() -> Self {
        Self::All(false)
    }
}

impl Rim {
    fn mask(self) -> u64 {
        match self {
            Self::All(true) => u64::MAX,
            Self::All(false) => 0,
            Self::Bits(bits) => bits.into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cut {
    normal: [f64; 3],
    #[serde(default)]
    point: [f64; 3],
    #[serde(default, with = "CutSide")]
    keep: Keep,
    /// Stickers for newly exposed negative and positive halves.
    #[serde(default)]
    stickers: [Option<usize>; 2],
    #[serde(default)]
    hide_rim: [Rim; 2],
}

impl Cut {
    fn apply(self, builder: &mut Builder) -> Result<(), &'static str> {
        builder.cut_with_rims(
            self.point.into(),
            self.normal.into(),
            self.keep,
            self.stickers,
            self.hide_rim.map(Rim::mask),
        )
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Operation {
    Add(Shape),
    AddMany(Vec<Shape>),
    Cut(Cut),
    SplitByAxes,
    CutAxis {
        axis: usize,
        plane: usize,
        #[serde(default, with = "CutSide")]
        keep: Keep,
        #[serde(default)]
        stickers: [Option<usize>; 2],
        #[serde(default)]
        hide_rim: [Rim; 2],
    },
    HideAll,
    ShowAll,
    InvertVisibility,
    HideNegative {
        normal: [f64; 3],
        #[serde(default)]
        point: [f64; 3],
    },
    HideLayers {
        axis: usize,
        layers: Vec<usize>,
        #[serde(default)]
        any: bool,
    },
    HideContaining(Vec<[f64; 3]>),
    RemoveContaining(Vec<[f64; 3]>),
    RemoveVisible,
    RemoveBare,
    SaveSolvedState,
    Turn {
        axis: usize,
        layers: Vec<usize>,
        degrees: f64,
        #[serde(default)]
        snap: bool,
    },
    Undo(usize),
    UndoUpTo(usize),
    Translate([f64; 3]),
    Rotate {
        normal: [f64; 3],
        #[serde(default)]
        pivot: [f64; 3],
        degrees: f64,
    },
}

impl Operation {
    fn apply(self, b: &mut Builder) -> Result<(), &'static str> {
        match self {
            Self::Add(shape) => b.add(solid(shape)?)?,
            Self::AddMany(shapes) => {
                let solids = shapes
                    .into_iter()
                    .map(solid)
                    .collect::<Result<Vec<_>, _>>()?;
                b.add_many(solids)?
            }
            Self::Cut(c) => c.apply(b)?,
            Self::CutAxis {
                axis,
                plane,
                keep,
                stickers,
                hide_rim,
            } => b.cut_axis_with_rims(axis, plane, keep, stickers, hide_rim.map(Rim::mask))?,
            Self::SplitByAxes => b.split_by_axes()?,
            Self::HideAll => b.set_visible(false),
            Self::ShowAll => b.set_visible(true),
            Self::InvertVisibility => b.invert_visibility(),
            Self::HideNegative { point, normal } => b.hide_negative(point.into(), normal.into())?,
            Self::HideLayers { axis, layers, any } => b.hide_layers(axis, &layers, any)?,
            Self::HideContaining(points) => b.hide_where(contains_any(points)?),
            Self::RemoveContaining(points) => b.remove_where(contains_any(points)?),
            Self::RemoveVisible => b.remove_where(|_| true),
            Self::RemoveBare => b.remove_bare(),
            Self::SaveSolvedState => b.save_solved_state(),
            Self::Turn {
                axis,
                layers,
                degrees,
                snap,
            } => {
                if snap {
                    b.turn_nearest(axis, &layers, degrees.to_radians())?
                } else {
                    b.turn(axis, &layers, degrees.to_radians())?
                }
            }
            Self::Undo(n) => b.undo(n)?,
            Self::UndoUpTo(n) => b.undo(n.min(b.undo_depth()))?,
            Self::Translate(offset) => b.transform(DQuat::IDENTITY, offset.into())?,
            Self::Rotate {
                normal,
                pivot,
                degrees,
            } => {
                let n = V::from(normal)
                    .try_normalize()
                    .ok_or("invalid rotation axis")?;
                let q = DQuat::from_axis_angle(n, degrees.to_radians());
                let p = V::from(pivot);
                b.transform(q, p - q * p)?;
            }
        }
        Ok(())
    }
}

fn contains_any(points: Vec<[f64; 3]>) -> Result<impl Fn(&Solid) -> bool, &'static str> {
    if points.is_empty() || points.iter().flatten().any(|x| !x.is_finite()) {
        return Err("invalid construction points");
    }
    Ok(move |s: &Solid| points.iter().any(|&p| s.contains(p.into())))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cuboid {
    min: [f64; 3],
    max: [f64; 3],
    /// Faces ordered +X, -X, +Y, -Y, +Z, -Z.
    #[serde(default)]
    stickers: [Option<usize>; 6],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    axis: [f64; 3],
    #[serde(default)]
    pivot: [f64; 3],
    #[serde(deserialize_with = "Option::deserialize")]
    min: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    max: Option<f64>,
    degrees: BTreeMap<String, f64>,
}

fn solids(shapes: Vec<Shape>) -> Result<Vec<Solid>, &'static str> {
    shapes.into_iter().map(solid).collect()
}

fn solid(shape: Shape) -> Result<Solid, &'static str> {
    let b = match shape {
        Shape::Round(r) => return r.build(),
        Shape::Convex(p) => {
            let vs: Vec<_> = p.vertices.into_iter().map(V::from_array).collect();
            let stickers = p.stickers.unwrap_or_else(|| vec![None; p.faces.len()]);
            if stickers.len() != p.faces.len() {
                return Err("expected one sticker per face");
            }
            if let Some(hidden) = &p.hidden_edges
                && hidden.len() != p.faces.len()
            {
                return Err("expected one edge list per face");
            }
            if p.general {
                let hidden = p
                    .hidden_edges
                    .unwrap_or_else(|| vec![vec![]; p.faces.len()]);
                let polygons = p
                    .faces
                    .into_iter()
                    .zip(stickers)
                    .zip(hidden)
                    .map(|((ids, sticker), edges)| (ids, sticker, edges));
                return Solid::general(&vs, polygons);
            }
            let mut solid = Solid::convex(&vs, p.faces.iter().cloned().zip(stickers))?;
            if let Some(hidden) = p.hidden_edges {
                for ((face, ids), edges) in solid.0.iter_mut().zip(&p.faces).zip(hidden) {
                    let reversed = face.vertices[0] != vs[ids[0]];
                    for i in edges {
                        if i >= ids.len() {
                            return Err("invalid hidden edge");
                        }
                        // Reversing winding reverses the endpoints of each edge too.
                        let edge = if reversed {
                            (2 * ids.len() - 2 - i) % ids.len()
                        } else {
                            i
                        };
                        face.hidden_edges.push(edge);
                    }
                }
            }
            return Ok(solid);
        }
        Shape::Box(b) => b,
    };
    let lo = V::from_array(b.min);
    let hi = V::from_array(b.max);
    let extent = hi - lo;
    if !extent.is_finite() || extent.min_element() <= 1e-9 {
        return Err("invalid box dimensions");
    }
    let mut solid = Solid::cube(0.5);
    for (f, sticker) in solid.0.iter_mut().zip(b.stickers) {
        f.sticker = sticker;
        for p in &mut f.vertices {
            *p = lo + (*p + V::splat(0.5)) * extent;
        }
    }
    Ok(solid)
}

impl Definition {
    /// Host inspection for catalog validation, independent of a player's state.
    pub fn move_names(&self) -> impl Iterator<Item = &str> {
        self.turns
            .iter()
            .flat_map(|layer| layer.degrees.keys().map(String::as_str))
            .chain(self.selections.keys().map(String::as_str))
    }

    pub fn build(self) -> Result<Assembly, &'static str> {
        if self.version != 1 {
            return Err("unsupported Cubex definition version");
        }
        let mut axes: Vec<_> = self
            .axes
            .into_iter()
            .map(|axis| Axis {
                normal: V::from_array(axis.normal),
                pivot: V::from_array(axis.pivot),
                distances: axis.distances,
                connected: axis.connected,
                follow_layer: axis.follow_layer,
                follow_part: axis.follow_part,
                limits: axis
                    .limits
                    .into_iter()
                    .map(|l| l.map(|[lo, hi]| (lo.to_radians(), hi.to_radians())))
                    .collect(),
                stops: axis
                    .stops
                    .into_iter()
                    .map(|row| row.into_iter().map(f64::to_radians).collect())
                    .collect(),
            })
            .collect();
        let mut parts = Vec::new();
        let mut saved_states = Vec::new();
        if let Some(ops) = self.builder {
            if !self.parts.is_empty() {
                return Err("choose parts or builder");
            }
            let mut builder = Builder::new(axes)?;
            for op in ops {
                op.apply(&mut builder)?;
            }
            let (p, a, saved) = builder.finish()?;
            (parts, axes, saved_states) = (p, a, saved);
        }
        let mut centers = Vec::new();
        for body in self.parts {
            if !body.cuts.is_empty() || body.remove_bare {
                // A cut creates independent parts. Custom hulls and center
                // symmetry only have meaning on a finished rigid body.
                if body.surface.len() != 1
                    || body.logical.is_some()
                    || body.collision.is_some()
                    || body.unmarked_axis.is_some()
                {
                    return Err("cutting requires one solid without overrides");
                }
                let mut builder = Builder::default();
                for shape in body.surface {
                    builder.add(solid(shape)?)?;
                }
                for cut in body.cuts {
                    cut.apply(&mut builder)?;
                }
                if body.remove_bare {
                    builder.remove_bare();
                }
                if builder.visible().next().is_some() {
                    parts.extend(builder.finish()?.0);
                }
                continue;
            }
            if let Some(axis) = body.unmarked_axis {
                centers.push((parts.len(), V::from_array(axis)));
            }
            let surface = solids(body.surface)?;
            parts.push(Part {
                logical: body
                    .logical
                    .map(solids)
                    .transpose()?
                    .unwrap_or_else(|| surface.clone()),
                collision: body
                    .collision
                    .map(solids)
                    .transpose()?
                    .unwrap_or_else(|| surface.clone()),
                surface,
            });
        }
        let mut moves = BTreeMap::new();
        for layer in self.turns {
            if layer.degrees.is_empty() {
                return Err("missing turn angles");
            }
            for (name, angle) in layer.degrees {
                let t = LayerTurn {
                    pivot: V::from_array(layer.pivot),
                    axis: V::from_array(layer.axis),
                    min: layer.min.unwrap_or(f64::NEG_INFINITY),
                    max: layer.max.unwrap_or(f64::INFINITY),
                    angle: angle.to_radians(),
                };
                if name.trim().is_empty() || moves.insert(name, t).is_some() {
                    return Err("empty or repeated turn name");
                }
            }
        }
        let mut result = if axes.is_empty() && self.selections.is_empty() {
            Assembly::new(parts, moves)?
        } else {
            if !moves.is_empty() {
                return Err("cannot combine strict and layered moves");
            }
            let mut selections = BTreeMap::new();
            for (name, m) in self.selections {
                let motion = match (m.degrees, m.steps) {
                    (Some(a), None) => Motion::Exact(a.to_radians()),
                    (None, Some(s)) => Motion::Steps(s),
                    _ => return Err("specify either degrees or steps"),
                };
                selections.insert(
                    name,
                    Selection {
                        axis: m.axis,
                        layers: m.layers,
                        motion,
                    },
                );
            }
            Assembly::layered(parts, axes, selections)?
        };
        for (i, axis) in centers {
            result = result.with_unmarked_center(i, axis)?;
        }
        let result = result.with_solved_rule(self.solved)?;
        if self.solved == SolvedRule::SavedPatterns {
            result.with_saved_states(saved_states)
        } else {
            Ok(result)
        }
    }
}

/// Load a standalone JSON definition. A catalog entry uses the same definition type.
pub fn load(json: &str) -> Result<Assembly, Box<dyn std::error::Error>> {
    Ok(load_with_palette(json)?.0)
}

/// Load a definition together with its optional RRGGBB sticker palette.
pub fn load_with_palette(
    json: &str,
) -> Result<(Assembly, Vec<String>), Box<dyn std::error::Error>> {
    let definition: Definition = serde_json::from_str(json)?;
    let palette = definition.palette.clone();
    Ok((definition.build()?, palette))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubex_core::{Puzzle, assembly::Block};

    #[test]
    fn cylinder_sides_keep_color_but_do_not_constrain_directions() {
        let puzzle = load(
            r#"{
            "version":1, "solved":"color_directions",
            "parts":[{"surface":[{"base":[0,1,0],"top":[0,-1,0],"radius":1,
                       "sticker":0,"caps":[1,2]}],"cuts":[{"normal":[0,1,0]}]}],
            "turns":[{"axis":[0,1,0],"min":0,"max":1,"degrees":{"U":90}}]
        }"#,
        )
        .unwrap();
        assert!(puzzle.is_solved());
        assert!(puzzle.invariant_color_directions());
        let pieces = puzzle.observe();
        assert_eq!(pieces.len(), 2);
        for piece in pieces {
            let sides: Vec<_> = piece.0.iter().filter(|f| f.sticker == Some(0)).collect();
            assert_eq!(sides.len(), 64);
            for f in sides {
                assert!(f.normal.dot(f.vertices[0]) > 0.99);
                assert_eq!(f.hidden_edges.len(), 2);
                for &i in &f.hidden_edges {
                    let edge = f.vertices[i] - f.vertices[(i + 1) % 4];
                    assert!(edge.abs().distance(V::Y) < 1e-12);
                }
            }
        }
    }

    #[test]
    fn sliced_circle_has_no_caps_or_thickness() {
        let disk = solid(
            serde_json::from_str(
                r#"{"base":[0,0,0],"center":[1,0,0],
            "radius":2,"sticker":4}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(disk.0[0].vertices.len(), 64);
        assert!(disk.contains(V::X));
        assert!(!disk.contains(V::ZERO));
        assert!(!disk.contains(V::X + 3. * V::Y));
        let mut b = Builder::default();
        b.add(disk).unwrap();
        b.cut_with_rims(V::ZERO, V::Y, Keep::Both, [Some(8); 2], [u64::MAX, 0])
            .unwrap();
        let parts: Vec<_> = b.visible().collect();
        assert_eq!(parts.len(), 2);
        for (i, s) in parts.iter().enumerate() {
            assert_eq!(s.0.len(), 1);
            let f = &s.0[0];
            assert_eq!(f.vertices.len(), 33);
            assert_eq!(f.sticker, Some(4));
            assert_eq!(f.hidden_edges.len(), 1 - i);
        }
    }

    #[test]
    fn reversed_loop_keeps_hidden_edge_endpoints() {
        let shape = r#"{"vertices":[[0,0,0],[1,0,0],[0,1,0],[0,0,1]],
            "faces":[[0,1,2],[0,1,3],[1,2,3],[2,0,3]],"hidden_edges":[[0],[],[],[]]}"#;
        let mesh = solid(serde_json::from_str(shape).unwrap()).unwrap();
        let face = &mesh.0[0];
        assert_eq!(face.hidden_edges, [1]);
        assert_eq!(face.vertices[1..], [V::X, V::ZERO]);
        assert!(solid(serde_json::from_str(&shape.replace("[[0],", "[[3],")).unwrap()).is_err());
    }

    const PUZZLE: &str = r#"{
      "version":1,
      "parts":[
        {"surface":[{"min":[-1,0,0],"max":[1,1,1],"stickers":[1,0,2,null,5,null]}]},
        {"surface":[{"min":[0,-1,-1],"max":[1,0,0]}]}
      ],
      "turns":[
        {"axis":[1,0,0],"min":0,"max":1,"degrees":{"R":-90}},
        {"axis":[0,1,0],"min":0,"max":1,"degrees":{"U":-90,"U'":90}}
      ]
    }"#;

    #[test]
    fn bandage_rotates_away_from_a_cut() {
        let puzzle = load(PUZZLE).unwrap();
        assert!(matches!(puzzle.preview("R"), Err(Block::Straddles { .. })));
        let moved = puzzle.attempt(&"U".into()).unwrap();
        assert!(moved.preview("R").is_ok());
        assert!(moved.attempt(&"U'".into()).unwrap().is_solved());
    }

    #[test]
    fn incompatible_definitions_are_rejected() {
        assert!(load(&PUZZLE.replace("version\":1", "version\":2")).is_err());
        assert!(load(&PUZZLE.replace("\"U\":", "\"R\":")).is_err());
        assert!(load(&PUZZLE.replace("[1,1,1]", "[-1,1,1]")).is_err());
    }
}
