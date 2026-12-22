use cubex_core::{
    Puzzle,
    assembly::{Assembly, Block, Grip, Motion},
    cube::{Cube, Turn},
    geometry::{Face, Solid},
    mechanism::Block as MechBlock,
};
use cubex_twistylab::Twistylab;
use flate2::read::GzDecoder;
use glam::DVec3 as V;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::{Arc, OnceLock};

pub const BUILTIN_CUBES: usize = 13;

const PCUBES_PALETTE: [[u8; 3]; 6] = [
    [200, 0, 0],
    [255, 128, 10],
    [0, 0, 200],
    [0, 150, 0],
    [255, 255, 0],
    [255, 255, 255],
];

#[derive(Clone)]
struct StrictTurn {
    axis: usize,
    min: f64,
    max: f64,
    names: Vec<(String, f64)>,
}

#[derive(Clone)]
pub struct Pcubes {
    pub assembly: Assembly,
    /// Original construction definition JSON used to build this puzzle.
    pub definition: String,
    controls: Arc<Controls>,
}

struct Controls {
    palette: Vec<[u8; 3]>,
    drag_moves: BTreeMap<(usize, usize, bool), String>,
    drag_steps: BTreeMap<(usize, usize, bool), String>,
    strict_axes: Vec<(V, V)>,
    strict_turns: Vec<StrictTurn>,
    moves: Vec<String>,
}

#[derive(Clone)]
pub enum Board {
    Classic(Cube),
    Puppet(Assembly),
    Wall(Assembly),
    Bagua(Assembly),
    Pcubes(Pcubes),
    Twistylab(Twistylab),
}

pub struct Surface {
    pub part: usize,
    pub sub: usize,
    pub solid: Solid,
    pub trigram_rotation: Option<usize>,
    /// Closed solids can skip back faces; flat TwistyLab tiles need dark backs
    /// so open cuts show the puzzle interior instead of the background.
    pub double_sided: bool,
}

#[derive(Clone, Debug)]
pub struct Path {
    pub name: String,
    pub moving: Vec<usize>,
    pub axis: V,
    pub pivot: V,
    pub angle: f64,
    pub contact: Option<Block>,
    pub stop: Option<(String, f64)>,
}

impl Path {
    pub fn limit(&self) -> f64 {
        match self.contact {
            Some(Block::Contact { angle, .. }) => angle,
            _ => self.angle,
        }
    }
}

#[derive(Deserialize)]
struct CatalogMeta {
    source: String,
    name: String,
    menu: String,
    inventor: String,
    keywords: String,
}

pub struct CatalogEntry {
    pub source: String,
    /// Original English puzzle name.
    pub name: String,
    /// Localized Chinese puzzle name.
    pub name_zh: String,
    /// Original English menu path.
    pub menu: String,
    /// Localized Chinese menu path.
    pub menu_zh: String,
    pub category: &'static str,
    pub search: String,
    pub definition: String,
}

/// All playable pCubes puzzles bundled with the desktop app.
pub fn catalog_entries() -> &'static [CatalogEntry] {
    static CATALOG: OnceLock<Vec<CatalogEntry>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let zh: BTreeMap<String, String> =
            serde_json::from_str(include_str!("../assets/pcubes_zh.json"))
                .expect("Chinese puzzle names");
        let bytes = include_bytes!("../assets/pcubes_catalog.json.gz");
        let mut text = String::new();
        GzDecoder::new(&bytes[..])
            .read_to_string(&mut text)
            .expect("decompress embedded puzzle catalog");
        let mut lines = text.lines();
        let metas: Vec<CatalogMeta> = serde_json::from_str(lines.next().expect("catalog metadata"))
            .expect("parse catalog metadata");
        let definitions: Vec<String> = lines.map(str::to_owned).collect();
        assert_eq!(metas.len(), definitions.len(), "catalog entry count");
        metas
            .into_iter()
            .zip(definitions)
            .map(|(meta, definition)| {
                let name_zh = zh.get(&meta.name).unwrap_or(&meta.name).clone();
                let menu_zh = meta
                    .menu
                    .split(" / ")
                    .map(|part| zh.get(part.trim()).map_or(part, String::as_str))
                    .collect::<Vec<_>>()
                    .join(" / ");
                let top = meta.menu.split(" / ").next().unwrap_or("").trim();
                let category = if top.eq_ignore_ascii_case("cubic") {
                    "cubic"
                } else if top.eq_ignore_ascii_case("other cubes") {
                    "other_cubes"
                } else {
                    "other_forms"
                };
                CatalogEntry {
                    search: format!(
                        "{} {} {} {} {} {} {}",
                        name_zh,
                        meta.name,
                        menu_zh,
                        meta.menu,
                        meta.source,
                        meta.inventor,
                        meta.keywords
                    )
                    .to_lowercase(),
                    source: meta.source,
                    name: meta.name,
                    name_zh,
                    menu: meta.menu,
                    menu_zh,
                    category,
                    definition,
                }
            })
            .collect()
    })
}

#[derive(Deserialize)]
pub struct TwistylabEntry {
    pub gallery: String,
    pub name: String,
    pub name_zh: String,
    pub shape: String,
    pub author: String,
    pub parts: usize,
    pub code: String,
    pub geometry: cubex_twistylab::Geometry,
}

/// TwistyLab gallery puzzles that are not present in the pCubes catalog.
pub fn twistylab_entries() -> &'static [TwistylabEntry] {
    static ENTRIES: OnceLock<Vec<TwistylabEntry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        serde_json::from_str(include_str!("../assets/twistylab.json"))
            .expect("parse embedded TwistyLab gallery")
    })
}

fn load_pcubes(json: &str) -> Pcubes {
    let (assembly, palette) =
        cubex_format::load_with_palette(json).expect("embedded pCubes definition");
    let palette = palette
        .iter()
        .map(|rgb| {
            assert!(rgb.len() == 6, "expected RRGGBB palette entry");
            let byte = |at: usize| u8::from_str_radix(&rgb[at..at + 2], 16).expect("hex color");
            [byte(0), byte(2), byte(4)]
        })
        .collect();
    let root: Value = serde_json::from_str(json).expect("embedded pCubes metadata");
    let mut drag_moves: BTreeMap<(usize, usize, bool), String> = BTreeMap::new();
    let mut drag_steps: BTreeMap<(usize, usize, bool), String> = BTreeMap::new();
    let mut strict_axes: Vec<(V, V)> = Vec::new();
    let mut strict_turns: Vec<StrictTurn> = Vec::new();
    let mut moves = Vec::new();
    let vec3 = |value: &Value| -> Option<V> {
        let a = value.as_array()?;
        if a.len() != 3 {
            return None;
        }
        Some(V::new(a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?))
    };
    if let Some(turns) = root.get("turns").and_then(Value::as_array) {
        for turn in turns {
            let Some(normal) = turn.get("axis").and_then(vec3) else {
                continue;
            };
            let normal = normal.normalize();
            let pivot = turn.get("pivot").and_then(vec3).unwrap_or(V::ZERO);
            let axis = strict_axes
                .iter()
                .position(|&(n, p)| n.distance(normal) < 1e-9 && p.distance(pivot) < 1e-9)
                .unwrap_or_else(|| {
                    strict_axes.push((normal, pivot));
                    strict_axes.len() - 1
                });
            let min = turn
                .get("min")
                .and_then(Value::as_f64)
                .unwrap_or(f64::NEG_INFINITY);
            let max = turn
                .get("max")
                .and_then(Value::as_f64)
                .unwrap_or(f64::INFINITY);
            let names: Vec<(String, f64)> = turn
                .get("degrees")
                .and_then(Value::as_object)
                .map(|map| {
                    map.iter()
                        .filter_map(|(name, angle)| Some((name.clone(), angle.as_f64()?)))
                        .collect()
                })
                .unwrap_or_default();
            moves.extend(names.iter().map(|(name, _)| name.clone()));
            if !names.is_empty() {
                strict_turns.push(StrictTurn {
                    axis,
                    min,
                    max,
                    names,
                });
            }
        }
    }
    if let Some(selections) = root.get("selections").and_then(Value::as_object) {
        for (name, selection) in selections {
            moves.push(name.clone());
            let Some(axis) = selection.get("axis").and_then(Value::as_u64) else {
                continue;
            };
            let exact = selection.get("degrees").and_then(Value::as_f64);
            let steps = selection.get("steps").and_then(Value::as_i64);
            let positive = match (exact, steps) {
                (Some(degrees), _) if degrees != 0. => degrees > 0.,
                (_, Some(steps)) if steps != 0 => steps > 0,
                _ => continue,
            };
            let Some(layers) = selection.get("layers").and_then(Value::as_array) else {
                continue;
            };
            for layer in layers.iter().filter_map(Value::as_u64) {
                let key = (axis as usize, layer as usize, positive);
                if steps.is_some() {
                    drag_steps.entry(key).or_insert_with(|| name.clone());
                } else {
                    drag_moves.insert(key, name.clone());
                }
            }
        }
    }
    Pcubes {
        assembly,
        definition: json.to_owned(),
        controls: Arc::new(Controls {
            palette,
            drag_moves,
            drag_steps,
            strict_axes,
            strict_turns,
            moves,
        }),
    }
}

impl Pcubes {
    fn strict_drag_name(
        &self,
        axis: usize,
        point: V,
        positive: bool,
        half: bool,
    ) -> Option<String> {
        let (normal, pivot) = *self.controls.strict_axes.get(axis)?;
        let distance = (point - pivot).dot(normal);
        let mut best: Option<(f64, &str)> = None;
        for turn in self.controls.strict_turns.iter().filter(|t| t.axis == axis) {
            if distance < turn.min - 1e-6 || distance > turn.max + 1e-6 {
                continue;
            }
            for (name, angle) in &turn.names {
                let angle = *angle;
                if angle == 0. || (angle > 0.) != positive {
                    continue;
                }
                let magnitude = angle.abs();
                let score = if half {
                    // Prefer a half turn when one exists for this layer.
                    (magnitude - 180.).abs()
                } else {
                    magnitude
                };
                if best.is_none_or(|(s, _)| score < s) {
                    best = Some((score, name));
                }
            }
        }
        let (_, name) = best?;
        Some(name.to_string())
    }
}

impl Board {
    pub fn load(index: usize) -> Self {
        if index >= BUILTIN_CUBES {
            let entries = catalog_entries();
            let offset = index - BUILTIN_CUBES;
            if let Some(entry) = entries.get(offset) {
                return Self::Pcubes(load_pcubes(&entry.definition));
            }
            let entry = twistylab_entries()
                .get(offset - entries.len())
                .expect("TwistyLab gallery puzzle index");
            return Self::Twistylab(
                Twistylab::load_with_geometry(&entry.code, Some(&entry.geometry))
                    .expect("embedded TwistyLab gallery puzzle"),
            );
        }
        match index {
            1 => Self::Puppet(
                cubex_twistylab::puppet(include_str!(
                    "../crates/cubex-twistylab/tests/puppet.code"
                ))
                .expect("embedded Puppet I")
                .solved(),
            ),
            2 => Self::Wall(
                cubex_format::load(include_str!("../assets/wallcube.json"))
                    .expect("embedded Wallcube"),
            ),
            3 => Self::Bagua(
                cubex_format::load(include_str!("../assets/bagua.json")).expect("embedded Bagua"),
            ),
            4 => Self::Pcubes(load_pcubes(include_str!("../assets/skewb.json"))),
            5 => Self::Pcubes(load_pcubes(include_str!("../assets/pyraminx.json"))),
            6 => Self::Pcubes(load_pcubes(include_str!("../assets/megaminx.json"))),
            7 => Self::Pcubes(load_pcubes(include_str!("../assets/mastermorphix.json"))),
            8 => Self::Pcubes(load_pcubes(include_str!("../assets/axis_cube.json"))),
            9 => Self::Pcubes(load_pcubes(include_str!("../assets/mirror_cube.json"))),
            10 => Self::Pcubes(load_pcubes(include_str!("../assets/ghost_cube.json"))),
            11 => Self::Pcubes(load_pcubes(include_str!("../assets/curvy_copter.json"))),
            12 => Self::Pcubes(load_pcubes(include_str!("../assets/helicopter_cube.json"))),
            _ => Self::Classic(Cube::default()),
        }
    }

    /// All named hand placements, independent of whether a turn would work.
    pub fn grips(&self) -> BTreeMap<String, Grip> {
        match self {
            Self::Classic(_) => {
                let mut grips = BTreeMap::new();
                for face in "RLUDFBMES".chars() {
                    for suffix in ["", "'", "2", "2'"] {
                        let name = format!("{face}{suffix}");
                        let turn = Turn::parse(&name).unwrap();
                        let d = f64::from(turn.layer);
                        grips.insert(
                            name,
                            Grip {
                                axis: V::AXES[turn.axis],
                                pivot: V::ZERO,
                                bands: vec![(d - 0.5, d + 0.5)],
                                motion: Motion::Exact(turn.angle()),
                            },
                        );
                    }
                }
                grips
            }
            Self::Puppet(a) | Self::Wall(a) | Self::Bagua(a) => a.grips(),
            Self::Pcubes(p) => p.assembly.grips(),
            Self::Twistylab(t) => t.grips(),
        }
    }

    pub fn palette(&self) -> Option<Vec<[u8; 3]>> {
        match self {
            Self::Classic(_) | Self::Puppet(_) => None,
            Self::Wall(_) | Self::Bagua(_) => Some(PCUBES_PALETTE.to_vec()),
            // Bandaged cube templates use the standard six sticker IDs without a palette.
            Self::Pcubes(p) if p.controls.palette.is_empty() => Some(PCUBES_PALETTE.to_vec()),
            Self::Pcubes(p) => Some(p.controls.palette.clone()),
            Self::Twistylab(t) => Some(t.palette.clone()),
        }
    }

    pub fn plan(&self, name: &str) -> Result<Path, Block> {
        let path = self.trace(name)?;
        match path.contact {
            Some(reason) => Err(reason),
            None => Ok(path),
        }
    }

    pub fn trace(&self, name: &str) -> Result<Path, Block> {
        match self {
            Self::Classic(c) => {
                let t = Turn::parse(name).ok_or(Block::UnknownTurn)?;
                let moving = c
                    .observe()
                    .iter()
                    .enumerate()
                    .filter_map(|(i, s)| t.includes(s.center()).then_some(i))
                    .collect();
                Ok(Path {
                    name: name.into(),
                    moving,
                    axis: V::AXES[t.axis],
                    pivot: V::ZERO,
                    angle: t.angle(),
                    contact: None,
                    stop: None,
                })
            }
            Self::Puppet(a)
            | Self::Wall(a)
            | Self::Bagua(a)
            | Self::Pcubes(Pcubes { assembly: a, .. }) => {
                let trace = a.trace(name)?;
                let plan = trace.plan;
                Ok(Path {
                    name: name.into(),
                    moving: plan.moving,
                    axis: plan.axis,
                    pivot: plan.pivot,
                    angle: plan.angle,
                    contact: trace.contact,
                    stop: trace.stop,
                })
            }
            Self::Twistylab(t) => {
                let action = t.preview(name).map_err(twistylab_block)?;
                let moving = t.moving.get(&action.name).cloned().unwrap_or_default();
                let pivot = t.pivots.get(&action.name).copied().unwrap_or(V::ZERO);
                Ok(Path {
                    name: action.name.clone(),
                    moving,
                    axis: t.move_axis.get(&action.name).copied().unwrap_or(t.normal),
                    pivot,
                    angle: t
                        .move_angle
                        .get(&action.name)
                        .copied()
                        .unwrap_or(90f64.to_radians()),
                    contact: None,
                    stop: None,
                })
            }
        }
    }

    pub fn key(&self, t: Turn, half: bool) -> Option<String> {
        let mut t = t;
        match self {
            Self::Classic(_) => Some(t.to_string()),
            Self::Puppet(_) => {
                if t.layer == 0 {
                    return None;
                }
                let wide = t.layer < 0;
                t.layer = 1;
                if half {
                    t.quarters *= 2;
                }
                let name = t.to_string();
                Some(if wide { name.to_lowercase() } else { name })
            }
            Self::Bagua(_) => Some(pcubes_name(
                t.axis,
                (t.layer + 1) as usize,
                3,
                t.quarters > 0,
            )),
            Self::Wall(_) => Some(wall_name(t.axis, 2.5 * t.layer as f64, t.quarters > 0)),
            Self::Pcubes(_) => None,
            Self::Twistylab(data) => {
                let mut base = t.to_string();
                if half {
                    base = if let Some(face) = base.strip_suffix('\'') {
                        format!("{face}2'")
                    } else {
                        format!("{base}2")
                    };
                }
                let mut candidates = vec![base.clone()];
                if t.layer < 0 {
                    // Opposite-face keys select wide moves on Puppet-style puzzles.
                    let wide = ["r", "u", "f"][t.axis];
                    let suffix = base.get(1..).unwrap_or_default();
                    candidates.push(format!("{wide}{suffix}"));
                }
                candidates.into_iter().find(|name| data.has_move(name))
            }
        }
    }

    pub fn frame(&self) -> glam::DQuat {
        match self {
            Self::Bagua(a) => a.frame_rotation(),
            Self::Pcubes(p) => p.assembly.frame_rotation(),
            _ => glam::DQuat::IDENTITY,
        }
    }

    /// World-space candidate rotation axes for drag picking.
    pub fn drag_axes(&self) -> Vec<(usize, V, V)> {
        match self {
            Self::Classic(_) | Self::Puppet(_) => {
                (0..3).map(|i| (i, V::AXES[i], V::ZERO)).collect()
            }
            Self::Wall(_) | Self::Bagua(_) => {
                let frame = self.frame();
                (0..3).map(|i| (i, frame * V::AXES[i], V::ZERO)).collect()
            }
            Self::Pcubes(p) => {
                let axes = p.assembly.layer_axes();
                if axes.is_empty() {
                    p.controls
                        .strict_axes
                        .iter()
                        .enumerate()
                        .map(|(i, &(normal, pivot))| (i, normal, pivot))
                        .collect()
                } else {
                    axes.into_iter()
                        .enumerate()
                        .map(|(i, a)| (i, a.normal, a.pivot))
                        .collect()
                }
            }
            Self::Twistylab(t) => {
                if t.has_3d {
                    t.moves
                        .iter()
                        .enumerate()
                        .map(|(i, name)| (i, t.move_axis[name], t.pivots[name]))
                        .collect()
                } else {
                    vec![(0, t.normal, V::ZERO)]
                }
            }
        }
    }

    pub fn drag_name(&self, axis: usize, point: V, positive: bool, half: bool) -> Option<String> {
        match self {
            Self::Classic(_) | Self::Puppet(_) => {
                let layer = point[axis];
                let layer = if matches!(self, Self::Puppet(_)) {
                    if layer < -0.5 {
                        return None;
                    }
                    if layer > 0.5 { 1 } else { -1 }
                } else {
                    layer.round().clamp(-1., 1.) as i8
                };
                self.key(
                    Turn {
                        axis,
                        layer,
                        quarters: if positive { 1 } else { -1 },
                    },
                    half,
                )
            }
            Self::Bagua(_) => {
                let layer = (self.frame().inverse() * point)[axis];
                let index = [-0.225, 0.225].partition_point(|&cut| layer > cut);
                Some(pcubes_name(axis, index, 3, positive))
            }
            Self::Wall(_) => {
                let layer = (self.frame().inverse() * point)[axis];
                Some(wall_name(axis, layer * 6., positive))
            }
            Self::Pcubes(p) => {
                let axes = p.assembly.layer_axes();
                if axes.is_empty() {
                    return p.strict_drag_name(axis, point, positive, half);
                }
                let a = axes.get(axis)?;
                let distance = (point - a.pivot).dot(a.normal);
                let layer = a.distances.partition_point(|&cut| distance > cut);
                let key = (axis, layer, positive);
                let map = if half {
                    &p.controls.drag_steps
                } else {
                    &p.controls.drag_moves
                };
                map.get(&key)
                    .or_else(|| p.controls.drag_steps.get(&key))
                    .or_else(|| p.controls.drag_moves.get(&key))
                    .cloned()
            }
            Self::Twistylab(t) if t.has_3d => {
                let name = t.moves.get(axis)?;
                Some(if positive {
                    name.clone()
                } else {
                    t.inverse_name(name)?.to_owned()
                })
            }
            Self::Twistylab(t) => t.drag_move(point, positive, half),
        }
    }

    pub fn part_count(&self) -> usize {
        match self {
            Self::Classic(c) => c.observe().len(),
            Self::Puppet(a) | Self::Wall(a) | Self::Bagua(a) => a.part_count(),
            Self::Pcubes(p) => p.assembly.part_count(),
            Self::Twistylab(t) => t.part_count,
        }
    }

    pub fn scramble_axis(&self, name: &str) -> Option<usize> {
        if let Self::Pcubes(p) = self
            && !p.controls.strict_turns.is_empty()
        {
            return p
                .controls
                .strict_turns
                .iter()
                .find(|t| t.names.iter().any(|(n, _)| n == name))
                .map(|t| t.axis);
        }
        if let Some(rest) = name.strip_prefix('A') {
            return rest.split_once('L')?.0.parse().ok();
        }
        Turn::parse(&name.to_ascii_uppercase()).map(|turn| turn.axis)
    }

    pub fn scramble_options(&self) -> Vec<String> {
        let mut names = match self {
            Self::Classic(_) => ["R", "U", "F", "L", "D", "B"].map(String::from).to_vec(),
            Self::Puppet(_) => [
                "R", "U", "F", "r", "u", "f", "R2", "U2", "F2", "r2", "u2", "f2",
            ]
            .map(String::from)
            .to_vec(),
            Self::Wall(_) | Self::Bagua(_) => {
                let count = if matches!(self, Self::Wall(_)) { 6 } else { 3 };
                (0..3)
                    .flat_map(|a| (0..count).map(move |l| format!("A{a}L{l}")))
                    .collect()
            }
            Self::Pcubes(p) => return p.controls.moves.clone(),
            Self::Twistylab(t) => return t.scramble_moves.clone(),
        };
        names.extend_from_within(..);
        let mid = names.len() / 2;
        for name in &mut names[mid..] {
            name.push('\'');
        }
        names
    }
}

fn wall_name(axis: usize, offset: f64, positive: bool) -> String {
    let layer = (offset + 3.).floor().clamp(0., 5.) as usize;
    pcubes_name(axis, layer, 6, positive)
}

// pCubes uses X, -Z, Y. Reverse both layer order and direction along Z.
fn pcubes_name(axis: usize, layer: usize, count: usize, positive: bool) -> String {
    let layer = if axis == 2 { count - 1 - layer } else { layer };
    let suffix = if positive ^ (axis == 2) { "'" } else { "" };
    format!("A{}L{layer}{suffix}", [0, 2, 1][axis])
}

impl Puzzle for Board {
    type Observation = Vec<Surface>;
    type Action = String;
    fn observe(&self) -> Vec<Surface> {
        match self {
            Self::Classic(c) => c
                .observe()
                .into_iter()
                .enumerate()
                .map(|(part, solid)| Surface {
                    part,
                    sub: 0,
                    trigram_rotation: None,
                    double_sided: false,
                    solid,
                })
                .collect(),
            Self::Puppet(a) | Self::Wall(a) | Self::Bagua(a) => a
                .surfaces()
                .map(|(part, sub, solid)| Surface {
                    part,
                    sub,
                    solid,
                    double_sided: false,
                    trigram_rotation: if matches!(self, Self::Bagua(_)) {
                        match part {
                            22 | 70 => Some(3),
                            56 => Some(7),
                            75 | 123 => Some(1),
                            89 => Some(5),
                            _ => None,
                        }
                    } else {
                        None
                    },
                })
                .collect(),
            Self::Pcubes(p) => p
                .assembly
                .surfaces()
                .map(|(part, sub, solid)| Surface {
                    part,
                    sub,
                    solid,
                    trigram_rotation: None,
                    double_sided: false,
                })
                .collect(),
            Self::Twistylab(t) => {
                let stickers = t.stickers();
                t.tiles
                    .iter()
                    .enumerate()
                    .map(|(part, vertices)| {
                        let slot = t.sticker_of_facelet.get(part).copied().unwrap_or(part);
                        let normal = t.face_normals.get(part).copied().unwrap_or(t.normal);
                        Surface {
                            part,
                            sub: 0,
                            solid: Solid(
                                vec![Face {
                                    vertices: vertices.clone(),
                                    normal,
                                    hidden_edges: vec![],
                                    sticker: Some(t.color_index(
                                        stickers.get(slot).map_or("", String::as_str),
                                    )),
                                }],
                                // Curved cuts can produce concave stickers.
                                vertices.iter().enumerate().any(|(i, &a)| {
                                    let b = vertices[(i + 1) % vertices.len()];
                                    let c = vertices[(i + 2) % vertices.len()];
                                    (b - a).cross(c - b).dot(normal) < -1e-8
                                }),
                            ),
                            trigram_rotation: None,
                            double_sided: true,
                        }
                    })
                    .collect()
            }
        }
    }
    fn is_solved(&self) -> bool {
        match self {
            Self::Classic(c) => c.is_solved(),
            Self::Puppet(a) | Self::Wall(a) | Self::Bagua(a) => a.is_solved(),
            Self::Pcubes(p) => p.assembly.is_solved(),
            Self::Twistylab(t) => t.is_solved(),
        }
    }
    fn attempt(&self, name: &String) -> Option<Self> {
        match self {
            Self::Classic(c) => c.attempt(&Turn::parse(name)?).map(Self::Classic),
            Self::Puppet(a) => a.attempt(name).map(Self::Puppet),
            Self::Bagua(a) => a.attempt(name).map(Self::Bagua),
            Self::Wall(a) => a.attempt(name).map(Self::Wall),
            Self::Pcubes(p) => Some(Self::Pcubes(Pcubes {
                assembly: p.assembly.attempt(name)?,
                definition: p.definition.clone(),
                controls: p.controls.clone(),
            })),
            Self::Twistylab(t) => t.attempt(name).map(Self::Twistylab),
        }
    }
}

fn twistylab_block(block: MechBlock) -> Block {
    match block {
        MechBlock::UnknownTurn => Block::UnknownTurn,
        MechBlock::InvalidPath => Block::NoStop,
        MechBlock::Bandage => Block::Straddles { part: 0 },
        MechBlock::Collision { .. } => Block::Contact {
            moving: 0,
            fixed: 0,
            angle: 0.,
        },
    }
}
