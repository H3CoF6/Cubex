//! Puppet I uses a 3x3 mechanism inside a 4x4x4 envelope. The origin is
//! the pivot. The outside spans [-2.5,1.5] along each axis in the home pose.
use super::{Bandage, Goal, Result, Snapshot, decode};
use cubex_core::{
    assembly::{Assembly, LayerTurn, Part},
    geometry::Solid,
};
use glam::{DMat3, DQuat, DVec3 as V};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    f64::consts::FRAC_PI_2,
};

// Deliberately omit clash, turns and any attached solution.
#[derive(Deserialize)]
struct Share {
    d: Model,
    s: Option<Snapshot>,
}
#[derive(Deserialize)]
struct Model {
    state: Goal,
    shapes: Shapes,
    bandage: Bandage,
}
#[derive(Deserialize)]
struct Shapes {
    size: usize,
    pieces: Vec<Piece>,
    core: Vec<[i32; 3]>,
}
#[derive(Deserialize)]
struct Piece {
    stickers: Vec<usize>,
    faces: Vec<[i32; 3]>,
    cells: Vec<[i32; 3]>,
}

fn vec(p: [i32; 3]) -> V {
    V::from_array(p.map(f64::from))
}

fn cube(center: V) -> Solid {
    let mut solid = Solid::cube(0.5);
    for f in &mut solid.0 {
        for v in &mut f.vertices {
            *v += center;
        }
    }
    solid
}

fn part(logical: Vec<Solid>, piece: &Piece, palette: &BTreeMap<[i32; 3], usize>) -> Part {
    let cells = &piece.cells;
    let mut collision = Vec::new();
    let mut faces = Vec::new();
    for &cell in cells {
        let center = vec(cell);
        let mut hull = cube(center);
        for f in &hull.0 {
            let adjacent = (center + f.normal).as_ivec3().to_array();
            if cells.contains(&adjacent) {
                continue;
            }
            let mut face = f.clone();
            // A centre or edge can start underneath a different piece's
            // overhang. Its sticker directions belong to the piece itself.
            let direction = f.normal.as_ivec3().to_array();
            face.sticker = piece
                .faces
                .contains(&direction)
                .then(|| palette[&direction]);
            // Adjacent exterior tiles of one rigid piece form one sticker,
            // including the L-shaped patches around the small edge pieces.
            if face.sticker.is_some() {
                for (i, (&a, &b)) in f
                    .vertices
                    .iter()
                    .zip(f.vertices.iter().cycle().skip(1))
                    .enumerate()
                {
                    let neighbor = center + (b - a).cross(f.normal);
                    if cells.contains(&neighbor.as_ivec3().to_array())
                        && !cells.contains(&(neighbor + f.normal).as_ivec3().to_array())
                    {
                        face.hidden_edges.push(i);
                    }
                }
            }
            faces.push(face);
        }
        // Inner pieces need clearance under the outer shell. Bound their
        // radial reach by sqrt(2), below the shell's inner radius of 1.5.
        if !cell.contains(&-2) {
            for f in &mut hull.0 {
                for v in &mut f.vertices {
                    *v = v.clamp(-V::ONE, V::ONE);
                }
            }
        }
        collision.push(hull);
    }
    Part {
        logical,
        collision,
        surface: vec![Solid(faces, false)],
    }
}

fn moves() -> BTreeMap<String, LayerTurn> {
    let mut turns = BTreeMap::new();
    for (face, axis) in [('R', V::X), ('U', V::Y), ('F', V::Z)] {
        for (name, min) in [(face, 0.5), (face.to_ascii_lowercase(), -0.5)] {
            for (suffix, n) in [("", -1.), ("'", 1.), ("2", -2.), ("2'", 2.)] {
                turns.insert(
                    format!("{name}{suffix}"),
                    LayerTurn {
                        axis,
                        pivot: V::ZERO,
                        min,
                        max: f64::INFINITY,
                        angle: n * FRAC_PI_2,
                    },
                );
            }
        }
    }
    turns
}

// Proper cube rotations. Match a piece by its entire set of sticker colours,
// then use the normals to recover its orientation, including corner twists.
fn rotations() -> Vec<DQuat> {
    let axes = [V::X, V::Y, V::Z, -V::X, -V::Y, -V::Z];
    let mut result = vec![];
    for x in axes {
        for y in axes {
            if x.dot(y) == 0. {
                result.push(DQuat::from_mat3(&DMat3::from_cols(x, y, x.cross(y))));
            }
        }
    }
    result
}
type Slot = ([i32; 3], [i32; 3]);
fn slot(pos: V, face: V) -> Slot {
    (
        pos.round().as_ivec3().to_array(),
        face.round().as_ivec3().to_array(),
    )
}

/// Build a Puppet I assembly from a share. Signed half turns use R2 and
/// R2' for the R and R' paths respectively, likewise for the other layers.
pub fn puppet(input: &str) -> Result<Assembly> {
    let Share { d, s } = decode(input)?;
    let shapes = d.shapes;
    let goal = d.state.goal;
    let current = s.as_ref().map_or(&goal, |s| &s.p);
    if shapes.size != 5
        || shapes.core != [[0; 3]]
        || shapes.pieces.len() != 26
        || goal.len() != 54
        || current.len() != 54
        || d.bandage.groups.len() != 1
    {
        return Err("expected Puppet I shapes".into());
    }
    let mut slots = BTreeMap::new();
    let mut by_id = BTreeMap::new();
    let mut palette = BTreeMap::new();
    let mut cells = BTreeSet::new();
    for p in &shapes.pieces {
        if p.stickers.len() != p.faces.len()
            || !(1..=3).contains(&p.faces.len())
            || p.faces.iter().any(|&n| vec(n).length_squared() != 1.)
        {
            return Err("invalid piece".into());
        }
        let pos = p.faces.iter().copied().map(vec).sum::<V>();
        if pos.length_squared() != p.faces.len() as f64 || pos.abs().max_element() > 1. {
            return Err("inconsistent piece normals".into());
        }
        for (&id, &normal) in p.stickers.iter().zip(&p.faces) {
            let key = slot(pos, vec(normal));
            if id >= 54
                || by_id.insert(id, key).is_some()
                || slots.insert(key, id).is_some()
                || palette
                    .insert(normal, &goal[id])
                    .is_some_and(|c| c != &goal[id])
            {
                return Err("invalid sticker layout".into());
            }
        }
        for &cell in &p.cells {
            if cell == [0; 3] || cell.iter().any(|v| !(-2..=1).contains(v)) || !cells.insert(cell) {
                return Err("invalid voxel layout".into());
            }
        }
    }
    if cells.len() != 63
        || slots.len() != 54
        || palette.values().collect::<BTreeSet<_>>().len() != 6
    {
        return Err("incomplete Puppet I model".into());
    }
    // Match the desktop palette for standard colours. For other themes
    // preserve distinct colour IDs using the home face order.
    let standard = ["🟥", "🟧", "⬜", "🟨", "🟩", "🟦"];
    let indices = palette
        .iter()
        .map(|(&n, c)| {
            standard
                .iter()
                .position(|&x| x == c.as_str())
                .map(|id| (n, id))
        })
        .collect::<Option<BTreeMap<_, _>>>()
        .unwrap_or_else(|| palette.keys().enumerate().map(|(i, &n)| (n, i)).collect());
    let group = &d.bandage.groups[0];
    if group.len() != 9
        || group.iter().any(|i| !by_id.contains_key(i))
        || group.iter().collect::<BTreeSet<_>>().len() != 9
    {
        return Err("invalid bandage".into());
    }
    let mut parts = Vec::new();
    let mut poses = Vec::new();
    let mut centers = Vec::new();
    let rotations = rotations();
    let mut occupied = BTreeSet::new();
    let mut bound = false;
    let mut placed = BTreeSet::new();
    for p in &shapes.pieces {
        // The three empty edge slots move as part of the bandaged corner.
        // Empty center slots still participate in snapshot validation.
        if p.cells.is_empty() && p.faces.len() != 1 {
            if p.faces.len() != 2 || !p.stickers.iter().all(|i| group.contains(i)) {
                return Err("missing piece geometry".into());
            }
            continue;
        }
        let glued = p.stickers.iter().any(|i| group.contains(i));
        let ids = if glued { group } else { &p.stickers };
        if glued {
            if bound || !p.stickers.iter().all(|i| group.contains(i)) {
                return Err("split bandage".into());
            }
            bound = true;
        }
        let at = |q: DQuat, id: usize| {
            let (pos, normal) = by_id[&id];
            slots[&slot(q * vec(pos), q * vec(normal))]
        };
        let &q = rotations
            .iter()
            .find(|&&q| ids.iter().all(|&i| goal[i] == current[at(q, i)]))
            .ok_or("cannot place rigid piece")?;
        if glued
            && let Some(gs) = s.as_ref().and_then(|s| s.g.as_ref())
            && (gs.len() != 1
                || gs[0].len() != 9
                || !ids.iter().all(|&i| gs[0].contains(&at(q, i))))
        {
            return Err("inconsistent bandage snapshot".into());
        }
        if ids.iter().any(|&i| !placed.insert(at(q, i))) {
            return Err("duplicate piece in snapshot".into());
        }
        if p.cells.is_empty() {
            continue;
        }
        for &cell in &p.cells {
            if !occupied.insert((q * vec(cell)).round().as_ivec3().to_array()) {
                return Err("overlapping pieces in snapshot".into());
            }
        }
        let positions: BTreeSet<_> = ids.iter().map(|i| by_id[i].0).collect();
        let logical = positions.into_iter().map(|pos| cube(vec(pos))).collect();
        if ids.len() == 1 {
            centers.push((parts.len(), vec(p.faces[0])));
        }
        parts.push(part(logical, p, &indices));
        poses.push(q);
    }
    if !bound || placed.len() != 54 || parts.len() != 20 || centers.len() != 3 {
        return Err("unexpected Puppet I body layout".into());
    }
    let mut puzzle = Assembly::new(parts, moves())?;
    for (i, axis) in centers {
        puzzle = puzzle.with_unmarked_center(i, axis)?;
    }
    Ok(puzzle.with_rotations(&poses)?)
}
