import base64
from contextlib import closing
import json
from pathlib import Path
import sqlite3
import tempfile
import unittest

from agent import Notebook, Player, ROOT, Table, run


def create(scope="puzzle", pinned=False):
    return dict(op="note_create", scope=scope, title="grips", summary="when stuck",
                content="private body", pinned=pinned)


def reply(content, finish="stop"):
    return dict(choices=[dict(message=dict(content=content), finish_reason=finish)],
                usage={"prompt_tokens": 20, "completion_tokens": 10})


class AgentTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.path = Path(temp.name)
        self.db = sqlite3.connect(self.path / "test.db")
        self.addCleanup(self.db.close)
        self.notes = Notebook(self.db, "3x3", "first")

    def test_scopes_and_bookmarks_survive_reopening(self):
        game, cube, shared = [self.notes.apply(create(s))["saved"] for s in ("game", "puzzle", "global")]
        self.notes.apply(dict(op="note_update", id=cube, pinned=True, content="revised"))
        with closing(sqlite3.connect(self.path / "test.db")) as db:
            later = Notebook(db, "3x3", "second")
            other = Notebook(db, "puppet", "third")
            self.assertEqual([row["id"] for row in later.index()["notes"]], [cube, shared])
            self.assertEqual(later.index()["notes"][0]["content"], "revised")
            self.assertNotIn("content", other.index()["notes"][0])
            self.assertEqual(other.apply(dict(op="note_read", id=shared))["content"], "private body")
            with self.assertRaises(ValueError):
                later.apply(dict(op="note_read", id=game))
            with self.assertRaises(ValueError):
                other.apply(dict(op="note_delete", id=cube))
            later.apply(dict(op="note_delete", id=cube))
            self.assertEqual(later.index()["total"], 1)

    def player(self):
        table = Table(ROOT / "target/debug/examples/observe", "3x3", ["R"], self.path)
        self.addCleanup(table.close)
        return Player(table, self.notes, "3x3")

    def test_logged_inputs_and_outputs_and_early_stop(self):
        player = self.player()
        twist = dict(op="twist", axis="A", region=1, degrees=-90)
        answers = iter([reply("partial", "length"), reply("malformed"),
                        reply(json.dumps({"actions": [create(), dict(op="note_read", id=1)]})),
                        reply(json.dumps({"actions": [twist, twist]}))])
        requests = []

        def ask(request):
            requests.append(request)
            log = self.path / f"{len(requests):03d}" / "request.json"
            self.assertEqual(json.loads(log.read_text()), request)
            return next(answers)

        result = run(player, ask, 5, 8, 80)
        self.assertEqual((result["status"], result["calls"], result["applied"]), ("solved", 4, 1))
        self.assertEqual(json.loads((self.path / "002/response.json").read_text()), reply("malformed"))
        content = requests[-1]["messages"][1]["content"]
        state = json.loads(content[0]["text"])
        self.assertEqual(state["feedback"][-1]["content"], "private body")
        self.assertNotIn("content", state["notebook"]["notes"][0])
        self.assertNotIn("setup", state)
        self.assertNotIn("frames/", content[0]["text"])
        self.assertEqual(base64.b64decode(content[1]["image_url"]["url"].split(",")[1]),
                         (self.path / "frames/0001.png").read_bytes())
        events = json.loads((self.path / "004/events.json").read_text())
        self.assertEqual(len(events), 1)
        self.assertTrue(events[0]["receipt"]["solved"])

    def test_no_host_commands_and_hard_budget(self):
        player = self.player()
        initial = player.image
        move = {"op": "turn", "name": "R'"}
        request = json.dumps({"actions": [move, dict(op="note_delete", id=1)]})
        result = run(player, lambda _: reply(request), 4, 8, 10)
        self.assertEqual(result["status"], "budget")
        self.assertEqual(result["calls"], 1)
        self.assertEqual(result["actions"], 1)
        self.assertEqual(player.image, initial)


if __name__ == "__main__":
    unittest.main()
