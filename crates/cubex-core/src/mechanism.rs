//! Discrete puzzles. Slots describe layer membership. Occupancy on a track
//! describes clearance and can extend far outside the moving layer.
use crate::{Event, Puzzle, Session};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Default)]
pub struct Definition {
    pub goal: Vec<String>,
    pub bandages: Vec<Vec<usize>>,
    pub turns: BTreeMap<String, TurnRule>,
    pub rings: Vec<Vec<usize>>,
    pub fills: Vec<Fill>,
}

pub struct Fill {
    pub matches: Vec<(usize, String)>,
    pub cells: Vec<usize>,
}

pub struct TurnRule {
    /// Source -> destination, including fixed points carried by this layer.
    pub layer: BTreeMap<usize, usize>,
    pub track: Option<Track>,
}

pub struct Track {
    pub ring: usize,
    /// Alternative signed paths to the same endpoint, in preference order.
    pub steps: Vec<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Motion {
    pub name: String,
    /// None for a turn without a track. A recorded turn never auto-reroutes.
    pub steps: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    UnknownTurn,
    InvalidPath,
    Bandage,
    Collision { step: usize },
}

#[derive(Clone)]
pub struct Mechanism {
    def: Arc<Definition>,
    stickers: Vec<String>,
    groups: Vec<Vec<usize>>,
}

fn valid_groups(groups: &[Vec<usize>], size: usize) -> bool {
    let mut seen = BTreeSet::new();
    groups
        .iter()
        .all(|g| !g.is_empty() && g.iter().all(|&i| i < size && seen.insert(i)))
}

impl Definition {
    pub fn build(self) -> Result<Mechanism, &'static str> {
        let n = self.goal.len();
        if n == 0 || self.turns.is_empty() || !valid_groups(&self.bandages, n) {
            return Err("invalid goal, turns or bandage groups");
        }
        for ring in &self.rings {
            if ring.is_empty()
                || ring.len() > i32::MAX as usize
                || ring.iter().collect::<BTreeSet<_>>().len() != ring.len()
            {
                return Err("invalid collision ring");
            }
        }
        for turn in self.turns.values() {
            let layer = &turn.layer;
            if layer.is_empty()
                || layer.keys().any(|&i| i >= n)
                || !layer
                    .values()
                    .copied()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .eq(layer.keys().copied())
            {
                return Err("layer must be a permutation of valid slots");
            }
            if let Some(t) = &turn.track {
                let len = self.rings.get(t.ring).ok_or("unknown ring")?.len() as i32;
                let first = *t.steps.first().ok_or("empty paths")?;
                if t.steps.iter().any(|&s| {
                    s == 0
                        || s.unsigned_abs() > len as u32
                        || s.rem_euclid(len) != first.rem_euclid(len)
                }) {
                    return Err("invalid turn paths");
                }
            }
        }
        for fill in &self.fills {
            if fill.matches.is_empty() || fill.matches.iter().any(|&(i, _)| i >= n) {
                return Err("invalid occupancy condition");
            }
            // One occupancy record must always move as a unit.
            for turn in self.turns.values() {
                let moving = turn.layer.contains_key(&fill.matches[0].0);
                if fill
                    .matches
                    .iter()
                    .any(|(i, _)| turn.layer.contains_key(i) != moving)
                {
                    return Err("occupancy spans multiple layers");
                }
            }
        }
        Ok(Mechanism {
            stickers: self.goal.clone(),
            groups: self.bandages.clone(),
            def: Arc::new(self),
        })
    }
}

impl Mechanism {
    /// Parsed rules for host export.
    pub fn definition_rules(&self) -> &Definition {
        &self.def
    }

    /// Current sticker at each slot.
    pub fn slot_stickers(&self) -> &[String] {
        &self.stickers
    }

    /// Current glued slot groups.
    pub fn groups(&self) -> &[Vec<usize>] {
        &self.groups
    }

    /// Solved sticker goal.
    pub fn goal(&self) -> &[String] {
        &self.def.goal
    }

    pub fn solved(&self) -> Self {
        Self {
            def: self.def.clone(),
            stickers: self.def.goal.clone(),
            groups: self.def.bandages.clone(),
        }
    }

    /// Restore a host snapshot. The sticker inventory and glued units must survive.
    pub fn restore(
        mut self,
        stickers: Vec<String>,
        groups: Option<Vec<Vec<usize>>>,
    ) -> Result<Self, &'static str> {
        let inventory = |items: &[String]| {
            let mut sorted = items.to_vec();
            sorted.sort_unstable();
            sorted
        };
        if inventory(&stickers) != inventory(&self.def.goal) {
            return Err("sticker inventory differs from goal");
        }
        let groups = match groups {
            Some(g) => g,
            None if self.def.bandages.is_empty() => vec![],
            None => return Err("missing bandage positions"),
        };
        let glued = |gs: &[Vec<usize>], colours: &[String]| {
            let mut units = gs
                .iter()
                .map(|g| inventory(&g.iter().map(|&i| colours[i].clone()).collect::<Vec<_>>()))
                .collect::<Vec<_>>();
            units.sort_unstable();
            units
        };
        if !valid_groups(&groups, stickers.len())
            || glued(&groups, &stickers) != glued(&self.def.bandages, &self.def.goal)
        {
            return Err("invalid bandage positions");
        }
        self.stickers = stickers;
        self.groups = groups;
        Ok(self)
    }

    /// Host convenience for notation with ambiguous paths. Keep the first
    /// requested path if all fail, so the attempt still appears in the log.
    pub fn named(&self, name: &str) -> Motion {
        let mut action = Motion {
            name: name.into(),
            steps: None,
        };
        if let Some(track) = self.def.turns.get(name).and_then(|t| t.track.as_ref()) {
            if track.steps.len() > 1 {
                for &steps in &track.steps {
                    action.steps = Some(steps);
                    if self.preview(&action).is_ok() {
                        return action;
                    }
                }
            }
            action.steps = Some(track.steps[0]);
        }
        action
    }

    pub fn preview(&self, action: &Motion) -> Result<(), Block> {
        let turn = self.def.turns.get(&action.name).ok_or(Block::UnknownTurn)?;
        let moves = |slot: &usize| turn.layer.contains_key(slot);
        for group in &self.groups {
            if group.iter().any(|i| moves(i) != moves(&group[0])) {
                return Err(Block::Bandage);
            }
        }
        match (&turn.track, action.steps) {
            (None, None) => Ok(()),
            (Some(track), Some(s)) if track.steps.contains(&s) => {
                let ring = &self.def.rings[track.ring];
                let mut moving = BTreeSet::new();
                let mut fixed = BTreeSet::new();
                for f in &self.def.fills {
                    if f.matches.iter().all(|(i, c)| self.stickers[*i] == *c) {
                        let cells = if moves(&f.matches[0].0) {
                            &mut moving
                        } else {
                            &mut fixed
                        };
                        cells.extend(f.cells.iter().copied());
                    }
                }
                let starts: Vec<_> = ring
                    .iter()
                    .enumerate()
                    .filter_map(|(i, c)| moving.contains(c).then_some(i))
                    .collect();
                for step in 1..=s.unsigned_abs() as usize {
                    let offset = if s > 0 { step } else { ring.len() - step };
                    if starts
                        .iter()
                        .any(|i| fixed.contains(&ring[(i + offset) % ring.len()]))
                    {
                        return Err(Block::Collision { step });
                    }
                }
                Ok(())
            }
            _ => Err(Block::InvalidPath),
        }
    }
}

impl Puzzle for Mechanism {
    type Action = Motion;
    type Observation = Vec<String>;
    fn observe(&self) -> Self::Observation {
        self.stickers.clone()
    }
    fn is_solved(&self) -> bool {
        self.stickers == self.def.goal
    }

    fn attempt(&self, action: &Motion) -> Option<Self> {
        self.preview(action).ok()?;
        let layer = &self.def.turns[&action.name].layer;
        let mut next = self.clone();
        for (&from, &to) in layer {
            next.stickers[to].clone_from(&self.stickers[from]);
        }
        for i in next.groups.iter_mut().flatten() {
            if let Some(&to) = layer.get(i) {
                *i = to;
            }
        }
        Some(next)
    }
}

impl Session<Mechanism> {
    pub fn play_named(&mut self, name: &str) -> &Event<Motion> {
        self.play(self.puzzle.named(name))
    }
}
