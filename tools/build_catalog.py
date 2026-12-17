"""Build the compressed desktop puzzle catalog from a geometry catalog.

The desktop app embeds one gzip file with two parts:
- line 0: a JSON array with the metadata of every playable puzzle
- the next lines: one compact Cubex definition JSON per puzzle, in the same order

Definitions get their palette copied inside so cubex_format can load them alone.
"""
import argparse
import gzip
import json
import sys
from pathlib import Path

# These puzzles have featured built-in entries with hand-tuned drawing.
BUILTIN = {
    "Other cubes/Axis/Axis Cube.xml",
    "Other cubes/Edge Turning/Helicopter cube/Curvy Copter.xml",
    "Other cubes/Edge Turning/Helicopter cube/Helicopter cube.xml",
    "Other cubes/3x3x3 variants/Ghost cube.xml",
    "Other forms/Platonic solids/Tetrahedron/Edge Turning/Mastermorphix.xml",
    "Other forms/Platonic solids/Dodecahedron/Face Turning/Minx/Megaminx.xml",
    "Cubic/Bump/Mirror NxNxN/3x3x3 Mirror Cube.xml",
    "Other forms/Platonic solids/Tetrahedron/Vertex Turning/Pyraminx/Pyraminx.xml",
    "Other cubes/Vertex Turning/Skewb/Skewb.xml",
    "Cubic/3x3xN cube/3x3x4 Wallcube.xml",
}

# Cubex can load these models, but every move is blocked in the solved state.
EXCLUDE = {
    "Other forms/Platonic solids/Dodecahedron/Edge Turning/Orbo.xml",
    "Other forms/Platonic solids/Icosahedron/Edge turning/Rainbow Ball - Large.xml",
}


def build(source, output, keep_builtins=False):
    data = json.loads(Path(source).read_text(encoding="utf-8"))
    metas = []
    definitions = []
    for puzzle in data.get("puzzles", []):
        definition = puzzle.get("definition")
        if definition is None or (not keep_builtins and puzzle["source"] in BUILTIN | EXCLUDE):
            continue
        definition = dict(definition)
        definition["palette"] = puzzle.get("palette", [])
        fields = puzzle.get("fields", {})
        first = lambda key: (fields.get(key) or [""])[0]
        name = first("name").strip() or Path(puzzle["source"]).stem
        menu = first("menu").strip().replace("\\", " / ")
        metas.append({
            "source": puzzle["source"],
            "name": name,
            "menu": menu,
            "inventor": first("inventor").strip(),
            "keywords": " ".join(x for x in (
                puzzle["source"], first("programmer").strip(), " ".join(fields.get("aliases", []))
            ) if x),
        })
        definitions.append(json.dumps(definition, separators=(",", ":"), ensure_ascii=False))
    lines = [json.dumps(metas, separators=(",", ":"), ensure_ascii=False), *definitions]
    payload = ("\n".join(lines) + "\n").encode("utf-8")
    output = Path(output)
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_bytes(gzip.compress(payload, compresslevel=9, mtime=0))
    print(f"{len(metas)} puzzles, {len(payload)} bytes raw, {output.stat().st_size} bytes gzip",
          file=sys.stderr)
    return len(metas)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("catalog", type=Path, help="catalog JSON from import_pcubes.py --geometry")
    parser.add_argument("output", type=Path, help="output compressed catalog, e.g. assets/pcubes_catalog.json.gz")
    parser.add_argument("--keep-builtins", action="store_true",
                        help="keep puzzles that also have built-in desktop entries")
    args = parser.parse_args()
    return 0 if build(args.catalog, args.output, args.keep_builtins) >= 0 else 1


if __name__ == "__main__":
    sys.exit(main())
