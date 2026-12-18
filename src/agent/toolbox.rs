//! Shared execution layer for player-agent tools. The headless player and the
//! desktop MCP server both dispatch through this type so their behavior,
//! rendering and receipts cannot drift apart.
use super::Notebook;
use super::tools::{self, ToolKind};
use crate::Board;
use crate::observation::{Command, Frame, Table};
use serde_json::{Map, Value, json};

pub struct ToolResponse {
    /// Receipt returned to the caller (for classic `twist`, the twist receipt).
    pub receipt: Value,
    /// Final image produced by an observation or twist, when any.
    pub frame: Option<Frame>,
    /// Metadata for the final view/image (for classic `twist`, the sheet view).
    pub view: Option<Value>,
    /// True when the cube position changed.
    pub changed: bool,
}

impl ToolResponse {
    fn error(error: impl Into<String>) -> Self {
        Self {
            receipt: json!({"error": error.into()}),
            frame: None,
            view: None,
            changed: false,
        }
    }

    pub fn has_error(&self) -> bool {
        self.receipt.get("error").is_some()
    }
}

pub struct Toolbox {
    table: Table,
    notes: Notebook,
    puzzle: String,
    classic: bool,
}

fn view_for(op: &str, receipt: &Value) -> Value {
    let mut view = Map::new();
    view.insert("op".into(), Value::String(op.to_owned()));
    if let Value::Object(fields) = receipt {
        for (key, value) in fields {
            view.insert(key.clone(), value.clone());
        }
    }
    Value::Object(view)
}

impl Toolbox {
    pub fn new(table: Table, notes: Notebook, puzzle: &str) -> Self {
        Self {
            table,
            notes,
            puzzle: puzzle.to_owned(),
            classic: puzzle == "3x3",
        }
    }

    pub fn table(&self) -> &Table {
        &self.table
    }

    pub fn board(&self) -> &Board {
        self.table.board()
    }

    pub fn puzzle(&self) -> &str {
        &self.puzzle
    }

    pub fn is_solved(&self) -> bool {
        self.table.is_solved()
    }

    pub fn notes_index(&self, offset: usize) -> Result<Value, String> {
        self.notes.index(offset)
    }

    pub fn sync_board(&mut self, board: Board) {
        self.table.sync_board(board);
    }

    pub fn replace_table(&mut self, table: Table) {
        self.table = table;
    }

    pub fn set_context(&mut self, puzzle: &str) {
        self.puzzle = puzzle.to_owned();
        self.classic = puzzle == "3x3";
        self.notes.set_context(puzzle, "mcp-live");
    }

    pub fn apply(&mut self, action: &Map<String, Value>) -> ToolResponse {
        let op = action
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let Some(spec) = tools::find(&op) else {
            return ToolResponse::error("unknown operation");
        };
        match spec.kind {
            ToolKind::Observe => self.observe(&op, action),
            ToolKind::Twist => self.twist(action),
            ToolKind::Note => match self.notes.apply(action) {
                Ok(receipt) => ToolResponse {
                    receipt,
                    frame: None,
                    view: None,
                    changed: false,
                },
                Err(error) => ToolResponse::error(error),
            },
        }
    }

    fn command(&mut self, action: &Map<String, Value>) -> Result<Frame, String> {
        let command = serde_json::from_value::<Command>(Value::Object(action.clone()))
            .map_err(|error| error.to_string())?;
        self.table.apply(command)
    }

    fn observe(&mut self, op: &str, action: &Map<String, Value>) -> ToolResponse {
        match self.command(action) {
            Ok(frame) => ToolResponse {
                view: Some(view_for(op, &frame.receipt)),
                receipt: frame.receipt.clone(),
                frame: Some(frame),
                changed: false,
            },
            Err(error) => ToolResponse::error(error),
        }
    }

    fn twist(&mut self, action: &Map<String, Value>) -> ToolResponse {
        let frame = match self.command(action) {
            Ok(frame) => frame,
            Err(error) => return ToolResponse::error(error),
        };
        let receipt = frame.receipt.clone();
        let changed = receipt.get("outcome").and_then(Value::as_str) == Some("applied");
        // Classic 3x3 always refreshes the fixed six-face sheet after a twist.
        if self.classic && receipt.get("error").is_none() {
            let mut sheet = Map::new();
            sheet.insert("op".into(), json!("sheet"));
            if let Ok(sheet_frame) = self.command(&sheet) {
                return ToolResponse {
                    view: Some(view_for("sheet", &sheet_frame.receipt)),
                    receipt,
                    frame: Some(sheet_frame),
                    changed,
                };
            }
        }
        ToolResponse {
            view: Some(view_for("twist", &receipt)),
            receipt,
            frame: Some(frame),
            changed,
        }
    }
}
