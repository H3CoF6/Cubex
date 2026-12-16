//! Host-side TwistyLab v1 importer for basic turns, their inverses and doubles.
//! Intentionally deserialize only the puzzle and its current physical state.
mod puppet;
use base64::{
    Engine,
    engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD},
};
use cubex_core::mechanism::{Definition, Fill, Mechanism, Track, TurnRule};
use flate2::read::DeflateDecoder;
pub use puppet::puppet;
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
        turns: [String; 2],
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

fn layer(turn: &Turn, all: &BTreeMap<String, Turn>) -> Result<Layer> {
    let basic = |name: &str| match all.get(name) {
        Some(t @ Turn::Basic { .. }) => layer(t, all),
        _ => Err("expected a reference to a basic turn".into()),
    };
    match turn {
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
        Turn::Invert { turn } => Ok(basic(turn)?.into_iter().map(|(i, j)| (j, i)).collect()),
        Turn::Combine { turns: [a, b] } if a == b => {
            let one = basic(a)?;
            Ok(one.iter().map(|(&i, j)| (i, one[j])).collect())
        }
        Turn::Combine { .. } => Err("only repeated basic turns are supported".into()),
    }
}

impl Model {
    fn build(self) -> Result<Mechanism> {
        let mut def = Definition {
            goal: self.state.goal,
            bandages: self.bandage.map(|b| b.groups).unwrap_or_default(),
            ..Definition::default()
        };
        for (name, turn) in &self.turns {
            def.turns.insert(
                name.clone(),
                TurnRule {
                    layer: layer(turn, &self.turns)?,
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

fn decode<T: serde::de::DeserializeOwned>(input: &str) -> Result<T> {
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
