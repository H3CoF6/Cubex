#!/usr/bin/env python3
"""Export TwistyLab gallery puzzles that are absent from the pCubes catalog.

Only real puzzles (kind == "puzzle") with a usable share code are kept.
Patterns, walls, built-in classics and puzzles already represented in pCubes
under the same or a well-known alternate name are left out.
"""

import argparse
import base64
import gzip
import json
import re
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# TwistyLab title -> pCubes catalog name for the same puzzle.
ALIASES = {
    "3x3x3 Bicube": "Bicube",
    "Lattice": "Lattice Cube",
    "3x3x3 Arrow": "Arrow 3x3x3",
    "Not Bandaged Cube": "Not Bandaged",
    "Chimera Shift 5": "Chimera Shift 5x5x5",
    "Master Brillic": "Master Brilic",
    "Starminx 1": "Starminx I",
    "Starminx 2": "Starminx II",
    "Curvy Starminx": "Starminx Curvy",
    "Dreidel Curvy": "Dreidel Curvy Copter",
    "Master Pentultimate": "Pentultimate Master",
}

# Cubex built-ins, so these are not missing even if pCubes has no entry.
BUILTIN = {
    "3x3x3cube",
    "2x2x2cube",
    "4x4x4cube",
    "pyraminx",
    "skewb",
    "megaminx",
    "puppetcube1",
}

ZH = {
    "3x3x3 3Q3S Super": "三阶 3Q3S 超级",
    "Corner-Turning Octahedron": "转角八面体",
    "7-Layer Star": "七层星",
    "4x4x4 Fused Sudoku": "四阶融合数独",
    "Master Skewb": "大师斜转",
    "Unicorn Cuboid": "独角兽长方体",
    "Curvy Pyraminx": "曲线金字塔",
    "Cuboid 5x7x3": "5×7×3 长方体",
    "Elite Skewb": "精英斜转",
    "Meffert's Pocket": "梅菲特口袋魔方",
    "Star Megaminx": "星形五魔方",
    "Butterfly": "蝴蝶魔方",
    "Pocket Change 5": "口袋变换 5",
    "3x3x4 AI Bandaged Cuboid": "3×3×4 AI 捆绑长方体",
    "Bandaged Pyraminx": "捆绑金字塔",
    "Hat-zoh 4": "Hat-zoh 4",
    "Chimera Asymmetric 5": "奇美拉不对称 5",
    "Cubic 5x7x3": "立方 5×7×3",
    "Cubic 5x4x3": "立方 5×4×3",
    "Skewb Master Brilic": "大师斜转布里利克",
    "Curvy Master Brillic": "曲线大师布里利克",
    "Curvy Dino": "曲线恐龙",
    "AJ Curvy Dino": "AJ 曲线恐龙",
    "Morpho Aureola 2x2": "极光形态 2×2",
    "Twins Cut Center": "双胞胎切中心",
    "Wall Cube": "墙魔方",
    "Wu Zhe Flower Rex Cube": "吴哲花霸王龙魔方",
    "Professor Skewb": "教授斜转",
    "Crystal Pyraminx V1": "水晶金字塔 V1",
    "Master Rex Skewb": "大师霸王龙斜转",
    "Butter Flower": "奶油花魔方",
    "Square-2 (cake)": "方形-2（蛋糕）",
    "Flower Copter V2": "花朵直升机 V2",
    "Helicopter Dodecahedron Cut Corner": "切角直升机十二面体",
    "Crystal Pyraminx V2": "水晶金字塔 V2",
    "Bauhinia Dodecahedron V2": "洋紫荆十二面体 V2",
    "Skewby Copter Plus Master": "大师斜转直升机 Plus",
    "6x6x6 Sudoku": "六阶数独",
    "Skewb Octahedron": "斜转八面体",
    "Starminx 1 Super": "星五魔方 1 超级",
    "3x3x3 Sudoku": "三阶数独",
    "2-Layer Star Cube": "双层星魔方",
    "Puppet Cube 2": "傀儡 2 号",
    "Ten Billion Barrel": "百亿桶",
    "Bandaged 3x3 (example)": "捆绑三阶（示例）",
}


def norm(text: str) -> str:
    return re.sub(r"[^a-z0-9]+", "", text.lower())


def part_count(code: str) -> int:
    raw = base64.urlsafe_b64decode(code + "=" * (-len(code) % 4))
    model = json.loads(zlib.decompress(raw[1:], -15))
    stickers = len(model["d"]["state"]["goal"])
    return max(8, (stickers + 2) // 3)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "gallery",
        nargs="?",
        default=str(ROOT.parent / "twistylab2pcubes" / "data" / "gallery.jsonl"),
    )
    parser.add_argument(
        "catalog",
        nargs="?",
        default=str(ROOT / "assets" / "pcubes_catalog.json.gz"),
    )
    parser.add_argument("-o", "--output", default=str(ROOT / "assets" / "twistylab.json"))
    args = parser.parse_args()

    rows = [
        json.loads(line)
        for line in Path(args.gallery).read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]
    with gzip.open(args.catalog, "rt", encoding="utf-8") as handle:
        catalog = json.loads(handle.readline())
    pcubes = {norm(entry["name"]) for entry in catalog}

    existing = {}
    if Path(args.output).exists():
        for entry in json.loads(Path(args.output).read_text(encoding="utf-8")):
            if "geometry" in entry:
                existing[entry["gallery"]] = entry["geometry"]

    out = []
    skipped = []
    for row in rows:
        title = row["title"]
        code = row.get("code", "")
        if row.get("kind") != "puzzle" or not code:
            skipped.append((title, "not a playable puzzle"))
            continue
        key = norm(title)
        alias = ALIASES.get(title)
        if key in BUILTIN:
            skipped.append((title, "Cubex built-in"))
        elif key in pcubes:
            skipped.append((title, "pCubes"))
        elif alias and norm(alias) in pcubes:
            skipped.append((title, f"pCubes ({alias})"))
        else:
            author = row.get("author")
            if isinstance(author, dict):
                author = author.get("handle", "")
            entry = {
                "gallery": row["id"],
                "name": title,
                "name_zh": ZH.get(title, title),
                "shape": row.get("shape", ""),
                "author": author or "",
                "parts": part_count(code),
                "code": code,
            }
            if row["id"] in existing:
                entry["geometry"] = existing[row["id"]]
            out.append(entry)
    Path(args.output).write_text(
        json.dumps(out, ensure_ascii=False, indent=1) + "\n", encoding="utf-8"
    )
    print(f"{len(out)} imported, {len(skipped)} skipped -> {args.output}")
    for title, reason in skipped:
        print(f"  skip {title}: {reason}")


if __name__ == "__main__":
    main()
