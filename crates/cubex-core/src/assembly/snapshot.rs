//! Host-owned checkpoints. The caller supplies a stable, versioned definition ID.
use super::{Assembly, DQuat, Pose, V};
use crate::{Event, Session};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
struct Transform {
    rotation: [f64; 4],
    offset: [f64; 3],
}

impl From<Pose> for Transform {
    fn from(p: Pose) -> Self {
        Self {
            rotation: p.rotation.to_array(),
            offset: p.offset.to_array(),
        }
    }
}

impl Transform {
    fn pose(&self) -> Result<Pose, &'static str> {
        let q = DQuat::from_array(self.rotation);
        let offset = V::from_array(self.offset);
        if !q.is_normalized() || !offset.is_finite() {
            return Err("invalid rigid transform");
        }
        Ok(Pose {
            rotation: q.normalize(),
            offset,
        })
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Snapshot {
    version: u32,
    definition: String,
    parts: Vec<Transform>,
    frame: Transform,
    phases: Vec<Vec<f64>>,
    #[serde(default)]
    winding: Vec<Vec<f64>>,
}

impl Assembly {
    pub fn snapshot(&self, definition: &str) -> Snapshot {
        Snapshot {
            version: 1,
            definition: definition.into(),
            parts: self.poses.iter().copied().map(Into::into).collect(),
            frame: self.frame.into(),
            phases: self.phases.clone(),
            winding: self.winding.clone(),
        }
    }

    /// Restore trusted host data after checking shape and numerical invariants.
    /// This does not prove reachability from the home position.
    pub fn restore(&self, definition: &str, s: &Snapshot) -> Result<Self, &'static str> {
        if s.version != 1 || definition.is_empty() || s.definition != definition {
            return Err("snapshot version or definition mismatch");
        }
        if s.parts.len() != self.parts.len() || s.phases.len() != self.phases.len() {
            return Err("snapshot dimensions mismatch");
        }
        let frame = s.frame.pose()?;
        let winding = if s.winding.is_empty() {
            self.winding.iter().map(|row| vec![0.; row.len()]).collect()
        } else {
            if s.winding.len() != self.winding.len()
                || s.winding
                    .iter()
                    .zip(&self.winding)
                    .any(|(a, b)| a.len() != b.len() || a.iter().any(|x| !x.is_finite()))
            {
                return Err("invalid layer winding");
            }
            if let Some(rules) = &self.rules {
                for (axis, values) in rules.axes.iter().zip(&s.winding) {
                    for (i, &w) in values.iter().enumerate() {
                        if let Some(Some((lo, hi))) = axis.limits.get(i) {
                            if w < *lo - 1e-7 || w > *hi + 1e-7 {
                                return Err("layer winding outside limits");
                            }
                        }
                    }
                }
            }
            s.winding.clone()
        };
        if let Some(rules) = &self.rules {
            if !rules
                .axes
                .iter()
                .zip(&s.phases)
                .all(|(axis, p)| axis.accepts_phases(p))
            {
                return Err("invalid layer phase");
            }
        } else if frame.rotation != DQuat::IDENTITY || frame.offset != V::ZERO {
            return Err("unexpected moving frame");
        }
        let poses = s
            .parts
            .iter()
            .map(Transform::pose)
            .collect::<Result<_, _>>()?;
        Ok(Self {
            poses,
            frame,
            phases: s.phases.clone(),
            winding,
            ..self.clone()
        })
    }
}

#[derive(Serialize, Deserialize)]
pub struct Replay {
    initial: Snapshot,
    events: Vec<Event<String>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReplayError {
    Initial(&'static str),
    Diverged {
        index: usize,
        expected: Event<String>,
        actual: Event<String>,
    },
}

impl Replay {
    /// Events include blocked attempts and preserve the signed move spelling.
    pub fn new(initial: Snapshot, events: &[Event<String>]) -> Self {
        Self {
            initial,
            events: events.to_vec(),
        }
    }

    pub fn verify(
        &self,
        definition: &str,
        model: &Assembly,
    ) -> Result<Session<Assembly>, ReplayError> {
        let mut session = Session::new(
            model
                .restore(definition, &self.initial)
                .map_err(ReplayError::Initial)?,
        );
        for (index, expected) in self.events.iter().enumerate() {
            let actual = session.play(expected.action.clone());
            if actual != expected {
                return Err(ReplayError::Diverged {
                    index,
                    expected: expected.clone(),
                    actual: actual.clone(),
                });
            }
        }
        Ok(session)
    }
}
