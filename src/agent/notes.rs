//! Persistent, scoped player notes. The model only sees the current notebook.
use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};
use std::path::Path;

const SCOPES: [&str; 3] = ["global", "puzzle", "game"];
const LIMITS: [(&str, usize); 3] = [("title", 60), ("summary", 120), ("content", 2400)];

#[derive(Clone)]
struct Note {
    id: i64,
    scope: String,
    title: String,
    summary: String,
    content: String,
    pinned: bool,
    updated_at: String,
}

impl Note {
    fn value(&self, include_content: bool) -> Value {
        let mut map = Map::new();
        map.insert("id".into(), json!(self.id));
        map.insert(
            "scope".into(),
            json!(self.scope.split('/').next().unwrap_or(&self.scope)),
        );
        map.insert("title".into(), json!(self.title));
        map.insert("summary".into(), json!(self.summary));
        if include_content {
            map.insert("content".into(), json!(self.content));
        }
        map.insert("pinned".into(), json!(self.pinned));
        map.insert("updated_at".into(), json!(self.updated_at));
        Value::Object(map)
    }
}

pub struct Notebook {
    db: Connection,
    scopes: [String; 3],
}

impl Notebook {
    pub fn open(path: &Path, puzzle: &str, game: &str) -> Result<Self, String> {
        let db = Connection::open(path).map_err(|e| e.to_string())?;
        let _ = db.busy_timeout(std::time::Duration::from_secs(5));
        Self::new(db, puzzle, game)
    }

    pub fn new(db: Connection, puzzle: &str, game: &str) -> Result<Self, String> {
        let _ = db.busy_timeout(std::time::Duration::from_secs(5));
        db.execute(
            "CREATE TABLE IF NOT EXISTS notes (
                id INTEGER PRIMARY KEY AUTOINCREMENT, scope TEXT NOT NULL,
                title TEXT NOT NULL, summary TEXT NOT NULL, content TEXT NOT NULL,
                pinned INTEGER NOT NULL, updated_at TEXT DEFAULT CURRENT_TIMESTAMP)",
            [],
        )
        .map_err(|e| e.to_string())?;
        Ok(Self {
            db,
            scopes: [
                "global".into(),
                format!("puzzle/{puzzle}"),
                format!("game/{game}"),
            ],
        })
    }

    /// Re-scope an existing notebook when the live puzzle changes.
    pub fn set_context(&mut self, puzzle: &str, game: &str) {
        self.scopes = [
            "global".into(),
            format!("puzzle/{puzzle}"),
            format!("game/{game}"),
        ];
    }

    fn visible(&self) -> Result<Vec<Note>, String> {
        let mut statement = self
            .db
            .prepare(
                "SELECT id, scope, title, summary, content, pinned, updated_at FROM notes
                 WHERE scope IN (?1, ?2, ?3)
                 ORDER BY pinned DESC, updated_at DESC, id DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = statement
            .query_map(
                params![self.scopes[0], self.scopes[1], self.scopes[2]],
                |row| {
                    Ok(Note {
                        id: row.get(0)?,
                        scope: row.get(1)?,
                        title: row.get(2)?,
                        summary: row.get(3)?,
                        content: row.get(4)?,
                        pinned: row.get::<_, i64>(5)? != 0,
                        updated_at: row.get(6)?,
                    })
                },
            )
            .map_err(|e| e.to_string())?;
        let mut notes = Vec::new();
        for row in rows {
            notes.push(row.map_err(|e| e.to_string())?);
        }
        Ok(notes)
    }

    fn find(&self, id: i64) -> Result<Option<Note>, String> {
        Ok(self.visible()?.into_iter().find(|note| note.id == id))
    }

    fn validate_text(name: &str, value: &str, size: usize) -> Result<(), String> {
        if value.trim().is_empty() || value.chars().count() > size {
            return Err(format!("{name} must contain 1..{size} characters"));
        }
        Ok(())
    }

    fn integer(value: &Value, message: &str) -> Result<i64, String> {
        if value.is_i64() || value.is_u64() {
            value.as_i64().ok_or_else(|| message.to_owned())
        } else {
            Err(message.to_owned())
        }
    }

    pub fn index(&self, offset: usize) -> Result<Value, String> {
        let notes = self.visible()?;
        let page = notes
            .iter()
            .skip(offset)
            .take(16)
            .map(|note| note.value(note.pinned))
            .collect::<Vec<_>>();
        Ok(json!({"notes": page, "total": notes.len()}))
    }

    pub fn apply(&self, action: &Map<String, Value>) -> Result<Value, String> {
        let mut fields = action.clone();
        let op = fields
            .remove("op")
            .and_then(|value| value.as_str().map(str::to_owned))
            .ok_or_else(|| "unknown note operation".to_owned())?;

        if op == "note_list" {
            if fields.keys().any(|key| key != "offset") {
                return Err("expected offset only".into());
            }
            let offset = match fields.get("offset") {
                None => 0usize,
                Some(value) => {
                    let number = Self::integer(value, "offset must be a nonnegative integer")?;
                    usize::try_from(number).map_err(|_| "offset must be a nonnegative integer")?
                }
            };
            return self.index(offset);
        }

        if !matches!(
            op.as_str(),
            "note_read" | "note_create" | "note_update" | "note_delete"
        ) {
            return Err("unknown note operation".into());
        }

        if op == "note_create" {
            let scope = match fields.remove("scope") {
                None => "puzzle".to_owned(),
                Some(Value::String(scope)) => scope,
                Some(_) => return Err("invalid scope".into()),
            };
            let scope_index = match SCOPES.iter().position(|name| *name == scope.as_str()) {
                Some(index) => index,
                None => return Err("invalid scope".into()),
            };
            if fields.is_empty()
                || fields
                    .keys()
                    .any(|key| !LIMITS.iter().any(|(name, _)| name == key) && key != "pinned")
            {
                return Err("expected title, summary, content or pinned".into());
            }
            let mut title: Option<String> = None;
            let mut summary: Option<String> = None;
            let mut content: Option<String> = None;
            let mut pinned = false;
            for (name, value) in &fields {
                match name.as_str() {
                    "title" => title = value.as_str().map(|text| text.to_owned()),
                    "summary" => summary = value.as_str().map(|text| text.to_owned()),
                    "content" => content = value.as_str().map(|text| text.to_owned()),
                    "pinned" => match value {
                        Value::Bool(value) => pinned = *value,
                        _ => return Err("pinned must be boolean".into()),
                    },
                    _ => unreachable!(),
                }
            }
            let title = title.ok_or("title must contain 1..60 characters")?;
            let summary = summary.ok_or("summary must contain 1..120 characters")?;
            let content = content.ok_or("content must contain 1..2400 characters")?;
            for (name, value) in [
                ("title", &title),
                ("summary", &summary),
                ("content", &content),
            ] {
                let size = LIMITS
                    .iter()
                    .find_map(|(field, size)| (*field == name).then_some(*size))
                    .unwrap();
                Self::validate_text(name, value, size)?;
            }
            if pinned {
                let others = self
                    .visible()?
                    .into_iter()
                    .filter(|note| note.pinned)
                    .count();
                if others >= 2 {
                    return Err("unpin a note first (two bookmarks maximum)".into());
                }
            }
            self.db
                .execute(
                    "INSERT INTO notes(title,summary,content,pinned,scope) VALUES(?1,?2,?3,?4,?5)",
                    params![
                        title,
                        summary,
                        content,
                        pinned as i64,
                        self.scopes[scope_index]
                    ],
                )
                .map_err(|e| e.to_string())?;
            return Ok(json!({"saved": self.db.last_insert_rowid()}));
        }

        let number = fields
            .remove("id")
            .ok_or_else(|| "expected integer note id".to_owned())?;
        let number = Self::integer(&number, "expected integer note id")?;
        let existing = self
            .find(number)?
            .ok_or_else(|| "no such note in this notebook".to_owned())?;

        if matches!(op.as_str(), "note_read" | "note_delete") {
            if !fields.is_empty() {
                return Err("expected id only".into());
            }
            if op == "note_read" {
                return Ok(existing.value(true));
            }
            self.db
                .execute("DELETE FROM notes WHERE id=?1", params![number])
                .map_err(|e| e.to_string())?;
            return Ok(json!({"deleted": number}));
        }

        if fields.is_empty()
            || fields
                .keys()
                .any(|key| !LIMITS.iter().any(|(name, _)| name == key) && key != "pinned")
        {
            return Err("expected title, summary, content or pinned".into());
        }
        let mut note = existing;
        for (name, value) in &fields {
            match name.as_str() {
                "title" | "summary" | "content" => {
                    let text = value
                        .as_str()
                        .ok_or_else(|| {
                            let size = LIMITS
                                .iter()
                                .find_map(|(field, size)| (*field == name).then_some(*size))
                                .unwrap();
                            format!("{name} must contain 1..{size} characters")
                        })?
                        .to_owned();
                    match name.as_str() {
                        "title" => note.title = text,
                        "summary" => note.summary = text,
                        "content" => note.content = text,
                        _ => unreachable!(),
                    }
                }
                "pinned" => match value {
                    Value::Bool(value) => note.pinned = *value,
                    _ => return Err("pinned must be boolean".into()),
                },
                _ => unreachable!(),
            }
        }
        for (name, value) in [
            ("title", &note.title),
            ("summary", &note.summary),
            ("content", &note.content),
        ] {
            let size = LIMITS
                .iter()
                .find_map(|(field, size)| (*field == name).then_some(*size))
                .unwrap();
            Self::validate_text(name, value, size)?;
        }
        if note.pinned {
            let others = self
                .visible()?
                .into_iter()
                .filter(|other| other.pinned && other.id != note.id)
                .count();
            if others >= 2 {
                return Err("unpin a note first (two bookmarks maximum)".into());
            }
        }
        self.db
            .execute(
                "UPDATE notes SET title=?1, summary=?2, content=?3, pinned=?4,
                 updated_at=CURRENT_TIMESTAMP WHERE id=?5",
                params![
                    note.title,
                    note.summary,
                    note.content,
                    note.pinned as i64,
                    note.id
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(json!({"saved": note.id}))
    }
}
