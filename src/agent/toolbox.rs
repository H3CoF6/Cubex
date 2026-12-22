//! Shared execution layer for player-agent tools. The headless player and the
//! desktop MCP server both dispatch through this type so their behavior,
//! rendering and receipts cannot drift apart.
use super::Notebook;
use super::tools::{self, ToolKind};
use crate::Board;
use crate::observation::{Command, Frame, Table};
use crate::research::{ResearchLimits, ResearchSession};
use serde_json::{Map, Value, json};
use std::path::Path;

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
    research: Option<ResearchSession>,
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
            research: None,
        }
    }

    /// Enable research tools for this toolbox with an isolated workspace.
    pub fn enable_research(
        &mut self,
        run_dir: &Path,
        puzzle: &str,
        limits: ResearchLimits,
    ) -> Result<(), String> {
        let session = ResearchSession::new(
            run_dir,
            puzzle,
            self.table.reference_board().clone(),
            self.table.board().clone(),
            limits,
            self.table.initial_moves(),
        )?;
        self.research = Some(session);
        Ok(())
    }

    pub fn research(&self) -> Option<&ResearchSession> {
        self.research.as_ref()
    }

    pub fn research_mut(&mut self) -> Option<&mut ResearchSession> {
        self.research.as_mut()
    }

    pub fn has_research(&self) -> bool {
        self.research.is_some()
    }

    /// Share a cancellation flag with the research Lua runtime.
    pub fn set_cancel(&mut self, cancel: std::sync::Arc<std::sync::atomic::AtomicBool>) {
        if let Some(session) = &mut self.research {
            session.set_cancel(cancel);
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
        let research = self.research.is_some();
        let Some(spec) = tools::find_for(research, &op) else {
            return ToolResponse::error("unknown operation");
        };
        match spec.kind {
            ToolKind::Observe => self.observe(&op, action),
            ToolKind::Twist if op == "twist" => self.turns(action, false, true, |_| {}),
            ToolKind::Twist => ToolResponse::error("use individual twist actions in the player"),
            ToolKind::Note => match self.notes.apply(action) {
                Ok(receipt) => ToolResponse {
                    receipt,
                    frame: None,
                    view: None,
                    changed: false,
                },
                Err(error) => ToolResponse::error(error),
            },
            ToolKind::Research => match &mut self.research {
                Some(session) => session.apply(action, self.table.board()),
                None => ToolResponse::error("unknown operation"),
            },
        }
    }

    fn command(&mut self, action: &Map<String, Value>) -> Result<Frame, String> {
        let command = serde_json::from_value::<Command>(Value::Object(action.clone()))
            .map_err(|error| error.to_string())?;
        self.table.apply(command)
    }

    fn observe(&mut self, op: &str, action: &Map<String, Value>) -> ToolResponse {
        if op == "sheet" {
            if action.keys().any(|k| !matches!(k.as_str(), "op" | "mode")) {
                return ToolResponse::error("unknown sheet parameter");
            }
            let mode = match action.get("mode") {
                None => "both",
                Some(Value::String(mode)) if matches!(mode.as_str(), "text" | "image" | "both") => {
                    mode.as_str()
                }
                _ => return ToolResponse::error("expected mode text, image or both"),
            };
            return match self.table.sheet_data(mode != "text", mode != "image") {
                Err(error) => ToolResponse::error(error),
                Ok(frame) => ToolResponse {
                    receipt: frame.receipt.clone(),
                    view: Some(
                        json!({"op":"sheet","rows":frame.receipt["rows"],"solved":frame.receipt["solved"]}),
                    ),
                    frame: (mode != "text").then_some(frame),
                    changed: false,
                },
            };
        }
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

    pub(crate) fn turns(
        &mut self,
        action: &Map<String, Value>,
        batch: bool,
        default_image: bool,
        mut applied: impl FnMut(&Table),
    ) -> ToolResponse {
        let image = match action.get("image") {
            None => default_image,
            Some(Value::Bool(flag)) => *flag,
            _ => return ToolResponse::error("image must be boolean"),
        };
        let mut args = action.clone();
        args.remove("op");
        args.remove("image");
        let moves = if batch {
            match args.remove("moves") {
                Some(Value::Array(moves))
                    if args.is_empty() && (1..=tools::MAX_MOVES).contains(&moves.len()) =>
                {
                    moves
                }
                _ => return ToolResponse::error("expected moves array of 1–8 twists"),
            }
        } else {
            vec![Value::Object(args)]
        };
        let mut executed = 0;
        let mut applied_names: Vec<String> = Vec::new();
        let mut receipt = json!({});
        for movement in &moves {
            let result = serde_json::from_value::<Move>(movement.clone())
                .map_err(|e| e.to_string())
                .and_then(|m| self.table.twist(&m.axis, m.region, m.degrees, m.steps));
            receipt = match result {
                Ok(r) => r,
                Err(error) => json!({"error":error,"solved":self.is_solved()}),
            };
            if receipt["outcome"] != "applied" {
                if batch {
                    receipt["failed_at"] = json!(executed + 1);
                    receipt["failed_move"] = movement.clone();
                }
                break;
            }
            executed += 1;
            if let Some(name) = self.table.last_turn() {
                applied_names.push(name.to_owned());
            }
            applied(&self.table);
            if self.is_solved() {
                break;
            }
        }
        if batch {
            receipt.as_object_mut().unwrap().remove("degrees");
            receipt["executed"] = json!(executed);
            receipt["total"] = json!(moves.len());
            receipt["skipped"] =
                json!(moves.len() - executed - usize::from(receipt.get("failed_at").is_some()));
        }
        let export_error = self.research.as_mut().and_then(|session| {
            session
                .note_board_change(self.table.board(), &applied_names)
                .err()
        });
        if let Some(error) = export_error
            && let Some(fields) = receipt.as_object_mut()
        {
            fields.insert("export_error".into(), json!(error));
        }
        let mut response = ToolResponse {
            receipt,
            changed: executed > 0,
            frame: None,
            view: None,
        };
        if image {
            let (op, command) = if self.classic {
                ("sheet", Command::Sheet)
            } else {
                ("look", Command::Look)
            };
            match self.table.apply(command) {
                Ok(frame) => {
                    response.view = Some(view_for(op, &frame.receipt));
                    response.frame = Some(frame);
                }
                Err(error) => response.receipt["image_error"] = json!(error),
            }
        }
        response
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    axis: String,
    region: usize,
    degrees: Option<f64>,
    steps: Option<i32>,
}
