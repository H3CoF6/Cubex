//! Versioned, declarative puzzle definitions. The runtime needs no source scripts.
use cubex_core::{
    assembly::{Assembly, LayerTurn, Part},
    geometry::Solid,
};
use glam::DVec3 as V;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    version: u32,
    parts: Vec<Body>,
    turns: Vec<Layer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    surface: Vec<Cuboid>,
    logical: Option<Vec<Cuboid>>,
    collision: Option<Vec<Cuboid>>,
    unmarked_axis: Option<[f64; 3]>,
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
    min: f64,
    max: f64,
    degrees: BTreeMap<String, f64>,
}

fn solids(bounds: Vec<Cuboid>) -> Result<Vec<Solid>, &'static str> {
    bounds
        .into_iter()
        .map(|b| {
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
    }

    pub fn build(self) -> Result<Assembly, &'static str> {
        if self.version != 1 {
            return Err("unsupported Cubex definition version");
        }
        let mut parts = Vec::new();
        let mut centers = Vec::new();
        for body in self.parts {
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
                    min: layer.min,
                    max: layer.max,
                    angle: angle.to_radians(),
                };
                if name.trim().is_empty() || moves.insert(name, t).is_some() {
                    return Err("empty or repeated turn name");
                }
            }
        }
        let mut result = Assembly::new(parts, moves)?;
        for (i, axis) in centers {
            result = result.with_unmarked_center(i, axis)?;
        }
        Ok(result)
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
