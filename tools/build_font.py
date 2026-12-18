#!/usr/bin/env python3
"""Rebuild assets/cubex-cn.otf from Source Han Sans CN Regular.

The bundled CJK font keeps a compact subset covering:
- every non-ASCII character used by the Rust sources and JSON assets;
- the full GB2312 character set (common Simplified Chinese);
- characters already present in the previous CubexCN font.

Usage:
    python3 tools/build_font.py [path/to/SourceHanSansCN-Regular.otf]
"""

import glob
import json
import os
import sys

from fontTools import subset
from fontTools.ttLib import TTFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUTPUT = os.path.join(ROOT, "assets", "cubex-cn.otf")
DEFAULT_SOURCES = [
    os.environ.get("CUBEX_FONT_SOURCE", ""),
    "/usr/share/fonts/adobe-source-han-sans/SourceHanSansCN-Regular.otf",
    "/usr/share/fonts/opentype/source-han-sans/SourceHanSansCN-Regular.otf",
]


def find_source() -> str:
    candidates = [sys.argv[1]] if len(sys.argv) > 1 else DEFAULT_SOURCES
    for path in candidates:
        if path and os.path.isfile(path):
            return path
    raise SystemExit(
        "SourceHanSansCN-Regular.otf not found; pass its path or set CUBEX_FONT_SOURCE"
    )


def collect_chars() -> set[str]:
    chars: set[str] = set()
    for pattern in (
        "src/**/*.rs",
        "crates/**/*.rs",
        "examples/**/*.rs",
        "tests/**/*.rs",
    ):
        for path in glob.glob(os.path.join(ROOT, pattern), recursive=True):
            with open(path, encoding="utf-8") as handle:
                chars.update(handle.read())
    for path in glob.glob(os.path.join(ROOT, "assets", "*.json")):
        with open(path, encoding="utf-8") as handle:
            chars.update(json.dumps(json.load(handle), ensure_ascii=False))
    # Common Simplified Chinese so user-authored notes and names do not turn into tofu.
    for hi in range(0xA1, 0xF8):
        for lo in range(0xA1, 0xFF):
            try:
                chars.add(bytes([hi, lo]).decode("gb2312"))
            except UnicodeDecodeError:
                pass
    return {c for c in chars if ord(c) >= 0x20 and c != "\x7f"}


def main() -> None:
    existing = TTFont(OUTPUT) if os.path.isfile(OUTPUT) else None
    chars = collect_chars()
    if existing is not None:
        chars.update(map(chr, existing.getBestCmap()))
    font = TTFont(find_source())
    available = set(map(chr, font.getBestCmap()))
    use = chars & available
    missing = sorted(chars - available)
    if missing:
        print("skipping unsupported characters:", "".join(missing))

    subsetter = subset.Subsetter()
    subsetter.populate(unicodes={ord(c) for c in use})
    subsetter.subset(font)

    if existing is not None:
        font["name"] = existing["name"]
    cff = font["CFF "].cff
    cff.fontNames = ["CubexCN-Regular"]
    top = cff.topDictIndex[0]
    top.FamilyName = "Cubex CN"
    top.FullName = "Cubex CN Regular"
    font.save(OUTPUT)
    print(f"wrote {OUTPUT} ({len(use)} glyphs, {os.path.getsize(OUTPUT)} bytes)")


if __name__ == "__main__":
    main()
