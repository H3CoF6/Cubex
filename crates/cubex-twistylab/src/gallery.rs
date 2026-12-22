//! TwistyLab gallery puzzles. Turns and legal paths come from the share's
//! discrete model; the rendered geometry comes from the extracted generator
//! asset, with the share's flat net kept as a fallback.
use super::{Model, Result, decode, resolve_layer};
use cubex_core::{
    Puzzle,
    assembly::Motion as GripMotion,
    mechanism::{Mechanism, Motion as ActionMotion},
};
use glam::{DQuat, DVec3 as V};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeMap, f64::consts::FRAC_PI_2};

#[derive(Deserialize)]
struct GalleryShare {
    d: Model,
}

#[derive(Deserialize, Clone)]
pub struct Geometry {
    /// One 3D polygon per facelet, in facelet order.
    pub faces: Vec<Vec<[f64; 3]>>,
    /// Facelet index -> sticker slot index in the share's goal order.
    pub slots: Vec<usize>,
}

#[derive(Clone)]
pub struct Twistylab {
    mechanism: Mechanism,
    /// One polygon per part: facelet order for 3D models, sticker order for the flat fallback.
    pub tiles: Vec<Vec<V>>,
    pub centers: Vec<V>,
    pub face_normals: Vec<V>,
    /// Facelet index -> sticker slot index.
    pub sticker_of_facelet: Vec<usize>,
    pub has_3d: bool,
    pub normal: V,
    pub palette: Vec<[u8; 3]>,
    colors: BTreeMap<String, usize>,
    pub moves: Vec<String>,
    inverse_names: BTreeMap<String, String>,
    pub moving: BTreeMap<String, Vec<usize>>,
    pub pivots: BTreeMap<String, V>,
    pub move_axis: BTreeMap<String, V>,
    pub move_angle: BTreeMap<String, f64>,
    pub scramble_moves: Vec<String>,
    pub part_count: usize,
}

fn default_camera() -> DQuat {
    DQuat::from_rotation_x(0.49) * DQuat::from_rotation_y(-0.63)
}

fn hash_rgb(text: &str) -> [u8; 3] {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    let hue = (hash % 360) as f64 / 360.0;
    let sat = 0.72;
    let val = 0.95;
    let sector = hue * 6.0;
    let i = sector.floor() as i32;
    let f = sector - f64::from(i);
    let p = val * (1.0 - sat);
    let q = val * (1.0 - sat * f);
    let t = val * (1.0 - sat * (1.0 - f));
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (val, t, p),
        1 => (q, val, p),
        2 => (p, val, t),
        3 => (p, q, val),
        4 => (t, p, val),
        _ => (val, p, q),
    };
    [
        (r * 255.0).round() as u8,
        (g * 255.0).round() as u8,
        (b * 255.0).round() as u8,
    ]
}

fn color_rgb(color: &str) -> [u8; 3] {
    match color {
        "⬜" => [246, 246, 246],
        "🟨" => [255, 221, 0],
        "🟥" | "🔴" => [215, 45, 45],
        "🟩" | "🟢" => [30, 180, 75],
        "🟦" | "🔵" => [45, 105, 225],
        "🟧" => [255, 135, 25],
        "🟪" | "🟣" => [175, 70, 210],
        "⬛" => [36, 38, 44],
        "🟫" => [135, 82, 40],
        _ => hash_rgb(color),
    }
}

fn polygon(points: &[Value]) -> Option<Vec<[f64; 2]>> {
    let mut out = Vec::new();
    for [x, y] in points.as_chunks::<2>().0 {
        out.push([x.as_f64()?, y.as_f64()?]);
    }
    (out.len() >= 3 && points.len().is_multiple_of(2)).then_some(out)
}

fn template_cells(template: &str, origin: [f64; 2], count: usize) -> Vec<[f64; 2]> {
    let chars: Vec<char> = template.chars().collect();
    let mut cells = Vec::new();
    let (mut x, mut y, mut i) = (0.0, 0.0, 0usize);
    while i < chars.len() && cells.len() < count {
        let c = chars[i];
        if c == '{' && chars.get(i + 1) == Some(&'}') {
            cells.push([x - origin[0], y - origin[1]]);
            x += 1.0;
            i += 2;
        } else if c == '\n' {
            y += 1.0;
            x = 0.0;
            i += 1;
        } else {
            // TwistyLab treats ASCII as half a cell and wide glyphs as one cell.
            x += if c.is_ascii() { 0.5 } else { 1.0 };
            i += 1;
        }
    }
    let cols = cells
        .iter()
        .map(|p| p[0].floor() as i64)
        .max()
        .map_or(1, |v| v + 1)
        .max(1);
    while cells.len() < count {
        let index = cells.len() as f64;
        cells.push([
            index % cols as f64,
            (y - origin[1]) + (index / cols as f64).floor(),
        ]);
    }
    cells
}

fn signed_area(points: &[[f64; 2]]) -> f64 {
    let mut area = 0.0;
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        area += a[0] * b[1] - b[0] * a[1];
    }
    area * 0.5
}

impl Twistylab {
    pub fn load(input: &str) -> Result<Self> {
        Self::load_with_geometry(input, None)
    }

    pub fn load_with_geometry(input: &str, geometry: Option<&Geometry>) -> Result<Self> {
        let share: GalleryShare = decode(input)?;
        let turns = share.d.turns;
        let mechanism = super::import_solved(input)?;
        let root: Value = decode(input)?;
        let goal: Vec<String> = serde_json::from_value(root["d"]["state"]["goal"].clone())?;
        let count = goal.len();

        // Palette indices by first appearance in the goal.
        let mut colors = BTreeMap::new();
        let mut palette = Vec::new();
        for color in &goal {
            if !colors.contains_key(color) {
                colors.insert(color.clone(), palette.len());
                palette.push(color_rgb(color));
            }
        }

        let camera = default_camera();
        let to_world = camera.inverse();
        let mut raw = root
            .get("v")
            .and_then(|v| v.get("p"))
            .and_then(Value::as_array)
            .and_then(|polys| {
                if polys.len() != count {
                    return None;
                }
                polys
                    .iter()
                    .map(|p| p.as_array().and_then(|p| polygon(p)))
                    .collect::<Option<Vec<_>>>()
            });
        if raw.is_none() {
            let template = root["d"]["display"]["template"]
                .as_str()
                .unwrap_or_default();
            let origin = root
                .get("o")
                .and_then(Value::as_array)
                .map(|o| {
                    [
                        o.first().and_then(Value::as_f64).unwrap_or(0.0),
                        o.get(1).and_then(Value::as_f64).unwrap_or(0.0),
                    ]
                })
                .unwrap_or([0.0, 0.0]);
            let cells = template_cells(template, origin, count);
            let cells: Vec<Vec<[f64; 2]>> = cells
                .into_iter()
                .map(|[x, y]| {
                    let (x, y) = (x - 0.5, y - 0.5);
                    vec![
                        [x - 0.44, y - 0.44],
                        [x + 0.44, y - 0.44],
                        [x + 0.44, y + 0.44],
                        [x - 0.44, y + 0.44],
                    ]
                })
                .collect();
            raw = Some(cells);
        }
        let mut raw = raw.unwrap_or_default();
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        for p in raw.iter().flatten() {
            min_x = min_x.min(p[0]);
            max_x = max_x.max(p[0]);
            min_y = min_y.min(p[1]);
            max_y = max_y.max(p[1]);
        }
        let scale = 3.0 / (max_x - min_x).max(max_y - min_y).max(1e-9);
        let center = [(min_x + max_x) * 0.5, (min_y + max_y) * 0.5];
        let mut tiles = Vec::with_capacity(count);
        for p in &mut raw {
            // Screen y points down; board local y points up.
            for q in p.iter_mut() {
                q[0] = (q[0] - center[0]) * scale;
                q[1] = -(q[1] - center[1]) * scale;
            }
            if signed_area(p) < 0.0 {
                p.reverse();
            }
            tiles.push(
                p.iter()
                    .map(|&[x, y]| to_world * V::new(x, y, 0.0))
                    .collect::<Vec<_>>(),
            );
        }
        while tiles.len() < count {
            let index = tiles.len() as f64;
            let x = (index % 10.0 - 4.5) * 0.6;
            let y = (index / 10.0).floor() * 0.6;
            tiles.push(
                [
                    [x - 0.25, y - 0.25],
                    [x + 0.25, y - 0.25],
                    [x + 0.25, y + 0.25],
                    [x - 0.25, y + 0.25],
                ]
                .into_iter()
                .map(|[x, y]| to_world * V::new(x, y, 0.0))
                .collect(),
            );
        }
        let mut centers: Vec<V> = tiles
            .iter()
            .map(|p| p.iter().copied().sum::<V>() / p.len() as f64)
            .collect();
        let mut normal = to_world * V::Z;
        let mut face_normals = vec![normal; count];
        let mut sticker_of_facelet: Vec<usize> = (0..count).collect();
        let mut has_3d = false;
        if let Some(geometry) = geometry
            && geometry.faces.len() == count
            && geometry.slots.len() == count
            && geometry.faces.iter().all(|p| p.len() >= 3)
        {
            let mut seen = vec![false; count];
            let valid = geometry
                .slots
                .iter()
                .all(|&slot| slot < count && !std::mem::replace(&mut seen[slot], true));
            if valid {
                let mut tiles3 = Vec::with_capacity(count);
                let mut centers3 = Vec::with_capacity(count);
                let mut normals3 = Vec::with_capacity(count);
                for poly in &geometry.faces {
                    let points: Vec<V> = poly.iter().map(|p| V::new(p[0], p[1], p[2])).collect();
                    let center = points.iter().copied().sum::<V>() / points.len() as f64;
                    let mut out = V::ZERO;
                    for (i, a) in points.iter().enumerate() {
                        let b = points[(i + 1) % points.len()];
                        out += (a - center).cross(b - center);
                    }
                    if out.length_squared() < 1e-12 {
                        out = center;
                    }
                    if out.dot(center) < 0.0 {
                        out = -out;
                    }
                    tiles3.push(points);
                    centers3.push(center);
                    normals3.push(out.normalize_or_zero());
                }
                tiles = tiles3;
                centers = centers3;
                face_normals = normals3;
                sticker_of_facelet = geometry.slots.clone();
                normal = V::Z;
                has_3d = true;
            }
        }
        let mut slot_to_facelet = vec![0usize; count];
        for (facelet, &slot) in sticker_of_facelet.iter().enumerate() {
            slot_to_facelet[slot] = facelet;
        }

        let mut moves = Vec::new();
        let mut moving = BTreeMap::new();
        let mut pivots = BTreeMap::new();
        let mut move_axis = BTreeMap::new();
        let mut move_angle = BTreeMap::new();
        let mut layers: BTreeMap<Vec<(usize, usize)>, String> = BTreeMap::new();
        for name in turns.keys() {
            let layer = resolve_layer(&turns, name, &mut Vec::new())?;
            let slots: Vec<usize> = layer
                .iter()
                .filter_map(|(&from, &to)| (from != to).then_some(from))
                .collect();
            let key: Vec<_> = layer.iter().map(|(&a, &b)| (a, b)).collect();
            layers.entry(key).or_insert_with(|| name.clone());
            let affected: Vec<usize> = if has_3d {
                let mut facelets: Vec<usize> = slots
                    .iter()
                    .filter_map(|&slot| slot_to_facelet.get(slot).copied())
                    .collect();
                facelets.sort_unstable();
                facelets.dedup();
                facelets
            } else {
                slots.clone()
            };
            let pivot = if has_3d || slots.is_empty() {
                V::ZERO
            } else {
                slots.iter().map(|&i| centers[i]).sum::<V>() / slots.len() as f64
            };
            let (axis, angle) = if has_3d {
                // The axial component of a sticker position is unchanged.
                // Including it in the dot product shortens every outer turn.
                let pairs = layer
                    .iter()
                    .filter(|(i, j)| i != j)
                    .map(|(&i, &j)| (centers[slot_to_facelet[i]], centers[slot_to_facelet[j]]));
                let cross = pairs.clone().map(|(a, b)| a.cross(b)).sum::<V>();
                if cross.length() > 1e-9 {
                    let axis = cross.normalize();
                    let dot = pairs
                        .map(|(a, b)| axis.cross(a).dot(axis.cross(b)))
                        .sum::<f64>();
                    (axis, cross.length().atan2(dot))
                } else if !affected.is_empty() {
                    // For a half turn the cross products cancel in pairs.
                    // Each pair's midpoint lies on the rotation axis.
                    let mut axis = pairs
                        .clone()
                        .map(|(a, b)| a + b)
                        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
                        .unwrap_or_default();
                    if axis.length_squared() < 1e-12 {
                        // A central slice can have only antipodal pairs.
                        let first = pairs.clone().next().unwrap().0;
                        axis = pairs
                            .map(|(a, _)| first.cross(a))
                            .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
                            .unwrap_or_default();
                    }
                    (axis.try_normalize().unwrap_or(normal), std::f64::consts::PI)
                } else {
                    (normal, 0.0)
                }
            } else {
                (normal, FRAC_PI_2)
            };
            moves.push(name.clone());
            moving.insert(name.clone(), affected);
            pivots.insert(name.clone(), pivot);
            move_axis.insert(name.clone(), axis);
            move_angle.insert(name.clone(), angle);
        }
        let mut inverse_names = BTreeMap::new();
        for name in &moves {
            let layer = resolve_layer(&turns, name, &mut Vec::new())?;
            let inverse: Vec<_> = layer.iter().map(|(&a, &b)| (b, a)).collect();
            let mut inverse = inverse;
            inverse.sort_unstable();
            if let Some(target) = layers.get(&inverse) {
                inverse_names.insert(name.clone(), target.clone());
            }
        }
        let scramble_moves = moves
            .iter()
            .filter(|name| {
                !name.ends_with('\'')
                    && inverse_names.contains_key(*name)
                    && !moving[name.as_str()].is_empty()
            })
            .cloned()
            .collect();
        let part_count = count.div_ceil(3).max(8);
        Ok(Self {
            mechanism,
            tiles,
            centers,
            face_normals,
            sticker_of_facelet,
            has_3d,
            normal,
            palette,
            colors,
            moves,
            inverse_names,
            moving,
            pivots,
            move_axis,
            move_angle,
            scramble_moves,
            part_count,
        })
    }

    pub fn stickers(&self) -> Vec<String> {
        self.mechanism.observe()
    }

    /// Underlying discrete mechanism (rules, current slot stickers, bundles).
    pub fn mechanism(&self) -> &Mechanism {
        &self.mechanism
    }

    pub fn color_index(&self, color: &str) -> usize {
        self.colors.get(color).copied().unwrap_or(0)
    }

    pub fn is_solved(&self) -> bool {
        self.mechanism.is_solved()
    }

    pub fn inverse_name(&self, name: &str) -> Option<&str> {
        self.inverse_names.get(name).map(String::as_str)
    }

    pub fn has_move(&self, name: &str) -> bool {
        self.moving.contains_key(name)
    }

    fn normalize(&self, name: &str) -> Option<String> {
        if self.has_move(name) {
            return Some(name.to_owned());
        }
        let base = name.strip_suffix('\'')?;
        if self.has_move(base) {
            return Some(
                self.inverse_names
                    .get(base)
                    .cloned()
                    .unwrap_or_else(|| base.to_owned()),
            );
        }
        self.inverse_names.get(name).cloned()
    }

    pub fn grips(&self) -> BTreeMap<String, cubex_core::assembly::Grip> {
        self.moves
            .iter()
            .enumerate()
            .map(|(index, name)| {
                (
                    name.clone(),
                    cubex_core::assembly::Grip {
                        axis: self.move_axis.get(name).copied().unwrap_or(self.normal),
                        pivot: V::ZERO,
                        bands: vec![(index as f64, index as f64 + 0.5)],
                        motion: GripMotion::Exact(
                            self.move_angle.get(name).copied().unwrap_or(FRAC_PI_2),
                        ),
                    },
                )
            })
            .collect()
    }

    pub fn action(&self, name: &str) -> ActionMotion {
        self.mechanism.named(name)
    }

    pub fn preview(
        &self,
        name: &str,
    ) -> std::result::Result<ActionMotion, cubex_core::mechanism::Block> {
        let name = self
            .normalize(name)
            .ok_or(cubex_core::mechanism::Block::UnknownTurn)?;
        let action = self.mechanism.named(&name);
        self.mechanism.preview(&action)?;
        Ok(action)
    }

    pub fn attempt(&self, name: &str) -> Option<Self> {
        let action = self.preview(name).ok()?;
        let mechanism = self.mechanism.attempt(&action)?;
        Some(Self {
            mechanism,
            ..self.clone()
        })
    }

    /// Pick a move that affects the sticker nearest to a drag point.
    pub fn drag_move(&self, point: V, positive: bool, half: bool) -> Option<String> {
        let index = self
            .centers
            .iter()
            .enumerate()
            .min_by(|a, b| {
                a.1.distance_squared(point)
                    .total_cmp(&b.1.distance_squared(point))
            })?
            .0;
        let wanted_sign = |name: &str| name.ends_with('\'') != positive;
        let affects = |name: &str| {
            self.moving
                .get(name)
                .is_some_and(|slots| slots.contains(&index))
        };
        if half
            && let Some(name) = self
                .moves
                .iter()
                .find(|name| affects(name) && wanted_sign(name) && name.contains('2'))
        {
            return Some(name.clone());
        }
        self.moves
            .iter()
            .find(|name| affects(name) && wanted_sign(name))
            .cloned()
    }
}
