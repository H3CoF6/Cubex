//! Headless play. Only the host owns the session and its authoritative state.
pub mod assembly;
pub mod cube;
pub mod geometry;
pub mod mechanism;
mod sweep;

/// An attempt either produces the next state or leaves the current one intact.
/// Actions describe physical paths when different paths have the same endpoint.
pub trait Puzzle: Sized {
    type Action;
    type Observation;

    /// Only information available to the player, never an import or solver record.
    fn observe(&self) -> Self::Observation;
    fn is_solved(&self) -> bool;
    fn attempt(&self, action: &Self::Action) -> Option<Self>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Outcome {
    Applied,
    Blocked,
}

/// The index in the session's event stream gives the order, including failed tries.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Event<A> {
    pub action: A,
    pub outcome: Outcome,
    pub solved: bool,
}

#[derive(Clone)]
pub struct Session<P: Puzzle> {
    puzzle: P,
    events: Vec<Event<P::Action>>,
}

impl<P: Puzzle> Session<P> {
    pub fn new(puzzle: P) -> Self {
        Self {
            puzzle,
            events: Vec::new(),
        }
    }

    pub fn observe(&self) -> P::Observation {
        self.puzzle.observe()
    }

    pub fn is_solved(&self) -> bool {
        self.puzzle.is_solved()
    }

    pub fn puzzle(&self) -> &P {
        &self.puzzle
    }

    pub fn events(&self) -> &[Event<P::Action>] {
        &self.events
    }

    /// Commit a scramble step only if it is legal and leaves the puzzle unsolved.
    pub fn try_scramble_step(&mut self, action: &P::Action) -> bool
    where
        P::Action: Clone,
    {
        let Some(next) = self.puzzle.attempt(action) else {
            return false;
        };
        if next.is_solved() {
            return false;
        }
        self.puzzle = next;
        self.events.push(Event {
            action: action.clone(),
            outcome: Outcome::Applied,
            solved: false,
        });
        true
    }

    pub fn play(&mut self, action: P::Action) -> &Event<P::Action> {
        let outcome = match self.puzzle.attempt(&action) {
            Some(next) => {
                self.puzzle = next;
                Outcome::Applied
            }
            None => Outcome::Blocked,
        };
        let event = Event {
            action,
            outcome,
            solved: self.is_solved(),
        };
        self.events.push(event);
        self.events.last().unwrap()
    }
}
