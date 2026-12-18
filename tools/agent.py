"""Run one visual puzzle session using the Rust observe example and DeepSeek."""
import argparse
import base64
from collections import deque
from contextlib import closing
import getpass
import http.client
import json
import os
from pathlib import Path
import random
import sqlite3
import subprocess
import time
from uuid import uuid4

from agent_notes import Notebook

ROOT = Path(__file__).resolve().parents[1]
MODEL = "deepseek-flash"
SYSTEM = """你在真实模拟器里玩魔方。目标是复原当前打乱局面，直接开始复原。按图片判断，模拟器验证成功后自动结束。
只输出一个 JSON 对象 {"memo":"给下一轮自己的简短提醒","actions":[...]}，memo 最多200字。每轮1到8个动作，按顺序执行。出错、受阻或复原即中断序列。只看到最后一张图。每轮只保留近期动作回执和最后的提醒，可以主动读写笔记。
动作格式如下，括号里的参数写成同级 JSON 字段。例如 {"op":"face","axis":"B","side":1}。
twist(axis,region,degrees) 转指定区域，从轴正端看正角度为顺时针，负端看相反。也可用 steps 替换 degrees，±1 是一个卡位或最小固定步长。
axes() 看轴端标记、正转箭头和区域表，列出的握法也可能被卡住。hold(axis,region,degrees) 高亮握法，也可用 steps。
face(axis,side) 正对指定轴端，side 为 1 或 -1。look() 当前视角，reference() 同视角复原参考，opposite() 转到背面，orbit(yaw,pitch) 角度，zoom(x,y,factor) 归一化坐标及1到6倍，reset_view() 重置视角。
note_create(title,summary,content,scope,pinned) 写笔记。标题≤60字，摘要≤120字，写清何时值得翻阅，正文≤2400字。scope 可选 game 本局、puzzle 同种魔方跨局（默认）、global 全部。pinned 默认 false，最多置顶两篇常显正文。
note_read(id) 读全文，note_update(id,...) 局部改标题、摘要、正文或置顶，note_delete(id) 删除，note_list(offset) 翻目录，每页16条。目录自动显示第一页。笔记是自己写的，可能有错。"""
CLASSIC = """标准三阶。轴 A 正端朝右，B 朝上，C 朝前。region 1 是正端外层，2 中层，3 负端外层。degrees 可选 ±90、±180。相机不影响编号。
sheet() 固定六面正视图，转动后自动显示。上排从左到右为上、前、右，下排为下、后、左。前右后左四面均以顶面为上方，顶面图下边接前面，底面图上边接前面。"""
VIEWS = {"sheet", "look", "axes", "hold", "face", "orbit", "opposite", "zoom", "reset_view", "reference"}


def encode(value):
    return json.dumps(value, ensure_ascii=False, allow_nan=False)


def save(path, data):
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False, allow_nan=False) + "\n", encoding="utf8")


def scramble(length, rng):
    result = []
    previous = None
    for _ in range(length):
        axis = rng.choice([a for a in ("RL", "UD", "FB") if a != previous])
        result.append(rng.choice(axis) + rng.choice(["", "'", "2"]))
        previous = axis
    return result


class Table:
    def __init__(self, executable, puzzle, setup, directory):
        self.directory = directory
        self.process = subprocess.Popen(
            [executable, puzzle, "frames", *setup], cwd=directory,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf8",
            env={k: v for k, v in os.environ.items() if k != "DEEPSEEK_API_KEY"})

    def close(self):
        self.process.stdin.close()
        self.process.wait()
        self.process.stdout.close()

    def apply(self, command):
        self.process.stdin.write(encode(command) + "\n")
        self.process.stdin.flush()
        line = self.process.stdout.readline()
        if not line:
            raise RuntimeError("observe stopped, check puzzle and setup")
        return json.loads(line)


def complete(request, key):
    with closing(http.client.HTTPSConnection("api.deepseek.com", timeout=240)) as conn:
        conn.request("POST", "/v1/chat/completions", encode(request).encode(),
                     {"Authorization": "Bearer " + key, "Content-Type": "application/json"})
        response = conn.getresponse()
        raw = response.read().decode("utf8", "replace").replace(key, "[redacted]")
        if response.status != 200:
            raise RuntimeError(f"HTTP {response.status} {raw[:500]}")
        return json.loads(raw)


def parse(content, remaining):
    obj = json.loads(content)
    if not isinstance(obj, dict) or not isinstance(obj.get("actions"), list):
        raise ValueError("expected JSON with actions array")
    actions = obj["actions"]
    if not 1 <= len(actions) <= min(remaining, 8):
        raise ValueError(f"expected 1..{min(remaining, 8)} actions")
    memo = obj.get("memo", "")
    if not isinstance(memo, str) or len(memo) > 200:
        raise ValueError("memo must be at most 200 characters")
    for action in actions:
        if not isinstance(action, dict) or not isinstance(action.get("op"), str):
            raise ValueError("each action needs an op string")
        encode(action).encode()
    return memo, actions


class Player:
    def __init__(self, table, notes, puzzle):
        self.table = table
        self.notes = notes
        self.classic = puzzle == "3x3"
        self.system = SYSTEM + "\n" + (CLASSIC if self.classic else "当前魔方 " + puzzle)
        self.recent = deque(maxlen=8)
        self.memo = ""
        self.feedback = []
        self.actions = self.applied = self.blocked = 0
        self.observe({"op": "sheet" if self.classic else "axes"})

    def observe(self, action):
        result = self.table.apply(action)
        if "image" in result:
            self.image = result.pop("image")
            self.view = {"op": action["op"], **result}
        return result

    def request(self, calls, actions, max_tokens):
        state = dict(view=self.view, recent=list(self.recent), memo=self.memo,
                     notebook=self.notes.index(), feedback=self.feedback,
                     remaining_calls=calls, remaining_actions=actions)
        data = (self.table.directory / self.image).read_bytes()
        url = "data:image/png;base64," + base64.b64encode(data).decode()
        content = [dict(type="text", text=encode(state)), dict(type="image_url", image_url=dict(url=url))]
        return dict(model=MODEL, thinking={"type": "enabled"}, max_tokens=max_tokens,
                    messages=[dict(role="system", content=self.system), dict(role="user", content=content)])

    def execute(self, action):
        op = action["op"]
        self.actions += 1
        if op in VIEWS or op == "twist":
            receipt = self.observe(action)
            if receipt.get("outcome") == "applied":
                self.applied += 1
            if receipt.get("outcome") == "blocked":
                self.blocked += 1
            if op == "twist" and self.classic and "error" not in receipt:
                self.observe({"op": "sheet"})
        elif op.startswith("note_"):
            try:
                receipt = self.notes.apply(action)
            except ValueError as error:
                receipt = {"error": str(error)}
            self.feedback.append(receipt)
        else:
            receipt = {"error": "unknown operation"}
        recent = {k: v for k, v in action.items() if k in (
            "op", "axis", "region", "degrees", "steps", "side", "id", "yaw", "pitch")}
        self.recent.append([recent, {k: v for k, v in receipt.items()
                                    if k in ("outcome", "error", "degrees", "saved", "deleted")}])
        return dict(action=action, receipt=receipt, image=self.image)


def run(player, ask, calls, actions, tokens, per_call=16384):
    directory = player.table.directory
    usage = {"prompt_tokens": 0, "completion_tokens": 0}
    status = "budget"
    count = 0
    if player.view["solved"]:
        raise ValueError("initial position is already solved")
    for i in range(1, calls + 1):
        remaining = actions - player.actions
        limit = min(tokens - usage["completion_tokens"], per_call)
        if remaining <= 0 or limit <= 0:
            break
        count = i
        folder = directory / f"{i:03d}"
        folder.mkdir()
        request = player.request(calls - i + 1, remaining, limit)
        save(folder / "request.json", request)
        save(folder / "view.json", {"image": player.image, "view": player.view})
        save(folder / "input.json", json.loads(request["messages"][1]["content"][0]["text"]))
        start = time.monotonic()
        events = []
        try:
            response = ask(request)
            save(folder / "response.json", response)
            for k in usage:
                usage[k] += response["usage"][k]
            choice = response["choices"][0]
            player.feedback = []
            try:
                if choice["finish_reason"] != "stop":
                    raise ValueError("generation stopped: " + choice["finish_reason"])
                player.memo, batch = parse(choice["message"]["content"] or "", remaining)
            except ValueError as error:
                player.feedback.append({"error": str(error), "retry": "请在预算内尽快给出下一步 JSON，之后还有机会看图调整。"})
                events.append({"error": str(error)})
                continue
            for action in batch:
                event = player.execute(action)
                events.append(event)
                save(folder / "events.json", events)
                if player.view["solved"]:
                    status = "solved"
                    break
                if "error" in event["receipt"] or event["receipt"].get("outcome") == "blocked":
                    break
            if status == "solved":
                break
        except Exception as error:
            status = "error"
            events.append({"error": str(error)})
            break
        finally:
            save(folder / "events.json", events)
            save(folder / "timing.json", {"elapsed_seconds": round(time.monotonic() - start, 3)})
            print(i, encode(events)[:600], flush=True)
    result = dict(status=status, calls=count, actions=player.actions, applied=player.applied,
                  blocked=player.blocked, usage=usage, image=player.image)
    save(directory / "result.json", result)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--home", type=Path, default=ROOT / ".local" / "agent")
    parser.add_argument("--puzzle", default="3x3")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--setup", nargs="+")
    group.add_argument("--length", type=int, default=3)
    parser.add_argument("--seed", type=int)
    parser.add_argument("--calls", type=int, default=10)
    parser.add_argument("--actions", type=int, default=40)
    parser.add_argument("--per-call", type=int, default=16384, help="maximum completion tokens per call")
    parser.add_argument("--tokens", type=int, default=32000, help="completion token budget")
    args = parser.parse_args()
    if min(args.length, args.calls, args.actions, args.tokens, args.per_call) <= 0:
        parser.error("budgets and length must be positive")
    if args.puzzle != "3x3" and not args.setup:
        parser.error("provide --setup for non-classic puzzles")
    setup = args.setup or scramble(args.length, random.Random(args.seed))
    key = os.environ.pop("DEEPSEEK_API_KEY", None)
    subprocess.run(["cargo", "build", "-q", "--example", "observe"], cwd=ROOT, check=True)
    exe = ROOT / os.environ.get("CARGO_TARGET_DIR", "target") / "debug/examples/observe"
    game = time.strftime("%Y%m%d-%H%M%S-") + uuid4().hex[:8]
    directory = (args.home / "runs" / game).resolve()
    directory.mkdir(parents=True, mode=0o700)
    print(directory, flush=True)
    save(directory / "host.json", dict(puzzle=args.puzzle, setup=setup, calls=args.calls,
                                      actions=args.actions, tokens=args.tokens, per_call=args.per_call))
    with closing(sqlite3.connect(args.home / "notes.db")) as db, closing(
            Table(exe, args.puzzle, setup, directory)) as table:
        player = Player(table, Notebook(db, args.puzzle, game), args.puzzle)
        key = key or getpass.getpass("DeepSeek API key: ")
        if not key:
            parser.error("missing API key")
        result = run(player, lambda body: complete(body, key), args.calls, args.actions, args.tokens, args.per_call)
        print(encode(result))
        if result["status"] == "error":
            raise SystemExit(1)


if __name__ == "__main__":
    main()
