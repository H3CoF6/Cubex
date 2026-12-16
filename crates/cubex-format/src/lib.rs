//! Versioned, declarative puzzle definitions. The runtime needs no source scripts.
use cubex_core::{
    assembly::{Assembly, Axis, LayerTurn, Motion, Part, Selection, SolvedRule},
    geometry::Solid,
};
use glam::DVec3 as V;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    version: u32,
    #[serde(default, with = "Goal")]
    solved: SolvedRule,
    parts: Vec<Body>,
    #[serde(default)]
    turns: Vec<Layer>,
    #[serde(default)]
    axes: Vec<LayerAxis>,
    #[serde(default)]
    selections: BTreeMap<String, LayerMove>,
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
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Polyhedron {
    vertices: Vec<[f64; 3]>,
    faces: Vec<Vec<usize>>,
    stickers: Option<Vec<Option<usize>>>,
}

#[derive(Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Keep {
    #[default]
    Both,
    Negative,
    Positive,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cut {
    normal: [f64; 3],
    #[serde(default)]
    point: [f64; 3],
    #[serde(default)]
    keep: Keep,
    /// Stickers for newly exposed negative and positive halves.
    #[serde(default)]
    stickers: [Option<usize>; 2],
}

impl Cut {
    fn apply(self, pieces: Vec<Solid>) -> Result<Vec<Solid>, &'static str> {
        let n = V::from_array(self.normal)
            .try_normalize()
            .ok_or("invalid cut normal")?;
        let point = V::from_array(self.point);
        if !point.is_finite() || !n.is_normalized() {
            return Err("invalid cut plane");
        }
        let mut result = Vec::new();
        for piece in pieces {
            let halves = piece.split(point, n);
            let split = halves.len() == 2;
            for (side, mut half) in halves.into_iter().enumerate() {
                let positive = if split {
                    half.0.last_mut().unwrap().sticker = self.stickers[side];
                    side == 1
                } else {
                    (half.center() - point).dot(n) > 0.
                };
                if self.keep == Keep::Both || (self.keep == Keep::Positive) == positive {
                    result.push(half);
                }
            }
        }
        Ok(result)
    }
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
    shapes
        .into_iter()
        .map(|shape| {
            let b = match shape {
                Shape::Convex(p) => {
                    let vs: Vec<_> = p.vertices.into_iter().map(V::from_array).collect();
                    let stickers = p.stickers.unwrap_or_else(|| vec![None; p.faces.len()]);
                    if stickers.len() != p.faces.len() {
                        return Err("expected one sticker per face");
                    }
                    return Solid::convex(&vs, p.faces.into_iter().zip(stickers));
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
        })
        .collect()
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
        let mut parts = Vec::new();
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
                let mut pieces = solids(body.surface)?;
                for cut in body.cuts {
                    pieces = cut.apply(pieces)?;
                }
                for piece in pieces {
                    if body.remove_bare && piece.0.iter().all(|f| f.sticker.is_none()) {
                        continue;
                    }
                    parts.push(Part {
                        logical: vec![piece.clone()],
                        collision: vec![piece.clone()],
                        surface: vec![piece],
                    });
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
        let mut result = if self.axes.is_empty() && self.selections.is_empty() {
            Assembly::new(parts, moves)?
        } else {
            if !moves.is_empty() {
                return Err("cannot combine strict and layered moves");
            }
            let axes = self
                .axes
                .into_iter()
                .map(|axis| Axis {
                    normal: V::from_array(axis.normal),
                    pivot: V::from_array(axis.pivot),
                    distances: axis.distances,
                    connected: axis.connected,
                    follow_layer: axis.follow_layer,
                    follow_part: axis.follow_part,
                    stops: axis
                        .stops
                        .into_iter()
                        .map(|row| row.into_iter().map(f64::to_radians).collect())
                        .collect(),
                })
                .collect();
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
        result.with_solved_rule(self.solved)
    }
}

/// Load a standalone JSON definition. A catalog entry uses the same definition type.
pub fn load(json: &str) -> Result<Assembly, Box<dyn std::error::Error>> {
    Ok(serde_json::from_str::<Definition>(json)?.build()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubex_core::{Puzzle, assembly::Block};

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
