//! Host-side TwistyLab v1 importer for turns, inverses, combinations and clash tracks.
//! Intentionally deserialize only the puzzle and its current physical state.
mod gallery;
mod puppet;
use base64::{
    Engine,
    engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD},
};
use cubex_core::mechanism::{Definition, Fill, Mechanism, Track, TurnRule};
use flate2::read::DeflateDecoder;
pub use gallery::{Geometry, Twistylab};
pub use puppet::{PuppetInfo, puppet, puppet_info};
use serde::Deserialize;
use std::{collections::BTreeMap, io::Read};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Layer = BTreeMap<usize, usize>;

#[derive(Deserialize)]
struct Share {
    d: Model,
    s: Option<Snapshot>,
}
#[derive(Deserialize)]
struct Snapshot {
    p: Vec<String>,
    g: Option<Vec<Vec<usize>>>,
}
#[derive(Deserialize)]
struct Model {
    state: Goal,
    turns: BTreeMap<String, Turn>,
    bandage: Option<Bandage>,
    clash: Option<Clash>,
}
#[derive(Deserialize)]
struct Goal {
    goal: Vec<String>,
}
#[derive(Deserialize)]
struct Bandage {
    groups: Vec<Vec<usize>>,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum Turn {
    Basic {
        cycles: Vec<Vec<usize>>,
        #[serde(default)]
        carries: Vec<usize>,
    },
    Invert {
        turn: String,
    },
    Combine {
        turns: Vec<String>,
    },
}

#[derive(Deserialize)]
struct Clash {
    rings: Vec<Vec<usize>>,
    fills: Vec<Occupancy>,
    turns: BTreeMap<String, Path>,
}
#[derive(Deserialize)]
struct Occupancy {
    at: Vec<usize>,
    colours: Vec<String>,
    cells: Vec<usize>,
}
#[derive(Deserialize)]
struct Path {
    ring: usize,
    steps: Vec<i32>,
}

/// Resolve one named move to the source -> destination map of its slots.
/// Invert reverses the map and Combine applies each referenced move in order.
/// Unlisted slots stay fixed.
pub(crate) fn resolve_layer(
    all: &BTreeMap<String, Turn>,
    name: &str,
    stack: &mut Vec<String>,
) -> Result<Layer> {
    if stack.iter().any(|entry| entry == name) {
        return Err("cyclic turn reference".into());
    }
    let turn = all.get(name).ok_or("unknown turn reference")?;
    stack.push(name.to_owned());
    let result = match turn {
        Turn::Basic { cycles, carries } => {
            let mut map = Layer::new();
            for cycle in cycles {
                if cycle.len() < 2 {
                    return Err("invalid cycle".into());
                }
                for (&from, &to) in cycle.iter().zip(cycle.iter().cycle().skip(1)) {
                    if map.insert(from, to).is_some() {
                        return Err("overlapping cycles".into());
                    }
                }
            }
            for &slot in carries {
                if map.insert(slot, slot).is_some() {
                    return Err("duplicate carried slot".into());
                }
            }
            Ok(map)
        }
        Turn::Invert { turn } => {
            let one = resolve_layer(all, turn, stack)?;
            Ok(one.into_iter().map(|(i, j)| (j, i)).collect())
        }
        Turn::Combine { turns } => {
            if turns.is_empty() {
                return Err("empty turn combination".into());
            }
            let mut composed = Layer::new();
            for (index, inner) in turns.iter().enumerate() {
                let next = resolve_layer(all, inner, stack)?;
                if index == 0 {
                    composed = next;
                    continue;
                }
                let mut result = Layer::new();
                for (&from, &middle) in &composed {
                    result.insert(from, next.get(&middle).copied().unwrap_or(middle));
                }
                for (&from, &to) in &next {
                    if !composed.contains_key(&from) {
                        result.insert(from, to);
                    }
                }
                composed = result;
            }
            Ok(composed)
        }
    };
    stack.pop();
    result
}

fn layer(name: &str, all: &BTreeMap<String, Turn>) -> Result<Layer> {
    resolve_layer(all, name, &mut Vec::new())
}

impl Model {
    fn build(self) -> Result<Mechanism> {
        let mut def = Definition {
            goal: self.state.goal,
            bandages: self.bandage.map(|b| b.groups).unwrap_or_default(),
            ..Definition::default()
        };
        for name in self.turns.keys() {
            def.turns.insert(
                name.clone(),
                TurnRule {
                    layer: layer(name, &self.turns)?,
                    track: None,
                },
            );
        }
        if let Some(clash) = self.clash {
            def.rings = clash.rings;
            for f in clash.fills {
                if f.at.len() != f.colours.len() {
                    return Err("invalid occupancy arity".into());
                }
                def.fills.push(Fill {
                    matches: f.at.into_iter().zip(f.colours).collect(),
                    cells: f.cells,
                });
            }
            for (name, path) in clash.turns {
                def.turns
                    .get_mut(&name)
                    .ok_or("unknown collision turn")?
                    .track = Some(Track {
                    ring: path.ring,
                    steps: path.steps,
                });
            }
        }
        Ok(def.build()?)
    }
}

/// Decode a share code or the JSON response of the shares API, entirely offline.
pub fn import(input: &str) -> Result<Mechanism> {
    let share: Share = decode(input)?;
    let puzzle = share.d.build()?;
    match share.s {
        Some(s) => Ok(puzzle.restore(s.p, s.g)?),
        None => Ok(puzzle),
    }
}

/// Decode only the puzzle rules and start from its solved goal.
pub fn import_solved(input: &str) -> Result<Mechanism> {
    let share: Share = decode(input)?;
    share.d.build()
}

pub fn decode_share<T: serde::de::DeserializeOwned>(input: &str) -> Result<T> {
    decode(input)
}

pub(crate) fn decode<T: serde::de::DeserializeOwned>(input: &str) -> Result<T> {
    const LIMIT: usize = 4 * 1024 * 1024;
    #[derive(Deserialize)]
    struct Envelope {
        code: String,
    }
    let input = input.trim();
    if input.len() > LIMIT {
        return Err("share too large".into());
    }
    let envelope: Envelope;
    let code = if input.starts_with('{') {
        envelope = serde_json::from_str(input)?;
        envelope.code.trim()
    } else {
        input
    };
    let bytes = if code.ends_with('=') {
        URL_SAFE
    } else {
        URL_SAFE_NO_PAD
    }
    .decode(code)?;
    let payload = bytes.strip_prefix(&[1]).ok_or("expected a v1 share")?;
    let mut decoded = Vec::new();
    DeflateDecoder::new(payload)
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut decoded)?;
    if decoded.len() > LIMIT {
        return Err("expanded share too large".into());
    }
    Ok(serde_json::from_slice(&decoded)?)
}
