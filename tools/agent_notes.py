"""Persistent, scoped player notes. The model only sees the current notebook."""
import sqlite3


class Notebook:
    def __init__(self, db, puzzle, game):
        self.db = db
        self.scopes = ("global", "puzzle/" + puzzle, "game/" + game)
        self.db.row_factory = sqlite3.Row
        self.db.execute("""
            CREATE TABLE IF NOT EXISTS notes (
                id INTEGER PRIMARY KEY AUTOINCREMENT, scope TEXT NOT NULL,
                title TEXT NOT NULL, summary TEXT NOT NULL, content TEXT NOT NULL,
                pinned INTEGER NOT NULL, updated_at TEXT DEFAULT CURRENT_TIMESTAMP)
        """)

    def visible(self):
        rows = self.db.execute(
            "SELECT * FROM notes WHERE scope IN (?,?,?) ORDER BY pinned DESC, updated_at DESC, id DESC",
            self.scopes)
        for row in rows:
            note = dict(row)
            note["scope"] = note["scope"].split("/")[0]
            note["pinned"] = bool(note["pinned"])
            yield note

    def index(self, offset=0):
        if type(offset) is not int or offset < 0:
            raise ValueError("offset must be a nonnegative integer")
        notes = list(self.visible())
        page = notes[offset:offset + 16]
        for note in page:
            if not note["pinned"]:
                del note["content"]
        return {"notes": page, "total": len(notes)}

    def apply(self, action):
        with self.db:
            return self._apply(action)

    def _apply(self, action):
        fields = dict(action)
        op = fields.pop("op")
        if op == "note_list":
            if fields.keys() - {"offset"}:
                raise ValueError("expected offset only")
            return self.index(fields.get("offset", 0))
        if op not in ("note_read", "note_create", "note_update", "note_delete"):
            raise ValueError("unknown note operation")
        if op == "note_create":
            scope = fields.pop("scope", "puzzle")
            if scope not in ("global", "puzzle", "game"):
                raise ValueError("invalid scope")
            key = self.scopes[("global", "puzzle", "game").index(scope)]
            note = {"pinned": False}
        else:
            number = fields.pop("id", None)
            if type(number) is not int:
                raise ValueError("expected integer note id")
            note = next((n for n in self.visible() if n["id"] == number), None)
            if note is None:
                raise ValueError("no such note in this notebook")
            if op in ("note_read", "note_delete"):
                if fields:
                    raise ValueError("expected id only")
                if op == "note_read":
                    return note
                self.db.execute("DELETE FROM notes WHERE id=?", (number,))
                return {"deleted": number}

        limits = {"title": 60, "summary": 120, "content": 2400}
        if not fields or fields.keys() - limits.keys() - {"pinned"}:
            raise ValueError("expected title, summary, content or pinned")
        note.update(fields)
        for name, size in limits.items():
            value = note.get(name)
            if not isinstance(value, str) or not value.strip() or len(value) > size:
                raise ValueError(f"{name} must contain 1..{size} characters")
        if type(note["pinned"]) is not bool:
            raise ValueError("pinned must be boolean")
        if note["pinned"]:
            others = [n for n in self.visible() if n["pinned"] and n["id"] != note.get("id")]
            if len(others) >= 2:
                raise ValueError("unpin a note first (two bookmarks maximum)")
        values = tuple(note[k] for k in ("title", "summary", "content", "pinned"))
        if op == "note_create":
            number = self.db.execute(
                "INSERT INTO notes(title,summary,content,pinned,scope) VALUES(?,?,?,?,?)",
                (*values, key)).lastrowid
        else:
            self.db.execute(
                "UPDATE notes SET title=?,summary=?,content=?,pinned=?,updated_at=CURRENT_TIMESTAMP WHERE id=?",
                (*values, number))
        return {"saved": number}
